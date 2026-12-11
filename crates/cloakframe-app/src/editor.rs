//! The review screen (plan 6 "사진 검토", "영상 검토"): the queue of a session's items, and the
//! editor in which a photo's masks or a video's tracks are toggled, added, moved and previewed
//! before the item is decided.

use std::path::PathBuf;
use std::sync::Arc;

use cloakframe_core::coverage::{CoverageEvidence, Problem, Resolution};
use cloakframe_core::detection::DetectionKind;
use cloakframe_core::geometry::Rect;
use cloakframe_core::item::ItemId;
use cloakframe_core::mask::Overlay;
use cloakframe_engine::media_processor::MediaProcessor;
use cloakframe_engine::review::{Action, Rejection};
use cloakframe_engine::scan::MediaKind;
use cloakframe_engine::session::{SessionItem, StoredMedia};
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::a11y;
use crate::draft::{Doc, Draft, Pick};
use crate::i18n::Translator;
use crate::queue::{self, Group};
use crate::review::{Review, Status};
use crate::style::{self, Palette};
use crate::summary;
use crate::thumbnails::{Thumbnails, VideoTools};
use crate::tiles::Picture;
use crate::video::Clip;
use crate::video_editor::{self, VideoEditor};
use crate::wording;

/// What the screen asks of the window.
pub enum ScreenAct {
    Discard,
    /// Show in the file manager, or open with `true`.
    Show(PathBuf, bool),
}

/// An export the user has to confirm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirm {
    pub item: ItemId,
    pub action: Action,
}

pub struct ReviewScreen {
    pub review: Review,
    pub editor: Option<Editor>,
    thumbnails: Option<Thumbnails>,
    pub confirm: Option<Confirm>,
}

/// How the photo sits in the canvas: `scale` points per photo pixel, `center` the photo point
/// at the canvas's center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub scale: f32,
    pub center: egui::Pos2,
}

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
            egui::Stroke::new(1.5, p.text),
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

enum Drag {
    Adding {
        from: egui::Pos2,
        to: egui::Pos2,
    },
    Moving {
        last: egui::Pos2,
    },
    Resizing {
        index: usize,
        handle: Handle,
        original: Rect,
    },
    Panning,
}

/// How long an item is on screen before it can be approved. Approving opens the next item with
/// its button under the pointer, and the second click of a double click, up to 500 ms later by
/// Windows' default, must not approve that one unseen.
const SECONDS_ON_SCREEN_TO_APPROVE: f64 = 0.5;

pub struct Editor {
    pub item: ItemId,
    pub picture: Option<Picture>,
    pub video: Option<VideoEditor>,
    pub view: Option<View>,
    pub help: bool,
    pub previewing: bool,
    drag: Option<Drag>,
    /// The document the masking preview was last made of, and its number.
    previewed: Option<(Doc, u64)>,
    focus: bool,
    /// When the item came on screen, or turned out not to be able to.
    shown_at: Option<f64>,
}

impl Editor {
    fn new(item: &SessionItem, processor: Arc<MediaProcessor>, ctx: &egui::Context) -> Self {
        let (picture, video) = match &item.media {
            StoredMedia::Photo { .. } => (Picture::open(&item.input, ctx).ok(), None),
            StoredMedia::Video { tracks, .. } => (
                None,
                Some(VideoEditor::new(Clip::open(processor, item, ctx), tracks)),
            ),
        };
        Self {
            item: item.item,
            picture,
            video,
            view: None,
            help: false,
            previewing: false,
            drag: None,
            previewed: None,
            focus: true,
            shown_at: None,
        }
    }

    fn finished_loading(&self) -> bool {
        match (&self.picture, &self.video) {
            (Some(picture), _) => !picture.is_loading(),
            (None, Some(video)) => {
                let clip = &video.clip;
                clip.shown.is_some() || clip.error.is_some() || clip.frame_error.is_some()
            }
            (None, None) => true,
        }
    }

    /// Whether the item has been on screen long enough to approve; if it is about to have been,
    /// a repaint is asked for then.
    fn can_approve(&mut self, ctx: &egui::Context) -> bool {
        let now = ctx.input(|i| i.time);
        if self.shown_at.is_none() && self.finished_loading() {
            self.shown_at = Some(now);
        }
        let Some(shown_at) = self.shown_at else {
            return false;
        };
        let left = shown_at + SECONDS_ON_SCREEN_TO_APPROVE - now;
        if left > 0.0 {
            ctx.request_repaint_after_secs(left as f32);
        }
        left <= 0.0
    }
}

impl ReviewScreen {
    pub fn new(review: Review) -> Self {
        Self {
            review,
            editor: None,
            thumbnails: None,
            confirm: None,
        }
    }

    pub fn open_item(&mut self, item: ItemId, ctx: &egui::Context) {
        if let Some(stored) = self.review.order.iter().find(|i| i.item == item) {
            self.editor = Some(Editor::new(stored, self.review.processor(), ctx));
        }
    }

    /// Waits for the queue's thumbnails, for tests.
    pub fn wait_for_thumbnails(&mut self, ctx: &egui::Context) {
        if let Some(thumbnails) = &mut self.thumbnails {
            thumbnails.wait(ctx);
        }
    }

    /// Waits for the photo in the editor and its tiles on screen, or the video and its frame,
    /// for tests.
    pub fn wait_for_picture(&mut self, ctx: &egui::Context) {
        if let Some(picture) = self.editor.as_mut().and_then(|e| e.picture.as_mut()) {
            picture.wait(ctx);
        }
        if let Some(video) = self.editor.as_mut().and_then(|e| e.video.as_mut()) {
            video.clip.wait(ctx);
        }
    }

    /// An item is open in the editor, which takes the sidebar's room.
    pub fn in_editor(&self) -> bool {
        self.editor.is_some()
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Translator,
        video: Option<VideoTools>,
    ) -> Option<ScreenAct> {
        let ctx = ui.ctx().clone();
        let act = if self.editor.is_some() {
            self.editor_ui(ui, tr)
        } else {
            self.queue_ui(ui, tr, video);
            None
        };
        self.confirm_dialog(&ctx, tr);
        act
    }

