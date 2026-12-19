use cloakframe_core::geometry::Rect;
use eframe::egui;

use crate::style::Palette;

/// One of the eight resize handles on a selected manually drawn box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl Handle {
    const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    pub(crate) fn pos(self, r: egui::Rect) -> egui::Pos2 {
        match self {
            Self::TopLeft => r.left_top(),
            Self::Top => egui::pos2(r.center().x, r.top()),
            Self::TopRight => r.right_top(),
            Self::Right => egui::pos2(r.right(), r.center().y),
            Self::BottomRight => r.right_bottom(),
            Self::Bottom => egui::pos2(r.center().x, r.bottom()),
            Self::BottomLeft => r.left_bottom(),
            Self::Left => egui::pos2(r.left(), r.center().y),
        }
    }

    pub(crate) fn cursor(self) -> egui::CursorIcon {
        match self {
            Self::TopLeft | Self::BottomRight => egui::CursorIcon::ResizeNwSe,
            Self::TopRight | Self::BottomLeft => egui::CursorIcon::ResizeNeSw,
            Self::Left | Self::Right => egui::CursorIcon::ResizeHorizontal,
            Self::Top | Self::Bottom => egui::CursorIcon::ResizeVertical,
        }
    }
}

pub(crate) fn hit_handle(rect: egui::Rect, at: egui::Pos2) -> Option<Handle> {
    const RADIUS: f32 = 7.0;
    Handle::ALL
        .into_iter()
        .find(|h| h.pos(rect).distance(at) <= RADIUS)
}

pub(crate) fn paint_handles(painter: &egui::Painter, rect: egui::Rect, p: &Palette) {
    const SIZE: f32 = 7.0;
    for h in Handle::ALL {
        let box_rect = egui::Rect::from_center_size(h.pos(rect), egui::Vec2::splat(SIZE));
        painter.rect(
            box_rect,
            1.5,
            egui::Color32::WHITE,
            egui::Stroke::new(1.5, p.focus),
            egui::StrokeKind::Outside,
        );
    }
}

pub(crate) fn resize_rect(original: Rect, handle: Handle, now: egui::Pos2) -> Option<Rect> {
    const MIN: f32 = 4.0;
    let (mut l, mut t, mut r, mut b) = (
        original.x(),
        original.y(),
        original.right(),
        original.bottom(),
    );
    match handle {
        Handle::TopLeft => {
            l = now.x.min(r - MIN);
            t = now.y.min(b - MIN);
        }
        Handle::Top => {
            t = now.y.min(b - MIN);
        }
        Handle::TopRight => {
            r = now.x.max(l + MIN);
            t = now.y.min(b - MIN);
        }
        Handle::Right => {
            r = now.x.max(l + MIN);
        }
        Handle::BottomRight => {
            r = now.x.max(l + MIN);
            b = now.y.max(t + MIN);
        }
        Handle::Bottom => {
            b = now.y.max(t + MIN);
        }
        Handle::BottomLeft => {
            l = now.x.min(r - MIN);
            b = now.y.max(t + MIN);
        }
        Handle::Left => {
            l = now.x.min(r - MIN);
        }
    }
    Rect::new(l, t, r - l, b - t).ok()
}

/// Whether a modal is open over the widget, which then gives up the keyboard. An egui 0.37
/// modal keeps widgets behind it from being tabbed to but not from keeping or asking for focus,
/// so they would go on taking the keys meant for the modal.
pub(crate) fn behind_modal(ui: &egui::Ui, response: &egui::Response) -> bool {
    let behind = !ui.memory(|m| m.allows_interaction(ui.layer_id()));
    if behind {
        response.surrender_focus();
    }
    behind
}

pub(crate) fn dashed(painter: &egui::Painter, rect: egui::Rect, stroke: egui::Stroke) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    painter.extend(egui::Shape::dashed_line(&corners, stroke, 6.0, 4.0));
}

/// What a box on the canvas stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    /// Masked when saved: a dark area in a white frame. The area lets the picture through, so
    /// what is masked can still be judged without the preview.
    Masked,
    /// A frame between keyframes of a drawn track: masked, its frame dashed.
    Between,
    /// Left as it is: a dashed white frame.
    Unmasked,
    /// An uncertain detection still to decide: dashed in the review colour.
    Uncertain,
}

const MASK_FILL: egui::Color32 = egui::Color32::from_rgba_premultiplied(0x26, 0x26, 0x2A, 0x99);
/// Keeps a white frame visible on a light picture.
const FRAME_SHADOW: egui::Color32 = egui::Color32::from_black_alpha(0x80);

pub(crate) fn paint_mark(
    painter: &egui::Painter,
    rect: egui::Rect,
    mark: Mark,
    selected: bool,
    hovered: bool,
    p: &Palette,
) {
    if matches!(mark, Mark::Masked | Mark::Between) {
        painter.rect_filled(rect, 0.0, MASK_FILL);
    }
    let ring = if selected {
        egui::Stroke::new(2.5, p.primary)
    } else if hovered {
        egui::Stroke::new(2.0, p.focus)
    } else if mark == Mark::Uncertain {
        egui::Stroke::NONE
    } else {
        egui::Stroke::new(1.0, FRAME_SHADOW)
    };
    painter.rect_stroke(rect, 0.0, ring, egui::StrokeKind::Outside);
    let frame = rect.shrink(1.0);
    match mark {
        Mark::Masked => {
            painter.rect_stroke(
                rect,
                0.0,
                egui::Stroke::new(2.0, egui::Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
        Mark::Between | Mark::Unmasked => {
            dashed(painter, frame, egui::Stroke::new(2.0, egui::Color32::WHITE));
        }
        Mark::Uncertain => dashed(painter, frame, egui::Stroke::new(2.0, p.uncertain)),
    }
}

/// The small label over an uncertain detection's frame.
pub(crate) fn uncertain_tag(painter: &egui::Painter, rect: egui::Rect, text: &str, p: &Palette) {
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(12.0),
        p.on_primary,
    );
    let size = galley.size() + egui::vec2(10.0, 2.0);
    let tag = egui::Rect::from_min_size(rect.left_top() - egui::vec2(0.0, size.y + 2.0), size);
    painter.rect_filled(tag, 3, p.uncertain);
    painter.galley(tag.min + egui::vec2(5.0, 1.0), galley, p.on_primary);
}

pub(crate) fn selection_number(
    painter: &egui::Painter,
    rect: egui::Rect,
    index: usize,
    emphasized: bool,
    p: &Palette,
) {
    let clip = painter.clip_rect();
    if !clip.intersects(rect) {
        return;
    }
    let (bg, fg) = if emphasized {
        (p.primary, p.on_primary)
    } else {
        (egui::Color32::from_black_alpha(190), egui::Color32::WHITE)
    };
    let galley = painter.layout_no_wrap((index + 1).to_string(), crate::style::medium(11.), fg);
    let size = galley.size() + egui::vec2(10., 2.);
    let y = if rect.top() - size.y - 3. < clip.top() {
        rect.top() + 3.
    } else {
        rect.top() - size.y - 2.
    };
    let pos = egui::pos2(rect.left(), y)
        .min(clip.max - size)
        .max(clip.min);
    let tag = egui::Rect::from_min_size(pos, size);
    painter.rect_filled(tag, 4, bg);
    painter.galley(tag.center() - galley.size() * 0.5, galley, fg);
}
