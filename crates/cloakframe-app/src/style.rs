//! Shared metrics, semantic colours and accessible controls for the desktop workspace.

pub mod icon;

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, TextStyle, Theme};

use crate::fonts;

pub const TOOLBAR_HEIGHT: f32 = 48.0;
pub const SIDEBAR_WIDTH: f32 = 216.0;
pub const INSPECTOR_WIDTH: f32 = 328.0;
pub const BUTTON_HEIGHT: f32 = 32.0;
pub const SMALL_BUTTON_HEIGHT: f32 = 26.0;
pub const BUTTON_RADIUS: u8 = 5;
pub const THUMBNAIL_RADIUS: u8 = 3;
pub const DIALOG_RADIUS: u8 = 9;
/// The narrowest a cell of a thumbnail grid gets before a column is dropped.
pub const GRID_MIN_CELL: f32 = 146.0;

/// The colours of one theme, by role.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub window: Color32,
    pub sidebar: Color32,
    pub empty: Color32,
    pub canvas: Color32,
    pub separator: Color32,
    pub faint_line: Color32,
    pub border: Color32,
    pub text: Color32,
    /// Text a step below the main text, such as the empty screen's hint.
    pub body: Color32,
    pub secondary: Color32,
    pub disabled: Color32,
    pub selected: Color32,
    pub needs_review: Color32,
    /// An uncertain detection's dashed frame on the canvas, brighter than the status dot so
    /// it shows on a photo.
    pub uncertain: Color32,
    pub saved: Color32,
    pub failed: Color32,
    pub primary: Color32,
    pub accent: Color32,
    pub focus: Color32,
    pub track: Color32,
    pub manual: Color32,
    pub on_primary: Color32,
    pub danger: Color32,
    pub on_danger: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const LIGHT: Palette = Palette {
    window: rgb(0xFCFCFB),
    sidebar: rgb(0xECECE9),
    empty: rgb(0xF2F2EF),
    canvas: rgb(0xE2E2DF),
    separator: rgb(0xD9D9D5),
    faint_line: rgb(0xE4E4E0),
    border: rgb(0xC7C8C4),
    text: rgb(0x1B1C1A),
    body: rgb(0x393B39),
    secondary: rgb(0x656662),
    disabled: rgb(0x868883),
    selected: rgb(0xEAF1FE),
    needs_review: rgb(0xB45309),
    uncertain: rgb(0xF59E0B),
    saved: rgb(0x0F7657),
    failed: rgb(0xB72938),
    primary: rgb(0xFF713D),
    accent: rgb(0x2557C7),
    focus: rgb(0x2563EB),
    track: rgb(0x446997),
    manual: rgb(0x107967),
    on_primary: rgb(0x1E1C19),
    danger: rgb(0xB72938),
    on_danger: rgb(0xFFFFFF),
};

pub const DARK: Palette = Palette {
    window: rgb(0x262725),
    sidebar: rgb(0x343532),
    empty: rgb(0x1A1B1A),
    canvas: rgb(0x131413),
    separator: rgb(0x41423F),
    faint_line: rgb(0x383A36),
    border: rgb(0x555751),
    text: rgb(0xF5F4F0),
    body: rgb(0xDDDFD9),
    secondary: rgb(0xB3B4AE),
    disabled: rgb(0x80827D),
    selected: rgb(0x1F324D),
    needs_review: rgb(0xFBBF24),
    uncertain: rgb(0xF59E0B),
    saved: rgb(0x68D8B0),
    failed: rgb(0xFF9299),
    primary: rgb(0xFF8051),
    accent: rgb(0x78AEFF),
    focus: rgb(0x60A5FA),
    track: rgb(0x8EB6EE),
    manual: rgb(0x69CFB5),
    on_primary: rgb(0x1E1C19),
    danger: rgb(0xBA2D3C),
    on_danger: rgb(0xFFFFFF),
};

impl Palette {
    pub fn of(ui: &egui::Ui) -> &'static Self {
        if ui.visuals().dark_mode {
            &DARK
        } else {
            &LIGHT
        }
    }

    pub fn of_ctx(ctx: &egui::Context) -> &'static Self {
        if ctx.theme() == Theme::Dark {
            &DARK
        } else {
            &LIGHT
        }
    }
}

