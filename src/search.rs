use std::fs::File;
use std::io::{self, Read, Write};
use std::ops::Range;
use std::path::Path;

use grep_matcher::{Captures, Matcher};
use grep_regex::{RegexCaptures, RegexMatcher};
use grep_searcher::{Searcher, Sink, SinkContext, SinkMatch};
use ignore::{DirEntry, WalkState};
use same_file::Handle;
use serde::Serialize;

use crate::Args;
#[cfg(feature = "desktop")]
use crate::desktop::MAX_LINE_BYTES;
use crate::output::{Output, RecordPath, display_bytes, json_line};

const OUTPUT_CHUNK: usize = 64 * 1024;

pub(crate) struct Worker<'a> {
    matcher: RegexMatcher,
    searcher: Searcher,
    args: &'a Args,
    output: &'a Output,
    scratch: Scratch,
}

impl<'a> Worker<'a> {
    pub(crate) fn new(
        matcher: &RegexMatcher,
        searcher: Searcher,
        args: &'a Args,
        output: &'a Output,
    ) -> Self {
        let captures = args
            .replace
            .as_ref()
            .map(|_| matcher.new_captures().unwrap());
        Self {
            matcher: matcher.clone(),
            searcher,
            args,
            output,
            scratch: Scratch {
                captures,
                ..Scratch::default()
            },
        }
    }

    pub(crate) fn fork(&self) -> Self {
        Self::new(&self.matcher, self.searcher.clone(), self.args, self.output)
    }

    pub(crate) fn explicit_file(&mut self, path: &Path, stdout: Option<&Handle>) {
        let result = if let Some(stdout) = stdout {
            File::open(path)
                .and_then(Handle::from_file)
                .and_then(|input| {
                    if &input == stdout {
                        self.output.input_conflict(path);
                        return Ok(());
                    }
                    self.reader(path, input.as_file(), false);
                    Ok(())
                })
        } else {
            self.file(path)
        };
        if let Err(error) = result {
            self.output.error(Some(path), error);
        }
    }

    pub(crate) fn reader(&mut self, path: &Path, reader: impl Read, stream: bool) {
        let sink = LineSink::new(
            path,
            &self.matcher,
            self.args,
            self.output,
            &mut self.scratch,
            stream,
        );
        let result = self.searcher.search_reader(&self.matcher, reader, sink);
        self.scratch.flush(self.output, stream);
        if let Err(error) = result {
            self.output.error(Some(path), error);
        }
    }

    pub(crate) fn walk_entry(&mut self, entry: Result<DirEntry, ignore::Error>) -> WalkState {
        if self.output.search_stopped() {
            return WalkState::Quit;
        }
        match entry {
            Ok(entry) => {
                // Set for an ignore rule that could not be used. The search
                // itself goes on, so it is not a failure.
                if let Some(error) = entry.error() {
                    self.output.warning(entry.path(), error);
                }
                if entry.file_type().is_some_and(|kind| kind.is_file())
                    && let Err(error) = self.file(entry.path())
                {
                    self.output.error(Some(entry.path()), error);
                }
            }
            // Ignore files above the searched folder report their rules here.
            Err(error) => match error_path(&error) {
                Some(path) if is_rule_error(&error) => self.output.warning(path, &error),
                path => self.output.error(path, &error),
            },
        }
        WalkState::Continue
    }

    fn file(&mut self, path: &Path) -> io::Result<()> {
        #[cfg(feature = "desktop")]
        if let Some(capture) = self.output.desktop() {
            let input = File::open(path)?;
            capture.file_started();
            self.reader(path, capture.reader(input), false);
            return Ok(());
        }
        let sink = LineSink::new(
            path,
            &self.matcher,
            self.args,
            self.output,
            &mut self.scratch,
            false,
        );
        let result = self.searcher.search_path(&self.matcher, path, sink);
        self.scratch.flush(self.output, false);
        result
    }
}