    /// The queue's folder, what is left to review and its discard, or the editor's way back,
    /// place, history, fit and steps. Laid out left to right so that Tab reaches them in that
    /// order.
    pub fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        bar: egui::Rect,
        title_left: f32,
        tr: &Translator,
    ) -> Option<ScreenAct> {
        let p = *Palette::of(ui);
        let folder = folder_name(&self.review.session.output);
        if self.editor.is_some() {
            self.editor_toolbar(ui, bar, title_left, &folder, tr);
            return None;
        }
        let left = self
            .review
            .order
            .iter()
            .filter(|i| to_review(&self.review, i))
            .count();
        let detail = tr.with("review-left", &[("count", FluentValue::from(left))]);
        let discard = tr.get("review-discard");
        let right = bar.right() - 14.0;
        let width = style::button_width(ui, &discard, false);
        let title_right = (right - width - 12.0).max(title_left + 20.0);
        row(
            ui,
            egui::Rect::from_x_y_ranges(title_left + 20.0..=title_right, bar.y_range()),
            |ui| {
                ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&folder)
                            .font(style::medium(14.0))
                            .color(p.text),
                    )
                    .truncate(),
                )
                .on_hover_text(&folder);
                ui.add_space(6.0);
                ui.label(egui::RichText::new(detail).color(p.secondary));
            },
        );
        let mut act = None;
        row(
            ui,
            egui::Rect::from_x_y_ranges(right - width..=right, bar.y_range()),
            |ui| {
                if style::plain(ui, discard).clicked() {
                    act = Some(ScreenAct::Discard);
                }
            },
        );
        act
    }

    fn editor_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        bar: egui::Rect,
        title_left: f32,
        folder: &str,
        tr: &Translator,
    ) {
        let p = *Palette::of(ui);
        let ctx = ui.ctx().clone();
        let Some(editor) = &mut self.editor else {
            return;
        };
        let item = editor.item;
        let open = self.review.is_open(item);
        let name = self
            .review
            .order
            .iter()
            .find(|i| i.item == item)
            .map(file_name)
            .unwrap_or_default();
        let place = place(&self.review, item, tr);
        let fit = tr.get("editor-fit");
        let spacing = ui.spacing().item_spacing.x;
        let width =
            4.0 * style::BUTTON_HEIGHT + 1.0 + style::button_width(ui, &fit, false) + 5.0 * spacing;
        let right = bar.right() - 14.0;
        let title_right = (right - width - 12.0).max(title_left + 14.0);
        let mut go = None;
        row(
            ui,
            egui::Rect::from_x_y_ranges(title_left + 14.0..=title_right, bar.y_range()),
            |ui| {
                ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                let back = style::plain(ui, format!("‹ {}", tr.get("editor-back")));
                if back.on_hover_text(folder).clicked() {
                    go = Some(Go::Queue);
                }
                ui.add_space(4.0);
                let place_width = style::text_width(ui, &place) + 12.0;
                let max_name = (ui.available_width() - place_width).max(40.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(max_name, ui.available_height()),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&name)
                                    .font(style::medium(14.0))
                                    .color(p.text),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&name);
                    },
                );
                ui.add_space(4.0);
                ui.label(egui::RichText::new(place).color(p.secondary));
            },
        );
        let mut draft = self.review.drafts.get_mut(&item);
        row(
            ui,
            egui::Rect::from_x_y_ranges(right - width..=right, bar.y_range()),
            |ui| {
                let can_undo = open && draft.as_ref().is_some_and(|d| d.can_undo());
                let can_redo = open && draft.as_ref().is_some_and(|d| d.can_redo());
                if style::toolbar_icon(ui, &tr.get("editor-undo"), can_undo, style::icon::undo)
                    .clicked()
                    && let Some(d) = draft.as_mut()
                {
                    d.undo();
                }
                if style::toolbar_icon(ui, &tr.get("editor-redo"), can_redo, style::icon::redo)
                    .clicked()
                    && let Some(d) = draft.as_mut()
                {
                    d.redo();
                }
                let (line, _) = ui.allocate_exact_size(egui::vec2(1.0, 18.0), egui::Sense::hover());
                ui.painter().vline(
                    line.center().x,
                    line.y_range(),
                    egui::Stroke::new(1.0, p.separator),
                );
                if style::plain(ui, fit).clicked() {
                    editor.view = None;
                    if let Some(video) = &mut editor.video {
                        video.reset_view();
                    }
                }
                let previous = tr.get("editor-previous");
                if style::toolbar_icon(ui, &previous, true, style::icon::previous).clicked() {
                    go = Some(Go::Step(-1));
                }
                let next = tr.get("editor-next");
                if style::toolbar_icon(ui, &next, true, style::icon::next).clicked() {
                    go = Some(Go::Step(1));
                }
            },
        );
        self.go(go, item, &ctx);
    }

    /// The items still to review, then those saved or saving, faded, under the folder they are
    /// saved to and what the session noted.
    fn queue_ui(&mut self, ui: &mut egui::Ui, tr: &Translator, video: Option<VideoTools>) {
        let ctx = ui.ctx().clone();
        let p = *Palette::of(ui);
        if self.thumbnails.is_none() {
            self.thumbnails = Thumbnails::new(&ctx, video).ok();
        }
        if let Some(thumbnails) = &mut self.thumbnails {
            thumbnails.take(&ctx);
        }
        let review = &self.review;
        let thumbnails = &mut self.thumbnails;
        let mut open = None;
        egui::ScrollArea::vertical()
            .id_salt("review-queue")
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(24, 22))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let folder = format!(
                            "{} · {}",
                            tr.get("output-folder"),
                            review.session.output.display()
                        );
                        ui.label(egui::RichText::new(folder).size(12.0).color(p.secondary));
                        if review.options_guessed {
                            note(ui, &tr.get("review-options-guessed"));
                        }
                        for problem in &review.problems {
                            note(ui, &wording::run_note(problem, |_| String::new(), tr));
                        }
                        ui.add_space(22.0);
                        let (waiting, kept): (Vec<&SessionItem>, Vec<&SessionItem>) =
                            review.order.iter().partition(|i| to_review(review, i));
                        let title = tr.get("review-queue");
                        style::group_title(ui, &title);
                        ui.add_space(6.0);
                        if waiting.is_empty() {
                            ui.label(egui::RichText::new(tr.get("review-done")).color(p.body));
                        } else {
                            let tiles = Tiles {
                                list: &title,
                                review,
                                tr,
                                kept: false,
                            };
                            tiles.show(ui, &waiting, thumbnails, &mut open);
                        }
                        if !kept.is_empty() {
                            ui.add_space(28.0);
                            let title = tr.get("review-kept");
                            style::group_title(ui, &title);
                            ui.add_space(6.0);
                            let tiles = Tiles {
                                list: &title,
                                review,
                                tr,
                                kept: true,
                            };
                            tiles.show(ui, &kept, thumbnails, &mut open);
                        }
                    });
            });
        if let Some(item) = open {
            self.open_item(item, &ctx);
        }
    }

    /// Back to the queue, or on to another item to review.
    fn go(&mut self, go: Option<Go>, item: ItemId, ctx: &egui::Context) {
        match go {
            Some(Go::Queue) => self.editor = None,
            Some(Go::Step(step)) => {
                if let Some(next) = step_from(&self.review, item, step) {
                    self.open_item(next, ctx);
                }
            }
            Some(Go::Rename(name)) => {
                if let Some(action) = self.review.last_action(item) {
                    self.decide(item, action, Some(name), ctx);
                }
            }
            None => {}
        }
    }

    fn editor_ui(&mut self, ui: &mut egui::Ui, tr: &Translator) -> Option<ScreenAct> {
        let ctx = ui.ctx().clone();
        let Some(editor) = &mut self.editor else {
            return None;
        };
        let item = editor.item;
        let Some(stored) = self.review.order.iter().find(|i| i.item == item).cloned() else {
            self.editor = None;
            return None;
        };
        if let Some(picture) = &mut editor.picture {
            picture.take(&ctx);
            if let (Some(draft), Some((w, h))) = (self.review.drafts.get_mut(&item), picture.size) {
                draft.bounds = Some((w as f32, h as f32));
            }
        }
        let mut asked = Asked::default();
        let open = self.review.is_open(item);
        let can_approve = editor.can_approve(&ctx);
        let switch_pane =
            !editor.help && self.confirm.is_none() && ui.input(|i| i.key_pressed(egui::Key::F6));
        let p = *Palette::of(ui);
        let whole = ui.max_rect();
        let (left, right) = whole.split_left_right_at_x(whole.right() - style::INSPECTOR_WIDTH);
        // Lay out canvas before inspector so Tab and AccessKit read left-to-right.
        let (act, left_focused) = ui
            .scope_builder(
                egui::UiBuilder::new()
                    .max_rect(left)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_clip_rect(left.intersect(ui.clip_rect()));
                    let overlay = self.review.overlay();
                    let Some(draft) = self.review.drafts.get_mut(&item) else {
                        return (CanvasAct::None, false);
                    };
                    match &stored.media {
                        StoredMedia::Photo { detections, .. } => {
                            let whole = ui.max_rect();
                            let (top, bottom) = whole
                                .split_top_bottom_at_y(whole.bottom() - footer_height(ui.ctx()));
                            let result = ui
                                .scope_builder(egui::UiBuilder::new().max_rect(top), |ui| {
                                    canvas(
                                        ui,
                                        tr,
                                        editor,
                                        draft,
                                        detections,
                                        &self.review.options,
                                        overlay,
                                        open,
                                        can_approve,
                                        switch_pane,
                                    )
                                })
                                .inner;
                            ui.scope_builder(egui::UiBuilder::new().max_rect(bottom), |ui| {
                                hint(ui, tr, &mut editor.help);
                            });
                            result
                        }
                        StoredMedia::Video { tracks, .. } => {
                            let Some(video) = &mut editor.video else {
                                return (CanvasAct::None, false);
                            };
                            video_editor::ui(
                                ui,
                                tr,
                                video,
                                draft,
                                tracks,
                                open,
                                can_approve,
                                &mut editor.help,
                                switch_pane,
                            )
                        }
                    }
                },
            )
            .inner;
        apply_canvas_act(act, &mut asked);
        if switch_pane && !editor.help {
            if !left_focused {
                if let Some(video) = &mut editor.video {
                    video.request_focus();
                } else {
                    editor.focus = true;
                }
            }
            ctx.request_repaint();
        }
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(right)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_clip_rect(right.intersect(ui.clip_rect()));
                inspector(
                    ui,
                    tr,
                    &mut self.review,
                    editor,
                    &stored,
                    &mut asked,
                    switch_pane && !editor.help && left_focused,
                );
            },
        );
        ui.painter().vline(
            right.left() + 0.5,
            whole.y_range(),
            egui::Stroke::new(1.0, p.separator),
        );
        if editor.help {
            let video = editor.video.is_some();
            shortcuts(&ctx, tr, &mut editor.help, video);
        }
        if let Some(action) = asked.decide {
            match action {
                Action::Approve => self.decide(item, action, None, &ctx),
                _ => self.confirm = Some(Confirm { item, action }),
            }
        }
        self.go(asked.go, item, &ctx);
        asked.act
    }

    /// Decides the item and, once its render has started, moves on to the next item to decide
    /// while it renders; a refused decision stays on screen with the reason.
    fn decide(
        &mut self,
        item: ItemId,
        action: Action,
        rename_to: Option<String>,
        ctx: &egui::Context,
    ) {
        self.review.decide(item, action, rename_to);
        if *self.review.status(item) != Status::Rendering {
            return;
        }
        match self.review.next_open(item) {
            Some(next) => self.open_item(next, ctx),
            None => self.editor = None,
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, tr: &Translator) {
        let Some(confirm) = self.confirm else {
            return;
        };
        let unresolved = self
            .review
            .drafts
            .get(&confirm.item)
            .map_or(0, Draft::unresolved);
        let (title, body, yes) = match confirm.action {
            Action::ExportWithoutAnonymization => (
                tr.get("confirm-plain-title"),
                tr.get("confirm-plain-body"),
                tr.get("confirm-plain"),
            ),
            _ => (
                tr.get("confirm-warnings-title"),
                tr.with(
                    "confirm-warnings-body",
                    &[("count", FluentValue::from(unresolved))],
                ),
                tr.get("confirm-warnings"),
            ),
        };
        match style::confirm_modal(
            ctx,
            "review-confirm",
            &title,
            &body,
            &yes,
            &tr.get("confirm-cancel"),
            true,
        ) {
            Some(true) => {
                self.confirm = None;
                self.decide(confirm.item, confirm.action, None, ctx);
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }
}

pub(crate) enum Go {
    Queue,
    Step(isize),
    /// Decide again under a free name the engine suggested.
    Rename(String),
}

pub(crate) enum CanvasAct {
    None,
    Go(Go),
    Approve,
}

fn apply_canvas_act(act: CanvasAct, asked: &mut Asked) {
    match act {
        CanvasAct::None => {}
        CanvasAct::Go(step) => asked.go = Some(step),
        CanvasAct::Approve => asked.decide = Some(Action::Approve),
    }
}

fn file_name(item: &SessionItem) -> String {
    item.input
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn video_length(media: &StoredMedia) -> Option<(u64, f64)> {
    match media {
        StoredMedia::Video {
            frames, seconds, ..
        } => Some((*frames, *seconds)),
        StoredMedia::Photo { .. } => None,
    }
}

/// The narrowest a queue tile gets before a column is dropped.
const TILE_MIN_WIDTH: f32 = 150.0;

/// A row of widgets in `rect`, centred on its height.
fn row(ui: &mut egui::Ui, rect: egui::Rect, add: impl FnOnce(&mut egui::Ui)) {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        add,
    );
}

fn folder_name(output: &std::path::Path) -> String {
    output.file_name().map_or_else(
        || output.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Whether `item` is still to be decided, or decided again: everything but what is saved or
/// saving.
fn to_review(review: &Review, item: &SessionItem) -> bool {
    !matches!(
        review.status(item.item),
        Status::Saved(_) | Status::Rendering
    )
}

/// Where `item` stands among those to review, or what became of it.
fn place(review: &Review, item: ItemId, tr: &Translator) -> String {
    let waiting: Vec<ItemId> = review
        .order
        .iter()
        .filter(|i| to_review(review, i))
        .map(|i| i.item)
        .collect();
    match waiting.iter().position(|&i| i == item) {
        Some(at) => tr.with(
            "editor-position",
            &[
                ("at", FluentValue::from(at + 1)),
                ("count", FluentValue::from(waiting.len())),
            ],
        ),
        None if *review.status(item) == Status::Rendering => tr.get("review-badge-saving"),
        None => tr.get("state-published"),
    }
}

/// The item `step` places before or after `item` among those to review, going round; from an
/// item that is saved, the nearest one that way.
fn step_from(review: &Review, item: ItemId, step: isize) -> Option<ItemId> {
    let at = review.position(item)?;
    let waiting: Vec<usize> = (0..review.order.len())
        .filter(|&i| to_review(review, &review.order[i]))
        .collect();
    if waiting.is_empty() {
        return None;
    }
    let n = waiting.len();
    let next = match waiting.iter().position(|&i| i == at) {
        Some(i) => (i as isize + step).rem_euclid(n as isize) as usize,
        None if step > 0 => waiting.iter().position(|&i| i > at).unwrap_or(0),
        None => waiting.iter().rposition(|&i| i < at).unwrap_or(n - 1),
    };
    Some(review.order[waiting[next]].item)
}

/// A line of what the session noted, marked as needing a look.
fn note(ui: &mut egui::Ui, text: &str) {
    let p = *Palette::of(ui);
    ui.horizontal(|ui| {
        style::status_dot(ui, p.needs_review);
        ui.label(egui::RichText::new(text).size(12.0).color(p.body));
    });
}

/// One group of the queue: a tile for each item, its thumbnail, name and state.
struct Tiles<'a> {
    list: &'a str,
    review: &'a Review,
    tr: &'a Translator,
    /// Saved or saving: faded, and its state not marked.
    kept: bool,
}

impl Tiles<'_> {
    fn show(
        &self,
        ui: &mut egui::Ui,
        items: &[&SessionItem],
        thumbnails: &mut Option<Thumbnails>,
        open: &mut Option<ItemId>,
    ) {
        let p = *Palette::of(ui);
        let (gap_x, gap_y) = (14.0, 18.0);
        let width = ui.available_width();
        let columns = ((width + gap_x) / (TILE_MIN_WIDTH + gap_x))
            .floor()
            .max(1.0);
        let cell = (width - gap_x * (columns - 1.0)) / columns;
        let picture_height = cell * 3.0 / 4.0;
        let cell_height = picture_height + 42.0;
        let per_row = columns as usize;
        let rows = items.len().div_ceil(per_row);
        let height = rows as f32 * cell_height + rows.saturating_sub(1) as f32 * gap_y;
        a11y::list(ui, self.list, |ui| {
            let (grid, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
            for (i, item) in items.iter().enumerate() {
                let (row, column) = (i / per_row, i % per_row);
                let rect = egui::Rect::from_min_size(
                    grid.min
                        + egui::vec2(
                            column as f32 * (cell + gap_x),
                            row as f32 * (cell_height + gap_y),
                        ),
                    egui::vec2(cell, cell_height),
                );
                let name = file_name(item);
                let state = badge(self.review, item, self.tr);
                let response = ui
                    .interact(
                        rect,
                        ui.make_persistent_id(("review-item", item.item.0)),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("{name}\n{state}"));
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}, {state}"))
                });
                if response.clicked() {
                    *open = Some(item.item);
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let picture = egui::Rect::from_min_size(rect.min, egui::vec2(cell, picture_height));
                let kind = match item.media {
                    StoredMedia::Photo { .. } => MediaKind::Image,
                    StoredMedia::Video { .. } => MediaKind::Video,
                };
                let tint = if self.kept {
                    egui::Color32::WHITE.gamma_multiply(0.55)
                } else {
                    egui::Color32::WHITE
                };
                match thumbnails
                    .as_mut()
                    .and_then(|t| t.get(&item.input, kind).flatten())
                {
                    Some(texture) => {
                        egui::Image::new(texture)
                            .uv(style::cover(texture.size_vec2(), picture.size()))
                            .corner_radius(style::THUMBNAIL_RADIUS)
                            .tint(tint)
                            .paint_at(ui, picture);
                    }
                    None => {
                        ui.painter()
                            .rect_filled(picture, style::THUMBNAIL_RADIUS, p.separator);
                    }
                }
                let ring = if response.has_focus() {
                    Some(egui::Stroke::new(1.5, p.text))
                } else if response.hovered() {
                    Some(egui::Stroke::new(1.0, p.border))
                } else {
                    None
                };
                if let Some(stroke) = ring {
                    ui.painter().rect_stroke(
                        picture.expand(2.0),
                        style::THUMBNAIL_RADIUS + 2,
                        stroke,
                        egui::StrokeKind::Outside,
                    );
                }
                let painter = ui.painter();
                let mut job = egui::text::LayoutJob::simple_singleline(
                    name,
                    egui::FontId::proportional(12.0),
                    p.text,
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(cell);
                let name_top = picture.max.y + 5.0;
                painter.galley(
                    egui::pos2(rect.min.x, name_top),
                    painter.layout_job(job),
                    p.text,
                );
                let state_middle = name_top + 26.0;
                let mut x = rect.min.x;
                let color = if self.kept {
                    p.secondary
                } else {
                    painter.circle_filled(egui::pos2(x + 3.5, state_middle), 3.5, p.needs_review);
                    x += 13.0;
                    p.text
                };
                let mut job = egui::text::LayoutJob::simple_singleline(
                    state,
                    egui::FontId::proportional(12.0),
                    color,
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(rect.max.x - x);
                let galley = painter.layout_job(job);
                painter.galley(
                    egui::pos2(x, state_middle - galley.size().y / 2.0),
                    galley,
                    color,
                );
            }
        });
    }
}

/// The state under a queue tile.
fn badge(review: &Review, item: &SessionItem, tr: &Translator) -> String {
    match review.status(item.item) {
        Status::Changed => tr.get("review-badge-changed"),
        Status::Rendering => tr.get("review-badge-saving"),
        Status::Saved(_) => tr.get("state-published"),
        Status::Refused(_) | Status::Failed(_) | Status::Cancelled => tr.get("review-badge-again"),
        Status::Waiting => {
            let unresolved = review.drafts.get(&item.item).map_or(0, Draft::unresolved);
            match queue::group(item) {
                _ if unresolved > 0 => tr.with(
                    "review-badge-problems",
                    &[("count", FluentValue::from(unresolved))],
                ),
                Group::NothingDetected => tr.get("review-badge-nothing"),
                _ => tr.get("review-badge-waiting"),
            }
        }
    }
}

fn resolution_id(resolution: Resolution) -> &'static str {
    match resolution {
        Resolution::Unresolved => "editor-problem-open",
        Resolution::CoveredByManualMask => "editor-problem-covered",
        Resolution::Dismissed => "editor-problem-dismissed",
    }
}

/// What the editor's controls asked for in a frame, done once drawing is over.
#[derive(Default)]
struct Asked {
    go: Option<Go>,
    decide: Option<Action>,
    act: Option<ScreenAct>,
}

/// The editor's right panel: what is left to resolve and what is masked, over the item's state
/// and the buttons that decide it. The buttons keep to the bottom; the groups above scroll.
fn inspector(
    ui: &mut egui::Ui,
    tr: &Translator,
    review: &mut Review,
    editor: &mut Editor,
    stored: &SessionItem,
    asked: &mut Asked,
    focus: bool,
) {
    let p = *Palette::of(ui);
    let open = review.is_open(stored.item);
    let can_approve = editor.can_approve(ui.ctx());
    let whole = ui.max_rect();
    let footer_height = footer_height(ui.ctx());
    let (top, bottom) = whole.split_top_bottom_at_y(whole.bottom() - footer_height);
    let mut focus_row = focus && !open;
    ui.scope_builder(egui::UiBuilder::new().max_rect(top), |ui| {
        egui::ScrollArea::vertical()
            .id_salt("inspector")
            .auto_shrink(false)
            .show(ui, |ui| {
                groups(ui, tr, review, editor, stored, open, &mut focus_row)
            });
    });
    let footer = ui.scope_builder(egui::UiBuilder::new().max_rect(bottom), |ui| {
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(20, 16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 10.0;
                footer(
                    ui,
                    tr,
                    review,
                    stored,
                    can_approve,
                    focus && (open || focus_row),
                    asked,
                );
            })
            .response
            .rect
            .height()
    });
    ui.painter().hline(
        whole.x_range(),
        bottom.top(),
        egui::Stroke::new(1.0, p.faint_line),
    );
    // The footer's height is known once it is drawn; redo this pass so there is no 1-frame jump.
    if (footer.inner - footer_height).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(footer_height_id(), footer.inner));
        ui.ctx().request_discard("review footer measured");
    }
}

