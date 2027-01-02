use std::path::{Path, PathBuf};
use std::sync::Arc;

use cloakframe_app::app::{AppState, Command, Quit};
use cloakframe_app::draft::Pick;
use cloakframe_app::editor::CanvasTool;
use cloakframe_app::fonts;
use cloakframe_app::i18n::{Language, Translator};
use cloakframe_app::run::{Folders, RunOptions, processor};
use cloakframe_app::settings::{Coverage, Method, Settings, Shape};
use cloakframe_app::tools::Tools;
use cloakframe_core::coverage::{CoverageEvidence, Problem};
use cloakframe_core::detection::{Detection, DetectionKind, ModelId};
use cloakframe_core::geometry::Rect;
use cloakframe_core::item::{ItemId, ItemState, PublishBasis};
use cloakframe_core::review::{Digest, ReviewKey, ReviewRevision};
use cloakframe_engine::cancel::CancelToken;
use cloakframe_engine::detect::Rgb8Image;
use cloakframe_engine::identity::{SourceStamp, content_digest};
use cloakframe_engine::media::decode::FrameReader;
use cloakframe_engine::media::source;
use cloakframe_engine::photo::budget::MemoryBudget;
use cloakframe_engine::photo::decode::{decode, read_source};
use cloakframe_engine::run::ItemProcessor;
use cloakframe_engine::session::{FORMAT_VERSION, Session, SessionId, SessionItem, StoredMedia};
use cloakframe_engine::video::process::item_records_dir;
use cloakframe_engine::video::record::{Order, RecordWriter, TrackRegion};
use cloakframe_engine::video::tracking::TrackSummary;
use eframe::egui;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

mod support;
use support::RunTraced;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("cloakframe-app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, b"x").unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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

/// The window in `language`, its fonts in before the first frame as the app does. egui_kittest
/// fails on any character the fonts cannot draw.
fn harness(language: Language, settings: Settings) -> Harness<'static, AppState> {
    let state = AppState::new(
        Settings {
            language: Some(language),
            ..settings
        },
        None,
        Vec::new(),
    );
    Harness::builder()
        .with_size(egui::vec2(1100.0, 760.0))
        .with_context_setup(move |ctx| ctx.set_fonts(fonts::definitions(language)))
        .build_ui_state(
            |ui, state: &mut AppState| {
                state.ui(ui);
                support::record(ui.ctx());
            },
            state,
        )
}

fn start_drop(harness: &mut Harness<'_, AppState>, paths: &[PathBuf]) {
    for path in paths {
        harness
            .input_mut()
            .dropped_files
            .push(Arc::new(Dropped(path.clone())));
    }
    harness.step();
}

fn drop_files(harness: &mut Harness<'_, AppState>, paths: &[PathBuf]) {
    // One frame takes the drop and starts the scan, whose spinner repaints until it ends. It also
    // reads the saved sessions where the folders changed since. The next frame lays out what was
    // found and asks for its thumbnails.
    start_drop(harness, paths);
    harness.state_mut().wait_for_scan();
    harness.state_mut().wait_for_sessions();
    harness.step();
    let ctx = harness.ctx.clone();
    harness.state_mut().wait_for_thumbnails(&ctx);
    harness.run_traced();
}

#[test]
fn a_batch_can_be_inspected_without_running_or_changing_it() {
    let dir = Dir::new("input-preview");
    let a = dir.0.join("a.png");
    let b = dir.0.join("b.png");
    image::RgbImage::new(360, 180).save(&a).unwrap();
    image::RgbImage::new(96, 192).save(&b).unwrap();
    let c = dir.file("c.png");
    let extra = dir.file("d.png");
    let mut h = harness(Language::En, Settings::default());
    h.set_size(egui::vec2(860., 580.));
    let files = [a, b, c];
    drop_files(&mut h, &files);
    let settle = |h: &mut Harness<'_, AppState>| {
        h.step();
        let ctx = h.ctx.clone();
        h.state_mut().wait_for_thumbnails(&ctx);
        h.run_traced();
    };
    let picture = |h: &Harness<'_, AppState>, file: &str| {
        let r = h.get_by_role_and_label(Role::Image, file).rect();
        assert!(h.ctx.content_rect().contains_rect(r), "{r:?}");
        r.width() / r.height()
    };
    h.get_by_role_and_label(Role::ListItem, "Photo a.png")
        .click();
    settle(&mut h);
    assert!((picture(&h, "a.png") - 2.).abs() < 0.02);
    h.get_by_label("1 / 3");
    h.key_press(egui::Key::ArrowLeft);
    settle(&mut h);
    h.get_by_label("1 / 3");
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    assert!((picture(&h, "b.png") - 0.5).abs() < 0.02);
    h.state_mut().command(Command::Settings);
    start_drop(&mut h, &[extra]);
    h.run_traced();
    assert!(!h.state().dialog_open);
    h.get_by_role_and_label(Role::Button, "Next").click();
    settle(&mut h);
    h.get_by_label("Preview unavailable");
    h.get_by_label("3 / 3");
    h.key_press(egui::Key::Escape);
    h.run_traced();
    assert!(h.query_by_label("Preview original").is_none());
    assert!(
        h.get_by_role_and_label(Role::ListItem, "Photo a.png")
            .is_focused()
    );
    h.get_by_role_and_label(Role::Button, "List view").click();
    h.run_traced();
    h.get_by_role_and_label(Role::ListItem, "Photo b.png")
        .click();
    settle(&mut h);
    h.get_by_label("2 / 3");
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run_traced();
    assert!(h.query_by_label("Preview original").is_none());
    assert!(
        h.get_by_role_and_label(Role::ListItem, "Photo b.png")
            .is_focused()
    );
    assert_eq!(
        h.state()
            .found
            .as_ref()
            .unwrap()
            .files
            .iter()
            .map(|f| &f.path)
            .collect::<Vec<_>>(),
        files.iter().collect::<Vec<_>>()
    );
    assert!(h.state().board.is_none());
    h.get_by_role_and_label(Role::Button, "Remove a.png")
        .click();
    h.run_traced();
    assert_eq!(h.state().found.as_ref().unwrap().files.len(), 2);
    assert!(h.query_by_label("Preview original").is_none());
}

/// Steps the frame that starts reading the saved sessions again, and settles once they are read.
fn settle_with_sessions(harness: &mut Harness<'_, AppState>) {
    harness.step();
    harness.state_mut().wait_for_sessions();
    let ctx = harness.ctx.clone();
    harness.state_mut().wait_for_thumbnails(&ctx);
    harness.run_traced();
}

/// Waits for the run in progress to end, which has the window read the saved sessions again.
fn finish_run(harness: &mut Harness<'_, AppState>) {
    harness.state_mut().wait_for_run();
    settle_with_sessions(harness);
}

#[test]
fn every_language_draws_the_main_screen() {
    for language in Language::ALL {
        let mut harness = harness(language, Settings::default());
        harness.run_traced();
        let start = harness.state().tr().get("start");
        harness.get_by_role_and_label(Role::Button, &start);
    }
}

#[test]
fn input_views_share_files_and_surface_output_privacy_before_start() {
    let dir = Dir::new("input-views");
    let mut harness = harness(Language::En, Settings::default());
    harness.state_mut().tools = Tools {
        ffmpeg: Some(dir.file("ffmpeg")),
        ffprobe: Some(dir.file("ffprobe")),
        ..Tools::default()
    };
    harness.state_mut().settings.advanced.keep_metadata = true;
    let photo = dir.file("camera.jpg");
    let video = dir.file("voice.mp4");
    drop_files(&mut harness, &[photo.clone(), video]);
    harness
        .get_by_role_and_label(Role::Button, "List view")
        .click();
    harness.run_traced();
    let check_notice = |h: &Harness<'_, AppState>, label: &str, hint: &str| {
        let button = h.get_by_role_and_label(Role::Button, label);
        assert_eq!(
            button.accesskit_node().description(),
            Some(h.state().tr().get(hint)),
            "{label}"
        );
    };
    check_notice(
        &harness,
        "Camera metadata will be kept",
        "retained-metadata",
    );
    check_notice(&harness, "Video audio will be kept", "retained-audio");
    harness
        .get_by_role_and_label(Role::Button, "Video audio will be kept")
        .click();
    harness.run_traced();
    let dialog = harness.get_by_role_and_label(Role::Dialog, "Settings");
    dialog
        .get_by_role_and_label(Role::CheckBox, "Remove audio from videos")
        .click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::CheckBox, "Also keep location (GPS)")
        .click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Button, "Done").click();
    harness.run_traced();
    check_notice(&harness, "Photo location will be kept", "retained-gps");
    check_notice(
        &harness,
        "Video audio will be removed",
        "audio-removed-hint",
    );
    harness
        .get_by_role_and_label(Role::Button, "Remove voice.mp4")
        .click();
    settle_thumbnails(&mut harness);
    harness
        .get_by_role_and_label(Role::Button, "Grid view")
        .click();
    settle_thumbnails(&mut harness);
    assert!(
        harness
            .query_by_label("Video audio will be removed")
            .is_none()
    );
    assert_eq!(harness.state().found.as_ref().unwrap().files.len(), 1);
    assert_eq!(harness.state().found.as_ref().unwrap().files[0].path, photo);
    harness
        .get_by_role_and_label(Role::Button, "Remove camera.jpg")
        .click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Button, "Choose Files…");
    assert!(
        harness
            .query_by_label("Photo location will be kept")
            .is_none()
    );
    assert!(harness.state().settings.advanced.remove_audio);
}

#[test]
fn files_and_review_drawer_share_the_minimum_window() {
    use cloakframe_app::style::INSPECTOR_WIDTH;
    let dir = Dir::new("file-drawer");
    let image = dir.file("camera.jpg");
    for lang in Language::ALL {
        let mut h = harness(lang, Settings::default());
        // The UI harness adds an eight-point margin on each side.
        h.set_size(egui::vec2(876., 596.));
        drop_files(&mut h, std::slice::from_ref(&image));
        let tr = Translator::new(lang);
        let button = |h: &Harness<'_, AppState>, key: &str| {
            h.get_by_role_and_label(Role::Button, &tr.get(key)).rect()
        };
        h.get_by_role_and_label(Role::Button, &tr.get("review-library"))
            .click();
        h.run_traced();
        let right = h.ctx.content_rect().right() - 8. - INSPECTOR_WIDTH;
        let divider = button(&h, "hide-reviews").right();
        for key in ["grid-view", "list-view", "clear-list", "add"] {
            let rect = button(&h, key);
            assert!(
                rect.left() > divider && rect.right() < right,
                "{lang:?} {key} {rect:?} outside workspace {divider}..{right}"
            );
        }
        h.get_by_role_and_label(Role::Button, &tr.get("list-view"))
            .click();
        h.run_traced();
        h.get_by_role_and_label(Role::Button, &tr.get("hide-reviews"))
            .click();
        h.run_traced();
        assert!(h.query_by_label(&tr.get("hide-reviews")).is_none());
        assert_eq!(h.state().found.as_ref().unwrap().files[0].path, image);
        h.get_by_role_and_label(Role::Button, &tr.get("clear-list"))
            .click();
        h.run_traced();
        h.get_by_role_and_label(Role::Button, &tr.get("choose-files"));
    }
}

#[test]
fn settings_blocks_native_commands_and_drops_until_closed() {
    let dir = Dir::new("modal-drop");
    let mut harness = harness(Language::En, Settings::default());
    harness.run_traced();
    harness.state_mut().command(Command::Settings);
    harness.state_mut().command(Command::About);
    harness.run_traced();
    assert!(harness.state().dialog_open);
    assert!(!harness.state().about_open);

    harness
        .state_mut()
        .command(Command::Language(Some(Language::Ko)));
    let files = [dir.file("private.jpg")];
    drop_files(&mut harness, &files);
    assert_eq!(harness.state().settings.language, Some(Language::En));
    assert!(harness.state().found.is_none());

    harness.key_press(egui::Key::Escape);
    harness.run_traced();
    assert!(!harness.state().dialog_open);
    drop_files(&mut harness, &files);
    assert_eq!(harness.state().found.as_ref().unwrap().files.len(), 1);
    harness.state_mut().command(Command::About);
    harness.run_traced();
    assert!(harness.state().about_open);
}

#[test]
fn dropped_files_are_scanned_and_counted() {
    let dir = Dir::new("drop");
    let files = [
        dir.file("髙橋.jpg"),
        dir.file("家族.png"),
        dir.file("clip.mp4"),
        dir.file("notes.txt"),
    ];
    let mut harness = harness(Language::Ja, Settings::default());
    harness.state_mut().tools = Tools {
        ffmpeg: Some(dir.file("ffmpeg")),
        ffprobe: Some(dir.file("ffprobe")),
        ..Tools::default()
    };
    drop_files(&mut harness, &files);
    let found = harness.state().found.as_ref().unwrap();
    assert_eq!(found.files.len(), 3);
    harness.get_by_label("写真 2 · 動画 1");
    harness.get_by_label("処理しないファイル 1 件 — txt 1 件（対応していない形式）");
    // Each file is a named row of the list (egui #8700: no table roles).
    harness.get_by_role_and_label(Role::List, "処理する写真と動画");
    harness.get_by_role_and_label(Role::ListItem, "写真 髙橋.jpg");
    harness.get_by_role_and_label(Role::ListItem, "動画 clip.mp4");

    // Without FFmpeg the videos are left out as videos, not as an unsupported type, and the
    // window says why only when there were videos to leave out.
    let mut harness = harness_without_tools(&files);
    let found = harness.state().found.as_ref().unwrap();
    assert_eq!(found.files.len(), 2);
    harness.get_by_label("処理しないファイル 1 件 — txt 1 件（対応していない形式）");
    let why = "動画 1 件は除外しました。このインストールには動画の処理に必要な FFmpeg が含まれていません。";
    harness.get_by_label(why);
    harness.run_traced();

    let mut harness = harness_without_tools(&files[..2]);
    assert!(harness.query_by_label(why).is_none());
    harness.run_traced();
}

fn harness_without_tools(files: &[PathBuf]) -> Harness<'static, AppState> {
    let mut harness = harness(Language::Ja, Settings::default());
    drop_files(&mut harness, files);
    harness
}

#[test]
fn start_waits_for_models_files_and_a_folder() {
    let dir = Dir::new("start");
    let output = dir.0.join("out");
    let mut harness = harness(Language::En, Settings::default());
    harness.run_traced();
    assert_eq!(harness.state().start_blocker(), Some("start-needs-files"));
    drop_files(&mut harness, &[dir.file("a.jpg")]);
    assert_eq!(harness.state().start_blocker(), Some("start-needs-output"));
    harness.state_mut().settings.output = Some(output);
    harness.run_traced();
    assert_eq!(harness.state().start_blocker(), Some("start-needs-runtime"));
    harness.state_mut().tools.ort_library = Some(dir.file("libonnxruntime"));
    harness.run_traced();
    assert_eq!(harness.state().start_blocker(), None);
    // A run would take what the scan before found.
    harness
        .input_mut()
        .dropped_files
        .push(Arc::new(Dropped(dir.file("b.jpg"))));
    harness.step();
    assert_eq!(harness.state().start_blocker(), Some("start-scanning"));
    harness.state_mut().wait_for_scan();
    harness.state_mut().wait_for_sessions();
    harness.step();
    let ctx = harness.ctx.clone();
    harness.state_mut().wait_for_thumbnails(&ctx);
    harness.run_traced();
    assert_eq!(harness.state().start_blocker(), None);
    assert_eq!(harness.state().found.as_ref().unwrap().files.len(), 2);
    harness
        .get_by_role_and_label(Role::CheckBox, "Faces")
        .click();
    harness.run_traced();
    assert!(!harness.state().settings.faces);
    assert_eq!(harness.state().start_blocker(), Some("models-need-one"));
    harness.get_by_label("Choose faces, license plates, or both.");
}

/// Until a folder is picked, results go to the default one, which is not saved as a choice; a
/// picked folder takes its place.
#[test]
fn results_go_to_the_default_folder_until_one_is_picked() {
    let dir = Dir::new("default-output");
    let default = dir.0.join("Pictures").join("CloakFrame");
    let mut harness = harness(Language::En, Settings::default());
    harness.state_mut().default_output = Some(default.clone());
    harness.state_mut().tools.ort_library = Some(dir.file("libonnxruntime"));
    drop_files(&mut harness, &[dir.file("a.jpg")]);
    harness.run_traced();
    assert_eq!(harness.state().start_blocker(), None);
    assert_eq!(harness.state().output(), Some(&default));
    assert_eq!(harness.state().settings.output, None);
    harness.get_by_label_contains("CloakFrame");

    let picked = dir.0.join("picked");
    harness.state_mut().settings.output = Some(picked.clone());
    harness.run_traced();
    assert_eq!(harness.state().output(), Some(&picked));
}

#[test]
fn the_language_menu_changes_the_text() {
    let mut harness = harness(Language::En, Settings::default());
    harness.run_traced();
    // The View menu is native on macOS and Windows, outside egui_kittest; it sends this.
    harness
        .state_mut()
        .command(Command::Language(Some(Language::Ko)));
    harness.run_traced();
    assert_eq!(harness.state().settings.language, Some(Language::Ko));
    harness.get_by_role_and_label(Role::Button, "시작");
}

/// The theme is chosen in the View menu, saved, and the window takes it at once.
#[test]
fn the_theme_menu_changes_the_colours() {
    use cloakframe_app::settings::Theme;
    use cloakframe_app::style;
    let mut harness = harness(Language::En, Settings::default());
    harness.run_traced();
    for (theme, colours, palette) in [
        (Theme::Dark, egui::Theme::Dark, style::DARK),
        (Theme::Light, egui::Theme::Light, style::LIGHT),
        (Theme::Dark, egui::Theme::Dark, style::DARK),
    ] {
        harness.state_mut().command(Command::Theme(theme));
        harness.run_traced();
        assert_eq!(harness.state().settings.theme, theme);
        assert_eq!(harness.ctx.theme(), colours);
        // The window is drawn again in them without waiting for other input.
        let painted = harness.output().shapes.iter().any(|clipped| {
            matches!(&clipped.shape, egui::Shape::Rect(rect) if rect.fill == palette.window)
        });
        assert!(painted, "the last frame is in the {theme:?} colours");
    }
}

