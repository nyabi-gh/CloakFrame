use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use cloakframe_core::item::{ItemId, ItemState, PublishBasis};
use cloakframe_engine::events::Progress;
use cloakframe_engine::run::Note;
use cloakframe_engine::scan::MediaKind;
use cloakframe_engine::session::SessionId;
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::a11y;
use crate::clock;
use crate::i18n::Translator;
use crate::progress::Left;
use crate::run::{self, Board, Failure, Logged};
use crate::shell;
use crate::style::{self, Palette};
use crate::summary;
use crate::wording;

use super::{AppState, Command, Quit, result_preview::SavedPreview};

impl AppState {
    pub(super) fn take_run_messages(&mut self) {
        let (Some(running), Some(board)) = (&self.running, &mut self.board) else {
            return;
        };
        while !board.is_over() {
            match running.try_recv() {
                Ok(message) => board.take(message),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    board.take(run::Message::worker_disconnected());
                }
            }
        }
        if board.is_over() {
            self.running = None;
            self.sessions_read = false;
        }
    }

    /// Waits until the run in progress has named its items, for tests that act on one.
    pub fn wait_for_run_items(&mut self) {
        let (Some(running), Some(board)) = (&self.running, &mut self.board) else {
            return;
        };
        while board.items.is_empty() && !board.is_over() {
            match running.wait() {
                Some(message) => board.take(message),
                None => board.take(run::Message::worker_disconnected()),
            }
        }
    }

    /// Waits for the run in progress to end, for tests.
    pub fn wait_for_run(&mut self) {
        let (Some(running), Some(board)) = (&self.running, &mut self.board) else {
            return;
        };
        while !board.is_over() {
            match running.wait() {
                Some(message) => board.take(message),
                None => board.take(run::Message::worker_disconnected()),
            }
        }
        self.running = None;
        self.sessions_read = false;
    }

    pub(super) fn show(&mut self, path: &Path, open: bool) {
        let result = if open {
            shell::open(path)
        } else {
            shell::reveal(path)
        };
        if let Err(e) = result {
            let path = path.display().to_string();
            self.notices.push(self.tr.with(
                "shell-failed",
                &[
                    ("path", FluentValue::from(path)),
                    ("error", FluentValue::from(e.to_string())),
                ],
            ));
        }
    }

    /// The run's items as they are worked on, then what became of each (plan 6, M6 scope ③).
    pub(super) fn run_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.run_header(ui);
        if self.board.is_none() {
            return;
        }
        self.open_thumbnails(&ctx);
        let Self {
            board: Some(board),
            result_filter,
            comparison,
            thumbnails,
            tr,
            ..
        } = self
        else {
            return;
        };
        let mut act = run_summary(ui, board, tr, result_filter);
        let details = egui::Id::unique("run-details");
        // The details' height as the last frame drew them, folded or not.
        let details_height = details.with("height");
        let reserve = ctx
            .data(|d| d.get_temp::<f32>(details_height))
            .unwrap_or(0.0);
        let progress = board
            .progress
            .as_ref()
            .map(|p| p.snapshot())
            .unwrap_or_default();
        let session = board.finished.as_ref().and_then(|f| f.session.clone());
        let height = (ui.available_height() - reserve).max(ROW_HEIGHT);
        egui::ScrollArea::vertical()
            .id_salt(("run-items", board.started, *result_filter))
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                a11y::list(ui, &tr.get("run-list"), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (item, input) in &board.items {
                        if !result_filter.includes(board.states.get(item).copied()) {
                            continue;
                        }
                        let row = RunRow::of(board, *item, input, &progress, tr);
                        let next = egui::Rect::from_min_size(
                            ui.cursor().min,
                            egui::vec2(ui.available_width(), ROW_HEIGHT),
                        );
                        let thumbnail = if ui.is_rect_visible(next) {
                            let path = board.saved_path(*item).unwrap_or(input);
                            let kind = MediaKind::of(path).unwrap_or(MediaKind::Image);
                            thumbnails
                                .as_mut()
                                .and_then(|t| t.get(path, kind).flatten())
                        } else {
                            None
                        };
                        let chosen = ui.scope(|ui| {
                            a11y::mark_item(ui, &row.described);
                            run_row(ui, &row, thumbnail)
                        });
                        match chosen.inner {
                            None => {}
                            Some((RowAct::Cancel, _)) => act = Act::CancelItem(*item),
                            Some((RowAct::Show(path, open), _)) => act = Act::Show(path, open),
                            Some((RowAct::Compare, from)) => {
                                if let Some(saved) = board.outcome(*item) {
                                    act = Act::Compare(SavedPreview {
                                        original: input.clone(),
                                        copy: saved.destination.clone(),
                                        status: state_id(saved.state),
                                        from,
                                        from_queue: false,
                                    });
                                }
                            }
                            Some((RowAct::Review, _)) => {
                                if let Some(session) = &session {
                                    act = Act::Review(session.clone(), Some(*item));
                                }
                            }
                        }
                    }
                });
                if let Some(thumbnails) = thumbnails {
                    let room = height - ROW_HEIGHT - ui.spacing().item_spacing.y;
                    super::result_preview::show(ui, board, thumbnails, comparison, tr, room);
                }
            });
        let list_bottom = ui.min_rect().bottom();
        run_details(ui, board, tr, details);
        let needed = ui.min_rect().bottom() - list_bottom;
        if (needed - reserve).abs() >= 0.5 {
            ctx.data_mut(|d| d.insert_temp(details_height, needed));
            ctx.request_discard("run details measured");
        }
        self.run_act(act, &ctx);
    }

    fn run_act(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::None => {}
            Act::CancelRun => {
                if let Some(running) = &self.running {
                    running.cancel();
                }
            }
            Act::CancelItem(item) => {
                if let Some(board) = &mut self.board {
                    board.cancel_item(item);
                }
            }
            Act::NewRun => {
                self.board = None;
                self.result_filter = ResultFilter::All;
                self.comparison = super::result_preview::Comparison::default();
                self.compare_modal = None;
            }
            Act::Models => self.command(Command::Models),
            Act::Show(path, open) => self.show(&path, open),
            Act::Compare(saved) => self.open_comparison(saved, ctx),
            Act::Review(id, item) => self.open_review(id, item, ctx),
        }
    }

    fn run_header(&mut self, ui: &mut egui::Ui) {
        let p = *Palette::of(ui);
        let (title, detail) = self.run_heading();
        let (bar, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 76.), egui::Sense::hover());
        let actions = self.run_actions_width(ui);
        let left = bar.left() + 24.;
        let right = bar.right() - actions - 40.;
        let title_rect = egui::Rect::from_x_y_ranges(left..=right, bar.y_range().shrink(10.));
        super::region(ui, title_rect, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(
                egui::RichText::new(title)
                    .font(style::medium(21.))
                    .color(p.text),
            );
            if let Some(detail) = detail {
                ui.add(
                    egui::Label::new(egui::RichText::new(&detail).size(13.).color(p.secondary))
                        .truncate(),
                )
                .on_hover_text(detail);
            }
        });
        if let Some(fraction) = self.progress_line {
            let rail = egui::Rect::from_x_y_ranges(
                bar.x_range().shrink(24.),
                bar.bottom() - 5.0..=bar.bottom(),
            );
            ui.painter().rect_filled(rail, 3, p.sidebar);
            let progress = rail
                .split_left_right_at_x(rail.left() + rail.width() * fraction.clamp(0., 1.))
                .0;
            ui.painter().rect_filled(progress, 3, p.focus);
        }
        self.run_actions(ui, bar);
    }

    /// The run's title with how far it is, or once it is over, when it ended and where it saved.
    pub(super) fn run_heading(&mut self) -> (String, Option<String>) {
        self.progress_line = None;
        let tr = &self.tr;
        let Some(board) = &mut self.board else {
            return (tr.get("running"), None);
        };
        if board.is_over() {
            let folder = board.output.file_name().map_or_else(
                || board.output.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            let detail = board.ended.map(|at| {
                tr.with(
                    "run-ended",
                    &[
                        (
                            "when",
                            FluentValue::from(clock::when(at, SystemTime::now(), tr)),
                        ),
                        ("folder", FluentValue::from(folder)),
                    ],
                )
            });
            let key = if let Some(finished) = &board.finished {
                if finished.session.is_some() {
                    "result-title-review"
                } else if finished.report.items.iter().any(|o| matches!(o.state, ItemState::Failed | ItemState::NeedsReview)
                    || matches!(o.state, ItemState::Published(basis) if !basis.counts_as_normal_completion())) {
                    "result-title-attention"
                } else if finished.report.items.iter().any(|o| o.state == ItemState::Cancelled) {
                    "result-title-stopped"
                } else {
                    "result-title"
                }
            } else {
                "result-failed"
            };
            return (tr.get(key), detail);
        }
        if board.progress.is_none() {
            return (tr.get("running"), None);
        }
        let (fraction, left) = board.measure(Instant::now());
        self.progress_line = Some(fraction);
        let done_count = board
            .states
            .values()
            .filter(|s| s.is_terminal() || **s == ItemState::NeedsReview)
            .count();
        let total_count = board.items.len();
        let percent = FluentValue::from((fraction * 100.0).floor() as u64);
        let detail = if total_count > 1 {
            format!(
                "{done_count} / {total_count} · {} · {}",
                tr.with("progress-percent", &[("percent", percent)]),
                time_left(tr, left)
            )
        } else {
            format!(
                "{} · {}",
                tr.with("progress-percent", &[("percent", percent)]),
                time_left(tr, left)
            )
        };
        (tr.get("running"), Some(detail))
    }

    fn run_action_buttons(&self) -> Vec<(String, ToolbarButton, Act)> {
        let Some(board) = &self.board else {
            return Vec::new();
        };
        let tr = &self.tr;
        if board.is_over() {
            let has_saved = board
                .items
                .iter()
                .any(|(item, _)| board.saved_path(*item).is_some());
            let mut buttons = Vec::new();
            if has_saved {
                buttons.push((
                    tr.get("run-open-output"),
                    ToolbarButton::Plain,
                    Act::Show(board.output.clone(), true),
                ));
            }
            match board.finished.as_ref().and_then(|f| f.session.clone()) {
                Some(session) => {
                    buttons.push((tr.get("new-task"), ToolbarButton::Plain, Act::NewRun));
                    buttons.push((
                        tr.get("review-all"),
                        ToolbarButton::Primary,
                        Act::Review(session, board.only_reviewable()),
                    ));
                }
                None => buttons.push((tr.get("new-task"), ToolbarButton::Primary, Act::NewRun)),
            }
            buttons
        } else if self.quit == Quit::AfterRun {
            vec![(tr.get("quit-waiting"), ToolbarButton::Text, Act::None)]
        } else {
            vec![(
                tr.get("cancel-all"),
                ToolbarButton::Outlined,
                Act::CancelRun,
            )]
        }
    }

    pub(super) fn run_actions_width(&self, ui: &egui::Ui) -> f32 {
        let buttons = self.run_action_buttons();
        if buttons.is_empty() {
            return 0.0;
        }
        let widths: Vec<f32> = buttons
            .iter()
            .map(|(text, kind, _)| match kind {
                ToolbarButton::Text => style::text_width(ui, text),
                kind => style::button_width(ui, text, *kind == ToolbarButton::Primary),
            })
            .collect();
        let spacing = ui.spacing().item_spacing.x;
        widths.iter().sum::<f32>() + spacing * (widths.len() - 1) as f32
    }

    /// Cancel All while the run works; New Task and Review once it is over.
    pub(super) fn run_actions(&mut self, ui: &mut egui::Ui, bar: egui::Rect) {
        let buttons = self.run_action_buttons();
        if buttons.is_empty() {
            return;
        }
        let width = self.run_actions_width(ui);
        let right = bar.right() - 24.0;
        let mut act = Act::None;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_x_y_ranges(
                    right - width..=right,
                    bar.y_range(),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                for (text, kind, chosen) in buttons {
                    let clicked = match kind {
                        ToolbarButton::Primary => style::primary(ui, &text, true).clicked(),
                        ToolbarButton::Outlined => style::outlined(ui, text).clicked(),
                        ToolbarButton::Plain => style::plain(ui, text).clicked(),
                        ToolbarButton::Text => {
                            ui.label(egui::RichText::new(text).color(Palette::of(ui).secondary));
                            false
                        }
                    };
                    if clicked {
                        act = chosen;
                    }
                }
            },
        );
        let ctx = ui.ctx().clone();
        self.run_act(act, &ctx);
    }
}

