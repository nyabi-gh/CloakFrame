use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use cloakframe_core::coverage::{CoverageEvidence, Problem};
use cloakframe_core::detection::{DetectionKind, KindThresholds, ModelId, Thresholds};
use cloakframe_core::geometry::Rect;
use cloakframe_core::item::{ItemState, PublishBasis, ReviewMode};
use cloakframe_core::mask::{MaskStyle, Method, MosaicStrength, Padding, Shape};
use cloakframe_engine::batch::{Kept, job_from_scan, keep_for_review, remove_stale_outputs};
use cloakframe_engine::cancel::CancelToken;
use cloakframe_engine::detect::fallback::{Acceleration, ModelBackend};
use cloakframe_engine::detect::models::{DetectionModels, FaceModel, LoadError};
use cloakframe_engine::detect::{Detector, DetectorHandle, NoDetections};
use cloakframe_engine::gpu_pack::{self, GpuPack, Status as PackStatus};
use cloakframe_engine::media::encode::{OutputCodec, Quality};
use cloakframe_engine::media_processor::MediaProcessor;
use cloakframe_engine::model_files::download::{Https, download};
use cloakframe_engine::model_files::{MODEL_FILES, ModelStore, Status, model_file};
use cloakframe_engine::photo::mask::load_overlay;
use cloakframe_engine::photo::metadata::MetadataPolicy;
use cloakframe_engine::photo::process::{PhotoProcessor, PhotoSettings};
use cloakframe_engine::review::{ReviewDecisions, apply};
use cloakframe_engine::run::{ItemProcessor, Job, RunReport, start_under};
use cloakframe_engine::scan::{ScanRequest, scan};
use cloakframe_engine::session::{SessionError, SessionId, SessionLock, SessionStore, StoredMedia};
use cloakframe_engine::startup::{self, StartError, Started};
use cloakframe_engine::video::analysis::AnalysisSettings;
use cloakframe_engine::video::process::{Tools, VideoProcessor, VideoSettings};

#[cfg(test)]
#[path = "../../tests/common/mod.rs"]
mod test_support;

const USAGE: &str = "\
usage:
  cloakframe-cli run --output DIR --ort-library FILE [--models DIR]
                     [--faces yolo5face-n|yunet|off] [--plates on|off] [--tiles on|off]
                     [--gpu on|off] [--gpu-pack DIR] [--sensitivity 1..5]
                     [--method fill|mosaic|blur|image] [--image FILE]
                     [--mosaic-strength 4..12] [--shape rectangle|ellipse]
                     [--coverage narrow|standard|wide] [--review required|off]
                     [--keep-metadata [--keep-gps]] [--recursive] [--workers N] [--sessions DIR]
                     [--videos --ffmpeg FILE --ffprobe FILE [--mask X,Y,W,H...]
                      [--video-codec h264|hevc] [--video-quality high|balanced|space-saver]
                       [--hardware-encode on|off] [--remove-audio]] [--] INPUT...
  cloakframe-cli review --session ID --decisions FILE [--faces yolo5face-n|yunet|off]
                         [--plates on|off] [--tiles on|off] [--sensitivity 1..5]
                          [--method fill|mosaic|blur|image] [--image FILE]
                          [--mosaic-strength 4..12] [--shape rectangle|ellipse]
                        [--coverage narrow|standard|wide]
                        [--keep-metadata [--keep-gps]] [--workers N] [--sessions DIR]
                        [--videos --ffmpeg FILE --ffprobe FILE [--mask X,Y,W,H...]
                        [--video-codec h264|hevc]
                         [--video-quality high|balanced|space-saver]
                         [--hardware-encode on|off] [--remove-audio]]
  cloakframe-cli models [--models DIR]
  cloakframe-cli models fetch [--accept-terms] [--models DIR] yolo5face-n|yunet|plates...
  cloakframe-cli sessions [--sessions DIR]
  cloakframe-cli gpu-pack [--gpu-pack DIR]
  cloakframe-cli gpu-pack fetch [--accept-terms] [--gpu-pack DIR]
  cloakframe-cli gpu-pack remove [--gpu-pack DIR]
  cloakframe-cli --version

--ort-library is the ONNX Runtime library to load. --models is the folder that holds the model
files under their published names; each must be the one this build pins. By default it is the
app's model folder, into which models CloakFrame 1.12.1 downloaded are copied. models lists the
models with their terms, and models fetch downloads them from their projects on GitHub (nothing
is uploaded). YOLO5Face-n is for non-commercial use only; --accept-terms accepts that.
--faces picks the face model (default yolo5face-n) and --plates turns license plates on or off
(default off). --tiles off detects each photo in one whole view only; by default overlapping
tiles are detected as well, which finds small faces in large photos at more cost. --gpu off keeps every model on the CPU; by default each runs on the GPU where this
build can, and a model the GPU fails moves to the CPU for the rest of the run. --shape ellipse
masks an ellipse in the padded box, which still covers all of the detected box; by default the
whole padded box is masked. --coverage is how far past each detected box the mask reaches on
every side: narrow 8%, standard 18% (the default, as in 1.12.1) or wide 30% of the box's size.
--method selects solid fill (default), mosaic, blur with soft edges, or a custom image.
--method image requires --image FILE on run and review. --mosaic-strength is the number of
cells along the short side of the mask, from 4 to 12 (default 8).
--sensitivity sets the face and plate score thresholds from 1 (0.70) to 5 (0.30);
the default is 3 (0.50). After --, arguments are positional, even if they start with --.
Pass review the same analysis and output settings, including video options, that made the
session. Decisions on items analyzed with other settings are refused. A decision may carry its
item's key from the session (the revision's key); one made for another input, models, settings or
timeline is refused.
On Linux x86_64, run uses the NVIDIA GPU pack for GPU detection when it is installed: ONNX Runtime's CUDA
build and the NVIDIA libraries it needs, about 1.3 GB, which gpu-pack fetch downloads from GitHub
and PyPI. The NVIDIA CUDA Toolkit EULA and the cuDNN Software License Agreement apply to it;
--accept-terms accepts them. --gpu-pack is the folder that holds it, by default the app's.
--videos processes MP4, MOV, M4V and WebM files as well, with the given FFmpeg and ffprobe.
Every frame of a video is detected with the same models and settings as photos, and what is
tracked is masked; each --mask area (display pixels, repeatable) is masked in every frame as
well. A video waiting for review keeps its frame-by-frame records in the session folder until
it is published or the session is done; the session lists its tracks, and a decision can leave
tracks unmasked (excluded_tracks) or add tracks drawn by hand (added_tracks). review renders a
video again only from the same bytes and timeline it analyzed. Videos are written as MP4, H.264
by default at high quality; --hardware-encode off skips the hardware encoders, and one that
fails during the run leaves the item and the rest of the run to software. --remove-audio
omits all audio from video outputs; by default audio is kept.
Test builds also take --synthetic, and with it --videos, to run without a media pipeline, and
--fixed-detection X,Y,W,H in place of --ort-library, which finds that face (in the pixels of
the image the models are given) in every image; use it with --tiles off.

