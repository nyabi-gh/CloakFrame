//! ByteTrack for one detection kind (P-2: faces and plates never share a track). Frames go in
//! one at a time and each comes back as which detection continues or starts which track, so a
//! track's boxes need not be held: only the live tracks are.

use crate::detection::FrameIndex;
use crate::geometry::{Point, Rect};

use super::assign::max_weight_matching;
use super::post::motion_too_fast;
use super::{Observation, TrackId, TrackerConfig};

const MIN_OBSERVATIONS_FOR_EXTENDED: u32 = 3;
const MAX_EXTENDED_SHIFT: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assignment {
    /// Index into the frame's detections.
    pub detection: usize,
    pub track: TrackId,
    /// The track's first box.
    pub started: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FrameUpdate {
    pub assigned: Vec<Assignment>,
    /// Tracks that ended before this frame and will not be continued.
    pub ended: Vec<TrackId>,
}

struct Live {
    id: TrackId,
    last: Rect,
    last_frame: FrameIndex,
    last_high_frame: FrameIndex,
    velocity: Point,
    observations: u32,
}

impl Live {
    /// The last box moved by the velocity, at most its longer side.
    fn predicted(&self, frame: FrameIndex) -> Rect {
        let dt = (frame - self.last_frame) as f32;
        let (mut sx, mut sy) = (self.velocity.x * dt, self.velocity.y * dt);
        let max_shift = self.last.width().max(self.last.height());
        let length = sx.hypot(sy);
        if length > max_shift {
            sx *= max_shift / length;
            sy *= max_shift / length;
        }
        let c = self.last.center();
        self.last.centered_at(Point {
            x: c.x + sx,
            y: c.y + sy,
        })
    }

    fn predicted_extended(&self, frame: FrameIndex) -> Option<Rect> {
        let dt = frame - self.last_frame;
        if dt < 2 || self.observations < MIN_OBSERVATIONS_FOR_EXTENDED {
            return None;
        }
        let scale = self.last.width().max(self.last.height());
        if scale <= 0.0 {
            return None;
        }
        let (sx, sy) = (self.velocity.x * dt as f32, self.velocity.y * dt as f32);
        let length = sx.hypot(sy);
        let c = self.last.center();
        (length > scale && length <= scale * MAX_EXTENDED_SHIFT).then(|| {
            self.last.centered_at(Point {
                x: c.x + sx,
                y: c.y + sy,
            })
        })
    }
}

pub struct ByteTracker {
    config: TrackerConfig,
    live: Vec<Live>,
    next_id: TrackId,
}

impl ByteTracker {
    /// New tracks are numbered from `first_id`, so trackers for several kinds can share one
    /// numbering.
    pub fn new(config: TrackerConfig, first_id: TrackId) -> Self {
        Self {
            config,
            live: Vec::new(),
            next_id: first_id,
        }
    }

    /// The number the next new track will get.
    pub fn next_id(&self) -> TrackId {
        self.next_id
    }

    /// `frame` must increase from call to call. `cut`: the frame starts a new scene, which ends
    /// every live track.
    pub fn update(
        &mut self,
        frame: FrameIndex,
        cut: bool,
        detections: &[Observation],
    ) -> FrameUpdate {
        let mut update = FrameUpdate::default();
        if cut {
            update.ended.extend(self.live.drain(..).map(|t| t.id));
        }
        let c = self.config;
        self.live.retain(|t| {
            let scale = t.last.width().max(t.last.height());
            let moving = scale > 0.0 && t.velocity.x.hypot(t.velocity.y) > c.coast_motion * scale;
            let coast = if moving {
                c.max_frames_since_high_moving
            } else {
                c.max_frames_since_high
            };
            let keep =
                frame - t.last_frame <= c.max_frames_lost && frame - t.last_high_frame <= coast;
            if !keep {
                update.ended.push(t.id);
            }
            keep
        });

        let mut high: Vec<usize> = Vec::new();
        let mut low: Vec<usize> = Vec::new();
        for (i, d) in detections.iter().enumerate() {
            if d.score >= c.high_score {
                high.push(i);
            } else if d.score >= c.low_score {
                low.push(i);
            }
        }
        // Give nearby confident detections priority over extrapolation across a gap.
        let mut unmatched: Vec<usize> = (0..self.live.len()).collect();
        self.match_pass(
            frame,
            &mut unmatched,
            &mut high,
            detections,
            false,
            &mut update,
        );
        self.match_pass(
            frame,
            &mut unmatched,
            &mut high,
            detections,
            true,
            &mut update,
        );
        self.match_pass(
            frame,
            &mut unmatched,
            &mut low,
            detections,
            false,
            &mut update,
        );
        for d in high {
            let id = self.next_id;
            self.next_id += 1;
            self.live.push(Live {
                id,
                last: detections[d].bbox,
                last_frame: frame,
                last_high_frame: frame,
                velocity: Point { x: 0.0, y: 0.0 },
                observations: 1,
            });
            update.assigned.push(Assignment {
                detection: d,
                track: id,
                started: true,
            });
        }
        update.assigned.sort_unstable_by_key(|a| a.detection);
        update
    }

    fn match_pass(
        &mut self,
        frame: FrameIndex,
        tracks: &mut Vec<usize>,
        candidates: &mut Vec<usize>,
        detections: &[Observation],
        extended: bool,
        update: &mut FrameUpdate,
    ) {
        if tracks.is_empty() || candidates.is_empty() {
            return;
        }
        let weights: Vec<Vec<Option<f32>>> = tracks
            .iter()
            .map(|&t| {
                let live = &self.live[t];
                let dt = frame - live.last_frame;
                let predicted = if extended {
                    live.predicted_extended(frame)
                } else {
                    Some(live.predicted(frame))
                };
                candidates
                    .iter()
                    .map(|&d| {
                        let bbox = detections[d].bbox;
                        let iou = predicted?.iou(&bbox);
                        let fits = iou >= self.config.iou
                            && !size_jump_too_large(&live.last, &bbox, dt)
                            && (!extended || !motion_too_fast(&live.last, &bbox, dt - 1));
                        fits.then_some(iou)
                    })
                    .collect()
            })
            .collect();
        let matches: Vec<_> = max_weight_matching(&weights)
            .into_iter()
            .map(|(r, k)| (tracks[r], candidates[k]))
            .collect();
        for &(t, d) in &matches {
            self.extend(t, frame, &detections[d]);
            update.assigned.push(Assignment {
                detection: d,
                track: self.live[t].id,
                started: false,
            });
        }
        tracks.retain(|u| matches.iter().all(|&(t, _)| t != *u));
        candidates.retain(|d| matches.iter().all(|&(_, m)| m != *d));
    }

    fn extend(&mut self, t: usize, frame: FrameIndex, detection: &Observation) {
        let live = &mut self.live[t];
        let dt = (frame - live.last_frame) as f32;
        if dt > 0.0 {
            let (from, to) = (live.last.center(), detection.bbox.center());
            let blend = self.config.velocity_blend;
            live.velocity = Point {
                x: live.velocity.x * (1.0 - blend) + (to.x - from.x) / dt * blend,
                y: live.velocity.y * (1.0 - blend) + (to.y - from.y) / dt * blend,
            };
        }
        live.last = detection.bbox;
        live.last_frame = frame;
        live.observations = live.observations.saturating_add(1);
        if detection.score >= self.config.high_score {
            live.last_high_frame = frame;
        }
    }

    /// Ends the live tracks.
    pub fn finish(self) -> Vec<TrackId> {
        self.live.into_iter().map(|t| t.id).collect()
    }
}

/// Whether `to` is too much larger or smaller than `from` to be the same subject `gap` frames on.
/// The allowance grows 5% a frame up to a cap (1.12.1 `sizeJumpTooLarge`).
pub(crate) fn size_jump_too_large(from: &Rect, to: &Rect, gap: FrameIndex) -> bool {
    if from.width() <= 0.0 || from.height() <= 0.0 || to.width() <= 0.0 || to.height() <= 0.0 {
        return true;
    }
    let slack = 1.0 + 0.05 * gap.saturating_sub(1) as f32;
    let dimension_limit = 2.4f32.min(1.6 * slack);
    let area_limit = 4.5f32.min(2.0 * slack * slack);
    let ratio = |a: f32, b: f32| (a / b).max(b / a);
    ratio(to.width(), from.width()) > dimension_limit
        || ratio(to.height(), from.height()) > dimension_limit
        || ratio(to.area(), from.area()) > area_limit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::Rational;
    use crate::tracking::post::interpolate_gaps;
    use crate::tracking::scene::SceneCuts;
    use crate::tracking::{PostProcessConfig, Track, TrackedBox, TrackingWindows};

    fn configs() -> (TrackerConfig, PostProcessConfig) {
        let (mut tracker, mut post) = (TrackerConfig::default(), PostProcessConfig::default());
        TrackingWindows::default().apply(Rational::new(30, 1).unwrap(), &mut tracker, &mut post);
        (tracker, post)
    }

    fn face(x: f32) -> Observation {
        Observation {
            bbox: Rect::from_parts(x, 0.0, 40.0, 40.0),
            score: 0.9,
            roll: None,
        }
    }

    fn assignment(detection: usize, track: TrackId, started: bool) -> Assignment {
        Assignment {
            detection,
            track,
            started,
        }
    }

    fn moving_track(config: TrackerConfig, speed: f32) -> ByteTracker {
        let mut tracker = ByteTracker::new(config, 0);
        for frame in 0..=10 {
            let update = tracker.update(frame, false, &[face(speed * frame as f32)]);
            assert_eq!(update.assigned, [assignment(0, 0, frame == 0)]);
        }
        tracker
    }

    #[test]
    fn a_steadily_moving_subject_reconnects_across_a_two_second_gap() {
        let (config, post) = configs();
        assert_eq!(config.max_frames_lost, 60);
        for speed in [2.0, 3.0, 4.0] {
            let mut tracker = ByteTracker::new(config, 0);
            let mut track = Track {
                id: 0,
                low_confidence: false,
                boxes: Vec::new(),
            };
            for frame in 0..=70 {
                if (11..70).contains(&frame) {
                    assert_eq!(tracker.update(frame, false, &[]), FrameUpdate::default());
                    continue;
                }
                let observation = face(speed * frame as f32);
                let update = tracker.update(frame, false, &[observation]);
                assert_eq!(
                    update.assigned,
                    [assignment(0, track.id, frame == 0)],
                    "{speed} px/frame at frame {frame}"
                );
                track.boxes.push(TrackedBox {
                    frame,
                    bbox: observation.bbox,
                    score: observation.score,
                    interpolated: false,
                    roll: None,
                });
            }
            assert_eq!(tracker.finish(), [track.id]);
            assert!(
                interpolate_gaps(
                    &mut track,
                    post.max_interpolation_gap,
                    &SceneCuts::default()
                )
                .is_empty()
            );
            assert_eq!(track.boxes.len(), 71);
            for (index, b) in track.boxes.iter().enumerate() {
                assert_eq!(b.frame, index as FrameIndex);
                assert_eq!(b.interpolated, (11..70).contains(&b.frame));
                assert!((b.bbox.x() - speed * b.frame as f32).abs() < 0.001);
                assert!((b.bbox.width() - 40.0).abs() < 0.001);
                assert_eq!(b.bbox.height(), 40.0);
            }
        }
    }

    #[test]
    fn a_moving_subject_that_stops_still_reconnects_via_the_primary_prediction() {
        let (config, _) = configs();
        let mut tracker = moving_track(config, 3.0);
        let update = tracker.update(70, false, &[face(50.0)]);
        assert_eq!(update.assigned, [assignment(0, 0, false)]);
    }

    #[test]
    fn extended_prediction_does_not_clamp_past_its_limit() {
        let (config, _) = configs();
        let mut tracker = moving_track(config, 6.0);
        let last = &tracker.live[0];
        assert!(last.velocity.x * 60.0 > MAX_EXTENDED_SHIFT * last.last.width());
        let update = tracker.update(70, false, &[face(60.0 + MAX_EXTENDED_SHIFT * 40.0)]);
        assert_eq!(update.assigned, [assignment(0, 1, true)]);
    }

    #[test]
    fn extended_reconnection_requires_established_velocity_and_confident_detections() {
        let (config, _) = configs();
        let mut tracker = ByteTracker::new(config, 0);
        tracker.update(0, false, &[face(0.0)]);
        tracker.update(1, false, &[face(4.0)]);
        let x = 4.0 + tracker.live[0].velocity.x * 60.0;
        assert!(tracker.live[0].predicted(61).iou(&face(x).bbox) < config.iou);
        let update = tracker.update(61, false, &[face(x)]);
        assert_eq!(update.assigned, [assignment(0, 1, true)]);

        let mut tracker = moving_track(config, 3.0);
        let mut weak = face(3.0 * 69.0);
        weak.score = config.low_score;
        assert!(
            tracker.live[0]
                .predicted_extended(69)
                .unwrap()
                .iou(&weak.bbox)
                >= config.iou
        );
        assert_eq!(tracker.update(69, false, &[weak]), FrameUpdate::default());
        let update = tracker.update(70, false, &[face(3.0 * 70.0)]);
        assert_eq!(update.assigned, [assignment(0, 0, false)]);
    }

    #[test]
    fn extended_reconnection_rejects_motion_too_fast_and_size_jumps() {
        let (mut config, _) = configs();
        config.iou = 0.1;
        config.velocity_blend = 1.0;
        let mut fast = moving_track(config, 32.0);
        let motion_jump = face(32.0 * 13.0);
        let last = &fast.live[0];
        assert!(motion_too_fast(&last.last, &motion_jump.bbox, 2));
        assert!(last.predicted_extended(13).unwrap().iou(&motion_jump.bbox) >= config.iou);
        assert_eq!(
            fast.update(13, false, &[motion_jump]).assigned,
            [assignment(0, 1, true)]
        );

        let (config, _) = configs();
        let mut tracker = moving_track(config, 3.0);
        let size_jump = Observation {
            bbox: Rect::from_parts(150.0, 0.0, 100.0, 40.0),
            ..face(180.0)
        };
        let last = &tracker.live[0];
        assert!(size_jump_too_large(&last.last, &size_jump.bbox, 50));
        assert!(last.predicted_extended(60).unwrap().iou(&size_jump.bbox) >= config.iou);
        assert_eq!(
            tracker.update(60, false, &[size_jump]).assigned,
            [assignment(0, 1, true)]
        );
    }

    #[test]
    fn crossing_moving_subjects_keep_their_identities_through_an_occlusion() {
        let (config, _) = configs();
        let mut tracker = ByteTracker::new(config, 0);
        for frame in 0..=38 {
            let rightward = face(3.0 * frame as f32);
            let leftward = face(132.0 - 3.0 * frame as f32);
            if (10..35).contains(&frame) {
                let update = tracker.update(frame, false, &[leftward]);
                assert_eq!(update.assigned, [assignment(0, 1, false)], "frame {frame}");
            } else {
                let update = tracker.update(frame, false, &[rightward, leftward]);
                assert_eq!(
                    update.assigned,
                    [assignment(0, 0, frame == 0), assignment(1, 1, frame == 0)],
                    "frame {frame}"
                );
            }
        }
        assert_eq!(tracker.finish(), [0, 1]);
    }
}
