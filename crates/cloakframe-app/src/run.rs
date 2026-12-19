//! A run started from the window: the engine works on its own threads and reports here through
//! messages, so drawing never waits for it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime};

use cloakframe_core::detection::ModelId;
use cloakframe_core::detection::{KindThresholds, Thresholds};
use cloakframe_core::item::{ItemId, ItemState, ReviewMode};
use cloakframe_core::mask::{
    BlurStrength, MaskError, MaskStyle, Method as MaskMethod, MosaicStrength, Shape as MaskShape,
};
use cloakframe_engine::batch::{Kept, job_from_scan, keep_for_review, remove_stale_outputs};
use cloakframe_engine::cancel::CancelToken;
use cloakframe_engine::detect::fallback::Acceleration;
use cloakframe_engine::detect::models::{DetectionModels, FaceModel as EngineFaceModel, LoadError};
use cloakframe_engine::detect::runtime::{Backend, OrtRuntime};
use cloakframe_engine::events::{Event, ProgressBoard};
use cloakframe_engine::gpu_pack::GpuPack;
use cloakframe_engine::media::encode::{OutputCodec, Quality};
use cloakframe_engine::media_processor::MediaProcessor;
use cloakframe_engine::model_files::{ModelStore, model_file};
use cloakframe_engine::photo::mask::load_overlay;
use cloakframe_engine::photo::metadata::MetadataPolicy;
use cloakframe_engine::photo::process::{PhotoProcessor, PhotoSettings};
use cloakframe_engine::run::{
    Failure as ItemFailure, ItemOutcome, ItemProcessor, Note, RunReport, start_under,
};
use cloakframe_engine::scan::ScannedFile;
use cloakframe_engine::session::{SessionId, SessionStore};
use cloakframe_engine::startup::{self, StartError, StartNote};
use cloakframe_engine::video::analysis::AnalysisSettings;
use cloakframe_engine::video::process::{Tools as VideoTools, VideoProcessor, VideoSettings};
use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::progress::{self, Overall, Pace};
use crate::settings::{
    Advanced, Coverage, FaceModel, FillColor, Method, Settings, Shape, VideoCodec, VideoQuality,
};
use crate::tools::Tools;
use crate::wording::RunNote;

/// Where a run keeps its review sessions and finds its models.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders {
    pub data: Option<PathBuf>,
    pub models: Option<PathBuf>,
    /// The models folder is the app's own, which takes the models 1.12.1 downloaded.
    pub app_models: bool,
}

impl Folders {
    pub fn of_the_app() -> Self {
        Self {
            data: cloakframe_engine::app_dirs::data_dir(),
            models: cloakframe_engine::app_dirs::model_dir(),
            app_models: true,
        }
    }

    /// The Linux GPU pack's place, which the CLI shares.
    pub fn gpu_pack(&self) -> Option<GpuPack> {
        self.data
            .as_ref()
            .map(|data| GpuPack::new(data.join("gpu")))
    }

    /// Where runs keep the items they leave for review, which the CLI's sessions share.
    pub fn sessions(&self) -> Option<SessionStore> {
        self.data
            .as_ref()
            .map(|data| SessionStore::new(data.join("sessions")))
    }
}

/// Everything a run needs, taken from the window when Start is pressed.
pub struct Request {
    pub files: Vec<ScannedFile>,
    pub output: PathBuf,
    pub settings: Settings,
    pub tools: Tools,
    pub folders: Folders,
}

#[derive(Debug)]
pub enum Message {
    /// The run is going; its items in scan order, their progress, and what cancels each.
    Started {
        items: Vec<(ItemId, PathBuf)>,
        progress: ProgressBoard,
        cancels: BTreeMap<ItemId, CancelToken>,
    },
    /// The work an item the engine has not reached yet will be, from the start of its file.
    Estimated {
        item: ItemId,
        work: u64,
    },
    State {
        item: ItemId,
        state: ItemState,
    },
    /// Something the user should hear of that does not stop the run.
    Note(RunNote),
    Finished(Finished),
    /// The run could not start or ended unexpectedly.
    Failed(Failure),
}

impl Message {
    pub(crate) fn worker_disconnected() -> Self {
        Self::Failed(Failure::Other(
            "the run thread ended without a result".into(),
        ))
    }
}

#[derive(Debug)]
pub enum Failure {
    /// No ONNX Runtime library was found.
    NoRuntime,
    /// A model is not in the model folder; it has to be downloaded.
    MissingModel(&'static str),
    NoDataFolder,
    /// The engine's English, as the CLI words it.
    Other(String),
}

#[derive(Debug)]
pub struct Finished {
    pub report: RunReport,
    /// The session holding the items that wait for review, if any do and it was saved.
    pub session: Option<SessionId>,
    pub problems: Vec<RunNote>,
}

pub struct Running {
    messages: mpsc::Receiver<Message>,
    cancel: CancelToken,
}

impl Running {
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub(crate) fn try_recv(&self) -> Result<Message, mpsc::TryRecvError> {
        self.messages.try_recv()
    }

