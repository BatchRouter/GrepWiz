use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::tempdir;

fn grep() -> Command {
    Command::new(env!("CARGO_BIN_EXE_grepwiz"))
}

fn json(output: &Output) -> Vec<Value> {
    assert!(output.stderr.is_empty(), "{:?}", output.stderr);
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn pipe(args: &[&str], input: &[u8]) -> Output {
    let mut child = grep()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn piped_stdin_finds_crlf_lines_and_reports_utf8_byte_ranges() {
    let output = pipe(&["--json", r"\d+$"], "é42\r\nnext\r\nï7".as_bytes());
    assert_eq!(output.status.code(), Some(0));
    let records = json(&output);
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["path"], "-");
    assert_eq!(records[0]["line_number"], 1);
    assert_eq!(records[0]["text"], "é42");
    assert_eq!(
        records[0]["submatches"],
        serde_json::json!([{"start":2,"end":4}])
    );
    assert_eq!(records[1]["line_number"], 3);
    assert_eq!(records[1]["text"], "ï7");
}

#[test]
fn directory_rules_collect_overlapping_context_once() {
    let fixture = tempdir().unwrap();
    fs::create_dir(fixture.path().join(".git")).unwrap();
    for (name, data) in [
        (".gitignore", "ignored.*\n"),
        ("targets.txt", "before\nMATCH\nbetween\nmatch\nafter\n"),
        ("ignored.txt", "match\n"),
        (".hidden.txt", "match\n"),
        ("targets.md", "match\n"),
        ("binary.txt", "\0match\n"),
    ] {
        fs::write(fixture.path().join(name), data).unwrap();
    }
    let output = grep()
        .args([
            "--json",
            "-i",
            "-C",
            "1",
            "-g",
            "*.txt",
            "-g",
            "!ignored.*",
            "match",
        ])
        .arg(fixture.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let records = json(&output);
    assert_eq!(records.len(), 6);
    let expected = ["context", "match", "context", "match", "context"];
    for (index, record) in records
        .iter()
        .filter(|record| path_ends(record, "targets.txt"))
        .enumerate()
    {
        assert_eq!(record["type"], expected[index]);
        assert_eq!(record["line_number"], index + 1);
    }
    assert!(
        records
            .iter()
            .any(|record| path_ends(record, ".hidden.txt"))
    );
    assert!(
        !records
            .iter()
            .any(|record| path_ends(record, "ignored.txt"))
    );

    let ignored = grep()
        .args(["--json", "match"])
        .arg(fixture.path())
        .output()
        .unwrap();
    assert_eq!(json(&ignored).len(), 2);
    let opts = grep()
        .args(["--json", "--hidden", "--no-ignore", "match"])
        .arg(fixture.path())
        .output()
        .unwrap();
    let records = json(&opts);
    assert!(
        records
            .iter()
            .any(|record| path_ends(record, ".hidden.txt"))
    );
    assert!(
        records
            .iter()
            .any(|record| path_ends(record, "ignored.txt"))
    );
}

fn path_ends(record: &Value, suffix: &str) -> bool {
    record["path"]
        .as_str()
        .is_some_and(|path| Path::new(path).ends_with(suffix))
}

#[test]
fn previews_repeated_captures_without_editing_input() {
    let fixture = tempdir().unwrap();
    let source = fixture.path().join("source.txt");
    let original = "id=42; id=17\r\n";
    fs::write(&source, original).unwrap();
    let output = grep()
        .args([
            "--json",
            "--replace",
            "$${number}:${number}",
            r"id=(?P<number>\d+)",
        ])
        .arg(&source)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let records = json(&output);
    assert_eq!(records[0]["text"], "id=42; id=17");
    assert_eq!(
        records[0]["submatches"],
        serde_json::json!([{"start":0,"end":5}, {"start":7,"end":12}])
    );
    assert_eq!(records[0]["replacement"], "${number}:42; ${number}:17");
    assert_eq!(fs::read_to_string(source).unwrap(), original);

    let output = pipe(
        &["-F", "--json", "--replace", "$1", "a.b", "-"],
        b"a.b axb\n",
    );
    let records = json(&output);
    assert_eq!(records[0]["replacement"], "$1 axb");
}

#[test]
fn limit_counts_matching_lines_and_stops_before_after_context() {
    let output = pipe(
        &["--json", "-C", "1", "--max-matches", "2", "hit", "-"],
        b"before\nhit hit\nnext\nhit\nnever\nhit\n",
    );
    assert_eq!(output.status.code(), Some(0));
    let records = json(&output);
    assert_eq!(records.len(), 4);
    assert_eq!(records[1]["submatches"].as_array().unwrap().len(), 2);
    assert_eq!(records[3]["line_number"], 4);
}

#[test]
fn no_match_and_search_errors_have_distinct_statuses() {
    let output = pipe(&["--json", "absent", "-"], b"hello\n");
    assert_eq!(output.status.code(), Some(1));
    assert!(json(&output).is_empty());

    let fixture = tempdir().unwrap();
    let missing = fixture.path().join("missing.txt");
    let source = fixture.path().join("source.txt");
    fs::write(&source, "hello\n").unwrap();
    let output = grep()
        .args(["--json", "hello"])
        .arg(&missing)
        .arg(&source)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let records = json(&output);
    assert_eq!(records[0]["type"], "error");
    assert_eq!(records[0]["path"].as_str(), missing.to_str());
    assert_eq!(records[1]["type"], "match");

    let output = pipe(&["--json", "[", "-"], b"");
    assert_eq!(output.status.code(), Some(2));
    let records = json(&output);
    assert_eq!(records[0]["type"], "error");
    assert!(records[0]["path"].is_null());
}

#[test]
fn bom_and_invalid_utf8_have_defined_offset_bases() {
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend("éz\r\n".encode_utf16().flat_map(u16::to_le_bytes));
    let output = pipe(&["--json", "z", "-"], &utf16);
    let records = json(&output);
    assert_eq!(records[0]["text"], "éz");
    assert_eq!(
        records[0]["submatches"],
        serde_json::json!([{"start":2,"end":3}])
    );
    assert!(records[0].get("bytes_base64").is_none());

    let output = pipe(&["--json", "z", "-"], b"\xFFz\n");
    let records = json(&output);
    assert_eq!(records[0]["text"], "�z");
    assert_eq!(records[0]["bytes_base64"], "/3o=");
    assert_eq!(
        records[0]["submatches"],
        serde_json::json!([{"start":1,"end":2}])
    );
}

#[test]
fn rejects_explicit_input_that_is_also_stdout() {
    let fixture = tempdir().unwrap();
    let source = fixture.path().join("source.txt");
    fs::write(&source, "hello\n").unwrap();
    let append = fs::OpenOptions::new().append(true).open(&source).unwrap();
    let output = grep()
        .arg("hello")
        .arg(&source)
        .stdout(append)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("input is also the output file"));
    assert_eq!(fs::read_to_string(source).unwrap(), "hello\n");
}

#[test]
fn redirected_input_conflicts_do_not_append_matches_or_json_errors() {
    let fixture = tempdir().unwrap();
    let source = fixture.path().join("source.txt");
    for stdin in [true, false] {
        for json in [true, false] {
            fs::write(&source, "hello\n").unwrap();
            let append = fs::OpenOptions::new().append(true).open(&source).unwrap();
            let mut command = grep();
            if json {
                command.arg("--json");
            }
            // Bound the old behavior too, even if a reader sees its own output.
            command.args(["--max-matches", "2", "hello"]);
            if stdin {
                command.arg("-").stdin(fs::File::open(&source).unwrap());
            } else {
                command.arg(&source);
            }
            let output = command.stdout(append).output().unwrap();
            assert_eq!(output.status.code(), Some(2));
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("input is also the output file")
            );
            assert_eq!(fs::read_to_string(&source).unwrap(), "hello\n");
        }
    }
}

