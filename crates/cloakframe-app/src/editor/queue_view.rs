use cloakframe_core::item::ItemId;
use cloakframe_engine::scan::MediaKind;
use cloakframe_engine::session::{SessionItem, StoredMedia};
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::a11y;
use crate::draft::Draft;
use crate::i18n::Translator;
use crate::queue::{self, Group};
use crate::review::{Review, Status};
use crate::style::{self, Palette};
use crate::thumbnails::{Thumbnails, VideoTools};
use crate::wording;

use super::{ReviewScreen, ScreenAct, folder_name, row, saved_label, to_review};

const TILE_MIN_WIDTH: f32 = 175.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum QueueFilter {
    #[default]
    All,
    Problems,
    Ready,
    Saved,
}

impl ReviewScreen {
    pub(super) fn queue_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        bar: egui::Rect,
        tr: &Translator,
    ) -> Option<ScreenAct> {
        let p = *Palette::of(ui);
        let review = &self.review;
        let left = review.order.iter().filter(|i| to_review(review, i)).count();
        let total = review.order.len();
        let saved = total - review.session.items.len();
        let complete = review.is_done();
        let next = review
            .order
            .iter()
            .find(|i| review.is_open(i.item))
            .map(|i| i.item);
        let ready_count = review.ready_count();
        let approve_ready = (!complete && ready_count >= 2).then(|| tr.get("review-approve-ready"));
        let discard = (!complete && !review.is_rendering()).then(|| tr.get("review-discard"));
        let primary = tr.get(if complete { "done" } else { "review-continue" });
        let spacing = ui.spacing().item_spacing.x;
        let width = style::button_width(ui, &primary, true)
            + 25.
            + approve_ready
                .as_ref()
                .map_or(0., |s| style::button_width(ui, s, false) + spacing)
            + discard
                .as_ref()
                .map_or(0., |s| style::button_width(ui, s, false) + spacing);
        let inner = bar.shrink2(egui::vec2(24., 0.));
        // An open drawer can leave less than a line for the counts and output folder.
        let (title, actions, layout) = if inner.width() - width < 250. {
            let (title, mut actions) = inner.split_top_bottom_at_y(inner.top() + 35.);
            actions.set_left(inner.right() - width);
            actions.set_bottom(inner.bottom() - 6.);
            (
                title,
                actions,
                egui::Layout::left_to_right(egui::Align::Center),
            )
        } else {
            let (mut title, actions) = inner.split_left_right_at_x(inner.right() - width);
            title.set_right(title.right() - 10.);
            (
                title.shrink2(egui::vec2(0., 12.)),
                actions,
                egui::Layout::top_down(egui::Align::Min),
            )
        };
        let mut labels = ui.new_child(egui::UiBuilder::new().max_rect(title).layout(layout));
        labels.set_clip_rect(title.intersect(ui.clip_rect()));
        labels.spacing_mut().item_spacing.y = 3.;
        let heading = tr.with("review-left", &[("count", FluentValue::from(left))]);
        let detail = tr.with(
            "review-counts",
            &[
                ("saved", FluentValue::from(saved)),
                ("total", FluentValue::from(total)),
            ],
        );
        labels
            .add(
                egui::Label::new(
                    egui::RichText::new(&heading)
                        .font(style::medium(20.))
                        .color(p.text),
                )
                .truncate(),
            )
            .on_hover_text(heading);
        let output = folder_name(&review.session.output);
        labels
            .add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "{detail}   ·   {}  {output}",
                        tr.get("output-folder")
                    ))
                    .size(13.)
                    .color(p.secondary),
                )
                .truncate(),
            )
            .on_hover_text(review.session.output.display().to_string());
        let rail =
            egui::Rect::from_x_y_ranges(inner.x_range(), inner.bottom() - 4.0..=inner.bottom());
        ui.painter().rect_filled(rail, 2., p.sidebar);
        if saved > 0 {
            let done = rail
                .split_left_right_at_x(rail.left() + rail.width() * saved as f32 / total as f32)
                .0;
            ui.painter().rect_filled(done, 2., p.saved);
        }

        let mut act = None;
        let mut ask_approve_ready = false;
        row(ui, actions, |ui| {
            if let Some(text) = discard
                && style::plain(ui, text).clicked()
            {
                act = Some(ScreenAct::Discard);
            }
            if let Some(text) = approve_ready
                && style::outlined(ui, text).clicked()
            {
                ask_approve_ready = true;
            }
            let icon = if complete {
                style::icon::check
            } else {
                style::icon::forward
            };
            if style::action(
                ui,
                &primary,
                complete || next.is_some(),
                egui::vec2(0., 38.),
                Some(icon),
                true,
            )
            .clicked()
            {
                if let Some(item) = next {
                    self.open_item(item, ui.ctx());
                } else if complete {
                    act = Some(ScreenAct::Done);
                }
            }
        });
        if ask_approve_ready {
            self.confirm_approve_ready = true;
        }
        act
    }

    pub(super) fn queue_ui(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Translator,
        video: Option<VideoTools>,
    ) -> Option<ScreenAct> {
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
        let filter = &mut self.queue_filter;
        let mut open = None;
        egui::ScrollArea::vertical()
            .id_salt("review-queue")
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(24, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if !review.is_done() {
                            ui.label(
                                egui::RichText::new(tr.get("review-info"))
                                    .size(13.)
                                    .color(p.secondary),
                            );
                        }
                        if review.options_guessed {
                            note(ui, &tr.get("review-options-guessed"));
                        }
                        let media = review.order.iter().map(|item| match item.media {
                            StoredMedia::Photo { .. } => MediaKind::Image,
                            StoredMedia::Video { .. } => MediaKind::Video,
                        });
                        if let Some(text) = wording::retention(review.options.advanced, media, tr) {
                            note(ui, &text);
                        }
                        let flagged = review.status.iter().any(|(&id, status)| {
                            matches!(status, Status::Saved(_))
                                && saved_label(review, id) != "state-published"
                        });
                        if flagged {
                            note(ui, &tr.get("result-unprotected"));
                        }
                        for problem in &review.problems {
                            note(ui, &wording::run_note(problem, |_| String::new(), tr));
                        }
                        let (waiting_all, kept_all): (Vec<&SessionItem>, Vec<&SessionItem>) =
                            review.order.iter().partition(|i| to_review(review, i));
                        let ready = |item: &&SessionItem| review.is_ready(item);
                        let saved = |item: &&SessionItem| {
                            matches!(review.status(item.item), Status::Saved(_))
                        };
                        let ready_count = waiting_all.iter().copied().filter(ready).count();
                        let problems_count = waiting_all.len() - ready_count;
                        let saved_count = kept_all.iter().copied().filter(saved).count();
                        let filter_choices: Vec<_> = [
                            (QueueFilter::All, review.order.len(), "result-all"),
                            (
                                QueueFilter::Problems,
                                problems_count,
                                "review-filter-problems",
                            ),
                            (QueueFilter::Ready, ready_count, "review-filter-ready"),
                            (QueueFilter::Saved, saved_count, "result-saved"),
                        ]
                        .into_iter()
                        .filter(|(_, count, _)| *count > 0)
                        .collect();
                        if filter_choices.len() <= 2
                            || !filter_choices.iter().any(|(choice, _, _)| choice == filter)
                        {
                            *filter = QueueFilter::All;
                        }
                        if filter_choices.len() > 2 {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.;
                                for (choice, count, key) in filter_choices {
                                    let selected = *filter == choice;
                                    let label = format!("{}  {count}", tr.get(key));
                                    let text = egui::RichText::new(&label)
                                        .font(style::medium(13.))
                                        .color(if selected { p.accent } else { p.secondary });
                                    let button = ui
                                        .add(
                                            egui::Button::selectable(selected, text)
                                                .min_size(egui::vec2(0., 28.))
                                                .corner_radius(style::BUTTON_RADIUS),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    style::focus_ring(ui, &button);
                                    if button.clicked() {
                                        *filter = choice;
                                    }
                                }
                            });
                        }
                        ui.add_space(10.0);
                        let waiting: Vec<&SessionItem> = match *filter {
                            QueueFilter::All => waiting_all,
                            QueueFilter::Problems => {
                                waiting_all.into_iter().filter(|i| !ready(i)).collect()
                            }
                            QueueFilter::Ready => waiting_all.into_iter().filter(ready).collect(),
                            QueueFilter::Saved => Vec::new(),
                        };
                        let kept: Vec<&SessionItem> = match *filter {
                            QueueFilter::All => kept_all,
                            QueueFilter::Saved => kept_all.into_iter().filter(saved).collect(),
                            QueueFilter::Problems | QueueFilter::Ready => Vec::new(),
                        };
                        let title = tr.get("review-queue");
                        if waiting.is_empty() {
                            if review.is_done() {
                                ui.colored_label(
                                    if flagged { p.body } else { p.saved },
                                    tr.get("review-done"),
                                );
                            } else if *filter == QueueFilter::All && review.is_rendering() {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(tr.get("review-in-progress"));
                                });
                            }
                        } else {
                            style::group_title(ui, &title);
                            ui.add_space(6.0);
                            let tiles = Tiles {
                                list: &title,
                                review,
                                tr,
                            };
                            tiles.show(ui, &waiting, thumbnails, &mut open);
                        }
                        if !kept.is_empty() {
                            ui.add_space(18.0);
                            let title =
                                tr.get(if *filter == QueueFilter::All && review.is_rendering() {
                                    "review-saving"
                                } else {
                                    "review-kept"
                                });
                            style::group_title(ui, &title);
                            ui.add_space(6.0);
                            let tiles = Tiles {
                                list: &title,
                                review,
                                tr,
                            };
                            tiles.show(ui, &kept, thumbnails, &mut open);
                        }
                    });
            });
        let (item, from) = open?;
        // Completed videos no longer have tracking records. Reapplying the current
        // style to the original would also misrepresent earlier or unmasked exports.
        if let Status::Saved(copy) = review.status(item) {
            let original = review.order.iter().find(|i| i.item == item)?.input.clone();
            return Some(ScreenAct::Inspect {
                original,
                copy: copy.clone(),
                status: saved_label(review, item),
                from,
            });
        }
        self.open_item(item, &ctx);
        None
    }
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
}