/// The inspector's footer and the hint line under the photo share one height, so the line over
/// them runs across the window.
fn footer_height_id() -> egui::Id {
    egui::Id::unique("review footer height")
}

fn footer_height(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(footer_height_id()))
        .unwrap_or(96.0)
}

fn groups(
    ui: &mut egui::Ui,
    tr: &Translator,
    review: &mut Review,
    editor: &mut Editor,
    stored: &SessionItem,
    open: bool,
    focus_row: &mut bool,
) {
    let Some(draft) = review.drafts.get_mut(&stored.item) else {
        return;
    };
    if !draft.problems().is_empty() {
        style::group(ui, |ui| {
            problems(ui, tr, editor, draft, stored, open, focus_row)
        });
    }
    match &stored.media {
        StoredMedia::Photo { detections, .. } => {
            style::group(ui, |ui| {
                detection_list(ui, tr, draft, detections, open, focus_row)
            });
            if !draft.doc.edits.added.is_empty() {
                style::group(ui, |ui| added_list(ui, tr, draft, open, focus_row));
            }
        }
        StoredMedia::Video { tracks, .. } => {
            if let Some(video) = &mut editor.video {
                style::group(ui, |ui| {
                    track_list(ui, tr, video, draft, tracks, open, focus_row)
                });
            }
        }
    }
}

