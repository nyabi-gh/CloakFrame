use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use cloakframe_core::detection::ModelId;
use cloakframe_engine::identity::SourceStamp;
use cloakframe_engine::photo::mask::load_overlay;
use cloakframe_engine::scan::MediaKind;
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::a11y;
use crate::editor::ReviewScreen;
use crate::i18n::Translator;
use crate::run::{self, Board};
use crate::sessions::SavedSessions;
use crate::settings::{Coverage, Method, Shape};
use crate::style::{self, Palette};
use crate::thumbnails::Thumbnails;

use super::{AppState, Command, CustomImageCache, path_button, region};

/// The sample photo's height over its width in the settings panel.
const SAMPLE_ASPECT: f32 = 146.0 / 260.0;
/// The sample photo's height below which it stops giving up room and the panel scrolls instead.
const SAMPLE_MIN_HEIGHT: f32 = 64.0;
/// As tall as the review's footer, whose primary button sits at the same place.
const PANEL_FOOTER_HEIGHT: f32 = 64.0;

impl AppState {
    pub(super) fn main_actions_width(&self, ui: &egui::Ui) -> f32 {
        let (add, clear) = (self.tr.get("add"), self.tr.get("clear-list"));
        let has_inputs = !self.inputs.is_empty();
        let has_files = self.found.as_ref().is_some_and(|f| !f.files.is_empty());
        let mut widths = Vec::new();
        if has_files {
            widths.push(style::button_width(ui, &add, false));
        }
        if has_inputs {
            widths.push(style::button_width(ui, &clear, false));
        }
        if widths.is_empty() {
            return 0.0;
        }
        let spacing = ui.spacing().item_spacing.x;
        widths.iter().sum::<f32>() + spacing * (widths.len() - 1) as f32
    }

