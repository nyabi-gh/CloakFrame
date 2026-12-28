//! The review screen (plan 6 "사진 검토", "영상 검토"): the queue of a session's items, and the
//! editor in which a photo's masks or a video's tracks are toggled, added, moved and previewed
//! before the item is decided.

use std::path::PathBuf;
use std::sync::Arc;

use cloakframe_core::item::ItemId;
use cloakframe_engine::media_processor::MediaProcessor;
use cloakframe_engine::review::Action;
use cloakframe_engine::session::{SessionItem, StoredMedia};
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::draft::{Doc, Draft, Pick};
use crate::i18n::Translator;
use crate::review::{Review, Status};
use crate::style::{self, Palette};
use crate::thumbnails::{Thumbnails, VideoTools};
use crate::tiles::Picture;
use crate::video::Clip;
use crate::video_editor::{self, VideoEditor};

mod canvas;
mod handles;
mod inspector;
mod queue_view;
mod toolbar;

use canvas::{Drag, canvas, hint};
pub(crate) use handles::{
    Handle, Mark, behind_modal, dashed, hit_handle, paint_handles, paint_mark, resize_rect,
    selection_number, uncertain_tag,
};
pub(crate) use inspector::kind_name;
use inspector::{Asked, footer_height, inspector};

/// What the screen asks of the window.
pub enum ScreenAct {
    Done,
    Discard,
    Inspect {
        original: PathBuf,
        copy: PathBuf,
        status: &'static str,
        from: egui::Id,
    },
    /// Show in the file manager, or open with `true`.
    Show(PathBuf, bool),
}

/// An export the user has to confirm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub item: ItemId,
    pub action: Action,
    pub rename_to: Option<String>,
}

pub struct ReviewScreen {
    pub review: Review,
    pub editor: Option<Editor>,
    thumbnails: Option<Thumbnails>,
    pub confirm: Option<Confirm>,
    queue_filter: queue_view::QueueFilter,
    confirm_approve_ready: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CanvasTool {
    #[default]
    Edit,
    Pan,
}

impl CanvasTool {
    pub(crate) fn toggled(self) -> Self {
        match self {
            Self::Edit => Self::Pan,
            Self::Pan => Self::Edit,
        }
    }
}

/// How the photo sits in the canvas: `scale` points per photo pixel, `center` the photo point
/// at the canvas's center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub scale: f32,
    pub center: egui::Pos2,
}

impl View {
    pub(crate) fn zoom(&mut self, factor: f32, fit: f32, ppp: f32) {
        self.scale = (self.scale * factor).clamp(fit.min(1.0 / ppp) * 0.5, 8.0 / ppp);
    }
}

#[derive(Default)]
pub(crate) struct ViewControls {
    zoom: Option<f32>,
    pub(crate) preview: bool,
    last_fit: Option<f32>,
}