fn visuals(theme: Theme, p: &Palette) -> egui::Visuals {
    let mut v = match theme {
        Theme::Light => egui::Visuals::light(),
        Theme::Dark => egui::Visuals::dark(),
    };
    let radius = CornerRadius::same(BUTTON_RADIUS);
    let widget = |fill: Color32, border: Color32| egui::style::WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::new(1.0, border),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.0, p.text),
        expansion: 0.0,
    };
    v.widgets.noninteractive = widget(p.window, p.separator);
    // bg_fill is the slider's rail and the checkbox's box; buttons fill with weak_bg_fill.
    v.widgets.inactive = egui::style::WidgetVisuals {
        bg_fill: p.separator,
        ..widget(p.window, p.border)
    };
    v.widgets.hovered = widget(p.sidebar, p.border);
    // Keyboard focus draws with these too, so the outline stands out.
    v.widgets.active = egui::style::WidgetVisuals {
        bg_stroke: Stroke::new(1.5, p.focus),
        ..widget(p.selected, p.focus)
    };
    v.widgets.open = widget(p.sidebar, p.border);
    v.selection.bg_fill = p.selected;
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.hyperlink_color = p.accent;
    v.panel_fill = p.window;
    v.window_fill = p.window;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.extreme_bg_color = p.sidebar;
    v.faint_bg_color = p.empty;
    v.code_bg_color = p.sidebar;
    v.weak_text_color = Some(p.secondary);
    v.warn_fg_color = p.needs_review;
    v.error_fg_color = p.failed;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.window_corner_radius = CornerRadius::same(DIALOG_RADIUS);
    v.menu_corner_radius = radius;
    v
}

/// Both themes' colours and the sizes they share; the theme setting picks between them.
pub fn install(ctx: &egui::Context) {
    ctx.set_visuals_of(Theme::Light, visuals(Theme::Light, &LIGHT));
    ctx.set_visuals_of(Theme::Dark, visuals(Theme::Dark, &DARK));
    ctx.all_styles_mut(|style| {
        let proportional = |size| FontId::proportional(size);
        style.text_styles = [
            (TextStyle::Small, proportional(12.0)),
            (TextStyle::Body, proportional(14.0)),
            (TextStyle::Button, proportional(14.0)),
            (TextStyle::Heading, FontId::new(17.0, fonts::medium())),
            (TextStyle::Monospace, FontId::monospace(12.0)),
        ]
        .into();
        let spacing = &mut style.spacing;
        spacing.item_spacing = egui::vec2(8.0, 6.0);
        spacing.button_padding = egui::vec2(12.0, 4.0);
        spacing.interact_size.y = BUTTON_HEIGHT;
        spacing.icon_width = 15.0;
        spacing.icon_spacing = 7.0;
    });
}

/// A checkbox as the design draws it: a ticked box is filled in the text colour, which egui's
/// own checkbox cannot do without its experimental theming.
pub struct Check<'a> {
    checked: &'a mut bool,
    text: egui::WidgetText,
}

impl<'a> Check<'a> {
    pub fn new(checked: &'a mut bool, text: impl Into<egui::WidgetText>) -> Self {
        Self {
            checked,
            text: text.into(),
        }
    }
}

impl egui::Widget for Check<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let spacing = ui.spacing();
        let (box_size, inner_size, gap) = (
            spacing.icon_width,
            spacing.icon_width_inner,
            spacing.icon_spacing,
        );
        let min_height = spacing.interact_size.y;
        let galley = self.text.into_galley(
            ui,
            None,
            ui.available_width() - box_size - gap,
            TextStyle::Button,
        );
        let size = egui::vec2(
            box_size + gap + galley.size().x,
            galley.size().y.max(min_height),
        );
        let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
        if response.clicked() {
            *self.checked = !*self.checked;
            response.mark_changed();
        }
        let checked = *self.checked;
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::CheckBox,
                ui.is_enabled(),
                checked,
                galley.text(),
            )
        });
        if ui.is_rect_visible(rect) {
            let p = Palette::of(ui);
            let visuals = ui.style().interact(&response);
            let frame = egui::Rect::from_center_size(
                egui::pos2(rect.left() + box_size / 2.0, rect.center().y),
                egui::Vec2::splat(box_size),
            );
            let radius = visuals
                .corner_radius
                .at_most((0.3 * box_size).round() as u8);
            // An empty box is hollow: a grey fill reads as a box that cannot be ticked.
            let (fill, stroke) = if checked {
                (p.text, Stroke::new(1.0, p.text))
            } else if response.hovered() {
                (p.window, Stroke::new(1.0, p.secondary))
            } else {
                (p.window, Stroke::new(1.0, p.border))
            };
            let painter = ui.painter();
            painter.rect(frame, radius, fill, stroke, egui::StrokeKind::Inside);
            if checked {
                let tick = egui::Rect::from_center_size(
                    frame.center(),
                    egui::vec2(inner_size, inner_size * 0.72),
                );
                painter.line(
                    vec![
                        egui::pos2(tick.left(), tick.center().y),
                        egui::pos2(tick.left() + tick.width() * 0.38, tick.bottom()),
                        egui::pos2(tick.right(), tick.top()),
                    ],
                    Stroke::new(1.8, p.window),
                );
            }
            let text_pos = egui::pos2(frame.right() + gap, rect.center().y - galley.size().y / 2.0);
            painter.galley(text_pos, galley, visuals.text_color());
        }
        focus_ring(ui, &response);
        if ui.is_enabled() {
            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        response
    }
}

