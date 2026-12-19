//! A read-only view of an input, before any detection, edits or export.

use std::path::PathBuf;

use cloakframe_engine::scan::{MediaKind, ScannedFile};
use eframe::egui;

use crate::i18n::Translator;
use crate::style::{self, Palette, icon};
use crate::thumbnails::Thumbnails;

use super::AppState;

pub(super) struct Preview {
    index: usize,
    from: egui::Id,
    zoom: f32,
    pan: egui::Vec2,
    // A separate, bounded cache keeps the grid at thumbnail resolution while browsing.
    pictures: Thumbnails,
}

enum PreviewAct {
    None,
    Close,
    Remove(PathBuf),
}

impl AppState {
    pub(super) fn open_input_preview(&mut self, index: usize, from: egui::Id, ctx: &egui::Context) {
        let video = self.tools.ffmpeg.clone().zip(self.tools.ffprobe.clone());
        match Thumbnails::for_inputs(ctx, video, true) {
            Ok(pictures) => {
                self.input_preview = Some(Preview {
                    index,
                    from,
                    zoom: 1.0,
                    pan: egui::Vec2::ZERO,
                    pictures,
                });
                ctx.request_discard("open input preview");
            }
            Err(e) => self.notices.push(e.to_string()),
        }
    }

    pub(super) fn show_input_preview(&mut self, ctx: &egui::Context) {
        let (Some(preview), Some(found)) = (&mut self.input_preview, &self.found) else {
            return;
        };
        match preview.show(ctx, &found.files, &self.tr) {
            PreviewAct::None => {}
            PreviewAct::Close => {
                ctx.memory_mut(|memory| memory.request_focus(preview.from));
                self.input_preview = None;
                ctx.request_repaint();
            }
            PreviewAct::Remove(path) => {
                let next_index = preview.index;
                let from = preview.from;
                self.remove_input(&path);
                if let Some(found) = &self.found
                    && !found.files.is_empty()
                {
                    let clamped = next_index.min(found.files.len() - 1);
                    self.open_input_preview(clamped, from, ctx);
                }
            }
        }
    }
}