/// What a click asked for, done once drawing no longer borrows the state.
enum Act {
    None,
    CancelRun,
    CancelItem(ItemId),
    NewRun,
    Models,
    /// Show in the file manager, or open with `true`.
    Show(PathBuf, bool),
    Compare(SavedPreview),
    /// Open the session for review, at an item if given.
    Review(SessionId, Option<ItemId>),
}

fn time_left(tr: &Translator, left: Option<Duration>) -> String {
    match left.map(Left::of) {
        None => tr.get("progress-left-estimating"),
        Some(Left::UnderAMinute) => tr.get("progress-left-under-minute"),
        Some(Left::Minutes(minutes)) => tr.with(
            "progress-left-minutes",
            &[("minutes", FluentValue::from(minutes))],
        ),
        Some(Left::Hours { hours, minutes }) => tr.with(
            "progress-left-hours",
            &[
                ("hours", FluentValue::from(hours)),
                ("minutes", FluentValue::from(minutes)),
            ],
        ),
    }
}

/// One log line: time since the start, the item's name, and what happened.
pub fn log_line(board: &Board, at: Duration, logged: &Logged, tr: &Translator) -> String {
    let secs = at.as_secs();
    let time = format!("{:02}:{:02}", secs / 60, secs % 60);
    let (item, text) = match logged {
        Logged::State(item, state) => (Some(*item), tr.get(state_id(*state))),
        Logged::Note(note) => (None, wording::run_note(note, |item| board.name(item), tr)),
        Logged::ItemNote(item, note) => (Some(*item), wording::note(note, tr)),
        Logged::Failed(item, failure) => (Some(*item), wording::failure_with_detail(failure, tr)),
    };
    match item {
        Some(item) => format!("{time}  {}  {text}", board.name(item)),
        None => format!("{time}  {text}"),
    }
}