    /// Add… once there are files, where the empty middle no longer offers it, and Remove All.
    pub(super) fn main_actions(&mut self, ui: &mut egui::Ui, bar: egui::Rect) {
        let (add, clear) = (self.tr.get("add"), self.tr.get("clear-list"));
        let has_inputs = !self.inputs.is_empty();
        let has_files = self.found.as_ref().is_some_and(|f| !f.files.is_empty());
        let mut widths = Vec::new();
        if has_files {
            widths.push(style::button_width(ui, &add, false));
        }
        if has_inputs {
            widths.push(style::button_width(ui, &clear, false));
        }
        if widths.is_empty() {
            return;
        }
        let spacing = ui.spacing().item_spacing.x;
        let width = widths.iter().sum::<f32>() + spacing * (widths.len() - 1) as f32;
        let right = bar.right() - 14.0;
        let actions = egui::Rect::from_x_y_ranges(right - width..=right, bar.y_range());
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(actions)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                let (files, folder) = (
                    self.tr.get("add-menu-files"),
                    self.tr.get("add-menu-folder"),
                );
                if has_files {
                    let button = egui::Button::new(add)
                        .frame_when_inactive(false)
                        .min_size(egui::vec2(0.0, style::BUTTON_HEIGHT))
                        .corner_radius(style::BUTTON_RADIUS);
                    egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                        if ui.button(files).clicked() {
                            self.command(Command::AddFiles);
                        }
                        if ui.button(folder).clicked() {
                            self.command(Command::AddFolder);
                        }
                    });
                }
                if has_inputs && style::plain(ui, clear).clicked() {
                    self.clear_inputs();
                }
            },
        );
    }

    /// The files to process, or where to drop them; under them, what is left out and why Start
    /// waits.
    pub(super) fn main_middle(&mut self, ui: &mut egui::Ui) {
        let p = *Palette::of(ui);
        let ctx = ui.ctx().clone();
        let lines = self.middle_lines(&p);
        if !lines.is_empty() {
            egui::Panel::bottom("middle-lines")
                .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                    left: 24,
                    right: 24,
                    top: 12,
                    bottom: 16,
                }))
                .show_separator_line(false)
                .show(ui, |ui| {
                    let top = ui.max_rect().top() - 12.0;
                    ui.painter().hline(
                        ui.max_rect().x_range(),
                        top,
                        egui::Stroke::new(1.0, p.faint_line),
                    );
                    for (text, hover) in lines {
                        let response = ui.label(text);
                        if let Some(hover) = hover {
                            response.on_hover_text(hover);
                        }
                    }
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                self.models_needed(ui);
                if self.found.as_ref().is_some_and(|f| !f.files.is_empty()) {
                    self.file_grid(ui, &ctx);
                } else {
                    self.drop_here(ui, &ctx);
                }
            });
    }

    /// The lines under the files, each with the details its hover shows.
    fn middle_lines(&self, p: &Palette) -> Vec<(egui::RichText, Option<String>)> {
        let tr = &self.tr;
        let mut lines = Vec::new();
        if let Some(found) = &self.found {
            let mut parts = Vec::new();
            let mut count = 0;
            for (extension, n) in &found.skipped {
                count += n;
                let n = FluentValue::from(*n);
                parts.push(if extension.is_empty() {
                    tr.with("skipped-part-no-extension", &[("count", n)])
                } else {
                    tr.with(
                        "skipped-part-type",
                        &[
                            ("count", n),
                            ("extension", FluentValue::from(extension.as_str())),
                        ],
                    )
                });
            }
            if !found.issues.is_empty() {
                count += found.issues.len();
                parts.push(tr.with(
                    "skipped-part-unreadable",
                    &[("count", FluentValue::from(found.issues.len()))],
                ));
            }
            if count > 0 {
                let text = tr.with(
                    "skipped-summary",
                    &[
                        ("count", FluentValue::from(count)),
                        (
                            "parts",
                            FluentValue::from(parts.join(&tr.get("list-separator"))),
                        ),
                    ],
                );
                let unreadable: Vec<String> = found
                    .issues
                    .iter()
                    .map(|issue| {
                        let path = issue.path.display().to_string();
                        tr.with("unreadable", &[("path", FluentValue::from(path))])
                    })
                    .collect();
                let hover = (!unreadable.is_empty()).then(|| unreadable.join("\n"));
                lines.push((egui::RichText::new(text).color(p.secondary), hover));
            }
        }
        if let Some(found) = self.found.as_ref().filter(|f| f.videos_left_out > 0) {
            let text = tr.with(
                "videos-left-out",
                &[("count", FluentValue::from(found.videos_left_out))],
            );
            lines.push((egui::RichText::new(text).color(p.secondary), None));
        }
        let has_files = self.found.as_ref().is_some_and(|f| !f.files.is_empty());
        // Without faces or plates the panel says so beside the boxes, and a missing model has its
        // band above the files.
        let shown_beside = |why: &&str| matches!(*why, "models-need-one" | "start-needs-models");
        if let Some(why) = self
            .start_blocker()
            .filter(|why| has_files && !shown_beside(why))
        {
            lines.push((egui::RichText::new(tr.get(why)).color(p.text), None));
        }
        lines
    }

    /// The models this run would need and does not have, with their terms and a way to get
    /// them, before Start rather than as a run that fails.
    fn models_needed(&mut self, ui: &mut egui::Ui) {
        let missing = self.missing_models();
        // The dialog lists every model itself, over this.
        if missing.is_empty() || self.dialog_open {
            return;
        }
        let p = *Palette::of(ui);
        let tr = self.tr.clone();
        let band = egui::Frame::NONE
            .fill(p.sidebar)
            .inner_margin(egui::Margin::symmetric(24, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                style::group_title(ui, &tr.get("models-needed"));
                ui.add_space(4.0);
                self.models.rows_of(ui, &tr, &missing);
            });
        ui.painter().hline(
            band.response.rect.x_range(),
            band.response.rect.bottom(),
            egui::Stroke::new(1.0, p.separator),
        );
    }

    fn missing_models(&self) -> Vec<ModelId> {
        run::RunOptions::of(&self.settings)
            .required_models()
            .into_iter()
            .filter(|model| self.models.is_missing(*model))
            .collect()
    }

    fn drop_here(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = *Palette::of(ui);
        let hovering = ctx.input(|i| i.raw.hovered_files.len());
        let hint = if hovering > 0 {
            self.tr
                .with("drop-release", &[("count", FluentValue::from(hovering))])
        } else {
            self.tr.get("drop-hint")
        };
        let rect = ui.available_rect_before_wrap();
        let card_size = egui::vec2(
            (rect.width() - 48.0).clamp(240.0, 460.0),
            (rect.height() - 48.0).clamp(180.0, 240.0),
        );
        let card = egui::Rect::from_center_size(rect.center(), card_size);
        let (card_fill, card_stroke) = if hovering > 0 {
            (p.sidebar, egui::Stroke::new(1.5, p.text))
        } else {
            (p.window, egui::Stroke::new(1.0, p.separator))
        };
        ui.painter()
            .rect(card, 10, card_fill, card_stroke, egui::StrokeKind::Inside);
        let inner = card.shrink2(egui::vec2(24.0, 20.0));
        let content_height: f32 = if self.scanning.is_some() {
            162.0
        } else {
            132.0
        };
        let block = egui::Rect::from_center_size(
            inner.center(),
            egui::vec2(inner.width(), content_height.min(inner.height())),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(block)
                .layout(egui::Layout::top_down(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(40.0, 36.0), egui::Sense::hover());
                let icon_color = if hovering > 0 { p.text } else { p.secondary };
                style::icon::drop_media(ui.painter(), icon_rect, icon_color);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(hint)
                            .font(style::medium(14.0))
                            .color(p.text),
                    )
                    .wrap(),
                );
                ui.horizontal(|ui| {
                    let (or, files, folder) = (
                        self.tr.get("drop-or"),
                        self.tr.get("choose-files"),
                        self.tr.get("choose-input-folder"),
                    );
                    const DOT: &str = "·";
                    let spacing = 4.0;
                    let width = [or.as_str(), files.as_str(), DOT, folder.as_str()]
                        .map(|text| style::text_width(ui, text))
                        .iter()
                        .sum::<f32>()
                        + 3.0 * spacing;
                    ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
                    ui.spacing_mut().item_spacing.x = spacing;
                    ui.label(egui::RichText::new(or).color(p.secondary));
                    if style::link(ui, &files).clicked() {
                        self.command(Command::AddFiles);
                    }
                    ui.label(egui::RichText::new(DOT).color(p.secondary));
                    if style::link(ui, &folder).clicked() {
                        self.command(Command::AddFolder);
                    }
                });
                ui.label(
                    egui::RichText::new(self.tr.get("drop-formats"))
                        .size(11.0)
                        .color(p.disabled),
                );
                if self.scanning.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(egui::RichText::new(self.tr.get("scanning")).color(p.secondary));
                    });
                }
            },
        );
    }

    /// The thumbnails of what was found, which the grid and the run's rows share.
    pub(super) fn open_thumbnails(&mut self, ctx: &egui::Context) {
        if self.thumbnails.is_none() {
            let video = self.tools.ffmpeg.clone().zip(self.tools.ffprobe.clone());
            match Thumbnails::new(ctx, video) {
                Ok(thumbnails) => self.thumbnails = Some(thumbnails),
                Err(e) => self.notices.push(e.to_string()),
            }
        }
        if let Some(thumbnails) = &mut self.thumbnails {
            thumbnails.take(ctx);
        }
    }

    fn file_grid(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = *Palette::of(ui);
        self.open_thumbnails(ctx);
        let Some(found) = &self.found else {
            return;
        };
        let thumbnails = &mut self.thumbnails;
        let tr = &self.tr;
        let list = tr.get("found-list");
        let hovering = ctx.input(|i| i.raw.hovered_files.len());
        let drop_rect = ui.available_rect_before_wrap();
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("files")
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(24, 22))
                    .show(ui, |ui| {
                        let (gap_x, gap_y) = (14.0, 18.0);
                        let width = ui.available_width();
                        let columns = ((width + gap_x) / (style::GRID_MIN_CELL + gap_x))
                            .floor()
                            .max(1.0);
                        let cell = (width - gap_x * (columns - 1.0)) / columns;
                        let picture_height = cell * 3.0 / 4.0;
                        ui.spacing_mut().item_spacing = egui::vec2(gap_x, gap_y);
                        let columns_n = columns as usize;
                        let rows = found.files.len().div_ceil(columns_n);
                        let cell_height = picture_height + 24.0;
                        let height =
                            rows as f32 * cell_height + rows.saturating_sub(1) as f32 * gap_y;
                        a11y::list(ui, &list, |ui| {
                            let (grid, _) = ui.allocate_exact_size(
                                egui::vec2(width, height),
                                egui::Sense::hover(),
                            );
                            for (i, file) in found.files.iter().enumerate() {
                                let (row, column) = (i / columns_n, i % columns_n);
                                let rect = egui::Rect::from_min_size(
                                    grid.min
                                        + egui::vec2(
                                            column as f32 * (cell + gap_x),
                                            row as f32 * (cell_height + gap_y),
                                        ),
                                    egui::vec2(cell, cell_height),
                                );
                                let name = file.relative.display().to_string();
                                let kind = match file.kind {
                                    MediaKind::Image => "found-photo",
                                    MediaKind::Video => "found-video",
                                };
                                let described =
                                    tr.with(kind, &[("name", FluentValue::from(name.as_str()))]);
                                let response = ui.interact(
                                    rect,
                                    ui.make_persistent_id(("file", i)),
                                    egui::Sense::hover(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::ListItem,
                                        true,
                                        &described,
                                    )
                                });
                                let picture = egui::Rect::from_min_size(
                                    rect.min,
                                    egui::vec2(cell, picture_height),
                                );
                                let out = remove_button(ui, i, picture, &name, tr);
                                if out.gained_focus() {
                                    out.scroll_to_me(None);
                                }
                                if out.clicked() {
                                    remove = Some(file.path.clone());
                                }
                                if !ui.is_rect_visible(rect) {
                                    continue;
                                }
                                let shown = thumbnails
                                    .as_mut()
                                    .and_then(|t| t.get(&file.path, file.kind).flatten());
                                match shown {
                                    Some(texture) => {
                                        egui::Image::new(texture)
                                            .uv(style::cover(texture.size_vec2(), picture.size()))
                                            .corner_radius(style::THUMBNAIL_RADIUS)
                                            .paint_at(ui, picture);
                                    }
                                    None => {
                                        ui.painter().rect_filled(
                                            picture,
                                            style::THUMBNAIL_RADIUS,
                                            p.separator,
                                        );
                                    }
                                }
                                let hovered = ui.rect_contains_pointer(rect);
                                ui.painter().rect_stroke(
                                    picture,
                                    style::THUMBNAIL_RADIUS,
                                    egui::Stroke::new(
                                        1.0,
                                        if hovered { p.border } else { p.faint_line },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                if let Some(seconds) =
                                    thumbnails.as_ref().and_then(|t| t.seconds(&file.path))
                                {
                                    duration_badge(ui, picture, seconds);
                                }
                                let mut job = egui::text::LayoutJob::simple_singleline(
                                    name.clone(),
                                    egui::FontId::proportional(12.0),
                                    p.text,
                                );
                                job.wrap = egui::text::TextWrapping::truncate_at_width(cell);
                                let galley = ui.painter().layout_job(job);
                                ui.painter().galley(
                                    egui::pos2(rect.min.x, picture.max.y + 6.0),
                                    galley,
                                    p.text,
                                );
                                if !out.hovered() {
                                    response.on_hover_text(&name);
                                }
                                if hovered || out.has_focus() {
                                    paint_remove_button(ui, &out);
                                }
                            }
                        });
                    });
            });
        if hovering > 0 {
            let overlay = drop_rect.shrink(12.0);
            let wash = if ui.visuals().dark_mode {
                egui::Color32::from_rgba_unmultiplied(31, 31, 34, 224)
            } else {
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 224)
            };
            ui.painter().rect(
                overlay,
                10,
                wash,
                egui::Stroke::new(1.5, p.text),
                egui::StrokeKind::Inside,
            );
            let text = tr.with("drop-release", &[("count", FluentValue::from(hovering))]);
            ui.painter().text(
                overlay.center(),
                egui::Align2::CENTER_CENTER,
                text,
                style::medium(15.0),
                p.text,
            );
        }
        if let Some(path) = remove {
            self.remove_input(&path);
        }
    }

    /// What to hide and how, where to save and whether to review first, and Start at the foot,
    /// where the review has its approve button.
    pub(super) fn settings_panel(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.clone();
        let tr = self.tr.clone();
        let p = *Palette::of(ui);
        let whole = ui.max_rect();
        let (top, footer) = whole.split_top_bottom_at_y(whole.bottom() - PANEL_FOOTER_HEIGHT);
        let mut sample = (0.0, 0.0);
        let scroll = region(ui, top, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("settings")
                .auto_shrink(false)
                .show(ui, |ui| {
                    style::group(ui, |ui| {
                        style::group_title(ui, &tr.get("what"));
                        ui.add(style::Check::new(&mut self.settings.faces, tr.get("faces")));
                        ui.add(style::Check::new(
                            &mut self.settings.plates,
                            tr.get("plates"),
                        ));
                        if !self.settings.faces && !self.settings.plates {
                            ui.colored_label(p.needs_review, tr.get("models-need-one"));
                        }
                    });
                    style::group(ui, |ui| {
                        style::group_title(ui, &tr.get("how"));
                        let methods = [
                            (Method::Fill, tr.get("method-fill")),
                            (Method::Mosaic, tr.get("method-mosaic")),
                            (Method::Blur, tr.get("method-blur")),
                            (Method::Image, tr.get("method-image")),
                        ];
                        ui.push_id("method", |ui| {
                            style::segmented(ui, &mut self.settings.method, &methods);
                        });
                        self.sync_custom_image();
                        if self.settings.method == Method::Image {
                            self.custom_image_button(ui, &tr);
                        }
                        self.shape(ui, &tr);
                        if self.settings.method == Method::Mosaic {
                            self.strength(ui, &tr);
                        }
                        sample = self.sample_preview(ui);
                    });
                    style::group(ui, |ui| {
                        style::group_title(ui, &tr.get("output-group"));
                        self.output_button(ui, &tr);
                        ui.add(style::Check::new(
                            &mut self.settings.review,
                            tr.get("review-first"),
                        ));
                    });
                })
        });
        self.fit_sample(ui.ctx(), &scroll, sample);
        region(ui, footer, |ui| {
            ui.painter().hline(
                footer.x_range(),
                footer.top(),
                egui::Stroke::new(1.0, p.faint_line),
            );
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    // A button lays its words out by the layout it is in: top-down puts them left.
                    ui.horizontal(|ui| {
                        let start = tr.get("start");
                        let blocker = self.start_blocker();
                        let size = egui::vec2(ui.available_width(), 32.0);
                        let response = style::primary_sized(ui, &start, blocker.is_none(), size);
                        if response.clicked() {
                            self.start_run(ui.ctx());
                        }
                        if let Some(why) = blocker {
                            response.on_disabled_hover_text(tr.get(why));
                        }
                    });
                });
        });
        if self.settings != before {
            self.save_settings();
        }
    }

    pub(super) fn sync_custom_image(&mut self) {
        if self.settings.method != Method::Image {
            return;
        }
        let Some(path) = &self.settings.custom_image else {
            self.custom_image_cache = None;
            return;
        };
        let stamp = SourceStamp::of(path).ok();
        if self
            .custom_image_cache
            .as_ref()
            .is_some_and(|cached| cached.path == *path && cached.stamp == stamp)
        {
            return;
        }
        self.custom_image_cache = Some(CustomImageCache {
            path: path.clone(),
            stamp,
            revision: self.next_overlay_revision,
            result: load_overlay(path).map(Arc::new).map_err(|e| e.to_string()),
        });
        self.next_overlay_revision += 1;
    }

    fn custom_image_button(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        let label_width = how_label_width(ui, tr);
        style::field(ui, label_width, &tr.get("custom-image"), |ui| {
            if path_button(
                ui,
                self.settings.custom_image.as_deref(),
                tr,
                "choose-image",
                "change-image",
            )
            .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        tr.get("image-filter"),
                        &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"],
                    )
                    .pick_file()
            {
                self.settings.custom_image = Some(path);
                self.sync_custom_image();
            }
        });
        if let Some(CustomImageCache {
            result: Err(err), ..
        }) = &self.custom_image_cache
        {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(tr.with(
                        "image-unreadable",
                        &[("error", FluentValue::from(err.as_str()))],
                    ))
                    .color(Palette::of(ui).failed),
                )
                .wrap(),
            );
        }
    }

    fn shape(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        let label_width = how_label_width(ui, tr);
        if self.settings.method != Method::Image {
            style::field(ui, label_width, &tr.get("shape"), |ui| {
                let shapes = [
                    (Shape::Rectangle, tr.get("shape-rectangle")),
                    (Shape::Ellipse, tr.get("shape-ellipse")),
                ];
                ui.push_id("shape", |ui| {
                    style::segmented(ui, &mut self.settings.shape, &shapes);
                });
            });
        }
        style::field(ui, label_width, &tr.get("coverage"), |ui| {
            let coverages = [
                (Coverage::Narrow, tr.get("coverage-narrow")),
                (Coverage::Standard, tr.get("coverage-standard")),
                (Coverage::Wide, tr.get("coverage-wide")),
            ];
            ui.push_id("coverage", |ui| {
                style::segmented(ui, &mut self.settings.coverage, &coverages);
            });
        })
        .on_hover_text(tr.get("coverage-hint"));
    }

    fn strength(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        use cloakframe_core::mask::MosaicStrength;
        const LEVELS: u8 = MosaicStrength::MAX - MosaicStrength::MIN + 1;
        let label = tr.get("strength");
        let label_width = how_label_width(ui, tr);
        style::field(ui, label_width, &label, |ui| {
            // The slider is shorter than the label's cell; a line of the cell's height centres
            // both on one line.
            let line = egui::vec2(ui.available_width(), style::BUTTON_HEIGHT);
            let centered = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(line, centered, |ui| {
                ui.set_min_height(style::BUTTON_HEIGHT);
                let width = ui.available_width() - 16.0 - ui.spacing().item_spacing.x;
                // Internally mosaic_strength is cell count (4 = largest blocks, 12 = finest).
                // Map right-ward to stronger masking (1 = finest .. 9 = strongest).
                let cells = self
                    .settings
                    .mosaic_strength
                    .clamp(MosaicStrength::MIN, MosaicStrength::MAX);
                let mut level = MosaicStrength::MAX + 1 - cells;
                let slider = style::slider(ui, &mut level, 1..=LEVELS, width)
                    .on_hover_text(tr.get("strength-hint"));
                self.settings.mosaic_strength = MosaicStrength::MAX + 1 - level;
                slider.widget_info(|| egui::WidgetInfo::slider(true, f64::from(level), &label));
                ui.label(level.to_string());
            });
        });
    }

    /// What a run with the settings as they are would make of the sample photo, cut to the
    /// panel's width around the face and, where the panel is short, to the room it has. Returns
    /// the height drawn and the height it would have with room to spare.
    fn sample_preview(&mut self, ui: &mut egui::Ui) -> (f32, f32) {
        let options = run::RunOptions::of(&self.settings);
        let (revision, overlay) = self
            .custom_image_cache
            .as_ref()
            .filter(|cached| options.custom_image.as_ref() == Some(&cached.path))
            .map_or((0, None), |cached| {
                (cached.revision, cached.result.as_deref().ok())
            });
        let texture = self.sample.texture(ui.ctx(), &options, revision, overlay);
        let width = ui.available_width();
        let natural = (width * SAMPLE_ASPECT).round();
        let height = self.sample_room.map_or(natural, |room| {
            room.min(natural).max(SAMPLE_MIN_HEIGHT).floor()
        });
        let size = egui::vec2(width, height);
        let shown = size.y / size.x;
        let top = 0.1 * (1.0 - shown);
        let image = egui::Image::new((texture.id(), size))
            .uv(egui::Rect::from_min_max(
                egui::pos2(0.0, top),
                egui::pos2(1.0, top + shown),
            ))
            .corner_radius(style::THUMBNAIL_RADIUS)
            .alt_text(self.tr.get("sample-alt"));
        ui.add(image);
        (height, natural)
    }

    /// Gives the sample photo the panel's spare height, or takes from it what the panel runs
    /// over, so the output folder stays in view; the frame is redone when the photo's height
    /// changes, so a change of the window or the rows never shows a frame that runs over.
    fn fit_sample<R>(
        &mut self,
        ctx: &egui::Context,
        scroll: &egui::scroll_area::ScrollAreaOutput<R>,
        (drawn, natural): (f32, f32),
    ) {
        let over = scroll.content_size.y - scroll.inner_rect.height();
        let room = drawn - over;
        self.sample_room = Some(room);
        let next = room.min(natural).max(SAMPLE_MIN_HEIGHT).floor();
        if (next - drawn).abs() >= 1.0 {
            ctx.request_discard("sample photo fitted to the settings panel");
        }
    }

    fn output_button(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        let response = path_button(
            ui,
            self.output().map(PathBuf::as_path),
            tr,
            "choose-folder",
            "change-folder",
        );
        if response.clicked()
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            self.settings.output = Some(folder);
            if !self.inputs.is_empty() {
                let ctx = ui.ctx().clone();
                self.rescan(&ctx);
            }
        }
    }

    /// The message saying why the run cannot start yet.
    pub fn start_blocker(&self) -> Option<&'static str> {
        if self.review.is_some() {
            Some("start-during-review")
        } else if self.board.is_some() {
            Some("running")
        } else if !self.settings.faces && !self.settings.plates {
            Some("models-need-one")
        } else if self.settings.method == Method::Image && self.settings.custom_image.is_none() {
            Some("start-needs-image")
        } else if self.settings.method == Method::Image
            && !self.custom_image_cache.as_ref().is_some_and(|cached| {
                self.settings.custom_image.as_ref() == Some(&cached.path) && cached.result.is_ok()
            })
        {
            Some("start-image-unreadable")
        } else if self.scanning.is_some() {
            Some("start-scanning")
        } else if self.found.as_ref().is_none_or(|f| f.files.is_empty()) {
            Some("start-needs-files")
        } else if !self.missing_models().is_empty() {
            Some("start-needs-models")
        } else if self.output().is_none() {
            Some("start-needs-output")
        } else if self.tools.ort_library.is_none() {
            Some("start-needs-runtime")
        } else {
            None
        }
    }

    pub(super) fn start_run(&mut self, ctx: &egui::Context) {
        let (Some(found), Some(output)) = (&self.found, self.output().cloned()) else {
            return;
        };
        let request = run::Request {
            files: found.files.clone(),
            output: output.clone(),
            settings: self.settings.clone(),
            tools: self.tools.clone(),
            folders: self.folders.clone(),
        };
        match run::start(request, ctx) {
            Ok(running) => {
                self.running = Some(running);
                self.board = Some(Board::new(Instant::now(), output));
            }
            Err(e) => self.notices.push(e.to_string()),
        }
    }
}