/// The settings also choose the language and the theme; the window takes them at once and they
/// are saved.
#[test]
fn the_settings_choose_the_language_and_theme() {
    use cloakframe_app::settings::{SettingsFile, Theme};
    let dir = Dir::new("general");
    let path = dir.0.join("settings.toml");
    let (file, settings, _) = SettingsFile::load(&path);
    let state = AppState::new(
        Settings {
            language: Some(Language::En),
            ..settings
        },
        Some(file),
        Vec::new(),
    );
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 760.0))
        .with_context_setup(|ctx| ctx.set_fonts(fonts::definitions(Language::En)))
        .build_ui_state(
            |ui, state: &mut AppState| {
                state.ui(ui);
                support::record(ui.ctx());
            },
            state,
        );
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Settings")
        .click();
    harness.run_traced();
    let (_, note, _) = drawn_texts(&harness)
        .into_iter()
        .find(|(text, _, _)| text.contains("apply from the next run"))
        .expect("the note under the settings");
    let done = harness.get_by_role_and_label(Role::Button, "Done").rect();
    assert!(
        (note.center().y - done.center().y).abs() < 1.0,
        "Done {done:?} is centred on the note {note:?}"
    );

    let initial = harness.state().settings.check_updates;
    let startup = "Check for Updates on Startup";
    let expected = if cfg!(any(target_os = "windows", target_os = "linux")) {
        harness
            .get_by_role_and_label(Role::CheckBox, startup)
            .click();
        harness.run_traced();
        !initial
    } else {
        assert!(harness.query_by_label(startup).is_none());
        assert!(harness.query_by_label("Startup").is_none());
        initial
    };
    assert_eq!(harness.state().settings.check_updates, expected);

    harness
        .get_by_role_and_label(Role::ComboBox, "Language")
        .click();
    harness.run_traced();
    harness.get_by_label("한국어").click();
    harness.run_traced();
    assert_eq!(harness.state().settings.language, Some(Language::Ko));
    harness.get_by_role_and_label(Role::Dialog, "설정");

    harness.get_by_label("다크").click();
    harness.run_traced();
    assert_eq!(harness.state().settings.theme, Theme::Dark);
    assert_eq!(harness.ctx.theme(), egui::Theme::Dark);

    let (_, saved, notices) = SettingsFile::load(&path);
    assert!(notices.is_empty(), "{notices:?}");
    assert_eq!(saved.language, Some(Language::Ko));
    assert_eq!(saved.theme, Theme::Dark);
    assert_eq!(saved.check_updates, expected);
}

/// Every text the last frame drew, with the rectangle it is laid out in and the rectangle it is
/// cut to.
fn drawn_texts(harness: &Harness<'_, AppState>) -> Vec<(String, egui::Rect, egui::Rect)> {
    fn walk(
        shape: &egui::Shape,
        clip: egui::Rect,
        texts: &mut Vec<(String, egui::Rect, egui::Rect)>,
    ) {
        match shape {
            egui::Shape::Text(text) => {
                let laid_out = text.galley.rect.translate(text.pos.to_vec2());
                texts.push((text.galley.text().to_owned(), laid_out, clip));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, clip, texts)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for clipped in &harness.output().shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut texts);
    }
    texts
}

#[test]
fn empty_workspace_centers_the_prompt_and_file_actions() {
    use cloakframe_app::style;

    for language in Language::ALL {
        let mut h = harness(language, Settings::default());
        for size in [egui::vec2(860., 580.), egui::vec2(1100., 760.)] {
            h.set_size(size);
            h.run_traced();
            let tr = h.state().tr();
            let button = |key| h.get_by_role_and_label(Role::Button, &tr.get(key)).rect();
            let mut workspace = h.ctx.content_rect().shrink(8.);
            workspace.min.y = button("settings-title").center().y + style::TOOLBAR_HEIGHT / 2.;
            workspace.max.x -= style::INSPECTOR_WIDTH;
            let title = tr.get("drop-title");
            let (_, prompt, _) = drawn_texts(&h)
                .into_iter()
                .find(|(t, _, _)| *t == title)
                .unwrap();
            let actions = button("choose-files").union(button("choose-input-folder"));
            let group = prompt.union(actions);
            assert!(
                group.center().distance(workspace.center()) <= 4.,
                "{language:?}: {group:?} is off center in {workspace:?}"
            );
        }
    }
}

/// In every language, the settings panel keeps text inside the margins and out of
/// neighboring controls, including longer English and Japanese labels.
#[test]
fn every_language_fits_the_settings_panel() {
    use cloakframe_app::style;
    for language in Language::ALL {
        let settings = Settings {
            faces: false,
            plates: false,
            method: Method::Mosaic,
            ..Settings::default()
        };
        let mut harness = harness(language, settings);
        harness.run_traced();
        // egui_kittest draws a ui closure 8 points in from the window's edges.
        let window = harness.ctx.content_rect().shrink(8.0);
        let panel = egui::Rect::from_x_y_ranges(
            window.right() - style::INSPECTOR_WIDTH..=window.right(),
            window.top() + style::TOOLBAR_HEIGHT..=window.bottom(),
        );
        let margins = panel.shrink2(egui::vec2(20.0, 0.0));
        let texts: Vec<_> = drawn_texts(&harness)
            .into_iter()
            .filter(|(text, rect, _)| !text.trim().is_empty() && panel.contains(rect.center()))
            .collect();
        assert!(texts.len() > 10, "{language:?}: {texts:?}");
        // At the window's first size nothing has to be scrolled to, such as the output folder
        // under the Start line.
        for (text, rect, clip) in &texts {
            assert!(
                clip.expand(0.5).contains_rect(*rect),
                "{language:?}: {text:?} at {rect:?} is cut off at {clip:?}"
            );
        }
        let texts: Vec<_> = texts
            .into_iter()
            .map(|(text, rect, _)| (text, rect))
            .collect();
        for (text, rect) in &texts {
            assert!(
                margins.expand(0.5).x_range().contains(rect.left())
                    && margins.expand(0.5).x_range().contains(rect.right()),
                "{language:?}: {text:?} at {rect:?} runs past the panel's margins {margins:?}"
            );
        }
        // A control's words stay inside it, such as a segment of the method's buttons.
        let controls: Vec<egui::Rect> = harness
            .query_all_by(|node| {
                matches!(
                    node.role(),
                    Role::Button | Role::RadioButton | Role::CheckBox | Role::Link
                )
            })
            .map(|node| node.rect())
            .collect();
        for (text, rect) in &texts {
            let around = controls
                .iter()
                .filter(|control| control.contains(rect.center()))
                .min_by(|a, b| a.area().total_cmp(&b.area()));
            if let Some(control) = around {
                assert!(
                    control.expand(0.5).contains_rect(*rect),
                    "{language:?}: {text:?} at {rect:?} runs out of its control at {control:?}"
                );
            }
        }
        for (i, (a, a_rect)) in texts.iter().enumerate() {
            for (b, b_rect) in &texts[i + 1..] {
                assert!(
                    !a_rect.shrink(0.5).intersects(b_rect.shrink(0.5)),
                    "{language:?}: {a:?} at {a_rect:?} runs into {b:?} at {b_rect:?}"
                );
            }
        }
    }
}

/// In a shorter window the sample photo gives up height so that the output folder stays above
/// the Start line, and takes it back when the window grows again.
#[test]
fn the_sample_photo_gives_way_to_the_output_folder() {
    let settings = Settings {
        method: Method::Mosaic,
        ..Settings::default()
    };
    let mut harness = harness(Language::En, settings);
    harness.run_traced();
    let photo = |harness: &Harness<'_, AppState>| {
        harness
            .get_by_role_and_label(Role::Image, "Anonymization style preview")
            .rect()
            .height()
    };
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Anonymization style preview")
            .is_none()
    );
    harness
        .get_by_role_and_label(Role::Button, "Show example")
        .click();
    harness.run_traced();
    let tall = photo(&harness);

    harness.set_size(egui::vec2(1100.0, 720.0));
    harness.run_traced();
    let short = photo(&harness);
    assert!(short < tall, "the photo keeps {short} of {tall}");
    let window = harness.ctx.content_rect().shrink(8.0);
    let footer_top = window.bottom() - 48.0;
    let folder = harness
        .get_by_role_and_label(Role::Button, "Choose…")
        .rect();
    assert!(
        folder.bottom() <= footer_top + 0.5,
        "the output folder at {folder:?} runs under the line at {footer_top}"
    );

    harness.set_size(egui::vec2(1100.0, 760.0));
    harness.run_traced();
    assert_eq!(photo(&harness), tall);
    harness
        .get_by_role_and_label(Role::Button, "Show example")
        .click();
    harness.run_traced();
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Anonymization style preview")
            .is_none()
    );
}

#[test]
fn resizing_keeps_the_review_checkbox_visible_and_clickable() {
    for language in Language::ALL {
        let mut h = harness(
            language,
            Settings {
                method: Method::Mosaic,
                ..Settings::default()
            },
        );
        let tr = h.state().tr();
        let review = tr.get("review-first");
        let hint = tr.get("start-needs-files");
        let example = tr.get("sample-toggle");
        h.run_traced();
        for expand in [false, true] {
            if expand {
                h.get_by_role_and_label(Role::Button, &example).click();
                h.run_traced();
            }
            for height in [
                760.,
                720.,
                690.,
                680.,
                665.,
                664.,
                663.,
                660.,
                610.,
                580.,
                560.,
                // Leave the same 459 points as a 560-point window with the Linux menu.
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                523.,
                760.,
            ] {
                h.set_size(egui::vec2(860., height));
                h.run_traced();
                let texts = drawn_texts(&h);
                let (_, _, clip) = texts.iter().find(|(t, _, _)| *t == review).unwrap();
                let (_, footer, _) = texts.iter().find(|(t, _, _)| *t == hint).unwrap();
                let checkbox = h.get_by_role_and_label(Role::CheckBox, &review);
                let rect = checkbox.rect();
                assert!(
                    clip.expand(0.5).contains_rect(rect) && rect.bottom() <= footer.top(),
                    "{language:?} at {height}, example open={expand}: review {rect:?}, clip {clip:?}, hint {footer:?}"
                );
                let before = h.state().settings.review;
                checkbox.click();
                h.run_traced();
                assert_ne!(
                    h.state().settings.review,
                    before,
                    "{language:?} at {height}"
                );
            }
        }
    }
}

/// The shape is chosen next to the method for fill, mosaic and blur, and runs take it.
#[test]
fn the_shape_is_chosen_under_how() {
    for method in [Method::Fill, Method::Mosaic, Method::Blur] {
        let mut harness = harness(
            Language::En,
            Settings {
                method,
                ..Settings::default()
            },
        );
        harness.run_traced();
        let chosen = |harness: &Harness<'_, AppState>, label: &str| {
            harness
                .get_by_role_and_label(Role::RadioButton, label)
                .accesskit_node()
                .toggled()
                == Some(Toggled::True)
        };
        assert!(chosen(&harness, "Rectangle") && !chosen(&harness, "Ellipse"));
        harness
            .get_by_role_and_label(Role::RadioButton, "Ellipse")
            .click();
        harness.run_traced();
        assert!(chosen(&harness, "Ellipse") && !chosen(&harness, "Rectangle"));
        assert_eq!(harness.state().settings.shape, Shape::Ellipse);
        assert_eq!(
            RunOptions::of(&harness.state().settings).style().shape,
            cloakframe_core::mask::Shape::Ellipse
        );
    }
}

#[test]
fn the_image_method_keeps_coverage_and_requires_a_readable_image() {
    let dir = Dir::new("custom-image");
    let mut harness = harness(
        Language::En,
        Settings {
            output: Some(dir.0.join("out")),
            ..Settings::default()
        },
    );
    harness.state_mut().tools.ort_library = Some(dir.file("libonnxruntime"));
    drop_files(&mut harness, &[dir.file("a.jpg")]);

    harness
        .get_by_role_and_label(Role::RadioButton, "Image")
        .click();
    harness.run_traced();
    assert_eq!(harness.state().settings.method, Method::Image);
    assert!(harness.query_by_label("Shape").is_none());
    assert!(harness.query_by_label("Rectangle").is_none());
    harness.get_by_label("Coverage");
    harness.get_by_role_and_label(Role::RadioButton, "Standard");
    harness.get_by_role_and_label(Role::Button, "Choose…");

    let start_is_disabled = |harness: &Harness<'_, AppState>| {
        harness
            .get_by_role_and_label(Role::Button, "Start")
            .accesskit_node()
            .is_disabled()
    };
    assert!(start_is_disabled(&harness));
    assert_eq!(harness.state().start_blocker(), Some("start-needs-image"));

    let path = dir.file("overlay.png");
    harness.state_mut().settings.custom_image = Some(path.clone());
    harness.run_traced();
    assert!(start_is_disabled(&harness));
    assert_eq!(
        harness.state().start_blocker(),
        Some("start-image-unreadable")
    );
    harness.get_by_label_contains("Could not read the chosen image:");

    image::RgbaImage::from_pixel(2, 2, image::Rgba([240, 30, 90, 255]))
        .save(&path)
        .unwrap();
    harness.run_traced();
    assert!(!start_is_disabled(&harness));
    assert_eq!(harness.state().start_blocker(), None);
    harness.get_by_label_contains("overlay.png");
    assert!(
        harness
            .query_by_label_contains("Could not read the chosen image:")
            .is_none()
    );
}

/// The coverage is chosen under the shape, standard at first, and runs take it.
#[test]
fn the_coverage_is_chosen_under_how() {
    let mut harness = harness(Language::En, Settings::default());
    harness.run_traced();
    let chosen = |harness: &Harness<'_, AppState>, label: &str| {
        harness
            .get_by_role_and_label(Role::RadioButton, label)
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    };
    assert!(chosen(&harness, "Standard") && !chosen(&harness, "Narrow"));
    harness
        .get_by_role_and_label(Role::RadioButton, "Narrow")
        .click();
    harness.run_traced();
    assert!(chosen(&harness, "Narrow") && !chosen(&harness, "Standard"));
    assert_eq!(harness.state().settings.coverage, Coverage::Narrow);
    assert_eq!(
        RunOptions::of(&harness.state().settings).style().padding,
        cloakframe_core::mask::Padding::NARROW
    );
}

/// The notices and the font license are drawn in full, in the bundled fonts only, and the
/// renderer the window runs on is named.
#[test]
fn the_about_window_draws_in_every_language() {
    for language in Language::ALL {
        let mut harness = harness(language, Settings::default());
        harness.state_mut().about_open = true;
        harness.state_mut().graphics = Some("wgpu, metal, Apple M4".to_owned());
        harness.run_traced();
        let title = harness.state().tr().get("about-title");
        harness.get_by_role_and_label(Role::Dialog, &title);
        harness.get_by_label_contains("wgpu, metal, Apple M4");
    }
}

fn required_env(name: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("{name} is not set (see CONTRIBUTING.md)"))
}

/// Start runs the engine on its own threads, and the window shows each item's state and the
/// summary. Needs the ONNX Runtime and the models the engine tests use (CONTRIBUTING.md).
#[test]
fn start_runs_the_engine_and_shows_the_result() {
    let dir = Dir::new("run");
    let input = dir.0.join("in");
    std::fs::create_dir_all(&input).unwrap();
    let assets = required_env("CLOAKFRAME_TEST_ASSETS");
    std::fs::copy(assets.join("lena.jpg"), input.join("lena.jpg")).unwrap();
    let output = dir.0.join("out");
    let settings = Settings {
        output: Some(output.clone()),
        review: false,
        ..Settings::default()
    };
    let mut harness = harness(Language::En, settings);
    harness.state_mut().tools = Tools {
        ort_library: Some(required_env("CLOAKFRAME_ORT_LIBRARY")),
        ..Tools::default()
    };
    harness.state_mut().folders = Folders {
        data: Some(dir.0.join("data")),
        models: Some(assets),
        app_models: false,
    };
    drop_files(&mut harness, &[input]);
    harness.get_by_role_and_label(Role::Button, "Start").click();
    // The spinner repaints while the run works, so the harness steps instead of settling.
    harness.step();
    finish_run(&mut harness);
    let board = harness.state().board.as_ref().unwrap();
    assert!(board.failure.is_none(), "{:?}", board.failure);
    let finished = board.finished.as_ref().unwrap();
    assert_eq!(
        finished.report.items[0].state,
        ItemState::Published(PublishBasis::AutomaticUnreviewed),
        "{:?}",
        finished.report.items[0].failure
    );
    assert!(output.join("lena.jpg").is_file());
    harness.get_by_label("1 saved");
    let comparison = "Compare with original";
    harness.get_by_role_and_label(Role::Image, "Saved copy");
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Original")
            .is_none()
    );
    harness
        .get_by_role_and_label(Role::CheckBox, comparison)
        .click();
    harness.run_traced();
    harness.get_by_label(&harness.state().tr().get("result-compare-drag-hint"));
    let divider = "Original width (%)";
    let position = |h: &Harness<'_, AppState>| {
        h.get_by_role_and_label(Role::Slider, divider)
            .accesskit_node()
            .numeric_value()
            .unwrap()
    };
    assert_eq!(position(&harness), 50.);
    harness.get_by_role_and_label(Role::Slider, divider).focus();
    harness.run_traced();
    for expected in [51., 52.] {
        harness.key_press(egui::Key::ArrowRight);
        harness.run_traced();
        assert_eq!(position(&harness), expected);
        assert!(
            harness
                .get_by_role_and_label(Role::Slider, divider)
                .is_focused()
        );
    }
    harness
        .get_by_role_and_label(Role::Slider, divider)
        .set_value_accesskit(100.);
    harness.run_traced();
    assert_eq!(position(&harness), 98.);
    let badge = |h: &Harness<'_, AppState>, caption: &str| {
        drawn_texts(h).iter().any(|(text, _, _)| text == caption)
    };
    assert!(badge(&harness, "Original") && !badge(&harness, "Saved copy"));
    harness
        .get_by_role_and_label(Role::Slider, divider)
        .decrement_accesskit();
    harness.run_traced();
    assert_eq!(position(&harness), 97.);
    harness.key_press(egui::Key::Home);
    harness.run_traced();
    assert_eq!(position(&harness), 2.);
    assert!(!badge(&harness, "Original") && badge(&harness, "Saved copy"));
    harness
        .get_by_role_and_label(Role::RadioButton, "Side by side")
        .click();
    harness.run_traced();
    let original = harness
        .get_by_role_and_label(Role::Image, "Original")
        .rect();
    let copy = harness
        .get_by_role_and_label(Role::Image, "Saved copy")
        .rect();
    assert!(original.right() < copy.left());
    harness
        .get_by_role_and_label(Role::CheckBox, comparison)
        .click();
    harness.run_traced();
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Original")
            .is_none()
    );
    // The title says when the run ended and where it saved.
    harness.get_by(|node| {
        shown_text(node).is_some_and(|l| l.starts_with("Today ") && l.ends_with(" · out"))
    });
    // The row counts what was masked.
    harness
        .get_by_role_and_label(Role::ListItem, "lena.jpg, Saved, 1 face")
        .get_by_role_and_label(Role::Button, "Show in Folder");
    // The details keep their 10 point margin above the window's bottom, folded and unfolded.
    let bottom = harness.ctx.content_rect().shrink(8.0).bottom() - 10.0;
    let folded = harness.get_by_label("Details").rect();
    assert!(
        folded.bottom() <= bottom + 0.5,
        "the folded details at {folded:?} run past {bottom}"
    );
    harness.get_by_label("Details").click();
    harness.run_traced();
    let log = harness.get_by_role_and_label(Role::List, "Details");
    let unfolded = log.get_by_label_contains("lena.jpg  Saved").rect();
    assert!(
        unfolded.bottom() <= bottom + 0.5,
        "the unfolded details at {unfolded:?} run past {bottom}"
    );
    harness
        .get_by_role_and_label(Role::Button, "New Task")
        .click();
    harness.run_traced();
    assert!(harness.state().board.is_none());
}