Ctrl+C cancels: items in progress stop and nothing more is published. A second Ctrl+C exits at
once. Closing the terminal only cancels.

exit status: 0 done, 1 failed or refused items or a failed run, 2 usage error, 3 items wait for
review, 130 cancelled";

const DONE: u8 = 0;
const FAILED: u8 = 1;
const USAGE_ERROR: u8 = 2;
const NEEDS_REVIEW: u8 = 3;
const CANCELLED: u8 = 130;

// Keep these scores in sync with the desktop slider so saved reviews have the same fingerprint.
const SENSITIVITY_SCORES: [f32; 5] = [0.70, 0.60, 0.50, 0.40, 0.30];

#[derive(Debug)]
enum CliError {
    /// The command line itself is wrong; the usage text follows the message.
    Usage(String),
    /// Something failed while carrying out a valid command.
    Failed(String),
}

fn usage(message: impl Into<String>) -> CliError {
    CliError::Usage(message.into())
}

fn failed(message: impl Into<String>) -> CliError {
    CliError::Failed(message.into())
}

struct Args {
    rest: std::iter::Peekable<std::vec::IntoIter<String>>,
}

impl Args {
    fn value(&mut self, flag: &str) -> Result<String, String> {
        if self.rest.peek().is_some_and(|arg| arg == "--") {
            return Err(format!("{flag} needs a value"));
        }
        self.rest
            .next()
            .ok_or_else(|| format!("{flag} needs a value"))
    }
}

#[derive(Default)]
struct Options {
    output: Option<PathBuf>,
    review: Option<ReviewMode>,
    recursive: bool,
    videos: bool,
    workers: Option<usize>,
    sessions: Option<PathBuf>,
    synthetic: bool,
    session: Option<String>,
    decisions: Option<PathBuf>,
    ort_library: Option<PathBuf>,
    gpu_pack: Option<PathBuf>,
    models: Option<PathBuf>,
    faces: Option<Option<FaceModel>>,
    plates: Option<bool>,
    tiles: Option<bool>,
    method: Option<Method>,
    image: Option<PathBuf>,
    mosaic_strength: Option<MosaicStrength>,
    sensitivity_score: Option<f32>,
    shape: Option<Shape>,
    coverage: Option<Padding>,
    gpu: Option<Acceleration>,
    keep_metadata: bool,
    keep_gps: bool,
    accept_terms: bool,
    ffmpeg: Option<PathBuf>,
    ffprobe: Option<PathBuf>,
    masks: Vec<Rect>,
    fixed_detection: Option<Rect>,
    video_codec: Option<OutputCodec>,
    video_quality: Option<Quality>,
    hardware_encode: Option<bool>,
    remove_audio: bool,
    inputs: Vec<PathBuf>,
}

fn parse_rect(flag: &str, value: &str) -> Result<Rect, String> {
    let fields: Vec<f32> = value
        .split(',')
        .map(|v| v.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("{flag} is X,Y,W,H in pixels, not {value}"))?;
    let [x, y, width, height] = fields[..] else {
        return Err(format!("{flag} is X,Y,W,H in pixels, not {value}"));
    };
    Rect::new(x, y, width, height).map_err(|e| format!("{flag} {value}: {e}"))
}

fn option_allowed(command: &str, flag: &str) -> bool {
    match command {
        "run" => !matches!(flag, "--session" | "--decisions" | "--accept-terms"),
        "review" => !matches!(
            flag,
            "--output"
                | "--review"
                | "--recursive"
                | "--ort-library"
                | "--gpu"
                | "--gpu-pack"
                | "--models"
                | "--accept-terms"
                | "--fixed-detection"
        ),
        "models" => matches!(flag, "--models" | "--accept-terms"),
        "gpu-pack" => matches!(flag, "--gpu-pack" | "--accept-terms"),
        "sessions" => flag == "--sessions",
        _ => unreachable!("only recognized subcommands are parsed"),
    }
}

