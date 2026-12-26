mod capture;
mod view;

use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf, absolute};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use eframe::egui::{self, Context, Ui};
use wiz_ui::Product;

pub(crate) use capture::{Capture, MAX_LINE_BYTES};
use capture::{Event, Line, Progress};

use crate::{Args, output::Output, run};

const PRODUCT: Product = Product::GrepWiz;
const MAX_TEMPLATE_BYTES: usize = 1_024;

pub(crate) fn launch(paths: Vec<PathBuf>) -> Result<(), String> {
    let icon: &[u8; 64 * 64 * 4] = include_bytes!("../assets/grepwiz.rgba");
    wiz_ui::start::run(
        "GrepWiz",
        eframe::NativeOptions {
            viewport: wiz_ui::frameless(egui::ViewportBuilder::default())
                .with_icon(egui::IconData {
                    rgba: icon.to_vec(),
                    width: 64,
                    height: 64,
                })
                .with_app_id("com.batchrouter.GrepWiz")
                .with_inner_size([1150.0, 770.0])
                .with_min_inner_size([650.0, 560.0]),
            ..Default::default()
        },
        Box::new(move |creation| {
            wiz_ui::configure_product(&creation.egui_ctx, PRODUCT);
            let mut app = Desktop::default();
            for path in paths {
                app.form.add_path(path);
            }
            app.focus_pattern = true;
            Ok(Box::new(app))
        }),
    )
}

#[derive(Default)]
struct SearchForm {
    pattern: String,
    paths: Vec<PathBuf>,
    path_input: String,
    globs: String,
    literal: bool,
    ignore_case: bool,
    hidden: bool,
    no_ignore: bool,
    context: usize,
    preview: bool,
    replacement: String,
}

impl SearchForm {
    fn add_path(&mut self, path: PathBuf) {
        let path = absolute(&path).unwrap_or(path);
        if !self.paths.contains(&path) {
            self.paths.push(path);
        }
    }

    fn args(&self) -> Result<Args, String> {
        if self.pattern.is_empty() {
            return Err("Enter a search pattern.".into());
        }
        if self.preview && self.replacement.len() > MAX_TEMPLATE_BYTES {
            return Err(format!(
                "Use a replacement template of at most {MAX_TEMPLATE_BYTES} bytes."
            ));
        }

        Ok(Args {
            pattern: self.pattern.clone(),
            paths: if self.paths.is_empty() {
                vec![
                    std::env::current_dir()
                        .map_err(|error| format!("Could not find the current folder: {error}"))?,
                ]
            } else {
                self.paths.clone()
            },
            literal: self.literal,
            ignore_case: self.ignore_case,
            context: self.context,
            before_context: None,
            after_context: None,
            glob: self
                .globs
                .lines()
                .filter(|glob| !glob.is_empty())
                .map(str::to_owned)
                .collect(),
            hidden: self.hidden,
            no_ignore: self.no_ignore,
            replace: self.preview.then(|| self.replacement.clone()),
            json: false,
            max_matches: None,
            threads: Some(1),
        })
    }
}

struct SearchJob {
    receiver: Receiver<Event>,
    worker: thread::JoinHandle<()>,
}

#[derive(Default)]
struct Desktop {
    form: SearchForm,
    search: Option<SearchJob>,
    progress: Option<Arc<Progress>>,
    rows: Arc<Vec<Line>>,
    matches: usize,
    errors: Vec<String>,
    selected: Option<usize>,
    scroll_to_selection: bool,
    query: Option<String>,
    result_generation: u64,
    roots_open: bool,
    filters_open: bool,
    errors_open: bool,
    appearance: Option<wiz_ui::settings::SettingsState>,
    appearance_error: Option<String>,
    focus_pattern: bool,
    message: Option<(String, bool)>,
    export: Option<Receiver<Result<PathBuf, String>>>,
    reveal: Option<Receiver<Result<(), String>>>,
}