    #[cfg(test)]
    pub(crate) fn from_receiver(messages: mpsc::Receiver<Message>) -> Self {
        Self {
            messages,
            cancel: CancelToken::new(),
        }
    }

    /// Blocks for the next message, for tests.
    pub fn wait(&self) -> Option<Message> {
        self.messages.recv().ok()
    }
}

/// Sends to the window and has it drawn again.
#[derive(Clone)]
struct Tell {
    send: mpsc::Sender<Message>,
    repaint: egui::Context,
}

impl Tell {
    fn tell(&self, message: Message) {
        let _ = self.send.send(message);
        self.repaint.request_repaint();
    }
}

pub fn start(request: Request, ctx: &egui::Context) -> std::io::Result<Running> {
    let (send, messages) = mpsc::channel();
    let cancel = CancelToken::new();
    let token = cancel.clone();
    let tell = Tell {
        send,
        repaint: ctx.clone(),
    };
    std::thread::Builder::new()
        .name("cloakframe-app-run".into())
        .spawn(move || {
            if let Err(failure) = run(request, &token, &tell) {
                tell.tell(Message::Failed(failure));
            }
        })?;
    Ok(Running { messages, cancel })
}

fn other(e: impl std::fmt::Display) -> Failure {
    Failure::Other(e.to_string())
}

fn default_blur_strength() -> u8 {
    BlurStrength::default().level()
}

/// The settings a run processes with, which its review session keeps so that the review renders
/// with them whatever the main screen says by then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOptions {
    pub faces: bool,
    pub plates: bool,
    pub method: Method,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_image: Option<PathBuf>,
    /// Missing from sessions saved before the shape could be chosen, which ran with rectangles.
    #[serde(default)]
    pub shape: Shape,
    /// Missing from sessions saved before the coverage could be chosen, which ran with the
    /// standard one.
    #[serde(default)]
    pub coverage: Coverage,
    pub mosaic_strength: u8,
    #[serde(default = "default_blur_strength")]
    pub blur_strength: u8,
    #[serde(default)]
    pub fill_color: FillColor,
    /// Missing from sessions saved before there were advanced settings, which ran with the
    /// defaults.
    #[serde(default)]
    pub advanced: Advanced,
}

impl RunOptions {
    pub fn of(settings: &Settings) -> Self {
        Self {
            faces: settings.faces,
            plates: settings.plates,
            method: settings.method,
            custom_image: (settings.method == Method::Image)
                .then(|| settings.custom_image.clone())
                .flatten(),
            shape: settings.shape,
            coverage: settings.coverage,
            mosaic_strength: settings.mosaic_strength,
            blur_strength: settings.blur_strength,
            fill_color: settings.fill_color,
            advanced: settings.advanced,
        }
    }

    pub fn style(&self) -> MaskStyle {
        let mut style = MaskStyle {
            method: match self.method {
                Method::Fill => MaskMethod::Fill,
                Method::Mosaic => MaskMethod::Mosaic,
                Method::Blur => MaskMethod::Blur,
                Method::Image => MaskMethod::CustomImage,
            },
            shape: match self.shape {
                Shape::Rectangle => MaskShape::Rectangle,
                Shape::Ellipse => MaskShape::Ellipse,
            },
            padding: self.coverage.padding(),
            // A blur with a hard edge stands apart from the photo around it; the ramp lies
            // outside the detected box, which stays fully masked.
            soft_edges: self.method == Method::Blur,
            fill_color: self.fill_color.to_core(),
            ..MaskStyle::default()
        };
        if let Ok(strength) = MosaicStrength::new(self.mosaic_strength) {
            style.mosaic_strength = strength;
        }
        if let Ok(strength) = BlurStrength::new(self.blur_strength) {
            style.blur_strength = strength;
        }
        style
    }

    fn models(&self) -> Result<DetectionModels, Failure> {
        let face = self.faces.then_some(match self.advanced.face_model {
            FaceModel::Accurate => EngineFaceModel::Yolo5FaceN,
            FaceModel::Fast => EngineFaceModel::YuNet,
        });
        DetectionModels::new(face, self.plates).map_err(other)
    }

    /// The model files a run with these options loads.
    pub fn required_models(&self) -> Vec<ModelId> {
        self.models()
            .map_or_else(|_| Vec::new(), |m| m.ids().collect())
    }

