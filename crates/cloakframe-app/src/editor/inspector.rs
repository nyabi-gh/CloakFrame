use cloakframe_core::coverage::{CoverageEvidence, Problem, Resolution};
use cloakframe_core::detection::DetectionKind;
use cloakframe_engine::review::{Action, Rejection};
use cloakframe_engine::session::{SessionItem, StoredMedia};
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::a11y;
use crate::draft::{Draft, Pick};
use crate::i18n::Translator;
use crate::review::{Review, Status};
use crate::run::Failure;
use crate::settings::{Coverage, FillColor, Method, Shape};
use crate::style::{self, Palette};
use crate::summary;
use crate::video_editor::VideoEditor;
use crate::wording;

use super::canvas::Drawn;
use super::{Editor, Go, ScreenAct};

fn resolution_id(resolution: Resolution) -> &'static str {
    match resolution {
        Resolution::Unresolved => "editor-problem-open",
        Resolution::CoveredByManualMask => "editor-problem-covered",
        Resolution::Dismissed => "editor-problem-dismissed",
    }
}

/// What the editor's controls asked for in a frame, done once drawing is over.
#[derive(Default)]
pub(super) struct Asked {
    pub(super) go: Option<Go>,
    pub(super) decide: Option<Action>,
    pub(super) act: Option<ScreenAct>,
}

/// The editor's right panel: what is left to resolve and what is masked, over the item's state
/// and the buttons that decide it. The buttons keep to the bottom; the groups above scroll.
#[allow(clippy::too_many_arguments)]
pub(super) fn inspector(
    ui: &mut egui::Ui,
    tr: &Translator,
    review: &mut Review,
    editor: &mut Editor,
    stored: &SessionItem,
    asked: &mut Asked,
    focus: bool,
    prev_hovered: Option<Pick>,
    next_hovered: &mut Option<Pick>,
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
                groups(
                    ui,
                    tr,
                    review,
                    editor,
                    stored,
                    open,
                    &mut focus_row,
                    prev_hovered,
                    next_hovered,
                )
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

pub(super) fn footer_height(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(footer_height_id()))
        .unwrap_or(96.0)
}

#[allow(clippy::too_many_arguments)]
fn groups(
    ui: &mut egui::Ui,
    tr: &Translator,
    review: &mut Review,
    editor: &mut Editor,
    stored: &SessionItem,
    open: bool,
    focus_row: &mut bool,
    prev_hovered: Option<Pick>,
    next_hovered: &mut Option<Pick>,
) {
    if !review.options_guessed && !review.session.items.is_empty() {
        style::group(ui, |ui| {
            mask_style(ui, tr, review, editor, stored, open);
        });
    }
    let Some(draft) = review.drafts.get_mut(&stored.item) else {
        return;
    };
    if !draft.problems().is_empty() {
        style::group(ui, |ui| {
            problems(ui, tr, editor, draft, stored, open, focus_row, next_hovered)
        });
    }
    match &stored.media {
        StoredMedia::Photo { detections, .. } => {
            style::group(ui, |ui| {
                detection_list(
                    ui,
                    tr,
                    draft,
                    detections,
                    open,
                    focus_row,
                    prev_hovered,
                    next_hovered,
                )
            });
            if !draft.doc.edits.added.is_empty() {
                style::group(ui, |ui| {
                    added_list(ui, tr, draft, open, focus_row, prev_hovered, next_hovered)
                });
            }
        }
        StoredMedia::Video { tracks, .. } => {
            if let Some(video) = &mut editor.video {
                style::group(ui, |ui| {
                    track_list(
                        ui,
                        tr,
                        video,
                        draft,
                        tracks,
                        open,
                        focus_row,
                        prev_hovered,
                        next_hovered,
                    )
                });
            }
        }
    }
}