fn parse(command: &str, args: Vec<String>) -> Result<Options, String> {
    let mut args = Args {
        rest: args.into_iter().peekable(),
    };
    let mut o = Options::default();
    while let Some(arg) = args.rest.next() {
        if arg == "--" {
            o.inputs.extend(args.rest.map(PathBuf::from));
            break;
        }
        if arg.starts_with("--") && !option_allowed(command, &arg) {
            return Err(format!("{command} does not take {arg}"));
        }
        match arg.as_str() {
            "--output" => o.output = Some(args.value(&arg)?.into()),
            "--review" => {
                o.review = Some(match args.value(&arg)?.as_str() {
                    "required" => ReviewMode::Required,
                    "off" => ReviewMode::Off,
                    other => return Err(format!("--review is required or off, not {other}")),
                })
            }
            "--recursive" => o.recursive = true,
            "--videos" => o.videos = true,
            "--workers" => {
                let value = args.value(&arg)?;
                o.workers =
                    Some(value.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
                        format!("--workers needs a positive number, not {value}")
                    })?);
            }
            "--sessions" => o.sessions = Some(args.value(&arg)?.into()),
            "--synthetic" => o.synthetic = true,
            "--session" => o.session = Some(args.value(&arg)?),
            "--decisions" => o.decisions = Some(args.value(&arg)?.into()),
            "--ort-library" => o.ort_library = Some(args.value(&arg)?.into()),
            "--gpu-pack" => o.gpu_pack = Some(args.value(&arg)?.into()),
            "--models" => o.models = Some(args.value(&arg)?.into()),
            "--faces" => {
                o.faces = Some(match args.value(&arg)?.as_str() {
                    "yolo5face-n" => Some(FaceModel::Yolo5FaceN),
                    "yunet" => Some(FaceModel::YuNet),
                    "off" => None,
                    other => {
                        return Err(format!("--faces is yolo5face-n, yunet or off, not {other}"));
                    }
                })
            }
            "--plates" => {
                o.plates = Some(match args.value(&arg)?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => return Err(format!("--plates is on or off, not {other}")),
                })
            }
            "--tiles" => {
                o.tiles = Some(match args.value(&arg)?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => return Err(format!("--tiles is on or off, not {other}")),
                })
            }
            "--method" => {
                o.method = Some(match args.value(&arg)?.as_str() {
                    "fill" => Method::Fill,
                    "mosaic" => Method::Mosaic,
                    "blur" => Method::Blur,
                    "image" => Method::CustomImage,
                    other => {
                        return Err(format!(
                            "--method is fill, mosaic, blur or image, not {other}"
                        ));
                    }
                })
            }
            "--image" => o.image = Some(args.value(&arg)?.into()),
            "--mosaic-strength" => {
                let value = args.value(&arg)?;
                o.mosaic_strength = Some(
                    value
                        .parse::<u8>()
                        .ok()
                        .and_then(|cells| MosaicStrength::new(cells).ok())
                        .ok_or_else(|| {
                            format!("--mosaic-strength needs an integer from 4 to 12, not {value}")
                        })?,
                );
            }
            "--sensitivity" => {
                let value = args.value(&arg)?;
                o.sensitivity_score = Some(
                    value
                        .parse::<usize>()
                        .ok()
                        .and_then(|step| step.checked_sub(1))
                        .and_then(|index| SENSITIVITY_SCORES.get(index).copied())
                        .ok_or_else(|| {
                            format!("--sensitivity needs an integer from 1 to 5, not {value}")
                        })?,
                );
            }
            "--shape" => {
                o.shape = Some(match args.value(&arg)?.as_str() {
                    "rectangle" => Shape::Rectangle,
                    "ellipse" => Shape::Ellipse,
                    other => return Err(format!("--shape is rectangle or ellipse, not {other}")),
                })
            }
            "--coverage" => {
                o.coverage = Some(match args.value(&arg)?.as_str() {
                    "narrow" => Padding::NARROW,
                    "standard" => Padding::default(),
                    "wide" => Padding::WIDE,
                    other => {
                        return Err(format!(
                            "--coverage is narrow, standard or wide, not {other}"
                        ));
                    }
                })
            }
            "--gpu" => {
                o.gpu = Some(match args.value(&arg)?.as_str() {
                    "on" => Acceleration::Gpu,
                    "off" => Acceleration::CpuOnly,
                    other => return Err(format!("--gpu is on or off, not {other}")),
                })
            }
            "--keep-metadata" => o.keep_metadata = true,
            "--keep-gps" => o.keep_gps = true,
            "--accept-terms" => o.accept_terms = true,
            "--ffmpeg" => o.ffmpeg = Some(args.value(&arg)?.into()),
            "--ffprobe" => o.ffprobe = Some(args.value(&arg)?.into()),
            "--mask" => o.masks.push(parse_rect(&arg, &args.value(&arg)?)?),
            "--fixed-detection" => {
                o.fixed_detection = Some(parse_rect(&arg, &args.value(&arg)?)?);
            }
            "--video-codec" => {
                o.video_codec = Some(match args.value(&arg)?.as_str() {
                    "h264" => OutputCodec::H264,
                    "hevc" => OutputCodec::Hevc,
                    other => return Err(format!("--video-codec is h264 or hevc, not {other}")),
                })
            }
            "--video-quality" => {
                o.video_quality = Some(match args.value(&arg)?.as_str() {
                    "high" => Quality::High,
                    "balanced" => Quality::Balanced,
                    "space-saver" => Quality::SpaceSaver,
                    other => {
                        return Err(format!(
                            "--video-quality is high, balanced or space-saver, not {other}"
                        ));
                    }
                })
            }
            "--hardware-encode" => {
                o.hardware_encode = Some(match args.value(&arg)?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => return Err(format!("--hardware-encode is on or off, not {other}")),
                })
            }
            "--remove-audio" => o.remove_audio = true,
            flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ => o.inputs.push(arg.into()),
        }
    }
    if matches!(command, "review" | "sessions")
        && let Some(input) = o.inputs.first()
    {
        return Err(format!(
            "{command} does not take positional arguments: {}",
            input.display()
        ));
    }
    if o.accept_terms
        && o.inputs
            .first()
            .is_none_or(|word| word.as_os_str() != "fetch")
    {
        return Err(format!("--accept-terms is only for {command} fetch"));
    }
    if o.keep_gps && !o.keep_metadata {
        return Err("--keep-gps needs --keep-metadata".into());
    }
    match (o.method, &o.image) {
        (Some(Method::CustomImage), None) => return Err("--method image needs --image FILE".into()),
        (Some(Method::CustomImage), Some(_)) | (_, None) => {}
        (_, Some(_)) => return Err("--image can only be used with --method image".into()),
    }
    let video_flags = o.ffmpeg.is_some()
        || o.ffprobe.is_some()
        || !o.masks.is_empty()
        || o.video_codec.is_some()
        || o.video_quality.is_some()
        || o.hardware_encode.is_some()
        || o.remove_audio;
    if video_flags && !o.videos {
        return Err("the video options need --videos".into());
    }
    Ok(o)
}

fn session_store(o: &Options) -> Result<SessionStore, CliError> {
    if let Some(dir) = &o.sessions {
        return Ok(SessionStore::new(dir));
    }
    cloakframe_engine::app_dirs::data_dir()
        .map(|dir| SessionStore::new(dir.join("sessions")))
        .ok_or_else(|| failed("no app data folder for this user; pass --sessions DIR"))
}

fn detection_models(o: &Options) -> Result<DetectionModels, CliError> {
    let default = DetectionModels::default();
    DetectionModels::new(
        o.faces.unwrap_or(default.face()),
        o.plates.unwrap_or(default.plates()),
    )
    .map_err(|e| usage(format!("{e}: --faces off needs --plates on")))
}

fn photo_settings(o: &Options) -> Result<PhotoSettings, CliError> {
    let metadata = if o.keep_metadata {
        MetadataPolicy::Allowlist { gps: o.keep_gps }
    } else {
        MetadataPolicy::Strip
    };
    let models = detection_models(o)?;
    let defaults = models.default_thresholds();
    let score = o.sensitivity_score.unwrap_or(SENSITIVITY_SCORES[2]);
    let with_score = |t: KindThresholds| {
        KindThresholds::new(score, t.nms_iou()).expect("a sensitivity score is a valid threshold")
    };
    let style = MaskStyle::default();
    let method = o.method.unwrap_or(style.method);
    let overlay = o
        .image
        .as_deref()
        .map(load_overlay)
        .transpose()
        .map_err(|e| failed(e.to_string()))?;
    Ok(PhotoSettings {
        models,
        thresholds: Thresholds {
            face: with_score(defaults.face),
            plate: with_score(defaults.plate),
        },
        tiles: o.tiles.unwrap_or(PhotoSettings::default().tiles),
        style: MaskStyle {
            method,
            shape: o.shape.unwrap_or(style.shape),
            padding: o.coverage.unwrap_or_default(),
            soft_edges: method == Method::Blur,
            mosaic_strength: o.mosaic_strength.unwrap_or(style.mosaic_strength),
            ..style
        },
        overlay,
        metadata,
    })
}

fn video_settings(o: &Options, photo: &PhotoSettings) -> VideoSettings {
    let default = VideoSettings::default();
    VideoSettings {
        codec: o.video_codec.unwrap_or(default.codec),
        quality: o.video_quality.unwrap_or(default.quality),
        hardware_encode: o.hardware_encode.unwrap_or(default.hardware_encode),
        remove_audio: o.remove_audio,
        masks: o.masks.clone(),
        style: photo.style,
        overlay: photo.overlay.clone(),
        analysis: AnalysisSettings {
            models: photo.models,
            thresholds: photo.thresholds,
            tiles: photo.tiles,
            ..AnalysisSettings::default()
        },
    }
}

/// Photos, and with --videos videos masked with the given areas, their records in `records`.
fn media_processor(o: &Options, records: PathBuf) -> Result<MediaProcessor, CliError> {
    if o.synthetic {
        return Err(usage("this build has no synthetic processor"));
    }
    let photo = PhotoProcessor::new(photo_settings(o)?).map_err(|e| failed(e.to_string()))?;
    if !o.videos {
        return Ok(MediaProcessor::new(photo, None));
    }
    let tools = Tools {
        ffmpeg: o
            .ffmpeg
            .clone()
            .ok_or_else(|| usage("--videos needs --ffmpeg FILE"))?,
        ffprobe: o
            .ffprobe
            .clone()
            .ok_or_else(|| usage("--videos needs --ffprobe FILE"))?,
    };
    let settings = video_settings(o, photo.settings());
    Ok(MediaProcessor::new(
        photo,
        Some(VideoProcessor::new(tools, settings, records).map_err(|e| failed(e.to_string()))?),
    ))
}

