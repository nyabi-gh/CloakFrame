use eframe::egui;

use super::{CanvasTool, Go, ReviewScreen, file_name, place, row, step_from};
use crate::i18n::Translator;
use crate::style::{self, Palette, icon};

const SCALE_WIDTH: f32 = 58.;
const SPACE: f32 = 5.;
const DIVIDER_WIDTH: f32 = 13.;

impl ReviewScreen {
    pub(super) fn editor_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        bar: egui::Rect,
        title_left: f32,
        folder: &str,
        tr: &Translator,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let p = *Palette::of(ui);
        let item = editor.item;
        let open = self.review.is_open(item);
        let Some(stored) = self.review.order.iter().find(|i| i.item == item) else {
            return;
        };
        let name = file_name(stored);
        let place = place(&self.review, item, tr);
        let fit = tr.get("editor-fit");
        let preview = tr.get("editor-preview-toggle");
        let is_photo = editor.picture.is_some();
        let text = bar.width() >= 860.;
        let preview_width = if text {
            style::text_width(ui, &preview) + 44.
        } else {
            style::BUTTON_HEIGHT
        };
        let extra_tools = if is_photo { 2.0 } else { 1.0 };
        let width = (6. + extra_tools) * style::BUTTON_HEIGHT
            + 3. * DIVIDER_WIDTH
            + SCALE_WIDTH
            + style::button_width(ui, &fit, false)
            + preview_width
            + (11. + extra_tools) * SPACE;
        let right = bar.right() - 16.;
        let start = right - width;
        let mut go = None;
        row(
            ui,
            egui::Rect::from_x_y_ranges(title_left + 12. ..=start - 12., bar.y_range()),
            |ui| {
                ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                let back = style::action(
                    ui,
                    &tr.get("editor-back"),
                    true,
                    egui::Vec2::ZERO,
                    Some(icon::previous),
                    false,
                );
                if back.on_hover_text(folder).clicked() {
                    go = Some(Go::Queue);
                }
                divider(ui);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 42.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 1.;
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&name)
                                    .font(style::medium(14.))
                                    .color(p.text),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&name);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&place).size(12.).color(p.secondary),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&place);
                    },
                );
            },
        );
        let can_step = step_from(&self.review, item, 1).is_some_and(|next| next != item);
        let mut draft = self.review.drafts.get_mut(&item);
        let view = editor
            .view
            .or_else(|| editor.video.as_ref().and_then(|v| v.view()));
        let scale = view.map(|v| v.scale * ui.ctx().pixels_per_point());
        row(
            ui,
            egui::Rect::from_x_y_ranges(start..=right, bar.y_range()),
            |ui| {
                ui.spacing_mut().item_spacing.x = SPACE;
                let can_undo = open && draft.as_ref().is_some_and(|d| d.can_undo());
                let can_redo = open && draft.as_ref().is_some_and(|d| d.can_redo());
                if style::toolbar_icon(ui, &tr.get("editor-undo"), can_undo, icon::undo).clicked()
                    && let Some(d) = draft.as_mut()
                {
                    d.undo();
                }
                if style::toolbar_icon(ui, &tr.get("editor-redo"), can_redo, icon::redo).clicked()
                    && let Some(d) = draft.as_mut()
                {
                    d.redo();
                }
                let pan_active = editor.tool == CanvasTool::Pan;
                if style::icon_toggle(ui, &tr.get("editor-tool-pan"), pan_active, icon::hand)
                    .clicked()
                {
                    editor.tool = if pan_active {
                        CanvasTool::Edit
                    } else {
                        CanvasTool::Pan
                    };
                }
                divider(ui);
                let mut zoom = None;
                if style::toolbar_icon(ui, &tr.get("editor-zoom-out"), scale.is_some(), icon::minus)
                    .clicked()
                {
                    zoom = Some(0.5);
                }
                let label = scale.map_or_else(|| "—".to_owned(), |s| format!("{:.0}%", s * 100.));
                let actual = tr.get("editor-actual");
                let control = ui
                    .add_enabled(
                        scale.is_some(),
                        egui::Button::new(egui::RichText::new(&label).font(style::medium(13.)))
                            .min_size(egui::vec2(SCALE_WIDTH, style::BUTTON_HEIGHT))
                            .corner_radius(style::BUTTON_RADIUS)
                            .stroke(egui::Stroke::new(1., p.faint_line)),
                    )
                    .on_hover_text(&actual)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                control.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        scale.is_some(),
                        format!("{actual} · {label}"),
                    )
                });
                style::focus_ring(ui, &control);
                if control.clicked() {
                    zoom = scale.map(|s| 1. / s);
                }
                if style::toolbar_icon(
                    ui,
                    &tr.get("editor-zoom-in"),
                    scale.is_some_and(|s| s < 8.),
                    icon::plus,
                )
                .clicked()
                {
                    zoom = Some(2.);
                }
                let fit_now = style::plain(ui, fit).clicked();
                if fit_now {
                    editor.view = None;
                    if let Some(video) = &mut editor.video {
                        video.reset_view();
                    }
                }
                divider(ui);
                if is_photo
                    && style::icon_toggle(
                        ui,
                        &tr.get("editor-live-mask"),
                        editor.live_mask,
                        icon::compare,
                    )
                    .clicked()
                {
                    editor.live_mask = !editor.live_mask;
                    editor.focus = true;
                    ui.ctx().request_repaint();
                }
                let active = editor.controls.preview
                    || editor.previewing
                    || editor.video.as_ref().is_some_and(|v| v.holding_mask);
                let toggle = ui
                    .add_enabled_ui(scale.is_some(), |ui| {
                        preview_button(ui, &preview, active, text, preview_width)
                    })
                    .inner
                    .on_hover_text(tr.get("editor-preview-help"));
                if toggle.clicked() {
                    if let Some(video) = &mut editor.video {
                        video.clip.stop();
                    }
                    editor.controls.preview = !editor.controls.preview;
                }
                if toggle.clicked() || zoom.is_some() || fit_now {
                    editor.controls.zoom = zoom;
                    if let Some(video) = &mut editor.video {
                        video.request_focus();
                    } else {
                        editor.focus = true;
                    }
                    ui.ctx().request_repaint();
                }
                divider(ui);
                for (key, step, draw) in [
                    ("editor-previous", -1, icon::previous as style::Icon),
                    ("editor-next", 1, icon::next),
                ] {
                    if style::toolbar_icon(ui, &tr.get(key), can_step, draw).clicked() {
                        go = Some(Go::Step(step));
                    }
                }
            },
        );
        self.go(go, item, ui.ctx());
    }
}

fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(DIVIDER_WIDTH, 20.), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        egui::Stroke::new(1., Palette::of(ui).separator),
    );
}

fn preview_button(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    text: bool,
    width: f32,
) -> egui::Response {
    let p = Palette::of(ui);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, style::BUTTON_HEIGHT),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label)
    });
    let color = if selected { p.accent } else { p.body };
    ui.painter().rect(
        rect,
        style::BUTTON_RADIUS,
        if selected {
            p.selected
        } else if response.hovered() {
            p.sidebar
        } else {
            p.window
        },
        egui::Stroke::new(1., if selected { p.focus } else { p.border }),
        egui::StrokeKind::Inside,
    );
    let eye = egui::Rect::from_center_size(
        egui::pos2(rect.left() + if text { 19. } else { 16. }, rect.center().y),
        egui::Vec2::splat(18.),
    );
    icon::eye(ui.painter(), eye, color);
    if text {
        ui.painter().text(
            egui::pos2(eye.right() + 6., rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            style::medium(13.),
            color,
        );
    }
    style::focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