/// The width `text` takes in one line in the body font, or the primary button's.
pub fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    egui::WidgetText::from(text)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            TextStyle::Body,
        )
        .size()
        .x
}

/// The width of a button with `text`, for laying out a row before drawing it.
pub fn button_width(ui: &egui::Ui, text: &str, primary: bool) -> f32 {
    let text = if primary {
        egui::WidgetText::from(egui::RichText::new(text).font(medium(14.0)))
    } else {
        egui::WidgetText::from(text)
    };
    let width = text
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            TextStyle::Button,
        )
        .size()
        .x;
    width + 2.0 * ui.spacing().button_padding.x
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, fonts::medium())
}

/// A group's title in the settings panel and the settings dialog: the body size in the main text colour
/// and Medium, so it stands above the grey row labels under it.
pub fn group_title(ui: &mut egui::Ui, text: &str) {
    let p = Palette::of(ui);
    ui.label(egui::RichText::new(text).font(medium(14.0)).color(p.text));
}

/// A row with its name in a column `label_width` wide and its controls beside it, so the
/// controls of every row start at one place even when a row has no name. Returns the name's
/// response.
pub fn field(
    ui: &mut egui::Ui,
    label_width: f32,
    label: &str,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let p = Palette::of(ui);
    ui.horizontal_top(|ui| {
        let name = ui
            .allocate_ui_with_layout(
                egui::vec2(label_width, BUTTON_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_size(egui::vec2(label_width, BUTTON_HEIGHT));
                    ui.label(egui::RichText::new(label).color(p.body))
                },
            )
            .inner;
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
        name
    })
    .inner
}

/// One group of the settings panel, with the faint line under it.
pub fn group<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let compact = ui.ctx().content_rect().height() < 680.;
    let (margin, gap) = if compact { (7, 5.) } else { (14, 9.) };
    spaced_group(ui, margin, gap, add)
}

pub(crate) fn spaced_group<R>(
    ui: &mut egui::Ui,
    margin: i8,
    gap: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let p = Palette::of(ui);
    let inner = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(20, margin))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = gap;
            // Checkboxes and sliders take the line's height, not a button's.
            ui.spacing_mut().interact_size.y = 18.0;
            add(ui)
        });
    let rect = inner.response.rect;
    ui.painter().hline(
        rect.x_range().shrink(20.0),
        rect.bottom(),
        Stroke::new(1.0, p.faint_line),
    );
    inner.inner
}

