use std::path::Path;

use cloakframe_engine::scan::MediaKind;
use eframe::egui;

use crate::i18n::Translator;
use crate::run::Board;
use crate::style::{self, Palette};
use crate::thumbnails::Thumbnails;

/// A single file leaves room to inspect the actual output. Never substitute the
/// original if the saved copy cannot be decoded.
pub(super) fn show(
    ui: &mut egui::Ui,
    board: &Board,
    thumbnails: &mut Thumbnails,
    compare: &mut bool,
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
                    ui.add(style::Check::new(compare, tr.get("result-compare")));
                });
            }
        },
    );
    let body = body.shrink2(egui::vec2(0., 5.));
    let mut image = |rect: egui::Rect, path: &Path, key| {
        let (picture, caption) = rect.split_top_bottom_at_y(rect.bottom() - 28.);
        let label = tr.get(key);
        ui.put(
            caption,
            egui::Label::new(egui::RichText::new(&label).size(13.).color(p.body)),
        );
        match thumbnails.get(path, kind) {
            Some(Some(texture)) => {
                let fitted = style::contain(texture.size_vec2(), picture);
                ui.put(
                    fitted,
                    egui::Image::new(texture)
                        .fit_to_exact_size(fitted.size())
                        .corner_radius(style::THUMBNAIL_RADIUS)
                        .alt_text(label),
                );
            }
            Some(None) => {
                ui.put(picture, egui::Label::new(tr.get("result-no-preview")));
            }
            None => {
                ui.put(picture, egui::Spinner::new());
            }
        }
    };
    match saved {
        Some(copy) if *compare => {
            let (left, right) = body.split_left_right_at_x(body.center().x);
            image(left.shrink2(egui::vec2(6., 0.)), input, "result-original");
            image(right.shrink2(egui::vec2(6., 0.)), copy, "result-copy");
        }
        Some(copy) => image(body, copy, "result-copy"),
        None => image(body, input, "result-original"),
    }
}