/// The words of a label, which are its value.
fn shown_text(node: &egui_kittest::kittest::AccessKitNode<'_>) -> Option<String> {
    (node.role() == Role::Label).then(|| node.value()).flatten()
}

fn session_item(
    item: u64,
    input: PathBuf,
    media: StoredMedia,
    evidence: Vec<CoverageEvidence>,
) -> SessionItem {
    let key = ReviewKey {
        input: Digest([1; 32]),
        models: Digest([2; 32]),
        settings: Digest([3; 32]),
        timeline: Digest([4; 32]),
    };
    SessionItem {
        item: ItemId(item),
        destination: PathBuf::from(input.file_name().unwrap()),
        conflict: None,
        suggestion: None,
        source: SourceStamp::of(&input).unwrap(),
        input,
        revision: ReviewRevision::first(key),
        media,
        evidence,
    }
}

fn photo_review(dir: &Dir, evidence: Vec<CoverageEvidence>) -> Harness<'static, AppState> {
    let photo = dir.0.join("face.png");
    image::RgbImage::new(64, 48).save(&photo).unwrap();
    let folders = Folders {
        data: Some(dir.0.join("data")),
        models: None,
        app_models: false,
    };
    let face = Detection::new(
        ModelId::YuNet,
        0.9,
        Rect::new(12.0, 12.0, 20.0, 20.0).unwrap(),
        None,
        None,
    )
    .unwrap();
    let id = SessionId::generate();
    folders
        .sessions()
        .unwrap()
        .save(
            &id,
            &Session {
                version: FORMAT_VERSION,
                options: None,
                output: dir.0.join("out"),
                items: vec![session_item(
                    0,
                    photo,
                    StoredMedia::Photo {
                        detections: vec![face],
                        edits: Default::default(),
                    },
                    evidence,
                )],
            },
        )
        .unwrap();
    let mut harness = harness(Language::En, Settings::default());
    let ctx = harness.ctx.clone();
    let review = cloakframe_app::review::Review::open(
        id,
        &folders,
        &Tools::default(),
        &harness.state().settings,
        &ctx,
    )
    .unwrap();
    let mut screen = cloakframe_app::editor::ReviewScreen::new(review);
    screen.open_item(ItemId(0), &ctx);
    screen.wait_for_picture(&ctx);
    screen.review.drafts.get_mut(&ItemId(0)).unwrap().selected = Some(Pick::Detection(0));
    harness.state_mut().review = Some(screen);
    harness.step();
    harness
}

#[test]
fn saved_filter_omits_pending_renders_and_the_saving_spinner() {
    use cloakframe_app::review::Status;
    let dir = Dir::new("saved-filter");
    let mut h = photo_review(&dir, Vec::new());
    let ctx = h.ctx.clone();
    let screen = h.state_mut().review.as_mut().unwrap();
    screen.editor = None;
    for (id, status) in [
        (1, Status::Saved(dir.0.join("out.png"))),
        (2, Status::Rendering),
    ] {
        let mut item = screen.review.order[0].clone();
        item.item = ItemId(id);
        screen.review.status.insert(item.item, status);
        screen.review.order.push(item);
    }
    h.step();
    h.state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_thumbnails(&ctx);
    h.step();
    h.get_by_label("Saved  1").click();
    h.step();
    h.get_by_role_and_label(Role::List, "Saved items");
    assert!(h.query_by_label("Saving the reviewed files…").is_none());
    assert!(
        h.query_by_role_and_label(Role::List, "Items to review")
            .is_none()
    );
}

#[test]
fn photo_toolbar_zooms_and_previews_without_editing_hidden_masks() {
    let dir = Dir::new("photo-toolbar");
    let mut h = photo_review(&dir, Vec::new());
    let ctx = h.ctx.clone();
    let settle = |h: &mut Harness<'_, AppState>| {
        for _ in 0..2 {
            h.step();
            h.state_mut()
                .review
                .as_mut()
                .unwrap()
                .wait_for_picture(&ctx);
        }
        h.run_traced();
    };
    settle(&mut h);
    let view = |h: &Harness<'_, AppState>| {
        h.state()
            .review
            .as_ref()
            .unwrap()
            .editor
            .as_ref()
            .unwrap()
            .view
            .unwrap()
    };
    let preview = |h: &Harness<'_, AppState>| {
        h.state()
            .review
            .as_ref()
            .unwrap()
            .editor
            .as_ref()
            .unwrap()
            .previewing
    };
    let fit = view(&h);
    h.get_by_role_and_label(Role::Button, "Zoom out").click();
    settle(&mut h);
    assert_eq!(view(&h).scale, fit.scale / 2.);
    h.get_by_role_and_label(Role::Button, "Zoom in").click();
    settle(&mut h);
    assert_eq!(view(&h), fit);
    h.get_by_label_contains("Actual size").click();
    settle(&mut h);
    assert!((view(&h).scale * ctx.pixels_per_point() - 1.).abs() < 0.001);
    h.get_by_role_and_label(Role::Button, "Fit").click();
    settle(&mut h);
    assert_eq!(view(&h), fit);
    h.get_by_role_and_label(Role::Button, "Preview").click();
    settle(&mut h);
    assert!(preview(&h));
    let center = h.get_by_label("Photo editor").rect().center();
    h.hover_at(center);
    h.step();
    h.drag_at(center);
    h.step();
    let end = center + egui::vec2(48., 48.);
    h.hover_at(end);
    h.step();
    h.drop_at(end);
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert!(preview(&h));
    let draft = &h.state().review.as_ref().unwrap().review.drafts[&ItemId(0)];
    assert!(!draft.is_excluded(0));
    assert!(draft.doc.edits.added.is_empty());
    // Escape should leave the preview from the inspector as well as the canvas.
    h.key_press(egui::Key::F6);
    settle(&mut h);
    assert!(preview(&h));
    assert!(h.get_by_label("Approve and Save").is_focused());
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!preview(&h));
    assert_eq!(
        h.state().review.as_ref().unwrap().review.drafts[&ItemId(0)].selected,
        Some(Pick::Detection(0))
    );
}

#[test]
fn command_enter_never_unmasks_a_detection_when_approval_is_blocked() {
    let capped = CoverageEvidence::unresolved(Problem::CappedCandidates {
        model: ModelId::YuNet,
        frame: None,
        kept: 100,
        found: 259,
    });
    for (case, evidence) in [("guard", vec![]), ("unresolved", vec![capped])] {
        let dir = Dir::new(case);
        let mut harness = photo_review(&dir, evidence);
        if case == "unresolved" {
            harness.input_mut().time = Some(2.0);
            harness.step();
        }
        assert!(harness.get_by_label("Photo editor").is_focused());
        assert!(
            harness
                .get_by_label("Approve and Save")
                .accesskit_node()
                .is_disabled()
        );
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
        harness.step();
        let excluded = |h: &Harness<'_, AppState>| {
            h.state().review.as_ref().unwrap().review.drafts[&ItemId(0)].is_excluded(0)
        };
        assert!(
            !excluded(&harness),
            "{case}: Command+Enter unmasked the face"
        );
        harness.key_press(egui::Key::Enter);
        harness.step();
        assert!(excluded(&harness), "{case}: Enter did not toggle the face");
    }
}

#[test]
fn holding_enter_toggles_a_detection_only_once() {
    let dir = Dir::new("repeat-enter");
    let mut harness = photo_review(&dir, vec![]);
    let excluded = |h: &Harness<'_, AppState>| {
        h.state().review.as_ref().unwrap().review.drafts[&ItemId(0)].is_excluded(0)
    };
    assert!(harness.get_by_label("Photo editor").is_focused());
    harness.key_down(egui::Key::Enter);
    harness.step();
    assert!(excluded(&harness));
    harness.key_down(egui::Key::Enter);
    harness.step();
    assert!(excluded(&harness));
    harness.key_up(egui::Key::Enter);
    harness.step();
    harness.key_press(egui::Key::Enter);
    harness.step();
    assert!(!excluded(&harness));
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[test]
fn global_shortcuts_do_not_open_settings_or_quit_behind_shortcuts_help() {
    let dir = Dir::new("modal-shortcuts");
    let mut harness = photo_review(&dir, vec![]);
    harness.event(egui::Event::Text("?".into()));
    harness.run();
    harness.get_by_role_and_label(Role::Dialog, "Shortcuts");
    let command_down = |harness: &Harness<'_, AppState>, key| {
        harness.event(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
        harness.event(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        });
    };
    for key in [egui::Key::Comma, egui::Key::Q] {
        command_down(&harness, key);
        harness.step();
        assert!(
            !harness.output().viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::Close)
        );
        assert!(
            harness
                .query_by_role_and_label(Role::Dialog, "Settings")
                .is_none()
        );
        harness.get_by_role_and_label(Role::Dialog, "Shortcuts");
        harness.key_up_modifiers(egui::Modifiers::COMMAND, key);
        harness.step();
    }
    harness.get_by_role_and_label(Role::Button, "Close").click();
    harness.run();
    command_down(&harness, egui::Key::Comma);
    harness.run();
    harness.get_by_role_and_label(Role::Dialog, "Settings");
}

#[test]
fn f6_switches_between_the_photo_canvas_and_inspector() {
    let dir = Dir::new("f6");
    let mut harness = photo_review(
        &dir,
        vec![CoverageEvidence::unresolved(Problem::CappedCandidates {
            model: ModelId::YuNet,
            frame: None,
            kept: 100,
            found: 259,
        })],
    );
    assert!(harness.get_by_label("Photo editor").is_focused());
    harness.key_press(egui::Key::F6);
    harness.step();
    assert!(
        harness.get_by_label("More").is_focused(),
        "focus after F6: {:?}",
        harness.ctx.memory(|m| m.focused()),
    );
    harness.input_mut().time = Some(2.0);
    harness.key_press(egui::Key::F6);
    harness.run_traced();
    assert!(harness.get_by_label("Photo editor").is_focused());
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .review
        .drafts
        .get_mut(&ItemId(0))
        .unwrap()
        .resolve(0, cloakframe_core::coverage::Resolution::Dismissed);
    harness.key_press(egui::Key::F6);
    harness.run_traced();
    assert!(harness.get_by_label("Approve and Save").is_focused());
    harness.key_press(egui::Key::F6);
    harness.run_traced();
    assert!(harness.get_by_label("Photo editor").is_focused());

    let screen = harness.state_mut().review.as_mut().unwrap();
    screen.review.status.insert(
        ItemId(0),
        cloakframe_app::review::Status::Saved(dir.0.join("out/face.png")),
    );
    harness.key_press(egui::Key::F6);
    harness.run_traced();
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Detection limit reached: 100 of 259 kept")
            .is_focused()
    );
    harness.key_press(egui::Key::F6);
    harness.run_traced();
    assert!(harness.get_by_label("Photo editor").is_focused());
}

#[test]
fn closing_with_unsaved_review_edits_asks_before_quitting() {
    let dir = Dir::new("quit-unsaved");
    let mut harness = photo_review(&dir, Vec::new());
    harness.key_press(egui::Key::Enter);
    harness.step();
    assert!(
        harness
            .state()
            .review
            .as_ref()
            .unwrap()
            .review
            .has_unsaved_edits()
    );
    close(&mut harness);
    assert!(commands(&harness).contains(&egui::ViewportCommand::CancelClose));
    harness.step();
    harness.get_by_role_and_label(Role::Dialog, "Leave this review?");
    harness.get_by_role_and_label(Role::Button, "Stay").click();
    harness.step();
    assert!(!commands(&harness).contains(&egui::ViewportCommand::Close));
    assert!(harness.state().review.is_some());
    close(&mut harness);
    assert!(commands(&harness).contains(&egui::ViewportCommand::CancelClose));
    harness.step();
    harness.get_by_role_and_label(Role::Button, "Leave").click();
    harness.step();
    assert!(commands(&harness).contains(&egui::ViewportCommand::Close));
    assert!(harness.state().review.is_none());
}

/// A session a run left is listed when the app starts again and opens to its queue: items with
/// unresolved problems first, each with what it waits for; the editor lists an item's problems.
/// It is discarded only once the user confirms.
#[test]
fn reviews_kept_by_earlier_runs_are_listed_opened_and_discarded() {
    let dir = Dir::new("sessions");
    let output = dir.0.join("out");
    let folders = Folders {
        data: Some(dir.0.join("data")),
        models: None,
        app_models: false,
    };
    let photo = dir.file("photo.jpg");
    let clip = dir.file("clip.mp4");
    let gone = dir.file("gone.jpg");
    let capped = CoverageEvidence::unresolved(Problem::CappedCandidates {
        model: ModelId::YuNet,
        frame: None,
        kept: 100,
        found: 259,
    });
    let gap = CoverageEvidence::unresolved(Problem::UnresolvedGap {
        detection: DetectionKind::Face,
        tracks: vec![1, 2],
        first: 30,
        last: 65,
    });
    let photo_media = || StoredMedia::Photo {
        detections: Vec::new(),
        edits: Default::default(),
    };
    let session = Session {
        version: FORMAT_VERSION,
        options: None,
        output: output.clone(),
        items: vec![
            session_item(0, gone.clone(), photo_media(), Vec::new()),
            session_item(1, photo, photo_media(), vec![capped]),
            session_item(
                2,
                clip,
                StoredMedia::Video {
                    frames: 300,
                    width: 64,
                    height: 48,
                    seconds: 10.0,
                    tracks: Vec::new(),
                    edits: Default::default(),
                },
                vec![gap],
            ),
        ],
    };
    let store = folders.sessions().unwrap();
    let id = SessionId::generate();
    store.save(&id, &session).unwrap();
    std::fs::remove_file(&gone).unwrap();

    let mut harness = harness(Language::En, Settings::default());
    harness.state_mut().set_folders(folders);
    harness.step();
    harness.state_mut().wait_for_sessions();
    harness.run_traced();
    // The sidebar names the folder and the day; the whole path and what changed are in the
    // row's name and its hover.
    harness.get_by_role_and_label(Role::List, "Waiting for review");
    let rest = format!(", 3 items for {}, one original changed", output.display());
    let row = harness
        .get_by(|node| {
            node.role() == Role::ListItem
                && node
                    .label()
                    .is_some_and(|l| l.starts_with("out, Today ") && l.ends_with(&rest))
        })
        .accesskit_node()
        .label()
        .unwrap();
    harness.get_by_label("out");
    harness.get_by(|node| {
        shown_text(node).is_some_and(|l| l.starts_with("Today ") && !l.contains(','))
    });

    harness.get_by_role_and_label(Role::Button, &row).click();
    // The queue's thumbnails and the editor's photo are made on threads of their own; the
    // harness waits for them before it settles.
    harness.step();
    let ctx = harness.ctx.clone();
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_thumbnails(&ctx);
    harness.run_traced();
    harness.get_by_label("3 left to review");
    harness.get_by_role_and_label(Role::List, "Items to review");
    let order: Vec<u64> = harness
        .state()
        .review
        .as_ref()
        .unwrap()
        .review
        .order
        .iter()
        .map(|i| i.item.0)
        .collect();
    assert_eq!(order, [1, 2, 0], "unresolved problems first");
    assert!(store.lock(&id).is_err(), "held while it is open");

    harness.get_by_label_contains("photo.jpg").click();
    harness.step();
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    harness.run_traced();
    harness.get_by_label("Detection limit reached: 100 of 259 kept");
    harness.get_by_label("Not resolved");
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Approve and Save")
            .accesskit_node()
            .is_disabled()
    );
    harness
        .get_by_role_and_label(Role::Button, "Nothing to Mask")
        .click();
    harness.run_traced();
    harness.get_by_label("Nothing to mask");
    let approve = harness.get_by_role_and_label(Role::Button, "Approve and Save");
    assert!(!approve.accesskit_node().is_disabled());
    // The hint under the photo sits in a band as tall as the footer beside it, level with its
    // button.
    let hint = harness
        .get_by_label(
            "Click to mask or unmask · Drag to add an area · Hold Space to see the result",
        )
        .rect();
    assert!(
        (hint.center().y - approve.rect().center().y).abs() <= 1.0,
        "the hint at {hint:?} is not level with Approve and Save at {:?}",
        approve.rect()
    );
    harness.get_by_role_and_label(Role::Button, "Next").click();
    harness.step();
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    harness.run_traced();
    harness.get_by_label("Face lost in frames 30–65 (1.2 s)");
    harness.get_by_label("The video cannot be shown: this run does not process videos");
    harness.get_by_role_and_label(Role::Button, "Next").click();
    harness.step();
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    harness.run_traced();
    harness.get_by_label("The original changed or is gone; run it again");
    harness.get_by_label("3 of 3");
    harness.get_by_role_and_label(Role::Button, "List").click();
    harness.run_traced();
    harness.get_by_label("gone.jpg, Original changed");
    harness.get_by_label("photo.jpg, To review");
    harness.get_by_label("clip.mp4, One problem");
    // Leaving a review with unapproved edits asks first; Stay keeps it, Leave releases the lock.
    harness
        .get_by_role_and_label(Role::Button, "New Task")
        .click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Dialog, "Leave this review?");
    harness.get_by_role_and_label(Role::Button, "Stay").click();
    harness.run_traced();
    assert!(harness.state().review.is_some());
    harness
        .get_by_role_and_label(Role::Button, "New Task")
        .click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Button, "Leave").click();
    settle_with_sessions(&mut harness);
    assert!(harness.state().review.is_none());
    assert!(store.lock(&id).is_ok(), "let go once it is closed");

    harness
        .get_by_role_and_label(Role::Button, &row)
        .click_secondary();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Discard…")
        .click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Dialog, "Discard this review?");
    harness.get_by_role_and_label(Role::Button, "Keep").click();
    harness.run_traced();
    assert!(store.load(&id).is_ok(), "kept until the user confirms");
    harness
        .get_by_role_and_label(Role::Button, &row)
        .click_secondary();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Discard…")
        .click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Discard")
        .click();
    harness.step();
    settle_with_sessions(&mut harness);
    assert!(store.list().unwrap().is_empty());
    assert!(harness.state().sessions.list.is_empty());
    assert!(harness.query_by_label("Waiting for review").is_none());
}

