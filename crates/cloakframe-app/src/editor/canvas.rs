use std::sync::Arc;

use cloakframe_core::coverage::{Problem, Resolution};
use cloakframe_core::geometry::Rect;
use cloakframe_core::mask::Overlay;
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::draft::{Draft, Pick};
use crate::i18n::Translator;
use crate::style::{self, Palette};

use super::{
    CanvasTool, Editor, Handle, Mark, View, behind_modal, hit_handle, paint_handles, paint_mark,
    resize_rect, uncertain_tag,
};

pub(super) enum Drag {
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

pub(super) enum Drawn {
    Start,
    End,
    RemoveKeyframe,
    Remove,
}

/// The photo with its boxes; returns whether the canvas holds keyboard focus.
#[allow(clippy::too_many_arguments)]
pub(super) fn canvas(
    ui: &mut egui::Ui,
    tr: &Translator,
    editor: &mut Editor,
    draft: &mut Draft,
    detections: &[cloakframe_core::detection::Detection],
    options: &crate::run::RunOptions,
    overlay: Option<Arc<Overlay>>,
    open: bool,
    suppress_focus: bool,
    prev_hovered: Option<Pick>,
    next_hovered: &mut Option<Pick>,
) -> bool {
    let Some(picture) = &mut editor.picture else {
        ui.label(tr.get("editor-loading"));
        return false;
    };
    if let Some(e) = &picture.error {
        ui.colored_label(
            ui.visuals().error_fg_color,
            tr.with(
                "editor-unreadable",
                &[("error", FluentValue::from(e.as_str()))],
            ),
        );
        return false;
    }
    let Some((width, height)) = picture.size else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr.get("editor-loading"));
        });
        return false;
    };
    let size = egui::vec2(width as f32, height as f32);
    let (rect, response) =
        ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Canvas, true, tr.get("editor-canvas"))
    });
    let fit = (rect.width() / size.x).min(rect.height() / size.y) * 0.95;
    let ppp = ui.ctx().pixels_per_point();
    let fit = fit.min(8.0 / ppp);
    let view = editor.view.get_or_insert(View {
        scale: fit,
        center: (size / 2.0).to_pos2(),
    });
    editor.controls.apply(view, size, fit, ppp);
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
        v.zoom(factor, fit, ppp);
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

    enum HandleHit {
        Added(usize, Handle, Rect),
        Detection(usize, Handle, Rect),
    }

    let selected_handle = |v: &View, at: egui::Pos2, draft: &Draft| -> Option<HandleHit> {
        match draft.selected {
            Some(Pick::Added(i)) => {
                let &area = draft.doc.edits.added.get(i)?;
                hit_handle(to_screen(v, area), at).map(|handle| HandleHit::Added(i, handle, area))
            }
            Some(Pick::Detection(i)) if !draft.is_excluded(i) => {
                let bbox = detections.get(i)?.bbox();
                hit_handle(to_screen(v, bbox), at)
                    .map(|handle| HandleHit::Detection(i, handle, bbox))
            }
            _ => None,
        }
    };

    // The preview hides the boxes, so a press during it cannot have been aimed at one.
    let boxes_drawn = !editor.previewing
        && !editor.controls.preview
        && !(focused && ui.input(|i| i.key_down(egui::Key::Space)));
    let pan_tool = editor.tool == CanvasTool::Pan;
    if open
        && boxes_drawn
        && !pan_tool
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
        editor.drag = Some(if middle || pan_tool || !open || !boxes_drawn {
            Drag::Panning
        } else if let Some(hit) = selected_handle(view, at, draft) {
            match hit {
                HandleHit::Added(index, handle, original) => {
                    draft.begin_gesture();
                    Drag::Resizing {
                        index,
                        handle,
                        original,
                    }
                }
                HandleHit::Detection(det_idx, handle, bbox) => {
                    draft.begin_gesture();
                    let mut converted = None;
                    draft.gesture(|doc, bounds| {
                        converted = Draft::convert_detection(doc, det_idx, bbox, bounds);
                    });
                    if let Some((index, original)) = converted {
                        draft.selected = Some(Pick::Added(index));
                        Drag::Resizing {
                            index,
                            handle,
                            original,
                        }
                    } else {
                        draft.end_gesture();
                        Drag::Adding {
                            from: to_photo(view, at),
                            to: to_photo(view, at),
                        }
                    }
                }
            }
        } else {
            match hit(view, at, draft) {
                Some(Pick::Added(i)) => {
                    draft.selected = Some(Pick::Added(i));
                    draft.begin_gesture();
                    Drag::Moving {
                        last: to_photo(view, at),
                    }
                }
                Some(Pick::Detection(i)) if !draft.is_excluded(i) => {
                    let bbox = detections[i].bbox();
                    draft.begin_gesture();
                    let mut converted = None;
                    draft.gesture(|doc, bounds| {
                        converted = Draft::convert_detection(doc, i, bbox, bounds);
                    });
                    if let Some((index, _)) = converted {
                        draft.selected = Some(Pick::Added(index));
                        Drag::Moving {
                            last: to_photo(view, at),
                        }
                    } else {
                        draft.end_gesture();
                        Drag::Adding {
                            from: to_photo(view, at),
                            to: to_photo(view, at),
                        }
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
        let hovered_pick = hit(view, at, draft);
        if !pan_tool {
            *next_hovered = hovered_pick;
        }
        let icon = if !open || pan_tool {
            egui::CursorIcon::Grab
        } else if let Some(hit) = selected_handle(view, at, draft) {
            match hit {
                HandleHit::Added(_, handle, _) | HandleHit::Detection(_, handle, _) => {
                    handle.cursor()
                }
            }
        } else {
            match hovered_pick {
                Some(Pick::Added(_)) => egui::CursorIcon::Grab,
                Some(Pick::Detection(i)) if !draft.is_excluded(i) => egui::CursorIcon::Grab,
                Some(Pick::Detection(_) | Pick::Problem(_)) => egui::CursorIcon::PointingHand,
                _ => egui::CursorIcon::Crosshair,
            }
        };
        ui.ctx().set_cursor_icon(icon);
    }

    if focused {
        let open = open && boxes_drawn;
        let events = ui.input(|i| i.events.clone());
        let step = |m: egui::Modifiers| if m.shift { 10.0 } else { 1.0 };
        for event in events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers: m,
                ..
            } = event
            {
                match key {
                    egui::Key::Escape if !repeat && editor.help => editor.help = false,
                    egui::Key::Escape if !repeat && editor.controls.preview => {
                        editor.controls.preview = false
                    }
                    egui::Key::Escape if !repeat => draft.selected = None,
                    egui::Key::H if !repeat && !m.command && !m.alt => {
                        editor.tool = if editor.tool == CanvasTool::Pan {
                            CanvasTool::Edit
                        } else {
                            CanvasTool::Pan
                        };
                    }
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
                            Some(Pick::Detection(i)) if open && !draft.is_excluded(i) => {
                                let bbox = detections[i].bbox();
                                let mut new_index = None;
                                draft.change(|doc, bounds| {
                                    if let Some((index, _)) =
                                        Draft::convert_detection(doc, i, bbox, bounds)
                                    {
                                        if m.alt {
                                            Draft::grow(doc, index, d, bounds);
                                        } else {
                                            Draft::shift(doc, index, d, bounds);
                                        }
                                        new_index = Some(index);
                                    }
                                });
                                if let Some(index) = new_index {
                                    draft.selected = Some(Pick::Added(index));
                                }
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
                    _ => {}
                }
            }
        }
    }
    editor.previewing =
        editor.controls.preview || (focused && ui.input(|i| i.key_down(egui::Key::Space)));

    let masked = if editor.previewing || editor.live_mask {
        let generation = match &editor.previewed {
            Some((doc, opts, n)) if *doc == draft.doc && *opts == *options => *n,
            _ => {
                editor.preview_generation += 1;
                let n = editor.preview_generation;
                picture.mask(
                    n,
                    draft.doc.edits.regions(detections),
                    options.style(),
                    overlay,
                );
                editor.previewed = Some((draft.doc.clone(), options.clone(), n));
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
        super::preview_badge(&painter, rect, tr);
        return response.has_focus();
    }
    let p = *Palette::of(ui);
    let active_hover = next_hovered.or(prev_hovered);
    let problems = draft.problems().to_vec();
    for (i, problem) in problems.iter().enumerate() {
        if let Problem::WeakCandidate { bbox, .. } = problem {
            let open = draft.doc.resolutions[i] == Resolution::Unresolved;
            let at = to_screen(&view, *bbox);
            let selected = draft.selected == Some(Pick::Problem(i));
            let hovered = active_hover == Some(Pick::Problem(i));
            if open {
                paint_mark(&painter, at, Mark::Uncertain, selected, hovered, &p);
                uncertain_tag(&painter, at, &tr.get("editor-track-weak"), &p);
            } else {
                paint_mark(&painter, at, Mark::Unmasked, selected, hovered, &p);
            }
        }
    }
    for (i, d) in detections.iter().enumerate() {
        let excluded = draft.is_excluded(i);
        let mark = if excluded {
            Mark::Unmasked
        } else {
            Mark::Masked
        };
        let selected = draft.selected == Some(Pick::Detection(i));
        let hovered = active_hover == Some(Pick::Detection(i));
        let screen = to_screen(&view, d.bbox());
        paint_mark(&painter, screen, mark, selected, hovered, &p);
        super::selection_number(&painter, screen, i, selected || hovered, &p);
        if selected && open && !excluded && !pan_tool {
            paint_handles(&painter, screen, &p);
        }
    }
    for (i, area) in draft.doc.edits.added.iter().enumerate() {
        let selected = draft.selected == Some(Pick::Added(i));
        let hovered = active_hover == Some(Pick::Added(i));
        let screen = to_screen(&view, *area);
        paint_mark(&painter, screen, Mark::Masked, selected, hovered, &p);
        if selected && open && !pan_tool {
            paint_handles(&painter, screen, &p);
        }
    }
    if let Some(Drag::Adding { from, to }) = &editor.drag {
        let screen = egui::Rect::from_two_pos(
            origin(&view) + from.to_vec2() * view.scale,
            origin(&view) + to.to_vec2() * view.scale,
        );
        paint_mark(&painter, screen, Mark::Masked, false, false, &p);
    }
    response.has_focus()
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
pub(super) fn hint(ui: &mut egui::Ui, tr: &Translator, help: &mut bool, preview: bool) {
    let p = *Palette::of(ui);
    ui.painter().hline(
        ui.max_rect().x_range(),
        ui.max_rect().top(),
        egui::Stroke::new(1.0, p.faint_line),
    );
    let text = tr.get(if preview {
        "editor-preview-help"
    } else {
        "editor-hint"
    });
    let shortcuts = tr.get("editor-shortcuts");
    let body = ui.max_rect().shrink2(egui::vec2(16., 0.));
    let (hint, help_button) =
        body.split_left_right_at_x(body.right() - style::small_width(ui, &shortcuts));
    super::row(ui, hint.shrink2(egui::vec2(4., 0.)), |ui| {
        ui.add(egui::Label::new(egui::RichText::new(text).size(12.).color(p.secondary)).wrap());
    });
    super::row(ui, help_button, |ui| {
        if style::small(ui, &shortcuts, false).clicked() {
            *help = !*help;
        }
    });
}