fn sized(button: egui::Button<'_>) -> egui::Button<'_> {
    button
        .min_size(egui::vec2(0.0, BUTTON_HEIGHT))
        .corner_radius(BUTTON_RADIUS)
}

/// The main action of a screen.
pub fn primary(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    primary_sized(ui, text, enabled, egui::vec2(0.0, BUTTON_HEIGHT))
}

/// [`primary`] at least `size`, as the editor's approve button fills its row.
pub fn primary_sized(
    ui: &mut egui::Ui,
    text: &str,
    enabled: bool,
    size: egui::Vec2,
) -> egui::Response {
    action(ui, text, enabled, size, None, true)
}

pub type Icon = fn(&egui::Painter, egui::Rect, Color32);

/// The icon and caption share one hit area, focus stop and accessible name.
pub fn action(
    ui: &mut egui::Ui,
    text: &str,
    enabled: bool,
    size: egui::Vec2,
    icon: Option<Icon>,
    primary: bool,
) -> egui::Response {
    let p = Palette::of(ui);
    let font = medium(14.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let content = galley.size().x + if icon.is_some() { 25.0 } else { 0.0 };
    let size = size.max(egui::vec2(
        content + 2.0 * ui.spacing().button_padding.x,
        BUTTON_HEIGHT,
    ));
    let (rect, response) = ui
        .add_enabled_ui(enabled, |ui| {
            ui.allocate_exact_size(size, egui::Sense::click())
        })
        .inner;
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), text));
    let hovered = response.hovered();
    let (fill, stroke, fg) = if !response.enabled() {
        (p.sidebar, Stroke::NONE, p.secondary)
    } else if primary {
        (
            if hovered { p.body } else { p.text },
            Stroke::NONE,
            p.window,
        )
    } else {
        (
            if hovered { p.sidebar } else { p.window },
            Stroke::new(1.0, if hovered { p.secondary } else { p.border }),
            p.text,
        )
    };
    let painter = ui.painter();
    painter.rect(rect, BUTTON_RADIUS, fill, stroke, egui::StrokeKind::Inside);
    let mut pos = rect.center() - egui::vec2(content, galley.size().y) / 2.0;
    if let Some(draw) = icon {
        draw(
            painter,
            egui::Rect::from_center_size(
                egui::pos2(pos.x + 9.0, rect.center().y),
                egui::Vec2::splat(18.0),
            ),
            fg,
        );
        pos.x += 25.0;
    }
    painter.galley(pos, galley, fg);
    focus_ring(ui, &response);
    if response.enabled() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A destructive confirmation action: filled in the failure colour.