/// The run's log, folded away under the list (plan 6).
const ROW_HEIGHT: f32 = 66.0;
/// The engine updates a run's progress without a message that would draw the window again.
pub(super) const PROGRESS_REDRAW: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq)]
enum ToolbarButton {
    Primary,
    Outlined,
    Plain,
    Text,
}

#[derive(Clone)]
enum RowAct {
    Cancel,
    Review,
    /// Show in the file manager, or open with `true`.
    Show(PathBuf, bool),
    Compare,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Look {
    Waiting,
    Working,
    NeedsReview,
    Saved,
    Failed,
    Stopped,
}

struct RowButton {
    label: String,
    act: RowAct,
    icon: bool,
    plain: bool,
}

/// One item of the run as its row shows it.
pub(super) struct RunRow {
    id: u64,
    name: String,
    pub(super) state: String,
    pub(super) look: Look,
    pub(super) progress: Option<f32>,
    /// A few words beside the state; `full` has everything, for the pointer and screen readers.
    short: Option<String>,
    full: Vec<String>,
    described: String,
    buttons: Vec<RowButton>,
}

impl RunRow {
    pub(super) fn of(
        board: &Board,
        item: ItemId,
        input: &Path,
        progress: &BTreeMap<ItemId, Progress>,
        tr: &Translator,
    ) -> Self {
        let state = board
            .states
            .get(&item)
            .copied()
            .unwrap_or(ItemState::Queued);
        let cancelling = board.cancelling.contains(&item);
        let outcome = board.outcome(item);
        let working = !state.is_terminal() && state != ItemState::NeedsReview && !board.is_over();
        // The engine has no state for an item it is analyzing: it stays queued until analyzed.
        let analyzing = state == ItemState::Queued
            && working
            && progress.get(&item).is_some_and(|p| p.done > 0);
        let look = match state {
            ItemState::Queued if !board.is_over() && !analyzing => Look::Waiting,
            ItemState::NeedsReview => Look::NeedsReview,
            ItemState::Published(basis) if !basis.counts_as_normal_completion() => {
                Look::NeedsReview
            }
            ItemState::Published(_) => Look::Saved,
            ItemState::Failed => Look::Failed,
            ItemState::Cancelled => Look::Stopped,
            _ if working => Look::Working,
            _ => Look::Stopped,
        };
        let mut problems = Vec::new();
        let mut full = Vec::new();
        let mut short = None;
        if let Some(o) = outcome {
            if let Some(failure) = &o.failure {
                short = Some(wording::failure(failure, tr));
                full.push(wording::failure_with_detail(failure, tr));
            }
            if o.state == ItemState::NeedsReview {
                let video = o.analysis.video.as_ref().map(|v| (v.frames, v.seconds));
                problems = o
                    .analysis
                    .evidence
                    .iter()
                    .filter(|e| !e.is_resolved())
                    .map(|e| summary::problem(e, video, tr))
                    .collect();
            }
            // Manual edits may include exclusions and drawn regions. A raw detection
            // count is only a mask count when the engine ran without review.
            let detail = match o.state {
                ItemState::NeedsReview if problems.is_empty() => {
                    Some(wording::detected(&o.analysis, tr))
                }
                ItemState::Published(PublishBasis::AutomaticUnreviewed) => {
                    Some(wording::masked(&o.analysis, tr))
                }
                ItemState::Published(PublishBasis::Reviewed) => Some(tr.get("state-reviewed")),
                _ => None,
            };
            // The count says what these notes would.
            let notes: Vec<String> = o
                .notes
                .iter()
                .filter(|n| {
                    detail.is_none() || !matches!(n, Note::Tracked { .. } | Note::NothingDetected)
                })
                .map(|n| wording::note(n, tr))
                .collect();
            if let Some(detail) = detail {
                short = short.or_else(|| Some(detail.clone()));
                full.push(detail);
            }
            short = short
                .or_else(|| problems.first().cloned())
                .or_else(|| notes.first().cloned());
            full.extend(problems);
            full.extend(notes);
        }
        let mut buttons = Vec::new();
        if working && !cancelling {
            buttons.push(RowButton {
                label: tr.get("cancel-item"),
                act: RowAct::Cancel,
                icon: true,
                plain: true,
            });
        }
        if let Some(o) = outcome {
            match o.state {
                ItemState::Published(_) => {
                    if board.items.len() > 1 {
                        buttons.push(RowButton {
                            label: tr.get("item-compare"),
                            act: RowAct::Compare,
                            icon: false,
                            plain: true,
                        });
                    }
                    buttons.push(RowButton {
                        label: tr.get("item-reveal"),
                        act: RowAct::Show(o.destination.clone(), false),
                        icon: false,
                        plain: true,
                    });
                    buttons.push(RowButton {
                        label: tr.get("item-open"),
                        act: RowAct::Show(o.destination.clone(), true),
                        icon: false,
                        plain: true,
                    });
                }
                ItemState::NeedsReview if board.can_review(item) => buttons.push(RowButton {
                    label: tr.get("item-review"),
                    act: RowAct::Review,
                    icon: false,
                    plain: false,
                }),
                ItemState::Failed => buttons.push(RowButton {
                    label: tr.get("item-reveal-source"),
                    act: RowAct::Show(input.to_path_buf(), false),
                    icon: false,
                    plain: true,
                }),
                _ => {}
            }
        }
        let shown = board.saved_path(item).unwrap_or(input);
        if shown.file_name() != input.file_name()
            && let Some(original) = input.file_name()
        {
            full.push(format!(
                "{} {}",
                tr.get("result-original"),
                original.to_string_lossy()
            ));
        }
        let name = shown
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let state_text = tr.get(if cancelling {
            "state-cancelling"
        } else if analyzing {
            "state-analyzing"
        } else {
            state_id(state)
        });
        let described = [name.as_str(), state_text.as_str()]
            .into_iter()
            .chain(full.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(&tr.get("list-separator"));
        Self {
            id: item.0,
            name,
            state: state_text,
            described,
            look,
            progress: working
                .then(|| progress.get(&item).filter(|p| p.total > 0))
                .flatten()
                .map(|p| p.done as f32 / p.total as f32),
            short,
            full,
            buttons,
        }
    }
}

/// A row of the run: thumbnail, name, state, a few words or the progress, and its buttons.
fn run_row(
    ui: &mut egui::Ui,
    row: &RunRow,
    thumbnail: Option<&egui::TextureHandle>,
) -> Option<(RowAct, egui::Id)> {
    let p = *Palette::of(ui);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, ROW_HEIGHT), egui::Sense::hover());
    let response = ui.interact(
        rect,
        ui.make_persistent_id(("run-item", row.id)),
        egui::Sense::hover(),
    );
    if row.progress.is_some() || ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, 0.0, p.empty);
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0, p.faint_line),
    );

    let spacing = 4.0;
    let widths: Vec<f32> = row
        .buttons
        .iter()
        .map(|b| {
            if b.icon {
                style::SMALL_BUTTON_HEIGHT
            } else {
                style::small_width(ui, &b.label)
            }
        })
        .collect();
    let total = widths.iter().sum::<f32>() + spacing * widths.len().saturating_sub(1) as f32;
    let inner = rect.shrink2(egui::vec2(24., 0.));
    let (thumb, content) = inner.split_left_right_at_x(inner.left() + 60.);
    let (info, buttons) = content.split_left_right_at_x(content.right() - total.max(190.));
    let info = info.shrink2(egui::vec2(14., 0.));
    let (name, state, detail) = if info.width() >= 540. {
        let (name, rest) = info.split_left_right_at_x(info.left() + (info.width() - 180.) * 0.46);
        let (state, detail) = rest.split_left_right_at_x(rest.left() + 180.);
        (name.shrink2(egui::vec2(3., 0.)), state, detail)
    } else {
        let (name, detail) = info.split_top_bottom_at_y(info.center().y);
        let (name, state) =
            name.split_left_right_at_x(name.right() - (info.width() * 0.5).min(180.));
        let name = name.translate(egui::vec2(0., 5.));
        let state = state.translate(egui::vec2(0., 5.));
        (name, state, detail.translate(egui::vec2(0., -5.)))
    };
    let picture = egui::Rect::from_center_size(thumb.center(), egui::vec2(60.0, 45.0));
    match thumbnail {
        Some(texture) => {
            style::thumbnail(ui, texture, picture);
        }
        None => {
            ui.painter().rect_filled(picture, 6, p.separator);
        }
    }
    let font = style::medium(14.);
    paint_line(ui, &row.name, font, p.text, name);

    let color = match row.look {
        Look::Waiting | Look::Stopped => p.secondary,
        Look::Working => p.accent,
        Look::NeedsReview => p.needs_review,
        Look::Saved => p.saved,
        Look::Failed => p.failed,
    };
    let mark = egui::Rect::from_center_size(
        egui::pos2(state.left() + 3.5, state.center().y),
        egui::vec2(7.0, 7.0),
    );
    if row.look == Look::Waiting || row.look == Look::Stopped {
        ui.painter()
            .circle_stroke(mark.center(), 2.75, egui::Stroke::new(1.5, color));
    } else {
        ui.painter().circle_filled(mark.center(), 3.5, color);
    }
    paint_line(
        ui,
        &row.state,
        style::medium(13.0),
        color,
        egui::Rect::from_x_y_ranges(state.left() + 14.0..=state.right(), state.y_range()),
    );

    if let Some(fraction) = row.progress {
        let rail = egui::Rect::from_x_y_ranges(
            detail.left()..=detail.right() - 38.0,
            detail.center().y - 1.5..=detail.center().y + 1.5,
        );
        ui.painter().rect_filled(rail, 2, p.separator);
        let done = egui::Rect::from_x_y_ranges(
            rail.left()..=rail.left() + rail.width() * fraction.clamp(0.0, 1.0),
            rail.y_range(),
        );
        ui.painter().rect_filled(done, 2, p.focus);
        ui.painter().text(
            egui::pos2(detail.right(), detail.center().y),
            egui::Align2::RIGHT_CENTER,
            format!("{}%", (fraction * 100.0).floor()),
            egui::FontId::proportional(12.0),
            p.secondary,
        );
    } else if let Some(short) = &row.short {
        paint_line(
            ui,
            short,
            egui::FontId::proportional(13.0),
            p.secondary,
            detail,
        );
    }

    let mut chosen = None;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_x_y_ranges(
                (buttons.right() - total).max(buttons.left())..=buttons.right(),
                rect.y_range(),
            ))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            for (i, button) in row.buttons.iter().enumerate() {
                let response = ui.push_id(i, |ui| {
                    if button.icon {
                        style::icon_button(ui, &button.label, style::icon::close)
                    } else {
                        style::small(ui, &button.label, button.plain)
                    }
                });
                if response.inner.clicked() {
                    chosen = Some((button.act.clone(), response.inner.id));
                }
            }
        },
    );
    let name_overflow = style::text_width(ui, &row.name) > name.width();
    if !row.full.is_empty()
        || name_overflow
        || style::text_width(ui, &row.state) + 14. > state.width()
    {
        let mut tip = Vec::new();
        if name_overflow {
            tip.push(row.name.clone());
        }
        tip.push(row.state.clone());
        tip.extend(row.full.iter().cloned());
        response.on_hover_text(tip.join("\n"));
    }
    chosen
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ResultFilter {
    #[default]
    All,
    Pending,
    Saved,
    Flagged,
    Failed,
    Cancelled,
}