impl Desktop {
    fn search(&mut self, ctx: &Context) {
        if self.search.is_some() {
            return;
        }

        let args = match self.form.args() {
            Ok(args) => args,
            Err(error) => {
                self.message = Some((error, true));
                return;
            }
        };
        let (sender, receiver) = mpsc::sync_channel(64);
        let progress = Arc::new(Progress::default());
        let search_progress = Arc::clone(&progress);
        let query = args.pattern.clone();
        let wake = ctx.clone();
        let worker = thread::Builder::new()
            .name("grepwiz-search".into())
            .spawn(move || {
                let output =
                    Output::capture(Capture::new(sender, search_progress), args.max_matches);
                if let Err(error) = run(&args, &output) {
                    output.error(None, error);
                }
                drop(output);
                wake.request_repaint();
            });
        let worker = match worker {
            Ok(worker) => worker,
            Err(error) => {
                self.message = Some((format!("Could not start the search: {error}"), true));
                return;
            }
        };
        self.search = Some(SearchJob { receiver, worker });
        self.progress = Some(progress);
        self.rows = Arc::default();
        self.matches = 0;
        self.selected = None;
        self.scroll_to_selection = false;
        self.errors.clear();
        self.message = None;
        self.query = Some(query);
        self.result_generation = self.result_generation.wrapping_add(1);
    }

    fn cancel(&self) {
        if self.search.is_some()
            && let Some(progress) = &self.progress
        {
            progress.cancelled.store(true, Relaxed);
        }
    }

    fn drain(&mut self, ctx: &Context) {
        if let Some(search) = &self.search {
            let mut finished = false;
            // Keep each UI pass bounded when a search produces results quickly.
            for _ in 0..256 {
                match search.receiver.try_recv() {
                    Ok(Event::Line(line)) => {
                        if line.ranges.is_some() {
                            self.matches += 1;
                            self.selected.get_or_insert(self.rows.len());
                        }
                        Arc::get_mut(&mut self.rows)
                            .expect("only completed searches can be exported")
                            .push(line);
                    }
                    Ok(Event::Error(error)) => self.errors.push(error),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        finished = search.worker.is_finished();
                        break;
                    }
                }
            }

            if finished {
                let search = self.search.take().expect("active search");
                if search.worker.join().is_err() {
                    self.message = Some(("The search worker stopped unexpectedly.".into(), true));
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(32));
            }
        }

        if let Some(result) = take_result(&mut self.export) {
            self.message = Some(match result {
                Ok(path) => (format!("Exported results to {}", path.display()), false),
                Err(error) => (error, true),
            });
        }
        if let Some(Err(error)) = take_result(&mut self.reveal) {
            self.message = Some((error, true));
        }
    }

    fn export(&mut self, ctx: &Context) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export search results as a new file")
            .add_filter("JSON Lines", &["jsonl"])
            .set_file_name("grepwiz-results.jsonl")
            .save_file()
        else {
            return;
        };
        let lines = Arc::clone(&self.rows);
        match spawn_action("grepwiz-export", ctx, move || {
            export_new(&path, &lines)
                .map_err(|error| format!("Could not export to {}: {error}", path.display()))?;
            Ok(path)
        }) {
            Ok(receiver) => self.export = Some(receiver),
            Err(error) => self.message = Some((format!("Could not start export: {error}"), true)),
        }
    }

    fn reveal(&mut self, ctx: &Context, file: PathBuf) {
        let result = spawn_action("grepwiz-folder", ctx, move || {
            reveal_folder(&file)
                .map_err(|error| format!("Could not show {}: {error}", file.display()))
        });
        match result {
            Ok(receiver) => self.reveal = Some(receiver),
            Err(error) => {
                self.message = Some((format!("Could not start the file manager: {error}"), true))
            }
        }
    }

    fn select_match(&mut self, backwards: bool) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        let current = self
            .selected
            .unwrap_or(if backwards { 0 } else { count - 1 });
        let next = if backwards {
            (0..current)
                .rev()
                .chain((current..count).rev())
                .find(|&index| self.rows[index].ranges.is_some())
        } else {
            ((current + 1)..count)
                .chain(0..=current)
                .find(|&index| self.rows[index].ranges.is_some())
        };
        if let Some(index) = next {
            self.selected = Some(index);
            self.scroll_to_selection = true;
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.drain(ui.ctx());
        self.show(ui);
    }
}

