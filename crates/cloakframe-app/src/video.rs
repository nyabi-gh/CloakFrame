//! A video under review (plan 6 "영상 검토"): its preview, opened on a thread of its own, which
//! decodes the frame on screen at the display size, masks it, or plays on from it smaller in
//! real time (plan 4.4 "미리보기").

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use cloakframe_core::review::VideoEdits;
use cloakframe_engine::cancel::CancelToken;
use cloakframe_engine::detect::Rgb8Image;
use cloakframe_engine::media_processor::MediaProcessor;
use cloakframe_engine::review::stored_analysis;
use cloakframe_engine::session::SessionItem;
use cloakframe_engine::video::preview::{Playback, Preview, PreviewError};
use eframe::egui;

/// Playback's long edge, the size the first pass analyzes at: a 1080p upload takes under 6 ms
/// (docs/M0_EGUI.md), so decoding is what keeps up or not.
pub const PLAYBACK_EDGE: u32 = 960;
const MAX_FRAME_EDGE: u32 = 8192;

/// While decoding falls behind, a late frame is still shown once this long has passed without
/// one, so the picture keeps moving.
const LONGEST_WITHOUT_A_FRAME: Duration = Duration::from_millis(250);

struct Play {
    seq: u64,
    from: u64,
    edits: Option<VideoEdits>,
}

enum Request {
    Still { seq: u64, asked: Asked },
    Play(Play),
    Stop,
}