fn mask_style(
    ui: &mut egui::Ui,
    tr: &Translator,
    review: &mut Review,
    editor: &mut Editor,
    stored: &SessionItem,
    open: bool,
) {
    use cloakframe_core::mask::{BlurStrength, MosaicStrength};
    let p = *Palette::of(ui);
    let method_name = tr.get(match review.options.method {
        Method::Fill => "method-fill",
        Method::Mosaic => "method-mosaic",
        Method::Blur => "method-blur",
        Method::Image => "method-image",
    });
    ui.horizontal(|ui| {
        style::disclosure(ui, &tr.get("editor-mask-style"), &mut editor.style_open);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(&method_name)
                    .size(12.0)
                    .color(p.secondary),
            );
        });
    });
    if !editor.style_open {
        return;
    }
    let editable = open && review.can_edit_style();
    let mut next = review.options.clone();
    let mut shown_method = if editor.pending_image_method {
        Method::Image
    } else {
        next.method
    };
    let mut picked_image = false;
    ui.add_enabled_ui(editable, |ui| {
        let methods = [
            (Method::Fill, tr.get("method-fill")),
            (Method::Mosaic, tr.get("method-mosaic")),
            (Method::Blur, tr.get("method-blur")),
            (Method::Image, tr.get("method-image")),
        ];
        ui.push_id("review-method", |ui| {
            if style::segmented(ui, &mut shown_method, &methods) {
                if shown_method == Method::Image && next.custom_image.is_none() {
                    editor.pending_image_method = true;
                    editor.style_error = None;
                } else {
                    editor.pending_image_method = false;
                    next.method = shown_method;
                }
            }
        });
        let label_width = [
            "shape",
            "coverage",
            "strength",
            "fill-color",
            "custom-image",
        ]
        .into_iter()
        .map(|id| style::text_width(ui, &tr.get(id)))
        .fold(34.0, f32::max);
        if shown_method == Method::Image {
            style::field(ui, label_width, &tr.get("custom-image"), |ui| {
                let button_text = next
                    .custom_image
                    .as_deref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| tr.get("choose-image"));
                if style::outlined(ui, button_text).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter(
                            tr.get("image-filter"),
                            &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"],
                        )
                        .pick_file()
                {
                    next.custom_image = Some(path);
                    next.method = Method::Image;
                    editor.pending_image_method = false;
                    picked_image = true;
                }
            });
        } else {
            style::field(ui, label_width, &tr.get("shape"), |ui| {
                let shapes = [
                    (Shape::Rectangle, tr.get("shape-rectangle")),
                    (Shape::Ellipse, tr.get("shape-ellipse")),
                ];
                ui.push_id("review-shape", |ui| {
                    style::segmented(ui, &mut next.shape, &shapes);
                });
            });
        }
        style::field(ui, label_width, &tr.get("coverage"), |ui| {
            let coverages = [
                (Coverage::Narrow, tr.get("coverage-narrow")),
                (Coverage::Standard, tr.get("coverage-standard")),
                (Coverage::Wide, tr.get("coverage-wide")),
            ];
            ui.push_id("review-coverage", |ui| {
                style::segmented(ui, &mut next.coverage, &coverages);
            });
        });
        match shown_method {
            Method::Fill => {
                style::field(ui, label_width, &tr.get("fill-color"), |ui| {
                    let swatches: Vec<(FillColor, egui::Color32, String)> = FillColor::ALL
                        .into_iter()
                        .map(|c| {
                            let [r, g, b] = c.rgb();
                            (c, egui::Color32::from_rgb(r, g, b), tr.get(c.label_key()))
                        })
                        .collect();
                    ui.push_id("review-fill-color", |ui| {
                        style::color_swatches(ui, &mut next.fill_color, &swatches);
                    });
                });
            }
            Method::Mosaic => {
                const LEVELS: u8 = MosaicStrength::MAX - MosaicStrength::MIN + 1;
                let label = tr.get("strength");
                style::field(ui, label_width, &label, |ui| {
                    let line = egui::vec2(ui.available_width(), style::BUTTON_HEIGHT);
                    ui.allocate_ui_with_layout(
                        line,
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_height(style::BUTTON_HEIGHT);
                            let width = ui.available_width() - 16.0 - ui.spacing().item_spacing.x;
                            let cells = next
                                .mosaic_strength
                                .clamp(MosaicStrength::MIN, MosaicStrength::MAX);
                            let mut level = MosaicStrength::MAX + 1 - cells;
                            let slider = style::slider(ui, &mut level, 1..=LEVELS, width)
                                .on_hover_text(tr.get("strength-hint"));
                            next.mosaic_strength = MosaicStrength::MAX + 1 - level;
                            slider.widget_info(|| {
                                egui::WidgetInfo::slider(true, f64::from(level), &label)
                            });
                            ui.label(level.to_string());
                        },
                    );
                });
            }
            Method::Blur => {
                let label = tr.get("strength");
                style::field(ui, label_width, &label, |ui| {
                    let line = egui::vec2(ui.available_width(), style::BUTTON_HEIGHT);
                    ui.allocate_ui_with_layout(
                        line,
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_height(style::BUTTON_HEIGHT);
                            let width = ui.available_width() - 16.0 - ui.spacing().item_spacing.x;
                            let mut level = next
                                .blur_strength
                                .clamp(BlurStrength::MIN, BlurStrength::MAX);
                            let slider = style::slider(
                                ui,
                                &mut level,
                                BlurStrength::MIN..=BlurStrength::MAX,
                                width,
                            )
                            .on_hover_text(tr.get("blur-strength-hint"));
                            next.blur_strength = level;
                            slider.widget_info(|| {
                                egui::WidgetInfo::slider(true, f64::from(level), &label)
                            });
                            ui.label(level.to_string());
                        },
                    );
                });
            }
            Method::Image => {}
        }
    });
    if editable && (next != review.options || picked_image) {
        match review.update_style(next) {
            Ok(true) => {
                editor.style_error = None;
                editor.previewed = None;
                if editor.picture.is_some() {
                    editor.live_mask = true;
                }
                if let Some(video) = &mut editor.video {
                    video.reload(review.processor(), stored, ui.ctx());
                }
            }
            Ok(false) => {}
            Err(e) => {
                editor.style_error = Some(match e {
                    Failure::Other(msg) => msg,
                    other => format!("{other:?}"),
                });
            }
        }
    }
    if let Some(err) = &editor.style_error {
        ui.add(
            egui::Label::new(
                egui::RichText::new(tr.with(
                    "image-unreadable",
                    &[("error", FluentValue::from(err.as_str()))],
                ))
                .size(12.0)
                .color(p.failed),
            )
            .wrap(),
        );
    }
}

