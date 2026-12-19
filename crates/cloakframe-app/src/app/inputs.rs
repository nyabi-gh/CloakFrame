use cloakframe_engine::scan::{MediaKind, ScannedFile};
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::a11y;
use crate::i18n::Translator;
use crate::style::{self, Palette, icon};
use crate::thumbnails::Thumbnails;

use super::{AppState, Command, SettingsTab, region};

impl AppState {
    pub(super) fn input_header(&mut self, ui: &mut egui::Ui) {
        if self.inputs.is_empty() {
            self.undo_remove_bar(ui);
            return;
        }
        let p = *Palette::of(ui);
        let tr = self.tr.clone();
        let scanning = self.scanning.is_some();
        let (photos, videos) = self.found.as_ref().map_or((0, 0), |found| {
            let photos = found
                .files
                .iter()
                .filter(|file| file.kind == MediaKind::Image)
                .count();
            (photos, found.files.len() - photos)
        });
        let counts = (photos + videos > 0).then(|| {
            tr.with(
                match (photos, videos) {
                    (0, _) => "found-videos",
                    (_, 0) => "found-photos",
                    _ => "found-counts",
                },
                &[
                    ("photos", FluentValue::from(photos)),
                    ("videos", FluentValue::from(videos)),
                ],
            )
        });
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(18, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let actions = style::button_width(ui, &tr.get("clear-list"), false)
                    + style::button_width(ui, &tr.get("add"), true)
                    + 125.;
                let heading_width = style::text_width(ui, &tr.get("input-title"))
                    + 36.
                    + counts.as_ref().map_or(0., |v| style::text_width(ui, v))
                    + if scanning { 28. } else { 0. };
                let compact = counts.is_some() && ui.available_width() < actions + heading_width;
                let heading = |ui: &mut egui::Ui| {
                    ui.label(
                        egui::RichText::new(tr.get("input-title"))
                            .font(style::medium(15.))
                            .color(p.text),
                    );
                    if let Some(detail) = &counts {
                        ui.label(egui::RichText::new(detail).size(13.).color(p.secondary));
                    }
                    if scanning && counts.is_some() {
                        ui.spinner();
                    }
                };
                ui.horizontal(|ui| {
                    heading(ui);
                    if !compact {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            self.input_actions(ui, counts.is_some())
                        });
                    }
                });
                if compact {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), style::BUTTON_HEIGHT),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| self.input_actions(ui, counts.is_some()),
                    );
                }
                let options = &self.settings.advanced;
                let photo = (photos > 0 && options.keep_metadata).then_some(if options.keep_gps {
                    "gps-kept"
                } else {
                    "metadata-kept"
                });
                let audio = (videos > 0).then_some(if options.remove_audio {
                    "audio-removed"
                } else {
                    "audio-kept"
                });
                if photo.is_some() || audio.is_some() {
                    let mut output = false;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        for (key, hint) in
                            [(audio, "remove-audio-hint"), (photo, "keep-metadata-hint")]
                        {
                            let Some(key) = key else { continue };
                            let color = if key == "audio-removed" {
                                p.saved
                            } else {
                                p.needs_review
                            };
                            let button = ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(tr.get(key)).size(13.).color(color),
                                    )
                                    .min_size(egui::vec2(0., 27.))
                                    .corner_radius(style::BUTTON_RADIUS),
                                )
                                .on_hover_text(tr.get(hint))
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            style::focus_ring(ui, &button);
                            output |= button.clicked();
                        }
                    });
                    if output {
                        self.open_settings(Some(SettingsTab::Output), ui.ctx());
                    }
                }
            });
        self.undo_remove_bar(ui);
    }

    fn undo_remove_bar(&mut self, ui: &mut egui::Ui) {
        let Some(removed) = &self.last_removed else {
            return;
        };
        let count = removed.count;
        let p = *Palette::of(ui);
        let tr = self.tr.clone();
        let mut undo = false;
        let mut dismiss = false;
        let bar = egui::Frame::NONE
            .fill(p.window)
            .inner_margin(egui::Margin::symmetric(18, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(tr.with(
                            "inputs-removed-undo",
                            &[("count", FluentValue::from(count))],
                        ))
                        .size(13.)
                        .color(p.body),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if style::icon_button(ui, &tr.get("close"), icon::close).clicked() {
                            dismiss = true;
                        }
                        if style::small(ui, &tr.get("editor-undo"), false).clicked() {
                            undo = true;
                        }
                    });
                });
            });
        ui.painter().hline(
            bar.response.rect.x_range(),
            bar.response.rect.bottom() - 0.5,
            egui::Stroke::new(1., p.faint_line),
        );
        if undo {
            let ctx = ui.ctx().clone();
            self.undo_remove_inputs(&ctx);
        } else if dismiss {
            self.last_removed = None;
        }
    }

    fn input_actions(&mut self, ui: &mut egui::Ui, has_files: bool) {
        let tr = self.tr.clone();
        ui.spacing_mut().item_spacing.x = 5.;
        if has_files {
            let button = style::action(
                ui,
                &tr.get("add"),
                true,
                egui::Vec2::ZERO,
                Some(icon::plus),
                false,
            );
            egui::Popup::menu(&button).show(|ui| {
                if ui.button(tr.get("add-menu-files")).clicked() {
                    self.command(Command::AddFiles);
                }
                if ui.button(tr.get("add-menu-folder")).clicked() {
                    self.command(Command::AddFolder);
                }
            });
        }
        if style::plain(ui, tr.get("clear-list")).clicked() {
            self.clear_inputs();
        }
        if has_files {
            let (line, _) = ui.allocate_exact_size(egui::vec2(1., 18.), egui::Sense::hover());
            ui.painter().vline(
                line.left(),
                line.y_range(),
                egui::Stroke::new(1., Palette::of(ui).border),
            );
            for (list, key, draw) in [
                (true, "list-view", icon::list as style::Icon),
                (false, "grid-view", icon::grid),
            ] {
                let label = tr.get(key);
                if style::icon_toggle(ui, &label, self.list_view == list, draw).clicked() {
                    self.list_view = list;
                }
            }
        }
    }

    pub(super) fn drop_here(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = *Palette::of(ui);
        let hovering = ctx.input(|i| i.raw.hovered_files.len());
        let tr = self.tr.clone();
        let scanning = self.scanning.is_some();
        let title = if hovering > 0 {
            tr.with("drop-release", &[("count", FluentValue::from(hovering))])
        } else {
            tr.get(if scanning { "scanning" } else { "drop-title" })
        };
        let rect = ui.available_rect_before_wrap();
        let inner = rect.shrink(12.);
        if !inner.is_positive() {
            return;
        }
        if hovering > 0 {
            ui.painter().rect_filled(inner, 8, p.selected);
            drop_outline(ui.painter(), inner, p.focus);
        } else {
            drop_outline(ui.painter(), inner.shrink(6.), p.border);
        }
        let file = tr.get("choose-files");
        let folder = tr.get("choose-input-folder");
        let width = style::button_width(ui, &file, true)
            .max(style::button_width(ui, &folder, true))
            .max(108.);
        let gap = 9.;
        let stack = width * 2. + gap > inner.width();
        let extra_row = if stack { 34. + gap } else { 0. };
        let room = inner.height() - extra_row;
        let hint = room >= 142.;
        let formats =
            room >= 280. && inner.width() >= style::text_width(ui, &tr.get("drop-formats"));
        let height = if hint { 108. } else { 72. } + extra_row;
        let start = inner.center().y - height.min(inner.height()) / 2.;
        // Scanning should not move the file and folder buttons.
        if scanning && hovering == 0 && room >= 215. {
            let center = egui::pos2(inner.center().x, start - 32.);
            egui::Spinner::new().color(p.body).paint_at(
                ui,
                egui::Rect::from_center_size(center, egui::Vec2::splat(30.)),
            );
        }
        if formats {
            ui.painter().text(
                inner.center_bottom() - egui::vec2(0., 8.),
                egui::Align2::CENTER_BOTTOM,
                tr.get("drop-formats"),
                egui::FontId::proportional(12.),
                p.secondary,
            );
        }
        let content = egui::Rect::from_x_y_ranges(inner.x_range(), start..=inner.bottom());
        region(ui, content, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("drop-area")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.;
                        ui.label(
                            egui::RichText::new(title)
                                .font(style::medium(if inner.width() < 360. { 17. } else { 20. }))
                                .color(p.text),
                        );
                        if hint {
                            ui.add_space(5.);
                            ui.label(
                                egui::RichText::new(tr.get("drop-hint"))
                                    .size(14.)
                                    .color(p.secondary),
                            );
                        }
                        ui.add_space(if hint { 21. } else { 9. });
                        let mut choose = |ui: &mut egui::Ui| {
                            for (cmd, text, shortcut) in [
                                (Command::AddFiles, &file, "O"),
                                (Command::AddFolder, &folder, "Shift+O"),
                            ] {
                                let modifier = if cfg!(target_os = "macos") {
                                    "Cmd"
                                } else {
                                    "Ctrl"
                                };
                                let response = style::action(
                                    ui,
                                    text,
                                    true,
                                    egui::vec2(width, 34.),
                                    None,
                                    cmd == Command::AddFiles,
                                )
                                .on_hover_text(format!("{modifier}+{shortcut}"));
                                if response.clicked() {
                                    self.command(cmd);
                                }
                            }
                        };
                        if stack {
                            ui.spacing_mut().item_spacing.y = gap;
                            choose(ui);
                        } else {
                            ui.allocate_ui_with_layout(
                                egui::vec2(width * 2. + gap, 34.),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    choose(ui);
                                },
                            );
                        }
                    });
                });
        });
    }

    /// The thumbnails of what was found, which the grid and the run's rows share.
    pub(super) fn open_thumbnails(&mut self, ctx: &egui::Context) {
        let single = self.found.as_ref().is_some_and(|f| f.files.len() == 1);
        if self.thumbnails.as_ref().is_none_or(|t| t.single != single) {
            let video = self.tools.ffmpeg.clone().zip(self.tools.ffprobe.clone());
            match Thumbnails::for_inputs(ctx, video, single) {
                Ok(thumbnails) => self.thumbnails = Some(thumbnails),
                Err(e) => {
                    self.thumbnails = None;
                    self.notices.push(e.to_string());
                }
            }
        }
        if let Some(thumbnails) = &mut self.thumbnails {
            thumbnails.take(ctx);
        }
    }

    pub(super) fn file_grid(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
        let mut preview = None;
        let list_view = self.list_view;
        egui::ScrollArea::vertical()
            .id_salt(("files", list_view))
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 20,
                        right: 20,
                        top: 0,
                        bottom: 20,
                    })
                    .show(ui, |ui| {
                        let mut tiles = InputTiles {
                            list_view,
                            thumbnails,
                            preview: &mut preview,
                            tr,
                        };
                        a11y::list(ui, &list, |ui| {
                            remove = tiles.show(ui, &found.files, drop_rect.height() - 20.);
                        });
                    });
            });
        if hovering > 0 {
            let overlay = drop_rect.shrink(12.);
            ui.painter()
                .rect_filled(overlay, 16, p.window.gamma_multiply(0.94));
            drop_outline(ui.painter(), overlay, p.focus);
            let text = tr.with("drop-release", &[("count", FluentValue::from(hovering))]);
            ui.painter().text(
                overlay.center(),
                egui::Align2::CENTER_CENTER,
                text,
                style::medium(19.),
                p.text,
            );
        }
        if let Some(path) = remove {
            self.remove_input(&path);
        } else if let Some((index, from)) = preview
            && self.scanning.is_none()
        {
            self.open_input_preview(index, from, ctx);
        }
    }
}

