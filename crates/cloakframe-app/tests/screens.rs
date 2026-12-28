//! Pictures of every screen in both themes and every language, to set beside the design
//! (docs/M6_UX.md). Nothing is compared: font rendering differs between systems, so CI keeps no
//! golden images. Run it on a Mac with `--ignored` and look at what it writes to
//! `CLOAKFRAME_SNAPSHOT_DIR`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cloakframe_app::app::{AppState, Command};
use cloakframe_app::editor::ReviewScreen;
use cloakframe_app::fonts;
use cloakframe_app::i18n::Language;
use cloakframe_app::run::Folders;
use cloakframe_app::settings::{Method, Settings, Shape, Theme};
use cloakframe_app::tools::Tools;
use cloakframe_engine::session::StoredMedia;
use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

mod support;
use support::RunTraced;

const WINDOW: egui::Vec2 = egui::vec2(1280.0, 800.0);

/// The window as the app's `eframe::App` draws it, edge to edge, which a harness built on a ui
/// closure does not: it puts a margin around the closure.
struct Window(AppState);

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui);
        support::record(ui.ctx());
    }
}

fn required_env(name: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("{name} is not set (see CONTRIBUTING.md)"))
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("not read".to_owned())
    }
}

/// Move the photo slightly so a track has to follow its subject.
fn clip(photo: &Path, path: &Path, size: &str, seconds: u32) {
    let status = std::process::Command::new(required_env("CLOAKFRAME_TEST_FFMPEG"))
        .args(["-v", "error", "-loop", "1", "-i"])
        .arg(photo)
        .args([
            "-vf",
            &format!(
                "scale=1280:-2,zoompan=z='1.2+0.1*sin(on/60)':x='iw/2-iw/zoom/2+40*sin(on/45)':\
             y='ih/2-ih/zoom/2':d=1:s={size}:fps=30"
            ),
            "-t",
            &seconds.to_string(),
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}

fn screen<'a>(harness: &'a mut Harness<'_, Window>) -> &'a mut ReviewScreen {
    harness.state_mut().0.review.as_mut().unwrap()
}

struct Pictures {
    dir: PathBuf,
}

impl Pictures {
    fn capture(&self, h: &mut Harness<'_, Window>, name: &str) {
        h.event(egui::Event::PointerGone);
        h.run_traced();
        h.render()
            .unwrap()
            .save(self.dir.join(format!("{name}.png")))
            .unwrap();
    }

    fn minimum_size(&self, h: &mut Harness<'_, Window>, name: &str) {
        h.set_size(egui::vec2(860., 580.));
        self.take(h, &format!("{name}-860"), true);
        h.set_size(WINDOW);
        h.run_traced();
    }

    /// The screen as it is now, in both themes and every language. `settle` is false where
    /// something keeps repainting (a run's progress), which a picture takes as it stands.
    fn take(&self, harness: &mut Harness<'_, Window>, screen: &str, settle: bool) {
        let language = harness.state().0.settings.language;
        harness.event(egui::Event::PointerGone);
        for (theme, theme_name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
            for language in Language::ALL {
                harness.state_mut().0.command(Command::Theme(theme));
                harness
                    .state_mut()
                    .0
                    .command(Command::Language(Some(language)));
                if settle {
                    harness.run_traced();
                } else {
                    harness.step();
                    harness.step();
                }
                let name = format!("{screen}-{theme_name}-{language:?}.png").to_lowercase();
                harness.render().unwrap().save(self.dir.join(name)).unwrap();
            }
        }
        harness.state_mut().0.command(Command::Theme(Theme::Light));
        harness.state_mut().0.command(Command::Language(language));
        if settle {
            harness.run_traced();
        } else {
            harness.step();
        }
    }
}

/// Goes through the screens as a user would: the main screen empty and with files, the advanced
/// options, a run in progress and its result, the review queue, and the photo and video editors.
/// Needs the ONNX Runtime, the models, FFmpeg (CONTRIBUTING.md) and `CLOAKFRAME_SNAPSHOT_DIR`.
#[test]
#[ignore = "draws pictures to look at on a Mac"]
fn every_screen_in_both_themes_and_every_language() {
    let pictures = Pictures {
        dir: required_env("CLOAKFRAME_SNAPSHOT_DIR"),
    };
    std::fs::create_dir_all(&pictures.dir).unwrap();
    let assets = required_env("CLOAKFRAME_TEST_ASSETS");
    let work = std::env::temp_dir().join(format!("cloakframe-screens-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let input = work.join("Downloads");
    std::fs::create_dir_all(&input).unwrap();
    for name in ["lena.jpg", "messi5.jpg", "astronaut.png", "car_image.webp"] {
        std::fs::copy(assets.join(name), input.join(name)).unwrap();
    }
    std::fs::write(input.join("notes.txt"), b"x").unwrap();
    clip(
        &assets.join("messi5.jpg"),
        &input.join("street.mp4"),
        "1280x720",
        20,
    );

    let settings = Settings {
        language: Some(Language::Ko),
        output: Some(work.join("out")),
        plates: true,
        method: Method::Mosaic,
        ..Settings::default()
    };
    let mut harness = Harness::builder()
        .with_size(WINDOW)
        .with_pixels_per_point(2.0)
        .with_render_cursor(false)
        .wgpu()
        .with_context_setup(|ctx| ctx.set_fonts(fonts::definitions(Language::Ko)))
        .build_eframe(|_| Window(AppState::new(settings, None, Vec::new())));
    harness.state_mut().0.tools = Tools {
        ort_library: Some(required_env("CLOAKFRAME_ORT_LIBRARY")),
        ffmpeg: Some(required_env("CLOAKFRAME_FFMPEG")),
        ffprobe: Some(required_env("CLOAKFRAME_FFPROBE")),
    };
    harness.state_mut().0.set_folders(Folders {
        data: Some(work.join("data")),
        models: Some(assets),
        app_models: false,
    });
    harness.step();
    harness.state_mut().0.wait_for_sessions();
    harness.run_traced();
    pictures.take(&mut harness, "01-main", true);

    harness
        .input_mut()
        .dropped_files
        .push(Arc::new(Dropped(input.clone())));
    harness.step();
    harness.state_mut().0.wait_for_scan();
    harness.state_mut().0.wait_for_sessions();
    harness.step();
    let ctx = harness.ctx.clone();
    harness.state_mut().0.wait_for_thumbnails(&ctx);
    harness.run_traced();
    pictures.take(&mut harness, "02-main-ready", true);
    let reviews = harness.state().0.tr().get("review-library");
    harness
        .get_by_role_and_label(Role::Button, &reviews)
        .click();
    harness.run_traced();
    pictures.minimum_size(&mut harness, "02-main-drawer");
    harness
        .get_by_role_and_label(Role::Button, &reviews)
        .click();
    harness.run_traced();

    harness.state_mut().0.settings.shape = Shape::Ellipse;
    harness.run_traced();
    pictures.take(&mut harness, "12-shape-ellipse", true);
    harness.state_mut().0.settings.shape = Shape::Rectangle;

    let settings = harness.state().0.tr().get("settings-title");
    harness
        .get_by_role_and_label(Role::Button, &settings)
        .click();
    harness.run_traced();
    pictures.take(&mut harness, "03-settings-general", true);
    for (key, picture) in [
        ("settings-tab-detection", "03-settings-detection"),
        ("settings-tab-output", "03-settings-output"),
        ("models-title", "03-settings-models"),
    ] {
        let tab = harness.state().0.tr().get(key);
        harness.get_by_role_and_label(Role::Button, &tab).click();
        harness.run_traced();
        pictures.take(&mut harness, picture, true);
    }
    let done = harness.state().0.tr().get("done");
    harness.get_by_role_and_label(Role::Button, &done).click();
    harness.run_traced();

    let start = harness.state().0.tr().get("start");
    harness.get_by_role_and_label(Role::Button, &start).click();
    harness.step();
    harness.state_mut().0.wait_for_run_items();
    harness.step();
    pictures.take(&mut harness, "04-run", false);

    harness.state_mut().0.wait_for_run();
    harness.step();
    harness.state_mut().0.wait_for_sessions();
    harness.run_traced();
    pictures.take(&mut harness, "05-result", true);
    pictures.minimum_size(&mut harness, "05-result");

    let review = harness.state().0.tr().get("review-all");
    harness.get_by_role_and_label(Role::Button, &review).click();
    harness.step();
    harness
        .get_by_role_and_label(Role::Button, &reviews)
        .click();
    harness.step();
    screen(&mut harness).wait_for_thumbnails(&ctx);
    harness.run_traced();
    pictures.take(&mut harness, "06-queue", true);
    pictures.minimum_size(&mut harness, "06-queue");

    // The photo with the most detections, and the video.
    let busiest = |media: &StoredMedia| match media {
        StoredMedia::Photo { detections, .. } => detections.len(),
        StoredMedia::Video { .. } => usize::MAX,
    };
    let order = &harness.state().0.review.as_ref().unwrap().review.order;
    let photo = order
        .iter()
        .filter(|i| busiest(&i.media) != usize::MAX)
        .max_by_key(|i| busiest(&i.media))
        .unwrap()
        .item;
    let video = order
        .iter()
        .find(|i| busiest(&i.media) == usize::MAX)
        .unwrap()
        .item;
    for (item, name) in [(photo, "07-photo-editor"), (video, "08-video-editor")] {
        screen(&mut harness).open_item(item, &ctx);
        for _ in 0..2 {
            harness.step();
            screen(&mut harness).wait_for_picture(&ctx);
        }
        harness.run_traced();
        pictures.take(&mut harness, name, true);
        // The first box left unmasked and the next one selected, to see every kind of frame.
        for key in [egui::Key::Tab, egui::Key::Enter, egui::Key::Tab] {
            harness.key_press(key);
            harness.step();
            screen(&mut harness).wait_for_picture(&ctx);
        }
        harness.run_traced();
        pictures.take(&mut harness, &format!("{name}-picked"), true);
        pictures.minimum_size(&mut harness, &format!("{name}-picked"));
        let toggle = harness.state().0.tr().get("editor-preview-toggle");
        harness.get_by_role_and_label(Role::Button, &toggle).click();
        for _ in 0..2 {
            harness.step();
            screen(&mut harness).wait_for_picture(&ctx);
        }
        pictures.take(&mut harness, &format!("{name}-preview"), true);
    }

    let _ = std::fs::remove_dir_all(&work);
}

#[test]
#[ignore = "writes a single photo walkthrough using a native GPU"]
fn single_photo_review() {
    single_review(false);
}

#[test]
#[ignore = "writes a video walkthrough using a native GPU and FFmpeg"]
fn single_video_review() {
    single_review(true);
}

/// Only the public-domain sample photo appears in these walkthroughs.
fn single_review(video: bool) {
    let prefix = if video { "video-" } else { "" };
    let pictures = Pictures {
        dir: required_env("CLOAKFRAME_SNAPSHOT_DIR"),
    };
    std::fs::create_dir_all(&pictures.dir).unwrap();
    let work = std::env::temp_dir().join(format!("cloakframe-{prefix}one-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let assets = required_env("CLOAKFRAME_TEST_ASSETS");
    let photo = assets.join("astronaut.png");
    let input = if video {
        let path = work.join("astronaut.mp4");
        clip(&photo, &path, "720x720", 4);
        path
    } else {
        photo
    };
    let output = work.join("CloakFrame");
    let copy = output.join(input.file_name().unwrap());
    let settings = Settings {
        language: Some(Language::Ko),
        theme: Theme::Light,
        output: Some(output.clone()),
        method: Method::Mosaic,
        shape: Shape::Ellipse,
        ..Default::default()
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100., 760.))
        .with_pixels_per_point(2.0)
        .with_render_cursor(false)
        .wgpu()
        .with_context_setup(|ctx| ctx.set_fonts(fonts::definitions(Language::Ko)))
        .build_eframe(|_| Window(AppState::new(settings, None, Vec::new())));
    h.state_mut().0.tools.ort_library = Some(required_env("CLOAKFRAME_ORT_LIBRARY"));
    if video {
        h.state_mut().0.tools.ffmpeg = Some(required_env("CLOAKFRAME_FFMPEG"));
        h.state_mut().0.tools.ffprobe = Some(required_env("CLOAKFRAME_FFPROBE"));
    }
    h.state_mut().0.set_folders(Folders {
        data: Some(work.join("data")),
        models: Some(assets),
        app_models: false,
    });
    let ctx = h.ctx.clone();
    let click = |h: &mut Harness<'_, Window>, key: &str| {
        let text = h.state().0.tr().get(key);
        h.get_by_role_and_label(Role::Button, &text).click();
        h.step();
    };
    h.step();
    h.state_mut().0.wait_for_sessions();
    let capture = |h: &mut Harness<'_, Window>, name: &str| {
        pictures.capture(h, &format!("{prefix}{name}"));
    };
    if !video {
        capture(&mut h, "home");
        click(&mut h, "settings-title");
        capture(&mut h, "settings");
        click(&mut h, "done");
    }
    h.input_mut().dropped_files.push(Arc::new(Dropped(input)));
    h.step();
    h.state_mut().0.wait_for_scan();
    h.step();
    h.state_mut().0.wait_for_thumbnails(&ctx);
    capture(&mut h, "ready");
    if !video {
        h.state_mut()
            .0
            .command(Command::Language(Some(Language::En)));
        capture(&mut h, "ready-en");
        h.state_mut()
            .0
            .command(Command::Language(Some(Language::Ko)));
        h.run_traced();
    }
    h.query_all_by(|node| node.role() == Role::ListItem)
        .next()
        .unwrap()
        .click();
    h.step();
    h.state_mut().0.wait_for_thumbnails(&ctx);
    capture(&mut h, "input-preview");
    h.get_by_role_and_label(Role::Dialog, &h.state().0.tr().get("input-preview"));
    if video {
        h.get_by_label(&h.state().0.tr().get("result-first-frame"));
    }
    h.key_press(egui::Key::Escape);
    h.run_traced();
    click(&mut h, "start");
    h.state_mut().0.wait_for_run();
    h.step();
    h.state_mut().0.wait_for_sessions();
    h.step();
    h.state_mut().0.wait_for_thumbnails(&ctx);
    capture(&mut h, "results");
    click(&mut h, "review-all");
    assert!(screen(&mut h).in_editor());
    click(&mut h, "editor-back");
    h.step();
    screen(&mut h).wait_for_thumbnails(&ctx);
    capture(&mut h, "queue");
    click(&mut h, "review-continue");
    let settle = |h: &mut Harness<'_, Window>| {
        for _ in 0..2 {
            h.step();
            screen(h).wait_for_picture(&ctx);
        }
        h.run_traced();
    };
    settle(&mut h);
    h.key_press(egui::Key::Tab);
    settle(&mut h);
    capture(&mut h, "editor");
    click(&mut h, "editor-preview-toggle");
    settle(&mut h);
    capture(&mut h, "preview");
    h.state_mut().0.command(Command::Theme(Theme::Dark));
    capture(&mut h, "dark-preview");
    click(&mut h, "editor-approve");
    h.state_mut().0.wait_for_review();
    h.step();
    screen(&mut h).wait_for_thumbnails(&ctx);
    capture(&mut h, "saved");
    assert!(copy.is_file());
    h.set_size(egui::vec2(860., 580.));
    h.run_traced();
    let tile = format!(
        "{}, {}",
        copy.file_name().unwrap().to_string_lossy(),
        h.state().0.tr().get("state-published"),
    );
    h.get_by_role_and_label(Role::Button, &tile).click();
    h.step();
    h.state_mut().0.wait_for_thumbnails(&ctx);
    capture(&mut h, "saved-copy-860");
    h.get_by_role_and_label(Role::Image, &h.state().0.tr().get("result-copy"));
    h.get_by_role_and_label(Role::CheckBox, &h.state().0.tr().get("result-compare"))
        .click();
    h.step();
    h.state_mut().0.wait_for_thumbnails(&ctx);
    capture(&mut h, "saved-split-860");
    h.get_by_role_and_label(
        Role::Slider,
        &h.state().0.tr().get("result-compare-divider"),
    );
    h.key_press(egui::Key::Escape);
    h.run_traced();
    assert!(h.get_by_role_and_label(Role::Button, &tile).is_focused());
    h.set_size(egui::vec2(1100., 760.));
    h.run_traced();
    click(&mut h, "done");
    h.state_mut().0.wait_for_sessions();
    h.step();
    h.state_mut().0.wait_for_thumbnails(&ctx);
    capture(&mut h, "done");
    let original = h.state().0.tr().get("result-original");
    let saved = h.state().0.tr().get("result-copy");
    h.get_by_role_and_label(Role::Image, &saved);
    assert!(h.query_by_role_and_label(Role::Image, &original).is_none());
    if video {
        h.get_by_label(&h.state().0.tr().get("result-first-frame"));
    }
    let compare = h.state().0.tr().get("result-compare");
    h.get_by_role_and_label(Role::CheckBox, &compare).click();
    h.step();
    h.state_mut().0.wait_for_thumbnails(&ctx);
    capture(&mut h, "compare");
    h.set_size(egui::vec2(860., 580.));
    capture(&mut h, "compare-860");
    h.get_by_label(&h.state().0.tr().get("result-compare-drag-hint"));
    h.get_by_role_and_label(
        Role::RadioButton,
        &h.state().0.tr().get("result-compare-side"),
    )
    .click();
    capture(&mut h, "compare-side-860");
    let left = h.get_by_role_and_label(Role::Image, &original).rect();
    let right = h.get_by_role_and_label(Role::Image, &saved).rect();
    assert!(left.right() < right.left());
    assert!(h.state().0.sessions.list.is_empty());
    std::fs::remove_dir_all(work).unwrap();
}

/// The first launch without downloaded models and the smallest supported desktop layout
/// are not exercised by the run that uses a populated model folder.
#[test]
#[ignore = "writes workspace screenshots using a native GPU"]
fn workspace_sizes_and_first_launch() {
    use cloakframe_core::detection::ModelId;
    use cloakframe_engine::model_files::Status;

    let dir = required_env("CLOAKFRAME_SNAPSHOT_DIR");
    std::fs::create_dir_all(&dir).unwrap();
    let assets = required_env("CLOAKFRAME_TEST_ASSETS");
    for (lang, theme, width, height) in [
        (Language::Ko, Theme::Light, 1100., 760.),
        (Language::En, Theme::Dark, 860., 580.),
        (Language::Ja, Theme::Light, 860., 580.),
        (Language::En, Theme::Dark, 1280., 800.),
    ] {
        let settings = Settings {
            language: Some(lang),
            theme,
            output: Some(dir.join("CloakFrame")),
            ..Default::default()
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(width, height))
            .with_render_cursor(false)
            .wgpu()
            .with_context_setup(move |ctx| ctx.set_fonts(fonts::definitions(lang)))
            .build_eframe(|_| Window(AppState::new(settings, None, Vec::new())));
        let take = |h: &mut Harness<'_, Window>, name: &str| {
            h.event(egui::Event::PointerGone);
            h.run_traced();
            let file = format!("{name}-{width}-{lang:?}.png").to_lowercase();
            h.render().unwrap().save(dir.join(file)).unwrap();
        };
        h.step();
        h.state_mut().0.wait_for_sessions();
        take(&mut h, "empty");
        h.state_mut().0.models =
            cloakframe_app::models::Models::new(Some(dir.join("models")), false);
        h.state_mut()
            .0
            .models
            .statuses
            .insert(ModelId::Yolo5FaceN, Ok(Status::Missing));
        let ctx = h.ctx.clone();
        h.state_mut()
            .0
            .add_inputs([assets.join("astronaut.png")], &ctx);
        h.state_mut().0.wait_for_scan();
        h.step();
        h.state_mut().0.wait_for_thumbnails(&ctx);
        take(&mut h, "first");
        h.state_mut().0.settings.plates = true;
        h.state_mut().0.settings.method = Method::Mosaic;
        h.state_mut()
            .0
            .models
            .statuses
            .insert(ModelId::PlateYolov9T, Ok(Status::Missing));
        take(&mut h, "models");
        h.state_mut().0.models.statuses.clear();
        h.state_mut().0.tools.ort_library = Some(required_env("CLOAKFRAME_ORT_LIBRARY"));
        let ctx = h.ctx.clone();
        let paths = ["astronaut.png", "lena.jpg", "messi5.jpg", "car_image.webp"]
            .map(|name| assets.join(name));
        h.state_mut().0.add_inputs(paths, &ctx);
        h.state_mut().0.wait_for_scan();
        h.step();
        h.state_mut().0.wait_for_thumbnails(&ctx);
        take(&mut h, "files");
        h.query_all_by(|node| node.role() == Role::ListItem)
            .next()
            .unwrap()
            .click();
        h.step();
        h.state_mut().0.wait_for_thumbnails(&ctx);
        take(&mut h, "input-preview");
        h.key_press(egui::Key::Escape);
        h.run_traced();
        let example = h.state().0.tr().get("sample-toggle");
        h.get_by_role_and_label(Role::Button, &example).click();
        take(&mut h, "example");
        h.get_by_role_and_label(Role::Button, &example).click();
        h.run_traced();
        let list = h.state().0.tr().get("list-view");
        h.get_by_role_and_label(Role::Button, &list).click();
        take(&mut h, "list");
        h.state_mut().0.models = cloakframe_app::models::Models::new(None, false);
        h.state_mut().0.command(Command::Settings);
        take(&mut h, "general");
        for (key, name) in [
            ("settings-tab-detection", "detection"),
            ("settings-tab-output", "output"),
            ("models-title", "settings-models"),
        ] {
            let text = h.state().0.tr().get(key);
            h.get_by_role_and_label(Role::Button, &text).click();
            take(&mut h, name);
        }
    }
}