impl ViewControls {
    pub(crate) fn apply(&mut self, view: &mut View, size: egui::Vec2, fit: f32, ppp: f32) {
        // Resizing a fitted canvas should leave it fitted without losing custom zoom or pan.
        if self.last_fit == Some(view.scale) && view.center == (size / 2.0).to_pos2() {
            view.scale = fit;
        }
        self.last_fit = Some(fit);
        if let Some(factor) = self.zoom.take() {
            view.zoom(factor, fit, ppp);
        }
    }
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
    pub live_mask: bool,
    pub style_open: bool,
    pub pending_image_method: bool,
    pub style_error: Option<String>,
    pub tool: CanvasTool,
    pub hovered: Option<Pick>,
    controls: ViewControls,
    drag: Option<Drag>,
    /// Monotonically increasing generation for masked preview tiles so style changes never reuse
    /// stale tile cache keys.
    pub(super) preview_generation: u64,
    /// The document and options the masking preview was last made of, and its generation.
    pub(super) previewed: Option<(Doc, crate::run::RunOptions, u64)>,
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
            live_mask: false,
            style_open: false,
            pending_image_method: false,
            style_error: None,
            tool: CanvasTool::Edit,
            hovered: None,
            controls: ViewControls::default(),
            drag: None,
            preview_generation: 0,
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
            queue_filter: queue_view::QueueFilter::All,
            confirm_approve_ready: false,
        }
    }

    pub fn open_item(&mut self, item: ItemId, ctx: &egui::Context) {
        if matches!(
            self.review.status(item),
            Status::Rendering | Status::Saved(_)
        ) {
            return;
        }
        let style_open = self.editor.as_ref().is_some_and(|e| e.style_open);
        if let Some(stored) = self.review.order.iter().find(|i| i.item == item) {
            let mut editor = Editor::new(stored, self.review.processor(), ctx);
            editor.style_open = style_open;
            self.editor = Some(editor);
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

    pub fn has_modal(&self) -> bool {
        self.confirm.is_some()
            || self.confirm_approve_ready
            || self.editor.as_ref().is_some_and(|e| e.help)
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
            self.queue_ui(ui, tr, video)
        };
        self.confirm_dialog(&ctx, tr);
        self.approve_ready_dialog(&ctx, tr);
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
        if self.editor.is_some() {
            let folder = folder_name(&self.review.session.output);
            self.editor_toolbar(ui, bar, title_left, &folder, tr);
            None
        } else {
            self.queue_toolbar(ui, bar, tr)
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
                    self.request_decision(item, action, Some(name), ctx);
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
        let modal_open = !ui.memory(|m| m.allows_interaction(ui.layer_id()))
            || editor.help
            || self.confirm.is_some()
            || self.confirm_approve_ready;
        // Editor-level shortcuts work regardless of whether focus is on the canvas or inspector.
        if !modal_open {
            let allow_edit = open && !editor.previewing && !editor.controls.preview;
            let unresolved = self.review.drafts.get(&item).map_or(0, Draft::unresolved);
            ui.input_mut(|input| {
                if editor.controls.preview
                    && input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                {
                    editor.controls.preview = false;
                }
                if consume_first_press(input, egui::Modifiers::COMMAND, egui::Key::Enter)
                    && allow_edit
                    && can_approve
                    && unresolved == 0
                {
                    asked.decide = Some(Action::Approve);
                }
                if allow_edit {
                    if input.consume_key(
                        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                        egui::Key::Z,
                    ) || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)
                    {
                        if let Some(draft) = self.review.drafts.get_mut(&item) {
                            draft.redo();
                        }
                    } else if input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)
                        && let Some(draft) = self.review.drafts.get_mut(&item)
                    {
                        draft.undo();
                    }
                }
                if consume_first_press(input, egui::Modifiers::NONE, egui::Key::PageDown) {
                    asked.go = Some(Go::Step(1));
                } else if consume_first_press(input, egui::Modifiers::NONE, egui::Key::PageUp) {
                    asked.go = Some(Go::Step(-1));
                }
            });
            let toggled_help = ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Text(t) if t == "?"))
            });
            if toggled_help {
                editor.help = !editor.help;
            }
        }
        let prev_hovered = editor.hovered;
        let mut next_hovered = None;
        let switch_pane = !modal_open && ui.input(|i| i.key_pressed(egui::Key::F6));
        let p = *Palette::of(ui);
        let whole = ui.max_rect();
        let (left, right) = whole.split_left_right_at_x(whole.right() - style::INSPECTOR_WIDTH);
        // Lay out canvas before inspector so Tab and AccessKit read left-to-right.
        let left_focused = ui
            .scope_builder(
                egui::UiBuilder::new()
                    .max_rect(left)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_clip_rect(left.intersect(ui.clip_rect()));
                    let overlay = self.review.overlay();
                    let Some(draft) = self.review.drafts.get_mut(&item) else {
                        return false;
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
                                        switch_pane,
                                        prev_hovered,
                                        &mut next_hovered,
                                    )
                                })
                                .inner;
                            ui.scope_builder(egui::UiBuilder::new().max_rect(bottom), |ui| {
                                hint(ui, tr, &mut editor.help, editor.controls.preview);
                            });
                            result
                        }
                        StoredMedia::Video { tracks, .. } => {
                            let Some(video) = &mut editor.video else {
                                return false;
                            };
                            video_editor::ui(
                                ui,
                                tr,
                                video,
                                &mut editor.controls,
                                &mut editor.tool,
                                prev_hovered,
                                &mut next_hovered,
                                draft,
                                tracks,
                                open,
                                &mut editor.help,
                                switch_pane,
                            )
                        }
                    }
                },
            )
            .inner;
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
                    prev_hovered,
                    &mut next_hovered,
                );
            },
        );
        editor.hovered = next_hovered;
        if editor.hovered != prev_hovered {
            ctx.request_repaint();
        }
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
            self.request_decision(item, action, None, &ctx);
        } else {
            self.go(asked.go, item, &ctx);
        }
        asked.act
    }

    fn request_decision(
        &mut self,
        item: ItemId,
        action: Action,
        rename_to: Option<String>,
        ctx: &egui::Context,
    ) {
        // A name conflict leaves the editor open. The masks or warnings can change
        // before a retry, and the suggested filename alone says nothing about them.
        match action {
            Action::Approve => self.decide(item, action, rename_to, ctx),
            _ => {
                self.confirm = Some(Confirm {
                    item,
                    action,
                    rename_to,
                })
            }
        }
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

    fn approve_ready_dialog(&mut self, ctx: &egui::Context, tr: &Translator) {
        if !self.confirm_approve_ready {
            return;
        }
        let ready = self.review.ready_count();
        if ready == 0 {
            self.confirm_approve_ready = false;
            return;
        }
        let title = tr.get("review-approve-ready-title");
        let body = tr.with(
            "review-approve-ready-body",
            &[("count", FluentValue::from(ready))],
        );
        match style::confirm_modal(
            ctx,
            "review-approve-ready",
            &title,
            &body,
            &tr.get("review-approve-ready-confirm"),
            &tr.get("confirm-cancel"),
            false,
        ) {
            Some(true) => {
                self.confirm_approve_ready = false;
                self.review.approve_ready();
            }
            Some(false) => self.confirm_approve_ready = false,
            None => {}
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, tr: &Translator) {
        let Some(confirm) = self.confirm.take() else {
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
            Some(true) => self.decide(confirm.item, confirm.action, confirm.rename_to, ctx),
            Some(false) => {}
            None => self.confirm = Some(confirm),
        }
    }
}

/// Consumes the presses of a key, true only for one that is not a repeat: `consume_key` counts
/// repeats, so a held key would go on to approve or skip the items that open after this one.
fn consume_first_press(
    input: &mut egui::InputState,
    modifiers: egui::Modifiers,
    wanted: egui::Key,
) -> bool {
    let mut first = false;
    input.events.retain(|event| match event {
        egui::Event::Key {
            key,
            pressed: true,
            repeat,
            modifiers: held,
            ..
        } if *key == wanted && held.matches_logically(modifiers) => {
            first |= !repeat;
            false
        }
        _ => true,
    });
    first
}

pub(crate) enum Go {
    Queue,
    Step(isize),
    /// Decide again under a free name the engine suggested.
    Rename(String),
}

fn file_name(item: &SessionItem) -> String {
    item.input
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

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

pub(crate) fn preview_badge(painter: &egui::Painter, rect: egui::Rect, tr: &Translator) {
    let label = painter.layout_no_wrap(
        tr.get("editor-preview"),
        style::medium(13.),
        egui::Color32::WHITE,
    );
    let tag = egui::Rect::from_min_size(
        rect.min + egui::vec2(12., 12.),
        label.size() + egui::vec2(42., 10.),
    );
    painter.rect_filled(tag, 7, egui::Color32::from_black_alpha(200));
    let icon = egui::Rect::from_center_size(
        egui::pos2(tag.left() + 18., tag.center().y),
        egui::Vec2::splat(17.),
    );
    style::icon::eye(painter, icon, egui::Color32::WHITE);
    painter.galley(tag.min + egui::vec2(32., 5.), label, egui::Color32::WHITE);
}

fn saved_label(review: &Review, item: ItemId) -> &'static str {
    match review.last_action(item) {
        Some(Action::ExportWithoutAnonymization) => "state-plain",
        Some(Action::ExportWithWarnings) => "state-warnings",
        _ => "state-published",
    }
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
        None => tr.get(saved_label(review, item)),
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
                node.set_label(title.as_str());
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