    /// The models' thresholds with the sensitivity's score for both kinds.
    fn thresholds(&self, models: &DetectionModels) -> Thresholds {
        let defaults = models.default_thresholds();
        let score = self.advanced.score();
        let with_score = |t: KindThresholds| {
            KindThresholds::new(score, t.nms_iou()).expect("a slider score is a valid threshold")
        };
        Thresholds {
            face: with_score(defaults.face),
            plate: with_score(defaults.plate),
        }
    }

    pub fn acceleration(&self) -> Acceleration {
        if self.advanced.gpu {
            Acceleration::Gpu
        } else {
            Acceleration::CpuOnly
        }
    }
}

/// What processes a run's items, or renders a review's; `records` holds a video's analysis.
pub fn processor(
    options: &RunOptions,
    tools: &Tools,
    records: PathBuf,
) -> Result<MediaProcessor, Failure> {
    let models = options.models()?;
    let advanced = &options.advanced;
    let overlay = if options.method == Method::Image {
        let path = options
            .custom_image
            .as_deref()
            .ok_or_else(|| other(MaskError::MissingOverlay))?;
        Some(load_overlay(path).map_err(other)?)
    } else {
        None
    };
    let photo = PhotoProcessor::new(PhotoSettings {
        models,
        thresholds: options.thresholds(&models),
        tiles: advanced.tiles,
        style: options.style(),
        overlay,
        metadata: if advanced.keep_metadata {
            MetadataPolicy::Allowlist {
                gps: advanced.keep_gps,
            }
        } else {
            MetadataPolicy::Strip
        },
    })
    .map_err(other)?;
    let video = match (&tools.ffmpeg, &tools.ffprobe) {
        (Some(ffmpeg), Some(ffprobe)) => {
            let photo_settings = photo.settings();
            let settings = VideoSettings {
                analysis: AnalysisSettings {
                    models: photo_settings.models,
                    thresholds: photo_settings.thresholds,
                    tiles: photo_settings.tiles,
                    ..AnalysisSettings::default()
                },
                style: photo_settings.style,
                overlay: photo_settings.overlay.clone(),
                codec: match advanced.video_codec {
                    VideoCodec::H264 => OutputCodec::H264,
                    VideoCodec::Hevc => OutputCodec::Hevc,
                },
                quality: match advanced.video_quality {
                    VideoQuality::High => Quality::High,
                    VideoQuality::Balanced => Quality::Balanced,
                    VideoQuality::SpaceSaver => Quality::SpaceSaver,
                },
                hardware_encode: advanced.gpu,
                remove_audio: advanced.remove_audio,
                ..VideoSettings::default()
            };
            Some(
                VideoProcessor::new(
                    VideoTools {
                        ffmpeg: ffmpeg.clone(),
                        ffprobe: ffprobe.clone(),
                    },
                    settings,
                    records,
                )
                .map_err(other)?,
            )
        }
        _ => None,
    };
    Ok(MediaProcessor::new(photo, video))
}

static RUNTIME: Mutex<Option<OrtRuntime>> = Mutex::new(None);

/// The process's ONNX Runtime, loaded by the first run that needs it and shared by every later
/// one: ORT allows one environment per process, so a GPU pack installed after it was loaded is
/// used from the next start. A load that fails is tried again by the next run.
fn runtime(
    library: &Path,
    gpu_pack: Option<&GpuPack>,
    note: &mut dyn FnMut(StartNote),
) -> Result<OrtRuntime, Failure> {
    let mut runtime = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(loaded) = &*runtime {
        return Ok(loaded.clone());
    }
    let loaded = startup::load_runtime(library, gpu_pack, note).map_err(other)?;
    *runtime = Some(loaded.clone());
    Ok(loaded)
}

/// The accelerator of the runtime this process loaded, or None before a run loaded one.
pub fn loaded_accelerator() -> Option<Option<Backend>> {
    RUNTIME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(OrtRuntime::accelerator)
}

/// Estimates each item's work in turn, the order the run takes them, until all have one or the
/// run is over.
fn estimate(
    processor: &MediaProcessor,
    items: &[(ItemId, PathBuf)],
    cancel: &CancelToken,
    tell: &Tell,
) {
    for (item, input) in items {
        if cancel.is_cancelled() {
            return;
        }
        if let Some(work) = processor.estimated_work(input, cancel) {
            tell.tell(Message::Estimated { item: *item, work });
        }
    }
}