enum Made {
    Opened(Arc<Preview>),
    OpenFailed(String),
    Frame {
        k: u64,
        masked: bool,
        seq: u64,
        image: egui::ColorImage,
    },
    FrameFailed {
        seq: u64,
        error: String,
    },
    /// Playback reached the last frame, or stopped on a failure.
    Ended {
        seq: u64,
        failure: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
enum Asked {
    Frame(u64),
    Masked(u64, VideoEdits),
}

pub struct Shown {
    pub frame: u64,
    pub masked: bool,
    pub texture: egui::TextureHandle,
}

pub struct Clip {
    pub preview: Option<Arc<Preview>>,
    /// Why the video cannot be shown.
    pub error: Option<String>,
    /// Why the last frame asked for, or playback, failed.
    pub frame_error: Option<String>,
    pub shown: Option<Shown>,
    pub playing: bool,
    asked: Option<Asked>,
    failed: Option<Asked>,
    seq: u64,
    /// The edits of the masked still currently in the texture.
    masked_with: Option<VideoEdits>,
    requests: mpsc::Sender<Request>,
    made: mpsc::Receiver<Made>,
    cancel: CancelToken,
}

impl Clip {
    pub fn open(processor: Arc<MediaProcessor>, item: &SessionItem, ctx: &egui::Context) -> Self {
        let (requests, incoming) = mpsc::channel();
        let (send, made) = mpsc::channel();
        let cancel = CancelToken::new();
        let (id, input, analysis) = (item.item, item.input.clone(), stored_analysis(item));
        let (token, repaint) = (cancel.clone(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("cloakframe-app-video".into())
            .spawn(move || {
                let opened = processor.video().map_err(|e| e.to_string()).and_then(|v| {
                    v.preview(id, &input, &analysis, &token)
                        .map_err(|e| e.to_string())
                });
                let preview = match opened {
                    Ok(preview) => Arc::new(preview),
                    Err(e) => {
                        let _ = send.send(Made::OpenFailed(e));
                        repaint.request_repaint();
                        return;
                    }
                };
                let _ = send.send(Made::Opened(Arc::clone(&preview)));
                repaint.request_repaint();
                work(&preview, &incoming, &send, &repaint, &token);
            });
        let error = spawned.err().map(|e| e.to_string());
        Self {
            preview: None,
            error,
            frame_error: None,
            shown: None,
            playing: false,
            asked: None,
            failed: None,
            seq: 0,
            masked_with: None,
            requests,
            made,
            cancel,
        }
    }

    /// Takes what the worker made since the last frame.
    pub fn take(&mut self, ctx: &egui::Context) {
        while let Ok(made) = self.made.try_recv() {
            self.made_now(made, ctx);
        }
    }

    /// Waits until the video is open and the frame asked for is on screen, for tests.
    pub fn wait(&mut self, ctx: &egui::Context) {
        while (self.preview.is_none() && self.error.is_none()) || self.asked.is_some() {
            match self.made.recv() {
                Ok(made) => self.made_now(made, ctx),
                Err(_) => return,
            }
        }
    }

    /// Waits for the next frame playback shows, for tests; `false` once it has ended.
    pub fn wait_for_playback(&mut self, ctx: &egui::Context) -> bool {
        while self.playing {
            let Ok(made) = self.made.recv() else {
                return false;
            };
            let frame = matches!(made, Made::Frame { seq, .. } if seq == self.seq);
            self.made_now(made, ctx);
            if frame {
                return true;
            }
        }
        false
    }

    fn made_now(&mut self, made: Made, ctx: &egui::Context) {
        match made {
            Made::Opened(preview) => self.preview = Some(preview),
            Made::OpenFailed(e) => self.error = Some(e),
            Made::Frame {
                k,
                masked,
                seq,
                image,
            } => {
                if seq != self.seq {
                    return;
                }
                self.masked_with = match self.asked.take() {
                    Some(Asked::Masked(_, edits)) => Some(edits),
                    Some(Asked::Frame(_)) => None,
                    None if self.playing => None,
                    None => return,
                };
                self.frame_error = None;
                let options = egui::TextureOptions::LINEAR;
                match &mut self.shown {
                    Some(shown) => {
                        shown.texture.set(image, options);
                        shown.frame = k;
                        shown.masked = masked;
                    }
                    None => {
                        self.shown = Some(Shown {
                            frame: k,
                            masked,
                            texture: ctx.load_texture("video-frame", image, options),
                        });
                    }
                }
            }
            Made::FrameFailed { seq, error } => {
                if seq == self.seq && self.asked.is_some() {
                    self.failed = self.asked.take();
                    self.frame_error = Some(error);
                }
            }
            Made::Ended { seq, failure } => {
                if seq != self.seq || !self.playing {
                    return;
                }
                self.playing = false;
                if failure.is_some() {
                    self.frame_error = failure;
                }
            }
        }
    }

    /// Shows frame `k` as decoded, unless it is already shown or on its way.
    pub fn show(&mut self, k: u64) {
        let shown = self
            .shown
            .as_ref()
            .is_some_and(|s| s.frame == k && !s.masked);
        self.show_still(Asked::Frame(k), shown);
    }

    /// Shows frame `k` masked under `edits`, unless it is already on its way.
    pub fn show_masked(&mut self, k: u64, edits: &VideoEdits) {
        let shown = self
            .shown
            .as_ref()
            .is_some_and(|s| s.frame == k && s.masked && self.shown_with_edits(edits));
        self.show_still(Asked::Masked(k, edits.clone()), shown);
    }

    pub(crate) fn shown_with_edits(&self, edits: &VideoEdits) -> bool {
        self.masked_with.as_ref() == Some(edits)
    }

    fn show_still(&mut self, asked: Asked, shown: bool) {
        if self.playing
            || self.asked.as_ref() == Some(&asked)
            || self.failed.as_ref() == Some(&asked)
        {
            return;
        }
        if self.failed.take().is_some() {
            self.frame_error = None;
        }
        if shown && self.asked.is_none() {
            return;
        }
        self.frame_error = None;
        self.seq += 1;
        self.asked = Some(asked.clone());
        let _ = self.requests.send(Request::Still {
            seq: self.seq,
            asked,
        });
    }

    /// Plays on from frame `from`, masked under `edits` if given.
    pub fn play(&mut self, from: u64, edits: Option<VideoEdits>) {
        // A mode change can restart playback before the decoder finishes its last
        // frame. Never show that original while waiting for the masked picture.
        if self.shown.as_ref().is_some_and(|shown| {
            shown.frame != from
                || shown.masked != edits.is_some()
                || (shown.masked && self.masked_with != edits)
        }) {
            self.shown = None;
            self.masked_with = None;
        }
        self.seq += 1;
        self.playing = true;
        self.asked = None;
        self.failed = None;
        self.frame_error = None;
        let _ = self.requests.send(Request::Play(Play {
            seq: self.seq,
            from,
            edits,
        }));
    }

    pub fn stop(&mut self) {
        if self.playing {
            self.playing = false;
            let _ = self.requests.send(Request::Stop);
        }
    }

    /// The frame on screen while playing, or the one asked for.
    pub fn is_waiting(&self) -> bool {
        self.asked.is_some()
    }
}

impl Drop for Clip {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

fn color_image(frame: &Rgb8Image) -> egui::ColorImage {
    egui::ColorImage::from_rgb([frame.width as usize, frame.height as usize], &frame.data)
}

/// Answers requests until the clip is dropped. A newer request replaces the ones still waiting.
fn work(
    preview: &Preview,
    requests: &mpsc::Receiver<Request>,
    made: &mpsc::Sender<Made>,
    repaint: &egui::Context,
    cancel: &CancelToken,
) {
    let mut next = None;
    loop {
        let request = match next.take() {
            Some(r) => r,
            None => match requests.recv() {
                Ok(r) => r,
                Err(_) => return,
            },
        };
        let request = requests.try_iter().last().unwrap_or(request);
        let sent = match request {
            Request::Still { seq, asked } => {
                let limit = Some(MAX_FRAME_EDGE);
                let (k, masked, answer) = match asked {
                    Asked::Frame(k) => (k, false, preview.frame(k, limit, cancel)),
                    Asked::Masked(k, edits) => (k, true, preview.masked(k, &edits, limit, cancel)),
                };
                made.send(match answer {
                    Ok(frame) => Made::Frame {
                        k,
                        masked,
                        seq,
                        image: color_image(&frame),
                    },
                    Err(e) => Made::FrameFailed {
                        seq,
                        error: e.to_string(),
                    },
                })
            }
            Request::Play(request) => {
                let seq = request.seq;
                let (ended, interrupted) = play(preview, request, requests, made, repaint, cancel);
                next = interrupted;
                match ended {
                    Some(ended) => made.send(Made::Ended {
                        seq,
                        failure: ended.err().map(|e| e.to_string()),
                    }),
                    None => Ok(()),
                }
            }
            Request::Stop => Ok(()),
        };
        if sent.is_err() {
            return;
        }
        repaint.request_repaint();
    }
}

/// Plays frames from `from` at the times they show, leaving out those already late unless none
/// has shown for a while. Returns how playback ended, `None` if a request stopped it, and that
/// request.
fn play(
    preview: &Preview,
    Play { seq, from, edits }: Play,
    requests: &mpsc::Receiver<Request>,
    made: &mpsc::Sender<Made>,
    repaint: &egui::Context,
    cancel: &CancelToken,
) -> (Option<Result<(), PreviewError>>, Option<Request>) {
    let mut playback: Playback<'_> =
        match preview.play(from, edits.as_ref(), Some(PLAYBACK_EDGE), cancel) {
            Ok(p) => p,
            Err(e) => return (Some(Err(e)), None),
        };
    let started = Instant::now();
    let start = preview.seconds(from);
    let due = |k: u64| started + Duration::from_secs_f64((preview.seconds(k) - start).max(0.0));
    let mut last_shown: Option<Instant> = None;
    loop {
        match requests.try_recv() {
            Ok(r) => return (None, Some(r)),
            Err(mpsc::TryRecvError::Disconnected) => return (None, None),
            Err(mpsc::TryRecvError::Empty) => {}
        }
        let (k, frame) = match playback.next_frame() {
            Ok(Some(next)) => next,
            Ok(None) => return (Some(Ok(())), None),
            Err(e) => return (Some(Err(e)), None),
        };
        let now = Instant::now();
        if let Some(wait) = due(k).checked_duration_since(now) {
            match requests.recv_timeout(wait) {
                Ok(r) => return (None, Some(r)),
                Err(mpsc::RecvTimeoutError::Disconnected) => return (None, None),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        } else if k + 1 < preview.frames()
            && now > due(k + 1)
            && last_shown.is_some_and(|t| now - t < LONGEST_WITHOUT_A_FRAME)
        {
            continue;
        }
        last_shown = Some(Instant::now());
        let sent = made.send(Made::Frame {
            k,
            masked: edits.is_some(),
            seq,
            image: color_image(&frame),
        });
        if sent.is_err() {
            return (None, None);
        }
        repaint.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> (Clip, mpsc::Receiver<Request>) {
        let (requests, incoming) = mpsc::channel();
        (
            Clip {
                preview: None,
                error: None,
                frame_error: None,
                shown: None,
                playing: false,
                asked: None,
                failed: None,
                seq: 0,
                masked_with: None,
                requests,
                made: mpsc::channel().1,
                cancel: CancelToken::new(),
            },
            incoming,
        )
    }

    fn still(incoming: &mpsc::Receiver<Request>, expected: Asked) -> u64 {
        match incoming.try_recv().unwrap() {
            Request::Still { seq, asked } => {
                assert_eq!(asked, expected);
                seq
            }
            _ => panic!("expected a still request"),
        }
    }

    #[test]
    fn the_still_preview_limit_caps_the_long_edge_without_upscaling() {
        use cloakframe_engine::media::{decode::frame_size, probe};

        let mut spec = probe::parse(
            br#"{
            "streams": [{
                "index": 0, "codec_type": "video", "codec_name": "h264",
                "width": 1920, "height": 1080, "pix_fmt": "yuv420p",
                "r_frame_rate": "30/1", "time_base": "1/30"
            }],
            "format": {"format_name": "mov,mp4", "duration": "1.0"}
        }"#,
        )
        .unwrap();
        assert_eq!(frame_size(&spec, Some(MAX_FRAME_EDGE)), (1920, 1080));
        spec.coded_width = 16_384;
        spec.coded_height = 2048;
        assert_eq!(frame_size(&spec, Some(MAX_FRAME_EDGE)), (8192, 1024));
    }

    #[test]
    fn failed_frames_retry_only_after_the_frame_edits_or_playback_change() {
        let (mut clip, incoming) = clip();
        let ctx = egui::Context::default();
        let fail = |clip: &mut Clip, seq| {
            clip.made_now(
                Made::FrameFailed {
                    seq,
                    error: "decode failed".into(),
                },
                &ctx,
            )
        };
        clip.show(9);
        let seq = still(&incoming, Asked::Frame(9));
        fail(&mut clip, seq);
        clip.show(9);
        assert!(incoming.try_recv().is_err());
        assert!(!clip.is_waiting());
        assert_eq!(clip.frame_error.as_deref(), Some("decode failed"));
        clip.show(10);
        assert!(still(&incoming, Asked::Frame(10)) > seq);
        assert!(clip.frame_error.is_none());

        let mut edits = VideoEdits::default();
        clip.show_masked(10, &edits);
        let seq = still(&incoming, Asked::Masked(10, edits.clone()));
        fail(&mut clip, seq);
        clip.show_masked(10, &edits);
        assert!(incoming.try_recv().is_err());
        edits.excluded_tracks.push(1);
        clip.show_masked(10, &edits);
        let seq = still(&incoming, Asked::Masked(10, edits.clone()));
        fail(&mut clip, seq);
        clip.play(10, None);
        assert!(matches!(incoming.try_recv().unwrap(), Request::Play(_)));
        clip.stop();
        assert!(matches!(incoming.try_recv().unwrap(), Request::Stop));
        clip.show_masked(10, &edits);
        assert!(still(&incoming, Asked::Masked(10, edits)) > seq);
    }

    #[test]
    fn masked_playback_does_not_reuse_or_accept_original_frames() {
        let (mut clip, incoming) = clip();
        let ctx = egui::Context::default();
        let frame = |k, seq, masked| Made::Frame {
            k,
            masked,
            seq,
            image: egui::ColorImage::filled([1, 1], egui::Color32::WHITE),
        };
        let playback = || match incoming.try_recv().unwrap() {
            Request::Play(Play { seq, .. }) => seq,
            _ => panic!("expected playback"),
        };
        clip.play(5, None);
        let old = playback();
        clip.made_now(frame(5, old, false), &ctx);
        assert!(clip.shown.is_some());
        clip.stop();
        assert!(matches!(incoming.try_recv().unwrap(), Request::Stop));
        clip.play(5, Some(VideoEdits::default()));
        let current = playback();
        assert!(clip.shown.is_none());
        clip.made_now(frame(6, old, false), &ctx);
        clip.made_now(
            Made::Ended {
                seq: old,
                failure: Some("old error".into()),
            },
            &ctx,
        );
        assert!(clip.shown.is_none());
        assert!(clip.playing && clip.frame_error.is_none());
        clip.made_now(frame(5, current, true), &ctx);
        clip.made_now(frame(7, old, false), &ctx);
        assert!(clip.shown.as_ref().unwrap().masked);
        clip.made_now(
            Made::Ended {
                seq: current,
                failure: None,
            },
            &ctx,
        );
        assert!(!clip.playing);
    }

    #[test]
    fn stale_masked_frames_and_failures_cannot_answer_a_new_edit() {
        let (mut clip, incoming) = clip();
        let ctx = egui::Context::default();
        let mut edits = VideoEdits::default();
        clip.show_masked(7, &edits);
        let old = still(&incoming, Asked::Masked(7, edits.clone()));
        edits.excluded_tracks.push(1);
        clip.show_masked(7, &edits);
        let current = still(&incoming, Asked::Masked(7, edits.clone()));
        let frame = |seq| Made::Frame {
            k: 7,
            masked: true,
            seq,
            image: egui::ColorImage::filled([1, 1], egui::Color32::BLACK),
        };
        clip.made_now(frame(old), &ctx);
        clip.made_now(
            Made::FrameFailed {
                seq: old,
                error: "stale error".into(),
            },
            &ctx,
        );
        assert!(clip.shown.is_none());
        assert!(clip.frame_error.is_none());
        assert!(clip.is_waiting());
        clip.made_now(frame(current), &ctx);
        assert!(!clip.is_waiting());
        assert!(clip.shown_with_edits(&edits));
        assert_eq!(clip.shown.as_ref().unwrap().frame, 7);
    }
}