struct InputTiles<'a> {
    list_view: bool,
    thumbnails: &'a mut Option<Thumbnails>,
    preview: &'a mut Option<(usize, egui::Id)>,
    tr: &'a Translator,
}

impl InputTiles<'_> {
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        files: &[ScannedFile],
        height: f32,
    ) -> Option<std::path::PathBuf> {
        let (gap_x, gap_y) = if self.list_view { (0., 0.) } else { (16., 20.) };
        let width = ui.available_width();
        let single = !self.list_view && files.len() == 1;
        let columns = if self.list_view || single {
            1
        } else {
            let fit = ((width + gap_x) / (style::GRID_MIN_CELL + gap_x))
                .floor()
                .max(1.) as usize;
            // Use the biggest contact sheet that fits without scrolling. Large
            // batches keep their dense grid, even on a very tall display.
            let min = ((width + gap_x) / (370. + gap_x)).ceil() as usize;
            (min.max(2)..=fit)
                .find(|&columns| {
                    let rows = files.len().div_ceil(columns);
                    let cell = (width + gap_x) / columns as f32 - gap_x;
                    (cell * 0.75 + 26. + gap_y) * rows as f32 - gap_y <= height
                })
                .unwrap_or(fit)
        };
        let cell = (width + gap_x) / columns as f32 - gap_x;
        let cell_height = if self.list_view {
            64.
        } else if single {
            height.clamp(124., 840.)
        } else {
            cell * 0.75 + 26.
        };
        let rows = files.len().div_ceil(columns);
        let grid_size = egui::vec2(
            width,
            rows as f32 * cell_height + rows.saturating_sub(1) as f32 * gap_y,
        );
        ui.spacing_mut().item_spacing = egui::vec2(gap_x, gap_y);
        let (grid, _) = ui.allocate_exact_size(grid_size, egui::Sense::hover());
        let mut remove = None;
        for (i, file) in files.iter().enumerate() {
            let (row, column) = (i / columns, i % columns);
            let rect = egui::Rect::from_min_size(
                grid.min
                    + egui::vec2(
                        column as f32 * (cell + gap_x),
                        row as f32 * (cell_height + gap_y),
                    ),
                egui::vec2(cell, cell_height),
            );
            if self.tile(ui, i, rect, file, single) {
                remove = Some(file.path.clone());
            }
        }
        remove
    }

    fn tile(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        rect: egui::Rect,
        file: &ScannedFile,
        single: bool,
    ) -> bool {
        let tr = self.tr;
        let p = *Palette::of(ui);
        let list_view = self.list_view;
        let name = file.relative.display().to_string();
        let kind = match file.kind {
            MediaKind::Image => "found-photo",
            MediaKind::Video => "found-video",
        };
        let described = tr.with(kind, &[("name", FluentValue::from(name.as_str()))]);
        let response = ui.interact(
            rect,
            ui.make_persistent_id(("file", i)),
            egui::Sense::click(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &described));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_description(tr.get("input-preview"));
        });

        let texture = if ui.is_rect_visible(rect) {
            self.thumbnails
                .as_mut()
                .and_then(|t| t.get(&file.path, file.kind).flatten())
        } else {
            None
        };
        let picture = if list_view {
            egui::Rect::from_min_size(rect.min + egui::vec2(10., 11.), egui::vec2(56., 42.))
        } else {
            let area =
                egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), rect.height() - 26.));
            if single && let Some(image) = texture {
                style::contain(image.size_vec2(), area)
            } else {
                area
            }
        };
        let out = remove_button(
            ui,
            i,
            if list_view { rect } else { picture },
            &name,
            tr,
            list_view,
        );
        if out.gained_focus() || response.gained_focus() {
            response.scroll_to_me(None);
        }
        if response.clicked() {
            *self.preview = Some((i, response.id));
        }
        if !ui.is_rect_visible(rect) {
            return out.clicked();
        }
        let hovered = ui.rect_contains_pointer(rect);
        if list_view {
            ui.painter()
                .rect_filled(rect, 0, if hovered { p.sidebar } else { p.window });
            ui.painter().hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                egui::Stroke::new(1., p.faint_line),
            );
        }
        let media_icon = match file.kind {
            MediaKind::Image => icon::drop_media as style::Icon,
            MediaKind::Video => icon::video,
        };
        if let Some(texture) = texture {
            style::thumbnail(ui, texture, picture);
        } else {
            ui.painter()
                .rect_filled(picture, style::THUMBNAIL_RADIUS, p.separator);
            media_icon(
                ui.painter(),
                egui::Rect::from_center_size(picture.center(), egui::Vec2::splat(26.)),
                p.secondary,
            );
        }
        ui.painter().rect_stroke(
            picture,
            style::THUMBNAIL_RADIUS,
            egui::Stroke::new(1.0, if hovered { p.border } else { p.faint_line }),
            egui::StrokeKind::Inside,
        );
        let seconds = self.thumbnails.as_ref().and_then(|t| t.seconds(&file.path));
        if list_view {
            let left = picture.right() + 14.;
            let width = (out.rect.left() - left - 10.).max(1.);
            style::text_line(
                ui,
                &name,
                egui::pos2(left, rect.top() + 11.),
                width,
                style::medium(14.),
                p.text,
            );
            let kind = match file.kind {
                MediaKind::Image => "file-photo",
                MediaKind::Video => "file-video",
            };
            let mut detail = tr.get(kind);
            if let Some(ext) = file.path.extension() {
                detail.push_str(&format!("  ·  {}", ext.to_string_lossy().to_uppercase()));
            }
            if let Some(seconds) = seconds {
                detail.push_str(&format!("  ·  {}", duration(seconds)));
            }
            style::text_line(
                ui,
                &detail,
                egui::pos2(left, rect.top() + 34.),
                width,
                egui::FontId::proportional(12.),
                p.secondary,
            );
            if out.hovered() {
                ui.painter()
                    .rect_filled(out.rect, style::BUTTON_RADIUS, p.window);
            }
            icon::close(ui.painter(), out.rect.shrink(6.), p.body);
            style::focus_ring(ui, &out);
        } else {
            if let Some(seconds) = seconds {
                duration_badge(ui, picture, seconds);
            }
            let mut label = egui::pos2(
                picture.left().min(rect.right() - 165.).max(rect.left()),
                picture.bottom() + 7.,
            );
            if file.kind == MediaKind::Video {
                let glyph =
                    egui::Rect::from_min_size(label + egui::vec2(0., 1.), egui::Vec2::splat(15.));
                media_icon(ui.painter(), glyph, p.secondary);
                label.x += 21.;
            }
            if single {
                let kind_text = tr.get(match file.kind {
                    MediaKind::Image => "file-photo",
                    MediaKind::Video => "file-video",
                });
                let mut meta = kind_text;
                if let Some(ext) = file.path.extension() {
                    meta.push_str(&format!(" · {}", ext.to_string_lossy().to_uppercase()));
                }
                if let Some(seconds) = seconds {
                    meta.push_str(&format!(" · {}", duration(seconds)));
                }
                let meta_width = style::text_width(ui, &meta);
                let name_width = (rect.right() - label.x - meta_width - 12.).max(60.);
                style::text_line(
                    ui,
                    &name,
                    label,
                    name_width,
                    egui::FontId::proportional(13.),
                    p.text,
                );
                if picture.right() - (label.x + name_width) >= meta_width {
                    style::text_line(
                        ui,
                        &meta,
                        egui::pos2(picture.right() - meta_width, label.y + 1.),
                        meta_width,
                        egui::FontId::proportional(12.),
                        p.secondary,
                    );
                }
            } else {
                style::text_line(
                    ui,
                    &name,
                    label,
                    rect.right() - label.x,
                    egui::FontId::proportional(13.),
                    p.text,
                );
            }
            if hovered || out.has_focus() {
                paint_remove_button(ui, &out);
            }
        }
        style::focus_ring(ui, &response);
        if !out.hovered() {
            response
                .on_hover_cursor(egui::CursorIcon::ZoomIn)
                .on_hover_text(format!(
                    "{}\n{}",
                    tr.get("input-preview"),
                    file.path.display()
                ));
        }

        out.clicked()
    }
}