fn focus_first_row(pending: &mut bool, row: &egui::Response) {
    if *pending && row.enabled() {
        row.request_focus();
        row.scroll_to_me(None);
        *pending = false;
    }
}

/// A row of the panel's lists that selects what it stands for, with a checkbox for whether it
/// is masked and grey text at the right.
fn masked_row(
    ui: &mut egui::Ui,
    selected: bool,
    masked: &mut bool,
    enabled: bool,
    name: &str,
    detail: &str,
) -> (egui::Response, egui::Response) {
    let p = *Palette::of(ui);
    let (rect, row) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), style::BUTTON_HEIGHT),
        egui::Sense::click(),
    );
    let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
    row.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::ListItem, true, format!("{name}, {detail}"))
    });
    if selected {
        ui.painter()
            .rect_filled(rect.expand2(egui::vec2(8.0, 0.0)), 5, p.sidebar);
    } else if row.hovered() {
        ui.painter()
            .rect_filled(rect.expand2(egui::vec2(8.0, 0.0)), 5, p.empty);
    }
    style::focus_ring(ui, &row);
    let check = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                let check = ui.add_enabled(enabled, style::Check::new(masked, name));
                check.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::CheckBox,
                        enabled,
                        *masked,
                        format!("{name}, {detail}"),
                    )
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(detail).size(12.0).color(p.secondary));
                });
                check
            },
        )
        .inner;
    (row, check)
}

fn problems(
    ui: &mut egui::Ui,
    tr: &Translator,
    editor: &mut Editor,
    draft: &mut Draft,
    stored: &SessionItem,
    open: bool,
    focus_row: &mut bool,
) {
    let p = *Palette::of(ui);
    let title = tr.get("editor-problems");
    style::group_title(ui, &title);
    let video = video_length(&stored.media);
    let mut resolve = None;
    let problems = draft.problems().to_vec();
    a11y::list(ui, &title, |ui| {
        for (i, problem) in problems.iter().enumerate() {
            let resolution = draft.doc.resolutions[i];
            let evidence = CoverageEvidence {
                problem: problem.clone(),
                resolution,
            };
            let text = summary::problem(&evidence, video, tr);
            let state = tr.get(resolution_id(resolution));
            let unresolved = resolution == Resolution::Unresolved;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                a11y::mark_item(ui, &format!("{text}, {state}"));
                let selected = draft.selected == Some(Pick::Problem(i));
                let picked = ui
                    .horizontal(|ui| {
                        if unresolved {
                            style::status_dot(ui, p.needs_review);
                        } else {
                            ui.add_space(7.0 + ui.spacing().item_spacing.x);
                        }
                        let color = if unresolved { p.text } else { p.secondary };
                        ui.add(
                            egui::Button::selectable(
                                selected,
                                egui::RichText::new(text).color(color),
                            )
                            .wrap_mode(egui::TextWrapMode::Wrap),
                        )
                    })
                    .inner;
                focus_first_row(focus_row, &picked);
                if picked.clicked() {
                    draft.selected = Some(Pick::Problem(i));
                    if let (Some(v), Some(k)) = (editor.video.as_mut(), problem_frame(problem)) {
                        v.seek(k, draft.frames());
                    }
                }
                ui.horizontal(|ui| {
                    ui.add_space(15.0);
                    ui.horizontal_wrapped(|ui| {
                        if !open {
                            ui.disable();
                        }
                        if !unresolved {
                            ui.label(egui::RichText::new(&state).size(12.0).color(p.secondary));
                            if style::small(ui, &tr.get("editor-reopen"), true).clicked() {
                                resolve = Some((i, Resolution::Unresolved));
                            }
                        } else {
                            ui.label(egui::RichText::new(&state).size(12.0).color(p.needs_review));
                            if matches!(problem, Problem::WeakCandidate { .. })
                                && matches!(stored.media, StoredMedia::Photo { .. })
                                && style::small(ui, &tr.get("editor-cover"), false).clicked()
                            {
                                resolve = Some((i, Resolution::CoveredByManualMask));
                            }
                            if matches!(problem, Problem::UnresolvedGap { .. })
                                && editor
                                    .video
                                    .as_ref()
                                    .is_some_and(|v| v.clip.preview.is_some())
                                && style::small(ui, &tr.get("editor-cover-gap"), false).clicked()
                            {
                                resolve = Some((i, Resolution::CoveredByManualMask));
                            }
                            if style::small(ui, &tr.get("editor-dismiss"), false).clicked() {
                                resolve = Some((i, Resolution::Dismissed));
                            }
                        }
                    });
                });
            });
        }
    });
    match resolve {
        Some((i, Resolution::CoveredByManualMask)) => match (&problems[i], &mut editor.video) {
            (gap @ Problem::UnresolvedGap { first, .. }, Some(video)) => {
                let (before, after) = video.around_gap(gap);
                draft.cover_gap(i, before, after);
                video.seek(*first, draft.frames());
            }
            _ => draft.cover(i),
        },
        Some((i, resolution)) => draft.resolve(i, resolution),
        None => {}
    }
}