impl Preview {
    pub(super) fn wait(&mut self, ctx: &egui::Context) {
        self.pictures.wait(ctx);
    }

    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
    }

    fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        last: usize,
        file: &ScannedFile,
        tr: &Translator,
    ) -> PreviewAct {
        let p = Palette::of(ui);
        let mut act = PreviewAct::None;
        ui.horizontal(|ui| {
            style::group_title(ui, &tr.get("input-preview"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if style::toolbar_icon(ui, &tr.get("shortcuts-close"), true, icon::close).clicked()
                {
                    act = PreviewAct::Close;
                }
                ui.add_space(6.);
                if style::small(ui, &tr.get("editor-remove"), true).clicked() {
                    act = PreviewAct::Remove(file.path.clone());
                }
                ui.add_space(6.);
                if self.zoom > 1.01 && style::small(ui, &tr.get("editor-fit"), true).clicked() {
                    self.reset_view();
                }
                if style::toolbar_icon(ui, &tr.get("editor-zoom-in"), self.zoom < 6.0, icon::plus)
                    .clicked()
                {
                    self.zoom = (self.zoom * 1.5).min(6.0);
                }
                if style::toolbar_icon(
                    ui,
                    &tr.get("editor-zoom-out"),
                    self.zoom > 1.01,
                    icon::minus,
                )
                .clicked()
                {
                    self.zoom = (self.zoom / 1.5).max(1.0);
                    if self.zoom <= 1.01 {
                        self.reset_view();
                    }
                }
                if last == 0 {
                    return;
                }
                ui.add_space(8.);
                let next =
                    style::toolbar_icon(ui, &tr.get("editor-next"), self.index < last, icon::next);
                let count = format!("{} / {}", self.index + 1, last + 1);
                ui.label(egui::RichText::new(count).color(p.body));
                let prev = style::toolbar_icon(
                    ui,
                    &tr.get("editor-previous"),
                    self.index > 0,
                    icon::previous,
                );
                if next.clicked() {
                    self.index += 1;
                    self.reset_view();
                } else if prev.clicked() {
                    self.index -= 1;
                    self.reset_view();
                }
            });
        });
        act
    }

    fn show(&mut self, ctx: &egui::Context, files: &[ScannedFile], tr: &Translator) -> PreviewAct {
        if self.index >= files.len() {
            return PreviewAct::Close;
        }
        let last = files.len() - 1;
        self.pictures.take(ctx);
        let key = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let mut act = PreviewAct::None;
        let modal = egui::Modal::new(egui::Id::unique("input-preview"))
            .frame(style::dialog_frame(ctx))
            .backdrop_color(style::dialog_backdrop(ctx))
            .show(ctx, |ui| {
                let size = (ctx.content_rect().size() - egui::vec2(76., 64.))
                    .min(egui::vec2(1550., 1100.))
                    .max(egui::vec2(320., 200.));
                ui.set_width(size.x);
                ui.spacing_mut().item_spacing.y = 0.;
                let p = Palette::of(ui);
                ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                    node.set_role(egui::accesskit::Role::Dialog);
                    node.set_label(tr.get("input-preview"));
                });
                if key(egui::Key::ArrowLeft) && self.index > 0 {
                    self.index -= 1;
                    self.reset_view();
                } else if key(egui::Key::ArrowRight) && self.index < last {
                    self.index += 1;
                    self.reset_view();
                } else if key(egui::Key::Plus) || key(egui::Key::Equals) {
                    self.zoom = (self.zoom * 1.5).min(6.0);
                } else if key(egui::Key::Minus) {
                    self.zoom = (self.zoom / 1.5).max(1.0);
                    if self.zoom <= 1.01 {
                        self.reset_view();
                    }
                } else if key(egui::Key::Num0) {
                    self.reset_view();
                }
                let file = &files[self.index];
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        act = self.toolbar(ui, last, file, tr);
                    });
                let name = file.relative.display().to_string();
                let (area, area_resp) = ui.allocate_exact_size(
                    egui::vec2(size.x, size.y - 90.),
                    egui::Sense::click_and_drag(),
                );
                if area_resp.hovered() {
                    let zoom_delta = ui.input(|i| i.zoom_delta());
                    if zoom_delta != 1.0 {
                        self.zoom = (self.zoom * zoom_delta).clamp(1.0, 6.0);
                        if self.zoom <= 1.01 {
                            self.reset_view();
                        }
                    }
                }
                if self.zoom > 1.01 && area_resp.dragged() {
                    self.pan += area_resp.drag_delta();
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if self.zoom > 1.01 && area_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if area_resp.double_clicked() {
                    if self.zoom > 1.01 {
                        self.reset_view();
                    } else {
                        self.zoom = 2.5;
                    }
                }
                ui.painter().rect_filled(area, 0, p.canvas);
                let inner = area.shrink(12.);
                match self.pictures.get(&file.path, file.kind) {
                    Some(Some(texture)) => {
                        let base = style::contain(texture.size_vec2(), inner);
                        let scaled_size = base.size() * self.zoom;
                        let max_pan = ((scaled_size - inner.size()) / 2.0).max(egui::Vec2::ZERO);
                        self.pan = self.pan.clamp(-max_pan, max_pan);
                        let frame =
                            egui::Rect::from_center_size(inner.center() + self.pan, scaled_size);
                        let painter = ui.painter_at(area);
                        painter.image(
                            texture.id(),
                            frame,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                        let visible = frame.intersect(area);
                        let image_resp = ui.interact(
                            visible,
                            ui.make_persistent_id(("input-preview-image", self.index)),
                            egui::Sense::hover(),
                        );
                        image_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Image, true, &name)
                        });
                    }
                    Some(None) => {
                        ui.put(inner, egui::Label::new(tr.get("result-no-preview")));
                    }
                    None => {
                        ui.put(inner, egui::Spinner::new().size(26.));
                    }
                }
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if file.kind == MediaKind::Video {
                                ui.label(
                                    egui::RichText::new(tr.get("result-first-frame"))
                                        .size(13.)
                                        .color(p.secondary),
                                );
                                ui.separator();
                            }
                            ui.add(egui::Label::new(name).truncate())
                                .on_hover_text(file.path.display().to_string());
                        });
                    });
            });
        if matches!(act, PreviewAct::None) && modal.should_close() {
            PreviewAct::Close
        } else {
            act
        }
    }
}
