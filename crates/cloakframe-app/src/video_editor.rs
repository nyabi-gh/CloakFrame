//! The video editor (plan 6 "영상 검토"): the frame on screen with its tracks' boxes, the timeline
//! of track lanes and gaps, playback, and the tracks the reviewer draws over frames.

use cloakframe_core::coverage::{Problem, Resolution};
use cloakframe_core::detection::{DetectionKind, FrameIndex};
use cloakframe_core::geometry::Rect;
use cloakframe_core::review::{ManualTrack, VideoEdits};
use cloakframe_engine::video::preview::Preview;
use cloakframe_engine::video::record::TrackRegion;
use cloakframe_engine::video::tracking::TrackSummary;
use eframe::egui;
use fluent_bundle::FluentValue;

use crate::draft::{Draft, Pick};
use crate::editor::{
    CanvasTool, Handle, Mark, View, behind_modal, dashed, hit_handle, kind_name, paint_handles,
    paint_mark, resize_rect,
};
use crate::i18n::Translator;
use crate::lanes;
use crate::style::{self, Palette};
use crate::video::Clip;

const PLAY_ROW_HEIGHT: f32 = 52.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimelineDrag {
    TrimStart(usize),
    TrimEnd(usize),
}

enum Drag {
    Adding {
        from: egui::Pos2,
        to: egui::Pos2,
    },
    Moving {
        track: usize,
        last: egui::Pos2,
    },
    Resizing {
        track: usize,
        handle: Handle,
        original: Rect,
    },
    Panning,
}

/// Which row of the timeline each track is drawn in, by kind.
struct Lanes {
    kinds: Vec<(DetectionKind, usize)>,
    /// For each track, its kind's place in `kinds` and its row there.
    rows: Vec<(usize, usize)>,
}

impl Lanes {
    fn of(tracks: &[TrackSummary]) -> Self {
        let mut kinds: Vec<(DetectionKind, usize)> = Vec::new();
        let mut rows = vec![(0, 0); tracks.len()];
        for kind in [DetectionKind::Face, DetectionKind::Plate] {
            let of_kind: Vec<usize> = (0..tracks.len())
                .filter(|&i| tracks[i].kind == kind)
                .collect();
            if of_kind.is_empty() {
                continue;
            }
            let spans: Vec<(u64, u64)> = of_kind
                .iter()
                .map(|&i| (tracks[i].first, tracks[i].last))
                .collect();
            let packed = lanes::pack(&spans);
            for (&i, &row) in of_kind.iter().zip(&packed) {
                rows[i] = (kinds.len(), row);
            }
            kinds.push((kind, packed.iter().max().map_or(0, |r| r + 1)));
        }
        Self { kinds, rows }
    }
}

pub struct VideoEditor {
    pub clip: Clip,
    /// The frame under review.
    pub at: FrameIndex,
    view: Option<View>,
    drag: Option<Drag>,
    /// Playback shows the masked result; off, the frames as decoded.
    pub masked_playback: bool,
    /// M is held: the frame on screen is masked.
    pub holding_mask: bool,
    regions: Option<(FrameIndex, Vec<TrackRegion>)>,
    lanes: Lanes,
    focus: bool,
    /// The last frame drew the boxes, so a press can have been aimed at one.
    boxes_drawn: bool,
    timeline_zoom: f32,
    timeline_start: f32,
    timeline_drag: Option<(TimelineDrag, f32)>,
}

impl VideoEditor {
    pub fn new(clip: Clip, tracks: &[TrackSummary]) -> Self {
        Self {
            clip,
            at: 0,
            view: None,
            drag: None,
            masked_playback: true,
            holding_mask: false,
            regions: None,
            lanes: Lanes::of(tracks),
            focus: true,
            boxes_drawn: false,
            timeline_zoom: 1.0,
            timeline_start: 0.0,
            timeline_drag: None,
        }
    }

    pub fn set_timeline_zoom(&mut self, zoom: f32, frames: u64) {
        let zoom = zoom.clamp(1.0, (frames.max(1) as f32).min(16.0));
        let frac = (self.at as f32 + 0.5) / frames.max(1) as f32;
        self.timeline_zoom = zoom;
        let span = 1.0 / zoom;
        self.timeline_start = (frac - span / 2.0).clamp(0.0, (1.0 - span).max(0.0));
    }

    fn ensure_playhead_visible(&mut self, frames: u64) {
        let span = 1.0 / self.timeline_zoom.max(1.0);
        let frac = self.at as f32 / frames.max(1) as f32;
        if frac < self.timeline_start {
            self.timeline_start = frac.clamp(0.0, (1.0 - span).max(0.0));
        } else if frac + 1.0 / frames.max(1) as f32 > self.timeline_start + span {
            self.timeline_start =
                (frac + 1.0 / frames.max(1) as f32 - span).clamp(0.0, (1.0 - span).max(0.0));
        }
    }

    /// How the frame sits in the canvas, once it is drawn.
    pub fn view(&self) -> Option<View> {
        self.view
    }

    pub fn reset_view(&mut self) {
        self.view = None;
    }

    pub fn request_focus(&mut self) {
        self.focus = true;
    }

    /// Reopens the video preview with a new processor after a mask style change, keeping the
    /// current frame position, viewport, and playback mode.
    pub fn reload(
        &mut self,
        processor: std::sync::Arc<cloakframe_engine::media_processor::MediaProcessor>,
        item: &cloakframe_engine::session::SessionItem,
        ctx: &egui::Context,
    ) {
        self.clip.stop();
        self.clip = Clip::open(processor, item, ctx);
        self.regions = None;
    }

    /// Moves to frame `k`, stopping playback.
    pub fn seek(&mut self, k: FrameIndex, frames: u64) {
        self.clip.stop();
        self.at = k.min(frames.saturating_sub(1));
        self.ensure_playhead_visible(frames);
    }

    pub fn toggle_playback(&mut self, draft: &Draft) {
        if self.clip.playing {
            self.clip.stop();
            return;
        }
        if self.clip.preview.is_none() {
            return;
        }
        let from = if self.at + 1 >= draft.frames() {
            0
        } else {
            self.at
        };
        self.at = from;
        let edits = self.masked_playback.then(|| draft.doc.video.clone());
        self.clip.play(from, edits);
    }