impl ResultFilter {
    fn includes(self, state: Option<ItemState>) -> bool {
        match self {
            Self::All => true,
            Self::Pending => state == Some(ItemState::NeedsReview),
            Self::Saved => {
                matches!(state, Some(ItemState::Published(basis)) if basis.counts_as_normal_completion())
            }
            Self::Flagged => {
                matches!(state, Some(ItemState::Published(basis)) if !basis.counts_as_normal_completion())
            }
            Self::Failed => state == Some(ItemState::Failed),
            Self::Cancelled => state == Some(ItemState::Cancelled),
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, summary: &summary::Summary, tr: &Translator) {
        let counts = [
            (Self::Pending, summary.review, "result-pending"),
            (Self::Saved, summary.saved, "result-saved"),
            (
                Self::Flagged,
                summary.with_warnings + summary.without_masking,
                "result-flagged",
            ),
            (Self::Failed, summary.failed, "result-failed"),
            (Self::Cancelled, summary.cancelled, "result-cancelled"),
        ];
        let total = counts.iter().map(|(_, count, _)| count).sum::<usize>();
        let choices: Vec<_> = std::iter::once((Self::All, total, "result-all"))
            .chain(counts)
            .filter(|(_, count, _)| *count > 0)
            .map(|(filter, count, key)| (filter, format!("{}  {count}", tr.get(key))))
            .collect();
        if choices.len() <= 2 || !choices.iter().any(|(filter, _)| self == filter) {
            *self = Self::All;
        }
        if choices.len() > 2 {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                for (choice, label) in choices {
                    let p = Palette::of(ui);
                    let selected = *self == choice;
                    let text = egui::RichText::new(&label)
                        .font(style::medium(13.))
                        .color(if selected { p.accent } else { p.secondary });
                    let button = ui
                        .add(
                            egui::Button::selectable(selected, text)
                                .min_size(egui::vec2(0., 30.))
                                .corner_radius(style::BUTTON_RADIUS),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    style::focus_ring(ui, &button);
                    if button.clicked() {
                        *self = choice;
                    }
                }
            });
        }
    }
}