pub(crate) fn kind_name(kind: DetectionKind, tr: &Translator) -> String {
    tr.get(match kind {
        DetectionKind::Face => "editor-kind-face",
        DetectionKind::Plate => "editor-kind-plate",
    })
}

fn detection_list(
    ui: &mut egui::Ui,
    tr: &Translator,
    draft: &mut Draft,
    detections: &[cloakframe_core::detection::Detection],
    open: bool,
    focus_row: &mut bool,
) {
    let masked = (0..detections.len())
        .filter(|&i| !draft.is_excluded(i))
        .count();
    let title = tr.with(
        "editor-detections",
        &[
            ("count", FluentValue::from(detections.len())),
            ("masked", FluentValue::from(masked)),
        ],
    );
    style::group_title(ui, &title);
    a11y::list(ui, &title, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, d) in detections.iter().enumerate() {
            let mut on = !draft.is_excluded(i);
            let selected = draft.selected == Some(Pick::Detection(i));
            let score = format!("{:.2}", d.score());
            let (row, check) = masked_row(
                ui,
                selected,
                &mut on,
                open,
                &kind_name(d.kind(), tr),
                &score,
            );
            focus_first_row(focus_row, &row);
            if check.changed() {
                draft.toggle(i);
            }
            if row.clicked() || check.changed() {
                draft.selected = Some(Pick::Detection(i));
            }
        }
    });
}

fn added_list(
    ui: &mut egui::Ui,
    tr: &Translator,
    draft: &mut Draft,
    open: bool,
    focus_row: &mut bool,
) {
    let p = *Palette::of(ui);
    let title = tr.get("editor-added-title");
    style::group_title(ui, &title);
    let mut remove = None;
    a11y::list(ui, &title, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for i in 0..draft.doc.edits.added.len() {
            let name = tr.with("editor-added-area", &[("n", FluentValue::from(i + 1))]);
            let selected = draft.selected == Some(Pick::Added(i));
            let (rect, row) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), style::BUTTON_HEIGHT),
                egui::Sense::click(),
            );
            let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
            focus_first_row(focus_row, &row);
            row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &name));
            if selected {
                ui.painter()
                    .rect_filled(rect.expand2(egui::vec2(8.0, 0.0)), 5, p.sidebar);
            } else if row.hovered() {
                ui.painter()
                    .rect_filled(rect.expand2(egui::vec2(8.0, 0.0)), 5, p.empty);
            }
            style::focus_ring(ui, &row);
            if row.clicked() {
                draft.selected = Some(Pick::Added(i));
            }
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    // A selectable label would take the press on its words from the row.
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.label(&name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_enabled_ui(open, |ui| {
                            if style::small(ui, &tr.get("editor-remove"), true).clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                },
            );
        }
    });
    if let Some(i) = remove {
        draft.remove(i);
    }
}

/// The item's state over the button that saves it and the menu of other exports.
fn footer(
    ui: &mut egui::Ui,
    tr: &Translator,
    review: &Review,
    stored: &SessionItem,
    can_approve: bool,
    focus_footer: bool,
    asked: &mut Asked,
) {
    let p = *Palette::of(ui);
    let item = stored.item;
    let open = review.is_open(item);
    let unresolved = review.drafts.get(&item).map_or(0, Draft::unresolved);
    let line = |ui: &mut egui::Ui, text: String, color| {
        ui.label(egui::RichText::new(text).size(12.0).color(color));
    };
    match review.status(item).clone() {
        Status::Waiting if unresolved > 0 => line(ui, tr.get("editor-solve-first"), p.secondary),
        Status::Waiting => {}
        Status::Changed => line(ui, tr.get("session-item-changed"), p.needs_review),
        Status::Rendering => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr.get("review-badge-saving"));
            });
            return;
        }
        Status::Saved(path) => {
            ui.horizontal(|ui| {
                style::status_dot(ui, p.saved);
                ui.label(tr.get("state-published"));
            });
            ui.horizontal(|ui| {
                let reveal = style::outlined(ui, tr.get("item-reveal"));
                if focus_footer {
                    reveal.request_focus();
                }
                if reveal.clicked() {
                    asked.act = Some(ScreenAct::Show(path.clone(), false));
                }
                if style::outlined(ui, tr.get("item-open")).clicked() {
                    asked.act = Some(ScreenAct::Show(path, true));
                }
            });
            return;
        }
        Status::Refused(rejection) => {
            line(ui, wording::refusal(&rejection, tr), p.failed);
            if let Rejection::NameTaken { suggestion } = &rejection
                && let Some(name) = suggestion.file_name()
            {
                let name = name.to_string_lossy().into_owned();
                let label = tr.with(
                    "refused-rename",
                    &[("name", FluentValue::from(name.as_str()))],
                );
                if style::outlined(ui, label).clicked() {
                    asked.go = Some(Go::Rename(name));
                }
            }
        }
        Status::Failed(failure) => {
            let why = wording::failure(&failure, tr);
            line(
                ui,
                tr.with("editor-failed", &[("error", FluentValue::from(why))]),
                p.failed,
            );
            line(ui, failure.reason, p.secondary);
        }
        Status::Cancelled => line(ui, tr.get("editor-cancelled"), p.failed),
    }
    ui.horizontal(|ui| {
        let more = 32.0;
        let width = ui.available_width() - more - ui.spacing().item_spacing.x;
        let approve_enabled = open && unresolved == 0 && can_approve;
        let approve = style::primary_sized(
            ui,
            &tr.get("editor-approve"),
            approve_enabled,
            egui::vec2(width, 32.0),
        );
        if focus_footer && approve_enabled {
            approve.request_focus();
        }
        if approve.clicked() {
            asked.decide = Some(Action::Approve);
        }
        if unresolved > 0 {
            approve.on_disabled_hover_text(tr.get("editor-approve-blocked"));
        }
        let sense = if open {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (rect, mut menu) = ui.allocate_exact_size(egui::vec2(more, 32.0), sense);
        if focus_footer && !approve_enabled && open {
            menu.request_focus();
        }
        let label = tr.get("editor-more");
        menu.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, open, &label));
        let border = if open && menu.hovered() {
            p.secondary
        } else {
            p.border
        };
        ui.painter().rect_stroke(
            rect,
            style::BUTTON_RADIUS,
            egui::Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let dots = if open { p.text } else { p.disabled };
        for dx in [-5.0, 0.0, 5.0] {
            ui.painter()
                .circle_filled(rect.center() + egui::vec2(dx, 0.0), 1.5, dots);
        }
        style::focus_ring(ui, &menu);
        if open {
            menu = menu.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        if !open {
            return;
        }
        egui::Popup::menu(&menu).show(|ui| {
            if unresolved > 0 && ui.button(tr.get("editor-export-warnings")).clicked() {
                asked.decide = Some(Action::ExportWithWarnings);
            }
            if ui.button(tr.get("editor-export-plain")).clicked() {
                asked.decide = Some(Action::ExportWithoutAnonymization);
            }
        });
    });
}