    /// The tracked regions of the frame under review, read once for each frame.
    pub fn tracked(&mut self) -> &[TrackRegion] {
        let at = self.at;
        if self.regions.as_ref().is_none_or(|(k, _)| *k != at) {
            let regions = self
                .clip
                .preview
                .as_ref()
                .and_then(|p| p.regions(at, &VideoEdits::default()).ok())
                .map(|r| r.tracked)
                .unwrap_or_default();
            self.regions = Some((at, regions));
        }
        self.regions.as_ref().map_or(&[], |(_, r)| r)
    }

    /// The boxes of the tracks either side of a gap, at the frames just before and after it,
    /// for a manual track over it to start from.
    pub fn around_gap(&self, problem: &Problem) -> (Option<Rect>, Option<Rect>) {
        let (
            Some(preview),
            Problem::UnresolvedGap {
                tracks,
                first,
                last,
                ..
            },
        ) = (&self.clip.preview, problem)
        else {
            return (None, None);
        };
        let box_at = |k: Option<u64>| {
            let k = k.filter(|&k| k < preview.frames())?;
            let regions = preview.regions(k, &VideoEdits::default()).ok()?;
            regions
                .tracked
                .iter()
                .find(|r| tracks.contains(&r.track))
                .map(|r| r.bbox)
        };
        (box_at(first.checked_sub(1)), box_at(last.checked_add(1)))
    }
}

/// A manual track's box at `k`, cut to the frame. Unlike `ManualTrack::box_at` it needs no
/// checked track: keyframes out of order give no box.
pub fn manual_box(track: &ManualTrack, k: FrameIndex, (w, h): (f32, f32)) -> Option<Rect> {
    let r = track.rect_at(k)?;
    crate::draft::clamp(r, Some((w, h)))
}

