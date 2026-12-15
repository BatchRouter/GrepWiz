use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

use eframe::egui::{
    self, Align, Context, FontId, Key, KeyboardShortcut, Layout, Modifiers, RichText, Ui,
    text::{LayoutJob, TextFormat},
};
use wiz_ui::settings::{SettingsPage, settings_card, settings_view};
use wiz_ui::{Button, Header, Icon, fonts};

use super::{Desktop, PRODUCT};

const PATTERN: &str = "grepwiz-pattern";
const ROW_HEIGHT: f32 = wiz_ui::CONTROL_HEIGHT;
const DETAIL_BYTES: usize = 8 * 1024;
const DETAIL_HIGHLIGHTS: usize = 512;
const APPEARANCE: [SettingsPage<'static>; 1] = [SettingsPage {
    id: "appearance",
    title: "Appearance",
    keywords: &["colour", "color", "palette", "theme", "ShellWiz"],
}];

impl Desktop {
    pub(super) fn show(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        self.shortcuts(&ctx);
        Header::new(PRODUCT).show_inside(root, |bar| {
            bar.trailing(|ui| {
                if ui.add(Button::quiet(Icon::Settings, "Settings")).clicked() {
                    self.appearance = Some(Default::default());
                }
                let ready = self.search.is_none() && !self.rows.is_empty() && self.export.is_none();
                if ui
                    .add_enabled(ready, Button::secondary(Icon::Extract, "Export JSONL"))
                    .on_disabled_hover_text(
                        "Export becomes available when the search has results and has stopped.",
                    )
                    .clicked()
                {
                    self.export(&ctx);
                }
            });
        });

        top_section(root, |ui| self.search_form(ui));
        top_section(root, |ui| self.status(ui));

        if root.available_width() < 850.0 {
            egui::Panel::bottom("grepwiz-detail-bottom")
                .resizable(true)
                .default_size(178.0)
                .size_range(132.0..=340.0)
                .frame(panel_frame(&ctx))
                .show_inside(root, |ui| {
                    ui.set_min_height(ui.available_height());
                    self.detail(ui);
                });
        } else {
            egui::Panel::right("grepwiz-detail-right")
                .resizable(true)
                .default_size(480.0)
                .size_range(305.0..=720.0)
                .frame(panel_frame(&ctx))
                .show_inside(root, |ui| {
                    ui.set_min_width(ui.available_width());
                    self.detail(ui);
                });
        }
        egui::CentralPanel::default()
            .frame(panel_frame(&ctx))
            .show_inside(root, |ui| self.results(ui));

        self.locations(&ctx);
        self.filters(&ctx);
        self.error_list(&ctx);
        self.settings(&ctx);
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.appearance.is_some() || self.roots_open || self.filters_open || self.errors_open {
            return;
        }

        if consume(ctx, Modifiers::COMMAND, Key::F) {
            self.focus_pattern = true;
        }
        if consume(ctx, Modifiers::COMMAND, Key::Comma) {
            self.appearance = Some(Default::default());
        }
        if consume(ctx, Modifiers::COMMAND, Key::Enter) {
            self.search(ctx);
        }
        if self.search.is_some() && consume(ctx, Modifiers::NONE, Key::Escape) {
            self.cancel();
        }
        if consume(ctx, Modifiers::ALT, Key::ArrowUp) {
            self.select_match(true);
        }
        if consume(ctx, Modifiers::ALT, Key::ArrowDown) {
            self.select_match(false);
        }
    }