/// A video's length over the bottom right of its thumbnail, as m:ss.
fn duration_badge(ui: &egui::Ui, picture: egui::Rect, seconds: f64) {
    let text = duration(seconds);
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
    list: bool,
) -> egui::Response {
    let rect = if list {
        egui::Rect::from_center_size(
            egui::pos2(picture.right() - 26., picture.center().y),
            egui::Vec2::splat(30.),
        )
    } else {
        egui::Rect::from_min_size(
            egui::pos2(picture.right() - 32., picture.top() + 6.),
            egui::Vec2::splat(26.),
        )
    };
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

fn duration(seconds: f64) -> String {
    let whole = seconds.round() as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

fn drop_outline(painter: &egui::Painter, area: egui::Rect, color: egui::Color32) {
    let radius = 4.0_f32.min(area.width() / 2.).min(area.height() / 2.);
    let corners = area.shrink(radius);
    let mut path = Vec::new();
    for (i, center) in [
        corners.right_bottom(),
        corners.left_bottom(),
        corners.left_top(),
        corners.right_top(),
    ]
    .into_iter()
    .enumerate()
    {
        for step in 0..=8 {
            let angle = (i as f32 + step as f32 / 8.) * std::f32::consts::FRAC_PI_2;
            path.push(center + egui::Vec2::angled(angle) * radius);
        }
    }
    path.push(path[0]);
    painter.extend(egui::Shape::dashed_line(
        &path,
        egui::Stroke::new(1.5, color),
        6.,
        5.,
    ));
}
