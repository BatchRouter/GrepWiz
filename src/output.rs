use std::borrow::Cow;
use std::fmt::Display;
use std::io::{self, BufWriter, IsTerminal, Stdout, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use wiz_base::terminal;

#[cfg(feature = "desktop")]
use crate::desktop::Capture;

enum Destination {
    Terminal {
        name: &'static str,
        writer: Mutex<BufWriter<Stdout>>,
        on_terminal: bool,
    },
    #[cfg(feature = "desktop")]
    Desktop(Capture),
}

pub(crate) struct Output {
    pub(crate) json: bool,
    destination: Destination,
    matched: AtomicBool,
    failed: AtomicBool,
    stopped: AtomicBool,
    remaining: Option<AtomicU64>,
}

impl Output {
    pub(crate) fn new(name: &'static str, json: bool, max_matches: Option<u64>) -> Self {
        Self::with_destination(
            Destination::Terminal {
                name,
                writer: Mutex::new(BufWriter::with_capacity(64 * 1024, io::stdout())),
                on_terminal: io::stdout().is_terminal(),
            },
            json,
            max_matches,
        )
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn capture(capture: Capture, max_matches: Option<u64>) -> Self {
        Self::with_destination(Destination::Desktop(capture), false, max_matches)
    }

    fn with_destination(destination: Destination, json: bool, max_matches: Option<u64>) -> Self {
        Self {
            json,
            destination,
            matched: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            remaining: max_matches.map(AtomicU64::new),
        }
    }

    pub(crate) fn is_terminal(&self) -> bool {
        matches!(self.destination, Destination::Terminal { .. })
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn desktop(&self) -> Option<&Capture> {
        match &self.destination {
            Destination::Desktop(capture) => Some(capture),
            Destination::Terminal { .. } => None,
        }
    }

    pub(crate) fn stopped(&self) -> bool {
        #[cfg(feature = "desktop")]
        if self.desktop().is_some_and(Capture::stopped) {
            return true;
        }
        self.stopped.load(Ordering::Relaxed)
    }

    pub(crate) fn search_stopped(&self) -> bool {
        self.stopped()
            || self
                .remaining
                .as_ref()
                .is_some_and(|left| left.load(Ordering::Relaxed) == 0)
    }

    pub(crate) fn count_match(&self) {
        if let Some(left) = &self.remaining {
            left.fetch_sub(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn matched(&self) {
        self.matched.store(true, Ordering::Relaxed);
    }

    fn on_terminal(&self) -> bool {
        matches!(
            self.destination,
            Destination::Terminal {
                on_terminal: true,
                ..
            }
        )
    }

    /// Keep searched text from driving the terminal. Redirected output gets
    /// the bytes as they are, so that it matches the file.
    pub(crate) fn line_bytes<'t>(&self, bytes: &'t [u8]) -> Cow<'t, [u8]> {
        if !self.on_terminal() {
            return Cow::Borrowed(bytes);
        }
        match shown(String::from_utf8_lossy(bytes), &['\t']) {
            Cow::Borrowed(text) => Cow::Borrowed(text.as_bytes()),
            Cow::Owned(text) => Cow::Owned(text.into_bytes()),
        }
    }

    /// The same for a path, so that a piped name can still be opened.
    pub(crate) fn path_bytes<'t>(&self, path: &'t Path) -> Cow<'t, [u8]> {
        // Windows names are UTF-16, which has bytes to give only when it is
        // valid Unicode.
        if cfg!(windows) && path.to_str().is_none() {
            let text = path.to_string_lossy();
            return Cow::Owned(self.line_bytes(text.as_bytes()).into_owned());
        }
        self.line_bytes(path.as_os_str().as_encoded_bytes())
    }

    pub(crate) fn write(&self, bytes: &[u8], flush: bool) {
        if self.stopped() || bytes.is_empty() {
            return;
        }
        // A person watching sees each file's matches without waiting for the rest.
        let flush = flush || self.on_terminal();
        let (name, writer) = match &self.destination {
            Destination::Terminal { name, writer, .. } => (name, writer),
            #[cfg(feature = "desktop")]
            Destination::Desktop(_) => return,
        };
        let mut writer = writer.lock().unwrap();
        if self.stopped() {
            return;
        }
        let mut result = writer.write_all(bytes);
        if flush && result.is_ok() {
            result = writer.flush();
        }
        if let Err(error) = result {
            self.output_error(name, error);
        }
    }

    // A JSON error on stdout would itself append to the input.
    pub(crate) fn input_conflict(&self, path: &Path) {
        self.failed.store(true, Ordering::Relaxed);
        let name = match &self.destination {
            Destination::Terminal { name, .. } => name,
            #[cfg(feature = "desktop")]
            Destination::Desktop(_) => return,
        };
        diagnostic(name, Some(path), "input is also the output file");
    }

    pub(crate) fn error(&self, path: Option<&Path>, error: impl Display) {
        self.failed.store(true, Ordering::Relaxed);
        match &self.destination {
            Destination::Terminal { name, .. } => self.terminal_error(name, path, error),
            #[cfg(feature = "desktop")]
            Destination::Desktop(capture) => capture.error(path, error),
        }
    }

    /// Reports a problem that leaves the search result as good as it was.
    pub(crate) fn warning(&self, path: &Path, error: impl Display) {
        match &self.destination {
            Destination::Terminal { name, .. } => diagnostic(name, Some(path), error),
            #[cfg(feature = "desktop")]
            Destination::Desktop(capture) => capture.error(Some(path), error),
        }
    }

    fn terminal_error(&self, name: &str, path: Option<&Path>, error: impl Display) {
        if self.json {
            let mut buffer = Vec::new();
            json_line(
                &mut buffer,
                &ErrorRecord {
                    kind: "error",
                    path: RecordPath::new(path),
                    message: error.to_string(),
                },
            );
            self.write(&buffer, true);
        } else {
            diagnostic(name, path, error);
        }
    }

    pub(crate) fn finish(self) -> ExitCode {
        match &self.destination {
            Destination::Terminal { name, writer, .. } => {
                if !self.stopped()
                    && let Err(error) = writer.lock().unwrap().flush()
                {
                    self.output_error(name, error);
                }
            }
            #[cfg(feature = "desktop")]
            Destination::Desktop(_) => {}
        }
        ExitCode::from(if self.failed.load(Ordering::Relaxed) {
            2
        } else if self.matched.load(Ordering::Relaxed) {
            0
        } else {
            1
        })
    }

    fn output_error(&self, name: &str, error: io::Error) {
        self.stopped.store(true, Ordering::Relaxed);
        if error.kind() != io::ErrorKind::BrokenPipe {
            self.failed.store(true, Ordering::Relaxed);
            let _ = writeln!(io::stderr().lock(), "{name}: stdout: {error}");
        }
    }
}

fn diagnostic(name: &str, path: Option<&Path>, error: impl Display) {
    let mut stderr = io::stderr().lock();
    let mut path = path.map(Path::to_string_lossy);
    let mut error = Cow::Owned(error.to_string());
    if stderr.is_terminal() {
        path = path.map(|path| shown(path, &[]));
        // Regex errors use several lines to point at the pattern.
        error = shown(error, &['\n', '\t']);
    }
    match path {
        Some(path) => writeln!(stderr, "{name}: {path}: {error}"),
        None => writeln!(stderr, "{name}: {error}"),
    }
    .ok();
}

/// `text` as a terminal may show it, borrowed when nothing needs an escape.
fn shown<'t>(text: Cow<'t, str>, keep: &[char]) -> Cow<'t, str> {
    let escaped = match terminal::escape(&text, keep) {
        Cow::Owned(escaped) => Some(escaped),
        Cow::Borrowed(_) => None,
    };
    escaped.map_or(text, Cow::Owned)
}