    fn search_form(&mut self, ui: &mut Ui) {
        let label = ui.label(fonts::weight(ui.ctx(), "Find in files", fonts::LABEL).size(17.0));
        let ctx = ui.ctx().clone();
        let running = self.search.is_some();
        let query = ui
            .horizontal(|ui| {
                let response = ui
                    .add(
                        wiz_ui::text_edit(ui, &mut self.form.pattern)
                            .id(egui::Id::new(PATTERN))
                            .desired_width((ui.available_width() - 112.0).max(100.0))
                            .hint_text(if self.form.literal {
                                "Text to find"
                            } else {
                                "Regular expression"
                            }),
                    )
                    .labelled_by(label.id);
                if self.focus_pattern {
                    response.request_focus();
                    self.focus_pattern = false;
                }
                if running {
                    if ui
                        .add(Button::secondary(Icon::Stop, "Cancel"))
                        .on_hover_text("Esc")
                        .clicked()
                    {
                        self.cancel();
                    }
                    false
                } else {
                    ui.add(Button::primary(Icon::Search, "Search")).clicked()
                        || (response.lost_focus()
                            && ui.input(|input| input.key_pressed(Key::Enter)))
                }
            })
            .inner;
        ui.horizontal_wrapped(|ui| {
            let location = match self.form.paths.as_slice() {
                [] => "Current folder".to_owned(),
                [root] => root
                    .file_name()
                    .unwrap_or(root.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
                roots => format!("{} locations", roots.len()),
            };
            if ui
                .add(Button::secondary(Icon::Folder, "Locations"))
                .on_hover_text("Choose files or folders")
                .clicked()
            {
                self.roots_open = true;
            }
            ui.add(egui::Label::new(muted(ui, location)).truncate())
                .on_hover_text(self.form.paths.first().map_or_else(
                    || {
                        std::env::current_dir().map_or_else(
                            |_| "Current folder".into(),
                            |path| path.display().to_string(),
                        )
                    },
                    |path| path.display().to_string(),
                ));
            wiz_ui::checkbox(ui, &mut self.form.literal, "Literal");
            wiz_ui::checkbox(ui, &mut self.form.ignore_case, "Ignore case");
            wiz_ui::checkbox(ui, &mut self.form.preview, "Preview replacement");
            let filters_active = !self.form.globs.is_empty()
                || self.form.hidden
                || self.form.no_ignore
                || self.form.context > 0;
            let name = if filters_active {
                "Filters •"
            } else {
                "Filters"
            };
            if ui.add(Button::secondary(Icon::Filter, name)).clicked() {
                self.filters_open = true;
            }
        });

        if self.form.preview {
            ui.horizontal(|ui| {
                let label = ui.label("Replacement");
                ui.add(
                    wiz_ui::text_edit(ui, &mut self.form.replacement)
                        .desired_width(ui.available_width())
                        .hint_text(if self.form.literal {
                            "Replacement text · leave empty to remove matches"
                        } else {
                            "Supports $1, ${name}, and $$ · leave empty to remove matches"
                        }),
                )
                .labelled_by(label.id)
                .on_hover_text("Preview only. Search files are read-only.");
            });
        }

        if query {
            self.search(&ctx);
        }
    }

    fn status(&mut self, ui: &mut Ui) {
        let palette = wiz_ui::palette(ui.ctx());
        let Some(progress) = &self.progress else {
            if let Some((message, _)) = &self.message {
                ui.label(RichText::new(message).color(ui.visuals().error_fg_color));
            } else {
                ui.label(muted(ui, "Choose search locations and enter a pattern."));
            }
            return;
        };

        let running = self.search.is_some();
        let cancelled = progress.cancelled.load(Relaxed);
        let limited = progress.limited.load(Relaxed);
        let error_count = progress.errors.load(Relaxed);
        let state = match (running, cancelled, limited) {
            (true, true, _) => "Stopping",
            (true, false, _) => "Searching",
            (false, true, _) => "Cancelled",
            (false, false, true) => "Result limit reached",
            (false, false, false) => "Done",
        };
        let files = progress.files.load(Relaxed);
        ui.horizontal_wrapped(|ui| {
            ui.label(fonts::weight(ui.ctx(), state, fonts::LABEL));
            let matches = if self.matches == 1 {
                "match"
            } else {
                "matches"
            };
            let files_label = if files == 1 { "file" } else { "files" };
            ui.label(muted(
                ui,
                format!("{} {matches}  ·  {files} {files_label}", self.matches),
            ));
            if error_count > 0 {
                let label = if error_count == 1 {
                    "1 error".into()
                } else {
                    format!("{error_count} errors")
                };
                if ui.add(Button::quiet(Icon::Warning, &label)).clicked() {
                    self.errors_open = true;
                }
            }
        });
        if running {
            wiz_ui::activity_bar(ui);
        }
        if limited {
            ui.label(muted(
                ui,
                "These results are partial. Narrow the search with a smaller location or a filter.",
            ));
        }
        if let Some((message, failed)) = &self.message {
            ui.label(RichText::new(message).color(if *failed {
                ui.visuals().error_fg_color
            } else {
                palette.text
            }));
        } else if let Some(first) = self.errors.first() {
            ui.add(
                egui::Label::new(RichText::new(first).color(ui.visuals().error_fg_color))
                    .truncate(),
            )
            .on_hover_text(first);
        }
    }

    fn results(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(fonts::weight(ui.ctx(), "Results", fonts::LABEL).size(17.0));
            if let Some(query) = &self.query {
                let excerpt: String = query.chars().take(96).collect();
                ui.add(egui::Label::new(muted(ui, excerpt)).truncate())
                    .on_hover_text(query);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.matches > 0,
                        Button::quiet(Icon::Forward, "Next match").icon_only(),
                    )
                    .on_hover_text("Next match (Alt+Down)")
                    .clicked()
                {
                    self.select_match(false);
                }
                if ui
                    .add_enabled(
                        self.matches > 0,
                        Button::quiet(Icon::Up, "Previous match").icon_only(),
                    )
                    .on_hover_text("Previous match (Alt+Up)")
                    .clicked()
                {
                    self.select_match(true);
                }
            });
        });
        ui.separator();
        if self.rows.is_empty() {
            let empty = if self.search.is_some() {
                "Looking for matching lines…"
            } else if self.query.is_some() {
                "No matching lines to display."
            } else {
                "Matching lines and their locations appear here."
            };
            ui.label(muted(ui, empty));
            return;
        }

        let mut scroll = egui::ScrollArea::vertical().id_salt(("results", self.result_generation));
        if self.scroll_to_selection {
            self.scroll_to_selection = false;
            if let Some(index) = self.selected {
                let stride = ROW_HEIGHT + ui.spacing().item_spacing.y;
                scroll = scroll.vertical_scroll_offset(
                    (index as f32 * stride - ui.available_height() * 0.4).max(0.0),
                );
            }
        }

        let palette = wiz_ui::palette(ui.ctx());
        scroll.show_rows(ui, ROW_HEIGHT, self.rows.len(), |ui, visible| {
            for index in visible {
                let line = &self.rows[index];
                let text = String::from_utf8_lossy(&line.bytes);
                let mut excerpt: String = text.chars().take(220).collect();
                if excerpt.len() < text.len() {
                    excerpt.push('…');
                }
                let filename = line
                    .path
                    .file_name()
                    .unwrap_or(line.path.as_os_str())
                    .to_string_lossy();
                let mut job = LayoutJob::default();
                job.wrap.max_rows = 1;
                job.append(
                    &format!("{filename}:{}    ", line.number),
                    0.0,
                    TextFormat {
                        font_id: FontId::proportional(12.0),
                        color: if line.ranges.is_some() {
                            palette.accent
                        } else {
                            palette.muted
                        },
                        ..Default::default()
                    },
                );
                job.append(
                    &excerpt.replace('\t', "    "),
                    0.0,
                    TextFormat {
                        font_id: FontId::monospace(13.0),
                        color: if line.ranges.is_some() {
                            palette.text
                        } else {
                            palette.muted
                        },
                        ..Default::default()
                    },
                );
                let response = ui
                    .add_sized(
                        [ui.available_width(), ROW_HEIGHT],
                        egui::Button::selectable(self.selected == Some(index), job).truncate(),
                    )
                    .on_hover_text(line.path.display().to_string());
                if response.clicked() {
                    self.selected = Some(index);
                }
            }
        });
    }

    fn detail(&mut self, ui: &mut Ui) {
        let Some(line) = self.selected.and_then(|index| self.rows.get(index)) else {
            ui.label(fonts::weight(ui.ctx(), "Line detail", fonts::LABEL).size(17.0));
            ui.label(muted(ui, "Select a result to inspect it here."));
            return;
        };
        let palette = wiz_ui::palette(ui.ctx());
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                fonts::weight(ui.ctx(), format!("Line {}", line.number), fonts::LABEL).size(17.0),
            );
            if ui.add(Button::quiet(Icon::Copy, "Copy location")).clicked() {
                ctx.copy_text(line.location());
            }
        });
        let mut reveal = None;
        ui.horizontal_wrapped(|ui| {
            if let Some(folder) = line.path.parent() {
                let response = ui.add_enabled(
                    self.reveal.is_none(),
                    Button::quiet(Icon::Folder, "Open folder"),
                );
                if response.clicked() {
                    reveal = Some(folder.to_owned());
                }
            }
            if ui.add(Button::quiet(Icon::Copy, "Copy line")).clicked() {
                ctx.copy_text(String::from_utf8_lossy(&line.bytes).into_owned());
            }
        });
        ui.add(egui::Label::new(muted(ui, line.path.display().to_string())).truncate())
            .on_hover_text(line.path.display().to_string());
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt(("line-detail", self.result_generation, self.selected))
            .show(ui, |ui| {
                let mut job = LayoutJob::default();
                job.wrap.max_width = ui.available_width();
                let dry = TextFormat::simple(FontId::monospace(14.0), palette.text);
                let highlight = TextFormat {
                    background: palette.accent.gamma_multiply(0.25),
                    color: palette.accent,
                    ..dry.clone()
                };
                let append = |job: &mut LayoutJob, bytes: &[u8], format: &TextFormat| {
                    job.append(&String::from_utf8_lossy(bytes), 0.0, format.clone());
                };
                let start = line
                    .ranges
                    .as_ref()
                    .and_then(|ranges| ranges.first())
                    .map_or(0, |range| {
                        if range.start < DETAIL_BYTES {
                            0
                        } else {
                            range.start.saturating_sub(256)
                        }
                    });
                let limit = line.bytes.len().min(start + DETAIL_BYTES);
                let mut end = start;
                for range in line
                    .ranges
                    .iter()
                    .flatten()
                    .skip_while(|range| range.end < start)
                    .take_while(|range| range.start <= limit)
                    .take(DETAIL_HIGHLIGHTS)
                {
                    let matched_start = range.start.max(start);
                    let matched_end = range.end.min(limit);
                    append(&mut job, &line.bytes[end..matched_start], &dry);
                    if range.is_empty() {
                        job.append("│", 0.0, highlight.clone());
                    } else {
                        append(
                            &mut job,
                            &line.bytes[matched_start..matched_end],
                            &highlight,
                        );
                    }
                    end = matched_end;
                }
                append(&mut job, &line.bytes[end..limit], &dry);
                ui.label(job);
                if start > 0 || limit < line.bytes.len() {
                    ui.label(muted(
                        ui,
                        "Showing part of this line. Copy line for the full text.",
                    ));
                }

                if let Some(preview) = &line.replacement {
                    ui.add_space(8.0);
                    ui.label(
                        fonts::weight(ui.ctx(), "Replacement preview", fonts::LABEL)
                            .color(palette.accent),
                    );
                    if preview.is_empty() {
                        ui.label(muted(ui, "Empty line"));
                    } else {
                        ui.label(RichText::new(String::from_utf8_lossy(preview)).monospace());
                    }
                    if ui.add(Button::quiet(Icon::Copy, "Copy preview")).clicked() {
                        ctx.copy_text(String::from_utf8_lossy(preview).into_owned());
                    }
                }
            });
        if let Some(parent) = reveal {
            self.reveal(&ctx, parent);
        }
    }

    fn locations(&mut self, ctx: &Context) {
        if !self.roots_open {
            return;
        }
        self.roots_open = modal(ctx, "grepwiz-locations", "Search locations", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(Button::secondary(Icon::Folder, "Choose folder"))
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_folder()
                {
                    self.form.add_path(path);
                }
                if ui
                    .add(Button::secondary(Icon::File, "Choose files"))
                    .clicked()
                    && let Some(paths) = rfd::FileDialog::new().pick_files()
                {
                    for path in paths {
                        self.form.add_path(path);
                    }
                }
            });
            ui.horizontal(|ui| {
                let edit = ui.add(
                    wiz_ui::text_edit(ui, &mut self.form.path_input)
                        .hint_text("Type or paste a file or folder path")
                        .desired_width((ui.available_width() - 85.0).max(40.0)),
                );
                if (ui.add(Button::primary(Icon::Plus, "Add")).clicked()
                    || (edit.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))))
                    && !self.form.path_input.trim().is_empty()
                {
                    self.form
                        .add_path(PathBuf::from(self.form.path_input.trim()));
                    self.form.path_input.clear();
                    edit.request_focus();
                }
            });
            ui.separator();
            if self.form.paths.is_empty() {
                ui.label(muted(
                    ui,
                    "The current folder is used when this list is empty.",
                ));
            }
            egui::ScrollArea::vertical()
                .max_height(225.0)
                .show(ui, |ui| {
                    let mut remove = None;
                    for (index, path) in self.form.paths.iter().enumerate() {
                        ui.push_id(index, |ui| {
                            ui.horizontal(|ui| {
                                if ui
                                    .add(Button::quiet(Icon::Close, "Remove location").icon_only())
                                    .clicked()
                                {
                                    remove = Some(index);
                                }
                                ui.add(egui::Label::new(path.display().to_string()).truncate())
                                    .on_hover_text(path.display().to_string());
                            });
                        });
                    }
                    if let Some(index) = remove {
                        self.form.paths.remove(index);
                    }
                });
        });
    }

    fn filters(&mut self, ctx: &Context) {
        if !self.filters_open {
            return;
        }
        self.filters_open = modal(ctx, "grepwiz-filters", "Search filters", |ui| {
            let label = ui.label("File globs");
            ui.add(
                egui::TextEdit::multiline(&mut self.form.globs)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(ui.available_width())
                    .desired_rows(4)
                    .hint_text("*.rs\n!target/**"),
            )
            .labelled_by(label.id);
            ui.label(muted(ui, "One glob per line. Start a glob with ! to exclude it. Explicit files bypass globs."));
            wiz_ui::checkbox(ui, &mut self.form.hidden, "Search hidden files and folders");
            wiz_ui::checkbox(ui, &mut self.form.no_ignore, "Turn off ignore-file rules");
            ui.horizontal(|ui| {
                let label = ui.label("Context lines on either side");
                ui.add(egui::DragValue::new(&mut self.form.context).range(0..=50))
                    .labelled_by(label.id);
            });
        });
    }

    fn error_list(&mut self, ctx: &Context) {
        if !self.errors_open {
            return;
        }
        self.errors_open = modal(ctx, "grepwiz-errors", "Search errors", |ui| {
            let count = self
                .progress
                .as_ref()
                .map_or(0, |progress| progress.errors.load(Relaxed));
            if count > self.errors.len() {
                ui.label(muted(
                    ui,
                    format!("Showing {} of {count} errors.", self.errors.len()),
                ));
            }
            egui::ScrollArea::vertical()
                .max_height(305.0)
                .show(ui, |ui| {
                    for error in &self.errors {
                        ui.label(error);
                        ui.separator();
                    }
                });
            if ui
                .add_enabled(
                    !self.errors.is_empty(),
                    Button::secondary(Icon::Copy, "Copy errors"),
                )
                .clicked()
            {
                ui.ctx().copy_text(self.errors.join("\n"));
            }
        });
    }

    fn settings(&mut self, ctx: &Context) {
        let Some(mut navigation) = self.appearance.take() else {
            return;
        };
        let open = modal(ctx, "grepwiz-settings", "Settings", |ui| {
            settings_view(ui, &mut navigation, &APPEARANCE, |ui, _| {
                settings_card(
                    ui,
                    "Palette",
                    Some("This palette applies across Wiz apps."),
                    |ui| {
                        let current = wiz_ui::theme::selected(ctx);
                        let mut selected = current;
                        egui::ComboBox::from_id_salt("grepwiz-palette")
                            .selected_text(
                                selected.map_or("Product default", wiz_ui::Product::name),
                            )
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut selected, None, "Product default");
                                for product in wiz_ui::Product::ALL {
                                    ui.selectable_value(
                                        &mut selected,
                                        Some(product),
                                        product.name(),
                                    );
                                }
                            });
                        if selected != current {
                            match wiz_ui::theme::write(selected) {
                                Ok(()) => {
                                    self.appearance_error = None;
                                    wiz_ui::theme::apply(ctx, PRODUCT, selected);
                                }
                                Err(error) => {
                                    self.appearance_error =
                                        Some(format!("Could not save the palette: {error}"));
                                }
                            }
                        }
                        if let Some(error) = &self.appearance_error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                    },
                );
            });
        });
        if open {
            self.appearance = Some(navigation);
        }
    }
}

