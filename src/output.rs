use std::borrow::Cow;
use std::fmt::Display;
use std::io::{self, BufWriter, Stdout, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;

pub(crate) struct Output {
    pub(crate) json: bool,
    writer: Mutex<BufWriter<Stdout>>,
    matched: AtomicBool,
    failed: AtomicBool,
    stopped: AtomicBool,
    remaining: Option<AtomicU64>,
}

impl Output {
    pub(crate) fn new(json: bool, max_matches: Option<u64>) -> Self {
        Self {
            json,
            writer: Mutex::new(BufWriter::with_capacity(64 * 1024, io::stdout())),
            matched: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            remaining: max_matches.map(AtomicU64::new),
        }
    }

    pub(crate) fn stopped(&self) -> bool {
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

    pub(crate) fn write(&self, bytes: &[u8], flush: bool) {
        if self.stopped() || bytes.is_empty() {
            return;
        }
        let mut writer = self.writer.lock().unwrap();
        if self.stopped() {
            return;
        }
        let mut result = writer.write_all(bytes);
        if flush && result.is_ok() {
            result = writer.flush();
        }
        if let Err(error) = result {
            self.output_error(error);
        }
    }

    pub(crate) fn error(&self, path: Option<&Path>, error: impl Display) {
        self.failed.store(true, Ordering::Relaxed);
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
            let mut stderr = io::stderr().lock();
            match path {
                Some(path) => writeln!(stderr, "grepwiz: {}: {error}", path.display()),
                None => writeln!(stderr, "grepwiz: {error}"),
            }
            .ok();
        }
    }

    pub(crate) fn finish(self) -> ExitCode {
        if !self.stopped() {
            let result = self.writer.lock().unwrap().flush();
            if let Err(error) = result {
                self.output_error(error);
            }
        }
        ExitCode::from(if self.failed.load(Ordering::Relaxed) {
            2
        } else if self.matched.load(Ordering::Relaxed) {
            0
        } else {
            1
        })
    }

    fn output_error(&self, error: io::Error) {
        self.stopped.store(true, Ordering::Relaxed);
        if error.kind() != io::ErrorKind::BrokenPipe {
            self.failed.store(true, Ordering::Relaxed);
            let _ = writeln!(io::stderr().lock(), "grepwiz: stdout: {error}");
        }
    }
}

pub(crate) fn json_line(buffer: &mut Vec<u8>, value: &impl Serialize) {
    // These records contain only strings, integers, ranges and optional fields.
    serde_json::to_writer(&mut *buffer, value).expect("serialize line into memory");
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