fn spawn(detector: Box<dyn Detector>) -> Result<DetectorHandle, CliError> {
    startup::spawn(detector).map_err(|e| failed(e.to_string()))
}

fn without_models() -> Result<Started, CliError> {
    startup::without_models().map_err(|e| failed(e.to_string()))
}

fn model_name(model: ModelId) -> &'static str {
    match model {
        ModelId::Yolo5FaceN => "YOLO5Face-n",
        ModelId::YuNet => "YuNet",
        ModelId::PlateYolov9T => "the license-plate model",
    }
}

/// The name `models fetch` takes.
fn fetch_name(model: ModelId) -> &'static str {
    match model {
        ModelId::Yolo5FaceN => "yolo5face-n",
        ModelId::YuNet => "yunet",
        ModelId::PlateYolov9T => "plates",
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// The model folder: --models, or the app's (`true`).
fn model_store(o: &Options) -> Result<(ModelStore, bool), CliError> {
    if let Some(dir) = &o.models {
        return Ok((ModelStore::new(dir), false));
    }
    cloakframe_engine::app_dirs::model_dir()
        .map(|dir| (ModelStore::new(dir), true))
        .ok_or_else(|| failed("no app data folder for this user; pass --models DIR"))
}

/// The GPU pack's folder: --gpu-pack, or the app's.
fn gpu_pack(o: &Options) -> Option<GpuPack> {
    o.gpu_pack
        .clone()
        .or_else(|| cloakframe_engine::app_dirs::data_dir().map(|d| d.join("gpu")))
        .map(GpuPack::new)
}

/// Loads ONNX Runtime from `library` (or the GPU pack) and the models from `store`, and says
/// where each runs.
fn detector(
    library: &Path,
    gpu_pack: Option<&GpuPack>,
    (store, app_folder): &(ModelStore, bool),
    models: DetectionModels,
    acceleration: Acceleration,
) -> Result<Started, CliError> {
    let started = startup::with_models(
        library,
        gpu_pack,
        store,
        *app_folder,
        models,
        acceleration,
        |n| note(format_args!("{n}")),
    )
    .map_err(|e| match e {
        StartError::Load(e @ LoadError::Missing { model, .. }) => failed(format!(
            "{e}; download it with `cloakframe-cli models fetch {}{}`",
            fetch_name(model),
            if *app_folder { "" } else { " --models DIR" }
        )),
        e => failed(e.to_string()),
    })?;
    for m in started.backends.get() {
        match &m.fallback {
            Some(f) => note(format_args!(
                "{} runs on the CPU: it could not start on {} ({})",
                model_name(m.model),
                f.from,
                f.reason
            )),
            None => note(format_args!(
                "{} runs on {}",
                model_name(m.model),
                m.backend
            )),
        }
    }
    Ok(started)
}

/// Models the GPU failed during the run. The item it failed on is noted in the report.
fn print_fallbacks(backends: &[ModelBackend]) {
    for m in backends {
        if let Some(f) = m.fallback.as_ref().filter(|f| !f.at_start) {
            note(format_args!(
                "{} moved to the CPU for the rest of the run: {} failed ({})",
                model_name(m.model),
                f.from,
                f.reason
            ));
        }
    }
}

/// A line of the results. Once the terminal is gone (a hangup) or the reader stops reading, the
/// line has nowhere to go; a failed write is dropped so it does not change the exit status.
fn out(line: impl fmt::Display) {
    let _ = writeln!(io::stdout().lock(), "{line}");
}

/// A message on stderr, dropped like [`out`] when stderr is gone.
fn note(line: impl fmt::Display) {
    let _ = writeln!(io::stderr().lock(), "{line}");
}

fn state_label(state: ItemState) -> &'static str {
    match state {
        ItemState::Published(PublishBasis::AutomaticUnreviewed) => {
            "published (automatic, unreviewed)"
        }
        ItemState::Published(PublishBasis::Reviewed) => "published (reviewed)",
        ItemState::Published(PublishBasis::ExportedWithWarnings) => "exported with warnings",
        ItemState::Published(PublishBasis::ExportedWithoutAnonymization) => {
            "exported without anonymization"
        }
        ItemState::NeedsReview => "needs review",
        ItemState::Failed => "failed",
        ItemState::Cancelled => "cancelled",
        ItemState::Queued
        | ItemState::Analyzed
        | ItemState::ReadyForRender(_)
        | ItemState::Rendering(_)
        | ItemState::Verified(_) => "unfinished",
    }
}

fn describe(e: &CoverageEvidence) -> String {
    match &e.problem {
        Problem::CappedCandidates { kept, found, .. } => {
            format!("detection limit reached: {kept} of {found} kept")
        }
        Problem::FailedFrame { frame } => format!("frame {frame} could not be analyzed"),
        Problem::UnresolvedGap {
            detection,
            first,
            last,
            ..
        } => {
            let subject = match detection {
                DetectionKind::Face => "face",
                DetectionKind::Plate => "license plate",
            };
            format!("{subject} lost in frames {first}–{last}")
        }
        Problem::WeakCandidate { score, .. } => format!("weak candidate (score {score:.2})"),
    }
}

fn print_report(report: &RunReport) {
    for o in &report.items {
        let mut line = format!(
            "{}\t{}\t{}",
            o.item.0,
            state_label(o.state),
            o.input.display()
        );
        if let Some(failure) = &o.failure {
            line.push_str(&format!("\t{failure}"));
        }
        if o.state == ItemState::NeedsReview {
            for e in o.analysis.evidence.iter().filter(|e| !e.is_resolved()) {
                line.push_str(&format!("\t{}", describe(e)));
            }
        }
        for note in &o.notes {
            line.push_str(&format!("\t{note}"));
        }
        out(line);
    }
}

/// The code for two outcomes at once: a failure outweighs items waiting for review.
fn worse(a: u8, b: u8) -> u8 {
    let rank = |code| match code {
        FAILED => 2,
        NEEDS_REVIEW => 1,
        _ => 0,
    };
    if rank(b) > rank(a) { b } else { a }
}

fn exit_for(report: &RunReport) -> u8 {
    if report.count(|s| matches!(s, ItemState::Failed | ItemState::Cancelled)) > 0 {
        FAILED
    } else if report.count(|s| s == ItemState::NeedsReview) > 0 {
        NEEDS_REVIEW
    } else {
        DONE
    }
}

fn execute<P: ItemProcessor>(
    job: Job,
    processor: Arc<P>,
    detector: DetectorHandle,
    cancel: &CancelToken,
) -> Result<RunReport, CliError> {
    let handle = start_under(job, processor, detector, cancel)
        .map_err(|e| failed(format!("cannot start the run: {e}")))?;
    Ok(handle.wait())
}

