use std::fs;
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc;

use eframe::egui;
use tempfile::tempdir;

use super::{Capture, Desktop, Event, PRODUCT, Progress, SearchForm, export_new};
use crate::{desktop_name, output::Output, run};

#[test]
fn desktop_uses_the_engine_and_exports_context_and_captures() {
    let dir = tempdir().unwrap();
    let roots = [dir.path().join("first"), dir.path().join("second")];
    let content = "before\r\nState: Ready\r\nafter";
    for root in &roots {
        fs::create_dir_all(root.join("included")).unwrap();
        fs::write(root.join("included/config.txt"), content).unwrap();
        fs::write(root.join("ignored.txt"), "State: ready").unwrap();
    }
    let form = SearchForm {
        pattern: "state: (?P<status>ready)$".into(),
        paths: roots.to_vec(),
        globs: "/included/*.txt".into(),
        context: 1,
        ignore_case: true,
        preview: true,
        replacement: "Next: ${status}".into(),
        ..SearchForm::default()
    };
    let args = form.args().unwrap();
    let (sender, receiver) = mpsc::sync_channel(64);
    let progress = Arc::<Progress>::default();
    let output = Output::capture(Capture::new(sender, Arc::clone(&progress)), None);
    run(&args, &output).unwrap();
    drop(output);
    assert_eq!(progress.files.load(Relaxed), 2);
    let lines: Vec<_> = receiver
        .into_iter()
        .map(|event| match event {
            Event::Line(line) => line,
            Event::Error(error) => panic!("{error}"),
        })
        .collect();
    assert_eq!(lines.len(), 6);
    assert_eq!(lines[0].number, 1);
    assert!(lines[0].ranges.is_none());
    assert_eq!(lines[1].number, 2);
    let ranges = lines[1].ranges.as_deref().unwrap();
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0], 0..12);
    assert_eq!(lines[1].replacement.as_deref(), Some(&b"Next: Ready"[..]));
    assert_eq!(
        lines[1].location(),
        format!("{}:2:1", lines[1].path.display())
    );

    let export = dir.path().join("matches.jsonl");
    export_new(&export, &lines).unwrap();
    let jsonl = fs::read_to_string(&export).unwrap();
    let records: Vec<serde_json::Value> = jsonl
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(records[0]["type"], "context");
    assert_eq!(records[1]["replacement"], "Next: Ready");
    assert!(export_new(&export, &[]).is_err());
    assert_eq!(fs::read_to_string(&export).unwrap(), jsonl);
    for root in &roots {
        assert_eq!(
            fs::read_to_string(root.join("included/config.txt")).unwrap(),
            content
        );
    }
}

#[test]
fn capture_stops_at_its_bound_and_cancel_prevents_further_reads() {
    let (sender, receiver) = mpsc::sync_channel(super::capture::MAX_ROWS);
    let progress = Arc::<Progress>::default();
    let capture = Capture::new(sender, Arc::clone(&progress));
    for _ in 0..=super::capture::MAX_ROWS {
        capture.line(std::path::Path::new("source.txt"), 1, b"ready", None, None);
    }
    assert!(capture.stopped());
    assert_eq!(receiver.try_iter().count(), super::capture::MAX_ROWS);
    progress.limited.store(false, Relaxed);
    let mut reader = capture.reader(&b"unread content"[..]);
    progress.cancelled.store(true, Relaxed);
    let mut bytes = Vec::new();
    assert_eq!(reader.read_to_end(&mut bytes).unwrap(), 0);
}

#[test]
fn launcher_name_matches_its_packaged_alias_only() {
    assert!(desktop_name("GrepWiz-Desktop.EXE".as_ref()));
    assert!(desktop_name("launcher/grepwiz-desktop".as_ref()));
    assert!(!desktop_name("grepwiz.exe".as_ref()));
    assert!(!desktop_name("gwz".as_ref()));
}

#[test]
fn desktop_draws_empty_and_error_states_at_narrow_and_wide_sizes() {
    use egui::{Context, Pos2, RawInput, Rect, vec2};

    let context = Context::default();
    wiz_ui::configure_product_local(&context, PRODUCT);
    let mut app = Desktop::default();
    for width in [650.0, 1150.0] {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 630.0))),
            ..RawInput::default()
        };
        let output = context.run_ui(input.clone(), |ui| app.show(ui));
        assert!(!output.shapes.is_empty());
        app.search(&context);
        assert!(app.message.is_some());
        let output = context.run_ui(input, |ui| app.show(ui));
        assert!(!output.shapes.is_empty());
    }
}
