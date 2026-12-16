use eframe::egui;
use fluent_bundle::FluentValue;

use crate::i18n::{Language, Translator};
use crate::settings::{FaceModel, Theme, VideoCodec, VideoQuality};
use crate::style::{self, Palette, icon};

use super::{AppState, SettingsTab, region, sidebar_text};

const DIALOG_WIDTH: f32 = 776.0;
const DIALOG_MAX_HEIGHT: f32 = 610.0;
const DIALOG_TABS_WIDTH: f32 = 190.0;
/// The least room left above and below the settings dialog.
const DIALOG_MARGIN: f32 = 24.0;
const DIALOG_FOOTER_HEIGHT: f32 = 64.0;

/// The words of the sensitivity slider's steps, least sensitive first.
const SENSITIVITY_LEVELS: [&str; 5] = [
    "sensitivity-lowest",
    "sensitivity-low",
    "sensitivity-default",
    "sensitivity-high",
    "sensitivity-highest",
];

impl AppState {
    pub(super) fn open_settings(&mut self, tab: Option<SettingsTab>, ctx: &egui::Context) {
        self.dialog_open = true;
        if let Some(tab) = tab {
            self.settings_tab = tab;
        }
        self.models.check(ctx);
        self.gpu_pack.check();
    }

    /// The settings, in a dialog in the middle of the window over a darkened backdrop, one tab at
    /// a time. Its title and its Done line stay put while the tab between them scrolls.
    pub(super) fn settings_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialog_open {
            return;
        }
        let before = self.settings.clone();
        let tr = self.tr.clone();
        let p = *Palette::of_ctx(ctx);
        let id = egui::Id::unique("settings");
        let width = (ctx.content_rect().width() - 48.0).clamp(480.0, DIALOG_WIDTH);
        let height =
            (ctx.content_rect().height() - 2.0 * DIALOG_MARGIN).clamp(280.0, DIALOG_MAX_HEIGHT);
        let line = egui::Stroke::new(1.0, p.faint_line);
        let mut done = false;
        let modal = egui::Modal::new(id)
            .frame(style::dialog_frame(ctx))
            .backdrop_color(style::dialog_backdrop(ctx))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.set_max_width(width);
                let top = ui.cursor().top();
                ui.spacing_mut().item_spacing.y = 0.0;
                let label = tr.get("settings-title");
                ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                    node.set_role(egui::accesskit::Role::Dialog);
                    node.set_label(label.as_str());
                });
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(24, 14))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&label)
                                    .font(style::medium(19.0))
                                    .color(p.text),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let close = tr.get("close");
                                    if style::icon_button(ui, &close, style::icon::close).clicked()
                                    {
                                        done = true;
                                    }
                                },
                            );
                        });
                    });
                ui.painter()
                    .hline(ui.max_rect().x_range(), ui.min_rect().bottom(), line);
                // Lay out middle above footer explicitly so Tab visits tabs -> fields -> Done.
                let rest = egui::Rect::from_x_y_ranges(
                    ui.max_rect().x_range(),
                    ui.cursor().top()..=top + height,
                );
                ui.advance_cursor_after_rect(rest);
                let (middle, footer) =
                    rest.split_top_bottom_at_y(rest.bottom() - DIALOG_FOOTER_HEIGHT);
                let tabs_width = DIALOG_TABS_WIDTH.min(middle.width() * 0.3);
                let (tabs, pane) = middle.split_left_right_at_x(middle.left() + tabs_width);
                ui.painter().rect_filled(tabs, 0.0, p.empty);
                ui.painter().vline(tabs.right(), tabs.y_range(), line);
                region(ui, tabs, |ui| self.settings_tabs(ui, &tr));
                region(ui, pane, |ui| {
                    let compact = pane.height() < 460.;
                    ui.spacing_mut().item_spacing.y = if compact { 5. } else { 8. };
                    ui.spacing_mut().interact_size.y = if compact { 23. } else { 28. };
                    egui::ScrollArea::vertical()
                        .id_salt(("settings", self.settings_tab))
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            egui::Frame::NONE
                                .inner_margin(egui::Margin {
                                    left: 24,
                                    right: 24,
                                    top: if compact { 12 } else { 20 },
                                    bottom: if compact { 12 } else { 20 },
                                })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    match self.settings_tab {
                                        SettingsTab::General => self.general_settings(ui, &tr),
                                        SettingsTab::Detection => self.detection_settings(ui, &tr),
                                        SettingsTab::Output => self.output_settings(ui, &tr),
                                        SettingsTab::Models => self.model_settings(ui, &tr),
                                    }
                                });
                        });
                });
                ui.painter().hline(footer.x_range(), footer.top(), line);
                region(ui, footer, |ui| {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(24, 14))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), DIALOG_FOOTER_HEIGHT - 28.),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if style::primary_sized(
                                        ui,
                                        &tr.get("done"),
                                        true,
                                        egui::vec2(84., 36.),
                                    )
                                    .clicked()
                                    {
                                        done = true;
                                    }
                                    ui.add_space(16.0);
                                    if self.settings_tab != SettingsTab::Models {
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(
                                                        tr.get("settings-next-run"),
                                                    )
                                                    .size(12.0)
                                                    .color(p.secondary),
                                                );
                                            },
                                        );
                                    }
                                },
                            );
                        });
                });
            });
        if done || modal.should_close() {
            self.dialog_open = false;
        }
        if self.settings != before {
            self.save_settings();
        }
    }

    fn settings_tabs(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(12, 16))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                for (tab, key, draw) in [
                    (
                        SettingsTab::General,
                        "settings-tab-general",
                        icon::adjustments as style::Icon,
                    ),
                    (SettingsTab::Detection, "settings-tab-detection", icon::face),
                    (SettingsTab::Output, "settings-tab-output", icon::folder),
                    (SettingsTab::Models, "models-title", icon::download),
                ] {
                    let label = tr.get(key);
                    let selected = self.settings_tab == tab;
                    let item = style::sidebar_item(ui, selected, &label, 40.0, |ui, p| {
                        let color = if selected { p.accent } else { p.secondary };
                        let (rect, _) =
                            ui.allocate_exact_size(egui::Vec2::splat(18.), egui::Sense::hover());
                        draw(ui.painter(), rect, color);
                        ui.add(egui::Label::new(sidebar_text(&label, selected, p)).truncate());
                    });
                    if item.clicked() {
                        self.settings_tab = tab;
                    }
                }
            });
    }

    fn general_settings(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        style::group_title(ui, &tr.get("settings-appearance"));
        dialog_field(ui, &tr.get("language"), |ui| {
            let name = |language: Option<Language>| {
                language.map_or_else(|| tr.get("language-system"), |l| l.name().into())
            };
            let mut choice = self.settings.language;
            style::select(ui, "language", 220.0, name(choice), |ui| {
                for language in std::iter::once(None).chain(Language::ALL.map(Some)) {
                    ui.selectable_value(&mut choice, language, name(language));
                }
            })
            .response
            .widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr.get("language"))
            });
            if choice != self.settings.language {
                self.set_language(choice);
                ui.ctx().request_repaint();
            }
        });
        ui.label(egui::RichText::new(tr.get("theme")).color(Palette::of(ui).body));
        theme_picker(ui, tr, &mut self.settings.theme);
        dialog_section(ui, &tr.get("settings-performance"));
        ui.add(style::Check::new(
            &mut self.settings.advanced.gpu,
            tr.get("gpu"),
        ));
        dialog_hint(ui, tr.get("gpu-hint"));
        dialog_section(ui, &tr.get("settings-startup"));
        if ui
            .add(style::Check::new(
                &mut self.settings.check_updates,
                tr.get("menu-check-updates-on-start"),
            ))
            .changed()
            && !self.settings.check_updates
        {
            self.updates.forget_startup_check();
        }
    }

    fn detection_settings(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        let faces = self.settings.faces;
        let advanced = &mut self.settings.advanced;
        style::group_title(ui, &tr.get("settings-detector"));
        ui.label(tr.get("face-model"));
        ui.scope(|ui| {
            ui.add_enabled_ui(faces, |ui| {
                let models = [
                    (FaceModel::Accurate, tr.get("face-model-accurate")),
                    (FaceModel::Fast, tr.get("face-model-fast")),
                ];
                ui.push_id("face-model", |ui| {
                    style::segmented(ui, &mut advanced.face_model, &models);
                });
            });
            if !faces {
                ui.add_space(4.0);
                let p = Palette::of(ui);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(tr.get("face-model-disabled"))
                            .size(12.0)
                            .color(p.secondary),
                    )
                    .wrap(),
                );
            }
        });
        dialog_section(ui, &tr.get("settings-accuracy"));
        ui.scope(|ui| {
            advanced.sensitivity = advanced.sensitivity.clamp(1, 5);
            ui.horizontal(|ui| {
                let width = ui.available_width() - 90.0;
                let slider = style::slider(ui, &mut advanced.sensitivity, 1..=5, width);
                let level = tr.get(SENSITIVITY_LEVELS[usize::from(advanced.sensitivity) - 1]);
                slider.widget_info(|| {
                    let mut info = egui::WidgetInfo::slider(
                        true,
                        f64::from(advanced.sensitivity),
                        tr.get("sensitivity"),
                    );
                    info.current_text_value = Some(level.clone());
                    info
                });
                ui.label(
                    egui::RichText::new(level)
                        .font(style::medium(14.))
                        .color(Palette::of(ui).accent),
                );
            });
            let hint = tr.with(
                "sensitivity-hint",
                &[(
                    "score",
                    FluentValue::from(format!("{:.2}", advanced.score())),
                )],
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(hint)
                        .size(13.)
                        .color(Palette::of(ui).secondary),
                )
                .wrap(),
            );
        });
        ui.add_space(8.0);
        ui.add(style::Check::new(&mut advanced.tiles, tr.get("tiles")));
        dialog_hint(ui, tr.get("tiles-hint"));
    }

    fn output_settings(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        let advanced = &mut self.settings.advanced;
        style::group_title(ui, &tr.get("settings-photos"));
        ui.add_space(2.0);
        ui.add(style::Check::new(
            &mut advanced.keep_metadata,
            tr.get("keep-metadata"),
        ));
        ui.horizontal(|ui| {
            ui.add_space(DIALOG_HINT_INDENT);
            ui.add_enabled(
                advanced.keep_metadata,
                style::Check::new(&mut advanced.keep_gps, tr.get("keep-gps")),
            );
        });
        dialog_hint(ui, tr.get("keep-metadata-hint"));
        dialog_section(ui, &tr.get("settings-videos"));
        ui.add(style::Check::new(
            &mut advanced.remove_audio,
            tr.get("remove-audio"),
        ));
        dialog_hint(ui, tr.get("remove-audio-hint"));
        dialog_section(ui, &tr.get("settings-encoding"));
        let quality = |q: VideoQuality| match q {
            VideoQuality::High => "video-quality-high",
            VideoQuality::Balanced => "video-quality-balanced",
            VideoQuality::SpaceSaver => "video-quality-space-saver",
        };
        dialog_field(ui, &tr.get("video-quality"), |ui| {
            style::select(
                ui,
                "video-quality",
                220.0,
                tr.get(quality(advanced.video_quality)),
                |ui| {
                    for q in [
                        VideoQuality::High,
                        VideoQuality::Balanced,
                        VideoQuality::SpaceSaver,
                    ] {
                        ui.selectable_value(&mut advanced.video_quality, q, tr.get(quality(q)));
                    }
                },
            )
            .response
            .on_hover_text(tr.get("video-quality-hint"))
            .widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr.get("video-quality"))
            });
        });
        let codec = |c: VideoCodec| match c {
            VideoCodec::H264 => "video-codec-h264",
            VideoCodec::Hevc => "video-codec-hevc",
        };
        dialog_field(ui, &tr.get("video-codec"), |ui| {
            style::select(
                ui,
                "video-codec",
                220.0,
                tr.get(codec(advanced.video_codec)),
                |ui| {
                    for c in [VideoCodec::H264, VideoCodec::Hevc] {
                        ui.selectable_value(&mut advanced.video_codec, c, tr.get(codec(c)));
                    }
                },
            )
            .response
            .on_hover_text(tr.get("video-codec-hint"))
            .widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr.get("video-codec"))
            });
        });
    }

    fn model_settings(&mut self, ui: &mut egui::Ui, tr: &Translator) {
        self.models.rows(ui, tr);
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            dialog_section(ui, &tr.get("gpu-pack-title"));
            let restart = crate::run::loaded_accelerator()
                .is_some_and(|a| a != Some(cloakframe_engine::detect::runtime::Backend::Cuda));
            self.gpu_pack.rows(ui, tr, restart);
        }
    }

    pub fn theme_choice(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.theme;
        for (theme, id) in [
            (Theme::System, "theme-system"),
            (Theme::Light, "theme-light"),
            (Theme::Dark, "theme-dark"),
        ] {
            ui.radio_value(&mut self.settings.theme, theme, self.tr.get(id));
        }
        if self.settings.theme != before {
            self.save_settings();
        }
    }

    pub fn language_choice(&mut self, ui: &mut egui::Ui) {
        let current = self.settings.language;
        let mut choice = current;
        ui.radio_value(&mut choice, None, self.tr.get("language-system"));
        for language in Language::ALL {
            ui.radio_value(&mut choice, Some(language), language.name());
        }
        if choice != current {
            self.set_language(choice);
            self.save_settings();
        }
    }
}