/// Minutes and whole seconds, as the track list shows where a track is.
fn short_time(seconds: f64) -> String {
    let whole = seconds.max(0.0).floor() as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// The tracks found and the ones drawn, each selecting itself and going to its frames; under
/// them, what the selected drawn track can do.
fn track_list(
    ui: &mut egui::Ui,
    tr: &Translator,
    video: &mut VideoEditor,
    draft: &mut Draft,
    tracks: &[cloakframe_engine::video::tracking::TrackSummary],
    open: bool,
    focus_row: &mut bool,
) {
    let p = *Palette::of(ui);
    let masked = tracks
        .iter()
        .filter(|t| !draft.is_track_excluded(t.id))
        .count();
    let title = tr.with(
        "editor-tracks",
        &[
            ("count", FluentValue::from(tracks.len())),
            ("masked", FluentValue::from(masked)),
        ],
    );
    style::group_title(ui, &title);
    let seconds = |k: u64| video.clip.preview.as_ref().map_or(0.0, |p| p.seconds(k));
    let span = |first: u64, last: u64| {
        format!(
            "{}–{}",
            short_time(seconds(first)),
            short_time(seconds(last))
        )
    };
    let mut go_to = None;
    a11y::list(ui, &title, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for t in tracks {
            let mut on = !draft.is_track_excluded(t.id);
            let kind = kind_name(t.kind, tr);
            let name = if t.low_confidence {
                format!("{kind} · {}", tr.get("editor-track-weak"))
            } else {
                kind
            };
            let selected = draft.selected == Some(Pick::Track(t.id));
            let (row, check) =
                masked_row(ui, selected, &mut on, open, &name, &span(t.first, t.last));
            focus_first_row(focus_row, &row);
            if check.changed() {
                draft.toggle_track(t.id);
            }
            let row = if t.low_confidence {
                row.on_hover_text(tr.get("editor-track-low"))
            } else {
                row
            };
            if row.clicked() || check.changed() {
                draft.selected = Some(Pick::Track(t.id));
                go_to = Some((t.first, t.last));
            }
        }
        let spans: Vec<(u64, u64)> = draft
            .doc
            .video
            .added_tracks
            .iter()
            .map(|t| (t.first, t.last))
            .collect();
        for (i, (first, last)) in spans.into_iter().enumerate() {
            let selected = draft.selected == Some(Pick::Manual(i));
            let drawn = tr.with("editor-drawn-item", &[("n", FluentValue::from(i + 1))]);
            let detail = span(first, last);
            let (rect, row) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), style::BUTTON_HEIGHT),
                egui::Sense::click(),
            );
            let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
            focus_first_row(focus_row, &row);
            row.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ListItem, true, format!("{drawn}, {detail}"))
            });
            if selected {
                ui.painter()
                    .rect_filled(rect.expand2(egui::vec2(8.0, 0.0)), 5, p.sidebar);
            } else if row.hovered() {
                ui.painter()
                    .rect_filled(rect.expand2(egui::vec2(8.0, 0.0)), 5, p.empty);
            }
            style::focus_ring(ui, &row);
            let painter = ui.painter();
            painter.text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                &drawn,
                egui::FontId::proportional(13.0),
                p.text,
            );
            painter.text(
                rect.right_center(),
                egui::Align2::RIGHT_CENTER,
                &detail,
                egui::FontId::proportional(12.0),
                p.secondary,
            );
            if row.clicked() {
                draft.selected = Some(Pick::Manual(i));
                go_to = Some((first, last));
            }
        }
    });
    if let Some((first, last)) = go_to {
        video.seek(video.at.clamp(first, last), draft.frames());
    }
    let Some(Pick::Manual(i)) = draft.selected else {
        return;
    };
    let Some(track) = draft.doc.video.added_tracks.get(i) else {
        return;
    };
    let at = video.at;
    let keyframes = track.keyframes.len();
    let on_keyframe = track.keyframes.iter().any(|k| k.frame == at);
    let mut action = None;
    ui.add_enabled_ui(open, |ui| {
        ui.horizontal_wrapped(|ui| {
            if style::small(ui, &tr.get("editor-drawn-start"), false).clicked() {
                action = Some(Drawn::Start);
            }
            if style::small(ui, &tr.get("editor-drawn-end"), false).clicked() {
                action = Some(Drawn::End);
            }
            let remove_keyframe = tr.get("editor-drawn-remove-keyframe");
            if ui
                .add_enabled_ui(on_keyframe && keyframes > 1, |ui| {
                    style::small(ui, &remove_keyframe, false)
                })
                .inner
                .clicked()
            {
                action = Some(Drawn::RemoveKeyframe);
            }
            if style::small(ui, &tr.get("editor-drawn-remove"), false).clicked() {
                action = Some(Drawn::Remove);
            }
        });
    });
    match action {
        Some(Drawn::Start) => draft.trim(i, at, true),
        Some(Drawn::End) => draft.trim(i, at, false),
        Some(Drawn::RemoveKeyframe) => draft.remove_keyframe(i, at),
        Some(Drawn::Remove) => draft.remove_track(i),
        None => {}
    }
}

/// Where in a video a problem is.
fn problem_frame(problem: &Problem) -> Option<u64> {
    match problem {
        Problem::UnresolvedGap { first, .. } => Some(*first),
        Problem::FailedFrame { frame } => Some(*frame),
        Problem::CappedCandidates { frame, .. } | Problem::WeakCandidate { frame, .. } => *frame,
    }
}