fn error_path(error: &ignore::Error) -> Option<&Path> {
    match error {
        ignore::Error::WithPath { path, .. } => Some(path),
        ignore::Error::Loop { child, .. } => Some(child),
        ignore::Error::WithDepth { err, .. } | ignore::Error::WithLineNumber { err, .. } => {
            error_path(err)
        }
        _ => None,
    }
}

fn is_rule_error(error: &ignore::Error) -> bool {
    match error {
        ignore::Error::Glob { .. } => true,
        ignore::Error::Partial(errors) => errors.iter().all(is_rule_error),
        ignore::Error::WithPath { err, .. }
        | ignore::Error::WithDepth { err, .. }
        | ignore::Error::WithLineNumber { err, .. } => is_rule_error(err),
        _ => false,
    }
}

#[derive(Default)]
struct Scratch {
    buffer: Vec<u8>,
    replacement: Vec<u8>,
    ranges: Vec<Range<usize>>,
    captures: Option<RegexCaptures>,
}

impl Scratch {
    fn flush(&mut self, output: &Output, stream: bool) {
        output.write(&self.buffer, stream);
        self.buffer.clear();
    }
}

struct LineSink<'a> {
    path: &'a Path,
    matcher: &'a RegexMatcher,
    args: &'a Args,
    output: &'a Output,
    scratch: &'a mut Scratch,
    stream: bool,
    matched: bool,
}

impl<'a> LineSink<'a> {
    fn new(
        path: &'a Path,
        matcher: &'a RegexMatcher,
        args: &'a Args,
        output: &'a Output,
        scratch: &'a mut Scratch,
        stream: bool,
    ) -> Self {
        Self {
            path,
            matcher,
            args,
            output,
            scratch,
            stream,
            matched: false,
        }
    }

    fn emit(&mut self, number: u64, bytes: &[u8], matched: bool) -> io::Result<bool> {
        if self.output.search_stopped() {
            return Ok(false);
        }
        let bytes = strip_terminator(bytes);
        #[cfg(feature = "desktop")]
        let desktop = self.output.desktop();
        #[cfg(feature = "desktop")]
        if let Some(desktop) = desktop
            && bytes.len() > MAX_LINE_BYTES
        {
            desktop.error(
                Some(self.path),
                format!("Line {number} exceeds the desktop line size limit."),
            );
            return Ok(true);
        }
        let scratch = &mut self.scratch;
        scratch.ranges.clear();
        scratch.replacement.clear();

        let mut replacement = None;
        if let Some(template) = self.args.replace.as_deref().filter(|_| matched) {
            let captures = scratch
                .captures
                .as_mut()
                .expect("replacement capture storage");
            let ranges = &mut scratch.ranges;
            self.matcher
                .replace_with_captures(
                    bytes,
                    captures,
                    &mut scratch.replacement,
                    |captures, dst| {
                        let m = captures.get(0).expect("overall match capture");
                        ranges.push(m.start()..m.end());
                        if self.args.literal {
                            dst.extend_from_slice(template.as_bytes());
                        } else {
                            captures.interpolate(
                                |name| self.matcher.capture_index(name),
                                bytes,
                                template.as_bytes(),
                                dst,
                            );
                        }
                        #[cfg(feature = "desktop")]
                        {
                            desktop.is_none() || dst.len() <= MAX_LINE_BYTES
                        }
                        #[cfg(not(feature = "desktop"))]
                        {
                            true
                        }
                    },
                )
                .map_err(io::Error::other)?;
            #[cfg(feature = "desktop")]
            if let Some(desktop) = desktop
                && scratch.replacement.len() > MAX_LINE_BYTES
            {
                desktop.error(Some(self.path), format!("The replacement preview for line {number} exceeds the desktop line size limit."));
                scratch.ranges.clear();
                self.matcher
                    .find_iter(bytes, |m| {
                        scratch.ranges.push(m.start()..m.end());
                        true
                    })
                    .map_err(io::Error::other)?;
            } else {
                replacement = Some(scratch.replacement.as_slice());
            }
            #[cfg(not(feature = "desktop"))]
            {
                replacement = Some(scratch.replacement.as_slice());
            }
        } else if matched && (self.args.json || !self.output.is_terminal()) {
            self.matcher
                .find_iter(bytes, |m| {
                    scratch.ranges.push(m.start()..m.end());
                    true
                })
                .map_err(io::Error::other)?;
        }

        let ranges = matched.then_some(scratch.ranges.as_slice());
        #[cfg(feature = "desktop")]
        if let Some(desktop) = desktop {
            desktop.line(self.path, number, bytes, ranges, replacement);
        }
        if self.args.json {
            json_line(
                &mut scratch.buffer,
                &line_record(self.path, number, bytes, ranges, replacement),
            );
        } else if self.output.is_terminal() {
            let sep = if matched { ':' } else { '-' };
            let path = self.output.path_bytes(self.path);
            let buffer = &mut scratch.buffer;
            buffer.extend_from_slice(&path);
            write!(buffer, "{sep}{number}{sep}")?;
            buffer.extend_from_slice(&self.output.line_bytes(bytes));
            buffer.push(b'\n');
            if let Some(replacement) = replacement {
                buffer.extend_from_slice(&path);
                write!(buffer, ":{number} => ")?;
                buffer.extend_from_slice(&self.output.line_bytes(replacement));
                buffer.push(b'\n');
            }
        }
        if matched {
            if !self.matched {
                self.output.matched();
                self.matched = true;
            }
            self.output.count_match();
        }
        if self.stream || scratch.buffer.len() >= OUTPUT_CHUNK {
            scratch.flush(self.output, self.stream);
        }
        Ok(!self.output.search_stopped())
    }
}

