use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use cloakframe_core::detection::ModelId;
use cloakframe_engine::identity::SourceStamp;
use cloakframe_engine::photo::mask::load_overlay;
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::i18n::Translator;
use crate::run::{self, Board};
use crate::settings::{Coverage, FillColor, Method, Shape};
use crate::style::{self, Palette};

use super::{AppState, CustomImageCache, path_button, region};

// Let the face crop yield enough space for the review checkbox below the Linux menu.
const SAMPLE_MIN_HEIGHT: f32 = 48.0;

impl AppState {
    /// The input workspace reserves a bounded area for warnings and missing models.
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
                        let response = ui.add(egui::Label::new(text).truncate());
                        if let Some(hover) = hover {
                            response.on_hover_text(hover);
                        }
                    }
                });
        }
        // Show terms for the chosen detectors in the context of an actual task.
        let has_files = self.found.as_ref().is_some_and(|f| !f.files.is_empty());
        if has_files {
            self.models_needed(ui);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                self.input_header(ui);
                if has_files {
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
        let key = ui.make_persistent_id("models-height");
        let limit = (ui.available_height() * 0.46).clamp(100., 320.);
        let height = ui
            .data(|data| data.get_temp::<f32>(key))
            .unwrap_or(limit)
            .min(limit);
        let mut switch_yunet = false;
        egui::Panel::bottom("required-models")
            .exact_size(height)
            .frame(egui::Frame::NONE.fill(p.window))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.max_rect().top(),
                    egui::Stroke::new(1., p.separator),
                );
                let scroll = egui::ScrollArea::vertical()
                    .id_salt("required-models-scroll")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        egui::Frame::NONE
                            .inner_margin(egui::Margin::symmetric(20, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::Vec2::splat(18.),
                                        egui::Sense::hover(),
                                    );
                                    style::icon::download(ui.painter(), rect, p.accent);
                                    style::group_title(ui, &tr.get("models-needed"));
                                    if missing.contains(&ModelId::Yolo5FaceN) {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if style::small(
                                                    ui,
                                                    &tr.get("model-switch-mit"),
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    switch_yunet = true;
                                                }
                                            },
                                        );
                                    }
                                });
                                self.models.rows_of(ui, &tr, &missing);
                            });
                    });
                let needed = scroll.content_size.y.ceil();
                ui.data_mut(|data| data.insert_temp(key, needed));
                if (needed.min(limit) - height).abs() >= 1. {
                    ui.ctx()
                        .request_discard("fit model terms and download controls");
                }
            });
        if switch_yunet {
            self.settings.advanced.face_model = crate::settings::FaceModel::Fast;
            self.save_settings();
        }
    }

    fn missing_models(&self) -> Vec<ModelId> {
        run::RunOptions::of(&self.settings)
            .required_models()
            .into_iter()
            .filter(|model| self.models.is_missing(*model))
            .collect()
    }

    /// What to hide and how, where to save and whether to review first, and Start at the foot,
    /// where the review has its approve button.
    pub(super) fn settings_panel(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.clone();
        let tr = self.tr.clone();
        let p = *Palette::of(ui);
        let whole = ui.max_rect();
        // The in-window menu on Linux takes space above the workspace. Fit the controls
        // to the inspector itself so the review checkbox stays above the fixed footer.
        let height = whole.height();
        let compact = height < 600.;
        let (range, margins, gaps) = if compact {
            (460.0..=600., 3.0..=10., 3.0..=7.)
        } else {
            (600.0..=730., 10.0..=21., 6.0..=12.)
        };
        let margin = egui::remap_clamp(height, range.clone(), margins).round() as i8;
        let gap = egui::remap_clamp(height, range, gaps).round();
        let (padding, button_height) = if compact { (6., 34.) } else { (14., 40.) };
        let footer_height = 2. * padding + 26. + button_height;
        let (top, footer) = whole.split_top_bottom_at_y(whole.bottom() - footer_height);
        let mut sample = None;
        let scroll = region(ui, top, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("settings")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    style::spaced_group(ui, margin, gap, |ui| {
                        style::group_title(ui, &tr.get("what"));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().interact_size.y = 26.;
                            ui.add(style::Check::new(&mut self.settings.faces, tr.get("faces")));
                            ui.add_space(16.);
                            ui.add(style::Check::new(
                                &mut self.settings.plates,
                                tr.get("plates"),
                            ));
                        });
                    });
                    style::spaced_group(ui, margin, gap, |ui| {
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
                        match self.settings.method {
                            Method::Fill => self.fill_color(ui, &tr),
                            Method::Mosaic => self.strength(ui, &tr),
                            Method::Blur => self.blur_strength(ui, &tr),
                            Method::Image => {}
                        }
                        let label = tr.get("sample-toggle");
                        let toggle = style::disclosure(ui, &label, &mut self.show_sample);
                        toggle.on_hover_text(tr.get("sample-hint"));
                        if self.show_sample {
                            sample = Some(self.sample_preview(ui));
                        }
                    });
                    style::spaced_group(ui, margin, gap, |ui| {
                        let title = tr.get("output-group");
                        if compact {
                            style::field(ui, how_label_width(ui, &tr), &title, |ui| {
                                self.output_button(ui, &tr);
                            });
                        } else {
                            style::group_title(ui, &title);
                            self.output_button(ui, &tr);
                        }
                        ui.add(style::Check::new(
                            &mut self.settings.review,
                            tr.get("review-first"),
                        ));
                    });
                })
        });
        if let Some(size) = sample {
            self.fit_sample(ui.ctx(), &scroll, size);
        }
        region(ui, footer, |ui| {
            let blocker = self.start_blocker();
            let hint = blocker.unwrap_or(if self.settings.review {
                "review-on-hint"
            } else {
                "review-off-hint"
            });
            let color = if matches!(blocker, None | Some("start-needs-files" | "start-scanning")) {
                p.secondary
            } else {
                p.needs_review
            };
            let inner = footer.shrink2(egui::vec2(20., padding));
            let (message, button) = inner.split_top_bottom_at_y(inner.bottom() - button_height);
            region(ui, message, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(tr.get(hint)).size(12.).color(color))
                            .truncate(),
                    )
                    .on_hover_text(tr.get(hint));
                });
            });
            region(ui, button, |ui| {
                let response = style::action(
                    ui,
                    &tr.get("start"),
                    blocker.is_none(),
                    button.size(),
                    None,
                    true,
                );
                if response.clicked() {
                    self.start_run(ui.ctx());
                }
                if let Some(why) = blocker {
                    response.on_disabled_hover_text(tr.get(why));
                }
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

    fn fill_color(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        let label = tr.get("fill-color");
        let label_width = how_label_width(ui, tr);
        style::field(ui, label_width, &label, |ui| {
            let swatches: Vec<(FillColor, egui::Color32, String)> = FillColor::ALL
                .into_iter()
                .map(|c| {
                    let [r, g, b] = c.rgb();
                    (c, egui::Color32::from_rgb(r, g, b), tr.get(c.label_key()))
                })
                .collect();
            ui.push_id("fill-color", |ui| {
                style::color_swatches(ui, &mut self.settings.fill_color, &swatches);
            });
        });
    }

    fn blur_strength(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        use cloakframe_core::mask::BlurStrength;
        let label = tr.get("strength");
        let label_width = how_label_width(ui, tr);
        style::field(ui, label_width, &label, |ui| {
            let line = egui::vec2(ui.available_width(), style::BUTTON_HEIGHT);
            let centered = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(line, centered, |ui| {
                ui.set_min_height(style::BUTTON_HEIGHT);
                let width = ui.available_width() - 16.0 - ui.spacing().item_spacing.x;
                let mut level = self
                    .settings
                    .blur_strength
                    .clamp(BlurStrength::MIN, BlurStrength::MAX);
                let slider =
                    style::slider(ui, &mut level, BlurStrength::MIN..=BlurStrength::MAX, width)
                        .on_hover_text(tr.get("blur-strength-hint"));
                self.settings.blur_strength = level;
                slider.widget_info(|| egui::WidgetInfo::slider(true, f64::from(level), &label));
                ui.label(level.to_string());
            });
        });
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
        let original = self.sample.original(ui.ctx());
        let masked = self
            .sample
            .texture(ui.ctx(), &options, revision, overlay)
            .id();
        let gap = 8.;
        let width = (ui.available_width() - gap) / 2.;
        let natural = (width * 0.98).round();
        let height = self.sample_room.map_or(natural, |room| {
            room.min(natural).max(SAMPLE_MIN_HEIGHT).floor()
        });
        let size = egui::vec2(width, height);
        let shown = height / width;
        let top = (0.25 - shown / 2.).max(0.);
        let uv = egui::Rect::from_min_max(egui::pos2(0., top), egui::pos2(1., top + shown));
        let p = Palette::of(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (id, key, alt) in [
                (original, "sample-before", "sample-before"),
                (masked, "sample-after", "sample-alt"),
            ] {
                let image = egui::Image::new((id, size))
                    .uv(uv)
                    .corner_radius(style::THUMBNAIL_RADIUS)
                    .alt_text(self.tr.get(alt));
                let response = ui.add(image).on_hover_text(self.tr.get("sample-hint"));
                let rect = response.rect;
                ui.painter().rect_stroke(
                    rect,
                    style::THUMBNAIL_RADIUS,
                    egui::Stroke::new(1., p.separator),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    rect.center_bottom() + egui::vec2(0., 4.),
                    egui::Align2::CENTER_TOP,
                    self.tr.get(key),
                    egui::FontId::proportional(12.),
                    p.secondary,
                );
            }
        });
        ui.add_space(20.);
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
                self.last_removed = None;
                self.running = Some(running);
                self.board = Some(Board::new(Instant::now(), output, self.settings.advanced));
            }
            Err(e) => self.notices.push(e.to_string()),
        }
    }
}

/// The names of the rows under How share one column, so their controls start together.
fn how_label_width(ui: &egui::Ui, tr: &Translator) -> f32 {
    [
        "shape",
        "coverage",
        "strength",
        "fill-color",
        "custom-image",
    ]
    .into_iter()
    .map(|id| style::text_width(ui, &tr.get(id)))
    .fold(34.0, f32::max)
}