fn focus_first_row(pending: &mut bool, row: &egui::Response) {
    if *pending && row.enabled() {
        row.request_focus();
        row.scroll_to_me(None);
        *pending = false;
    }
}

fn mask_heading(ui: &mut egui::Ui, title: &str, detail: &str) {
    ui.horizontal_wrapped(|ui| {
        style::group_title(ui, title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(detail)
                    .size(12.)
                    .color(Palette::of(ui).secondary),
            );
        });
    });
}

fn mask_row_surface(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    row: &egui::Response,
    selected: bool,
    linked_hover: bool,
) {
    let p = Palette::of(ui);
    let frame = rect.expand2(egui::vec2(8., 0.));
    if selected {
        ui.painter().rect_filled(frame, 7, p.selected);
        ui.painter().rect_filled(
            egui::Rect::from_x_y_ranges(
                frame.left()..=frame.left() + 3.,
                frame.y_range().shrink(7.),
            ),
            2,
            p.focus,
        );
    } else if row.hovered() || linked_hover {
        ui.painter().rect_filled(frame, 7, p.empty);
    }
    style::focus_ring(ui, row);
}

#[allow(clippy::too_many_arguments)]
fn masked_row(
    ui: &mut egui::Ui,
    index: usize,
    selected: bool,
    linked_hover: bool,
    masked: &mut bool,
    enabled: bool,
    name: &str,
    detail: &str,
) -> (egui::Response, egui::Response) {
    let p = *Palette::of(ui);
    let (rect, row) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 39.), egui::Sense::click());
    let description = format!("{name}, {detail}");
    let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
    row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &description));
    mask_row_surface(ui, rect, &row, selected, linked_hover);
    let number = (index + 1).to_string();
    let number_width = style::text_width(ui, &number).max(20.) + 4.;
    let detail_width = style::text_width(ui, detail).min(rect.width() * 0.45);
    let number_color = if selected { p.accent } else { p.secondary };
    ui.painter().text(
        egui::pos2(rect.left() + number_width / 2., rect.center().y),
        egui::Align2::CENTER_CENTER,
        number,
        style::medium(12.),
        number_color,
    );
    ui.painter().text(
        rect.right_center(),
        egui::Align2::RIGHT_CENTER,
        detail,
        egui::FontId::proportional(13.),
        p.secondary,
    );
    let label_rect = egui::Rect::from_x_y_ranges(
        rect.left() + number_width + 5. ..=rect.right() - detail_width - 6.,
        rect.y_range(),
    );
    let check = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(label_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let check = ui.add_enabled(enabled, style::Check::new(masked, name));
                check.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *masked, &description)
                });
                check
            },
        )
        .inner;
    (row, check)
}

