use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;

use clap::{CommandFactory, FromArgMatches, Parser, value_parser};
use grep_matcher::LineTerminator;
use grep_regex::RegexMatcherBuilder;
use grep_searcher::{BinaryDetection, SearcherBuilder};
use ignore::overrides::{Override, OverrideBuilder};
use ignore::{WalkBuilder, WalkState};
use same_file::Handle;

#[cfg(feature = "desktop")]
mod desktop;

mod output;
mod search;

use output::Output;
use search::Worker;

#[derive(Parser)]
#[command(
    version,
    about,
    after_help = "Exit codes: 0 match, 1 no match, 2 error."
)]
pub(crate) struct Args {
    /// A Rust regular expression, or literal text with --literal
    pattern: String,

    /// Files and directories to search, or '-' for standard input
    #[arg(value_name = "PATH")]
    paths: Vec<PathBuf>,

    /// Match the pattern as literal text
    #[arg(short = 'F', long)]
    literal: bool,

    /// Ignore case when matching
    #[arg(short = 'i', long)]
    ignore_case: bool,

    /// Show N lines before and after each match
    #[arg(short = 'C', long, value_name = "N", default_value_t = 0)]
    context: usize,

    /// Show N lines before each match, overriding --context on this side
    #[arg(short = 'B', long, value_name = "N")]
    before_context: Option<usize>,

    /// Show N lines after each match, overriding --context on this side
    #[arg(short = 'A', long, value_name = "N")]
    after_context: Option<usize>,

    /// Include a glob or exclude it with '!'; repeat to combine globs
    #[arg(short = 'g', long, value_name = "PATTERN")]
    glob: Vec<String>,

    /// Include hidden files and directories when walking
    #[arg(long)]
    hidden: bool,

    /// Turn off ignore-file rules when walking
    #[arg(long)]
    no_ignore: bool,

    /// Preview a replacement on matching lines; files are never modified
    #[arg(long, value_name = "TEMPLATE", allow_hyphen_values = true)]
    replace: Option<String>,

    /// Emit one JSON object per line. Output file conflicts go to stderr
    #[arg(long)]
    json: bool,

    /// Stop after N matching lines across all inputs
    #[arg(long, value_name = "N", value_parser = value_parser!(u64).range(1..))]
    max_matches: Option<u64>,

    /// Set traversal and search workers (1–256; default up to 8)
    #[arg(long, value_name = "N", value_parser = value_parser!(u16).range(1..=256))]
    threads: Option<u16>,
}

/// Run the terminal command with the selected executable name.
pub fn cli(command: &'static str) -> ExitCode {
    let mut args = std::env::args_os();
    if let Some(program) = args.next()
        && args.next().is_none()
        && desktop_name(&program)
    {
        return launch_desktop(Vec::new());
    }
    let extra = if command == "gwz" {
        "\n\nRun \"gwz desktop [PATH...]\" to open GrepWiz. Use \"gwz -- desktop\" to search for desktop."
    } else {
        ""
    };
    let matches = Args::command()
        .name(command)
        .bin_name(command)
        .after_help(format!("Exit codes: 0 match, 1 no match, 2 error.{extra}"))
        .get_matches();
    let mut args = Args::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let output = Output::new(command, args.json, args.max_matches);
    if args.paths.is_empty() {
        let default_path = if grep_cli::is_readable_stdin() {
            "-"
        } else {
            "."
        };
        args.paths.push(default_path.into());
    }
    if let Err(error) = run(&args, &output) {
        output.error(None, error);
    }
    output.finish()
}

/// Run the short-form executable, including its explicit desktop entry point.
pub fn gwz() -> ExitCode {
    let mut args = std::env::args_os();
    args.next();
    if args.next().is_some_and(|arg| arg == "desktop") {
        #[derive(Parser)]
        #[command(name = "gwz desktop", about = "Open GrepWiz")]
        struct DesktopArgs {
            /// Search roots to populate before opening the window
            #[arg(value_name = "PATH")]
            paths: Vec<PathBuf>,
        }
        let args = DesktopArgs::parse_from(std::iter::once("gwz desktop".into()).chain(args));
        return launch_desktop(args.paths);
    }
    cli("gwz")
}

fn desktop_name(program: &OsStr) -> bool {
    Path::new(program)
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| {
            name.eq_ignore_ascii_case("grepwiz-desktop")
                || name.eq_ignore_ascii_case("grepwiz-desktop.exe")
        })
}