fn spawn_action<T: Send + 'static>(
    name: &str,
    ctx: &Context,
    action: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> io::Result<Receiver<Result<T, String>>> {
    let (sender, receiver) = mpsc::channel();
    let wake = ctx.clone();
    thread::Builder::new().name(name.into()).spawn(move || {
        let _ = sender.send(action());
        wake.request_repaint();
    })?;
    Ok(receiver)
}

fn take_result<T>(job: &mut Option<Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
    let result = match job.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err("The operation stopped unexpectedly.".into()),
    };
    *job = None;
    Some(result)
}

fn export_new(path: &Path, lines: &[Line]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let builder = &mut tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Temporary files are private by default. Let the umask decide, as for
        // any other new file.
        builder.permissions(std::fs::Permissions::from_mode(0o666));
    }
    let mut temporary = builder.tempfile_in(dir)?;
    {
        let mut writer = BufWriter::new(temporary.as_file_mut());
        for line in lines {
            line.write_json(&mut writer)?;
        }
        writer.flush()?;
    }
    temporary.as_file().sync_all()?;
    temporary
        .persist_noclobber(path)
        .map_err(|error| error.error)?;
    Ok(())
}

fn reveal_folder(file: &Path) -> io::Result<()> {
    let folder = file
        .parent()
        .filter(|folder| folder.is_dir())
        .ok_or_else(|| io::Error::other("the folder no longer exists or cannot be accessed"))?;
    // Asked to select a file that is gone, Explorer opens an unrelated folder.
    if cfg!(any(windows, target_os = "macos")) && !file.exists() {
        return Err(io::Error::other("the file no longer exists"));
    }
    let mut opener = folder_command(&absolute(file)?, &absolute(folder)?)?;
    let status = opener.status()?;
    // Explorer can return 1 when it hands the request to an existing process.
    if status.success() || (cfg!(target_os = "windows") && status.code() == Some(1)) {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the file manager exited with {status}"
    )))
}

#[cfg(windows)]
fn folder_command(file: &Path, _: &Path) -> io::Result<Command> {
    use std::os::windows::{ffi::OsStrExt, process::CommandExt};

    // Win32 forbids quotes in names, but a foreign filesystem may contain one.
    if file
        .as_os_str()
        .encode_wide()
        .any(|unit| unit == u16::from(b'"'))
    {
        return Err(io::Error::other("the path contains a quote"));
    }
    // Explorer splits unquoted arguments at commas. Selecting the file also
    // avoids opening a program that has the folder's name.
    let mut argument = std::ffi::OsString::from("/select,\"");
    argument.push(file);
    argument.push("\"");
    let mut command = Command::new(explorer_path()?);
    command.raw_arg(argument);
    Ok(command)
}

#[cfg(windows)]
fn explorer_path() -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;

    // A bare name would find a file beside GrepWiz before the real Explorer.
    let mut buffer = vec![0u16; 260];
    loop {
        // SAFETY: the buffer is writable for the length passed with it.
        let length = unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) }
            as usize;
        if length == 0 {
            return Err(io::Error::last_os_error());
        }
        if length < buffer.len() {
            let windows = std::ffi::OsString::from_wide(&buffer[..length]);
            return Ok(PathBuf::from(windows).join("explorer.exe"));
        }
        buffer.resize(length + 1, 0);
    }
}

#[cfg(target_os = "macos")]
fn folder_command(file: &Path, _: &Path) -> io::Result<Command> {
    // Opening the folder would launch it if it is an application bundle.
    let mut command = Command::new("/usr/bin/open");
    command.arg("-R").arg(file);
    Ok(command)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn folder_command(_: &Path, folder: &Path) -> io::Result<Command> {
    let mut command = Command::new("xdg-open");
    command.arg(folder);
    Ok(command)
}

#[cfg(test)]
mod tests;