/// Opens the one review the sidebar lists.
fn open_session(harness: &mut Harness<'_, AppState>) {
    harness
        .get_by(|node| {
            node.role() == Role::Button
                && node
                    .label()
                    .is_some_and(|l| l.contains(" items for ") || l.contains(" item for "))
        })
        .click();
}

fn pixels(path: &Path) -> image::RgbImage {
    let budget = MemoryBudget::new(1 << 30);
    let source = read_source(path).unwrap();
    decode(&source, &budget, &CancelToken::new())
        .unwrap()
        .image
        .to_rgb8()
}

/// The mean absolute difference of two images' pixels in `area`.
fn difference(a: &image::RgbImage, b: &image::RgbImage, area: Rect) -> f64 {
    let (x0, y0) = (area.x() as u32, area.y() as u32);
    let (x1, y1) = (area.right() as u32, area.bottom() as u32);
    let mut sum = 0u64;
    let mut n = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let (p, q) = (a.get_pixel(x, y).0, b.get_pixel(x, y).0);
            sum += (0..3).map(|c| u64::from(p[c].abs_diff(q[c]))).sum::<u64>();
            n += 3;
        }
    }
    sum as f64 / n as f64
}

/// A run held for review opens in the editor from its result. Clicking a detection leaves it
/// unmasked, undo and redo walk the changes, a drag adds an area, Space previews the masking and
/// `?` lists the shortcuts; the saved photo is masked as decided. Exporting without
/// anonymization asks first. Needs the ONNX Runtime and the models (CONTRIBUTING.md).
#[test]
fn the_editor_decides_what_is_masked_and_saves_it() {
    let dir = Dir::new("editor");
    let input = dir.0.join("in");
    std::fs::create_dir_all(&input).unwrap();
    let assets = required_env("CLOAKFRAME_TEST_ASSETS");
    for name in ["a.jpg", "b.jpg"] {
        std::fs::copy(assets.join("lena.jpg"), input.join(name)).unwrap();
    }
    let output = dir.0.join("out");
    let settings = Settings {
        output: Some(output.clone()),
        method: Method::Fill,
        ..Settings::default()
    };
    let mut harness = harness(Language::En, settings);
    harness.state_mut().tools = Tools {
        ort_library: Some(required_env("CLOAKFRAME_ORT_LIBRARY")),
        ..Tools::default()
    };
    let folders = Folders {
        data: Some(dir.0.join("data")),
        models: Some(assets.clone()),
        app_models: false,
    };
    harness.state_mut().set_folders(folders.clone());
    drop_files(&mut harness, std::slice::from_ref(&input));
    harness.get_by_role_and_label(Role::Button, "Start").click();
    harness.step();
    finish_run(&mut harness);
    let rows = harness.query_all_by_label("Review").count();
    assert_eq!(rows, 2, "one Review button for each item held");
    // The review masks as the run would have, whatever the main screen says by then.
    harness.state_mut().settings.method = Method::Blur;
    harness
        .get_by_role_and_label(Role::Button, "Start Review")
        .click();
    harness.step();
    let ctx = harness.ctx.clone();
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_thumbnails(&ctx);
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Continue review")
        .click();
    harness.step();
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    harness.run_traced();
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    harness.run_traced();

    let (face, view) = {
        let screen = harness.state().review.as_ref().unwrap();
        let item = &screen.review.order[0];
        let StoredMedia::Photo { detections, .. } = &item.media else {
            panic!("a photo")
        };
        assert_eq!(detections.len(), 1, "Lena's face");
        (
            detections[0].bbox(),
            screen.editor.as_ref().unwrap().view.unwrap(),
        )
    };
    let canvas = harness.get_by_label("Photo editor").rect();
    let origin = canvas.center() - view.center.to_vec2() * view.scale;
    let on_screen = |x: f32, y: f32| origin + egui::vec2(x, y) * view.scale;
    let item = ItemId(0);
    let draft =
        |h: &Harness<'_, AppState>| h.state().review.as_ref().unwrap().review.drafts[&item].clone();

    let center = face.center();
    harness.hover_at(on_screen(center.x, center.y));
    harness.step();
    harness.drag_at(on_screen(center.x, center.y));
    harness.step();
    harness.drop_at(on_screen(center.x, center.y));
    harness.step();
    assert!(
        draft(&harness).is_excluded(0),
        "a click leaves the face unmasked"
    );
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.step();
    assert!(!draft(&harness).is_excluded(0), "undone");
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    );
    harness.step();
    assert!(draft(&harness).is_excluded(0), "redone");

    let added = Rect::new(20.0, 20.0, 60.0, 50.0).unwrap();
    harness.hover_at(on_screen(added.x(), added.y()));
    harness.step();
    harness.drag_at(on_screen(added.x(), added.y()));
    harness.step();
    for t in [0.3, 0.6, 1.0] {
        harness.hover_at(on_screen(
            added.x() + added.width() * t,
            added.y() + added.height() * t,
        ));
        harness.step();
    }
    harness.drop_at(on_screen(added.right(), added.bottom()));
    harness.step();
    let areas = draft(&harness).doc.edits.added;
    assert_eq!(areas.len(), 1, "a drag adds an area");
    assert!(
        (areas[0].x() - added.x()).abs() < 2.0 && (areas[0].width() - added.width()).abs() < 2.0,
        "{areas:?}"
    );
    harness.key_press(egui::Key::ArrowRight);
    harness.step();
    let moved = draft(&harness).doc.edits.added[0];
    assert_eq!(
        moved.x(),
        areas[0].x() + 1.0,
        "the arrow keys move the selected area"
    );

    harness.key_down(egui::Key::Space);
    harness.step();
    assert!(
        harness
            .state()
            .review
            .as_ref()
            .unwrap()
            .editor
            .as_ref()
            .unwrap()
            .previewing
    );
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    let selected = draft(&harness).selected;
    harness.hover_at(on_screen(center.x, center.y));
    harness.step();
    harness.drag_at(on_screen(center.x, center.y));
    harness.step();
    harness.drop_at(on_screen(center.x, center.y));
    harness.step();
    assert!(
        draft(&harness).is_excluded(0),
        "the preview hides the boxes, so the click was not aimed at one"
    );
    assert_eq!(draft(&harness).selected, selected);
    harness.key_up(egui::Key::Space);
    harness.step();
    assert!(
        !harness
            .state()
            .review
            .as_ref()
            .unwrap()
            .editor
            .as_ref()
            .unwrap()
            .previewing
    );

    harness.event(egui::Event::Text("?".to_owned()));
    harness.step();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Dialog, "Shortcuts");
    harness.get_by_label("Preview the masking");
    harness.get_by_role_and_label(Role::Button, "Close").click();
    harness.run_traced();
    assert!(harness.query_by_label("Preview the masking").is_none());
    harness.key_press(egui::Key::Escape);
    harness.step();
    harness.key_press(egui::Key::Tab);
    harness.step();
    assert_eq!(
        draft(&harness).selected,
        Some(Pick::Detection(0)),
        "Tab selects the face"
    );
    // A confirmation takes the keys from the editor behind it.
    harness.get_by_role_and_label(Role::Button, "More").click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Export Without Anonymization…")
        .click();
    harness.run_traced();
    harness.key_press(egui::Key::PageDown);
    harness.run_traced();
    assert!(draft(&harness).is_excluded(0));
    let screen = harness.state().review.as_ref().unwrap();
    assert!(screen.confirm.is_some(), "still asking");
    assert_eq!(screen.editor.as_ref().map(|e| e.item), Some(item));
    harness.key_press(egui::Key::Tab);
    harness.run_traced();
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Export Without Anonymization")
            .is_focused(),
        "Tab reaches the confirmation's buttons"
    );
    harness.key_press(egui::Key::Tab);
    harness.run_traced();
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Cancel")
            .is_focused()
    );
    harness.key_press(egui::Key::Enter);
    harness.run_traced();
    assert!(draft(&harness).is_excluded(0), "Enter left the face alone");
    assert!(harness.state().review.as_ref().unwrap().confirm.is_none());
    harness.key_press(egui::Key::Enter);
    harness.step();
    assert!(!draft(&harness).is_excluded(0), "Enter masks it again");
    harness.key_press(egui::Key::Enter);
    harness.step();
    assert!(draft(&harness).is_excluded(0));

    // Another file appeared after the scan. The results must follow the renamed
    // copy without replacing the file that got there first.
    std::fs::create_dir_all(&output).unwrap();
    let existing = dir.file("out/a.jpg");
    harness
        .get_by_role_and_label(Role::Button, "Approve and Save")
        .click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Save as a (2).jpg")
        .click();
    // The next photo opens while this one renders. The render's end repaints, so the harness
    // waits for it too before it settles.
    harness.step();
    // The second click of a double click lands on the next photo's button, loaded or not.
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    harness.step();
    let approve = harness.get_by_role_and_label(Role::Button, "Approve and Save");
    assert!(
        approve.accesskit_node().is_disabled(),
        "not yet, just after it opened"
    );
    // Harness::click advances 250 ms for each move, press and release. Keep
    // both events of this second click within the actual 500 ms guard.
    let pos = approve.rect().center();
    for pressed in [true, false] {
        harness.input_mut().time = Some(harness.ctx.input(|i| i.time) + 0.04);
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.input_mut().time = None;
    assert!(
        harness
            .state()
            .review
            .as_ref()
            .unwrap()
            .review
            .is_open(ItemId(1)),
        "a double click decided a photo nobody had seen"
    );
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    harness.state_mut().wait_for_review();
    harness.run_traced();
    let screen = harness.state().review.as_ref().unwrap();
    assert_eq!(
        screen.editor.as_ref().map(|e| e.item),
        Some(ItemId(1)),
        "on to the next item"
    );
    harness.get_by_label("1 of 1");
    for _ in 0..3 {
        harness.step();
    }
    assert!(
        !harness
            .get_by_role_and_label(Role::Button, "Approve and Save")
            .accesskit_node()
            .is_disabled(),
        "once it has been on screen for a moment"
    );

    harness.get_by_role_and_label(Role::Button, "More").click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Export Without Anonymization…")
        .click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Dialog, "Export without anonymization?");
    harness
        .get_by_role_and_label(Role::Button, "Cancel")
        .click();
    harness.run_traced();
    assert!(harness.state().review.as_ref().unwrap().confirm.is_none());
    assert!(
        harness
            .state()
            .review
            .as_ref()
            .unwrap()
            .review
            .is_open(ItemId(1)),
        "not decided"
    );
    harness.get_by_role_and_label(Role::Button, "More").click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Export Without Anonymization…")
        .click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Export Without Anonymization")
        .click();
    harness.step();
    harness.state_mut().wait_for_review();
    harness.run_traced();
    harness.get_by_label("Every item of this review is saved.");
    harness.get_by_label("Nothing left to review");
    harness.get_by_role_and_label(Role::List, "Saved items");
    harness.get_by_label("b.jpg, Saved without masking");
    assert!(harness.state().sessions.list.is_empty());
    assert!(
        folders.sessions().unwrap().list().unwrap().is_empty(),
        "the finished session is removed"
    );

    let original = pixels(&input.join("a.jpg"));
    assert_eq!(std::fs::read(existing).unwrap(), b"x");
    let masked = pixels(&output.join("a (2).jpg"));
    let plain = pixels(&output.join("b.jpg"));
    assert!(
        difference(&original, &masked, face) < 6.0,
        "the face was left unmasked"
    );
    assert!(
        difference(&original, &masked, moved) > 40.0,
        "the added area is filled"
    );
    assert!(difference(&original, &plain, face) < 6.0, "nothing masked");
    // Going back redoes the frame for the main screen, which starts reading the sessions.
    harness.get_by_role_and_label(Role::Button, "Done").click();
    settle_with_sessions(&mut harness);
    assert!(harness.state().review.is_none());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Start Review")
            .is_none()
    );
    assert_eq!(harness.query_all_by_label("Show in Folder").count(), 2);
    harness.get_by_label("1 saved, 1 saved without masking");
    harness.get_by_label_contains("Some files were saved without masking");
    harness.get_by_label("Check before sharing  1").click();
    harness.run_traced();
    assert_eq!(harness.query_all_by_label("Show in Folder").count(), 1);
    harness.get_by_role_and_label(Role::ListItem, "b.jpg, Saved without masking");
    harness
        .get_by_role_and_label(Role::Button, "Compare")
        .click();
    harness.step();
    harness.state_mut().wait_for_thumbnails(&ctx);
    harness.run_traced();
    harness.get_by_role_and_label(Role::Dialog, "Compare with original");
    harness.get_by_role_and_label(Role::Slider, "Original width (%)");
    harness.get_by_label("Saved without masking");
    harness.key_press(egui::Key::Escape);
    harness.run_traced();
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Compare")
            .is_focused()
    );
    harness.get_by_label("Saved  1").click();
    harness.run_traced();
    assert!(
        harness
            .query_by_label("b.jpg, Saved without masking")
            .is_none()
    );
    harness.get_by_role_and_label(Role::ListItem, "a (2).jpg, Saved, Reviewed, Original a.jpg");
}

/// Where the test video's square is in frame `k`, in display pixels.
fn square_at(k: u64) -> Rect {
    Rect::new(40.0 + k as f32 * 2.0, 100.0, 60.0, 60.0).unwrap()
}

fn video_frames(path: &Path, ffmpeg: &Path, ffprobe: &Path) -> Vec<Rgb8Image> {
    let cancel = CancelToken::new();
    let source = source::open(ffprobe, path, &cancel).unwrap();
    let size = source.spec.display_size();
    let mut reader =
        FrameReader::start(ffmpeg, path, &source.spec, &source.frames, size, &cancel).unwrap();
    let mut frames = Vec::new();
    loop {
        let mut frame = Rgb8Image {
            width: 0,
            height: 0,
            data: Vec::new(),
        };
        if !reader.next_into(&mut frame).unwrap() {
            return frames;
        }
        frames.push(frame);
    }
}

/// The square's middle in frame `k`: white where it shows, under the fill's black where masked.
fn square_middle(frames: &[Rgb8Image], k: u64) -> u8 {
    let frame = &frames[k as usize];
    let c = square_at(k).center();
    let i = (c.y as usize * frame.width as usize + c.x as usize) * 3;
    frame.data[i]
}