pub fn danger(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = Palette::of(ui);
    let button = egui::Button::new(
        egui::RichText::new(text)
            .font(medium(13.0))
            .color(p.on_danger),
    )
    .min_size(egui::vec2(0.0, BUTTON_HEIGHT))
    .corner_radius(BUTTON_RADIUS)
    .fill(p.danger)
    .stroke(Stroke::new(1.0, p.danger));
    let response = ui.add(button);
    focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A button with a border, for actions beside the primary one.
pub fn outlined(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    let response = ui.add(sized(egui::Button::new(text)));
    focus_ring(ui, &response);
    if ui.is_enabled() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A button with no border until the pointer is on it, for the toolbar's secondary actions.
pub fn plain(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    let response = ui.add(sized(egui::Button::new(text).frame_when_inactive(false)));
    focus_ring(ui, &response);
    if ui.is_enabled() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A row's own action, smaller than the toolbar's: bordered, or `plain` until the pointer is on
/// it.
pub fn small(ui: &mut egui::Ui, text: &str, plain: bool) -> egui::Response {
    let button = egui::Button::new(egui::RichText::new(text).size(12.0))
        .min_size(egui::vec2(0.0, SMALL_BUTTON_HEIGHT))
        .corner_radius(BUTTON_RADIUS)
        .frame_when_inactive(!plain)
        .wrap_mode(egui::TextWrapMode::Extend);
    // Not `ui.scope`: a child ui is placed before its size is known, so a wrapped row could not
    // move the button onto the next line.
    let padding = std::mem::replace(&mut ui.spacing_mut().button_padding, egui::vec2(8.0, 2.0));
    let response = ui.add(button);
    ui.spacing_mut().button_padding = padding;
    focus_ring(ui, &response);
    if ui.is_enabled() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// How wide [`small`] makes a button with `text`.
pub fn small_width(ui: &egui::Ui, text: &str) -> f32 {
    let width = ui.fonts_mut(|f| {
        f.layout_no_wrap(
            text.to_owned(),
            FontId::proportional(12.0),
            Color32::PLACEHOLDER,
        )
        .size()
        .x
    });
    width + 2.0 * 8.0
}

/// A square button that shows only `draw`'s icon; `label` is what a screen reader says and what
/// the pointer shows.
pub fn icon_button(
    ui: &mut egui::Ui,
    label: &str,
    draw: fn(&egui::Painter, egui::Rect, Color32),
) -> egui::Response {
    let p = Palette::of(ui);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(SMALL_BUTTON_HEIGHT, SMALL_BUTTON_HEIGHT),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() {
        ui.painter().rect_filled(rect, BUTTON_RADIUS, p.sidebar);
    }
    draw(ui.painter(), rect.shrink(5.0), p.secondary);
    focus_ring(ui, &response);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// An icon button of the toolbar's height, which shows itself greyed out while it cannot be
/// pressed.
pub fn toolbar_icon(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    draw: fn(&egui::Painter, egui::Rect, Color32),
) -> egui::Response {
    let p = Palette::of(ui);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, mut response) =
        ui.allocate_exact_size(egui::vec2(BUTTON_HEIGHT, BUTTON_HEIGHT), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, BUTTON_RADIUS, p.sidebar);
    }
    let color = if enabled { p.body } else { p.disabled };
    draw(ui.painter(), rect.shrink(6.0), color);
    focus_ring(ui, &response);
    if enabled {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    response.on_hover_text(label)
}

/// A clipped thumbnail can hide a face at the edge of the frame. Use the same
/// framing in the input tray, the progress list and the review queue.
pub fn thumbnail(ui: &egui::Ui, texture: &egui::TextureHandle, area: egui::Rect) {
    let image = contain(texture.size_vec2(), area);
    ui.painter()
        .rect_filled(area, THUMBNAIL_RADIUS, Palette::of(ui).canvas);
    egui::Image::new(texture).paint_at(ui, image);
}

/// Full-frame views should keep the edges visible, even for a narrow portrait.
pub fn contain(size: egui::Vec2, area: egui::Rect) -> egui::Rect {
    let scale = (area.width() / size.x).min(area.height() / size.y);
    egui::Rect::from_center_size(area.center(), size * scale)
}

/// Text that reads as a link and acts as a button.
pub fn link(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = Palette::of(ui);
    let response =
        ui.add(egui::Button::new(egui::RichText::new(text).color(p.text).underline()).frame(false));
    focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One choice of several, side by side in a recessed track, as the masking method
/// is chosen. The chosen part is a raised tab rather than a filled one, so it does not weigh as
/// much as the screen's primary button. Each part is a selectable button, so a screen reader
/// hears which is chosen.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    parts: &[(T, String)],
) -> bool {
    const INSET: f32 = 2.0;
    let p = Palette::of(ui);
    let before = *value;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, BUTTON_HEIGHT), egui::Sense::hover());
    ui.painter().rect_filled(rect, BUTTON_RADIUS, p.sidebar);
    let inner = rect.shrink(INSET);
    let equal_width = inner.width() / parts.len() as f32;
    let label_widths: Vec<f32> = parts
        .iter()
        .map(|(_, text)| {
            ui.painter()
                .layout_no_wrap(text.clone(), medium(13.0), p.text)
                .size()
                .x
                + 8.0
        })
        .collect();
    let spare = inner.width() - label_widths.iter().sum::<f32>();
    let needs_room = spare >= 0.0 && label_widths.iter().any(|&width| width > equal_width);
    let mut left = inner.left();
    let mut ids = Vec::with_capacity(parts.len());
    let mut focused_index = None;
    for (i, ((choice, text), label_width)) in parts.iter().zip(label_widths).enumerate() {
        let part_width = if needs_room {
            label_width + spare / parts.len() as f32
        } else {
            equal_width
        };
        let part = egui::Rect::from_min_size(
            egui::pos2(left, inner.top()),
            egui::vec2(part_width, inner.height()),
        );
        left = part.right();
        let id = ui.make_persistent_id(("segment", i));
        ids.push(id);
        let response = ui.interact(part, id, egui::Sense::click());
        if response.has_focus() {
            focused_index = Some(i);
        }
        if response.clicked() {
            *value = *choice;
        }
        let chosen = *value == *choice;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), chosen, text)
        });
        let radius = BUTTON_RADIUS - INSET as u8;
        let (font, color) = if chosen {
            ui.painter().rect(
                part,
                radius,
                p.window,
                Stroke::new(1.0, p.border),
                egui::StrokeKind::Inside,
            );
            (medium(13.0), p.text)
        } else if response.hovered() {
            (FontId::proportional(13.0), p.text)
        } else {
            (FontId::proportional(13.0), p.body)
        };
        ui.painter().text(
            part.center(),
            egui::Align2::CENTER_CENTER,
            text,
            font,
            color,
        );
        focus_ring(ui, &response);
        if ui.is_enabled() {
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    if ui.is_enabled()
        && let Some(i) = focused_index
        && !parts.is_empty()
    {
        let step = ui.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                Some(1isize)
            } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                Some(-1isize)
            } else {
                None
            }
        });
        if let Some(delta) = step {
            let next = (i as isize + delta).rem_euclid(parts.len() as isize) as usize;
            *value = parts[next].0;
            ui.memory_mut(|m| m.request_focus(ids[next]));
        }
    }
    *value != before
}