fn consume(ctx: &Context, modifiers: Modifiers, key: Key) -> bool {
    ctx.input_mut(|input| input.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
}

fn muted(ui: &Ui, value: impl Into<String>) -> RichText {
    RichText::new(value).color(wiz_ui::palette(ui.ctx()).muted)
}

fn top_section(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    // Unlike a Panel, a Frame measures its contents without clipping them
    // to the previous pass's height when the form or status changes.
    let gap = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    let section = panel_frame(ui.ctx()).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = gap;
        ui.set_min_width(ui.available_width());
        contents(ui);
    });
    ui.spacing_mut().item_spacing.y = gap;

    let rect = section.response.rect;
    let line = wiz_ui::palette(ui.ctx()).line;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0_f32, line),
    );
}

fn panel_frame(ctx: &Context) -> egui::Frame {
    egui::Frame::new()
        .fill(wiz_ui::palette(ctx).panel)
        .inner_margin(egui::Margin::symmetric(16, 10))
}

fn modal(ctx: &Context, id: &str, title: &str, contents: impl FnOnce(&mut Ui)) -> bool {
    let reply = egui::Modal::new(egui::Id::new(id)).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.0).clamp(340.0, 620.0));
        let close = ui
            .horizontal(|ui| {
                ui.label(fonts::heading(ui.ctx(), title).size(20.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(Button::quiet(Icon::Close, "Close").icon_only())
                        .clicked()
                })
                .inner
            })
            .inner;
        ui.add_space(10.0);
        contents(ui);
        close
    });
    !reply.inner && !reply.should_close()
}