#[test]
fn redirect_conflicts_are_checked_before_other_inputs_and_json_diagnostics() {
    let fixture = tempdir().unwrap();
    let source = fixture.path().join("source.txt");
    let other = fixture.path().join("other.txt");
    fs::write(&source, "original\n").unwrap();
    fs::write(&other, "hello\n").unwrap();
    for pattern in ["hello", "["] {
        let append = fs::OpenOptions::new().append(true).open(&source).unwrap();
        let output = grep()
            .args(["--json", pattern])
            .arg(&other)
            .arg(&source)
            .stdout(append)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("input is also the output file"));
        assert_eq!(fs::read_to_string(&source).unwrap(), "original\n");
    }
}

#[test]
fn null_stdin_defaults_to_the_current_directory() {
    let fixture = tempdir().unwrap();
    fs::write(fixture.path().join("source.txt"), "hello\n").unwrap();
    let output = grep()
        .args(["--json", "hello"])
        .stdin(Stdio::null())
        .current_dir(fixture.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(path_ends(&json(&output)[0], "source.txt"));
}

#[cfg(unix)]
#[test]
fn traversal_skips_symlinks_but_follows_the_ones_named() {
    use std::os::unix::fs::symlink;

    let fixture = tempdir().unwrap();
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("outside.txt"), "hello\n").unwrap();
    symlink(outside.path(), fixture.path().join("outside")).unwrap();
    fs::write(fixture.path().join("inside.txt"), "hello\n").unwrap();
    let output = grep()
        .args(["--json", "hello"])
        .arg(fixture.path())
        .output()
        .unwrap();
    let records = json(&output);
    assert_eq!(records.len(), 1);
    assert!(path_ends(&records[0], "inside.txt"));

    for named in ["outside", "outside/", "outside/outside.txt"] {
        let output = grep()
            .args(["--json", "hello"])
            .arg(fixture.path().join(named))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{named}");
        assert!(path_ends(&json(&output)[0], "outside.txt"), "{named}");
    }
    let link = fixture.path().join("file-link");
    symlink(outside.path().join("outside.txt"), &link).unwrap();
    let output = grep().args(["--json", "hello"]).arg(link).output().unwrap();
    assert!(path_ends(&json(&output)[0], "file-link"));
}