/// A heading inside a tab of the settings dialog.
fn dialog_section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.);
    ui.separator();
    ui.add_space(4.);
    style::group_title(ui, title);
}

/// A row of the dialog: its name in a column of its own, the controls beside it.
fn dialog_field(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    if ui.available_width() >= 360. {
        style::field(ui, 120.0, label, add);
    } else {
        ui.label(label);
        add(ui);
    }
}

/// The width of a check box and its gap, by which what belongs to it is set in.
const DIALOG_HINT_INDENT: f32 = 23.0;

/// What the check box above it does.
fn dialog_hint(ui: &mut egui::Ui, text: String) {
    let p = Palette::of(ui);
    egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: DIALOG_HINT_INDENT as i8,
            ..Default::default()
        })
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(egui::RichText::new(text).size(13.0).color(p.secondary)).wrap(),
            );
        });
}

fn theme_picker(ui: &mut egui::Ui, tr: &Translator, selected: &mut Theme) {
    let p = Palette::of(ui);
    let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
    ui.horizontal(|ui| {
        for (theme, key) in [
            (Theme::System, "theme-system"),
            (Theme::Light, "theme-light"),
            (Theme::Dark, "theme-dark"),
        ] {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(width, 92.), egui::Sense::click());
            if response.clicked() {
                *selected = theme;
                ui.ctx().request_repaint();
            }
            let active = *selected == theme;
            let label = tr.get(key);
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), active, &label)
            });
            style::choice_surface(ui, &response, active);
            let sample = egui::Rect::from_min_max(
                rect.min + egui::vec2(10., 9.),
                rect.max - egui::vec2(10., 33.),
            );
            let paint = |painter: &egui::Painter, palette: &Palette| {
                painter.rect(
                    sample,
                    5,
                    palette.empty,
                    egui::Stroke::new(1., palette.border),
                    egui::StrokeKind::Inside,
                );
                let (top, body) = sample.shrink(1.).split_top_bottom_at_y(sample.top() + 11.);
                painter.rect_filled(top, 4, palette.window);
                painter.circle_filled(
                    egui::pos2(top.left() + 6., top.center().y),
                    2.5,
                    palette.primary,
                );
                let (files, panel) = body.split_left_right_at_x(body.left() + body.width() * 0.64);
                painter.rect_filled(panel, 2, palette.window);
                painter.rect_filled(
                    panel
                        .shrink(4.)
                        .split_top_bottom_at_y(panel.bottom() - 12.)
                        .1,
                    2,
                    palette.primary,
                );
                let (a, b) = files.shrink(4.).split_left_right_at_x(files.center().x);
                for tile in [a, b] {
                    painter.rect_filled(tile.shrink(1.), 2, palette.border);
                }
            };
            match theme {
                Theme::Light => paint(ui.painter(), &style::LIGHT),
                Theme::Dark => paint(ui.painter(), &style::DARK),
                Theme::System => {
                    let (left, right) = sample.split_left_right_at_x(sample.center().x);
                    paint(&ui.painter_at(left), &style::LIGHT);
                    paint(&ui.painter_at(right), &style::DARK);
                }
            }
            let color = if active { p.accent } else { p.body };
            ui.painter().text(
                rect.center_bottom() - egui::vec2(0., 17.),
                egui::Align2::CENTER_CENTER,
                label,
                style::medium(13.),
                color,
            );
            style::focus_ring(ui, &response);
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    });
}