fn run(request: Request, cancel: &CancelToken, tell: &Tell) -> Result<(), Failure> {
    let store = request.folders.sessions().ok_or(Failure::NoDataFolder)?;
    if let Ok(left) = store.sweep() {
        for (path, e) in left {
            tell.tell(Message::Note(RunNote::NotSwept {
                path,
                error: e.to_string(),
            }));
        }
    }
    let id = SessionId::generate();
    let lock = store.lock(&id).map_err(other)?;

    let options = RunOptions::of(&request.settings);
    let models = options.models()?;
    let processor = Arc::new(processor(&options, &request.tools, store.records_dir(&id))?);
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
    let review = if request.settings.review {
        ReviewMode::Required
    } else {
        ReviewMode::Off
    };
    let (job, plan) = job_from_scan(&request.files, &request.output, review, workers);
    remove_stale_outputs(&job);
    let started = if job.items.is_empty() {
        startup::without_models().map_err(other)?
    } else {
        let library = request
            .tools
            .ort_library
            .as_ref()
            .ok_or(Failure::NoRuntime)?;
        let folder = request
            .folders
            .models
            .clone()
            .ok_or(Failure::NoDataFolder)?;
        let mut note = |note: StartNote| tell.tell(Message::Note(RunNote::of_start(&note)));
        startup::with_runtime(
            runtime(library, request.folders.gpu_pack().as_ref(), &mut note)?,
            &ModelStore::new(folder),
            request.folders.app_models,
            models,
            options.acceleration(),
            note,
        )
        .map_err(|e| match e {
            StartError::Load(LoadError::Missing { model, .. }) => {
                Failure::MissingModel(model_file(model).name)
            }
            e => other(e),
        })?
    };
    let items: Vec<(ItemId, PathBuf)> = job.items.iter().map(|i| (i.id, i.input.clone())).collect();
    let handle = start_under(job, Arc::clone(&processor), started.handle, cancel).map_err(other)?;
    tell.tell(Message::Started {
        items: items.clone(),
        progress: handle.progress().clone(),
        cancels: handle.item_cancels(),
    });
    let mut report = None;
    let estimating = cancel.child();
    std::thread::scope(|scope| {
        let spawned = std::thread::Builder::new()
            .name("cloakframe-app-estimate".into())
            .spawn_scoped(scope, || estimate(&processor, &items, &estimating, tell));
        // Without estimates the items the engine has not reached count their kind's average.
        if let Err(e) = spawned {
            tell.tell(Message::Note(RunNote::NoEstimate(e.to_string())));
        }
        for event in handle.events().iter() {
            match event {
                Event::ItemState { item, state } => tell.tell(Message::State { item, state }),
                Event::RunFinished(r) => report = Some(r),
            }
        }
        estimating.cancel();
    });
    let report = handle
        .finish()
        .or(report)
        .ok_or_else(|| Failure::Other("the run ended without a report".to_owned()))?;
    let Kept {
        saved,
        cleaned,
        left_out,
    } = keep_for_review(
        lock,
        &report,
        &plan,
        &request.output,
        |input| processor.fingerprint(input),
        serde_json::to_value(options).ok(),
    );
    let mut problems = Vec::new();
    let session = match saved {
        Some(Ok(())) => Some(id.clone()),
        Some(Err(e)) => {
            problems.push(RunNote::SessionNotSaved(e.to_string()));
            None
        }
        None => None,
    };
    if let Err(e) = cleaned {
        problems.push(RunNote::RecordsLeft {
            path: store.records_dir(&id),
            error: e.to_string(),
        });
    }
    for (item, why) in left_out {
        problems.push(RunNote::LeftOut { item, why });
    }
    tell.tell(Message::Finished(Finished {
        report,
        session,
        problems,
    }));
    Ok(())
}

/// A line of a run's log, worded when the window draws it.
#[derive(Debug, Clone, PartialEq)]
pub enum Logged {
    State(ItemId, ItemState),
    Note(RunNote),
    ItemNote(ItemId, Note),
    Failed(ItemId, ItemFailure),
}

/// The latest state of each item of a run, as the window shows it.
#[derive(Debug)]
pub struct Board {
    pub started: Instant,
    /// When the run ended, for the result's title.
    pub ended: Option<SystemTime>,
    pub output: PathBuf,
    // The output policy must stay with this run if Settings changes while it is open.
    pub(crate) advanced: Advanced,
    pub items: Vec<(ItemId, PathBuf)>,
    pub states: BTreeMap<ItemId, ItemState>,
    pub progress: Option<ProgressBoard>,
    pub estimates: BTreeMap<ItemId, u64>,
    cancels: BTreeMap<ItemId, CancelToken>,
    /// Items the user cancelled that the engine has not stopped yet.
    pub cancelling: BTreeSet<ItemId>,
    pub log: Vec<(Duration, Logged)>,
    pub notes: Vec<RunNote>,
    pub finished: Option<Finished>,
    outcome_indices: BTreeMap<ItemId, usize>,
    reviewable: BTreeSet<ItemId>,
    pub failure: Option<Failure>,
    pace: Pace,
    /// The bar never moves back when an estimate turns out too small.
    shown: f32,
}