/// A video's review: tracks are listed in the timeline and left unmasked, a gap is covered by a
/// track drawn over it from the tracks either side, frames are stepped through, previewed masked
/// and played, a track drawn and removed, and the decision renders as reviewed. The session is
/// what a run would keep, made with the square's tracks on either side of a gap.
#[test]
fn the_video_editor_edits_tracks_covers_a_gap_and_saves_it() {
    let dir = Dir::new("video-editor");
    let ffmpeg = required_env("CLOAKFRAME_FFMPEG");
    let ffprobe = required_env("CLOAKFRAME_FFPROBE");
    let input = dir.0.join("clip.mp4");
    let status = std::process::Command::new(required_env("CLOAKFRAME_TEST_FFMPEG"))
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg(
            "color=c=black:s=640x360:r=30:d=4[bg];color=c=white:s=60x60:r=30[sq];\
             [bg][sq]overlay=x='40+t*60':y=100:shortest=1",
        )
        .args([
            "-c:v", "libx264", "-crf", "1", "-g", "30", "-pix_fmt", "yuv420p",
        ])
        .arg(&input)
        .status()
        .unwrap();
    assert!(status.success());

    let tools = Tools {
        ffmpeg: Some(ffmpeg.clone()),
        ffprobe: Some(ffprobe.clone()),
        ..Tools::default()
    };
    let folders = Folders {
        data: Some(dir.0.join("data")),
        models: None,
        app_models: false,
    };
    let output = dir.0.join("out");
    let options = RunOptions {
        method: Method::Fill,
        ..RunOptions::of(&Settings::default())
    };
    let store = folders.sessions().unwrap();
    let id = SessionId::generate();
    let records = item_records_dir(&store.records_dir(&id), ItemId(0));
    std::fs::create_dir_all(&records).unwrap();
    let mut regions =
        RecordWriter::<TrackRegion>::create(&records.join("regions"), Order::Ascending).unwrap();
    for k in 0..120 {
        let track = match k {
            0..40 => Some(1),
            80.. => Some(2),
            _ => None,
        };
        let entries: Vec<TrackRegion> = track
            .map(|track| TrackRegion {
                kind: DetectionKind::Face,
                track,
                bbox: square_at(k),
                score: 0.9,
                roll: None,
                interpolated: false,
            })
            .into_iter()
            .collect();
        regions.frame(k, &entries).unwrap();
    }
    regions.finish(&[]).unwrap();
    let source = source::open(&ffprobe, &input, &CancelToken::new()).unwrap();
    assert_eq!(source.frames.len(), 120);
    let fingerprint = processor(&options, &tools, store.records_dir(&id))
        .unwrap()
        .fingerprint(&input);
    let key = ReviewKey {
        input: content_digest(&std::fs::read(&input).unwrap()),
        models: fingerprint.models,
        settings: fingerprint.settings,
        timeline: source.timeline_digest(),
    };
    let summary = |id, first, last| TrackSummary {
        id,
        kind: DetectionKind::Face,
        first,
        last,
        detections: 40,
        strong: 40,
        low_confidence: false,
    };
    let session = Session {
        version: FORMAT_VERSION,
        options: Some(serde_json::to_value(options).unwrap()),
        output: output.clone(),
        items: vec![SessionItem {
            revision: ReviewRevision::first(key),
            ..session_item(
                0,
                input.clone(),
                StoredMedia::Video {
                    frames: 120,
                    width: 640,
                    height: 360,
                    seconds: 4.0,
                    tracks: vec![summary(1, 0, 39), summary(2, 80, 119)],
                    edits: Default::default(),
                },
                vec![CoverageEvidence::unresolved(Problem::UnresolvedGap {
                    detection: DetectionKind::Face,
                    tracks: vec![1, 2],
                    first: 40,
                    last: 79,
                })],
            )
        }],
    };
    store.save(&id, &session).unwrap();

    let mut harness = harness(Language::En, Settings::default());
    harness.state_mut().tools = tools;
    harness.state_mut().set_folders(folders.clone());
    harness.step();
    harness.state_mut().wait_for_sessions();
    harness.run_traced();
    open_session(&mut harness);
    harness.step();
    let ctx = harness.ctx.clone();
    let wait = |h: &mut Harness<'_, AppState>| {
        h.state_mut()
            .review
            .as_mut()
            .unwrap()
            .wait_for_picture(&ctx);
    };
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_thumbnails(&ctx);
    harness.run_traced();
    harness.get_by_label_contains("clip.mp4").click();
    harness.step();
    wait(&mut harness);
    harness.step();
    wait(&mut harness);
    harness.run_traced();
    harness.get_by_label("0:00.0 / 0:04.0 · frame 0");
    harness.get_by_role_and_label(Role::List, "2 tracks, 2 masked");
    harness.get_by_label("Timeline");

    let item = ItemId(0);
    let draft =
        |h: &Harness<'_, AppState>| h.state().review.as_ref().unwrap().review.drafts[&item].clone();
    let at = |h: &Harness<'_, AppState>| {
        let screen = h.state().review.as_ref().unwrap();
        screen.editor.as_ref().unwrap().video.as_ref().unwrap().at
    };
    let step = |h: &mut Harness<'_, AppState>| {
        h.step();
        wait(h);
        h.step();
    };

    harness
        .get_by_role_and_label(Role::Button, "Next frame")
        .click();
    step(&mut harness);
    assert_eq!(at(&harness), 1);
    harness
        .get_by_role_and_label(Role::Button, "Previous frame")
        .click();
    step(&mut harness);
    assert_eq!(at(&harness), 0);
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Previous frame")
            .accesskit_node()
            .is_disabled()
    );

    harness.key_press(egui::Key::Tab);
    step(&mut harness);
    assert_eq!(draft(&harness).selected, Some(Pick::Track(1)));
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    step(&mut harness);
    assert!(!draft(&harness).is_track_excluded(1));
    harness.key_press(egui::Key::F6);
    harness.run_traced();
    assert!(harness.get_by_label("More").is_focused());
    harness.key_press(egui::Key::F6);
    harness.run_traced();
    assert!(harness.get_by_label("Video editor").is_focused());
    harness.get_by_label("Timeline").focus();
    harness.step();
    assert!(harness.get_by_label("Timeline").is_focused());
    harness.get_by_label("Timeline").set_value_accesskit(120.);
    step(&mut harness);
    assert_eq!(at(&harness), 119);
    for expected in [118, 117] {
        harness.key_press(egui::Key::ArrowLeft);
        step(&mut harness);
        assert_eq!(at(&harness), expected);
        assert!(harness.get_by_label("Timeline").is_focused());
    }
    harness.get_by_label("Timeline").increment_accesskit();
    step(&mut harness);
    assert_eq!(at(&harness), 118);
    harness.get_by_label("Timeline").set_value_accesskit(0.);
    step(&mut harness);
    assert_eq!(at(&harness), 0);
    harness.key_press(egui::Key::F6);
    harness.run_traced();
    assert!(harness.get_by_label("More").is_focused());
    harness.key_press(egui::Key::F6);
    harness.run_traced();
    assert!(harness.get_by_label("Video editor").is_focused());
    for tool in [CanvasTool::Pan, CanvasTool::Edit] {
        harness.key_press(egui::Key::H);
        step(&mut harness);
        let screen = harness.state().review.as_ref().unwrap();
        assert_eq!(screen.editor.as_ref().unwrap().tool, tool);
    }
    harness.key_press(egui::Key::Enter);
    step(&mut harness);
    assert!(
        draft(&harness).is_track_excluded(1),
        "Enter leaves it unmasked"
    );
    harness.run_traced();
    harness.get_by_role_and_label(Role::List, "2 tracks, 1 masked");
    assert_eq!(
        harness
            .get_by_role_and_label(Role::CheckBox, "Face, 0:00–0:01")
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::False)
    );

    harness.event(egui::Event::Text("]".to_owned()));
    step(&mut harness);
    assert_eq!(at(&harness), 40, "] goes to the gap");
    assert_eq!(draft(&harness).selected, Some(Pick::Problem(0)));
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Draw a Track Over It")
        .click();
    step(&mut harness);
    harness.run_traced();
    harness.get_by_label("Covered by a mask");
    let drawn = draft(&harness).doc.video.added_tracks[0].clone();
    assert_eq!((drawn.first, drawn.last), (40, 79));
    assert_eq!(
        drawn.rect_at(40),
        Some(square_at(39)),
        "from track 1's last box"
    );
    assert_eq!(
        drawn.rect_at(79),
        Some(square_at(80)),
        "to track 2's first box"
    );

    harness.key_press(egui::Key::ArrowRight);
    step(&mut harness);
    assert_eq!(at(&harness), 41);
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    step(&mut harness);
    assert_eq!(at(&harness), 71, "Shift moves a second");
    harness.key_press(egui::Key::End);
    step(&mut harness);
    assert_eq!(at(&harness), 119);
    harness.key_press(egui::Key::Home);
    step(&mut harness);
    assert_eq!(at(&harness), 0);
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    step(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    step(&mut harness);
    assert_eq!(at(&harness), 60);

    harness.key_down(egui::Key::M);
    step(&mut harness);
    {
        let screen = harness.state().review.as_ref().unwrap();
        let clip = &screen.editor.as_ref().unwrap().video.as_ref().unwrap().clip;
        let shown = clip.shown.as_ref().unwrap();
        assert!(
            shown.masked && shown.frame == 60,
            "M shows the frame masked"
        );
    }
    harness.key_up(egui::Key::M);
    step(&mut harness);

    harness
        .get_by_role_and_label(Role::Button, "Preview")
        .click();
    step(&mut harness);
    let masked = |h: &Harness<'_, AppState>| {
        h.state()
            .review
            .as_ref()
            .unwrap()
            .editor
            .as_ref()
            .unwrap()
            .video
            .as_ref()
            .unwrap()
            .clip
            .shown
            .as_ref()
            .unwrap()
            .masked
    };
    assert!(masked(&harness));
    harness
        .get_by_role_and_label(Role::Button, "Preview")
        .click();
    step(&mut harness);
    assert!(!masked(&harness));
    harness
        .get_by_role_and_label(Role::Button, "Zoom out")
        .click();
    step(&mut harness);
    let small = harness
        .state()
        .review
        .as_ref()
        .unwrap()
        .editor
        .as_ref()
        .unwrap()
        .video
        .as_ref()
        .unwrap()
        .view()
        .unwrap();
    harness.get_by_role_and_label(Role::Button, "Fit").click();
    step(&mut harness);
    let view = harness
        .state()
        .review
        .as_ref()
        .unwrap()
        .editor
        .as_ref()
        .unwrap()
        .video
        .as_ref()
        .unwrap()
        .view()
        .unwrap();
    assert!(small.scale < view.scale);
    let canvas = harness.get_by_label("Video editor").rect();
    let origin = canvas.center() - view.center.to_vec2() * view.scale;
    let on_screen = |x: f32, y: f32| origin + egui::vec2(x, y) * view.scale;
    let area = Rect::new(400.0, 240.0, 80.0, 60.0).unwrap();
    harness.hover_at(on_screen(area.x(), area.y()));
    harness.step();
    harness.drag_at(on_screen(area.x(), area.y()));
    harness.step();
    for t in [0.3, 0.6, 1.0] {
        harness.hover_at(on_screen(
            area.x() + area.width() * t,
            area.y() + area.height() * t,
        ));
        harness.step();
    }
    harness.drop_at(on_screen(area.right(), area.bottom()));
    step(&mut harness);
    let tracks = draft(&harness).doc.video.added_tracks;
    assert_eq!(tracks.len(), 2, "a drag draws a track");
    assert_eq!((tracks[1].first, tracks[1].last), (60, 89), "for a second");
    assert_eq!(draft(&harness).selected, Some(Pick::Manual(1)));
    harness.key_press(egui::Key::Delete);
    step(&mut harness);
    assert_eq!(draft(&harness).doc.video.added_tracks.len(), 1);

    harness.key_press(egui::Key::Space);
    harness.step();
    // Playback shows the frame it starts from, then the next at its time.
    for _ in 0..2 {
        let played = harness
            .state_mut()
            .review
            .as_mut()
            .unwrap()
            .editor
            .as_mut()
            .unwrap()
            .video
            .as_mut()
            .unwrap()
            .clip
            .wait_for_playback(&ctx);
        assert!(played, "Space plays");
        harness.step();
    }
    harness.key_press(egui::Key::Space);
    step(&mut harness);
    harness.run_traced();
    assert!(at(&harness) > 60, "playback moved on");
    harness.get_by_role_and_label(Role::Button, "Play");

    let next_played_frame = |h: &mut Harness<'_, AppState>| {
        let video = h
            .state_mut()
            .review
            .as_mut()
            .unwrap()
            .editor
            .as_mut()
            .unwrap()
            .video
            .as_mut()
            .unwrap();
        assert!(video.clip.wait_for_playback(&ctx), "playback continues");
        h.step();
    };
    let play_a_frame = |h: &mut Harness<'_, AppState>| {
        h.key_press(egui::Key::Space);
        h.step();
        next_played_frame(h);
    };
    let playing = |h: &Harness<'_, AppState>| {
        let screen = h.state().review.as_ref().unwrap();
        screen
            .editor
            .as_ref()
            .unwrap()
            .video
            .as_ref()
            .unwrap()
            .clip
            .playing
    };
    let click = |h: &mut Harness<'_, AppState>, at: egui::Pos2| {
        h.hover_at(at);
        h.step();
        h.drag_at(at);
        h.step();
        h.drop_at(at);
        h.step();
    };

    // Playback draws no boxes, so a press during it was not aimed at the drawn track here.
    let drawn = draft(&harness).doc.video.added_tracks[0].clone();
    play_a_frame(&mut harness);
    assert!(masked(&harness), "playback masks by default");
    let middle = drawn.rect_at(at(&harness)).unwrap().center();
    let from = on_screen(middle.x, middle.y);
    harness.hover_at(from);
    harness.step();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from + egui::vec2(20.0, 20.0));
    harness.step();
    harness.drop_at(from + egui::vec2(20.0, 20.0));
    step(&mut harness);
    let tracks = draft(&harness).doc.video.added_tracks;
    assert_eq!(tracks[0], drawn, "a hidden box does not move");
    assert_eq!(tracks.len(), 2, "the drag draws a new one");
    harness.key_press(egui::Key::Delete);
    step(&mut harness);

    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    step(&mut harness);
    assert!(at(&harness) >= 80, "in track 2");
    let selected = draft(&harness).selected;
    play_a_frame(&mut harness);
    assert!(playing(&harness));
    let middle = square_at(at(&harness)).center();
    click(&mut harness, on_screen(middle.x, middle.y));
    assert!(!playing(&harness), "a click stops playback");
    assert!(
        !draft(&harness).is_track_excluded(2),
        "and does no more: the track it landed on was not drawn"
    );
    assert_eq!(draft(&harness).selected, selected);
    step(&mut harness);

    harness.key_down(egui::Key::M);
    step(&mut harness);
    let middle = square_at(at(&harness)).center();
    click(&mut harness, on_screen(middle.x, middle.y));
    assert!(
        !draft(&harness).is_track_excluded(2),
        "M hides the boxes too"
    );
    assert_eq!(draft(&harness).selected, selected);
    harness.key_up(egui::Key::M);
    step(&mut harness);
    harness.run_traced();

    harness.get_by_role_and_label(Role::Button, "Play").click();
    harness.step();
    next_played_frame(&mut harness);
    for expected in [false, true] {
        harness
            .get_by_role_and_label(Role::CheckBox, "Mask during playback")
            .click();
        harness.step();
        next_played_frame(&mut harness);
        assert_eq!(masked(&harness), expected);
    }
    harness.get_by_role_and_label(Role::Button, "Stop").click();
    // The playback bar runs after the canvas. It requests the editable frame on the next pass.
    harness.step();
    assert!(!playing(&harness));
    step(&mut harness);
    harness.run_traced();
    assert!(!masked(&harness), "stopping returns to the editor");
    assert_eq!(draft(&harness).selected, selected);

    harness.event(egui::Event::Text("?".to_owned()));
    harness.step();
    harness.run_traced();
    harness.get_by_label("Play or stop");
    harness.get_by_role_and_label(Role::Button, "Close").click();
    harness.run_traced();

    harness
        .get_by_role_and_label(Role::Button, "Approve and Save")
        .click();
    harness.step();
    harness.state_mut().wait_for_review();
    harness.run_traced();
    harness.get_by_label("Every item of this review is saved.");

    let out = video_frames(&output.join("clip.mp4"), &ffmpeg, &ffprobe);
    assert_eq!(out.len(), 120);
    for k in [0, 20, 39] {
        assert!(
            square_middle(&out, k) > 200,
            "frame {k}: track 1 is not masked"
        );
    }
    for k in [40, 60, 79, 80, 100, 119] {
        assert!(square_middle(&out, k) < 30, "frame {k}: masked");
    }
}

fn close(harness: &mut Harness<'_, AppState>) {
    harness
        .input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    harness.step();
}

fn commands(harness: &Harness<'_, AppState>) -> Vec<egui::ViewportCommand> {
    harness
        .output()
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map(|v| v.commands.clone())
        .unwrap_or_default()
}

/// Closing the window while a run works asks first; once the user agrees, the run is
/// cancelled and the window closes after it has stopped and kept its review. Needs the ONNX
/// Runtime, the models and FFmpeg (CONTRIBUTING.md).
#[test]
fn closing_during_a_run_asks_and_waits_for_the_run_to_stop() {
    let dir = Dir::new("quit");
    let mut harness = started_run(&dir);

    close(&mut harness);
    assert!(commands(&harness).contains(&egui::ViewportCommand::CancelClose));
    assert_eq!(harness.state().quit, Quit::Asking);
    harness.step();
    harness.get_by_role_and_label(Role::Dialog, "A run is in progress");
    harness
        .get_by_role_and_label(Role::Button, "Keep Working")
        .click();
    harness.step();
    assert_eq!(harness.state().quit, Quit::No);

    close(&mut harness);
    harness.step();
    harness
        .get_by_role_and_label(Role::Button, "Cancel and Quit")
        .click();
    harness.step();
    assert_eq!(harness.state().quit, Quit::AfterRun);
    harness.state_mut().wait_for_run();
    harness.step();
    assert!(commands(&harness).contains(&egui::ViewportCommand::Close));
    assert_eq!(harness.state().quit, Quit::No);
    let finished = harness
        .state()
        .board
        .as_ref()
        .unwrap()
        .finished
        .as_ref()
        .unwrap();
    assert!(
        finished
            .report
            .items
            .iter()
            .all(|o| matches!(o.state, ItemState::NeedsReview | ItemState::Cancelled)),
        "{:?}",
        finished
            .report
            .items
            .iter()
            .map(|o| o.state)
            .collect::<Vec<_>>()
    );
}

/// A minute of video, which a run is still analysing when a test acts on it.
fn long_clip(dir: &Dir) -> PathBuf {
    let path = dir.0.join("long.mp4");
    let status = std::process::Command::new(required_env("CLOAKFRAME_TEST_FFMPEG"))
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x180:r=30:d=60",
        ])
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    path
}

/// A run of the long clip and a photo, started and drawn. Needs the ONNX Runtime, the models and
/// FFmpeg (CONTRIBUTING.md).
fn started_run(dir: &Dir) -> Harness<'static, AppState> {
    let assets = required_env("CLOAKFRAME_TEST_ASSETS");
    let photo = dir.0.join("lena.jpg");
    std::fs::copy(assets.join("lena.jpg"), &photo).unwrap();
    let settings = Settings {
        output: Some(dir.0.join("out")),
        ..Settings::default()
    };
    let mut harness = harness(Language::En, settings);
    harness.state_mut().tools = Tools {
        ort_library: Some(required_env("CLOAKFRAME_ORT_LIBRARY")),
        ffmpeg: Some(required_env("CLOAKFRAME_FFMPEG")),
        ffprobe: Some(required_env("CLOAKFRAME_FFPROBE")),
    };
    harness.state_mut().set_folders(Folders {
        data: Some(dir.0.join("data")),
        models: Some(assets),
        app_models: false,
    });
    drop_files(&mut harness, &[long_clip(dir), photo]);
    harness.get_by_role_and_label(Role::Button, "Start").click();
    harness.step();
    harness.state_mut().wait_for_run_items();
    harness.step();
    harness
}

fn outcome_states(harness: &Harness<'_, AppState>) -> Vec<(String, ItemState)> {
    let board = harness.state().board.as_ref().unwrap();
    let finished = board.finished.as_ref().unwrap();
    finished
        .report
        .items
        .iter()
        .map(|o| (board.name(o.item), o.state))
        .collect()
}

/// An item's own cancel button stops that item alone, and the others run on; Cancel All stops
/// the whole run. Needs the ONNX Runtime, the models and FFmpeg (CONTRIBUTING.md).
#[test]
fn cancel_stops_an_item_or_the_whole_run() {
    let dir = Dir::new("cancel-item");
    let mut harness = started_run(&dir);
    harness
        .get_by(|node| {
            node.role() == Role::ListItem
                && node
                    .label()
                    .is_some_and(|label| label.starts_with("long.mp4, "))
        })
        .get_by_role_and_label(Role::Button, "Cancel This Item")
        .click();
    harness.step();
    finish_run(&mut harness);
    let states = outcome_states(&harness);
    assert_eq!(
        states,
        [
            ("lena.jpg".to_owned(), ItemState::NeedsReview),
            ("long.mp4".to_owned(), ItemState::Cancelled)
        ]
    );
    harness.get_by_role_and_label(Role::ListItem, "long.mp4, Cancelled");
    harness.get_by_label("Cancelled  1").click();
    harness.run_traced();
    assert!(harness.query_by_label("Review").is_none());
    harness.get_by_role_and_label(Role::ListItem, "long.mp4, Cancelled");
    harness.get_by_label("To review  1").click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Button, "Review");
    assert!(harness.query_by_label("long.mp4, Cancelled").is_none());
    harness.get_by_label("All files  2").click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::ListItem, "long.mp4, Cancelled");
    harness.get_by_role_and_label(Role::Button, "Review");

    let dir = Dir::new("cancel-run");
    let mut harness = started_run(&dir);
    harness
        .get_by_role_and_label(Role::Button, "Cancel All")
        .click();
    harness.step();
    finish_run(&mut harness);
    let states = outcome_states(&harness);
    assert!(
        matches!(states[0].1, ItemState::NeedsReview | ItemState::Cancelled),
        "{states:?}"
    );
    assert_eq!(states[1], ("long.mp4".to_owned(), ItemState::Cancelled));
    assert!(harness.query_by_label("Cancel All").is_none());
    assert!(harness.query_by_label("Cancel This Item").is_none());
    harness.get_by_role_and_label(Role::Button, "New Task");
}