impl Tiles<'_> {
    fn show(
        &self,
        ui: &mut egui::Ui,
        items: &[&SessionItem],
        thumbnails: &mut Option<Thumbnails>,
        open: &mut Option<(ItemId, egui::Id)>,
    ) {
        let p = *Palette::of(ui);
        let (gap_x, gap_y) = (14.0, 18.0);
        let width = ui.available_width();
        let columns = ((width + gap_x) / (TILE_MIN_WIDTH + gap_x))
            .floor()
            .max(1.0);
        let cell = (width - gap_x * (columns - 1.0)) / columns;
        let picture_height = cell * 3.0 / 4.0;
        let cell_height = picture_height + 52.0;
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
                let status = self.review.status(item.item);
                let path = match status {
                    Status::Saved(destination) => destination,
                    _ => &item.input,
                };
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let state = badge(self.review, item, self.tr);
                let enabled = !matches!(status, Status::Rendering);
                let response = ui
                    .interact(
                        rect,
                        ui.make_persistent_id(("review-item", item.item.0)),
                        if enabled {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
                    )
                    .on_hover_text(format!("{name}\n{state}"));
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        enabled,
                        format!("{name}, {state}"),
                    )
                });
                if enabled && response.clicked() {
                    *open = Some((item.item, response.id));
                }
                if enabled && response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let picture = egui::Rect::from_min_size(rect.min, egui::vec2(cell, picture_height));
                let kind = match item.media {
                    StoredMedia::Photo { .. } => MediaKind::Image,
                    StoredMedia::Video { .. } => MediaKind::Video,
                };
                match thumbnails
                    .as_mut()
                    .and_then(|t| t.get(path, kind).flatten())
                {
                    Some(texture) => {
                        style::thumbnail(ui, texture, picture);
                    }
                    None => {
                        ui.painter()
                            .rect_filled(picture, style::THUMBNAIL_RADIUS, p.separator);
                    }
                }
                let ring = if response.has_focus() {
                    Some(egui::Stroke::new(2.0, p.focus))
                } else if response.hovered() {
                    Some(egui::Stroke::new(1.5, p.accent))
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
                let icon = egui::Rect::from_min_size(
                    picture.left_bottom() + egui::vec2(0., 9.),
                    egui::Vec2::splat(15.),
                );
                let draw = if kind == MediaKind::Video {
                    style::icon::video
                } else {
                    style::icon::drop_media
                };
                draw(painter, icon, p.secondary);
                style::text_line(
                    ui,
                    &name,
                    picture.left_bottom() + egui::vec2(21., 6.),
                    cell - 21.,
                    style::medium(13.),
                    p.text,
                );
                let color = match self.review.status(item.item) {
                    Status::Saved(_)
                        if saved_label(self.review, item.item) == "state-published" =>
                    {
                        p.saved
                    }
                    Status::Changed | Status::Failed(_) => p.failed,
                    Status::Rendering => p.accent,
                    Status::Waiting if self.review.is_ready(item) => p.secondary,
                    _ => p.needs_review,
                };
                let start = picture.left_bottom() + egui::vec2(0., 28.);
                painter.circle_filled(start + egui::vec2(6., 9.), 3.5, color);
                style::text_line(
                    ui,
                    &state,
                    start + egui::vec2(20., 0.),
                    cell - 20.,
                    egui::FontId::proportional(12.),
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
        Status::Saved(_) => tr.get(saved_label(review, item.item)),
        Status::Refused(_) | Status::Failed(_) | Status::Cancelled => tr.get("review-badge-again"),
        Status::Waiting => {
            let unresolved = review.drafts.get(&item.item).map_or(0, Draft::unresolved);
            match queue::group(item) {
                _ if unresolved > 0 => tr.with(
                    "review-badge-problems",
                    &[("count", FluentValue::from(unresolved))],
                ),
                _ if item.conflict.is_some() => tr.get("review-badge-conflict"),
                Group::NothingDetected => tr.get("review-badge-nothing"),
                Group::Detected => match &item.media {
                    StoredMedia::Photo { detections, .. } => wording::targets(
                        detections.iter().map(|d| d.kind()),
                        tr,
                        "review-badge-nothing",
                    ),
                    StoredMedia::Video { tracks, .. } => {
                        wording::targets(tracks.iter().map(|t| t.kind), tr, "review-badge-nothing")
                    }
                },
                _ => tr.get("review-badge-waiting"),
            }
        }
    }
}