impl Board {
    pub fn new(started: Instant, output: PathBuf, advanced: Advanced) -> Self {
        Self {
            started,
            ended: None,
            output,
            advanced,
            items: Vec::new(),
            states: BTreeMap::new(),
            progress: None,
            estimates: BTreeMap::new(),
            cancels: BTreeMap::new(),
            cancelling: BTreeSet::new(),
            log: Vec::new(),
            notes: Vec::new(),
            finished: None,
            outcome_indices: BTreeMap::new(),
            reviewable: BTreeSet::new(),
            failure: None,
            pace: Pace::new(started),
            shown: 0.0,
        }
    }

    pub fn take(&mut self, message: Message) {
        let at = self.started.elapsed();
        match message {
            Message::Started {
                items,
                progress,
                cancels,
            } => {
                self.items = items;
                self.progress = Some(progress);
                self.cancels = cancels;
            }
            Message::Estimated { item, work } => {
                self.estimates.insert(item, work);
            }
            Message::State { item, state } => {
                self.states.insert(item, state);
                if state.is_terminal() || state == ItemState::NeedsReview {
                    self.cancelling.remove(&item);
                }
                self.log.push((at, Logged::State(item, state)));
            }
            Message::Note(note) => {
                self.log.push((at, Logged::Note(note.clone())));
                self.notes.push(note);
            }
            Message::Finished(finished) => {
                for (index, outcome) in finished.report.items.iter().enumerate() {
                    self.outcome_indices.insert(outcome.item, index);
                    self.states.insert(outcome.item, outcome.state);
                    if outcome.state == ItemState::NeedsReview && finished.session.is_some() {
                        self.reviewable.insert(outcome.item);
                    }
                    if let Some(failure) = &outcome.failure {
                        self.log
                            .push((at, Logged::Failed(outcome.item, failure.clone())));
                    }
                    for note in &outcome.notes {
                        self.log
                            .push((at, Logged::ItemNote(outcome.item, note.clone())));
                    }
                }
                for problem in &finished.problems {
                    if let RunNote::LeftOut { item, .. } = problem {
                        self.reviewable.remove(item);
                    }
                    self.log.push((at, Logged::Note(problem.clone())));
                }
                self.cancelling.clear();
                self.finished = Some(finished);
                self.ended = Some(SystemTime::now());
            }
            Message::Failed(failure) => {
                self.failure = Some(failure);
                self.ended = Some(SystemTime::now());
            }
        }
    }

    pub(crate) fn outcome(&self, item: ItemId) -> Option<&ItemOutcome> {
        self.finished
            .as_ref()?
            .report
            .items
            .get(*self.outcome_indices.get(&item)?)
    }

    pub(crate) fn can_review(&self, item: ItemId) -> bool {
        self.reviewable.contains(&item)
    }

    pub(crate) fn only_reviewable(&self) -> Option<ItemId> {
        if self.reviewable.len() == 1 {
            self.reviewable.first().copied()
        } else {
            None
        }
    }

    /// Until publication the destination may belong to somebody else's file.
    pub(crate) fn saved_path(&self, item: ItemId) -> Option<&Path> {
        let outcome = self.outcome(item)?;
        matches!(outcome.state, ItemState::Published(_)).then_some(&outcome.destination)
    }

    pub(crate) fn forget_session(&mut self, session: &SessionId) {
        if let Some(finished) = &mut self.finished
            && finished.session.as_ref() == Some(session)
        {
            finished.session = None;
            self.reviewable.clear();
        }
    }

    pub(crate) fn record_review(&mut self, session: &SessionId, outcome: ItemOutcome) {
        let Some(finished) = &mut self.finished else {
            return;
        };
        if finished.session.as_ref() != Some(session)
            || !matches!(outcome.state, ItemState::Published(_))
            || !self.reviewable.contains(&outcome.item)
        {
            return;
        }
        let Some(entry) = self
            .outcome_indices
            .get(&outcome.item)
            .and_then(|&index| finished.report.items.get_mut(index))
            .filter(|entry| entry.input == outcome.input)
        else {
            return;
        };
        let at = self.started.elapsed();
        self.reviewable.remove(&outcome.item);
        self.states.insert(outcome.item, outcome.state);
        self.log
            .push((at, Logged::State(outcome.item, outcome.state)));
        for note in &outcome.notes {
            self.log
                .push((at, Logged::ItemNote(outcome.item, note.clone())));
        }
        *entry = outcome;
        if self.reviewable.is_empty() {
            finished.session = None;
        }
    }

    pub fn is_over(&self) -> bool {
        self.finished.is_some() || self.failure.is_some()
    }