/// Every message of every language, the new screens' included, in the fonts the window uses for
/// it: egui_kittest fails on a character they cannot draw.
#[test]
fn every_message_of_every_language_can_be_drawn() {
    for (language, text) in [
        (Language::En, include_str!("../assets/i18n/en.ftl")),
        (Language::Ko, include_str!("../assets/i18n/ko.ftl")),
        (Language::Ja, include_str!("../assets/i18n/ja.ftl")),
    ] {
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1100.0, 760.0))
            .with_context_setup(move |ctx| ctx.set_fonts(fonts::definitions(language)))
            .build_ui(move |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for line in text.lines() {
                        ui.label(line);
                    }
                });
                support::record(ui.ctx());
            });
        harness.run_traced();
    }
}

/// What Tab moves through, in order, until it comes back to the first widget.
fn tab_order(harness: &mut Harness<'_, AppState>) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    for _ in 0..80 {
        harness.key_press(egui::Key::Tab);
        harness.run_traced();
        let focused = harness
            .query_by(|node| node.is_focused())
            .map(|node| node.accesskit_node().label().unwrap_or_default());
        let Some(label) = focused else { continue };
        if order.first() == Some(&label) {
            break;
        }
        order.push(label);
    }
    order
}

/// Tab goes through the window as it reads: the toolbar, the sidebar, the middle, then the
/// settings panel down to the output folder.
#[test]
fn tab_follows_the_screen_from_top_to_bottom() {
    let mut harness = harness(Language::En, Settings::default());
    harness.run_traced();
    let order = tab_order(&mut harness);
    let at = |label: &str| {
        order
            .iter()
            .position(|l| l == label)
            .unwrap_or_else(|| panic!("{label} is not in {order:?}"))
    };
    assert!(at("New Task") < at("Settings"), "{order:?}");
    assert!(at("Settings") < at("Choose Files…"), "{order:?}");
    assert!(at("Choose Files…") < at("Choose Folder…"), "{order:?}");
    assert!(at("Choose Folder…") < at("Faces"), "{order:?}");
    assert!(at("Faces") < at("Choose…"), "{order:?}");
}

/// The settings are in a dialog, and what is chosen in them is saved and runs with the next run's
/// options.
#[test]
fn settings_are_saved_and_run_with() {
    use cloakframe_app::settings::{Advanced, FaceModel, SettingsFile, VideoCodec};
    let dir = Dir::new("advanced");
    let path = dir.0.join("settings.toml");
    let (file, settings, _) = SettingsFile::load(&path);
    let state = AppState::new(
        Settings {
            language: Some(Language::En),
            ..settings
        },
        Some(file),
        Vec::new(),
    );
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 760.0))
        .with_context_setup(|ctx| ctx.set_fonts(fonts::definitions(Language::En)))
        .build_ui_state(
            |ui, state: &mut AppState| {
                state.ui(ui);
                support::record(ui.ctx());
            },
            state,
        );
    harness.run_traced();
    assert!(harness.query_by_label("Remove audio from videos").is_none());
    harness
        .get_by_role_and_label(Role::Button, "Show example")
        .click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Image, "Anonymization style preview");

    harness
        .get_by_role_and_label(Role::Button, "Settings")
        .click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Detection")
        .click();
    harness.run_traced();
    harness.get_by_label("Fast · YuNet").click();
    harness
        .get_by_role_and_label(Role::Slider, "Sensitivity")
        .set_value_accesskit(5.0);
    harness.run_traced();
    let slider = harness.get_by_role_and_label(Role::Slider, "Sensitivity");
    assert_eq!(slider.value().as_deref(), Some("Highest"));
    harness
        .get_by_label("Look for small faces in tiles")
        .click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Output")
        .click();
    harness.run_traced();
    // The location is kept only with the rest of the metadata.
    assert!(
        harness
            .get_by_label("Also keep location (GPS)")
            .accesskit_node()
            .is_disabled()
    );
    harness
        .get_by_label("Preserve selected EXIF metadata")
        .click();
    harness.run_traced();
    harness.get_by_label("Also keep location (GPS)").click();
    harness.get_by_label("Remove audio from videos").click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::ComboBox, "Video codec")
        .click();
    harness.run_traced();
    harness.get_by_label("HEVC (smaller files)").click();
    harness.run_traced();

    let chosen = Advanced {
        face_model: FaceModel::Fast,
        sensitivity: 5,
        tiles: false,
        keep_metadata: true,
        keep_gps: true,
        remove_audio: true,
        video_codec: VideoCodec::Hevc,
        ..Advanced::default()
    };
    assert_eq!(harness.state().settings.advanced, chosen);
    assert_eq!(RunOptions::of(&harness.state().settings).advanced, chosen);
    let (_, saved, notices) = SettingsFile::load(&path);
    assert!(notices.is_empty(), "{notices:?}");
    assert_eq!(saved.advanced, chosen);

    // With faces off, the face model remains selectable alongside an explanation.
    harness.get_by_role_and_label(Role::Button, "Done").click();
    harness.run_traced();
    assert!(!harness.state().dialog_open);
    harness.get_by_label("Faces").click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Settings")
        .click();
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Detection")
        .click();
    harness.run_traced();
    assert!(
        !harness
            .get_by_label("Accurate · YOLO5Face-n")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label(
        "Faces is currently off on the main screen; this model applies when Faces is enabled.",
    );

    // The dialog also closes from its title line and with Esc.
    harness.get_by_role_and_label(Role::Button, "Close").click();
    harness.run_traced();
    assert!(!harness.state().dialog_open);
    harness
        .get_by_role_and_label(Role::Button, "Settings")
        .click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Dialog, "Settings");
    harness.key_press(egui::Key::Escape);
    harness.run_traced();
    assert!(!harness.state().dialog_open);
}

/// The middle offers files and folders while it is empty; Add… takes over once it is not, and
/// Start stays at the foot of the panel.
#[test]
fn add_comes_with_the_files_and_start_is_at_the_panels_foot() {
    let dir = Dir::new("add");
    let files = [dir.file("a.jpg")];
    let mut harness = harness(Language::En, Settings::default());
    harness.run_traced();
    assert!(harness.query_by_label("Add…").is_none());
    harness.get_by_label("Choose Files…");
    harness.get_by_label("Choose Folder…");

    drop_files(&mut harness, &files);
    harness.get_by_label("Add…");
    assert!(harness.query_by_label("Choose Folder…").is_none());
    let window = harness.ctx.content_rect();
    let start = harness.get_by_role_and_label(Role::Button, "Start").rect();
    assert!(window.bottom() - start.bottom() <= 24.0, "{start:?}");
    assert!(start.width() > 200.0, "{start:?}");
}

/// A sidebar row is pressed on its words as well as beside them.
#[test]
fn the_words_of_a_sidebar_row_press_it() {
    let mut harness = harness(Language::En, Settings::default());
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Label, "Settings")
        .click();
    harness.run_traced();
    harness.get_by_role_and_label(Role::Dialog, "Settings");
}

/// Settles after the list changed. A list left with one file shows it larger, from a thumbnail
/// that the frame after the change asks for.
fn settle_thumbnails(harness: &mut Harness<'_, AppState>) {
    harness.step();
    harness.step();
    let ctx = harness.ctx.clone();
    harness.state_mut().wait_for_thumbnails(&ctx);
    harness.run_traced();
}

fn found_names(harness: &Harness<'_, AppState>) -> Vec<String> {
    let found = harness.state().found.as_ref();
    let mut names: Vec<String> = found.map_or_else(Vec::new, |f| {
        f.files
            .iter()
            .map(|file| {
                file.path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    });
    names.sort();
    names
}

/// One file can leave a list a folder brought it into; a later scan keeps it out until the user
/// adds that file itself.
#[test]
fn one_file_leaves_the_list_and_stays_out() {
    let dir = Dir::new("remove");
    let other = Dir::new("remove-other");
    let a = dir.file("a.jpg");
    dir.file("b.jpg");
    let mut harness = harness(Language::En, Settings::default());
    drop_files(&mut harness, std::slice::from_ref(&dir.0));
    assert_eq!(found_names(&harness), ["a.jpg", "b.jpg"]);

    harness
        .get_by_role_and_label(Role::Button, "Remove a.jpg")
        .click();
    settle_thumbnails(&mut harness);
    assert_eq!(found_names(&harness), ["b.jpg"]);

    drop_files(&mut harness, &[other.file("c.jpg")]);
    assert_eq!(found_names(&harness), ["b.jpg", "c.jpg"]);

    drop_files(&mut harness, &[a]);
    assert_eq!(found_names(&harness), ["a.jpg", "b.jpg", "c.jpg"]);

    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        harness
            .get_by_role_and_label(Role::Button, &format!("Remove {name}"))
            .click();
        settle_thumbnails(&mut harness);
    }
    assert!(harness.state().found.is_none());
    assert!(harness.state().inputs.is_empty());
    harness.get_by_label("Choose Folder…");
}

/// A file added by itself stays out as well, though a folder in the list would find it again.
#[test]
fn a_file_added_by_itself_stays_out_too() {
    let dir = Dir::new("remove-itself");
    let other = Dir::new("remove-itself-other");
    let a = dir.file("a.jpg");
    dir.file("b.jpg");
    let mut harness = harness(Language::En, Settings::default());
    drop_files(&mut harness, &[dir.0.clone(), a.clone()]);
    assert_eq!(found_names(&harness), ["a.jpg", "b.jpg"]);

    harness
        .get_by_role_and_label(Role::Button, "Remove a.jpg")
        .click();
    settle_thumbnails(&mut harness);
    assert_eq!(found_names(&harness), ["b.jpg"]);

    drop_files(&mut harness, &[other.file("c.jpg")]);
    assert_eq!(found_names(&harness), ["b.jpg", "c.jpg"]);

    drop_files(&mut harness, &[a]);
    assert_eq!(found_names(&harness), ["a.jpg", "b.jpg", "c.jpg"]);
}

/// The scan already running was asked for the file before it left.
#[test]
fn a_running_scan_does_not_bring_back_a_file_that_left() {
    let dir = Dir::new("remove-running");
    let other = Dir::new("remove-running-other");
    let a = dir.file("a.jpg");
    let b = dir.file("b.jpg");
    let mut harness = harness(Language::En, Settings::default());
    drop_files(&mut harness, &[a.clone(), b]);

    start_drop(&mut harness, &[other.file("c.jpg")]);
    harness.state_mut().remove_input(&a);
    harness.state_mut().wait_for_scan();
    assert_eq!(found_names(&harness), ["b.jpg", "c.jpg"]);
}

#[test]
fn undo_after_scan_completion_includes_new_inputs() {
    let dir = Dir::new("undo-running");
    let a = dir.file("a.jpg");
    let mut h = harness(Language::En, Settings::default());
    drop_files(&mut h, &[a.clone(), dir.file("b.jpg")]);
    start_drop(&mut h, &[dir.file("c.jpg")]);
    h.state_mut().remove_input(&a);
    h.state_mut().wait_for_scan();
    assert_eq!(found_names(&h), ["b.jpg", "c.jpg"]);
    let ctx = h.ctx.clone();
    h.state_mut().undo_remove_inputs(&ctx);
    h.state_mut().wait_for_scan();
    assert_eq!(found_names(&h), ["a.jpg", "b.jpg", "c.jpg"]);
}

/// The last file shown can leave while a scan runs, and what that scan finds still counts.
#[test]
fn taking_out_the_last_file_shown_keeps_the_running_scan() {
    let dir = Dir::new("remove-last");
    let a = dir.file("a.jpg");
    let b = dir.file("b.jpg");
    let mut harness = harness(Language::En, Settings::default());
    drop_files(&mut harness, std::slice::from_ref(&a));

    start_drop(&mut harness, std::slice::from_ref(&b));
    harness.state_mut().remove_input(&a);
    harness.state_mut().wait_for_scan();
    assert_eq!(found_names(&harness), ["b.jpg"]);
    assert_eq!(harness.state().inputs, [b]);
}

/// A folder left in the list could not be added again, as adding it would change nothing.
#[test]
fn a_scan_that_finds_only_what_left_starts_the_list_over() {
    let dir = Dir::new("remove-over");
    let empty = Dir::new("remove-over-empty");
    let a = dir.file("a.jpg");
    let mut harness = harness(Language::En, Settings::default());
    drop_files(&mut harness, std::slice::from_ref(&dir.0));

    start_drop(&mut harness, std::slice::from_ref(&empty.0));
    harness.state_mut().remove_input(&a);
    harness.state_mut().wait_for_scan();
    assert!(harness.state().found.is_none());
    assert!(harness.state().inputs.is_empty());

    drop_files(&mut harness, std::slice::from_ref(&dir.0));
    assert_eq!(found_names(&harness), ["a.jpg"]);
}

/// With nothing to process the result is still what says which files were passed over.
#[test]
fn a_scan_that_finds_nothing_keeps_its_result() {
    let dir = Dir::new("nothing");
    let mut harness = harness(Language::En, Settings::default());
    drop_files(&mut harness, &[dir.file("notes.txt")]);
    assert_eq!(harness.state().found.as_ref().unwrap().skipped["txt"], 1);
    assert_eq!(harness.state().inputs.len(), 1);
}

/// Moving the mosaic strength slider higher makes the mosaic stronger (fewer, larger cells).
#[test]
fn mosaic_strength_slider_increases_strength_to_the_right() {
    use cloakframe_core::mask::MosaicStrength;
    let settings = Settings {
        method: Method::Mosaic,
        mosaic_strength: MosaicStrength::default().cells(),
        ..Settings::default()
    };
    let mut harness = harness(Language::En, settings);
    harness.run_traced();
    // Default 8 cells maps to UI level 5 (mid-point of 1..=9).
    let slider = harness.get_by_role_and_label(Role::Slider, "Strength");
    assert_eq!(slider.accesskit_node().numeric_value(), Some(5.0));

    // Setting UI strength to 9 (max) produces 4 cells (strongest mosaic).
    slider.set_value_accesskit(9.0);
    harness.run_traced();
    assert_eq!(
        harness.state().settings.mosaic_strength,
        MosaicStrength::MIN
    );

    // Setting UI strength to 1 (min) produces 12 cells (finest mosaic).
    harness
        .get_by_role_and_label(Role::Slider, "Strength")
        .set_value_accesskit(1.0);
    harness.run_traced();
    assert_eq!(
        harness.state().settings.mosaic_strength,
        MosaicStrength::MAX
    );
}

#[test]
fn last_settings_controls_stay_above_the_footer_at_minimum_size() {
    for language in Language::ALL {
        let mut h = harness(language, Settings::default());
        h.set_size(egui::vec2(860., 580.));
        h.state_mut().command(Command::Settings);
        h.run_traced();
        let tr = Translator::new(language);
        for (role, key) in [
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            (Role::CheckBox, "menu-check-updates-on-start"),
            #[cfg(not(any(target_os = "windows", target_os = "linux")))]
            (Role::CheckBox, "gpu"),
            (Role::ComboBox, "video-codec"),
        ] {
            if role == Role::ComboBox {
                h.get_by_role_and_label(Role::Button, &tr.get("settings-tab-output"))
                    .click();
                h.run_traced();
            }
            let last = h.get_by_role_and_label(role, &tr.get(key)).rect();
            let done = h
                .get_by_role_and_label(Role::Button, &tr.get("done"))
                .rect();
            assert!(
                last.bottom() <= done.top() - 14.,
                "{language:?} {key}: {last:?}, Done {done:?}"
            );
        }
    }
}

/// The settings dialog shrinks to fit a narrow window and keeps Tab flowing tabs -> Done.
#[test]
fn settings_dialog_fits_narrow_window_and_tabs_top_to_bottom() {
    let mut harness = harness(Language::En, Settings::default());
    harness.set_size(egui::vec2(640.0, 580.0));
    harness.run_traced();
    harness
        .get_by_role_and_label(Role::Button, "Settings")
        .click();
    harness.run_traced();
    let window = harness.ctx.content_rect();
    let general = harness
        .get_by_role_and_label(Role::Button, "General")
        .rect();
    assert!(
        general.left() >= window.left() - 0.5,
        "General tab {general:?} clips outside window {window:?}"
    );
    let close = harness.get_by_role_and_label(Role::Button, "Close").rect();
    assert!(
        close.right() <= window.right() + 0.5,
        "Close button {close:?} clips outside window {window:?}"
    );
    let done = harness.get_by_role_and_label(Role::Button, "Done").rect();
    assert!(
        done.right() <= window.right() + 0.5,
        "Done button {done:?} clips outside window {window:?}"
    );
    let order = tab_order(&mut harness);
    let at = |label: &str| {
        order
            .iter()
            .position(|l| l == label)
            .unwrap_or_else(|| panic!("{label} is not in {order:?}"))
    };
    assert!(at("General") < at("Done"), "{order:?}");
    assert!(at("Detection") < at("Done"), "{order:?}");
}

/// Dragging a corner handle of a selected added area resizes it in one undoable step.
#[test]
fn dragging_a_handle_resizes_an_added_area() {
    let dir = Dir::new("resize-handle");
    let input = dir.0.join("in");
    std::fs::create_dir_all(&input).unwrap();
    let assets = required_env("CLOAKFRAME_TEST_ASSETS");
    std::fs::copy(assets.join("lena.jpg"), input.join("a.jpg")).unwrap();
    let output = dir.0.join("out");
    let settings = Settings {
        output: Some(output),
        method: Method::Fill,
        ..Settings::default()
    };
    let mut harness = harness(Language::En, settings);
    harness.state_mut().tools = Tools {
        ort_library: Some(required_env("CLOAKFRAME_ORT_LIBRARY")),
        ..Tools::default()
    };
    harness.state_mut().set_folders(Folders {
        data: Some(dir.0.join("data")),
        models: Some(assets),
        app_models: false,
    });
    drop_files(&mut harness, std::slice::from_ref(&input));
    harness.get_by_role_and_label(Role::Button, "Start").click();
    harness.step();
    finish_run(&mut harness);
    harness
        .get_by_role_and_label(Role::Button, "Start Review")
        .click();
    harness.step();
    let ctx = harness.ctx.clone();
    assert!(harness.state().review.as_ref().unwrap().in_editor());
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    harness.run_traced();
    harness
        .state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    harness.run_traced();

    let view = harness
        .state()
        .review
        .as_ref()
        .unwrap()
        .editor
        .as_ref()
        .unwrap()
        .view
        .unwrap();
    let canvas = harness.get_by_label("Photo editor").rect();
    let origin = canvas.center() - view.center.to_vec2() * view.scale;
    let on_screen = |x: f32, y: f32| origin + egui::vec2(x, y) * view.scale;

    // Draw an added box at (20, 20, 60, 50).
    let added = Rect::new(20.0, 20.0, 60.0, 50.0).unwrap();
    harness.hover_at(on_screen(added.x(), added.y()));
    harness.step();
    harness.drag_at(on_screen(added.x(), added.y()));
    harness.step();
    harness.hover_at(on_screen(added.right(), added.bottom()));
    harness.step();
    harness.drop_at(on_screen(added.right(), added.bottom()));
    harness.step();

    let item = ItemId(0);
    let before = harness.state().review.as_ref().unwrap().review.drafts[&item]
        .doc
        .edits
        .added[0];

    // Drag its bottom-right corner handle outward by (+40, +30) photo pixels.
    let br = on_screen(before.right(), before.bottom());
    let target = on_screen(before.right() + 40.0, before.bottom() + 30.0);
    harness.hover_at(br);
    harness.step();
    harness.drag_at(br);
    harness.step();
    harness.hover_at(target);
    harness.step();
    harness.drop_at(target);
    harness.step();

    let after = harness.state().review.as_ref().unwrap().review.drafts[&item]
        .doc
        .edits
        .added[0];
    assert!(
        (after.width() - (before.width() + 40.0)).abs() < 3.0
            && (after.height() - (before.height() + 30.0)).abs() < 3.0,
        "before={before:?} after={after:?}"
    );
    // Undoing restores the original size in one step.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.step();
    let undone = harness.state().review.as_ref().unwrap().review.drafts[&item]
        .doc
        .edits
        .added[0];
    assert_eq!(undone, before);
}

#[test]
fn inspector_focus_still_handles_undo_redo_and_pan_tool() {
    let dir = Dir::new("inspector-shortcuts");
    let mut h = photo_review(&dir, Vec::new());
    let excluded = |h: &Harness<'_, AppState>| {
        h.state().review.as_ref().unwrap().review.drafts[&ItemId(0)].is_excluded(0)
    };
    assert!(!excluded(&h));
    // Toggle the detection in the inspector and move keyboard focus to the inspector via F6.
    h.get_by_role_and_label(Role::CheckBox, "Face, 90%").click();
    h.run_traced();
    assert!(excluded(&h));
    h.key_press(egui::Key::F6);
    h.run_traced();
    assert!(!h.get_by_label("Photo editor").is_focused());

    // Undo and Redo must work while focus is in the inspector.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_traced();
    assert!(
        !excluded(&h),
        "Cmd+Z should undo even when inspector has focus"
    );
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    );
    h.run_traced();
    assert!(
        excluded(&h),
        "Cmd+Shift+Z should redo even when inspector has focus"
    );

    // Pan tool and live mask toggles in the toolbar work cleanly.
    h.get_by_role_and_label(Role::Button, "Pan view (H)")
        .click();
    h.run_traced();
    assert_eq!(
        h.state()
            .review
            .as_ref()
            .unwrap()
            .editor
            .as_ref()
            .unwrap()
            .tool,
        CanvasTool::Pan
    );
    h.get_by_role_and_label(Role::Button, "Show mask while editing")
        .click();
    h.run_traced();
    assert!(
        h.state()
            .review
            .as_ref()
            .unwrap()
            .editor
            .as_ref()
            .unwrap()
            .live_mask
    );
}