enum Drawn {
    Start,
    End,
    RemoveKeyframe,
    Remove,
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

/// The photo with its boxes; returns what the keys asked for.
#[allow(clippy::too_many_arguments)]
fn canvas(
    ui: &mut egui::Ui,
    tr: &Translator,
    editor: &mut Editor,
    draft: &mut Draft,
    detections: &[cloakframe_core::detection::Detection],
    options: &crate::run::RunOptions,
    overlay: Option<Arc<Overlay>>,
    open: bool,
    can_approve: bool,
    suppress_focus: bool,
) -> (CanvasAct, bool) {
    let Some(picture) = &mut editor.picture else {
        ui.label(tr.get("editor-loading"));
        return (CanvasAct::None, false);
    };
    if let Some(e) = &picture.error {
        ui.colored_label(
            ui.visuals().error_fg_color,
            tr.with(
                "editor-unreadable",
                &[("error", FluentValue::from(e.as_str()))],
            ),
        );
        return (CanvasAct::None, false);
    }
    let Some((width, height)) = picture.size else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr.get("editor-loading"));
        });
        return (CanvasAct::None, false);
    };
    let size = egui::vec2(width as f32, height as f32);
    let (rect, response) =
        ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Canvas, true, tr.get("editor-canvas"))
    });
    let fit = (rect.width() / size.x).min(rect.height() / size.y) * 0.95;
    let ppp = ui.ctx().pixels_per_point();
    let max_scale = 8.0 / ppp;
    let view = editor.view.get_or_insert(View {
        scale: fit,
        center: (size / 2.0).to_pos2(),
    });
    // Keys go to the photo unless another widget took them, as one does when tabbed to.
    let unfocused = ui.memory(|m| m.focused().is_none());
    if !behind_modal(ui, &response)
        && !suppress_focus
        && (editor.focus || unfocused || response.clicked() || response.drag_started())
    {
        response.request_focus();
        editor.focus = false;
    }
    let focused = response.has_focus();
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }

    let origin = |v: &View| rect.center() - v.center.to_vec2() * v.scale;
    let to_photo = |v: &View, p: egui::Pos2| ((p - origin(v)) / v.scale).to_pos2();
    let to_screen = |v: &View, r: Rect| {
        egui::Rect::from_min_size(
            origin(v) + egui::vec2(r.x(), r.y()) * v.scale,
            egui::vec2(r.width(), r.height()) * v.scale,
        )
    };
    let zoom_at = |v: &mut View, factor: f32, at: egui::Pos2| {
        let fixed = to_photo(v, at);
        v.scale = (v.scale * factor).clamp(fit.min(1.0 / ppp) * 0.5, max_scale);
        v.center = fixed - (at - rect.center()) / v.scale;
    };

    if response.hovered() {
        let (zoom, scroll, pointer) = ui.input(|i| {
            (
                i.zoom_delta(),
                i.smooth_scroll_delta(),
                i.pointer.hover_pos(),
            )
        });
        if zoom != 1.0 {
            zoom_at(view, zoom, pointer.unwrap_or(rect.center()));
        } else if scroll != egui::Vec2::ZERO {
            view.center -= scroll / view.scale;
        }
    }

    // Boxes in the order a click picks them: added areas over detections over weak candidates.
    let hit = |v: &View, at: egui::Pos2, draft: &Draft| -> Option<Pick> {
        let slack = 4.0;
        let inside = |r: Rect| to_screen(v, r).expand(slack).contains(at);
        draft
            .doc
            .edits
            .added
            .iter()
            .rposition(|&r| inside(r))
            .map(Pick::Added)
            .or_else(|| {
                detections
                    .iter()
                    .rposition(|d| inside(d.bbox()))
                    .map(Pick::Detection)
            })
            .or_else(|| {
                draft
                    .problems()
                    .iter()
                    .position(|p| matches!(p, Problem::WeakCandidate { bbox, .. } if inside(*bbox)))
                    .map(Pick::Problem)
            })
    };

    let selected_handle =
        |v: &View, at: egui::Pos2, draft: &Draft| -> Option<(usize, Handle, Rect)> {
            let Some(Pick::Added(i)) = draft.selected else {
                return None;
            };
            let &area = draft.doc.edits.added.get(i)?;
            hit_handle(to_screen(v, area), at).map(|handle| (i, handle, area))
        };

    // The preview hides the boxes, so a press during it cannot have been aimed at one.
    let boxes_drawn = !editor.previewing;
    if open
        && boxes_drawn
        && response.clicked_by(egui::PointerButton::Primary)
        && let Some(at) = response.interact_pointer_pos()
    {
        match hit(view, at, draft) {
            Some(Pick::Detection(i)) => {
                draft.toggle(i);
                draft.selected = Some(Pick::Detection(i));
            }
            picked => draft.selected = picked,
        }
    }
    if response.drag_started()
        && let Some(at) = ui.input(|i| i.pointer.press_origin())
    {
        let middle = ui.input(|i| i.pointer.middle_down() || i.pointer.secondary_down());
        editor.drag = Some(if middle || !open {
            Drag::Panning
        } else if boxes_drawn
            && let Some((index, handle, original)) = selected_handle(view, at, draft)
        {
            draft.begin_gesture();
            Drag::Resizing {
                index,
                handle,
                original,
            }
        } else {
            match hit(view, at, draft).filter(|_| boxes_drawn) {
                Some(Pick::Added(i)) => {
                    draft.selected = Some(Pick::Added(i));
                    draft.begin_gesture();
                    Drag::Moving {
                        last: to_photo(view, at),
                    }
                }
                _ => Drag::Adding {
                    from: to_photo(view, at),
                    to: to_photo(view, at),
                },
            }
        });
    }
    if response.dragged()
        && let Some(at) = response.interact_pointer_pos()
    {
        let now = to_photo(view, at);
        match &mut editor.drag {
            Some(Drag::Adding { to, .. }) => *to = now,
            Some(Drag::Moving { last }) => {
                let delta = now - *last;
                *last = now;
                if let Some(Pick::Added(i)) = draft.selected {
                    draft.gesture(|doc, bounds| Draft::shift(doc, i, (delta.x, delta.y), bounds));
                }
            }
            Some(Drag::Resizing {
                index,
                handle,
                original,
            }) => {
                let (index, handle, original) = (*index, *handle, *original);
                if let Some(resized) = resize_rect(original, handle, now) {
                    draft.gesture(|doc, bounds| Draft::set_rect(doc, index, resized, bounds));
                }
            }
            Some(Drag::Panning) => view.center -= response.drag_delta() / view.scale,
            None => {}
        }
    }
    if response.drag_stopped() {
        match editor.drag.take() {
            Some(Drag::Adding { from, to }) => {
                let area = Rect::new(
                    from.x.min(to.x),
                    from.y.min(to.y),
                    (from.x - to.x).abs(),
                    (from.y - to.y).abs(),
                );
                if let Ok(area) = area
                    && area.width() >= 2.0
                    && area.height() >= 2.0
                {
                    draft.add(area);
                }
            }
            Some(Drag::Moving { .. } | Drag::Resizing { .. }) => draft.end_gesture(),
            _ => {}
        }
    }

    if let Some(drag) = &editor.drag {
        let icon = match drag {
            Drag::Adding { .. } => egui::CursorIcon::Crosshair,
            Drag::Moving { .. } | Drag::Panning => egui::CursorIcon::Grabbing,
            Drag::Resizing { handle, .. } => handle.cursor(),
        };
        ui.ctx().set_cursor_icon(icon);
    } else if response.hovered()
        && boxes_drawn
        && let Some(at) = response.hover_pos()
    {
        let icon = if !open {
            egui::CursorIcon::Grab
        } else if let Some((_, handle, _)) = selected_handle(view, at, draft) {
            handle.cursor()
        } else {
            match hit(view, at, draft) {
                Some(Pick::Added(_)) => egui::CursorIcon::Grab,
                Some(Pick::Detection(_) | Pick::Problem(_)) => egui::CursorIcon::PointingHand,
                _ => egui::CursorIcon::Crosshair,
            }
        };
        ui.ctx().set_cursor_icon(icon);
    }

    let mut act = CanvasAct::None;
    if focused {
        let events = ui.input(|i| i.events.clone());
        let step = |m: egui::Modifiers| if m.shift { 10.0 } else { 1.0 };
        for event in events {
            match event {
                egui::Event::Text(t) if t == "?" => editor.help = !editor.help,
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers: m,
                    ..
                } => match key {
                    egui::Key::Escape if !repeat && editor.help => editor.help = false,
                    egui::Key::Escape if !repeat => draft.selected = None,
                    egui::Key::Enter
                        if !repeat
                            && m.command
                            && open
                            && can_approve
                            && draft.unresolved() == 0 =>
                    {
                        act = CanvasAct::Approve;
                    }
                    egui::Key::Z if open && m.command && m.shift => draft.redo(),
                    egui::Key::Z if open && m.command => draft.undo(),
                    egui::Key::Y if open && m.command => draft.redo(),
                    egui::Key::Tab => {
                        draft.selected = cycle(draft, detections.len(), !m.shift);
                    }
                    egui::Key::Enter if !repeat && open && !m.command => {
                        if let Some(Pick::Detection(i)) = draft.selected {
                            draft.toggle(i);
                        }
                    }
                    egui::Key::Delete | egui::Key::Backspace if !repeat && open => {
                        if let Some(Pick::Added(i)) = draft.selected {
                            draft.remove(i);
                        }
                    }
                    egui::Key::ArrowLeft
                    | egui::Key::ArrowRight
                    | egui::Key::ArrowUp
                    | egui::Key::ArrowDown => {
                        let (dx, dy) = match key {
                            egui::Key::ArrowLeft => (-1.0, 0.0),
                            egui::Key::ArrowRight => (1.0, 0.0),
                            egui::Key::ArrowUp => (0.0, -1.0),
                            _ => (0.0, 1.0),
                        };
                        let d = (dx * step(m), dy * step(m));
                        match draft.selected {
                            Some(Pick::Added(i)) if open && m.alt => {
                                draft.change(|doc, bounds| Draft::grow(doc, i, d, bounds));
                            }
                            Some(Pick::Added(i)) if open => {
                                draft.change(|doc, bounds| Draft::shift(doc, i, d, bounds));
                            }
                            _ => view.center += egui::vec2(d.0, d.1) * 40.0 / step(m) / view.scale,
                        }
                    }
                    egui::Key::Plus | egui::Key::Equals => zoom_at(view, 2.0, rect.center()),
                    egui::Key::Minus => zoom_at(view, 0.5, rect.center()),
                    egui::Key::Num0 => {
                        *view = View {
                            scale: fit,
                            center: (size / 2.0).to_pos2(),
                        };
                    }
                    egui::Key::Num1 => zoom_at(view, 1.0 / ppp / view.scale, rect.center()),
                    egui::Key::PageDown if !repeat => act = CanvasAct::Go(Go::Step(1)),
                    egui::Key::PageUp if !repeat => act = CanvasAct::Go(Go::Step(-1)),
                    _ => {}
                },
                _ => {}
            }
        }
        editor.previewing = ui.input(|i| i.key_down(egui::Key::Space));
    } else {
        editor.previewing = false;
    }

    let masked = if editor.previewing {
        let generation = match &editor.previewed {
            Some((doc, n)) if *doc == draft.doc => *n,
            previous => {
                let n = previous.as_ref().map_or(1, |(_, n)| n + 1);
                picture.mask(
                    n,
                    draft.doc.edits.regions(detections),
                    options.style(),
                    overlay,
                );
                editor.previewed = Some((draft.doc.clone(), n));
                n
            }
        };
        Some(generation)
    } else {
        None
    };

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Palette::of(ui).canvas);
    let view = *view;
    picture.paint(&painter, origin(&view), view.scale, masked);
    if editor.previewing {
        painter.text(
            rect.left_top() + egui::vec2(8.0, 8.0),
            egui::Align2::LEFT_TOP,
            tr.get("editor-preview"),
            egui::FontId::proportional(14.0),
            ui.visuals().strong_text_color(),
        );
        return (act, response.has_focus());
    }
    let p = *Palette::of(ui);
    let problems = draft.problems().to_vec();
    for (i, problem) in problems.iter().enumerate() {
        if let Problem::WeakCandidate { bbox, .. } = problem {
            let open = draft.doc.resolutions[i] == Resolution::Unresolved;
            let at = to_screen(&view, *bbox);
            let selected = draft.selected == Some(Pick::Problem(i));
            if open {
                paint_mark(&painter, at, Mark::Uncertain, selected, &p);
                uncertain_tag(&painter, at, &tr.get("editor-track-weak"), &p);
            } else {
                paint_mark(&painter, at, Mark::Unmasked, selected, &p);
            }
        }
    }
    for (i, d) in detections.iter().enumerate() {
        let mark = if draft.is_excluded(i) {
            Mark::Unmasked
        } else {
            Mark::Masked
        };
        let selected = draft.selected == Some(Pick::Detection(i));
        paint_mark(&painter, to_screen(&view, d.bbox()), mark, selected, &p);
    }
    for (i, area) in draft.doc.edits.added.iter().enumerate() {
        let selected = draft.selected == Some(Pick::Added(i));
        let screen = to_screen(&view, *area);
        paint_mark(&painter, screen, Mark::Masked, selected, &p);
        if selected && open {
            paint_handles(&painter, screen, &p);
        }
    }
    if let Some(Drag::Adding { from, to }) = &editor.drag {
        let screen = egui::Rect::from_two_pos(
            origin(&view) + from.to_vec2() * view.scale,
            origin(&view) + to.to_vec2() * view.scale,
        );
        paint_mark(&painter, screen, Mark::Masked, false, &p);
    }
    (act, response.has_focus())
}

