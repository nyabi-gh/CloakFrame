//! The review screen (plan 6 "사진 검토", "영상 검토"): the queue of a session's items, and the
//! editor in which a photo's masks or a video's tracks are toggled, added, moved and previewed
//! before the item is decided.

use std::path::PathBuf;
use std::sync::Arc;

use cloakframe_core::item::ItemId;
use cloakframe_engine::media_processor::MediaProcessor;
use cloakframe_engine::review::Action;
use cloakframe_engine::scan::MediaKind;
use cloakframe_engine::session::{SessionItem, StoredMedia};
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::a11y;
use crate::draft::{Doc, Draft};
use crate::i18n::Translator;
use crate::queue::{self, Group};
use crate::review::{Review, Status};
use crate::style::{self, Palette};
use crate::thumbnails::{Thumbnails, VideoTools};
use crate::tiles::Picture;
use crate::video::Clip;
use crate::video_editor::{self, VideoEditor};
use crate::wording;

mod canvas;
mod handles;
mod inspector;

use canvas::{Drag, canvas, hint};
pub(crate) use handles::{
    Handle, Mark, behind_modal, dashed, hit_handle, paint_handles, paint_mark, resize_rect,
    uncertain_tag,
};
pub(crate) use inspector::kind_name;
use inspector::{Asked, footer_height, inspector};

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