pub(crate) fn json_line(buffer: &mut Vec<u8>, value: &impl Serialize) {
    // These records contain only strings, integers, ranges and optional fields.
    let start = buffer.len();
    serde_json::to_writer(&mut *buffer, value).expect("serialize line into memory");
    // JSON leaves DEL and the C1 controls as they are, and a terminal can act on them.
    // The escaped form decodes to the same text.
    let text = str::from_utf8(&buffer[start..]).expect("JSON is UTF-8");
    if text.contains(char::is_control) {
        let escaped = wiz_base::json_text::escape_controls(text.to_owned());
        buffer.truncate(start);
        buffer.extend_from_slice(escaped.as_bytes());
    }
    buffer.push(b'\n');
}

#[derive(Serialize)]
struct ErrorRecord<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(flatten)]
    path: RecordPath<'a>,
    message: String,
}

#[derive(Serialize)]
pub(crate) struct RecordPath<'a> {
    path: Option<Cow<'a, str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path_bytes_base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path_encoding: Option<&'static str>,
}

impl<'a> RecordPath<'a> {
    pub(crate) fn new(path: Option<&'a Path>) -> Self {
        let path_text = path.map(Path::to_string_lossy);
        let encoded = path
            .filter(|path| path.to_str().is_none())
            .and_then(encode_path);
        let (bytes, encoding) = encoded.unzip();
        Self {
            path: path_text,
            path_bytes_base64: bytes,
            path_encoding: encoding,
        }
    }
}

#[cfg(unix)]
fn encode_path(path: &Path) -> Option<(String, &'static str)> {
    use std::os::unix::ffi::OsStrExt;
    Some((STANDARD.encode(path.as_os_str().as_bytes()), "unix-bytes"))
}

#[cfg(windows)]
fn encode_path(path: &Path) -> Option<(String, &'static str)> {
    use std::os::windows::ffi::OsStrExt;
    let bytes: Vec<u8> = path
        .as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect();
    Some((STANDARD.encode(bytes), "utf-16le"))
}

#[cfg(not(any(unix, windows)))]
fn encode_path(_: &Path) -> Option<(String, &'static str)> {
    None
}

pub(crate) fn display_bytes(bytes: &[u8]) -> (Cow<'_, str>, Option<String>) {
    let text = String::from_utf8_lossy(bytes);
    let raw = matches!(text, Cow::Owned(_)).then(|| STANDARD.encode(bytes));
    (text, raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_are_escaped_and_plain_text_is_borrowed() {
        let plain = shown("caf\u{e9}\tline".into(), &['\t']);
        assert!(matches!(plain, Cow::Borrowed("caf\u{e9}\tline")));
        assert_eq!(
            shown("a\u{1b}]0;x\u{7}\r\u{9b}2J\tb".into(), &['\t']),
            "a\\u{1b}]0;x\\u{7}\\r\\u{9b}2J\tb"
        );
        assert_eq!(shown("a\nb".into(), &[]), "a\\nb");
        assert_eq!(shown("a\u{202e}b".into(), &[]), "a\\u{202e}b");
    }

    #[test]
    fn json_escapes_the_controls_a_terminal_acts_on() {
        let name = "a\u{9b}31m\u{7f}\u{1b}é";
        let mut buffer = b"{}\n".to_vec();
        super::json_line(&mut buffer, &name);
        assert_eq!(
            String::from_utf8(buffer).unwrap(),
            "{}\n\"a\\u009b31m\\u007f\\u001bé\"\n"
        );
    }
}