fn run(o: Options, cancel: &CancelToken) -> Result<u8, CliError> {
    let output = o
        .output
        .clone()
        .ok_or_else(|| usage("run needs --output DIR"))?;
    if o.inputs.is_empty() {
        return Err(usage("run needs at least one input"));
    }
    let store = session_store(&o)?;
    let session = SessionId::generate();
    #[cfg(feature = "synthetic")]
    if o.synthetic {
        let processor = cloakframe_engine::synthetic::SyntheticProcessor;
        return run_with(
            &o,
            &output,
            processor,
            without_models,
            (store, session),
            cancel,
        );
    }
    let processor = media_processor(&o, store.records_dir(&session))?;
    #[cfg(feature = "synthetic")]
    if let Some(found) = o.fixed_detection {
        let detector = || {
            Ok(Started {
                handle: spawn(Box::new(cloakframe_engine::synthetic::FixedDetection(
                    found,
                )))?,
                backends: cloakframe_engine::detect::fallback::Backends::default(),
            })
        };
        return run_with(&o, &output, processor, detector, (store, session), cancel);
    }
    #[cfg(not(feature = "synthetic"))]
    if o.fixed_detection.is_some() {
        return Err(usage("this build has no fixed detection"));
    }
    let models = detection_models(&o)?;
    let library = o
        .ort_library
        .clone()
        .ok_or_else(|| usage("run needs --ort-library FILE"))?;
    let models_store = model_store(&o)?;
    let acceleration = o.gpu.unwrap_or_default();
    let pack = gpu_pack(&o);
    run_with(
        &o,
        &output,
        processor,
        || detector(&library, pack.as_ref(), &models_store, models, acceleration),
        (store, session),
        cancel,
    )
}

/// The detector is made only once the scan found something to analyze. The session's id is
/// chosen up front, as its records folder holds the videos' analysis during the run.
fn run_with<P: ItemProcessor>(
    o: &Options,
    output: &Path,
    processor: P,
    detector: impl FnOnce() -> Result<Started, CliError>,
    (store, id): (SessionStore, SessionId),
    cancel: &CancelToken,
) -> Result<u8, CliError> {
    let lock = hold(&store, &id)?;
    let scanned = scan(
        &ScanRequest {
            inputs: o.inputs.clone(),
            recursive: o.recursive,
            include_videos: o.videos,
            output: Some(output.to_path_buf()),
        },
        cancel,
    )
    .map_err(|_| failed("scan cancelled"))?;
    for issue in &scanned.issues {
        note(format_args!(
            "cannot read {}: {:?}",
            issue.path.display(),
            issue.kind
        ));
    }
    for (extension, count) in &scanned.skipped {
        let shown = if extension.is_empty() {
            "(none)"
        } else {
            extension
        };
        note(format_args!(
            "skipped {count} file(s) of unsupported type {shown}"
        ));
    }
    if scanned.videos_left_out > 0 {
        note(format_args!(
            "skipped {} video(s); --videos processes them",
            scanned.videos_left_out
        ));
    }
    let workers = o
        .workers
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
    let (job, plan) = job_from_scan(
        &scanned.files,
        output,
        o.review.unwrap_or(ReviewMode::Required),
        workers,
    );
    remove_stale_outputs(&job);
    let started = if job.items.is_empty() {
        without_models()?
    } else {
        detector()?
    };
    let processor = Arc::new(processor);
    let report = execute(job, Arc::clone(&processor), started.handle, cancel)?;
    let Kept {
        saved,
        cleaned,
        left_out,
    } = keep_for_review(
        lock,
        &report,
        &plan,
        output,
        |input| processor.fingerprint(input),
        None,
    );
    print_report(&report);
    print_fallbacks(&started.backends.get());
    for (item, reason) in &left_out {
        out(format_args!("{}\tnot kept for review\t{reason}", item.0));
    }
    let mut code = exit_for(&report);
    if let Err(e) = cleaned {
        note(format_args!(
            "cannot remove the video analysis records in {}: {e}",
            store.records_dir(&id).display()
        ));
        code = worse(code, FAILED);
    }
    if let Some(saved) = saved {
        saved.map_err(|e| failed(format!("cannot save the review session: {e}")))?;
        out(format_args!("session\t{}", id.as_str()));
    }
    if !scanned.issues.is_empty() || !left_out.is_empty() {
        code = worse(code, FAILED);
    }
    Ok(code)
}

/// Removes the records runs that ended abnormally left, then holds session `id` for this
/// process (see [`SessionStore::lock`]).
fn hold(store: &SessionStore, id: &SessionId) -> Result<SessionLock, CliError> {
    match store.sweep() {
        Ok(left) => {
            for (path, e) in left {
                note(format_args!(
                    "cannot remove the video analysis records left in {}: {e}",
                    path.display()
                ));
            }
        }
        Err(e) => note(format_args!(
            "cannot look for video analysis records left in {}: {e}",
            store.dir().display()
        )),
    }
    store.lock(id).map_err(|e| match e {
        SessionError::InUse => failed(e.to_string()),
        e => failed(format!(
            "cannot lock the review session in {}: {e}",
            store.dir().display()
        )),
    })
}

fn review(o: Options, cancel: &CancelToken) -> Result<u8, CliError> {
    let id = o
        .session
        .as_deref()
        .and_then(SessionId::parse)
        .ok_or_else(|| usage("review needs --session ID (as printed by run)"))?;
    let store = session_store(&o)?;
    #[cfg(feature = "synthetic")]
    if o.synthetic {
        let processor = cloakframe_engine::synthetic::SyntheticProcessor;
        return review_with(&o, processor, (store, id), cancel);
    }
    let processor = media_processor(&o, store.records_dir(&id))?;
    review_with(&o, processor, (store, id), cancel)
}