    pub fn cancel_item(&mut self, item: ItemId) {
        if let Some(token) = self.cancels.get(&item) {
            token.cancel();
            self.cancelling.insert(item);
        }
    }

    pub fn overall(&self) -> Overall {
        let snapshot = self
            .progress
            .as_ref()
            .map(ProgressBoard::snapshot)
            .unwrap_or_default();
        progress::overall(&self.items, &self.states, &snapshot, &self.estimates)
    }

    /// Takes the progress as of `now`: the fraction the bar shows and the time left, if there is
    /// a pace to go on.
    pub fn measure(&mut self, now: Instant) -> (f32, Option<Duration>) {
        let overall = self.overall();
        self.pace.record(now, overall.done);
        if let Some(fraction) = overall.fraction() {
            self.shown = self.shown.max(fraction);
        }
        (self.shown, self.pace.left(now, overall))
    }

    pub fn name(&self, item: ItemId) -> String {
        self.outcome(item)
            .map(|o| &o.input)
            .or_else(|| {
                self.items
                    .iter()
                    .find(|(id, _)| *id == item)
                    .map(|(_, path)| path)
            })
            .and_then(|path| path.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_follow_only_their_own_stored_reviews_and_published_items() {
        use cloakframe_core::item::PublishBasis;
        use cloakframe_engine::batch::LeftOut;
        let id = SessionId::generate();
        let outcome = |n, state| ItemOutcome {
            item: ItemId(n),
            input: PathBuf::from(format!("input/{n}.png")),
            destination: PathBuf::from(format!("output/{n}.png")),
            state,
            analysis: Default::default(),
            failure: None,
            notes: Vec::new(),
        };
        let mut board = Board::new(Instant::now(), PathBuf::from("output"), Advanced::default());
        board.take(Message::Finished(Finished {
            session: Some(id.clone()),
            report: RunReport {
                items: (1..=3)
                    .map(|i| outcome(i, ItemState::NeedsReview))
                    .collect(),
            },
            problems: vec![RunNote::LeftOut {
                item: ItemId(3),
                why: LeftOut::SourceChanged,
            }],
        }));
        let saved = ItemState::Published(PublishBasis::Reviewed);
        assert!(board.can_review(ItemId(1)));
        assert!(!board.can_review(ItemId(3)));
        assert_eq!(board.only_reviewable(), None);
        assert_eq!(board.saved_path(ItemId(1)), None);
        board.record_review(&SessionId::generate(), outcome(1, saved));
        board.record_review(&id, outcome(1, ItemState::Failed));
        board.record_review(&id, outcome(3, saved));
        assert_eq!(
            board.outcome(ItemId(1)).unwrap().state,
            ItemState::NeedsReview
        );
        assert_eq!(
            board.outcome(ItemId(3)).unwrap().state,
            ItemState::NeedsReview
        );
        let mut renamed = outcome(1, saved);
        renamed.destination = PathBuf::from("output/renamed.png");
        board.record_review(&id, renamed.clone());
        assert_eq!(board.outcome(ItemId(1)), Some(&renamed));
        assert_eq!(
            board.saved_path(ItemId(1)),
            Some(renamed.destination.as_path())
        );
        assert_eq!(board.only_reviewable(), Some(ItemId(2)));
        assert!(!board.can_review(ItemId(1)));
        assert!(board.can_review(ItemId(2)));
        assert_eq!(board.finished.as_ref().unwrap().session, Some(id.clone()));
        board.record_review(&id, outcome(2, saved));
        assert_eq!(board.finished.as_ref().unwrap().session, None);
        assert_eq!(board.only_reviewable(), None);
        assert_eq!(board.finished.as_ref().unwrap().report.completed(), 2);
    }

    /// Cancelling one item cancels its token only, and the row shows it as cancelling until the
    /// engine says the item stopped.
    #[test]
    fn an_item_is_cancelled_alone_until_the_engine_stops_it() {
        let run = CancelToken::new();
        let (a, b) = (run.child(), run.child());
        let mut board = Board::new(Instant::now(), PathBuf::new(), Advanced::default());
        board.take(Message::Started {
            items: vec![
                (ItemId(0), PathBuf::from("a.jpg")),
                (ItemId(1), PathBuf::from("b.jpg")),
            ],
            progress: ProgressBoard::default(),
            cancels: BTreeMap::from([(ItemId(0), a.clone()), (ItemId(1), b.clone())]),
        });
        board.cancel_item(ItemId(1));
        assert!(b.is_cancelled() && !a.is_cancelled() && !run.is_cancelled());
        assert!(board.cancelling.contains(&ItemId(1)));
        board.take(Message::State {
            item: ItemId(1),
            state: ItemState::Analyzed,
        });
        assert!(board.cancelling.contains(&ItemId(1)));
        board.take(Message::State {
            item: ItemId(1),
            state: ItemState::Cancelled,
        });
        assert!(board.cancelling.is_empty());
        assert_eq!(
            board.log.last().map(|(_, l)| l),
            Some(&Logged::State(ItemId(1), ItemState::Cancelled))
        );
        assert_eq!(board.name(ItemId(1)), "b.jpg");
    }

    /// Every advanced setting reaches the engine: each changes what the photo or the video
    /// processor fingerprints, so a review made with other settings is refused rather than
    /// rendered with the main screen's.
    #[test]
    fn every_advanced_setting_changes_what_the_engine_processes_with() {
        let tools = Tools {
            ffmpeg: Some(PathBuf::from("ffmpeg")),
            ffprobe: Some(PathBuf::from("ffprobe")),
            ..Tools::default()
        };
        let fingerprints = |advanced: Advanced| {
            let options = RunOptions {
                advanced,
                ..RunOptions::of(&Settings::default())
            };
            let processor = processor(&options, &tools, PathBuf::from("records")).unwrap();
            (
                processor.fingerprint(Path::new("a.jpg")),
                processor.fingerprint(Path::new("a.mp4")),
            )
        };
        let default = Advanced::default();
        let (photo, video) = fingerprints(default);
        let changed: [(&str, Advanced, bool, bool); 8] = [
            (
                "model",
                Advanced {
                    face_model: FaceModel::Fast,
                    ..default
                },
                true,
                true,
            ),
            (
                "sensitivity",
                Advanced {
                    sensitivity: 5,
                    ..default
                },
                true,
                true,
            ),
            (
                "tiles",
                Advanced {
                    tiles: false,
                    ..default
                },
                true,
                true,
            ),
            (
                "metadata",
                Advanced {
                    keep_metadata: true,
                    ..default
                },
                true,
                false,
            ),
            (
                "audio",
                Advanced {
                    remove_audio: true,
                    ..default
                },
                false,
                true,
            ),
            (
                "quality",
                Advanced {
                    video_quality: VideoQuality::SpaceSaver,
                    ..default
                },
                false,
                true,
            ),
            (
                "codec",
                Advanced {
                    video_codec: VideoCodec::Hevc,
                    ..default
                },
                false,
                true,
            ),
            (
                "gpu",
                Advanced {
                    gpu: false,
                    ..default
                },
                false,
                true,
            ),
        ];
        for (name, advanced, photo_changes, video_changes) in changed {
            let (p, v) = fingerprints(advanced);
            assert_eq!(p != photo, photo_changes, "{name} and the photo");
            assert_eq!(v != video, video_changes, "{name} and the video");
        }
        let gps = Advanced {
            keep_metadata: true,
            ..default
        };
        assert_ne!(
            fingerprints(gps).0,
            fingerprints(Advanced {
                keep_gps: true,
                ..gps
            })
            .0
        );
        assert_eq!(
            RunOptions {
                advanced: Advanced {
                    gpu: false,
                    ..default
                },
                ..RunOptions::of(&Settings::default())
            }
            .acceleration(),
            Acceleration::CpuOnly
        );
    }

    /// The app masks by default as the CLI does: a solid fill (plan 5).
    #[test]
    fn the_default_settings_mask_with_the_engines_default_style() {
        assert_eq!(
            RunOptions::of(&Settings::default()).style(),
            MaskStyle::default()
        );
    }

    /// The shape reaches the photo and the video processor for every method, so a review made
    /// with the other shape is refused.
    #[test]
    fn the_shape_changes_what_the_engine_processes_with() {
        let tools = Tools {
            ffmpeg: Some(PathBuf::from("ffmpeg")),
            ffprobe: Some(PathBuf::from("ffprobe")),
            ..Tools::default()
        };
        for method in [Method::Fill, Method::Mosaic, Method::Blur] {
            let fingerprints = |shape: Shape| {
                let options = RunOptions {
                    method,
                    shape,
                    ..RunOptions::of(&Settings::default())
                };
                assert_eq!(
                    options.style().shape,
                    match shape {
                        Shape::Rectangle => MaskShape::Rectangle,
                        Shape::Ellipse => MaskShape::Ellipse,
                    }
                );
                let processor = processor(&options, &tools, PathBuf::from("records")).unwrap();
                (
                    processor.fingerprint(Path::new("a.jpg")),
                    processor.fingerprint(Path::new("a.mp4")),
                )
            };
            let (photo, video) = fingerprints(Shape::Rectangle);
            let (photo_ellipse, video_ellipse) = fingerprints(Shape::Ellipse);
            assert_ne!(photo, photo_ellipse, "{method:?}");
            assert_ne!(video, video_ellipse, "{method:?}");
        }
    }

    /// A session keeps its run's advanced settings, and one saved before there were any reads
    /// as the defaults those runs used.
    #[test]
    fn sessions_keep_the_advanced_settings() {
        let options = RunOptions {
            shape: Shape::Ellipse,
            advanced: Advanced {
                face_model: FaceModel::Fast,
                sensitivity: 2,
                remove_audio: true,
                ..Advanced::default()
            },
            ..RunOptions::of(&Settings::default())
        };
        let stored = serde_json::to_value(&options).unwrap();
        assert_eq!(
            serde_json::from_value::<RunOptions>(stored).unwrap(),
            options
        );
        let before = serde_json::json!({
            "faces": true, "plates": false, "method": "mosaic", "mosaic_strength": 8
        });
        let before = serde_json::from_value::<RunOptions>(before).unwrap();
        assert!(before.custom_image.is_none());
        assert_eq!(
            (before.shape, before.coverage, before.advanced),
            (Shape::Rectangle, Coverage::Standard, Advanced::default())
        );
    }

    #[test]
    fn sessions_keep_the_custom_image_only_for_the_image_method() {
        let mut settings = Settings {
            method: Method::Image,
            custom_image: Some(PathBuf::from("overlay.png")),
            ..Settings::default()
        };
        let options = RunOptions::of(&settings);
        let stored = serde_json::to_value(&options).unwrap();
        assert_eq!(stored["method"], "image");
        assert_eq!(stored["custom_image"], "overlay.png");
        assert_eq!(
            serde_json::from_value::<RunOptions>(stored).unwrap(),
            options
        );

        for method in [Method::Fill, Method::Mosaic, Method::Blur] {
            settings.method = method;
            let options = RunOptions::of(&settings);
            assert!(options.custom_image.is_none());
            assert!(
                serde_json::to_value(&options)
                    .unwrap()
                    .get("custom_image")
                    .is_none()
            );
        }
    }

    #[test]
    fn custom_image_processors_require_and_use_the_overlay() {
        let dir =
            std::env::temp_dir().join(format!("cloakframe-run-overlay-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("overlay.png");
        let tools = Tools {
            ffmpeg: Some(PathBuf::from("ffmpeg")),
            ffprobe: Some(PathBuf::from("ffprobe")),
            ..Tools::default()
        };
        let build = |options: &RunOptions| processor(options, &tools, dir.join("records"));
        let mut options = RunOptions {
            method: Method::Image,
            ..RunOptions::of(&Settings::default())
        };
        assert!(matches!(
            build(&options),
            Err(Failure::Other(error)) if error == MaskError::MissingOverlay.to_string()
        ));

        options.custom_image = Some(path.clone());
        std::fs::write(&path, b"not an image").unwrap();
        let unreadable = load_overlay(&path).unwrap_err().to_string();
        assert!(matches!(build(&options), Err(Failure::Other(error)) if error == unreadable));

        let video_fingerprint = |pixel| {
            image::RgbaImage::from_pixel(2, 1, image::Rgba(pixel))
                .save(&path)
                .unwrap();
            let processor = build(&options).unwrap();
            let photo = processor.photo().settings();
            assert_eq!(photo.style.method, MaskMethod::CustomImage);
            assert!(!photo.style.soft_edges);
            assert_eq!(photo.overlay.as_ref().unwrap().rgba(), pixel.repeat(2));
            processor.video().unwrap().fingerprint(Path::new("a.mp4"))
        };
        assert_ne!(
            video_fingerprint([30, 60, 90, 255]),
            video_fingerprint([90, 60, 30, 255]),
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Each coverage pads by its own amount, and the standard one by 1.12.1's; it reaches the
    /// photo and the video processor, so a review made with another coverage is refused.
    #[test]
    fn the_coverage_changes_what_the_engine_processes_with() {
        let tools = Tools {
            ffmpeg: Some(PathBuf::from("ffmpeg")),
            ffprobe: Some(PathBuf::from("ffprobe")),
            ..Tools::default()
        };
        assert_eq!(
            Coverage::Standard.padding(),
            cloakframe_core::mask::Padding::default()
        );
        let fingerprints = |coverage: Coverage| {
            let options = RunOptions {
                coverage,
                ..RunOptions::of(&Settings::default())
            };
            assert_eq!(options.style().padding, coverage.padding());
            let processor = processor(&options, &tools, PathBuf::from("records")).unwrap();
            (
                processor.fingerprint(Path::new("a.jpg")),
                processor.fingerprint(Path::new("a.mp4")),
            )
        };
        let all = [Coverage::Narrow, Coverage::Standard, Coverage::Wide].map(fingerprints);
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a.0, b.0);
                assert_ne!(a.1, b.1);
            }
        }
    }
}