fn run_summary(
    ui: &mut egui::Ui,
    board: &Board,
    tr: &Translator,
    filter: &mut ResultFilter,
) -> Act {
    if !board.is_over() && board.notes.is_empty() {
        return Act::None;
    }
    let p = *Palette::of(ui);
    let mut act = Act::None;
    let summary = board.finished.as_ref().map(|finished| {
        summary::summarize(finished.report.items.iter().map(|o| summary::Item {
            state: o.state,
            evidence: &o.analysis.evidence,
            video: o.analysis.video.as_ref().map(|v| (v.frames, v.seconds)),
        }))
    });
    let shown = egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: 24,
            right: 24,
            top: 4,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.;
            // Long lists of unreadable inputs should still leave room for the result rows.
            let limit = (ui.available_height() * 0.30).clamp(84., 170.);
            egui::ScrollArea::vertical()
                .id_salt(("run-summary", board.started))
                .max_height(limit)
                .min_scrolled_height(32.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    if let (Some(finished), Some(summary)) = (&board.finished, &summary) {
                        ui.label(
                            egui::RichText::new(summary::sentence(summary, tr))
                                .font(style::medium(16.))
                                .color(p.text),
                        );
                        if summary.with_warnings + summary.without_masking > 0 {
                            ui.colored_label(p.needs_review, tr.get("result-unprotected"));
                        }
                        let media = finished
                            .report
                            .items
                            .iter()
                            .filter(|o| {
                                matches!(o.state, ItemState::Published(_) | ItemState::NeedsReview)
                            })
                            .map(|o| {
                                if o.analysis.video.is_some() {
                                    MediaKind::Video
                                } else {
                                    MediaKind::Image
                                }
                            });
                        if let Some(text) = wording::retention(board.advanced, media, tr) {
                            ui.label(egui::RichText::new(text).size(13.).color(p.needs_review));
                        }
                        if finished.session.is_some() {
                            ui.label(
                                egui::RichText::new(tr.get("run-session-kept")).color(p.secondary),
                            );
                        } else if summary.review > 0 {
                            ui.colored_label(p.needs_review, tr.get("result-not-kept"));
                        }
                    } else if let Some(failure) = &board.failure {
                        ui.colored_label(p.failed, run_failure(failure, tr));
                        if matches!(failure, Failure::MissingModel(_))
                            && style::outlined(ui, tr.get("models-open")).clicked()
                        {
                            act = Act::Models;
                        }
                    }
                    for note in board
                        .notes
                        .iter()
                        .chain(board.finished.iter().flat_map(|f| &f.problems))
                    {
                        ui.label(
                            egui::RichText::new(wording::run_note(
                                note,
                                |item| board.name(item),
                                tr,
                            ))
                            .size(13.)
                            .color(p.secondary),
                        );
                    }
                });
            if let Some(summary) = &summary {
                filter.show(ui, summary, tr);
            }
        });
    let rect = shown.response.rect;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1., p.separator),
    );
    act
}

