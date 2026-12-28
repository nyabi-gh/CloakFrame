use std::path::{Path, PathBuf};

use cloakframe_engine::scan::MediaKind;
use eframe::egui;

use crate::i18n::Translator;
use crate::run::Board;
use crate::style::{self, Palette, icon};
use crate::thumbnails::{Thumbnails, VideoTools};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum CompareMode {
    #[default]
    Split,
    SideBySide,
}

pub(super) struct Comparison {
    compare: bool,
    mode: CompareMode,
    split: f32,
}

impl Default for Comparison {
    fn default() -> Self {
        Self {
            compare: false,
            mode: CompareMode::Split,
            split: 0.5,
        }
    }
}

impl Comparison {
    fn controls(&mut self, ui: &mut egui::Ui, tr: &Translator, toggle: bool) {
        if toggle {
            ui.add(style::Check::new(
                &mut self.compare,
                tr.get("result-compare"),
            ));
        }
        if self.compare {
            let modes = [
                (CompareMode::Split, tr.get("result-compare-split")),
                (CompareMode::SideBySide, tr.get("result-compare-side")),
            ];
            ui.allocate_ui_with_layout(
                egui::vec2(176., style::BUTTON_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.push_id("result-compare-mode", |ui| {
                        style::segmented(ui, &mut self.mode, &modes);
                    });
                },
            );
        }
    }

    fn paint(
        &mut self,
        ui: &mut egui::Ui,
        body: egui::Rect,
        input: &Path,
        saved: Option<&Path>,
        thumbnails: &mut Thumbnails,
        tr: &Translator,
    ) {
        let kind = MediaKind::of(input).unwrap_or(MediaKind::Image);
        match saved {
            Some(copy) if self.compare && self.mode == CompareMode::Split => {
                paint_split(ui, body, input, copy, kind, thumbnails, &mut self.split, tr);
            }
            Some(copy) if self.compare => {
                let (left, right) = body.split_left_right_at_x(body.center().x);
                paint_single(
                    ui,
                    left.shrink2(egui::vec2(6., 0.)),
                    input,
                    kind,
                    thumbnails,
                    &tr.get("result-original"),
                    tr,
                );
                paint_single(
                    ui,
                    right.shrink2(egui::vec2(6., 0.)),
                    copy,
                    kind,
                    thumbnails,
                    &tr.get("result-copy"),
                    tr,
                );
            }
            Some(copy) => {
                paint_single(ui, body, copy, kind, thumbnails, &tr.get("result-copy"), tr)
            }
            None => paint_single(
                ui,
                body,
                input,
                kind,
                thumbnails,
                &tr.get("result-original"),
                tr,
            ),
        }
    }
}

pub(super) enum ModalAct {
    None,
    Close,
    Show(bool),
}

pub(super) struct SavedPreview {
    pub(super) original: PathBuf,
    pub(super) copy: PathBuf,
    pub(super) status: &'static str,
    pub(super) from: egui::Id,
    pub(super) from_queue: bool,
}

pub(super) struct CompareModal {
    pub(super) saved: SavedPreview,
    comparison: Comparison,
    pub(super) pictures: Thumbnails,
}

fn file_label(ui: &mut egui::Ui, text: &str, size: f32) {
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let color = Palette::of(ui).secondary;
        ui.add(egui::Label::new(egui::RichText::new(text).size(size).color(color)).truncate())
            .on_hover_text(text);
    });
}