/// Solid color swatches laid out in a single horizontal row with keyboard arrow navigation.
pub fn color_swatches<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    swatches: &[(T, Color32, String)],
) -> bool {
    let p = *Palette::of(ui);
    let before = *value;
    let line = egui::vec2(ui.available_width(), BUTTON_HEIGHT);
    let mut ids = Vec::with_capacity(swatches.len());
    let mut focused_index = None;
    ui.allocate_ui_with_layout(
        line,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_height(BUTTON_HEIGHT);
            ui.spacing_mut().item_spacing.x = 8.0;
            for (i, (choice, color, label)) in swatches.iter().enumerate() {
                let id = ui.make_persistent_id(("swatch", i));
                ids.push(id);
                let (rect, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(24.0), egui::Sense::hover());
                let mut response = ui.interact(rect, id, egui::Sense::click());
                if response.has_focus() {
                    focused_index = Some(i);
                }
                if response.clicked() {
                    *value = *choice;
                }
                let chosen = *value == *choice;
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::RadioButton,
                        ui.is_enabled(),
                        chosen,
                        label,
                    )
                });
                let center = rect.center();
                let radius = 9.0;
                let painter = ui.painter();
                painter.circle_filled(center, radius, *color);
                painter.circle_stroke(center, radius, Stroke::new(1.0, p.border));
                if chosen {
                    painter.circle_stroke(center, radius + 2.5, Stroke::new(2.0, p.focus));
                } else if response.hovered() && ui.is_enabled() {
                    painter.circle_stroke(center, radius + 2.0, Stroke::new(1.5, p.secondary));
                }
                focus_ring(ui, &response);
                if ui.is_enabled() {
                    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
                response.on_hover_text(label);
            }
        },
    );
    if ui.is_enabled()
        && let Some(i) = focused_index
        && !swatches.is_empty()
    {
        let step = ui.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                Some(1isize)
            } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                Some(-1isize)
            } else {
                None
            }
        });
        if let Some(delta) = step {
            let next = (i as isize + delta).rem_euclid(swatches.len() as isize) as usize;
            *value = swatches[next].0;
            ui.memory_mut(|m| m.request_focus(ids[next]));
        }
    }
    *value != before
}

/// A whole-number slider `width` wide: a thin rail filled up to a hollow round handle, drawn as
/// the design does instead of egui's own, whose rail and handle share one fill. egui still
/// handles the dragging, the keys and what a screen reader can set.
pub fn slider(
    ui: &mut egui::Ui,
    value: &mut u8,
    range: std::ops::RangeInclusive<u8>,
    width: f32,
) -> egui::Response {
    const HEIGHT: f32 = 18.0;
    const RAIL: f32 = 4.0;
    let p = *Palette::of(ui);
    let rail = ui.painter().add(egui::Shape::Noop);
    let response = ui
        .scope(|ui| {
            let spacing = ui.spacing_mut();
            spacing.slider_width = width;
            spacing.interact_size.y = HEIGHT;
            spacing.slider_rail_height = 0.0;
            let handle = Stroke::new(1.5, p.body);
            let widgets = &mut ui.visuals_mut().widgets;
            for (state, expansion) in [
                (&mut widgets.inactive, 0.0),
                (&mut widgets.hovered, 1.0),
                (&mut widgets.active, 1.0),
            ] {
                state.bg_fill = p.window;
                state.fg_stroke = handle;
                state.expansion = expansion;
            }
            ui.add(
                egui::Slider::new(&mut *value, range.clone())
                    .show_value(false)
                    .trailing_fill(false)
                    .handle_shape(egui::style::HandleShape::Circle),
            )
        })
        .inner;
    let rect = response.rect;
    // Where egui puts the handle: its centre travels the rail inset by its radius.
    let travel = rect.x_range().shrink(rect.height() / 2.5);
    let (low, high) = (f32::from(*range.start()), f32::from(*range.end()));
    let at = egui::lerp(travel, (f32::from(*value) - low) / (high - low).max(1.0));
    let track = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), RAIL));
    let filled = egui::Rect::from_min_max(track.min, egui::pos2(at, track.max.y));
    ui.painter().set(
        rail,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(track, RAIL / 2.0, p.separator),
            egui::Shape::rect_filled(filled, RAIL / 2.0, p.body),
        ]),
    );
    focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A drop-down list `width` wide whose arrow is a stroked chevron like the other icons, not