pub fn time(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// The frame with its boxes over the timeline; returns whether the canvas or timeline holds focus.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ui(
    ui: &mut egui::Ui,
    tr: &Translator,
    editor: &mut VideoEditor,
    controls: &mut crate::editor::ViewControls,
    tool: &mut CanvasTool,
    prev_hovered: Option<Pick>,
    next_hovered: &mut Option<Pick>,
    draft: &mut Draft,
    tracks: &[TrackSummary],
    open: bool,
    help: &mut bool,
    suppress_focus: bool,
) -> bool {
    let ctx = ui.ctx().clone();
    editor.clip.take(&ctx);
    if let Some(e) = &editor.clip.error {
        ui.colored_label(
            ui.visuals().error_fg_color,
            tr.with(
                "editor-video-unreadable",
                &[("error", FluentValue::from(e.as_str()))],
            ),
        );
        return false;
    }
    let Some(preview) = editor.clip.preview.clone() else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr.get("editor-video-loading"));
        });
        return false;
    };
    let (w, h) = preview.size();
    let size = egui::vec2(w as f32, h as f32);
    if editor.clip.playing
        && let Some(shown) = &editor.clip.shown
    {
        editor.at = shown.frame;
        editor.ensure_playhead_visible(preview.frames());
    }
    ui.spacing_mut().item_spacing.y = 0.;
    let lane_rows: usize = editor.lanes.kinds.iter().map(|(_, n)| *n).sum::<usize>()
        + usize::from(!draft.doc.video.added_tracks.is_empty());
    let timeline_height = (62.0 + lane_rows.max(1) as f32 * 22.0).clamp(92.0, 156.0);
    let canvas_height = (ui.available_height() - timeline_height - PLAY_ROW_HEIGHT).max(120.0);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), canvas_height),
        egui::Sense::click_and_drag(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Canvas, true, tr.get("editor-video-canvas"))
    });
    let fit = (rect.width() / size.x).min(rect.height() / size.y) * 0.95;
    let ppp = ui.ctx().pixels_per_point();
    let fit = fit.min(8.0 / ppp);
    let mut view = editor.view.take().unwrap_or(View {
        scale: fit,
        center: (size / 2.0).to_pos2(),
    });
    let view = &mut view;
    controls.apply(view, size, fit, ppp);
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
    let to_frame = |v: &View, p: egui::Pos2| ((p - origin(v)) / v.scale).to_pos2();
    let to_screen = |v: &View, r: Rect| {
        egui::Rect::from_min_size(
            origin(v) + egui::vec2(r.x(), r.y()) * v.scale,
            egui::vec2(r.width(), r.height()) * v.scale,
        )
    };
    let zoom_at = |v: &mut View, factor: f32, at: egui::Pos2| {
        let fixed = to_frame(v, at);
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

    let at = editor.at;
    let bounds = (size.x, size.y);
    let tracked: Vec<TrackRegion> = editor.tracked().to_vec();
    let manual: Vec<(usize, Rect)> = draft
        .doc
        .video
        .added_tracks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| manual_box(t, at, bounds).map(|b| (i, b)))
        .collect();
    // Manual boxes over tracked ones, as a click picks them.
    let hit = |v: &View, p: egui::Pos2| -> Option<Pick> {
        let inside = |r: Rect| to_screen(v, r).expand(4.0).contains(p);
        manual
            .iter()
            .rev()
            .find(|(_, b)| inside(*b))
            .map(|(i, _)| Pick::Manual(*i))
            .or_else(|| {
                tracked
                    .iter()
                    .rev()
                    .find(|r| inside(r.bbox))
                    .map(|r| Pick::Track(r.track))
            })
    };
    let view_now = *view;
    let selected_handle =
        |v: &View, p: egui::Pos2, draft: &Draft| -> Option<(usize, Handle, Rect)> {
            let Some(Pick::Manual(i)) = draft.selected else {
                return None;
            };
            let (_, bbox) = manual.iter().find(|(idx, _)| *idx == i)?;
            hit_handle(to_screen(v, *bbox), p).map(|handle| (i, handle, *bbox))
        };
    let boxes_drawn = editor.boxes_drawn
        && !controls.preview
        && !(focused && ui.input(|i| i.key_down(egui::Key::M)));
    let pan_tool = *tool == CanvasTool::Pan;
    if response.clicked_by(egui::PointerButton::Primary)
        && let Some(p) = response.interact_pointer_pos()
    {
        editor.clip.stop();
        if boxes_drawn && !pan_tool {
            match hit(&view_now, p) {
                Some(Pick::Track(id)) if open => {
                    draft.toggle_track(id);
                    draft.selected = Some(Pick::Track(id));
                }
                picked => draft.selected = picked,
            }
        }
    }
    if response.drag_started()
        && let Some(p) = ui.input(|i| i.pointer.press_origin())
    {
        let playing = editor.clip.playing;
        editor.clip.stop();
        let middle = ui.input(|i| i.pointer.middle_down() || i.pointer.secondary_down());
        editor.drag = Some(
            if middle || pan_tool || !open || (!boxes_drawn && !playing) {
                Drag::Panning
            } else if boxes_drawn
                && let Some((track, handle, original)) = selected_handle(&view_now, p, draft)
            {
                draft.begin_gesture();
                Drag::Resizing {
                    track,
                    handle,
                    original,
                }
            } else {
                match hit(&view_now, p).filter(|_| boxes_drawn) {
                    Some(Pick::Manual(i)) => {
                        draft.selected = Some(Pick::Manual(i));
                        draft.begin_gesture();
                        Drag::Moving {
                            track: i,
                            last: to_frame(&view_now, p),
                        }
                    }
                    _ => Drag::Adding {
                        from: to_frame(&view_now, p),
                        to: to_frame(&view_now, p),
                    },
                }
            },
        );
    }
    if response.dragged()
        && let Some(p) = response.interact_pointer_pos()
    {
        let now = to_frame(view, p);
        match &mut editor.drag {
            Some(Drag::Adding { to, .. }) => *to = now,
            Some(Drag::Moving { track, last }) => {
                let delta = now - *last;
                *last = now;
                let track = *track;
                draft.gesture(|doc, b| {
                    Draft::shift_track(doc, track, at, (delta.x, delta.y), b);
                });
            }
            Some(Drag::Resizing {
                track,
                handle,
                original,
            }) => {
                let (track, handle, original) = (*track, *handle, *original);
                if let Some(resized) = resize_rect(original, handle, now) {
                    draft.gesture(|doc, b| {
                        Draft::set_track_rect(doc, track, at, resized, b);
                    });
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
                    draft.add_track(at, area);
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
        && let Some(p) = response.hover_pos()
    {
        let hovered_pick = hit(&view_now, p);
        if !pan_tool {
            *next_hovered = hovered_pick;
        }
        let icon = if !open || pan_tool {
            egui::CursorIcon::Grab
        } else if let Some((_, handle, _)) = selected_handle(&view_now, p, draft) {
            handle.cursor()
        } else {
            match hovered_pick {
                Some(Pick::Manual(_)) => egui::CursorIcon::Grab,
                Some(Pick::Track(_)) => egui::CursorIcon::PointingHand,
                _ => egui::CursorIcon::Crosshair,
            }
        };
        ui.ctx().set_cursor_icon(icon);
    }

    if focused {
        if controls.preview
            && !*help
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            controls.preview = false;
        }
        let canvas = Canvas {
            fit,
            size,
            open: open && boxes_drawn,
        };
        keys(
            ui,
            editor,
            tool,
            draft,
            view,
            &canvas,
            (&tracked, &manual),
            help,
        );
        editor.holding_mask = ui.input(|i| i.key_down(egui::Key::M));
    } else {
        editor.holding_mask = false;
    }
    // What to show is asked for once this frame's input has moved or changed it.
    if editor.clip.playing {
        controls.preview = false;
    }
    let masking = (controls.preview || editor.holding_mask) && !editor.clip.playing;
    if !editor.clip.playing {
        if masking {
            editor.clip.show_masked(editor.at, &draft.doc.video);
        } else {
            editor.clip.show(editor.at);
        }
    }
    let at = editor.at;
    let tracked: Vec<TrackRegion> = editor.tracked().to_vec();
    let manual: Vec<(usize, Rect)> = draft
        .doc
        .video
        .added_tracks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| manual_box(t, at, bounds).map(|b| (i, b)))
        .collect();

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Palette::of(ui).canvas);
    let view = *view;
    editor.view = Some(view);
    let frame_rect = to_screen(
        &view,
        Rect::new(0.0, 0.0, size.x, size.y).expect("a video has a size"),
    );
    let shown = editor.clip.shown.as_ref().filter(|shown| {
        editor.clip.playing
            || (!masking && !shown.masked)
            || (masking
                && shown.masked
                && shown.frame == at
                && editor.clip.shown_with_edits(&draft.doc.video))
    });
    if let Some(shown) = shown {
        painter.image(
            shown.texture.id(),
            frame_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
    let showing_masked = shown.is_some_and(|s| s.masked);
    if editor.clip.is_waiting() || (shown.is_none() && editor.clip.frame_error.is_none()) {
        painter.text(
            rect.right_top() + egui::vec2(-8.0, 8.0),
            egui::Align2::RIGHT_TOP,
            tr.get("editor-video-decoding"),
            egui::FontId::proportional(12.0),
            ui.visuals().weak_text_color(),
        );
    }
    if let Some(e) = &editor.clip.frame_error {
        painter.text(
            rect.left_bottom() + egui::vec2(8.0, -8.0),
            egui::Align2::LEFT_BOTTOM,
            tr.with(
                "editor-video-frame-failed",
                &[("error", FluentValue::from(e.as_str()))],
            ),
            egui::FontId::proportional(13.0),
            ui.visuals().error_fg_color,
        );
    }
    editor.boxes_drawn = !masking && !editor.clip.playing && shown.is_some_and(|s| s.frame == at);
    if !editor.boxes_drawn {
        if showing_masked {
            crate::editor::preview_badge(&painter, rect, tr);
        }
    } else {
        let p = *Palette::of(ui);
        let active_hover = next_hovered.or(prev_hovered);
        for r in &tracked {
            let mark = if draft.is_track_excluded(r.track) {
                Mark::Unmasked
            } else {
                Mark::Masked
            };
            let selected = draft.selected == Some(Pick::Track(r.track));
            let hovered = active_hover == Some(Pick::Track(r.track));
            let screen = to_screen(&view, r.bbox);
            paint_mark(&painter, screen, mark, selected, hovered, &p);
            if let Some(index) = tracks.iter().position(|track| track.id == r.track) {
                crate::editor::selection_number(&painter, screen, index, selected || hovered, &p);
            }
        }
        for (i, b) in &manual {
            let keyframe = draft.doc.video.added_tracks[*i]
                .keyframes
                .iter()
                .any(|k| k.frame == at);
            let mark = if keyframe {
                Mark::Masked
            } else {
                Mark::Between
            };
            let selected = draft.selected == Some(Pick::Manual(*i));
            let hovered = active_hover == Some(Pick::Manual(*i));
            let screen = to_screen(&view, *b);
            paint_mark(&painter, screen, mark, selected, hovered, &p);
            if selected && open {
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
    }

    play_row(ui, tr, editor, controls, draft, &preview, help);
    let timeline_focused = timeline(
        ui,
        tr,
        editor,
        draft,
        tracks,
        &preview,
        open,
        timeline_height,
    );
    response.has_focus() || timeline_focused
}

/// What the keys need of the canvas: the scale that fits the frame, the frame's size, and
/// whether the item can still be edited or approved.
struct Canvas {
    fit: f32,
    size: egui::Vec2,
    open: bool,
}

/// The canvas's keys.
#[allow(clippy::too_many_arguments)]
fn keys(
    ui: &egui::Ui,
    editor: &mut VideoEditor,
    tool: &mut CanvasTool,
    draft: &mut Draft,
    view: &mut View,
    &Canvas { fit, size, open }: &Canvas,
    (tracked, manual): (&[TrackRegion], &[(usize, Rect)]),
    help: &mut bool,
) {
    let frames = draft.frames();
    let second = draft.second();
    let ppp = ui.ctx().pixels_per_point();
    let events = ui.input(|i| i.events.clone());
    for event in events {
        match event {
            egui::Event::Text(t) if t == "[" || t == "]" => {
                if let Some((problem, first)) = gap_from(draft, editor.at, t == "]") {
                    draft.selected = Some(Pick::Problem(problem));
                    editor.seek(first, frames);
                }
            }
            egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers: m,
                ..
            } => {
                let step = if m.shift { 10.0 } else { 1.0 };
                match key {
                    egui::Key::Escape if !repeat && *help => *help = false,
                    egui::Key::Escape if !repeat => draft.selected = None,
                    egui::Key::H if !repeat && !m.command && !m.alt => *tool = tool.toggled(),
                    egui::Key::Space if !repeat => editor.toggle_playback(draft),
                    egui::Key::Tab => draft.selected = cycle(draft, tracked, manual, !m.shift),
                    egui::Key::Enter if !repeat && open && !m.command => {
                        if let Some(Pick::Track(id)) = draft.selected {
                            draft.toggle_track(id);
                        }
                    }
                    egui::Key::Delete | egui::Key::Backspace if !repeat && open => {
                        if let Some(Pick::Manual(i)) = draft.selected {
                            draft.remove_track(i);
                        }
                    }
                    egui::Key::ArrowLeft
                    | egui::Key::ArrowRight
                    | egui::Key::ArrowUp
                    | egui::Key::ArrowDown
                        if m.alt =>
                    {
                        let (dx, dy) = match key {
                            egui::Key::ArrowLeft => (-step, 0.0),
                            egui::Key::ArrowRight => (step, 0.0),
                            egui::Key::ArrowUp => (0.0, -step),
                            _ => (0.0, step),
                        };
                        if let (Some(Pick::Manual(i)), true) = (draft.selected, open) {
                            let at = editor.at;
                            editor.clip.stop();
                            if m.command {
                                draft.change(|doc, b| Draft::grow_track(doc, i, at, (dx, dy), b));
                            } else {
                                draft.change(|doc, b| Draft::shift_track(doc, i, at, (dx, dy), b));
                            }
                        }
                    }
                    egui::Key::ArrowLeft => {
                        let by = if m.shift { second } else { 1 };
                        editor.seek(editor.at.saturating_sub(by), frames);
                    }
                    egui::Key::ArrowRight => {
                        let by = if m.shift { second } else { 1 };
                        editor.seek(editor.at.saturating_add(by), frames);
                    }
                    egui::Key::Home => editor.seek(0, frames),
                    egui::Key::End => editor.seek(frames.saturating_sub(1), frames),
                    egui::Key::Plus | egui::Key::Equals => view.zoom(2.0, fit, ppp),
                    egui::Key::Minus => view.zoom(0.5, fit, ppp),
                    egui::Key::Num0 => {
                        *view = View {
                            scale: fit,
                            center: (size / 2.0).to_pos2(),
                        };
                    }
                    egui::Key::Num1 => {
                        let factor = 1.0 / ppp / view.scale;
                        view.zoom(factor, fit, ppp);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn gap_from(draft: &Draft, at: FrameIndex, forward: bool) -> Option<(usize, FrameIndex)> {
    let mut gaps: Vec<(FrameIndex, usize)> = draft
        .problems()
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match p {
            Problem::UnresolvedGap { first, .. } => Some((*first, i)),
            _ => None,
        })
        .collect();
    gaps.sort_unstable();
    let pick = if forward {
        gaps.iter().find(|(f, _)| *f > at).or(gaps.first())
    } else {
        gaps.iter().rev().find(|(f, _)| *f < at).or(gaps.last())
    };
    pick.map(|&(first, i)| (i, first))
}

/// The next (or previous) box in the frame a Tab selects: tracked boxes, then manual ones.
fn cycle(
    draft: &Draft,
    tracked: &[TrackRegion],
    manual: &[(usize, Rect)],
    forward: bool,
) -> Option<Pick> {
    let mut picks: Vec<Pick> = tracked.iter().map(|r| Pick::Track(r.track)).collect();
    picks.extend(manual.iter().map(|(i, _)| Pick::Manual(*i)));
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

/// Play or stop, where playback is, whether it shows the masked result, and the way to every
/// shortcut.
fn play_row(
    ui: &mut egui::Ui,
    tr: &Translator,
    editor: &mut VideoEditor,
    controls: &mut crate::editor::ViewControls,
    draft: &Draft,
    preview: &Preview,
    help: &mut bool,
) {
    let p = *Palette::of(ui);
    let frames = preview.frames();
    let compact = ui.available_width() < 680.;
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(if compact { 10 } else { 16 }, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = if compact { 3. } else { 7. };
                if style::toolbar_icon(
                    ui,
                    &tr.get("editor-frame-previous"),
                    editor.at > 0,
                    style::icon::previous,
                )
                .clicked()
                {
                    editor.seek(editor.at.saturating_sub(1), frames);
                    editor.request_focus();
                }
                let (label, draw): (String, fn(&egui::Painter, egui::Rect, egui::Color32)) =
                    if editor.clip.playing {
                        (tr.get("editor-video-stop"), style::icon::stop)
                    } else {
                        (tr.get("editor-video-play"), style::icon::play)
                    };
                if style::toolbar_icon(ui, &label, true, draw).clicked() {
                    editor.toggle_playback(draft);
                    editor.request_focus();
                }
                if style::toolbar_icon(
                    ui,
                    &tr.get("editor-frame-next"),
                    editor.at + 1 < frames,
                    style::icon::next,
                )
                .clicked()
                {
                    editor.seek(editor.at + 1, frames);
                    editor.request_focus();
                }
                let mut job = egui::text::LayoutJob::default();
                let font = egui::FontId::proportional(13.0);
                job.append(
                    &time(preview.seconds(editor.at)),
                    0.0,
                    egui::TextFormat::simple(font.clone(), p.text),
                );
                let total = tr.with(
                    "editor-video-total",
                    &[
                        (
                            "total",
                            FluentValue::from(time(preview.seconds(frames.saturating_sub(1)))),
                        ),
                        ("frame", FluentValue::from(editor.at)),
                    ],
                );
                job.append(
                    &format!(" {total}"),
                    0.0,
                    egui::TextFormat::simple(font, p.secondary),
                );
                let shortcuts = tr.get("editor-shortcuts");
                let playback = tr.get("editor-video-masked");
                let zoom_reserve = if compact { 0. } else { 92. };
                let reserve = style::text_width(ui, &playback)
                    + ui.spacing().icon_width
                    + ui.spacing().icon_spacing
                    + zoom_reserve
                    + if compact {
                        style::SMALL_BUTTON_HEIGHT + 16.
                    } else {
                        style::small_width(ui, &shortcuts) + 84.
                    };
                let width = (ui.available_width() - reserve).max(65.);
                let full = job.text.clone();
                ui.allocate_ui_with_layout(
                    egui::vec2(width, style::BUTTON_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(egui::Label::new(job).truncate()).on_hover_text(full);
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let link = if compact {
                        style::icon_button(ui, &shortcuts, style::icon::help)
                    } else {
                        style::small(ui, &shortcuts, true)
                    };
                    if link.clicked() {
                        *help = !*help;
                    }
                    if !compact {
                        let m_button = style::small(ui, "M", !controls.preview)
                            .on_hover_text(tr.get("editor-video-hold-mask"));
                        if m_button.clicked() {
                            editor.clip.stop();
                            controls.preview = !controls.preview;
                            editor.request_focus();
                        }
                        if style::toolbar_icon(
                            ui,
                            &tr.get("timeline-zoom-in"),
                            editor.timeline_zoom < (frames as f32).min(16.0),
                            style::icon::plus,
                        )
                        .clicked()
                        {
                            editor.set_timeline_zoom(editor.timeline_zoom * 2.0, frames);
                        }
                        let zoom_label = format!("{}x", editor.timeline_zoom as u32);
                        if style::small(ui, &zoom_label, true)
                            .on_hover_text(tr.get("timeline-zoom-reset"))
                            .clicked()
                        {
                            editor.set_timeline_zoom(1.0, frames);
                        }
                        if style::toolbar_icon(
                            ui,
                            &tr.get("timeline-zoom-out"),
                            editor.timeline_zoom > 1.01,
                            style::icon::minus,
                        )
                        .clicked()
                        {
                            editor.set_timeline_zoom(editor.timeline_zoom / 2.0, frames);
                        }
                    }
                    let (sep, _) =
                        ui.allocate_exact_size(egui::vec2(1.0, 14.0), egui::Sense::hover());
                    ui.painter().vline(
                        sep.center().x,
                        sep.y_range(),
                        egui::Stroke::new(1.0, p.separator),
                    );
                    if ui
                        .add(style::Check::new(&mut editor.masked_playback, playback))
                        .changed()
                        && editor.clip.playing
                    {
                        editor.clip.stop();
                        editor.toggle_playback(draft);
                    }
                });
            });
        });
}

/// What a click on the timeline lands on.
enum Hit {
    Gap(usize),
    Manual(usize),
    Track(usize),
}

/// The ruler, each kind's tracks in rows, the drawn tracks with their keyframes, the gaps across
/// them and the frame under review. A click moves to its frame and selects what is under it.
#[allow(clippy::too_many_arguments)]
fn timeline(
    ui: &mut egui::Ui,
    tr: &Translator,
    editor: &mut VideoEditor,
    draft: &mut Draft,
    tracks: &[TrackSummary],
    preview: &Preview,
    open: bool,
    timeline_height: f32,
) -> bool {
    let p = *Palette::of(ui);
    let frames = preview.frames();
    let whole = ui.available_rect_before_wrap();
    ui.painter().hline(
        whole.x_range(),
        whole.top(),
        egui::Stroke::new(1.0, p.faint_line),
    );
    let outer = egui::Rect::from_min_size(
        whole.min + egui::vec2(20.0, 6.0),
        egui::vec2(whole.width() - 40.0, timeline_height - 14.0),
    );
    ui.allocate_rect(
        egui::Rect::from_min_size(whole.min, egui::vec2(whole.width(), timeline_height)),
        egui::Sense::hover(),
    );
    let names = [
        kind_name(DetectionKind::Face, tr),
        kind_name(DetectionKind::Plate, tr),
        tr.get("editor-kind-drawn"),
    ];
    let gutter = names
        .into_iter()
        .map(|name| {
            ui.painter()
                .layout_no_wrap(
                    name,
                    egui::FontId::proportional(LANE_NAME_SIZE),
                    p.secondary,
                )
                .size()
                .x
                + 8.0
        })
        .fold(GUTTER, f32::max);
    let ruler_height = 23.0;

    let manual_spans: Vec<(u64, u64)> = draft
        .doc
        .video
        .added_tracks
        .iter()
        .map(|t| (t.first, t.last))
        .collect();
    let manual_rows = lanes::pack(&manual_spans);
    let manual_count = manual_rows.iter().max().map_or(0, |r| r + 1);
    let mut groups: Vec<(String, usize)> = editor
        .lanes
        .kinds
        .iter()
        .map(|&(kind, n)| (kind_name(kind, tr), n))
        .collect();
    if manual_count > 0 {
        groups.push((tr.get("editor-kind-drawn"), manual_count));
    }
    let rows: usize = groups.iter().map(|(_, n)| n).sum();
    let group_gap = 8.0;
    let lane_gap = 3.0;
    let lanes_view = egui::Rect::from_min_max(
        egui::pos2(outer.left(), outer.top() + ruler_height),
        outer.max,
    );
    let room = lanes_view.height() - lane_gap - group_gap * groups.len().saturating_sub(1) as f32;
    let row_height = (room / rows.max(1) as f32 - lane_gap).clamp(6.0, 18.0);
    let row_step = row_height + lane_gap;
    let mut group_offsets = Vec::new();
    let mut rel_top = lane_gap;
    for (_, n) in &groups {
        group_offsets.push(rel_top);
        rel_top += *n as f32 * row_step + group_gap;
    }
    let content_height = (rel_top - group_gap).max(lanes_view.height());
    let width = lane_width(lanes_view, content_height, &ui.spacing().scroll);
    let ruler = egui::Rect::from_min_size(
        egui::pos2(outer.left() + gutter.min(width - 1.0), outer.top()),
        egui::vec2((width - gutter).max(1.0), ruler_height),
    );
    let frames_f = frames.max(1) as f32;
    let visible_span = 1.0 / editor.timeline_zoom.max(1.0);
    let max_start = (1.0 - visible_span).max(0.0);
    editor.timeline_start = editor.timeline_start.clamp(0.0, max_start);
    let start_f = editor.timeline_start * frames_f;
    let span_f = (visible_span * frames_f).max(1.0);
    let x_of = |k: f32| ruler.left() + ((k - start_f) / span_f) * ruler.width();
    let frame_at = |x: f32| {
        ((start_f + ((x - ruler.left()) / ruler.width().max(1.0)) * span_f)
            .floor()
            .max(0.0) as u64)
            .min(frames.saturating_sub(1))
    };

    // Ruler stays pinned above the scrollable lanes.
    let ruler_painter = ui.painter_at(ruler);
    let response = ui
        .interact(
            ruler,
            ui.make_persistent_id("timeline-ruler"),
            egui::Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() && editor.timeline_zoom > 1.01 {
        let scroll_x = ui.input(|i| i.smooth_scroll_delta().x);
        if scroll_x.abs() > 0.1 {
            editor.timeline_start = (editor.timeline_start
                - scroll_x / ruler.width().max(1.0) * visible_span)
                .clamp(0.0, max_start);
        }
    }
    if let Some(pointer) = response.interact_pointer_pos()
        && (response.clicked() || response.dragged())
    {
        editor.seek(frame_at(pointer.x), frames);
        editor.request_focus();
    }
    if let Some(at) = response.hover_pos() {
        let k = frame_at(at.x);
        response.on_hover_text(time(preview.seconds(k)));
        ruler_painter.vline(at.x, ruler.y_range(), egui::Stroke::new(1., p.secondary));
    }
    let total = preview.seconds(frames.saturating_sub(1));
    let visible_seconds = total * f64::from(visible_span);
    let start_seconds = total * f64::from(editor.timeline_start);
    let step = ruler_step(visible_seconds, ruler.width());
    let mut s = (start_seconds / step).floor() * step;
    while s <= start_seconds + visible_seconds + step * 0.5 && s <= total + f64::EPSILON {
        let x = x_of((s / total.max(f64::EPSILON) * frames.saturating_sub(1) as f64) as f32);
        if x >= ruler.left() - 2.0 && x <= ruler.right() + 2.0 {
            ruler_painter.vline(
                x,
                ruler.bottom() - 6. ..=ruler.bottom(),
                egui::Stroke::new(1., p.border),
            );
            ruler_painter.text(
                egui::pos2(x + 4.0, ruler.center().y),
                egui::Align2::LEFT_CENTER,
                ruler_label(s),
                egui::FontId::proportional(10.0),
                p.secondary,
            );
        }
        s += step;
    }

    let mut focused = false;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(lanes_view)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("timeline-lanes")
                .auto_shrink(false)
                .show(ui, |ui| {
                    let (area, _) = ui.allocate_exact_size(
                        egui::vec2(width, content_height),
                        egui::Sense::hover(),
                    );
                    let rect = egui::Rect::from_x_y_ranges(
                        ruler.left()..=ruler.right(),
                        area.top()..=area.bottom(),
                    );
                    let response = ui
                        .interact(
                            rect,
                            ui.make_persistent_id("timeline"),
                            egui::Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    response.widget_info(|| {
                        egui::WidgetInfo::slider(true, editor.at as f64, tr.get("editor-timeline"))
                    });
                    focused = response.has_focus();
                    let span = |first: u64, last: u64, top: f32, height: f32| {
                        egui::Rect::from_min_max(
                            egui::pos2(x_of(first as f32), top),
                            egui::pos2(
                                x_of((last + 1) as f32).max(x_of(first as f32) + MIN_BAR_WIDTH),
                                top + height,
                            ),
                        )
                    };
                    let group_tops: Vec<f32> =
                        group_offsets.iter().map(|&o| area.top() + o).collect();
                    let track_tops: Vec<f32> = editor
                        .lanes
                        .rows
                        .iter()
                        .map(|&(kind, row)| group_tops[kind] + row as f32 * row_step)
                        .collect();
                    let track_top = |i: usize| track_tops[i];
                    let manual_top =
                        |i: usize| group_tops[groups.len() - 1] + manual_rows[i] as f32 * row_step;
                    let band =
                        |first: u64, last: u64| span(first, last, area.top(), content_height);

                    let hit = |pos: egui::Pos2, draft: &Draft| -> Option<Hit> {
                        let near = |r: egui::Rect| r.expand2(egui::vec2(3.0, 1.0)).contains(pos);
                        if let Some(i) = (0..manual_spans.len()).find(|&i| {
                            let (f, l) = manual_spans[i];
                            near(span(f, l, manual_top(i), row_height))
                        }) {
                            return Some(Hit::Manual(i));
                        }
                        if let Some(i) = (0..tracks.len()).find(|&i| {
                            near(span(
                                tracks[i].first,
                                tracks[i].last,
                                track_top(i),
                                row_height,
                            ))
                        }) {
                            return Some(Hit::Track(i));
                        }
                        draft
                            .problems()
                            .iter()
                            .enumerate()
                            .find_map(|(i, pr)| match pr {
                                Problem::UnresolvedGap { first, last, .. }
                                    if near(band(*first, *last)) =>
                                {
                                    Some(Hit::Gap(i))
                                }
                                _ => None,
                            })
                    };

                    let trim_hit = |pos: egui::Pos2| -> Option<TimelineDrag> {
                        if !open {
                            return None;
                        }
                        let edge_tol = 6.0;
                        for (i, &(f, l)) in manual_spans.iter().enumerate() {
                            let r = span(f, l, manual_top(i), row_height);
                            if pos.y >= r.top() - 2.0 && pos.y <= r.bottom() + 2.0 {
                                let left = (pos.x - r.left()).abs();
                                let right = (pos.x - r.right()).abs();
                                if left.min(right) <= edge_tol {
                                    return Some(if left <= right {
                                        TimelineDrag::TrimStart(i)
                                    } else {
                                        TimelineDrag::TrimEnd(i)
                                    });
                                }
                            }
                        }
                        None
                    };
                    if response.hovered() {
                        if editor.timeline_zoom > 1.01 {
                            let scroll_x = ui.input(|i| i.smooth_scroll_delta().x);
                            if scroll_x.abs() > 0.1 {
                                editor.timeline_start = (editor.timeline_start
                                    - scroll_x / ruler.width().max(1.0) * visible_span)
                                    .clamp(0.0, max_start);
                            }
                        }
                        if let Some(pos) = response.hover_pos()
                            && trim_hit(pos).is_some()
                        {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        }
                    }
                    if response.drag_started()
                        && let Some(pos) = ui.input(|i| i.pointer.press_origin())
                        && let Some(trim) = trim_hit(pos)
                    {
                        draft.begin_gesture();
                        let (i, frame) = match trim {
                            TimelineDrag::TrimStart(i) => (i, manual_spans[i].0),
                            TimelineDrag::TrimEnd(i) => (i, manual_spans[i].1),
                        };
                        draft.selected = Some(Pick::Manual(i));
                        // The end handle is drawn after the last frame, and short bars
                        // are widened. Keep the grabbed point aligned to the frame center.
                        let offset = x_of(frame as f32 + 0.5) - pos.x;
                        editor.timeline_drag = Some((trim, offset));
                    }
                    if let Some((trim, offset)) = editor.timeline_drag {
                        if response.dragged()
                            && let Some(at) = response.interact_pointer_pos()
                        {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            let k = frame_at(at.x + offset);
                            match trim {
                                TimelineDrag::TrimStart(i) => {
                                    draft.drag_trim(i, k, true);
                                }
                                TimelineDrag::TrimEnd(i) => {
                                    draft.drag_trim(i, k, false);
                                }
                            }
                            editor.seek(k, frames);
                        }
                        if response.drag_stopped() {
                            draft.end_gesture();
                            editor.timeline_drag = None;
                        }
                    } else if let Some(at) = response.interact_pointer_pos()
                        && (response.clicked() || response.dragged())
                    {
                        let k = frame_at(at.x);
                        let picked = if response.clicked() {
                            hit(at, draft)
                        } else {
                            None
                        };
                        match picked {
                            Some(Hit::Gap(i)) => {
                                draft.selected = Some(Pick::Problem(i));
                                editor.seek(k, frames);
                            }
                            Some(Hit::Manual(i)) => {
                                draft.selected = Some(Pick::Manual(i));
                                let t = &draft.doc.video.added_tracks[i];
                                editor.seek(k.clamp(t.first, t.last), frames);
                            }
                            Some(Hit::Track(i)) => {
                                let t = &tracks[i];
                                draft.selected = Some(Pick::Track(t.id));
                                editor.seek(k.clamp(t.first, t.last), frames);
                            }
                            None => editor.seek(k, frames),
                        }
                    }
                    if !behind_modal(ui, &response) && response.has_focus() {
                        let (left, right) = ui.input(|i| {
                            (
                                i.key_pressed(egui::Key::ArrowLeft),
                                i.key_pressed(egui::Key::ArrowRight),
                            )
                        });
                        if left {
                            editor.seek(editor.at.saturating_sub(1), frames);
                        }
                        if right {
                            editor.seek(editor.at + 1, frames);
                        }
                    }

                    let labels = ui.painter_at(area);
                    let painter = &ui.painter_at(rect);
                    for ((label, _), &top) in groups.iter().zip(&group_tops) {
                        let track =
                            egui::Rect::from_x_y_ranges(ruler.x_range(), top..=top + row_height);
                        painter.rect_filled(track, 3, p.empty);
                        labels.text(
                            egui::pos2(area.left(), top + row_height / 2.0),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::proportional(LANE_NAME_SIZE),
                            p.secondary,
                        );
                    }
                    for (i, problem) in draft.problems().iter().enumerate() {
                        if let Problem::UnresolvedGap { first, last, .. } = problem {
                            let open = draft.doc.resolutions[i] == Resolution::Unresolved;
                            let color = if open { p.needs_review } else { p.border };
                            let r = band(*first, *last);
                            hatch(painter, r, color);
                            let width = if draft.selected == Some(Pick::Problem(i)) {
                                2.0
                            } else {
                                1.0
                            };
                            let edge = egui::Stroke::new(width, color);
                            painter.vline(r.left(), r.y_range(), edge);
                            painter.vline(r.right(), r.y_range(), edge);
                        }
                    }
                    let ring = |r: egui::Rect| {
                        painter.rect_stroke(
                            r,
                            3,
                            egui::Stroke::new(1.5, p.focus),
                            egui::StrokeKind::Outside,
                        );
                    };
                    for (i, t) in tracks.iter().enumerate() {
                        let r = span(t.first, t.last, track_top(i), row_height);
                        if draft.is_track_excluded(t.id) {
                            dashed(painter, r.shrink(0.75), egui::Stroke::new(1.5, p.secondary));
                        } else if t.low_confidence {
                            painter.rect_filled(r, 3, p.separator);
                            dashed(painter, r.shrink(0.75), egui::Stroke::new(1.5, p.secondary));
                        } else {
                            painter.rect_filled(r, 3, p.track);
                        }
                        if draft.selected == Some(Pick::Track(t.id)) {
                            ring(r);
                        }
                    }
                    for (i, t) in draft.doc.video.added_tracks.iter().enumerate() {
                        let r = span(t.first, t.last, manual_top(i), row_height);
                        painter.rect_filled(r, 3, p.manual);
                        if draft.selected == Some(Pick::Manual(i)) {
                            ring(r);
                        }
                        for k in &t.keyframes {
                            let c = egui::pos2(x_of(k.frame as f32 + 0.5), r.center().y);
                            let d = (row_height / 2.0).min(5.0);
                            painter.add(egui::Shape::convex_polygon(
                                vec![
                                    c + egui::vec2(0.0, -d),
                                    c + egui::vec2(d, 0.0),
                                    c + egui::vec2(0.0, d),
                                    c + egui::vec2(-d, 0.0),
                                ],
                                p.window,
                                egui::Stroke::new(1.5, p.text),
                            ));
                        }
                    }
                    let x = x_of(editor.at as f32 + 0.5);
                    painter.vline(x, area.y_range(), egui::Stroke::new(2.0, p.focus));
                });
        },
    );
    let x = x_of(editor.at as f32 + 0.5);
    ruler_painter.vline(x, ruler.y_range(), egui::Stroke::new(2.0, p.focus));
    let top = egui::pos2(x, ruler.top());
    ruler_painter.add(egui::Shape::convex_polygon(
        vec![
            top - egui::vec2(5., 0.),
            top + egui::vec2(5., 0.),
            top + egui::vec2(0., 6.),
        ],
        p.focus,
        egui::Stroke::NONE,
    ));
    if focused {
        ui.painter_at(outer.expand(4.0)).rect_stroke(
            outer.expand(1.0),
            style::BUTTON_RADIUS,
            egui::Stroke::new(1.5, p.text),
            egui::StrokeKind::Outside,
        );
    }
    focused
}

fn lane_width(
    lanes_view: egui::Rect,
    content_height: f32,
    scroll: &egui::style::ScrollStyle,
) -> f32 {
    let width = lanes_view.width();
    if content_height > lanes_view.height() {
        // Floating scrollbars still occupy this space when expanded.
        (width - scroll.bar_width - scroll.bar_inner_margin - scroll.bar_outer_margin).max(1.0)
    } else {
        width.max(1.0)
    }
}

/// Room at the timeline's left for each row group's name, unless a name needs more.
const GUTTER: f32 = 70.0;
const LANE_NAME_SIZE: f32 = 11.0;
/// A track only a frame or two long still shows as a bar, not a hairline.
const MIN_BAR_WIDTH: f32 = 6.0;

/// Seconds between the ruler's marks: the shortest of a few round steps that leaves room for
/// the labels.
fn ruler_step(total: f64, width: f32) -> f64 {
    const STEPS: [f64; 10] = [1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0];
    let per_second = width as f64 / total.max(1.0);
    STEPS
        .into_iter()
        .find(|s| s * per_second >= 60.0)
        .unwrap_or(STEPS[STEPS.len() - 1])
}

fn ruler_label(seconds: f64) -> String {
    let whole = seconds.round() as u64;
    if whole < 60 {
        format!("{whole}s")
    } else {
        format!("{}:{:02}", whole / 60, whole % 60)
    }
}

/// Diagonal stripes over a light wash of `color`, as a gap no track covers is marked.
fn hatch(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    painter.rect_filled(rect, 0.0, color.gamma_multiply(0.12));
    let stroke = egui::Stroke::new(1.0, color.gamma_multiply(0.45));
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        painter.line_segment(
            [
                egui::pos2(x, rect.bottom()),
                egui::pos2(x + rect.height(), rect.top()),
            ],
            stroke,
        );
        x += 6.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflowing_lanes_reserve_the_full_scrollbar_width_even_when_floating() {
        let lanes = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 100.0));
        for scroll in [
            egui::style::ScrollStyle::solid(),
            egui::style::ScrollStyle::floating(),
        ] {
            assert_eq!(lane_width(lanes, lanes.height(), &scroll), lanes.width());
            let reserved = scroll.bar_width + scroll.bar_inner_margin + scroll.bar_outer_margin;
            assert_eq!(lane_width(lanes, 120.0, &scroll), lanes.width() - reserved);
        }
    }
}