#[cfg(unix)]
#[test]
fn reads_a_pipe_named_as_a_path() {
    let output = pipe(&["--json", "hello", "/dev/stdin"], b"hello\n");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(json(&output)[0]["path"], "/dev/stdin");
}

#[test]
fn redirected_lines_keep_bytes_that_are_not_utf8() {
    let fixture = tempdir().unwrap();
    fs::write(fixture.path().join("latin1.txt"), b"M\xfcnchen\n").unwrap();
    let output = grep()
        .args(["--replace", "Muc", "nchen", "latin1.txt"])
        .current_dir(fixture.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout,
        b"latin1.txt:1:M\xfcnchen\nlatin1.txt:1 => M\xfcMuc\n"
    );
}

// The standard macOS filesystem rejects invalid UTF-8 filenames at creation.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn redirected_paths_keep_bytes_that_are_not_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let fixture = tempdir().unwrap();
    let name = OsStr::from_bytes(b"nonutf-\xFF");
    fs::write(fixture.path().join(name), "hello\n").unwrap();
    let output = grep()
        .arg("hello")
        .arg(name)
        .current_dir(fixture.path())
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"nonutf-\xFF:1:hello\n");
}

#[test]
fn an_unusable_ignore_rule_warns_without_failing() {
    let fixture = tempdir().unwrap();
    fs::write(fixture.path().join(".ignore"), "{a\n").unwrap();
    fs::create_dir(fixture.path().join("sub")).unwrap();
    fs::write(fixture.path().join("sub/targets.txt"), "hello\n").unwrap();
    // The ignore file in the searched folder, then the same one above it.
    for root in [fixture.path().to_path_buf(), fixture.path().join("sub")] {
        let output = grep().arg("hello").arg(root).output().unwrap();
        assert_eq!(output.status.code(), Some(0));
        assert!(String::from_utf8_lossy(&output.stderr).contains(".ignore"));
    }
}

// The standard macOS filesystem rejects invalid UTF-8 filenames at creation.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn traversal_reports_non_unicode_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let fixture = tempdir().unwrap();
    fs::write(
        fixture.path().join(OsStr::from_bytes(b"nonutf-\xFF")),
        "hello\n",
    )
    .unwrap();
    let output = grep()
        .args(["--json", "hello"])
        .arg(fixture.path())
        .output()
        .unwrap();
    let records = json(&output);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["path_encoding"], "unix-bytes");
    assert!(records[0]["path_bytes_base64"].is_string());
}

#[test]
fn short_command_preserves_default_stdin_and_no_argument_usage() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_gwz"))
        .args(["--json", "--", "desktop"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"desktop\nother\n")
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(json(&result)[0]["text"], "desktop");

    let empty = Command::new(env!("CARGO_BIN_EXE_gwz")).output().unwrap();
    assert_eq!(empty.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&empty.stderr).contains("Usage: gwz"));
    let desktop = Command::new(env!("CARGO_BIN_EXE_gwz"))
        .args(["desktop", "--help"])
        .output()
        .unwrap();
    assert!(desktop.status.success());
    assert!(String::from_utf8_lossy(&desktop.stdout).contains("Usage: gwz desktop"));
}