/// egui's filled triangle.
pub fn select<R>(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    selected: impl Into<egui::WidgetText>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let p = *Palette::of(ui);
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(selected)
        .icon(move |ui, rect, _, _| {
            let rect = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(10.0));
            let at = |x: f32, y: f32| rect.min + egui::vec2(x * rect.width(), y * rect.height());
            ui.painter().add(egui::Shape::line(
                vec![at(0.2, 0.35), at(0.5, 0.65), at(0.8, 0.35)],
                Stroke::new(1.5, p.secondary),
            ));
        })
        .show_ui(ui, add)
}

/// An entry of the sidebar: a row `height` tall that is filled when it is the screen shown.
pub fn sidebar_item(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    height: f32,
    add: impl FnOnce(&mut egui::Ui, &Palette),
) -> egui::Response {
    let p = Palette::of(ui);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let fill = if selected {
        p.selected
    } else if response.hovered() {
        p.faint_line
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, BUTTON_RADIUS, fill);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(8.0, 4.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            // A selectable label would take the press on its words from the row under it.
            ui.style_mut().interaction.selectable_labels = false;
            add(ui, p);
        },
    );
    focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A thin progress bar aligned with a row of actions.
pub fn progress_bar(ui: &mut egui::Ui, fraction: f32, width: f32) {
    const HEIGHT: f32 = 4.0;
    let p = Palette::of(ui);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, BUTTON_HEIGHT), egui::Sense::hover());
    let rail = egui::Rect::from_center_size(rect.center(), egui::vec2(width, HEIGHT));
    ui.painter().rect_filled(rail, HEIGHT / 2.0, p.separator);
    let done = egui::Rect::from_min_max(
        rail.min,
        egui::pos2(
            rail.left() + rail.width() * fraction.clamp(0.0, 1.0),
            rail.max.y,
        ),
    );
    ui.painter().rect_filled(done, HEIGHT / 2.0, p.focus);
}

/// A subtle keycap badge for keyboard shortcuts.
pub fn keycap(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = Palette::of(ui);
    egui::Frame::NONE
        .fill(p.sidebar)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).font(medium(11.0)).color(p.body))
        })
        .response
}

/// The darkened backdrop behind every centered modal dialog.
pub fn dialog_backdrop(ctx: &egui::Context) -> Color32 {
    if ctx.theme() == Theme::Dark {
        Color32::from_black_alpha(128)
    } else {
        Color32::from_rgba_unmultiplied(14, 23, 43, 88)
    }
}

/// The shared frame of every centered modal dialog.
pub fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    let p = Palette::of_ctx(ctx);
    egui::Frame::NONE
        .fill(p.window)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(DIALOG_RADIUS)
        .shadow(egui::Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(46),
        })
}

/// A centered confirmation modal with a wrapped body and right-aligned actions (cancel on the
/// left, the action on the right). Returns `Some(true)` on confirm, `Some(false)` on cancel or
/// dismiss, `None` while still open.
pub fn confirm_modal(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    body: &str,
    confirm_label: &str,
    cancel_label: &str,
    destructive: bool,
) -> Option<bool> {
    let p = *Palette::of_ctx(ctx);
    let width = (ctx.content_rect().width() - 48.0).clamp(320.0, 440.0);
    let mut choice = None;
    let modal = egui::Modal::new(egui::Id::unique(id))
        .frame(dialog_frame(ctx))
        .backdrop_color(dialog_backdrop(ctx))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_width(width);
            ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                node.set_role(egui::accesskit::Role::Dialog);
                node.set_label(title);
            });
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: 24,
                    right: 24,
                    top: 22,
                    bottom: 18,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 10.0;
                    ui.label(egui::RichText::new(title).font(medium(18.0)).color(p.text));
                    ui.add(egui::Label::new(egui::RichText::new(body).color(p.body)).wrap());
                });
            let line = Stroke::new(1.0, p.faint_line);
            ui.painter()
                .hline(ui.max_rect().x_range(), ui.cursor().top(), line);
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(24, 14))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), BUTTON_HEIGHT),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            let confirmed = if destructive {
                                danger(ui, confirm_label)
                            } else {
                                primary(ui, confirm_label, true)
                            };
                            if confirmed.clicked() {
                                choice = Some(true);
                            }
                            let cancel = outlined(ui, cancel_label);
                            if ui.memory(|m| m.focused().is_none()) {
                                cancel.request_focus();
                            }
                            if cancel.clicked() {
                                choice = Some(false);
                            }
                        },
                    );
                });
        });
    if modal.should_close() && choice.is_none() {
        choice = Some(false);
    }
    choice
}