fn run_failure(failure: &Failure, tr: &Translator) -> String {
    match failure {
        Failure::NoRuntime => tr.get("start-needs-runtime"),
        Failure::MissingModel(name) => {
            tr.with("model-missing", &[("name", FluentValue::from(*name))])
        }
        Failure::NoDataFolder => tr.get("run-failed-no-data-folder"),
        Failure::Other(e) => tr.with("run-failed", &[("error", FluentValue::from(e.as_str()))]),
    }
}

/// The run's log, folded under its list.
fn run_details(ui: &mut egui::Ui, board: &Board, tr: &Translator, id: egui::Id) {
    let p = *Palette::of(ui);
    let top = ui.cursor().top();
    ui.painter().hline(
        ui.max_rect().x_range(),
        top + 0.5,
        egui::Stroke::new(1.0, p.separator),
    );
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(24, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                false,
            );
            let title = tr.get("log-title");
            let open = state.is_open();
            let header = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (icon_rect, icon_resp) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::click());
                    let draw = if open {
                        style::icon::chevron_down
                    } else {
                        style::icon::next
                    };
                    draw(ui.painter(), icon_rect, p.secondary);
                    let button = ui.add(
                        egui::Button::new(egui::RichText::new(&title).color(p.secondary))
                            .frame(false),
                    );
                    style::focus_ring(ui, &button);
                    icon_resp
                        .union(button)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                })
                .inner;
            if header.clicked() {
                state.toggle(ui);
                state.store(ui.ctx());
            }
            state.show_body_unindented(ui, |ui| {
                let lines: Vec<String> = board
                    .log
                    .iter()
                    .map(|(at, logged)| log_line(board, *at, logged, tr))
                    .collect();
                if style::small(ui, &tr.get("log-copy"), false).clicked() {
                    ui.ctx().copy_text(lines.join("\n"));
                }
                egui::ScrollArea::vertical()
                    .id_salt("log-lines")
                    .max_height((ui.ctx().content_rect().height() * 0.18).clamp(80., 200.))
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        a11y::list(ui, &title, |ui| {
                            for line in &lines {
                                ui.label(egui::RichText::new(line).monospace().color(p.body));
                            }
                        });
                    });
            });
        });
}

/// `text` on one line in `rect`, cut short with an ellipsis if it does not fit.
fn paint_line(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    rect: egui::Rect,
) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    let at = egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
}

fn state_id(state: ItemState) -> &'static str {
    match state {
        ItemState::Queued => "state-queued",
        ItemState::Analyzed | ItemState::ReadyForRender(_) => "state-analyzed",
        ItemState::NeedsReview => "state-needs-review",
        ItemState::Rendering(_) => "state-rendering",
        ItemState::Verified(_) => "state-verified",
        ItemState::Published(PublishBasis::ExportedWithoutAnonymization) => "state-plain",
        ItemState::Published(PublishBasis::ExportedWithWarnings) => "state-warnings",
        ItemState::Published(_) => "state-published",
        ItemState::Failed => "state-failed",
        ItemState::Cancelled => "state-cancelled",
    }
}
