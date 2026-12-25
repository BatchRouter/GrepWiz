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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let usual = export.with_file_name("usual");
        std::fs::File::create(&usual).unwrap();
        let mode = |path| std::fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode(&export), mode(&usual));
        std::fs::remove_file(usual).unwrap();
    }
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

#[test]
fn desktop_search_controls_are_visible_and_clickable_on_first_frame() {
    use egui::{Context, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

    fn visible_label(output: &FullOutput, label: &str) -> Rect {
        let (bounds, clip_rect) = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some((text.visual_bounding_rect(), clipped.clip_rect))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing label {label:?}"));
        assert!(
            clip_rect.expand(0.5).contains_rect(bounds),
            "{label:?} is clipped. Text {bounds:?}, clip {clip_rect:?}"
        );
        bounds
    }

    fn click(ctx: &Context, app: &mut Desktop, input: &RawInput, pos: Pos2) -> FullOutput {
        let mut frame = input.clone();
        frame.events.push(Event::PointerMoved(pos));
        frame.events.push(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        let _ = ctx.run_ui(frame, |ui| app.show(ui));
        let mut frame = input.clone();
        frame.events.push(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        ctx.run_ui(frame, |ui| app.show(ui))
    }

    let fixture = tempdir().unwrap();
    fs::write(fixture.path().join("sample.txt"), "needle").unwrap();

    for width in [650.0, 1150.0] {
        let ctx = Context::default();
        wiz_ui::configure_product_local(&ctx, PRODUCT);
        let mut app = Desktop::default();
        app.form.add_path(fixture.path().into());
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 630.0))),
            ..RawInput::default()
        };
        let first = ctx.run_ui(input.clone(), |ui| app.show(ui));
        let pattern = visible_label(&first, "Regular expression");
        let preview = visible_label(&first, "Preview replacement");
        for label in [
            "Search",
            "Locations",
            "Literal",
            "Ignore case",
            "Filters",
            "Line detail",
        ] {
            visible_label(&first, label);
        }

        let right_edge = egui::pos2(width - 12.0, 500.0);
        let panel = wiz_ui::palette(&ctx).panel;
        assert!(first.shapes.iter().any(|clipped| {
            clipped.clip_rect.contains(right_edge)
                && matches!(&clipped.shape, egui::Shape::Rect(rect)
                    if rect.fill == panel && rect.rect.contains(right_edge))
        }));

        // The areas that resize the window get their real size in the first frame.
        let _ = ctx.run_ui(input.clone(), |ui| app.show(ui));
        let _ = click(&ctx, &mut app, &input, pattern.center());
        let mut typed = input.clone();
        typed.events.push(Event::Text("needle".into()));
        let _ = ctx.run_ui(typed, |ui| app.show(ui));
        assert_eq!(app.form.pattern, "needle");

        let output = click(&ctx, &mut app, &input, preview.center());
        assert!(app.form.preview);
        visible_label(&output, "Replacement");

        let submit = visible_label(&output, "Search");
        let _ = click(&ctx, &mut app, &input, submit.center());
        assert!(app.search.is_some());
        let output = ctx.run_ui(input.clone(), |ui| app.show(ui));
        visible_label(&output, "Cancel");

        let location = visible_label(&output, "Locations");
        let _ = click(&ctx, &mut app, &input, location.center());
        assert!(app.roots_open);
    }
}

#[cfg(windows)]
#[test]
fn explorer_selects_a_quoted_file_and_comes_from_the_windows_directory() {
    use std::path::Path;

    use super::{explorer_path, folder_command};

    let explorer = explorer_path().unwrap();
    assert!(explorer.is_absolute() && explorer.is_file());

    for file in [
        r"E:\photos,/root,C:\notes.txt",
        r"E:\a b, c\notes.txt",
        r"E:\notes.txt",
    ] {
        let file = Path::new(file);
        let command = folder_command(file, file.parent().unwrap()).unwrap();
        assert_eq!(command.get_program(), explorer);
        let line = format!("{command:?}");
        assert!(
            line.ends_with(&format!(" /select,\"{}\"", file.display())),
            "{line}"
        );
    }
    assert!(folder_command(Path::new("E:\\a\".txt"), Path::new("E:\\")).is_err());
}

/// Opens Explorer windows, so it only runs in CI.
#[cfg(windows)]
#[test]
fn explorer_shows_the_folder_of_the_file() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    let root = tempdir().unwrap();
    for name in ["photos,root", "a b, c"] {
        let folder = root.path().join(name);
        fs::create_dir(&folder).unwrap();
        let file = folder.join(format!("{name}.log"));
        fs::write(&file, "x").unwrap();
        super::reveal_folder(&file).unwrap();
        let script = format!(
            "foreach ($try in 1..40) {{ \
               foreach ($window in (New-Object -ComObject Shell.Application).Windows()) {{ \
                 if ((Split-Path -Leaf $window.Document.Folder.Self.Path) -eq '{name}') {{ $window.Quit(); exit 0 }} \
               }}; Start-Sleep -Milliseconds 500 }}; \
             (New-Object -ComObject Shell.Application).Windows() | % {{ $_.Document.Folder.Self.Path }}; exit 1"
        );
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .unwrap();
        let shown = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{name} is not shown, only: {shown}"
        );
    }
    // Explorer would open an unrelated folder for a file that is gone.
    assert!(super::reveal_folder(&root.path().join("gone.log")).is_err());
}