/// The small round mark beside a state's words.
pub fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

/// The hollow mark of a state that has not begun, such as waiting.
pub fn status_ring(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
    ui.painter()
        .circle_stroke(rect.center(), 2.75, Stroke::new(1.5, color));
}

pub fn focus_ring(ui: &egui::Ui, response: &egui::Response) {
    if response.has_focus() {
        let p = Palette::of(ui);
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            BUTTON_RADIUS + 2,
            Stroke::new(1.5, p.focus),
            egui::StrokeKind::Outside,
        );
    }
}

pub fn icon_toggle(ui: &mut egui::Ui, label: &str, selected: bool, draw: Icon) -> egui::Response {
    let p = Palette::of(ui);
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(BUTTON_HEIGHT), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label)
    });
    if selected || response.hovered() {
        ui.painter().rect(
            rect,
            BUTTON_RADIUS,
            if selected { p.window } else { p.sidebar },
            if selected {
                Stroke::new(1., p.border)
            } else {
                Stroke::NONE
            },
            egui::StrokeKind::Inside,
        );
    }
    draw(
        ui.painter(),
        rect.shrink(7.),
        if selected { p.accent } else { p.secondary },
    );
    focus_ring(ui, &response);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

pub fn text_line(
    ui: &egui::Ui,
    text: &str,
    pos: egui::Pos2,
    width: f32,
    font: FontId,
    color: Color32,
) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.));
    ui.painter()
        .galley(pos, ui.painter().layout_job(job), color);
}

/// Keep shape and coverage as independent radio groups. Allocate space by label
/// width so translated choices still fit the narrow inspector.
pub fn radios<T: Copy + Eq>(ui: &mut egui::Ui, value: &mut T, parts: &[(T, String)]) {
    let p = Palette::of(ui);
    let font = FontId::proportional(13.);
    let captions: Vec<_> = parts
        .iter()
        .map(|(_, text)| {
            ui.painter()
                .layout_no_wrap(text.clone(), font.clone(), p.body)
        })
        .collect();
    let marker = 19.;
    let used: f32 = captions.iter().map(|c| c.size().x + marker).sum();
    let width = ui.available_width();
    if used + 12. * parts.len() as f32 > width {
        segmented(ui, value, parts);
        return;
    }
    let (line, _) = ui.allocate_exact_size(egui::vec2(width, BUTTON_HEIGHT), egui::Sense::hover());
    let column = width / 3.;
    let aligned = captions.iter().all(|c| c.size().x + marker + 10. <= column);
    let extra = (width - used) / parts.len() as f32;
    let mut x = line.left();
    for (i, ((v, text), caption)) in parts.iter().zip(captions).enumerate() {
        let w = if aligned {
            column
        } else {
            caption.size().x + marker + extra
        };
        let rect =
            egui::Rect::from_min_size(egui::pos2(x, line.top()), egui::vec2(w, line.height()));
        let response = ui.interact(
            rect,
            ui.make_persistent_id(("radio", i)),
            egui::Sense::click(),
        );
        if response.clicked() {
            *value = *v;
        }
        let checked = *value == *v;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), checked, text)
        });
        let center = egui::pos2(x + 7., line.center().y);
        let edge = if checked || response.hovered() {
            p.text
        } else {
            p.disabled
        };
        ui.painter()
            .circle_stroke(center, 6.3, Stroke::new(1., edge));
        if checked {
            ui.painter().circle_filled(center, 3.6, p.text);
        }
        ui.painter().galley(
            egui::pos2(x + marker, center.y - caption.size().y / 2.),
            caption,
            p.body,
        );
        focus_ring(ui, &response);
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
        x += w;
    }
}

pub fn disclosure(ui: &mut egui::Ui, label: &str, open: &mut bool) -> egui::Response {
    let p = Palette::of(ui);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.), egui::Sense::click());
    if response.clicked() {
        *open = !*open;
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), *open, label)
    });
    let ink = if response.hovered() {
        p.text
    } else {
        p.secondary
    };
    let arrow = egui::Rect::from_center_size(
        rect.left_center() + egui::vec2(7., 0.),
        egui::Vec2::splat(15.),
    );
    let draw = if *open {
        icon::chevron_down
    } else {
        icon::next
    };
    draw(ui.painter(), arrow, ink);
    ui.painter().text(
        rect.left_center() + egui::vec2(20., 0.),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        ink,
    );
    focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