fn review_with<P: ItemProcessor>(
    o: &Options,
    processor: P,
    (store, id): (SessionStore, SessionId),
    cancel: &CancelToken,
) -> Result<u8, CliError> {
    let decisions_path = o
        .decisions
        .clone()
        .ok_or_else(|| usage("review needs --decisions FILE"))?;
    let mut lock = hold(&store, &id)?;
    let mut session = store.load(&id).map_err(|e| failed(e.to_string()))?;
    let has_videos = session
        .items
        .iter()
        .any(|i| matches!(i.media, StoredMedia::Video { .. }));
    if has_videos && !o.videos {
        return Err(usage(
            "the session holds videos; review them with --videos --ffmpeg FILE --ffprobe FILE and the video options run was given",
        ));
    }
    let decisions: ReviewDecisions = serde_json::from_slice(
        &std::fs::read(&decisions_path)
            .map_err(|e| failed(format!("cannot read the decisions: {e}")))?,
    )
    .map_err(|e| failed(format!("the decisions file is not valid: {e}")))?;

    let applied = apply(&mut session, &decisions, |input| {
        processor.fingerprint(input)
    });
    for (item, rejection) in &applied.rejected {
        out(format_args!("{}\trefused\t{rejection}", item.0));
    }
    let mut code = if applied.rejected.is_empty() {
        DONE
    } else {
        FAILED
    };
    let mut resumed = None;
    if !applied.jobs.is_empty() {
        let job = Job {
            items: applied.jobs,
            review: ReviewMode::Required,
            workers: o.workers.unwrap_or(1),
        };
        remove_stale_outputs(&job);
        // Resumed items are not analyzed again, so no model is loaded.
        let report = execute(
            job,
            Arc::new(processor),
            spawn(Box::new(NoDetections))?,
            cancel,
        )?;
        let finished: Vec<_> = report
            .items
            .iter()
            .filter(|o| matches!(o.state, ItemState::Published(_)))
            .map(|o| o.item)
            .collect();
        session.items.retain(|i| !finished.contains(&i.item));
        code = worse(code, exit_for(&report));
        resumed = Some(report);
    }
    // Stored before the report is written, which can fail once the terminal is gone. The
    // records of the published videos go with them.
    let stored = if session.items.is_empty() {
        lock.remove()
            .map_err(|e| failed(format!("cannot remove the finished session: {e}")))
    } else {
        if code == DONE {
            code = NEEDS_REVIEW;
        }
        lock.save(&session)
            .map_err(|e| failed(format!("cannot save the review session: {e}")))
            .and_then(|()| {
                lock.prune(&session).map_err(|e| {
                    failed(format!(
                        "cannot remove the video analysis records in {}: {e}",
                        store.records_dir(&id).display()
                    ))
                })
            })
    };
    if let Some(report) = &resumed {
        print_report(report);
    }
    stored?;
    Ok(code)
}

fn models(o: Options, cancel: &CancelToken) -> Result<u8, CliError> {
    let words: Vec<String> = o
        .inputs
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let (store, app_folder) = model_store(&o)?;
    match words.split_first() {
        None => list_models(&store, app_folder),
        Some((command, names)) if command == "fetch" => {
            fetch_models(&store, app_folder, names, o.accept_terms, cancel)
        }
        Some((other, _)) => Err(usage(format!("models takes fetch or nothing, not {other}"))),
    }
}

fn list_models(store: &ModelStore, app_folder: bool) -> Result<u8, CliError> {
    if app_folder {
        startup::import_legacy(store, MODEL_FILES.iter().map(|f| f.model), &mut |n| {
            note(format_args!("{n}"))
        })
        .map_err(|e| failed(e.to_string()))?;
    }
    for file in &MODEL_FILES {
        let status = match store.status(file.model) {
            Ok(Status::Present) => "present",
            Ok(Status::Missing) => "missing",
            Ok(Status::Different) => "not the pinned file",
            Err(e) => {
                return Err(failed(format!(
                    "cannot read {}: {e}",
                    store.path(file.model).display()
                )));
            }
        };
        out(format_args!(
            "{}\t{status}\t{}\t{}",
            fetch_name(file.model),
            megabytes(file.size),
            file.terms.license
        ));
        out(format_args!("\t{}", file.terms.summary));
        out(format_args!("\t{}", file.terms.source));
    }
    out(format_args!("folder\t{}", store.dir().display()));
    Ok(DONE)
}

fn fetch_models(
    store: &ModelStore,
    app_folder: bool,
    names: &[String],
    accept_terms: bool,
    cancel: &CancelToken,
) -> Result<u8, CliError> {
    if names.is_empty() {
        return Err(usage("models fetch needs yolo5face-n, yunet or plates"));
    }
    let mut wanted = Vec::new();
    for name in names {
        let model = MODEL_FILES
            .iter()
            .map(|f| f.model)
            .find(|&m| fetch_name(m) == name)
            .ok_or_else(|| {
                usage(format!(
                    "models fetch takes yolo5face-n, yunet or plates, not {name}"
                ))
            })?;
        if !wanted.contains(&model) {
            wanted.push(model);
        }
    }
    if app_folder {
        startup::import_legacy(store, wanted.iter().copied(), &mut |n| {
            note(format_args!("{n}"))
        })
        .map_err(|e| failed(e.to_string()))?;
    }
    let mut needed = Vec::new();
    for model in wanted {
        match store.status(model) {
            Ok(Status::Present) => {
                note(format_args!(
                    "{} is already in {}",
                    model_name(model),
                    store.dir().display()
                ));
            }
            Ok(Status::Missing | Status::Different) => needed.push(model),
            Err(e) => {
                return Err(failed(format!(
                    "cannot read {}: {e}",
                    store.path(model).display()
                )));
            }
        }
    }
    let restricted: Vec<_> = needed
        .iter()
        .map(|&m| model_file(m))
        .filter(|f| f.terms.non_commercial_only)
        .collect();
    if !accept_terms && !restricted.is_empty() {
        for file in restricted {
            note(format_args!(
                "{}: {}",
                model_name(file.model),
                file.terms.summary
            ));
        }
        return Err(usage(
            "pass --accept-terms to download a model whose terms limit its use",
        ));
    }
    let https = Https::default();
    for model in needed {
        let file = model_file(model);
        note(format_args!(
            "downloading {} ({}): {}",
            model_name(model),
            megabytes(file.size),
            file.terms.summary
        ));
        download(store, model, &https, cancel, &mut |_| {})
            .map_err(|e| failed(format!("cannot download {}: {e}", model_name(model))))?;
        out(format_args!(
            "{}\t{}",
            fetch_name(model),
            store.path(model).display()
        ));
    }
    Ok(DONE)
}

fn gpu_pack_command(o: Options, cancel: &CancelToken) -> Result<u8, CliError> {
    let pack = gpu_pack(&o)
        .ok_or_else(|| failed("no app data folder for this user; pass --gpu-pack DIR"))?;
    let words: Vec<String> = o
        .inputs
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    match words.as_slice() {
        [] => {
            let status = match pack.status() {
                PackStatus::Missing => "missing".to_owned(),
                PackStatus::Ready => "installed".to_owned(),
                PackStatus::Damaged(reason) => format!("damaged: {reason}"),
            };
            out(format_args!("{}\t{status}", pack.dir().display()));
            out(format_args!(
                "download {}, installed {}",
                megabytes(gpu_pack::download_size()),
                megabytes(gpu_pack::installed_size())
            ));
            for (name, url) in gpu_pack::TERMS {
                out(format_args!("{name}\t{url}"));
            }
            Ok(DONE)
        }
        [command] if command == "fetch" => {
            if pack.status() == PackStatus::Ready {
                note(format_args!(
                    "the GPU pack is already in {}",
                    pack.dir().display()
                ));
                return Ok(DONE);
            }
            if !o.accept_terms {
                for (name, url) in gpu_pack::TERMS {
                    note(format_args!("{name}: {url}"));
                }
                return Err(usage(
                    "pass --accept-terms to accept NVIDIA's terms and download",
                ));
            }
            note(format_args!(
                "downloading the GPU pack ({})",
                megabytes(gpu_pack::download_size())
            ));
            pack.install(&Https::gpu_pack(), cancel, &mut |_| {})
                .map_err(|e| failed(format!("cannot install the GPU pack: {e}")))?;
            out(format_args!("{}", pack.dir().display()));
            Ok(DONE)
        }
        [command] if command == "remove" => {
            pack.remove()
                .map_err(|e| failed(format!("cannot remove {}: {e}", pack.dir().display())))?;
            Ok(DONE)
        }
        _ => Err(usage("gpu-pack takes fetch, remove or nothing")),
    }
}