impl CompareModal {
    pub(super) fn open(
        saved: SavedPreview,
        video: Option<VideoTools>,
        ctx: &egui::Context,
    ) -> Result<Self, String> {
        let pictures = Thumbnails::for_inputs(ctx, video, true).map_err(|e| e.to_string())?;
        Ok(Self {
            comparison: Comparison {
                compare: !saved.from_queue,
                ..Default::default()
            },
            saved,
            pictures,
        })
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, tr: &Translator) -> ModalAct {
        self.pictures.take(ctx);
        let mut act = ModalAct::None;
        let name = self
            .saved
            .copy
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = tr.get(if self.saved.from_queue {
            "result-copy"
        } else {
            "result-compare"
        });
        let modal = egui::Modal::new(egui::Id::unique("result-compare-modal"))
            .frame(style::dialog_frame(ctx))
            .backdrop_color(style::dialog_backdrop(ctx))
            .show(ctx, |ui| {
                let size = (ctx.content_rect().size() - egui::vec2(76., 64.))
                    .min(egui::vec2(1480., 1020.))
                    .max(egui::vec2(380., 260.));
                ui.set_width(size.x);
                ui.spacing_mut().item_spacing.y = 0.;
                let p = *Palette::of(ui);
                ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                    node.set_role(egui::accesskit::Role::Dialog);
                    node.set_label(title.as_str());
                });
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let status = self.saved.status;
                            style::status_dot(
                                ui,
                                if status == "state-published" {
                                    p.saved
                                } else {
                                    p.needs_review
                                },
                            );
                            style::group_title(ui, &tr.get(status));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if style::toolbar_icon(
                                        ui,
                                        &tr.get("shortcuts-close"),
                                        true,
                                        icon::close,
                                    )
                                    .clicked()
                                    {
                                        act = ModalAct::Close;
                                    }
                                    self.comparison.controls(ui, tr, self.saved.from_queue);
                                    file_label(ui, &name, 13.);
                                },
                            );
                        });
                    });
                let (area, _) =
                    ui.allocate_exact_size(egui::vec2(size.x, size.y - 100.), egui::Sense::hover());
                ui.painter().rect_filled(area, 0, p.canvas);
                self.comparison.paint(
                    ui,
                    area.shrink(14.),
                    &self.saved.original,
                    Some(&self.saved.copy),
                    &mut self.pictures,
                    tr,
                );
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if MediaKind::of(&self.saved.copy) == Some(MediaKind::Video) {
                                ui.label(
                                    egui::RichText::new(tr.get("result-first-frame"))
                                        .size(13.)
                                        .color(p.secondary),
                                );
                                ui.separator();
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if style::outlined(ui, tr.get("item-open")).clicked() {
                                        act = ModalAct::Show(true);
                                    }
                                    if style::outlined(ui, tr.get("item-reveal")).clicked() {
                                        act = ModalAct::Show(false);
                                    }
                                    file_label(ui, &self.saved.copy.display().to_string(), 12.);
                                },
                            );
                        });
                    });
            });
        if modal.should_close() {
            ModalAct::Close
        } else {
            act
        }
    }
}

/// A single file leaves room to inspect the actual output. Never substitute the
/// original if the saved copy cannot be decoded.
pub(super) fn show(
    ui: &mut egui::Ui,
    board: &Board,
    thumbnails: &mut Thumbnails,
    comparison: &mut Comparison,
    tr: &Translator,
    height: f32,
) {
    let [(item, input)] = board.items.as_slice() else {
        return;
    };
    let saved = board.saved_path(*item);
    if saved.is_none() && !board.can_review(*item) {
        return;
    }
    let p = *Palette::of(ui);
    let kind = MediaKind::of(input).unwrap_or(MediaKind::Image);
    let (area, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height.max(190.)),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(area, 0, p.empty);
    let inner = area.shrink2(egui::vec2(24., 14.));
    let (bar, body) = inner.split_top_bottom_at_y(inner.top() + style::BUTTON_HEIGHT);
    let label = if kind == MediaKind::Video {
        tr.get("result-first-frame")
    } else {
        tr.get("result-photo")
    };
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(bar)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.label(
                egui::RichText::new(label)
                    .font(style::medium(14.))
                    .color(p.text),
            );
            if saved.is_some() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    comparison.controls(ui, tr, true);
                });
            }
        },
    );
    comparison.paint(
        ui,
        body.shrink2(egui::vec2(0., 5.)),
        input,
        saved,
        thumbnails,
        tr,
    );
}