impl Sink for LineSink<'_> {
    type Error = io::Error;

    fn matched(&mut self, _: &Searcher, line: &SinkMatch<'_>) -> io::Result<bool> {
        self.emit(
            line.line_number().expect("line numbers enabled"),
            line.bytes(),
            true,
        )
    }

    fn context(&mut self, _: &Searcher, line: &SinkContext<'_>) -> io::Result<bool> {
        self.emit(
            line.line_number().expect("line numbers enabled"),
            line.bytes(),
            false,
        )
    }

    fn context_break(&mut self, _: &Searcher) -> io::Result<bool> {
        if self.output.is_terminal() && !self.args.json {
            self.scratch.buffer.extend_from_slice(b"--\n");
        }
        Ok(!self.output.search_stopped())
    }
}

fn strip_terminator(bytes: &[u8]) -> &[u8] {
    if let Some(line) = bytes.strip_suffix(b"\n") {
        line.strip_suffix(b"\r").unwrap_or(line)
    } else {
        bytes
    }
}

pub(crate) fn line_record<'a>(
    path: &'a Path,
    line_number: u64,
    bytes: &'a [u8],
    submatches: Option<&'a [Range<usize>]>,
    preview: Option<&'a [u8]>,
) -> impl Serialize + 'a {
    let (text, bytes_base64) = display_bytes(bytes);
    let (replacement, replacement_bytes_base64) = preview.map(display_bytes).unzip();
    LineRecord {
        kind: if submatches.is_some() {
            "match"
        } else {
            "context"
        },
        path: RecordPath::new(Some(path)),
        line_number,
        text,
        bytes_base64,
        submatches,
        replacement,
        replacement_bytes_base64: replacement_bytes_base64.flatten(),
    }
}

#[derive(Serialize)]
struct LineRecord<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(flatten)]
    path: RecordPath<'a>,
    line_number: u64,
    text: std::borrow::Cow<'a, str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes_base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    submatches: Option<&'a [Range<usize>]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replacement: Option<std::borrow::Cow<'a, str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replacement_bytes_base64: Option<String>,
}