fn sessions(o: Options) -> Result<u8, CliError> {
    let store = session_store(&o)?;
    for id in store
        .list()
        .map_err(|e| failed(format!("cannot list sessions: {e}")))?
    {
        match store.load(&id) {
            Ok(s) => out(format_args!(
                "{}\t{} item(s)\t{}",
                id.as_str(),
                s.items.len(),
                s.output.display()
            )),
            Err(e) => out(format_args!("{}\tunreadable\t{e}", id.as_str())),
        }
    }
    Ok(DONE)
}

fn main() -> ExitCode {
    // SAFETY: the first statement of main; no other thread exists yet.
    #[allow(unsafe_code)]
    unsafe {
        cloakframe_engine::detect::runtime::disable_telemetry()
    };
    startup::disable_crash_dumps();
    let cancel = cancel_on_interrupt();
    let mut args = std::env::args().skip(1);
    let command = args.next();
    let rest: Vec<String> = args.collect();
    let result = match command.as_deref() {
        Some("--version") if rest.is_empty() => {
            out(format_args!("cloakframe-cli {}", env!("CARGO_PKG_VERSION")));
            Ok(DONE)
        }
        Some("--version") => Err(usage("--version does not take arguments")),
        Some(c @ ("run" | "review" | "models" | "gpu-pack" | "sessions")) => {
            parse(c, rest).map_err(usage).and_then(|o| match c {
                "run" => run(o, &cancel),
                "review" => review(o, &cancel),
                "models" => models(o, &cancel),
                "gpu-pack" => gpu_pack_command(o, &cancel),
                _ => sessions(o),
            })
        }
        _ => Err(usage("")),
    };
    let code = report(result);
    if cancel.is_cancelled() {
        return ExitCode::from(CANCELLED);
    }
    code
}

/// The first Ctrl+C (or SIGTERM) cancels; work in progress stops, temp outputs are removed and
/// nothing more is published. A second one exits at once. A hangup only ever cancels: closing a
/// terminal under zsh sends two, the kernel's and zsh's own.
fn cancel_on_interrupt() -> CancelToken {
    let cancel = CancelToken::new();
    #[cfg(unix)]
    let ignored = ignored_signals();
    let handler = cancel.clone();
    let mut interrupted = false;
    let installed = ctrlc::set_handler(move || {
        if interrupted {
            exit_now(CANCELLED);
        }
        interrupted = true;
        handler.cancel();
        note("cancelling; press Ctrl+C again to stop at once");
    });
    if let Err(e) = installed {
        note(format_args!(
            "warning: Ctrl+C will stop without cleaning up: {e}"
        ));
    }
    #[cfg(unix)]
    if !ignored.contains(&libc::SIGHUP) {
        cancel_on_hangups(cancel.clone());
    }
    #[cfg(unix)]
    ignore(&ignored);
    cancel
}

/// Ends the process at once, without exit handlers or static destructors. `std::process::exit`
/// runs ONNX Runtime's and CoreML's destructors while the inference thread is still working, which
/// now and then aborted the process ("pure virtual function called") instead of exiting.
#[allow(unsafe_code)]
fn exit_now(code: u8) -> ! {
    #[cfg(unix)]
    {
        // SAFETY: _exit ends the process; nothing after it runs.
        unsafe { libc::_exit(code.into()) }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        // SAFETY: the pseudo handle of the current process is always valid.
        unsafe { TerminateProcess(GetCurrentProcess(), code.into()) };
        unreachable!("terminating this process does not return")
    }
}

/// The signals this process started with ignored, as `nohup` does with SIGHUP and a script's
/// background job with SIGINT. ctrlc installs its handler over them, so they are ignored again
/// after it.
#[cfg(unix)]
#[allow(unsafe_code)]
fn ignored_signals() -> Vec<libc::c_int> {
    [libc::SIGINT, libc::SIGTERM, libc::SIGHUP]
        .into_iter()
        .filter(|&signal| {
            let mut current = std::mem::MaybeUninit::<libc::sigaction>::zeroed();
            // SAFETY: with no new action, sigaction only writes the current one into `current`,
            // which it then holds whole.
            unsafe {
                libc::sigaction(signal, std::ptr::null(), current.as_mut_ptr()) == 0
                    && current.assume_init().sa_sigaction == libc::SIG_IGN
            }
        })
        .collect()
}

/// What a hangup cancels, set before the handler is installed.
#[cfg(unix)]
static HUNG_UP: std::sync::OnceLock<CancelToken> = std::sync::OnceLock::new();

/// Replaces ctrlc's SIGHUP handler, which cannot tell a hangup from Ctrl+C.
#[cfg(unix)]
#[allow(unsafe_code)]
fn cancel_on_hangups(cancel: CancelToken) {
    extern "C" fn on_hangup(_: libc::c_int) {
        // Only an atomic load and store, and write(2): all a signal handler may do.
        if let Some(cancel) = HUNG_UP.get() {
            cancel.cancel();
        }
        let line = b"hung up; cancelling\n";
        // SAFETY: write(2) is async-signal-safe and reads only `line`; the errno pointer
        // belongs to the interrupted thread, whose errno must survive the write.
        unsafe {
            #[cfg(target_os = "linux")]
            let errno = libc::__errno_location();
            #[cfg(target_os = "macos")]
            let errno = libc::__error();
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let saved_errno = *errno;
            libc::write(libc::STDERR_FILENO, line.as_ptr().cast(), line.len());
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            {
                *errno = saved_errno;
            }
        }
    }
    let _ = HUNG_UP.set(cancel);
    // SAFETY: an all-zero sigaction is a valid value to fill in; the handler above is
    // async-signal-safe.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_hangup as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(libc::SIGHUP, &action, std::ptr::null_mut());
    }
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn ignore(signals: &[libc::c_int]) {
    for &signal in signals {
        // SAFETY: ignoring is a valid disposition for these signals, and no handler is replaced
        // that anything else still relies on.
        unsafe { libc::signal(signal, libc::SIG_IGN) };
    }
}