#[test]
fn navigation_keeps_new_task_active_when_review_drawer_opens() {
    let mut h = harness(Language::En, Settings::default());
    h.run_traced();
    assert_eq!(
        h.get_by_role_and_label(Role::Button, "New Task")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
    h.get_by_role_and_label(Role::Button, "Reviews").click();
    h.run_traced();
    assert_eq!(
        h.get_by_role_and_label(Role::Button, "New Task")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True),
        "opening the reviews drawer should not deactivate New Task"
    );
    assert_eq!(
        h.get_by_role_and_label(Role::Button, "Reviews")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
}

#[test]
fn removing_inputs_can_be_undone_and_restores_the_list() {
    let dir = Dir::new("undo-remove");
    let a = dir.file("a.jpg");
    let b = dir.file("b.jpg");
    let mut h = harness(Language::En, Settings::default());
    drop_files(&mut h, &[a.clone(), b.clone()]);
    assert_eq!(h.state().found.as_ref().unwrap().files.len(), 2);

    h.get_by_role_and_label(Role::Button, "Remove All").click();
    h.run_traced();
    assert!(h.state().found.is_none());
    h.get_by_label("Removed 2 files from the list.");
    h.get_by_role_and_label(Role::Button, "Undo").click();
    h.step();
    h.step();
    let ctx = h.ctx.clone();
    h.state_mut().wait_for_thumbnails(&ctx);
    h.run_traced();
    assert_eq!(h.state().found.as_ref().unwrap().files.len(), 2);
}

#[test]
fn input_preview_supports_zoom_and_removing_current_file() {
    let dir = Dir::new("preview-zoom-remove");
    let a = dir.0.join("a.png");
    let b = dir.0.join("b.png");
    image::RgbImage::new(240, 160).save(&a).unwrap();
    image::RgbImage::new(240, 160).save(&b).unwrap();
    let mut h = harness(Language::En, Settings::default());
    drop_files(&mut h, &[a, b]);
    h.get_by_role_and_label(Role::ListItem, "Photo a.png")
        .click();
    h.step();
    let ctx = h.ctx.clone();
    h.state_mut().wait_for_thumbnails(&ctx);
    h.run_traced();

    let before = h.get_by_role_and_label(Role::Image, "a.png").rect();
    assert!(h.query_by_role_and_label(Role::Button, "Fit").is_none());
    h.get_by_role_and_label(Role::Button, "Zoom in").click();
    h.run_traced();
    let zoomed = h.get_by_role_and_label(Role::Image, "a.png").rect();
    assert!(
        zoomed.height() >= before.height(),
        "{before:?} vs {zoomed:?}"
    );
    h.get_by_role_and_label(Role::Button, "Fit").click();
    h.run_traced();
    assert!(h.query_by_role_and_label(Role::Button, "Fit").is_none());
    let reset = h.get_by_role_and_label(Role::Image, "a.png").rect();
    assert!(
        (reset.width() - before.width()).abs() < 1.0,
        "{before:?} vs {reset:?}"
    );

    h.get_by_role_and_label(Role::Button, "Remove").click();
    h.step();
    h.state_mut().wait_for_thumbnails(&ctx);
    h.run_traced();
    assert_eq!(h.state().found.as_ref().unwrap().files.len(), 1);
    h.get_by_role_and_label(Role::Image, "b.png");
}

#[test]
fn face_model_can_be_changed_even_when_faces_is_off() {
    use cloakframe_app::settings::FaceModel;
    let mut h = harness(
        Language::En,
        Settings {
            faces: false,
            plates: true,
            ..Settings::default()
        },
    );
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "Settings").click();
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "Detection").click();
    h.run_traced();
    h.get_by_role_and_label(Role::RadioButton, "Fast · YuNet")
        .click();
    h.run_traced();
    assert_eq!(h.state().settings.advanced.face_model, FaceModel::Fast);
}

#[test]
fn privacy_pill_opens_policy_summary_and_jumps_to_output_settings() {
    let mut h = harness(Language::En, Settings::default());
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "On-device processing")
        .click();
    h.run_traced();
    h.get_by_label("Photo metadata will be removed");
    h.get_by_label("Video audio will be kept");
    h.get_by_role_and_label(Role::Button, "Output settings…")
        .click();
    h.run_traced();
    h.get_by_role_and_label(Role::Dialog, "Settings");
    h.get_by_role_and_label(Role::CheckBox, "Remove audio from videos");
}

#[test]
fn fill_color_and_blur_strength_controls_update_settings() {
    use cloakframe_app::settings::{FillColor, Method};
    let mut h = harness(Language::En, Settings::default());
    h.run_traced();
    assert_eq!(h.state().settings.method, Method::Fill);
    assert_eq!(h.state().settings.fill_color, FillColor::Black);

    h.get_by_role_and_label(Role::RadioButton, "White").click();
    h.run_traced();
    assert_eq!(h.state().settings.fill_color, FillColor::White);

    h.get_by_role_and_label(Role::RadioButton, "Blur").click();
    h.run_traced();
    assert_eq!(h.state().settings.method, Method::Blur);
    assert_eq!(h.state().settings.blur_strength, 5);
    let slider = h.get_by_role_and_label(Role::Slider, "Strength");
    slider.focus();
    h.key_press(egui::Key::ArrowRight);
    h.run_traced();
    assert_eq!(h.state().settings.blur_strength, 6);
}

#[test]
fn review_mask_style_updates_live_and_saves_with_new_style() {
    use cloakframe_app::run::processor;
    use cloakframe_app::settings::{FillColor, Method};
    use cloakframe_engine::identity::content_digest;
    use cloakframe_engine::run::ItemProcessor;

    let dir = Dir::new("review-live-style");
    let photo = dir.0.join("face.png");
    let out_dir = dir.0.join("out");
    std::fs::create_dir_all(&out_dir).unwrap();
    image::RgbImage::from_pixel(64, 48, image::Rgb([30, 80, 140]))
        .save(&photo)
        .unwrap();
    let bytes = std::fs::read(&photo).unwrap();
    let folders = Folders {
        data: Some(dir.0.join("data")),
        models: None,
        app_models: false,
    };
    let settings = Settings::default();
    let options = RunOptions::of(&settings);
    let id = SessionId::generate();
    let proc = processor(
        &options,
        &Tools::default(),
        folders.sessions().unwrap().records_dir(&id),
    )
    .unwrap();
    let fp = proc.fingerprint(&photo);
    let face = Detection::new(
        ModelId::Yolo5FaceN,
        0.95,
        Rect::new(16.0, 12.0, 24.0, 24.0).unwrap(),
        None,
        None,
    )
    .unwrap();
    let key = ReviewKey {
        input: content_digest(&bytes),
        models: fp.models,
        settings: fp.settings,
        timeline: Digest([0; 32]),
    };
    let item = SessionItem {
        item: ItemId(0),
        destination: PathBuf::from("face.png"),
        conflict: None,
        suggestion: None,
        source: SourceStamp::of(&photo).unwrap(),
        input: photo.clone(),
        revision: ReviewRevision::first(key),
        media: StoredMedia::Photo {
            detections: vec![face],
            edits: Default::default(),
        },
        evidence: Vec::new(),
    };
    folders
        .sessions()
        .unwrap()
        .save(
            &id,
            &Session {
                version: FORMAT_VERSION,
                options: Some(serde_json::to_value(&options).unwrap()),
                output: out_dir.clone(),
                items: vec![item],
            },
        )
        .unwrap();

    let mut h = harness(Language::En, settings);
    let ctx = h.ctx.clone();
    let review = cloakframe_app::review::Review::open(
        id,
        &folders,
        &Tools::default(),
        &h.state().settings,
        &ctx,
    )
    .unwrap();
    let mut screen = cloakframe_app::editor::ReviewScreen::new(review);
    screen.open_item(ItemId(0), &ctx);
    screen.wait_for_picture(&ctx);
    h.state_mut().review = Some(screen);
    h.run_traced();

    // Expand Mask style and switch Fill color to White during review.
    h.get_by_role_and_label(Role::Button, "Mask style").click();
    h.run_traced();
    h.get_by_role_and_label(Role::RadioButton, "White").click();
    h.step();
    h.state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_picture(&ctx);
    h.run_traced();

    let screen = h.state().review.as_ref().unwrap();
    assert_eq!(screen.review.options.method, Method::Fill);
    assert_eq!(screen.review.options.fill_color, FillColor::White);
    assert!(
        screen.editor.as_ref().unwrap().live_mask,
        "changing mask style should enable live mask preview"
    );

    // Wait past the anti-double-click approval delay, then approve and verify white fill was saved.
    h.ctx.input_mut(|i| i.time += 1.0);
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "Approve and Save")
        .click();
    h.step();
    h.state_mut().review.as_mut().unwrap().review.wait();
    h.run_traced();

    let saved = image::open(out_dir.join("face.png")).unwrap().into_rgb8();
    assert_eq!(*saved.get_pixel(24, 20), image::Rgb([255, 255, 255]));
    assert_eq!(*saved.get_pixel(0, 0), image::Rgb([30, 80, 140]));
}

#[test]
fn dragging_an_auto_detected_box_converts_and_moves_with_single_undo() {
    let dir = Dir::new("drag-auto-detection");
    let mut h = photo_review(&dir, Vec::new());
    let canvas_rect = h.get_by_label("Photo editor").rect();
    let view = h
        .state()
        .review
        .as_ref()
        .unwrap()
        .editor
        .as_ref()
        .unwrap()
        .view
        .unwrap();
    let on_screen =
        |x: f32, y: f32| canvas_rect.center() + (egui::pos2(x, y) - view.center) * view.scale;

    // Face detection is at (12, 12, 20, 20); drag its center by (+10, +6) photo pixels.
    let from = on_screen(22.0, 22.0);
    let to = on_screen(32.0, 28.0);
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    h.step();

    let draft = &h.state().review.as_ref().unwrap().review.drafts[&ItemId(0)];
    assert!(
        draft.is_excluded(0),
        "dragging an auto-detected box should exclude the original detection"
    );
    assert_eq!(draft.doc.edits.added.len(), 1);
    let moved = draft.doc.edits.added[0];
    assert!(
        (moved.x() - 22.0).abs() < 3.0 && (moved.y() - 18.0).abs() < 3.0,
        "moved={moved:?}"
    );

    // One Cmd+Z restores both the auto-detection and removes the manual copy.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.step();
    let draft = &h.state().review.as_ref().unwrap().review.drafts[&ItemId(0)];
    assert!(!draft.is_excluded(0), "single undo restores auto-detection");
    assert!(
        draft.doc.edits.added.is_empty(),
        "single undo clears added box"
    );
}

/// `count` photos waiting for review, each with one detected face, bound to `options` so that
/// they can be approved. The first is open in the editor.
fn approvable_review(dir: &Dir, count: u64, options: &RunOptions) -> Harness<'static, AppState> {
    let folders = Folders {
        data: Some(dir.0.join("data")),
        models: None,
        app_models: false,
    };
    let output = dir.0.join("out");
    std::fs::create_dir_all(&output).unwrap();
    let store = folders.sessions().unwrap();
    let id = SessionId::generate();
    let processor = processor(options, &Tools::default(), store.records_dir(&id)).unwrap();
    let items = (0..count)
        .map(|i| {
            let photo = dir.0.join(format!("{i}.png"));
            image::RgbImage::from_pixel(64, 48, image::Rgb([30, 80, 140]))
                .save(&photo)
                .unwrap();
            let face = Detection::new(
                ModelId::Yolo5FaceN,
                0.9,
                Rect::new(12.0, 12.0, 20.0, 20.0).unwrap(),
                None,
                None,
            )
            .unwrap();
            let fingerprint = processor.fingerprint(&photo);
            let key = ReviewKey {
                input: content_digest(&std::fs::read(&photo).unwrap()),
                models: fingerprint.models,
                settings: fingerprint.settings,
                timeline: Digest([0; 32]),
            };
            SessionItem {
                revision: ReviewRevision::first(key),
                ..session_item(
                    i,
                    photo,
                    StoredMedia::Photo {
                        detections: vec![face],
                        edits: Default::default(),
                    },
                    Vec::new(),
                )
            }
        })
        .collect();
    let session = Session {
        version: FORMAT_VERSION,
        options: Some(serde_json::to_value(options).unwrap()),
        output,
        items,
    };
    store.save(&id, &session).unwrap();
    let mut h = harness(Language::En, Settings::default());
    let ctx = h.ctx.clone();
    let review = cloakframe_app::review::Review::open(
        id,
        &folders,
        &Tools::default(),
        &h.state().settings,
        &ctx,
    )
    .unwrap();
    let mut screen = cloakframe_app::editor::ReviewScreen::new(review);
    screen.open_item(ItemId(0), &ctx);
    screen.wait_for_picture(&ctx);
    h.state_mut().review = Some(screen);
    h.step();
    h
}