fn paint_single(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    path: &Path,
    kind: MediaKind,
    thumbnails: &mut Thumbnails,
    caption_text: &str,
    tr: &Translator,
) {
    let p = Palette::of(ui);
    let (picture, caption) = rect.split_top_bottom_at_y(rect.bottom() - 28.);
    ui.put(
        caption,
        egui::Label::new(egui::RichText::new(caption_text).size(13.).color(p.body)),
    );
    match thumbnails.get(path, kind) {
        Some(Some(texture)) => {
            let fitted = style::contain(texture.size_vec2(), picture);
            ui.put(
                fitted,
                egui::Image::new(texture)
                    .fit_to_exact_size(fitted.size())
                    .corner_radius(style::THUMBNAIL_RADIUS)
                    .alt_text(caption_text),
            );
        }
        Some(None) => {
            ui.put(picture, egui::Label::new(tr.get("result-no-preview")));
        }
        None => {
            ui.put(picture, egui::Spinner::new());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_split(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    original: &Path,
    copy: &Path,
    kind: MediaKind,
    thumbnails: &mut Thumbnails,
    split: &mut f32,
    tr: &Translator,
) {
    let p = *Palette::of(ui);
    let (picture, caption) = rect.split_top_bottom_at_y(rect.bottom() - 28.);
    let orig_tex = thumbnails.get(original, kind).map(|o| o.cloned());
    let copy_tex = thumbnails.get(copy, kind).map(|o| o.cloned());
    match (orig_tex, copy_tex) {
        (Some(Some(orig)), Some(Some(saved))) => {
            let fitted = style::contain(saved.size_vec2(), picture);
            let response = ui
                .interact(
                    fitted,
                    ui.make_persistent_id("wipe-compare"),
                    egui::Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if let Some(pos) = response.interact_pointer_pos()
                && (response.clicked() || response.dragged())
            {
                *split = ((pos.x - fitted.left()) / fitted.width().max(1.0)).clamp(0.02, 0.98);
            }
            if let Some(percent) = crate::a11y::horizontal_slider(
                ui,
                &response,
                &tr.get("result-compare-divider"),
                (*split * 100.).round() as u64,
                2..=98,
            ) {
                *split = percent as f32 / 100.;
            }
            style::focus_ring(ui, &response);
            let x = fitted.left() + fitted.width() * *split;
            let (left_rect, right_rect) = fitted.split_left_right_at_x(x);
            let left_uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(*split, 1.0));
            let right_uv = egui::Rect::from_min_max(egui::pos2(*split, 0.0), egui::pos2(1.0, 1.0));
            let painter = ui.painter();
            painter.image(orig.id(), left_rect, left_uv, egui::Color32::WHITE);
            painter.image(saved.id(), right_rect, right_uv, egui::Color32::WHITE);
            painter.rect_stroke(
                fitted,
                style::THUMBNAIL_RADIUS,
                egui::Stroke::new(1.0, p.border),
                egui::StrokeKind::Inside,
            );
            painter.vline(
                x,
                fitted.y_range(),
                egui::Stroke::new(2.0, egui::Color32::WHITE),
            );
            let knob = egui::pos2(x, fitted.center().y);
            painter.circle(
                knob,
                11.0,
                egui::Color32::WHITE,
                egui::Stroke::new(1.5, p.focus),
            );
            let arrow_stroke = egui::Stroke::new(1.5, p.on_primary);
            painter.add(egui::Shape::line(
                vec![
                    knob + egui::vec2(-2.0, -3.5),
                    knob + egui::vec2(-5.5, 0.0),
                    knob + egui::vec2(-2.0, 3.5),
                ],
                arrow_stroke,
            ));
            painter.add(egui::Shape::line(
                vec![
                    knob + egui::vec2(2.0, -3.5),
                    knob + egui::vec2(5.5, 0.0),
                    knob + egui::vec2(2.0, 3.5),
                ],
                arrow_stroke,
            ));
            let badge = |side: egui::Rect, align: egui::Align2, text: String| {
                let galley = painter.layout_no_wrap(
                    text,
                    egui::FontId::proportional(11.0),
                    egui::Color32::WHITE,
                );
                let size = galley.size() + egui::vec2(10.0, 4.0);
                // A caption must not cross the divider and label the other image.
                let inset = side.shrink(8.);
                if inset.width() < size.x || inset.height() < size.y {
                    return;
                }
                let rect = align.align_size_within_rect(size, inset);
                painter.rect_filled(rect, 4.0, egui::Color32::from_black_alpha(180));
                painter.galley(
                    rect.min + egui::vec2(5.0, 2.0),
                    galley,
                    egui::Color32::WHITE,
                );
            };
            badge(left_rect, egui::Align2::LEFT_TOP, tr.get("result-original"));
            badge(right_rect, egui::Align2::RIGHT_TOP, tr.get("result-copy"));
            ui.put(
                caption,
                egui::Label::new(
                    egui::RichText::new(tr.get("result-compare-drag-hint"))
                        .size(12.0)
                        .color(p.secondary),
                ),
            );
        }
        (Some(None), _) | (_, Some(None)) => {
            ui.put(picture, egui::Label::new(tr.get("result-no-preview")));
        }
        _ => {
            ui.put(picture, egui::Spinner::new());
        }
    }
}