fn report(result: Result<u8, CliError>) -> ExitCode {
    match result {
        Ok(code) => ExitCode::from(code),
        Err(CliError::Failed(message)) => {
            note(format_args!("error: {message}"));
            ExitCode::from(FAILED)
        }
        Err(CliError::Usage(message)) => {
            if !message.is_empty() {
                note(format_args!("error: {message}"));
            }
            note(format_args!("{USAGE}"));
            ExitCode::from(USAGE_ERROR)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDir;

    fn parsed(args: &[&str]) -> Result<Options, String> {
        parse("run", args.iter().map(|&arg| arg.to_owned()).collect())
    }

    #[test]
    fn masking_method_sets_soft_edges_only_for_blur() {
        for (method, expected, soft_edges) in [
            ("fill", Method::Fill, false),
            ("mosaic", Method::Mosaic, false),
            ("blur", Method::Blur, true),
        ] {
            let options = parsed(&["--method", method]).unwrap();
            let photo = photo_settings(&options).unwrap();
            assert_eq!(photo.style.method, expected);
            assert_eq!(photo.style.soft_edges, soft_edges);
            assert_eq!(video_settings(&options, &photo).style, photo.style);
        }
        assert!(matches!(
            parsed(&["--method", "pixelate"]),
            Err(message) if message == "--method is fill, mosaic, blur or image, not pixelate"
        ));
    }

    #[test]
    fn run_and_review_load_the_custom_image_for_photos_and_videos() {
        let dir = TestDir::new();
        let path = dir.path().join("mask image.png");
        let pixel = [35, 85, 135, 185];
        image::RgbaImage::from_pixel(1, 1, image::Rgba(pixel))
            .save(&path)
            .unwrap();
        for command in ["run", "review"] {
            let options = parse(
                command,
                ["--method", "image", "--image", path.to_str().unwrap()]
                    .map(str::to_owned)
                    .into(),
            )
            .unwrap();
            assert_eq!(options.image.as_deref(), Some(path.as_path()));
            assert_eq!(options.method, Some(Method::CustomImage));
            let photo = photo_settings(&options).unwrap();
            assert_eq!(photo.style.method, Method::CustomImage);
            assert!(!photo.style.soft_edges);
            assert_eq!(photo.overlay.as_ref().unwrap().rgba(), pixel);
            let video = video_settings(&options, &photo);
            assert_eq!(video.style, photo.style);
            assert_eq!(video.overlay, photo.overlay);
        }
    }

    #[test]
    fn image_flag_and_method_require_each_other() {
        assert!(matches!(
            parsed(&["--method", "image"]),
            Err(message) if message == "--method image needs --image FILE"
        ));
        for args in [
            ["--image", "mask.png"].as_slice(),
            &["--method", "fill", "--image", "mask.png"],
        ] {
            assert!(matches!(
                parsed(args),
                Err(message) if message == "--image can only be used with --method image"
            ));
        }
    }

    #[test]
    fn image_flag_is_only_allowed_on_run_and_review() {
        for command in ["models", "sessions", "gpu-pack"] {
            assert!(matches!(
                parse(command, ["--image", "mask.png"].map(str::to_owned).into()),
                Err(message) if message == format!("{command} does not take --image")
            ));
        }
    }

    #[test]
    fn mosaic_strength_accepts_only_integers_from_four_to_twelve() {
        for (value, expected) in [("4", 4), ("12", 12)] {
            let options = parsed(&["--mosaic-strength", value]).unwrap();
            let photo = photo_settings(&options).unwrap();
            assert_eq!(photo.style.mosaic_strength.cells(), expected);
        }
        for invalid in ["3", "13", "8.5"] {
            assert!(matches!(
                parsed(&["--mosaic-strength", invalid]),
                Err(message) if message.contains("--mosaic-strength needs an integer from 4 to 12")
            ));
        }
    }

    #[test]
    fn sensitivity_matches_the_app_slider_without_changing_each_models_nms() {
        for faces in ["yolo5face-n", "yunet"] {
            for (step, score) in [
                ("1", 0.70_f32),
                ("2", 0.60),
                ("3", 0.50),
                ("4", 0.40),
                ("5", 0.30),
            ] {
                let options =
                    parsed(&["--faces", faces, "--plates", "on", "--sensitivity", step]).unwrap();
                let photo = photo_settings(&options).unwrap();
                let defaults = photo.models.default_thresholds();
                assert_eq!(photo.thresholds.face.score().to_bits(), score.to_bits());
                assert_eq!(photo.thresholds.plate.score().to_bits(), score.to_bits());
                assert_eq!(photo.thresholds.face.nms_iou(), defaults.face.nms_iou());
                assert_eq!(photo.thresholds.plate.nms_iou(), defaults.plate.nms_iou());
                assert_eq!(
                    video_settings(&options, &photo).analysis.thresholds,
                    photo.thresholds
                );
            }
        }
        for invalid in ["0", "6"] {
            assert!(matches!(
                parsed(&["--sensitivity", invalid]),
                Err(message) if message.contains("--sensitivity needs an integer from 1 to 5")
            ));
        }
    }

    #[test]
    fn defaults_match_the_desktop_run_options() {
        let options = parsed(&["--videos"]).unwrap();
        let photo = photo_settings(&options).unwrap();
        assert_eq!(photo, PhotoSettings::default());
        assert_eq!(photo.style.method, Method::Fill);
        assert_eq!(photo.style.mosaic_strength.cells(), 8);
        assert_eq!(photo.thresholds.face.score(), 0.50);
        assert_eq!(photo.thresholds.plate.score(), 0.50);
        let video = video_settings(&options, &photo);
        assert_eq!(video, VideoSettings::default());
        assert!(!video.remove_audio);
    }

    #[test]
    fn mixed_media_settings_match_custom_desktop_run_options() {
        assert!(matches!(
            parsed(&["--remove-audio"]),
            Err(message) if message == "the video options need --videos"
        ));
        assert!(matches!(
            parsed(&["--videos", "--keep-gps"]),
            Err(message) if message == "--keep-gps needs --keep-metadata"
        ));
        let options = parsed(&[
            "--videos",
            "--remove-audio",
            "--keep-metadata",
            "--keep-gps",
            "--faces",
            "yunet",
            "--plates",
            "on",
            "--tiles",
            "off",
            "--method",
            "blur",
            "--mosaic-strength",
            "12",
            "--shape",
            "ellipse",
            "--coverage",
            "wide",
            "--sensitivity",
            "4",
            "--gpu",
            "off",
            "--hardware-encode",
            "off",
            "--video-codec",
            "hevc",
            "--video-quality",
            "balanced",
        ])
        .unwrap();

        // These are the settings built by cloakframe-app's RunOptions and processor for this
        // combination. The engine uses these values to bind decisions to the original run.
        let models = DetectionModels::new(Some(FaceModel::YuNet), true).unwrap();
        let defaults = models.default_thresholds();
        let thresholds = Thresholds {
            face: KindThresholds::new(0.40, defaults.face.nms_iou()).unwrap(),
            plate: KindThresholds::new(0.40, defaults.plate.nms_iou()).unwrap(),
        };
        let style = MaskStyle {
            method: Method::Blur,
            shape: Shape::Ellipse,
            padding: Padding::WIDE,
            soft_edges: true,
            mosaic_strength: MosaicStrength::new(12).unwrap(),
            ..MaskStyle::default()
        };
        let photo = photo_settings(&options).unwrap();
        assert_eq!(
            photo,
            PhotoSettings {
                models,
                thresholds,
                style,
                tiles: false,
                metadata: MetadataPolicy::Allowlist { gps: true },
                ..PhotoSettings::default()
            }
        );
        assert_eq!(
            video_settings(&options, &photo),
            VideoSettings {
                analysis: AnalysisSettings {
                    models,
                    thresholds,
                    tiles: false,
                    ..AnalysisSettings::default()
                },
                style,
                codec: OutputCodec::Hevc,
                quality: Quality::Balanced,
                hardware_encode: false,
                remove_audio: true,
                ..VideoSettings::default()
            }
        );
    }
}