/// Holds a key while each item that opens stays on screen past the approval delay.
fn hold(h: &mut Harness<'_, AppState>, modifiers: egui::Modifiers, key: egui::Key) {
    let ctx = h.ctx.clone();
    for _ in 0..4 {
        h.ctx.input_mut(|i| i.time += 1.0);
        h.event(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        h.step();
        h.state_mut()
            .review
            .as_mut()
            .unwrap()
            .wait_for_picture(&ctx);
        h.step();
    }
}

#[test]
fn holding_command_enter_approves_only_the_item_on_screen() {
    let dir = Dir::new("hold-approve");
    let mut h = approvable_review(&dir, 3, &RunOptions::of(&Settings::default()));
    hold(&mut h, egui::Modifiers::COMMAND, egui::Key::Enter);
    let screen = h.state_mut().review.as_mut().unwrap();
    screen.review.wait();
    assert_eq!(screen.editor.as_ref().unwrap().item, ItemId(1));
    let saved: Vec<_> = std::fs::read_dir(dir.0.join("out"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(saved, ["0.png"]);

    // A new press approves the next one.
    h.key_up_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    h.step();
    let screen = h.state_mut().review.as_mut().unwrap();
    screen.review.wait();
    assert!(dir.0.join("out/1.png").exists());
    assert!(!dir.0.join("out/2.png").exists());
}

#[test]
fn holding_a_page_key_moves_one_item() {
    let dir = Dir::new("hold-page");
    let mut h = approvable_review(&dir, 5, &RunOptions::of(&Settings::default()));
    let item = |h: &Harness<'_, AppState>| {
        let screen = h.state().review.as_ref().unwrap();
        screen.editor.as_ref().unwrap().item
    };
    hold(&mut h, egui::Modifiers::NONE, egui::Key::PageDown);
    assert_eq!(item(&h), ItemId(1));
    hold(&mut h, egui::Modifiers::NONE, egui::Key::PageUp);
    assert_eq!(item(&h), ItemId(0));
}

#[test]
fn choosing_the_same_mask_image_again_reads_its_new_content() {
    let dir = Dir::new("same-mask-image");
    let mask = dir.0.join("mask.png");
    let paint = |color| {
        image::RgbImage::from_pixel(8, 8, image::Rgb(color))
            .save(&mask)
            .unwrap();
    };
    paint([255, 0, 0]);
    let options = RunOptions {
        method: Method::Image,
        custom_image: Some(mask.clone()),
        ..RunOptions::of(&Settings::default())
    };
    let mut h = approvable_review(&dir, 1, &options);
    paint([0, 0, 255]);
    let review = &mut h.state_mut().review.as_mut().unwrap().review;
    assert!(review.update_style(options).unwrap());
    review.decide(ItemId(0), cloakframe_engine::review::Action::Approve, None);
    review.wait();
    let saved = image::open(dir.0.join("out/0.png")).unwrap().into_rgb8();
    assert_eq!(*saved.get_pixel(22, 22), image::Rgb([0, 0, 255]));
}

fn settle_queue(h: &mut Harness<'_, AppState>) {
    let ctx = h.ctx.clone();
    h.step();
    h.state_mut()
        .review
        .as_mut()
        .unwrap()
        .wait_for_thumbnails(&ctx);
    h.state_mut().wait_for_thumbnails(&ctx);
    h.run_traced();
}

#[test]
fn review_counts_and_output_fit_beside_the_drawer_at_minimum_width() {
    let dir = Dir::new("queue-header");
    let mut h = approvable_review(&dir, 5, &RunOptions::of(&Settings::default()));
    h.state_mut().review.as_mut().unwrap().editor = None;
    h.set_size(egui::vec2(860., 580.));
    settle_queue(&mut h);
    h.get_by_role_and_label(Role::Button, &h.state().tr().get("review-library"))
        .click();
    h.run_traced();
    for language in Language::ALL {
        h.state_mut().command(Command::Language(Some(language)));
        h.run_traced();
        let tr = h.state().tr();
        let sidebar = h
            .get_by_role_and_label(Role::Button, &tr.get("hide-reviews"))
            .rect();
        let mut previous = sidebar.right();
        for key in ["review-discard", "review-approve-ready", "review-continue"] {
            let rect = h.get_by_role_and_label(Role::Button, &tr.get(key)).rect();
            assert!(rect.left() > previous && h.ctx.content_rect().contains_rect(rect));
            previous = rect.right();
        }
        let heading = tr.with("review-left", &[("count", 5.into())]);
        let mut found = 0;
        for shape in &h.output().shapes {
            if let egui::Shape::Text(t) = &shape.shape
                && (t.galley.text() == heading || t.galley.text().ends_with("  out"))
            {
                assert!(!t.galley.elided, "{language:?} clipped {}", t.galley.text());
                found += 1;
            }
        }
        assert_eq!(found, 2, "{language:?}");
    }
}

#[test]
fn review_renaming_a_plain_export_requires_confirmation_again() {
    let dir = Dir::new("rename-plain");
    let mut h = approvable_review(&dir, 1, &RunOptions::of(&Settings::default()));
    let original = dir.file("out/0.png");
    let copy = dir.0.join("out/0 (2).png");
    h.set_size(egui::vec2(860., 580.));
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "More").click();
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "Export Without Anonymization…")
        .click();
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "Export Without Anonymization")
        .click();
    h.run_traced();
    let rename = "Save as 0 (2).png";
    h.get_by_role_and_label(Role::Button, rename).click();
    h.step();
    assert!(
        h.state().review.as_ref().unwrap().confirm.is_some(),
        "renaming must not silently reuse an earlier unmasked export"
    );
    h.run_traced();
    h.get_by_role_and_label(Role::Dialog, "Export without anonymization?");
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_traced();
    assert!(!copy.exists());
    h.get_by_role_and_label(Role::Button, rename).click();
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "Export Without Anonymization")
        .click();
    h.step();
    h.state_mut().wait_for_review();
    settle_queue(&mut h);
    assert_eq!(std::fs::read(original).unwrap(), b"x");
    assert_eq!(
        image::open(copy).unwrap().into_rgb8().get_pixel(22, 22).0,
        [30, 80, 140]
    );
    h.get_by_label("0 (2).png, Saved without masking");
}

#[test]
fn review_renaming_an_export_with_warnings_keeps_the_warning() {
    use cloakframe_app::draft::Draft;
    use cloakframe_engine::review::Action;

    let dir = Dir::new("rename-warning");
    let mut h = approvable_review(&dir, 1, &RunOptions::of(&Settings::default()));
    let existing = dir.file("out/0.png");
    let review = &mut h.state_mut().review.as_mut().unwrap().review;
    let item = &mut review.session.items[0];
    item.evidence
        .push(CoverageEvidence::unresolved(Problem::CappedCandidates {
            model: ModelId::Yolo5FaceN,
            frame: None,
            kept: 100,
            found: 259,
        }));
    review.order[0] = item.clone();
    review.drafts.insert(item.item, Draft::new(item));
    review.decide(ItemId(0), Action::ExportWithWarnings, None);
    h.set_size(egui::vec2(860., 580.));
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "Save as 0 (2).png")
        .click();
    h.run_traced();
    h.get_by_role_and_label(Role::Dialog, "Save with unresolved problems?");
    h.get_by_label_contains("One problem is not resolved");
    assert!(!dir.0.join("out/0 (2).png").exists());
    h.get_by_role_and_label(Role::Button, "Save with Warnings")
        .click();
    h.step();
    h.state_mut().wait_for_review();
    settle_queue(&mut h);
    assert_eq!(std::fs::read(existing).unwrap(), b"x");
    h.get_by_role_and_label(Role::Button, "0 (2).png, Saved with warnings")
        .click();
    settle_queue(&mut h);
    h.get_by_label("Saved with warnings");
    h.get_by_role_and_label(Role::Image, "Saved copy");
}

#[test]
fn review_reopening_a_name_conflict_waits_until_the_photo_has_been_shown() {
    use cloakframe_engine::review::Action;
    let dir = Dir::new("guard-rename");
    let mut h = approvable_review(&dir, 1, &RunOptions::of(&Settings::default()));
    dir.file("out/0.png");
    let ctx = h.ctx.clone();
    let screen = h.state_mut().review.as_mut().unwrap();
    screen.review.decide(ItemId(0), Action::Approve, None);
    screen.open_item(ItemId(0), &ctx);
    screen.wait_for_picture(&ctx);
    h.step();
    for label in ["Approve and Save", "Save as 0 (2).png"] {
        assert!(
            h.get_by_role_and_label(Role::Button, label)
                .accesskit_node()
                .is_disabled(),
            "{label}"
        );
    }
    h.ctx.input_mut(|i| i.time += 1.);
    h.step();
    assert!(
        !h.get_by_role_and_label(Role::Button, "Save as 0 (2).png")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn review_ready_filter_and_bulk_approval_skip_conflicts_and_retries() {
    use cloakframe_app::review::Status;
    use cloakframe_engine::output_plan::Conflict;
    use cloakframe_engine::review::{Action, Rejection};

    let dir = Dir::new("bulk-ready");
    let mut h = approvable_review(&dir, 5, &RunOptions::of(&Settings::default()));
    dir.file("out/0.png");
    let screen = h.state_mut().review.as_mut().unwrap();
    screen.editor = None;
    let review = &mut screen.review;
    review.decide(ItemId(0), Action::Approve, None);
    assert!(matches!(
        review.status(ItemId(0)),
        Status::Refused(Rejection::NameTaken { .. })
    ));
    review.order[1].conflict = Some(Conflict::Duplicate);
    review.session.items[1].conflict = Some(Conflict::Duplicate);
    review.status.insert(ItemId(2), Status::Cancelled);
    settle_queue(&mut h);
    h.get_by_label("With problems  3");
    h.get_by_label("Ready  2").click();
    h.run_traced();
    assert!(h.query_by_label_contains("0.png").is_none());
    assert!(h.query_by_label_contains("1.png").is_none());
    assert!(h.query_by_label_contains("2.png").is_none());
    h.get_by_role_and_label(Role::Button, "Approve Ready")
        .click();
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "Approve and Save All")
        .click();
    h.step();
    h.state_mut().wait_for_review();
    settle_queue(&mut h);
    assert!(dir.0.join("out/3.png").is_file() && dir.0.join("out/4.png").is_file());
    assert!(!dir.0.join("out/1.png").exists() && !dir.0.join("out/2.png").exists());
    assert_eq!(
        h.state()
            .review
            .as_ref()
            .unwrap()
            .review
            .session
            .items
            .len(),
        3
    );
}

#[test]
fn review_reserves_a_destination_until_the_render_finishes() {
    use cloakframe_app::review::Status;
    use cloakframe_engine::review::{Action, Rejection};

    let dir = Dir::new("reserved-output");
    let mut h = approvable_review(&dir, 2, &RunOptions::of(&Settings::default()));
    let review = &mut h.state_mut().review.as_mut().unwrap().review;
    // The first render has accepted a rename but has not published its file yet.
    review.session.items[0].destination = "1.png".into();
    review.status.insert(ItemId(0), Status::Rendering);
    review.decide(ItemId(1), Action::Approve, None);
    assert_eq!(
        review.status(ItemId(1)),
        &Status::Refused(Rejection::NameTaken {
            suggestion: "1 (2).png".into()
        })
    );
    review.status.insert(ItemId(0), Status::Cancelled);
    review.decide(ItemId(1), Action::Approve, None);
    review.wait();
    assert!(dir.0.join("out/1.png").is_file());
}

#[test]
fn review_saved_tile_shows_the_actual_copy_even_when_the_source_is_gone() {
    use cloakframe_engine::review::Action;
    let dir = Dir::new("saved-copy");
    let mut h = approvable_review(&dir, 1, &RunOptions::of(&Settings::default()));
    let screen = h.state_mut().review.as_mut().unwrap();
    screen.editor = None;
    screen
        .review
        .decide(ItemId(0), Action::Approve, Some("copy.png".into()));
    screen.review.wait();
    std::fs::remove_file(dir.0.join("0.png")).unwrap();
    h.set_size(egui::vec2(860., 580.));
    settle_queue(&mut h);
    h.get_by_role_and_label(Role::Button, "copy.png, Saved")
        .click();
    settle_queue(&mut h);
    h.get_by_role_and_label(Role::Image, "Saved copy");
    assert!(h.query_by_label("Photo editor").is_none());
    assert!(h.query_by_label("Preview unavailable").is_none());
    h.get_by_role_and_label(Role::Button, "Show in Folder");
    h.get_by_role_and_label(Role::Button, "Open");
    h.get_by_role_and_label(Role::CheckBox, "Compare with original")
        .click();
    settle_queue(&mut h);
    h.get_by_label("Preview unavailable");
    h.get_by_role_and_label(Role::RadioButton, "Side by side")
        .click();
    settle_queue(&mut h);
    h.get_by_label("Preview unavailable");
    h.get_by_role_and_label(Role::Image, "Saved copy");
    h.key_press(egui::Key::Escape);
    h.run_traced();
    assert!(
        h.get_by_role_and_label(Role::Button, "copy.png, Saved")
            .is_focused()
    );
    std::fs::remove_file(dir.0.join("out/copy.png")).unwrap();
    h.key_press(egui::Key::Enter);
    settle_queue(&mut h);
    h.get_by_label("Preview unavailable");
    assert!(
        h.query_by_role_and_label(Role::Image, "Saved copy")
            .is_none()
    );
}

/// The second window has no run board and different defaults. It must recover
/// the output policy and video records solely from the session on disk.
#[test]
fn mixed_review_survives_restart_rename_and_video_record_cleanup() {
    use cloakframe_app::settings::{Advanced, FillColor};
    let dir = Dir::new("mixed-restart");
    let input = dir.0.join("in");
    let output = dir.0.join("out");
    std::fs::create_dir_all(&input).unwrap();
    std::fs::create_dir_all(&output).unwrap();
    let assets = required_env("CLOAKFRAME_TEST_ASSETS");
    let photo = input.join("portrait.png");
    let clip = input.join("clip.mov");
    std::fs::copy(assets.join("astronaut.png"), &photo).unwrap();
    std::fs::copy(&photo, input.join("skip.png")).unwrap();
    let existing = dir.file("out/portrait.png");
    let status = std::process::Command::new(required_env("CLOAKFRAME_TEST_FFMPEG"))
        .args(["-v", "error", "-loop", "1", "-framerate", "10", "-i"])
        .arg(&photo)
        .args([
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=mono",
            "-t",
            "1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&clip)
        .status()
        .unwrap();
    assert!(status.success());
    let tools = Tools {
        ort_library: Some(required_env("CLOAKFRAME_ORT_LIBRARY")),
        ffmpeg: Some(required_env("CLOAKFRAME_FFMPEG")),
        ffprobe: Some(required_env("CLOAKFRAME_FFPROBE")),
    };
    let ffprobe = tools.ffprobe.as_deref().unwrap();
    let audio = |path: &Path| {
        source::open(ffprobe, path, &CancelToken::new())
            .unwrap()
            .spec
            .audio
            .len()
    };
    assert_eq!(audio(&clip), 1);
    let folders = Folders {
        data: Some(dir.0.join("data")),
        models: Some(assets),
        app_models: false,
    };
    let store = folders.sessions().unwrap();
    let mut first = harness(
        Language::En,
        Settings {
            output: Some(output.clone()),
            advanced: Advanced {
                gpu: false,
                ..Default::default()
            },
            ..Default::default()
        },
    );
    first.set_size(egui::vec2(860., 580.));
    first.state_mut().tools = tools.clone();
    first.state_mut().set_folders(folders.clone());
    drop_files(&mut first, &[input]);
    first
        .get_by_role_and_label(Role::Button, "Remove skip.png")
        .click();
    first.run_traced();
    first
        .get_by_role_and_label(Role::Button, "Video audio will be kept")
        .click();
    first.run_traced();
    first
        .get_by_role_and_label(Role::CheckBox, "Remove audio from videos")
        .click();
    first.run_traced();
    first.get_by_role_and_label(Role::Button, "Done").click();
    first.run_traced();
    first.get_by_role_and_label(Role::Button, "Video audio will be removed");
    first.get_by_role_and_label(Role::Button, "Start").click();
    first.step();
    finish_run(&mut first);
    let id = first.state().sessions.list[0].id.clone();
    let session = store.load(&id).unwrap();
    assert_eq!(session.items.len(), 2);
    let face = session
        .items
        .iter()
        .find_map(|item| match &item.media {
            StoredMedia::Photo { detections, .. } => Some(detections[0].bbox().center()),
            _ => None,
        })
        .unwrap();
    assert!(session.items.iter().any(
        |item| matches!(&item.media, StoredMedia::Video { tracks, .. } if !tracks.is_empty())
    ));
    drop(first);

    let mut h = harness(
        Language::En,
        Settings {
            method: Method::Blur,
            ..Default::default()
        },
    );
    h.state_mut().tools = tools.clone();
    h.state_mut().set_folders(folders);
    settle_with_sessions(&mut h);
    open_session(&mut h);
    settle_queue(&mut h);
    h.set_size(egui::vec2(860., 580.));
    settle_queue(&mut h);
    assert!(h.state().board.is_none());
    h.get_by_role_and_label(Role::Button, "portrait.png, Output name conflict")
        .click();
    let settle_editor = |h: &mut Harness<'_, AppState>| {
        let ctx = h.ctx.clone();
        for _ in 0..3 {
            h.step();
            h.state_mut()
                .review
                .as_mut()
                .unwrap()
                .wait_for_picture(&ctx);
        }
        h.ctx.input_mut(|i| i.time += 1.0);
        h.run_traced();
    };
    settle_editor(&mut h);
    h.get_by_role_and_label(Role::Button, "Mask style").click();
    h.run_traced();
    h.get_by_role_and_label(Role::RadioButton, "White").click();
    settle_editor(&mut h);
    h.get_by_role_and_label(Role::Button, "Approve and Save")
        .click();
    h.run_traced();
    h.get_by_role_and_label(Role::Button, "Save as portrait (2).png")
        .click();
    h.step();
    h.state_mut().wait_for_review();
    settle_editor(&mut h);
    assert_eq!(std::fs::read(&existing).unwrap(), b"x");
    assert!(!output.join("skip.png").exists());
    let saved = image::open(output.join("portrait (2).png"))
        .unwrap()
        .into_rgb8();
    assert_eq!(saved.get_pixel(face.x as u32, face.y as u32).0, [255; 3]);
    let pending = store.load(&id).unwrap();
    assert_eq!(pending.items.len(), 1);
    let options: RunOptions = serde_json::from_value(pending.options.unwrap()).unwrap();
    assert!(options.advanced.remove_audio);
    assert_eq!(options.fill_color, FillColor::White);
    h.get_by_label("Video editor");
    h.get_by_role_and_label(Role::Button, "Approve and Save")
        .click();
    h.step();
    h.state_mut().wait_for_review();
    settle_queue(&mut h);
    assert!(store.list().unwrap().is_empty());
    assert!(!store.records_dir(&id).exists());
    let movie = output.join("clip.mp4");
    assert_eq!(audio(&movie), 0);
    let frames = video_frames(&movie, tools.ffmpeg.as_deref().unwrap(), ffprobe);
    assert_eq!(frames.len(), 10);
    for frame in frames {
        let i = (face.y as usize * frame.width as usize + face.x as usize) * 3;
        assert!(frame.data[i..i + 3].iter().all(|&c| c > 245));
    }
    h.get_by_role_and_label(Role::Button, "clip.mp4, Saved")
        .click();
    settle_queue(&mut h);
    h.get_by_label("First video frame");
    h.get_by_role_and_label(Role::Image, "Saved copy");
    h.get_by_role_and_label(Role::CheckBox, "Compare with original")
        .click();
    settle_queue(&mut h);
    h.get_by_label(&h.state().tr().get("result-compare-drag-hint"));
}
