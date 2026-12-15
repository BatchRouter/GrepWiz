use std::fmt::Display;
use std::io::{self, Read, Write};
use std::mem::size_of;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::SyncSender;

use crate::search::line_record;

pub(super) const MAX_ROWS: usize = 8_000;
pub(super) const MAX_BYTES: usize = 16 * 1024 * 1024;
pub(crate) const MAX_LINE_BYTES: usize = 64 * 1024;
const MAX_SHOWN_ERRORS: usize = 100;

#[derive(Default)]
pub(super) struct Progress {
    pub(super) cancelled: AtomicBool,
    pub(super) limited: AtomicBool,
    pub(super) files: AtomicUsize,
    pub(super) errors: AtomicUsize,
}

pub(super) enum Event {
    Line(Line),
    Error(String),
}

pub(super) struct Line {
    pub(super) path: PathBuf,
    pub(super) number: u64,
    pub(super) bytes: Vec<u8>,
    pub(super) ranges: Option<Vec<Range<usize>>>,
    pub(super) replacement: Option<Vec<u8>>,
}

impl Line {
    pub(super) fn write_json(&self, out: &mut impl Write) -> io::Result<()> {
        serde_json::to_writer(
            &mut *out,
            &line_record(
                &self.path,
                self.number,
                &self.bytes,
                self.ranges.as_deref(),
                self.replacement.as_deref(),
            ),
        )?;
        out.write_all(b"\n")
    }

    pub(super) fn location(&self) -> String {
        match self.ranges.as_ref().and_then(|ranges| ranges.first()) {
            Some(range) => format!(
                "{}:{}:{}",
                self.path.display(),
                self.number,
                // Use a one-based character column for navigation.
                String::from_utf8_lossy(&self.bytes[..range.start])
                    .chars()
                    .count()
                    + 1,
            ),
            None => format!("{}:{}", self.path.display(), self.number),
        }
    }
}

pub(crate) struct Capture {
    sender: SyncSender<Event>,
    progress: Arc<Progress>,
    rows: AtomicUsize,
    bytes: AtomicUsize,
}

impl Capture {
    pub(super) fn new(sender: SyncSender<Event>, progress: Arc<Progress>) -> Self {
        Self {
            sender,
            progress,
            rows: AtomicUsize::new(0),
            bytes: AtomicUsize::new(0),
        }
    }

    pub(crate) fn stopped(&self) -> bool {
        self.progress.cancelled.load(Relaxed) || self.progress.limited.load(Relaxed)
    }

    pub(crate) fn file_started(&self) {
        self.progress.files.fetch_add(1, Relaxed);
    }

    pub(crate) fn reader<'a, R: Read + 'a>(&'a self, reader: R) -> impl Read + 'a {
        struct Cancellable<'a, R> {
            capture: &'a Capture,
            inner: R,
        }

        impl<R: Read> Read for Cancellable<'_, R> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if self.capture.stopped() {
                    return Ok(0);
                }
                self.inner.read(buf)
            }
        }

        Cancellable {
            capture: self,
            inner: reader,
        }
    }

    pub(crate) fn error(&self, path: Option<&Path>, error: impl Display) {
        let count = self.progress.errors.fetch_add(1, Relaxed);
        if count < MAX_SHOWN_ERRORS {
            let text = match path {
                Some(path) => format!("{}: {error}", path.display()),
                None => error.to_string(),
            };
            let mut end = text.len().min(MAX_LINE_BYTES);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            self.send(Event::Error(text[..end].to_owned()));
        }
    }

    pub(crate) fn line(
        &self,
        path: &Path,
        number: u64,
        bytes: &[u8],
        ranges: Option<&[Range<usize>]>,
        replacement: Option<&[u8]>,
    ) {
        let size = size_of::<Line>()
            + path.as_os_str().len()
            + bytes.len()
            + ranges.map_or(0, std::mem::size_of_val)
            + replacement.map_or(0, <[u8]>::len);
        if self.rows.fetch_add(1, Relaxed) >= MAX_ROWS
            || self.bytes.fetch_add(size, Relaxed) + size > MAX_BYTES
        {
            self.progress.limited.store(true, Relaxed);
            return;
        }

        self.send(Event::Line(Line {
            path: path.to_owned(),
            number,
            bytes: bytes.to_vec(),
            ranges: ranges.map(<[_]>::to_vec),
            replacement: replacement.map(<[_]>::to_vec),
        }));
    }

    fn send(&self, event: Event) {
        if self.sender.send(event).is_err() {
            self.progress.cancelled.store(true, Relaxed);
        }
    }
}