/// The names of the rows under How share one column, so their controls start together.
fn how_label_width(ui: &egui::Ui, tr: &Translator) -> f32 {
    ["shape", "coverage", "strength", "custom-image"]
        .into_iter()
        .map(|id| style::text_width(ui, &tr.get(id)))
        .fold(34.0, f32::max)
}

/// A video's length over the bottom right of its thumbnail, as m:ss.
fn duration_badge(ui: &egui::Ui, picture: egui::Rect, seconds: f64) {
    let whole = seconds.round() as u64;
    let text = format!("{}:{:02}", whole / 60, whole % 60);
    let galley =
        ui.painter()
            .layout_no_wrap(text, egui::FontId::proportional(11.0), egui::Color32::WHITE);
    let size = galley.size() + egui::vec2(10.0, 2.0);
    let badge = egui::Rect::from_min_size(picture.max - size - egui::vec2(5.0, 5.0), size);
    ui.painter()
        .rect_filled(badge, 3.0, egui::Color32::from_black_alpha(178));
    ui.painter().galley(
        badge.min + egui::vec2(5.0, 1.0),
        galley,
        egui::Color32::WHITE,
    );
}

/// The button that takes one file out of the list. Every file has one so that Tab reaches it;
/// [`paint_remove_button`] shows it only where the pointer or the focus is.
fn remove_button(
    ui: &mut egui::Ui,
    index: usize,
    picture: egui::Rect,
    name: &str,
    tr: &Translator,
) -> egui::Response {
    const SIZE: f32 = 22.0;
    let rect = egui::Rect::from_min_size(
        egui::pos2(picture.right() - SIZE - 5.0, picture.top() + 5.0),
        egui::vec2(SIZE, SIZE),
    );
    let response = ui.interact(
        rect,
        ui.make_persistent_id(("remove file", index)),
        egui::Sense::click(),
    );
    let label = tr.with("found-remove", &[("name", FluentValue::from(name))]);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

fn paint_remove_button(ui: &egui::Ui, response: &egui::Response) {
    let alpha = if response.hovered() { 230 } else { 178 };
    ui.painter().rect_filled(
        response.rect,
        style::BUTTON_RADIUS,
        egui::Color32::from_black_alpha(alpha),
    );
    style::icon::close(
        ui.painter(),
        response.rect.shrink(5.0),
        egui::Color32::WHITE,
    );
    style::focus_ring(ui, response);
}

/// What a finished run is called: its session stays listed while its items wait for the user.
/// The list is read again only when the review closes, so an open review that is done counts.
pub(super) fn result_title(
    board: &Board,
    sessions: &SavedSessions,
    review: Option<&ReviewScreen>,
) -> &'static str {
    let session = board.finished.as_ref().and_then(|f| f.session.as_ref());
    let waiting = session.is_some_and(|id| {
        sessions.list.iter().any(|saved| saved.id == *id)
            && !review.is_some_and(|r| r.review.id == *id && r.review.is_done())
    });
    if waiting {
        "result-title-review"
    } else {
        "result-title"
    }
}