#[allow(clippy::too_many_arguments)]
fn problems(
    ui: &mut egui::Ui,
    tr: &Translator,
    editor: &mut Editor,
    draft: &mut Draft,
    stored: &SessionItem,
    open: bool,
    focus_row: &mut bool,
    next_hovered: &mut Option<Pick>,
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
                if picked.hovered() {
                    *next_hovered = Some(Pick::Problem(i));
                }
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

#[allow(clippy::too_many_arguments)]
fn detection_list(
    ui: &mut egui::Ui,
    tr: &Translator,
    draft: &mut Draft,
    detections: &[cloakframe_core::detection::Detection],
    open: bool,
    focus_row: &mut bool,
    prev_hovered: Option<Pick>,
    next_hovered: &mut Option<Pick>,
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
    mask_heading(ui, &title, &tr.get("editor-confidence"));
    if open && detections.len() >= 2 {
        ui.horizontal(|ui| {
            let all_masked = masked == detections.len();
            let label = tr.get(if all_masked {
                "editor-unmask-all"
            } else {
                "editor-mask-all"
            });
            if style::small(ui, &label, true).clicked() {
                let count = detections.len();
                draft.change(|doc, _| {
                    if all_masked {
                        doc.edits.excluded = (0..count).collect();
                    } else {
                        doc.edits.excluded.clear();
                    }
                });
            }
        });
    }
    if open && masked == 0 && draft.doc.edits.added.is_empty() {
        ui.colored_label(Palette::of(ui).needs_review, tr.get("editor-no-masks"));
    }
    a11y::list(ui, &title, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, d) in detections.iter().enumerate() {
            let mut on = !draft.is_excluded(i);
            let selected = draft.selected == Some(Pick::Detection(i));
            let linked_hover = prev_hovered == Some(Pick::Detection(i));
            let score = format!("{:.0}%", d.score() * 100.);
            let (row, check) = masked_row(
                ui,
                i,
                selected,
                linked_hover,
                &mut on,
                open,
                &kind_name(d.kind(), tr),
                &score,
            );
            focus_first_row(focus_row, &row);
            if row.hovered() || check.hovered() {
                *next_hovered = Some(Pick::Detection(i));
            }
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
    prev_hovered: Option<Pick>,
    next_hovered: &mut Option<Pick>,
) {
    let title = tr.get("editor-added-title");
    style::group_title(ui, &title);
    let mut remove = None;
    a11y::list(ui, &title, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for i in 0..draft.doc.edits.added.len() {
            let name = tr.with("editor-added-area", &[("n", FluentValue::from(i + 1))]);
            let selected = draft.selected == Some(Pick::Added(i));
            let linked_hover = prev_hovered == Some(Pick::Added(i));
            let (rect, row) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), style::BUTTON_HEIGHT),
                egui::Sense::click(),
            );
            let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
            focus_first_row(focus_row, &row);
            if row.hovered() {
                *next_hovered = Some(Pick::Added(i));
            }
            row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &name));
            mask_row_surface(ui, rect, &row, selected, linked_hover);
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
        Status::Waiting if unresolved > 0 => line(ui, tr.get("editor-solve-first"), p.needs_review),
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
                let label = super::saved_label(review, item);
                let color = if label == "state-published" {
                    p.saved
                } else {
                    p.needs_review
                };
                style::status_dot(ui, color);
                ui.colored_label(color, tr.get(label));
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
                let can_retry = can_approve
                    && (unresolved == 0 || review.last_action(item) != Some(Action::Approve));
                if ui
                    .add_enabled_ui(can_retry, |ui| style::outlined(ui, label))
                    .inner
                    .clicked()
                {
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
        let more = 40.0;
        let width = ui.available_width() - more - ui.spacing().item_spacing.x;
        let approve_enabled = open && unresolved == 0 && can_approve;
        let approve = style::action(
            ui,
            &tr.get("editor-approve"),
            approve_enabled,
            egui::vec2(width, more),
            Some(style::icon::check),
            true,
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
        let (rect, mut menu) = ui.allocate_exact_size(egui::Vec2::splat(more), sense);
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
            menu = menu
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label);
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
#[allow(clippy::too_many_arguments)]
fn track_list(
    ui: &mut egui::Ui,
    tr: &Translator,
    video: &mut VideoEditor,
    draft: &mut Draft,
    tracks: &[cloakframe_engine::video::tracking::TrackSummary],
    open: bool,
    focus_row: &mut bool,
    prev_hovered: Option<Pick>,
    next_hovered: &mut Option<Pick>,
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
    mask_heading(ui, &title, &tr.get("editor-range"));
    if open && tracks.len() >= 2 {
        ui.horizontal(|ui| {
            let all_masked = masked == tracks.len();
            let label = tr.get(if all_masked {
                "editor-unmask-all"
            } else {
                "editor-mask-all"
            });
            if style::small(ui, &label, true).clicked() {
                let ids: Vec<_> = tracks.iter().map(|t| t.id).collect();
                draft.change(|doc, _| {
                    if all_masked {
                        doc.video.excluded_tracks = ids;
                        doc.video.excluded_tracks.sort_unstable();
                    } else {
                        doc.video.excluded_tracks.clear();
                    }
                });
            }
        });
    }
    if open && masked == 0 && draft.doc.video.added_tracks.is_empty() {
        ui.colored_label(p.needs_review, tr.get("editor-no-masks"));
    }
    let seconds = |k: u64| video.clip.preview.as_ref().map_or(0.0, |p| p.seconds(k));
    let span = |first: u64, last: u64| {
        format!(
            "{}–{}",
            short_time(seconds(first)),
            short_time(seconds(last))
        )
    };
    let mut go_to = None;
    let mut remove_manual = None;
    a11y::list(ui, &title, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (index, t) in tracks.iter().enumerate() {
            let mut on = !draft.is_track_excluded(t.id);
            let kind = kind_name(t.kind, tr);
            let name = if t.low_confidence {
                format!("{kind} · {}", tr.get("editor-track-weak"))
            } else {
                kind
            };
            let selected = draft.selected == Some(Pick::Track(t.id));
            let linked_hover = prev_hovered == Some(Pick::Track(t.id));
            let (row, check) = masked_row(
                ui,
                index,
                selected,
                linked_hover,
                &mut on,
                open,
                &name,
                &span(t.first, t.last),
            );
            focus_first_row(focus_row, &row);
            if row.hovered() || check.hovered() {
                *next_hovered = Some(Pick::Track(t.id));
            }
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
            let linked_hover = prev_hovered == Some(Pick::Manual(i));
            let drawn = tr.with("editor-drawn-item", &[("n", FluentValue::from(i + 1))]);
            let detail = span(first, last);
            let (rect, row) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), style::BUTTON_HEIGHT),
                egui::Sense::click(),
            );
            let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
            focus_first_row(focus_row, &row);
            if row.hovered() {
                *next_hovered = Some(Pick::Manual(i));
            }
            row.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ListItem, true, format!("{drawn}, {detail}"))
            });
            mask_row_surface(ui, rect, &row, selected, linked_hover);
            if row.clicked() {
                draft.selected = Some(Pick::Manual(i));
                go_to = Some((first, last));
            }
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.label(egui::RichText::new(&drawn).size(13.0).color(p.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if open
                            && style::icon_button(ui, &tr.get("editor-remove"), style::icon::close)
                                .clicked()
                        {
                            remove_manual = Some(i);
                        }
                        ui.label(egui::RichText::new(&detail).size(12.0).color(p.secondary));
                    });
                },
            );
        }
    });
    if let Some(i) = remove_manual {
        draft.remove_track(i);
    }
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

fn video_length(media: &StoredMedia) -> Option<(u64, f64)> {
    match media {
        StoredMedia::Video {
            frames, seconds, ..
        } => Some((*frames, *seconds)),
        StoredMedia::Photo { .. } => None,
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