/// The next (or previous) box a Tab selects: detections, then added areas, then weak candidates.
fn cycle(draft: &Draft, detections: usize, forward: bool) -> Option<Pick> {
    let mut picks: Vec<Pick> = (0..detections).map(Pick::Detection).collect();
    picks.extend((0..draft.doc.edits.added.len()).map(Pick::Added));
    picks.extend(
        draft
            .problems()
            .iter()
            .enumerate()
            .filter(|(_, p)| matches!(p, Problem::WeakCandidate { .. }))
            .map(|(i, _)| Pick::Problem(i)),
    );
    if picks.is_empty() {
        return None;
    }
    let n = picks.len();
    let at = draft
        .selected
        .and_then(|s| picks.iter().position(|&p| p == s));
    let next = match (at, forward) {
        (None, true) => 0,
        (None, false) => n - 1,
        (Some(i), true) => (i + 1) % n,
        (Some(i), false) => (i + n - 1) % n,
    };
    Some(picks[next])
}

/// The line under the photo: what the pointer does, and the way to every shortcut.
fn hint(ui: &mut egui::Ui, tr: &Translator, help: &mut bool) {
    let p = *Palette::of(ui);
    ui.painter().hline(
        ui.max_rect().x_range(),
        ui.max_rect().top(),
        egui::Stroke::new(1.0, p.faint_line),
    );
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let text = tr.get("editor-hint");
        let shortcuts = tr.get("editor-shortcuts");
        let width = style::text_width(ui, &text) * 12.0 / 13.0
            + style::text_width(ui, &shortcuts) * 12.0 / 13.0
            + 3.0 * ui.spacing().item_spacing.x;
        ui.add_space(((ui.available_width() - width) / 2.0).max(20.0));
        ui.label(egui::RichText::new(text).size(12.0).color(p.secondary));
        ui.label(egui::RichText::new("·").size(12.0).color(p.secondary));
        let link = ui
            .add(
                egui::Button::new(egui::RichText::new(shortcuts).size(12.0).color(p.secondary))
                    .frame(false),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        style::focus_ring(ui, &link);
        if link.clicked() {
            *help = !*help;
        }
    });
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

/// A box as the design draws it; a selected box gets a ring in the text colour.
pub(crate) fn paint_mark(
    painter: &egui::Painter,
    rect: egui::Rect,
    mark: Mark,
    selected: bool,
    p: &Palette,
) {
    if matches!(mark, Mark::Masked | Mark::Between) {
        painter.rect_filled(rect, 0.0, MASK_FILL);
    }
    let ring = if selected {
        egui::Stroke::new(2.0, p.text)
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
        egui::FontId::proportional(11.0),
        egui::Color32::WHITE,
    );
    let size = galley.size() + egui::vec2(10.0, 2.0);
    let tag = egui::Rect::from_min_size(rect.left_top() - egui::vec2(0.0, size.y + 2.0), size);
    painter.rect_filled(tag, 3, p.uncertain);
    painter.galley(tag.min + egui::vec2(5.0, 1.0), galley, egui::Color32::WHITE);
}

/// The `?` overlay, of the photo or the video editor, in the shared modal style.
fn shortcuts(ctx: &egui::Context, tr: &Translator, open: &mut bool, video: bool) {
    let p = *Palette::of_ctx(ctx);
    let undo = ctx.format_shortcut(&egui::KeyboardShortcut::new(
        egui::Modifiers::COMMAND,
        egui::Key::Z,
    ));
    let redo = ctx.format_shortcut(&egui::KeyboardShortcut::new(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    ));
    let approve = ctx.format_shortcut(&egui::KeyboardShortcut::new(
        egui::Modifiers::COMMAND,
        egui::Key::Enter,
    ));
    let command = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    let rows: Vec<(String, &str)> = if video {
        vec![
            (tr.get("keys-click"), "video-shortcut-click"),
            (tr.get("keys-drag"), "video-shortcut-drag"),
            ("Space".to_owned(), "video-shortcut-space"),
            (tr.get("keys-m"), "video-shortcut-mask"),
            ("← / →".to_owned(), "video-shortcut-frames"),
            ("Home / End".to_owned(), "video-shortcut-ends"),
            ("[ / ]".to_owned(), "video-shortcut-gaps"),
            ("Tab / Shift+Tab".to_owned(), "shortcut-tab"),
            ("Enter".to_owned(), "video-shortcut-enter"),
            (tr.get("keys-alt-arrows"), "video-shortcut-alt-arrows"),
            (
                tr.with(
                    "keys-alt-command-arrows",
                    &[("command", FluentValue::from(command))],
                ),
                "video-shortcut-resize",
            ),
            ("Delete".to_owned(), "video-shortcut-delete"),
            (undo, "shortcut-undo"),
            (redo, "shortcut-redo"),
            ("+  −  0  1".to_owned(), "shortcut-zoom"),
            ("Page Up / Page Down".to_owned(), "shortcut-pages"),
            (approve, "shortcut-approve"),
            ("F6".to_owned(), "shortcut-pane"),
            ("?".to_owned(), "shortcut-help"),
        ]
    } else {
        vec![
            (tr.get("keys-click"), "shortcut-click"),
            (tr.get("keys-drag"), "shortcut-drag"),
            ("Tab / Shift+Tab".to_owned(), "shortcut-tab"),
            ("Enter".to_owned(), "shortcut-enter"),
            (tr.get("keys-arrows"), "shortcut-arrows"),
            (tr.get("keys-alt-arrows"), "shortcut-alt-arrows"),
            ("Delete".to_owned(), "shortcut-delete"),
            (tr.get("keys-space"), "shortcut-space"),
            (undo, "shortcut-undo"),
            (redo, "shortcut-redo"),
            ("+  −  0  1".to_owned(), "shortcut-zoom"),
            ("Page Up / Page Down".to_owned(), "shortcut-pages"),
            (approve, "shortcut-approve"),
            ("F6".to_owned(), "shortcut-pane"),
            ("?".to_owned(), "shortcut-help"),
        ]
    };
    let title = tr.get("shortcuts-title");
    let width = (ctx.content_rect().width() - 48.0).clamp(380.0, 580.0);
    let target_height = if video { 540.0 } else { 460.0 };
    let height = (ctx.content_rect().height() - 64.0).clamp(280.0, target_height);
    let line = egui::Stroke::new(1.0, p.faint_line);
    let mut close_now = false;
    let modal = egui::Modal::new(egui::Id::unique("review-shortcuts"))
        .frame(style::dialog_frame(ctx))
        .backdrop_color(style::dialog_backdrop(ctx))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_width(width);
            let top = ui.cursor().top();
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                node.set_role(egui::accesskit::Role::Dialog);
            });
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(24, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(&title).font(style::medium(14.0)));
                });
            ui.painter()
                .hline(ui.max_rect().x_range(), ui.min_rect().bottom(), line);
            let rest = egui::Rect::from_x_y_ranges(
                ui.max_rect().x_range(),
                ui.cursor().top()..=top + height,
            );
            ui.advance_cursor_after_rect(rest);
            let (middle, footer) =
                rest.split_top_bottom_at_y(rest.bottom() - (style::BUTTON_HEIGHT + 28.0));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(middle)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_clip_rect(middle.intersect(ui.clip_rect()));
                    egui::ScrollArea::vertical()
                        .id_salt("shortcut-rows-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::NONE
                                .inner_margin(egui::Margin::symmetric(24, 16))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 8.0;
                                    let key_col = 180.0_f32.min(ui.available_width() * 0.42);
                                    for (keys, what) in rows {
                                        ui.horizontal_top(|ui| {
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(key_col, 22.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.set_min_width(key_col);
                                                    style::keycap(ui, &keys);
                                                },
                                            );
                                            ui.vertical(|ui| {
                                                ui.set_width(ui.available_width());
                                                ui.add_space(2.0);
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(tr.get(what))
                                                            .color(p.body),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                        });
                                    }
                                    ui.add_space(6.0);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(tr.get("shortcut-scroll"))
                                                .size(12.0)
                                                .color(p.secondary),
                                        )
                                        .wrap(),
                                    );
                                });
                        });
                },
            );
            ui.painter()
                .hline(footer.x_range(), footer.top() + 0.5, line);
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(footer)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(24, 14))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), style::BUTTON_HEIGHT),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if style::primary(ui, &tr.get("shortcuts-close"), true)
                                        .clicked()
                                    {
                                        close_now = true;
                                    }
                                },
                            );
                        });
                },
            );
        });
    if close_now || modal.should_close() {
        *open = false;
    }
}