#[cfg(feature = "desktop")]
fn launch_desktop(paths: Vec<PathBuf>) -> ExitCode {
    match desktop::launch(paths) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gwz: could not open GrepWiz: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(not(feature = "desktop"))]
fn launch_desktop(_: Vec<PathBuf>) -> ExitCode {
    eprintln!("gwz: this build has no desktop support");
    ExitCode::from(2)
}

fn run(args: &Args, output: &Output) -> Result<(), Box<dyn std::error::Error>> {
    let stdout_file = output
        .is_terminal()
        .then(Handle::stdout)
        .and_then(Result::ok)
        .filter(|handle| {
            handle
                .as_file()
                .metadata()
                .is_ok_and(|metadata| metadata.is_file())
        });

    // Check all regular inputs before writing any matches or JSON errors.
    // Named pipes must only be opened by the reader, never by this preflight.
    if let Some(stdout) = &stdout_file {
        for path in &args.paths {
            let input = if path == Path::new("-") {
                Handle::stdin()
            } else if path.is_file() {
                Handle::from_path(path)
            } else {
                continue;
            };
            if input.is_ok_and(|input| &input == stdout) {
                output.input_conflict(path);
                return Ok(());
            }
        }
    }

    let matcher = RegexMatcherBuilder::new()
        .case_insensitive(args.ignore_case)
        .fixed_strings(args.literal)
        .crlf(true)
        .multi_line(true)
        .ban_byte(Some(0))
        .build(&args.pattern)?;
    let searcher = SearcherBuilder::new()
        .line_terminator(LineTerminator::crlf())
        .binary_detection(BinaryDetection::quit(0))
        .before_context(args.before_context.unwrap_or(args.context))
        .after_context(args.after_context.unwrap_or(args.context))
        .heap_limit(Some(64 * 1024 * 1024))
        .build();
    let mut worker = Worker::new(&matcher, searcher, args, output);
    let overrides = if args.glob.is_empty() {
        Override::empty()
    } else {
        build_overrides(&std::env::current_dir()?, &args.glob)?
    };
    let mut dirs = Vec::new();
    let mut stdin_searched = false;
    for path in &args.paths {
        if output.search_stopped() {
            break;
        }
        if path == Path::new("-") {
            if output.is_terminal() && !stdin_searched {
                worker.reader(path, io::stdin().lock(), true);
                stdin_searched = true;
            }
            continue;
        }
        // A link or pipe that the user names is followed, as grep does. Links
        // found inside folders are not.
        match path.metadata() {
            Ok(metadata) if metadata.is_dir() => dirs.push(path.components().collect::<PathBuf>()),
            Ok(_) => worker.explicit_file(path, stdout_file.as_ref()),
            Err(error) => output.error(Some(path), error),
        }
    }

    if !output.is_terminal() {
        // Anchor desktop filters to each root the user chose in the window.
        for dir in &dirs {
            if output.search_stopped() {
                break;
            }
            let overrides = build_overrides(dir, &args.glob)?;
            walk(args, output, &mut worker, dir, &[], overrides);
        }
    } else if let Some((first, rest)) = dirs.split_first().filter(|_| !output.search_stopped()) {
        walk(args, output, &mut worker, first, rest, overrides);
    }
    Ok(())
}

fn build_overrides(root: &Path, globs: &[String]) -> Result<Override, ignore::Error> {
    let mut builder = OverrideBuilder::new(root);
    for glob in globs {
        builder.add(glob)?;
    }
    builder.build()
}

fn walk(
    args: &Args,
    output: &Output,
    worker: &mut Worker<'_>,
    root: &Path,
    rest: &[PathBuf],
    overrides: Override,
) {
    let threads = args
        .threads
        .map(usize::from)
        .unwrap_or_else(|| thread::available_parallelism().map_or(1, |count| count.get().min(8)));
    let mut walker = WalkBuilder::new(root);
    for path in rest {
        walker.add(path);
    }
    walker
        .threads(threads)
        .hidden(!args.hidden)
        .ignore(!args.no_ignore)
        .git_ignore(!args.no_ignore)
        .git_global(!args.no_ignore)
        .git_exclude(!args.no_ignore)
        .follow_links(false)
        .skip_stdout(output.is_terminal())
        .overrides(overrides);
    // The global limit also bounds the context emitted by the final match.
    if threads == 1 || args.max_matches.is_some() {
        for entry in walker.build() {
            if worker.walk_entry(entry) == WalkState::Quit {
                break;
            }
        }
    } else {
        walker.build_parallel().run(|| {
            let mut worker = worker.fork();
            Box::new(move |entry| worker.walk_entry(entry))
        });
    }
}
