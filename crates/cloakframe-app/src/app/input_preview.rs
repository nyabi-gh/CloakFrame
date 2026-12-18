//! A read-only view of an input, before any detection, edits or export.

use cloakframe_engine::scan::{MediaKind, ScannedFile};
use eframe::egui;

use crate::i18n::Translator;
use crate::style::{self, Palette, icon};
use crate::thumbnails::Thumbnails;

use super::AppState;

pub(super) struct Preview {
    index: usize,
    from: egui::Id,
    // A separate, bounded cache keeps the grid at thumbnail resolution while browsing.
    pictures: Thumbnails,
}

impl AppState {
    pub(super) fn open_input_preview(&mut self, index: usize, from: egui::Id, ctx: &egui::Context) {
        let video = self.tools.ffmpeg.clone().zip(self.tools.ffprobe.clone());
        match Thumbnails::for_inputs(ctx, video, true) {
            Ok(pictures) => {
                self.input_preview = Some(Preview {
                    index,
                    from,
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
        if preview.show(ctx, &found.files, &self.tr) {
            ctx.memory_mut(|memory| memory.request_focus(preview.from));
            self.input_preview = None;
            ctx.request_repaint();
        }
    }
}

impl Preview {
    pub(super) fn wait(&mut self, ctx: &egui::Context) {
        self.pictures.wait(ctx);
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, last: usize, tr: &Translator) -> bool {
        let p = Palette::of(ui);
        let mut close = false;
        ui.horizontal(|ui| {
            style::group_title(ui, &tr.get("input-preview"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = style::toolbar_icon(ui, &tr.get("shortcuts-close"), true, icon::close)
                    .clicked();
                if last == 0 {
                    return;
                }
                ui.add_space(10.);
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
                } else if prev.clicked() {
                    self.index -= 1;
                }
            });
        });
        close
    }

    fn show(&mut self, ctx: &egui::Context, files: &[ScannedFile], tr: &Translator) -> bool {
        if self.index >= files.len() {
            return true;
        }
        let last = files.len() - 1;
        self.pictures.take(ctx);
        let key = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let mut close = false;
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
                if key(egui::Key::ArrowLeft) {
                    self.index = self.index.saturating_sub(1);
                } else if key(egui::Key::ArrowRight) {
                    self.index = (self.index + 1).min(last);
                }
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        close = self.toolbar(ui, last, tr);
                    });
                let file = &files[self.index];
                let name = file.relative.display().to_string();
                let (area, _) =
                    ui.allocate_exact_size(egui::vec2(size.x, size.y - 90.), egui::Sense::hover());
                ui.painter().rect_filled(area, 0, p.canvas);
                let inner = area.shrink(12.);
                match self.pictures.get(&file.path, file.kind) {
                    Some(Some(texture)) => {
                        let frame = style::contain(texture.size_vec2(), inner);
                        ui.put(
                            frame,
                            egui::Image::new(texture)
                                .fit_to_exact_size(frame.size())
                                .alt_text(&name),
                        );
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
        close || modal.should_close()
    }
}
