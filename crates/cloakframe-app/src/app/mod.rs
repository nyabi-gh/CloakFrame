use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::SystemTime;

use cloakframe_engine::cancel::CancelToken;
use cloakframe_engine::identity::SourceStamp;
use cloakframe_engine::scan::{ScanRequest, ScanResult, scan};
use cloakframe_engine::session::{SessionError, SessionId};
use eframe::egui;
use fluent_bundle::FluentValue;

use cloakframe_core::item::ItemId;
use cloakframe_core::mask::Overlay;

use crate::editor::{ReviewScreen, ScreenAct};
use crate::fonts;
use crate::gpu_pack::GpuPackRow;
use crate::i18n::{Language, Translator};
use crate::models::Models;
use crate::review::{OpenError, Review};
use crate::run::{self, Board, Running};
use crate::sample::Sample;
use crate::sessions::{Saved, SavedSessions};
use crate::settings::{Notice, Settings, SettingsFile, Theme};
use crate::style::{self, Palette};
use crate::thumbnails::Thumbnails;
use crate::tools::Tools;
use crate::updates::Updates;

mod input_preview;
mod inputs;
mod main_screen;
mod navigation;
mod result_preview;
mod run_screen;
mod settings_dialog;

use run_screen::PROGRESS_REDRAW;
pub use run_screen::log_line;

const APP_ICON: &[u8] = include_bytes!("../../../../assets/icons/cloakframe.png");

/// What a menu, a shortcut or a button asks of the app outside the widget it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    AddFiles,
    AddFolder,
    Settings,
    /// The settings at their models, for what is missing a model.
    Models,
    About,
    CheckUpdates,
    /// Turns the check at startup on or off.
    CheckUpdatesOnStart(bool),
    Quit,
    Theme(Theme),
    /// None follows the system's language.
    Language(Option<Language>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Detection,
    Output,
    Models,
}

/// Closing the window while a run works: the run is cancelled first, so the items it holds for
/// review are saved before the app ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quit {
    No,
    Asking,
    /// Cancelled; the window closes once the run has stopped.
    AfterRun,
}

/// A scan of the inputs, on its own thread so the window keeps drawing.
struct Scanning {
    result: mpsc::Receiver<ScanResult>,
    cancel: CancelToken,
}

impl Drop for Scanning {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

struct CustomImageCache {
    path: PathBuf,
    stamp: Option<SourceStamp>,
    revision: u64,
    result: Result<Arc<Overlay>, String>,
}

struct RemovedInputs {
    inputs: Vec<PathBuf>,
    removed: BTreeSet<PathBuf>,
    found: Option<ScanResult>,
    count: usize,
}

pub struct AppState {
    /// Shared so that drawing can hold the words while it changes the rest of the state.
    tr: Rc<Translator>,
    pub settings: Settings,
    file: Option<SettingsFile>,
    notices: Vec<String>,
    pub inputs: Vec<PathBuf>,
    /// Files the user took out of the list that a folder in `inputs` would bring back.
    removed: BTreeSet<PathBuf>,
    last_removed: Option<RemovedInputs>,
    scanning: Option<Scanning>,
    pub found: Option<ScanResult>,
    pub about_open: bool,
    /// The renderer the window runs on, shown in the About window.
    pub graphics: Option<String>,
    commands: Vec<Command>,
    /// The fonts were made for this language; a change of language makes them again.
    fonts_for: Option<Language>,
    pub tools: Tools,
    pub folders: run::Folders,
    /// Where results go while the user has not picked a folder; None in tests.
    pub default_output: Option<PathBuf>,
    running: Option<Running>,
    thumbnails: Option<Thumbnails>,
    input_preview: Option<input_preview::Preview>,
    preview_return_focus: Option<egui::Id>,
    pub models: Models,
    models_checked: bool,
    /// The Linux GPU pack, shown on Linux x86_64 only.
    pub gpu_pack: GpuPackRow,
    pub updates: Updates,
    /// The check at startup has been asked for, or was not wanted.
    updates_started: bool,
    /// The run in progress or the last one, until the user starts anew.
    pub board: Option<Board>,
    pub sessions: SavedSessions,
    sessions_read: bool,
    /// The session under review, which the window shows instead of the other screens.
    pub review: Option<ReviewScreen>,
    /// The saved session the user asked to discard, until they confirm.
    pub discarding: Option<SessionId>,
    /// Leaving a review that has active renders or unapproved edits, until the user confirms.
    leaving: Option<LeavingReview>,
    pub quit: Quit,
    sample: Sample,
    show_sample: bool,
    custom_image_cache: Option<CustomImageCache>,
    next_overlay_revision: u64,
    /// The most height the sample photo may take so that the settings panel fits, from the last
    /// frame; None until measured.
    sample_room: Option<f32>,
    /// The settings dialog is open.
    pub dialog_open: bool,
    pub settings_tab: SettingsTab,
    /// How much of the run is done, drawn as a line under the toolbar.
    progress_line: Option<f32>,
    /// Automatic until the user explicitly opens or closes the saved reviews.
    reviews_visible: Option<bool>,
    list_view: bool,
    result_filter: run_screen::ResultFilter,
    comparison: result_preview::Comparison,
    compare_modal: Option<result_preview::CompareModal>,
    icon: Option<egui::TextureHandle>,
}

impl AppState {
    /// `file` is None where nothing is saved, as in tests.
    pub fn new(settings: Settings, file: Option<SettingsFile>, notices: Vec<Notice>) -> Self {
        let language = settings.language.unwrap_or_else(Language::of_system);
        let tr = Rc::new(Translator::new(language));
        let notices = notices.iter().map(|n| describe(&tr, n)).collect();
        let mut app = Self {
            tr,
            settings,
            file,
            notices,
            inputs: Vec::new(),
            removed: BTreeSet::new(),
            last_removed: None,
            scanning: None,
            found: None,
            about_open: false,
            graphics: None,
            commands: Vec::new(),
            fonts_for: None,
            tools: Tools::default(),
            folders: run::Folders::default(),
            default_output: None,
            running: None,
            thumbnails: None,
            input_preview: None,
            preview_return_focus: None,
            models: Models::new(None, false),
            models_checked: false,
            gpu_pack: GpuPackRow::new(None),
            updates: Updates::unavailable(String::new()),
            updates_started: false,
            board: None,
            sessions: SavedSessions::new(run::Folders::default()),
            sessions_read: false,
            review: None,
            discarding: None,
            leaving: None,
            quit: Quit::No,
            sample: Sample::new(),
            show_sample: false,
            custom_image_cache: None,
            next_overlay_revision: 1,
            sample_room: None,
            dialog_open: false,
            settings_tab: SettingsTab::default(),
            progress_line: None,
            reviews_visible: None,
            list_view: false,
            result_filter: Default::default(),
            comparison: result_preview::Comparison::default(),
            compare_modal: None,
            icon: None,
        };
        app.sync_custom_image();
        app
    }

    pub fn with_tools(mut self, tools: Tools, folders: run::Folders) -> Self {
        self.tools = tools;
        self.set_folders(folders);
        self
    }

    /// The folder the user picked, or else the default one.
    pub fn output(&self) -> Option<&PathBuf> {
        self.settings
            .output
            .as_ref()
            .or(self.default_output.as_ref())
    }

    pub fn set_folders(&mut self, folders: run::Folders) {
        self.models = Models::new(folders.models.clone(), folders.app_models);
        self.models_checked = false;
        self.gpu_pack = GpuPackRow::new(folders.gpu_pack());
        self.sessions = SavedSessions::new(folders.clone());
        self.sessions_read = false;
        self.folders = folders;
    }

    pub fn tr(&self) -> &Translator {
        &self.tr
    }

    pub fn command(&mut self, command: Command) {
        self.commands.push(command);
    }

    pub fn add_inputs(&mut self, paths: impl IntoIterator<Item = PathBuf>, ctx: &egui::Context) {
        let before = self.inputs.len();
        let mut restored = false;
        for path in paths {
            restored |= self.removed.remove(&path);
            if !self.inputs.contains(&path) {
                self.inputs.push(path);
            }
        }
        if self.inputs.len() != before || restored {
            self.last_removed = None;
            self.rescan(ctx);
        }
    }

    /// Takes one file out of the list; with the last one the list starts over, unless a scan is
    /// still running and may find more.
    pub fn remove_input(&mut self, path: &Path) {
        self.last_removed = Some(RemovedInputs {
            inputs: self.inputs.clone(),
            removed: self.removed.clone(),
            found: if self.scanning.is_none() {
                self.found.clone()
            } else {
                None
            },
            count: 1,
        });
        self.input_preview = None;
        self.inputs.retain(|input| input != path);
        self.removed.insert(path.to_path_buf());
        if let Some(found) = &mut self.found {
            found.files.retain(|f| f.path != path);
            if found.files.is_empty() && self.scanning.is_none() {
                self.reset_inputs();
            }
        }
    }

    fn take_found(&mut self, mut found: ScanResult) {
        let scanned = found.files.len();
        found.files.retain(|f| !self.removed.contains(&f.path));
        // A scan that found nothing keeps its result, which says what it passed over.
        if scanned > 0 && found.files.is_empty() {
            self.reset_inputs();
        } else {
            self.found = Some(found);
        }
    }

    pub fn clear_inputs(&mut self) {
        let count = self
            .found
            .as_ref()
            .map_or(self.inputs.len(), |f| f.files.len());
        if count > 0 {
            self.last_removed = Some(RemovedInputs {
                inputs: self.inputs.clone(),
                removed: self.removed.clone(),
                found: if self.scanning.is_none() {
                    self.found.clone()
                } else {
                    None
                },
                count,
            });
        }
        self.reset_inputs();
    }

    fn reset_inputs(&mut self) {
        self.inputs.clear();
        self.removed.clear();
        self.scanning = None;
        self.found = None;
        self.input_preview = None;
        self.thumbnails = None;
    }

    pub fn undo_remove_inputs(&mut self, ctx: &egui::Context) {
        let Some(prev) = self.last_removed.take() else {
            return;
        };
        self.input_preview = None;
        self.inputs = prev.inputs;
        self.removed = prev.removed;
        self.found = prev.found;
        self.thumbnails = None;
        if self.found.is_none() && !self.inputs.is_empty() {
            self.rescan(ctx);
        }
    }

    pub fn is_main_screen(&self) -> bool {
        self.screen() == Screen::Main
    }

    fn rescan(&mut self, ctx: &egui::Context) {
        self.input_preview = None;
        if let Some(prev) = &mut self.last_removed {
            prev.found = None;
        }
        let request = ScanRequest {
            inputs: self.inputs.clone(),
            recursive: true,
            include_videos: self.tools.videos(),
            output: self.output().cloned(),
        };
        let cancel = CancelToken::new();
        let (send, result) = mpsc::channel();
        let (token, repaint) = (cancel.clone(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("cloakframe-scan".into())
            .spawn(move || {
                if let Ok(found) = scan(&request, &token) {
                    let _ = send.send(found);
                    repaint.request_repaint();
                }
            });
        match spawned {
            Ok(_) => self.scanning = Some(Scanning { result, cancel }),
            Err(e) => self.notices.push(e.to_string()),
        }
    }

    /// Waits for the scan in progress, for tests.
    pub fn wait_for_scan(&mut self) {
        // The worker sends one result, then wakes egui. Wait for disconnection so
        // that wake-up cannot land in the next simulated user interaction.
        if let Some(scanning) = self.scanning.take()
            && let Some(found) = scanning.result.iter().last()
        {
            self.take_found(found);
        }
    }

    /// Waits for the thumbnails the file grid asked for, for tests.
    pub fn wait_for_thumbnails(&mut self, ctx: &egui::Context) {
        if let Some(thumbnails) = &mut self.thumbnails {
            thumbnails.wait(ctx);
        }
        if let Some(preview) = &mut self.input_preview {
            preview.wait(ctx);
        }
        if let Some(modal) = &mut self.compare_modal {
            modal.pictures.wait(ctx);
        }
    }

    pub fn save_settings(&mut self) {
        if let Some(file) = &mut self.file
            && let Err(e) = file.save(&self.settings)
        {
            self.notices.push(format!("{}: {e}", file.path().display()));
        }
    }

    fn set_language(&mut self, choice: Option<Language>) {
        self.settings.language = choice;
        self.tr = Rc::new(Translator::new(choice.unwrap_or_else(Language::of_system)));
    }

    /// Fonts for the current language. New fonts take effect from the next frame, so the window
    /// installs them before its first.
    pub fn install_fonts(&mut self, ctx: &egui::Context) {
        ctx.set_fonts(fonts::definitions(self.tr.language()));
        style::install(ctx);
        self.fonts_for = Some(self.tr.language());
    }

    /// The whole window.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.fonts_for != Some(self.tr.language()) {
            self.install_fonts(&ctx);
        }
        ctx.set_theme(theme_preference(self.settings.theme));
        // What the threads finished comes in before anything below starts a thread, so a result is
        // never taken in the pass that asked for it. Tests wait for a thread between frames.
        if let Some(scanning) = &self.scanning
            && let Ok(found) = scanning.result.try_recv()
        {
            self.take_found(found);
            self.scanning = None;
        }
        self.take_run_messages();
        if let Some(screen) = &mut self.review {
            let review = &mut screen.review;
            review.take();
            for outcome in review.published.drain(..) {
                if let Some(board) = &mut self.board {
                    board.record_review(&review.id, outcome);
                }
            }
        }
        if matches!(self.leaving, Some(LeavingReview::Waiting(_))) {
            self.commands.clear();
            if !self.review_is_rendering()
                && let Some(LeavingReview::Waiting(target)) = self.leaving.take()
            {
                self.leave_review(target, &ctx);
            }
        }
        if self.running.is_some() {
            ctx.request_repaint_after(PROGRESS_REDRAW);
        }
        self.models.take(&ctx);
        self.gpu_pack.take();
        if self.updates.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.sessions.take();
        if let Some(screen) = &self.review
            && screen.review.is_done()
        {
            self.sessions
                .list
                .retain(|saved| saved.id != screen.review.id);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() && self.screen() == Screen::Main && !self.any_modal_open() {
            self.add_inputs(dropped, &ctx);
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            // egui's default Ctrl+Q runs at the end of the pass, outside our modal check.
            ctx.options_mut(|options| options.quit_shortcuts.clear());
            if !self.any_modal_open() {
                ctx.input(|i| {
                    if i.modifiers.command {
                        if i.key_pressed(egui::Key::O) {
                            if i.modifiers.shift {
                                self.commands.push(Command::AddFolder);
                            } else {
                                self.commands.push(Command::AddFiles);
                            }
                        } else if i.key_pressed(egui::Key::Comma) {
                            self.commands.push(Command::Settings);
                        } else if i.key_pressed(egui::Key::Q) {
                            self.commands.push(Command::Quit);
                        }
                    }
                });
            }
        }
        for command in std::mem::take(&mut self.commands) {
            // Native menus bypass egui. An earlier command in this batch may have opened a modal.
            if self.any_modal_open() {
                break;
            }
            self.run(command, &ctx);
        }
        if !self.sessions_read {
            self.sessions_read = true;
            self.sessions.reload(&ctx);
        }
        if !self.models_checked {
            self.models_checked = true;
            self.models.check(&ctx);
        }
        if !self.updates_started {
            self.updates_started = true;
            if self.settings.check_updates {
                self.updates.check(false, &ctx);
            }
        }
        self.watch_close(&ctx);

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        egui::Panel::top("menu").show(ui, |ui| crate::menu::bar(ui, self));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.window(ui));
        // egui still blocks the underlying widgets for the pass after a modal
        // closes. Restore focus after those widgets have registered again.
        if let Some(id) = self.preview_return_focus.take()
            && !self.any_modal_open()
            && ctx.read_response(id).is_some()
        {
            ctx.memory_mut(|m| m.request_focus(id));
            ctx.request_repaint();
        }
        self.show_input_preview(&ctx);
        if let Some(modal) = &mut self.compare_modal {
            match modal.show(&ctx, &self.tr) {
                result_preview::ModalAct::Close => {
                    self.preview_return_focus = Some(modal.saved.from);
                    self.compare_modal = None;
                    ctx.request_repaint();
                }
                result_preview::ModalAct::Show(open) => {
                    let copy = modal.saved.copy.clone();
                    self.show(&copy, open);
                }
                result_preview::ModalAct::None => {}
            }
        }
        crate::about::window(&ctx, self);
        self.settings_dialog(&ctx);
        self.discard_dialog(&ctx);
        self.leave_review_dialog(&ctx);
        self.quit_dialog(&ctx);
    }

    fn any_modal_open(&self) -> bool {
        self.about_open
            || self.input_preview.is_some()
            || self.compare_modal.is_some()
            || self.dialog_open
            || self.discarding.is_some()
            || self.leaving.is_some()
            || self.quit != Quit::No
            || self.review.as_ref().is_some_and(ReviewScreen::has_modal)
    }

    fn screen(&self) -> Screen {
        if self.review.is_some() {
            Screen::Review
        } else if self.board.is_some() {
            Screen::Run
        } else {
            Screen::Main
        }
    }

    fn review_needs_confirm(&self) -> bool {
        self.review
            .as_ref()
            .is_some_and(|r| r.review.is_rendering() || r.review.has_unsaved_edits())
    }

    /// Dismissible notices shown at the top of the middle column across screens.
    fn notices_band(&mut self, ui: &mut egui::Ui) {
        if self.notices.is_empty() {
            return;
        }
        let p = *Palette::of(ui);
        let close = self.tr.get("close");
        let mut remove = None;
        let band = egui::Frame::NONE
            .fill(p.sidebar)
            .inner_margin(egui::Margin::symmetric(24, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                for (i, notice) in self.notices.iter().enumerate() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if style::icon_button(ui, &close, style::icon::close).clicked() {
                            remove = Some(i);
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            style::status_dot(ui, p.needs_review);
                            ui.add(
                                egui::Label::new(egui::RichText::new(notice).color(p.text)).wrap(),
                            );
                        });
                    });
                }
            });
        ui.painter().hline(
            band.response.rect.x_range(),
            band.response.rect.bottom(),
            egui::Stroke::new(1.0, p.separator),
        );
        if let Some(i) = remove {
            self.notices.remove(i);
        }
    }

    /// A run, or a review's renders, still working.
    fn working(&self) -> bool {
        self.running.is_some() || self.review_is_rendering()
    }

    fn review_is_rendering(&self) -> bool {
        self.review
            .as_ref()
            .is_some_and(|r| r.review.is_rendering())
    }

    /// Keeps the window open until the user agrees to cancel work or discard review edits.
    fn watch_close(&mut self, ctx: &egui::Context) {
        if self.leaving.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        let working = self.working();
        if working && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.running.is_none() && self.quit == Quit::No {
                self.leaving = Some(LeavingReview::Asking(LeaveReview::Quit));
            } else if self.quit == Quit::No {
                self.quit = Quit::Asking;
            }
        }
        if !working {
            if self.quit == Quit::AfterRun {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if !self.updates.is_quitting()
                && ctx.input(|i| i.viewport().close_requested())
                && self
                    .review
                    .as_ref()
                    .is_some_and(|r| r.review.has_unsaved_edits())
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.leaving = Some(LeavingReview::Asking(LeaveReview::Quit));
            }
            self.quit = Quit::No;
        }
    }

    fn quit_dialog(&mut self, ctx: &egui::Context) {
        if self.quit != Quit::Asking {
            return;
        }
        let tr = &self.tr;
        match style::confirm_modal(
            ctx,
            "quit",
            &tr.get("quit-title"),
            &tr.get("quit-body"),
            &tr.get("quit-confirm"),
            &tr.get("quit-keep"),
            true,
        ) {
            Some(true) => {
                if let Some(running) = &self.running {
                    running.cancel();
                }
                if let Some(screen) = &self.review {
                    screen.review.cancel();
                }
                self.quit = Quit::AfterRun;
            }
            Some(false) => self.quit = Quit::No,
            None => {}
        }
    }

    fn leave_review_dialog(&mut self, ctx: &egui::Context) {
        let target = match &self.leaving {
            None => return,
            Some(LeavingReview::Asking(target)) => target.clone(),
            Some(LeavingReview::Waiting(_)) => {
                ctx.request_repaint_after(PROGRESS_REDRAW);
                egui::Modal::new(egui::Id::unique("leave-review-waiting"))
                    .frame(style::dialog_frame(ctx))
                    .backdrop_color(style::dialog_backdrop(ctx))
                    .show(ctx, |ui| {
                        egui::Frame::NONE
                            .inner_margin(egui::Margin::symmetric(24, 18))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(self.tr.get("state-cancelling"));
                                });
                            });
                    });
                return;
            }
        };
        let tr = &self.tr;
        let body = tr.get(if self.review_is_rendering() {
            "leave-review-body-rendering"
        } else {
            "leave-review-body-edits"
        });
        match style::confirm_modal(
            ctx,
            "leave-review",
            &tr.get("leave-review-title"),
            &body,
            &tr.get("leave-review-confirm"),
            &tr.get("leave-review-stay"),
            true,
        ) {
            Some(true) => self.confirm_leave_review(target, ctx),
            Some(false) => self.leaving = None,
            None => {}
        }
    }

    fn confirm_leave_review(&mut self, target: LeaveReview, ctx: &egui::Context) {
        if let Some(screen) = &self.review
            && screen.review.is_rendering()
        {
            screen.review.cancel();
            self.leaving = Some(LeavingReview::Waiting(target));
            ctx.request_repaint_after(PROGRESS_REDRAW);
        } else {
            self.leave_review(target, ctx);
        }
    }

    fn leave_review(&mut self, target: LeaveReview, ctx: &egui::Context) {
        self.leaving = None;
        self.review = None;
        match target {
            LeaveReview::Close => self.sessions_read = false,
            LeaveReview::Open(id) => self.open_review(id, None, ctx),
            LeaveReview::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    fn run(&mut self, command: Command, ctx: &egui::Context) {
        match command {
            Command::AddFiles => {
                if self.screen() == Screen::Main
                    && let Some(files) = rfd::FileDialog::new().pick_files()
                {
                    self.add_inputs(files, ctx);
                }
            }
            Command::AddFolder => {
                if self.screen() == Screen::Main
                    && let Some(folders) = rfd::FileDialog::new().pick_folders()
                {
                    self.add_inputs(folders, ctx);
                }
            }
            Command::Settings => self.open_settings(None, ctx),
            Command::Models => self.open_settings(Some(SettingsTab::Models), ctx),
            Command::About => self.about_open = true,
            Command::CheckUpdates => self.updates.check(true, ctx),
            Command::CheckUpdatesOnStart(on) => {
                self.settings.check_updates = on;
                self.save_settings();
                if !on {
                    self.updates.forget_startup_check();
                }
            }
            Command::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Command::Theme(theme) => {
                self.settings.theme = theme;
                self.save_settings();
                // This pass began in the old colours, and a menu choice repaints nothing else.
                ctx.set_theme(theme_preference(theme));
                ctx.request_repaint();
            }
            Command::Language(choice) => {
                self.set_language(choice);
                self.save_settings();
            }
        }
    }

    /// Opens session `id` for review, at `item` if given; a session another run or review
    /// holds is refused.
    pub fn open_review(&mut self, id: SessionId, item: Option<ItemId>, ctx: &egui::Context) {
        match Review::open(id, &self.folders, &self.tools, &self.settings, ctx) {
            Ok(review) => {
                let mut screen = ReviewScreen::new(review);
                if let Some(item) = item {
                    screen.open_item(item, ctx);
                }
                self.review = Some(screen);
            }
            Err(OpenError::Session(SessionError::InUse)) => {
                self.notices.push(self.tr.get("review-in-use"));
            }
            Err(e) => self.notices.push(e.to_string()),
        }
    }

    /// Waits for the review's renders, for tests.
    pub fn wait_for_review(&mut self) {
        if let Some(screen) = &mut self.review {
            screen.review.wait();
        }
    }

    fn review_view(&mut self, ui: &mut egui::Ui) {
        let Some(screen) = &mut self.review else {
            return;
        };
        let video = self.tools.ffmpeg.clone().zip(self.tools.ffprobe.clone());
        let act = screen.ui(ui, &self.tr, video);
        self.screen_act(act, ui.ctx());
    }

    fn open_comparison(&mut self, saved: result_preview::SavedPreview, ctx: &egui::Context) {
        let video = self.tools.ffmpeg.clone().zip(self.tools.ffprobe.clone());
        match result_preview::CompareModal::open(saved, video, ctx) {
            Ok(modal) => self.compare_modal = Some(modal),
            Err(e) => self.notices.push(e),
        }
    }

    fn screen_act(&mut self, act: Option<ScreenAct>, ctx: &egui::Context) {
        match act {
            Some(ScreenAct::Done) => {
                if self
                    .review
                    .as_ref()
                    .is_some_and(|screen| screen.review.is_done())
                {
                    self.review = None;
                    self.sessions_read = false;
                }
            }
            Some(ScreenAct::Discard) => {
                self.discarding = self.review.as_ref().map(|s| s.review.id.clone());
            }
            Some(ScreenAct::Show(path, open)) => self.show(&path, open),
            Some(ScreenAct::Inspect {
                original,
                copy,
                status,
                from,
            }) => {
                self.open_comparison(
                    result_preview::SavedPreview {
                        original,
                        copy,
                        status,
                        from,
                        from_queue: true,
                    },
                    ctx,
                );
            }
            None => {}
        }
    }

    /// Waits for the saved sessions being read, for tests.
    pub fn wait_for_sessions(&mut self) {
        self.sessions.wait();
    }

    fn discard_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.discarding.clone() else {
            return;
        };
        let tr = &self.tr;
        match style::confirm_modal(
            ctx,
            "discard",
            &tr.get("discard-title"),
            &tr.get("discard-body"),
            &tr.get("discard-confirm"),
            &tr.get("discard-keep"),
            true,
        ) {
            Some(true) => {
                // The review holds the session; it lets go first.
                if self.review.as_ref().is_some_and(|r| r.review.id == id) {
                    self.review = None;
                    self.sessions_read = false;
                }
                match self.sessions.discard(&id) {
                    Ok(()) => {
                        self.sessions_read = false;
                        if let Some(board) = &mut self.board {
                            board.forget_session(&id);
                        }
                    }
                    Err(e) => self.notices.push(e.to_string()),
                }
                self.discarding = None;
            }
            Some(false) => self.discarding = None,
            None => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Main,
    Run,
    Review,
}

#[derive(Clone)]
enum LeaveReview {
    Close,
    Open(SessionId),
    Quit,
}

enum LeavingReview {
    Asking(LeaveReview),
    Waiting(LeaveReview),
}

/// A review waiting in the sidebar: the folder it saves to, when its run was, and how many
/// items it holds; the hover and a screen reader get the whole path and what changed.
struct SessionRow {
    name: String,
    age: Option<String>,
    count: Option<usize>,
    readable: bool,
    described: String,
    detail: String,
}

impl SessionRow {
    fn of(saved: &Saved, active: Option<&Review>, now: SystemTime, tr: &Translator) -> Self {
        let age = saved
            .created
            .map(|created| crate::clock::when(created, now, tr));
        match &saved.content {
            Ok(loaded) => {
                let output = &loaded.session.output;
                let count = active.map_or(loaded.session.items.len(), |review| {
                    review.session.items.len()
                });
                let name = output.file_name().map_or_else(
                    || output.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let mut detail = vec![tr.with(
                    "session-row",
                    &[
                        ("items", FluentValue::from(count)),
                        ("output", FluentValue::from(output.display().to_string())),
                    ],
                )];
                let changed = loaded.changed_count();
                if changed > 0 {
                    detail
                        .push(tr.with("session-changed", &[("count", FluentValue::from(changed))]));
                }
                let detail = detail.join(&tr.get("list-separator"));
                let described: Vec<&str> = std::iter::once(name.as_str())
                    .chain(age.as_deref())
                    .chain([detail.as_str()])
                    .collect();
                Self {
                    described: described.join(&tr.get("list-separator")),
                    count: Some(count),
                    readable: true,
                    name,
                    age,
                    detail,
                }
            }
            Err(e) => {
                let name = tr.get("session-unreadable-short");
                let detail = tr.with(
                    "session-unreadable",
                    &[("error", FluentValue::from(e.as_str()))],
                );
                Self {
                    described: format!("{name}{}{detail}", tr.get("list-separator")),
                    count: None,
                    readable: false,
                    name,
                    age,
                    detail,
                }
            }
        }
    }
}

fn path_button(
    ui: &mut egui::Ui,
    path: Option<&Path>,
    tr: &Translator,
    choose: &str,
    change: &str,
) -> egui::Response {
    let shown = match path {
        Some(path) => path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
        None => tr.get(choose),
    };
    let p = Palette::of(ui);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), style::BUTTON_HEIGHT),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &shown));
    let border = if response.hovered() {
        p.secondary
    } else {
        p.border
    };
    ui.painter().rect(
        rect,
        style::BUTTON_RADIUS,
        p.window,
        egui::Stroke::new(1., border),
        egui::StrokeKind::Inside,
    );
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 19., rect.center().y),
        egui::Vec2::splat(18.),
    );
    let draw = if choose == "choose-folder" {
        style::icon::folder as style::Icon
    } else {
        style::icon::drop_media
    };
    draw(ui.painter(), icon, p.secondary);
    let right = if path.is_some() {
        ui.painter()
            .text(
                egui::pos2(rect.right() - 11., rect.center().y),
                egui::Align2::RIGHT_CENTER,
                tr.get(change),
                egui::FontId::proportional(13.),
                p.accent,
            )
            .left()
            - 10.
    } else {
        rect.right() - 10.
    };
    let font = egui::FontId::proportional(14.);
    let height = ui.fonts_mut(|f| f.row_height(&font));
    let start = egui::pos2(icon.right() + 6., rect.center().y - height / 2.);
    style::text_line(ui, &shown, start, right - start.x, font, p.body);
    style::focus_ring(ui, &response);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    match path {
        Some(path) => response.on_hover_text(path.display().to_string()),
        None => response,
    }
}

fn theme_preference(theme: Theme) -> egui::ThemePreference {
    match theme {
        Theme::System => egui::ThemePreference::System,
        Theme::Light => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
    }
}

/// Draws `add` inside `rect` only.
fn region<R>(ui: &mut egui::Ui, rect: egui::Rect, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            add(ui)
        },
    )
    .inner
}

/// The chosen sidebar entry is in the heavier face.
fn sidebar_text(text: &str, selected: bool, p: &Palette) -> egui::RichText {
    let text = egui::RichText::new(text).color(if selected { p.accent } else { p.body });
    if selected {
        text.font(style::medium(14.0))
    } else {
        text
    }
}

fn describe(tr: &Translator, notice: &Notice) -> String {
    match notice {
        Notice::UnknownKeys(keys) => tr.with(
            "settings-unknown-keys",
            &[("keys", FluentValue::from(keys.join(", ")))],
        ),
        Notice::Unreadable(error) => tr.with(
            "settings-unreadable",
            &[("error", FluentValue::from(error.as_str()))],
        ),
        Notice::Newer(version) => tr.with(
            "settings-newer",
            &[("version", FluentValue::from(*version))],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::run_screen::{Look, RunRow};
    use super::*;
    use crate::run::Failure;
    use cloakframe_core::item::{ItemState, PublishBasis};
    use cloakframe_engine::events::Progress;
    use egui_kittest::kittest::Queryable;
    use std::collections::BTreeMap;
    use std::time::Duration;

    #[test]
    fn confirming_leave_cancels_and_waits_for_a_published_render_to_be_recorded() {
        use cloakframe_core::review::{Digest, ReviewKey, ReviewRevision};
        use cloakframe_engine::identity::SourceStamp;
        use cloakframe_engine::run::ItemOutcome;
        use cloakframe_engine::session::{FORMAT_VERSION, Session, SessionItem, StoredMedia};

        let id = SessionId::generate();
        let path = std::env::temp_dir().join(format!("cloakframe-leave-review-{}", id.as_str()));
        let folders = run::Folders {
            data: Some(path.clone()),
            models: None,
            app_models: false,
        };
        let store = folders.sessions().unwrap();
        let input = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let item = |item: ItemId| SessionItem {
            item,
            input: input.clone(),
            destination: PathBuf::from(format!("photo-{}.png", item.0)),
            conflict: None,
            suggestion: None,
            source: SourceStamp::of(&input).unwrap(),
            revision: ReviewRevision::first(ReviewKey {
                input: Digest([1; 32]),
                models: Digest([2; 32]),
                settings: Digest([3; 32]),
                timeline: Digest([4; 32]),
            }),
            media: StoredMedia::Photo {
                detections: Vec::new(),
                edits: Default::default(),
            },
            evidence: Vec::new(),
        };
        let published = item(ItemId(1));
        let remaining = item(ItemId(2));
        let session = Session {
            version: FORMAT_VERSION,
            output: path.join("out"),
            items: vec![published.clone(), remaining.clone()],
            options: None,
        };
        store.save(&id, &session).unwrap();
        let settings = Settings {
            language: Some(Language::En),
            ..Settings::default()
        };
        let tools = Tools::default();
        let state = AppState::new(settings, None, Vec::new()).with_tools(tools, folders);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1100.0, 760.0))
            .build_ui_state(|ui, state: &mut AppState| state.ui(ui), state);
        let ctx = harness.ctx.clone();
        let state = harness.state_mut();
        state.open_review(id.clone(), None, &ctx);
        let (cancel, release, done) =
            state
                .review
                .as_mut()
                .unwrap()
                .review
                .hold_published_render(ItemOutcome {
                    item: published.item,
                    input: published.input,
                    destination: session.output.join(published.destination),
                    state: ItemState::Published(PublishBasis::Reviewed),
                    analysis: Default::default(),
                    failure: None,
                    notes: Vec::new(),
                });
        harness.run();
        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "New Task")
            .click();
        harness.run();
        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Leave")
            .click();
        harness.step();
        assert!(cancel.is_cancelled());
        assert!(matches!(
            harness.state().leaving,
            Some(LeavingReview::Waiting(LeaveReview::Close))
        ));
        assert!(matches!(store.lock(&id), Err(SessionError::InUse)));
        assert_eq!(store.load(&id).unwrap().items, session.items);
        harness.step();
        assert!(harness.state().review.is_some());

        release.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        harness.step();
        assert!(harness.state().review.is_none());
        assert!(harness.state().leaving.is_none());
        assert!(store.lock(&id).is_ok());
        assert_eq!(store.load(&id).unwrap().items, [remaining]);
        drop(harness);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn a_long_notice_wraps_without_pushing_its_close_button_outside_the_column() {
        let settings = Settings {
            language: Some(Language::En),
            ..Settings::default()
        };
        let mut state = AppState::new(settings, None, Vec::new());
        state.notices = vec!["C:/very-long-folder/".repeat(50)];
        let width = 340.0;
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(width, 760.0))
            .with_context_setup(|ctx| ctx.set_fonts(fonts::definitions(Language::En)))
            .build_ui_state(|ui, state: &mut AppState| state.notices_band(ui), state);
        let close = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Close");
        assert!(close.rect().right() <= width - 24.0);
        close.click();
        harness.step();
        assert!(harness.state().notices.is_empty());
    }

    #[test]
    fn a_disconnected_run_ends_as_failed_and_allows_quitting() {
        let mut state = AppState::new(Settings::default(), None, Vec::new());
        let (send, recv) = std::sync::mpsc::channel();
        state.running = Some(run::Running::from_receiver(recv));
        state.board = Some(Board::new(
            std::time::Instant::now(),
            PathBuf::from("out"),
            Default::default(),
        ));
        state.quit = Quit::AfterRun;
        state.take_run_messages();
        assert!(
            state.working(),
            "an empty connected channel is still running"
        );
        drop(send);
        state.take_run_messages();
        assert!(!state.working());
        let board = state.board.as_ref().unwrap();
        assert!(board.is_over());
        assert!(matches!(board.failure, Some(Failure::Other(_))));
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| state.watch_close(ui.ctx()));
        output.textures_delta.clear();
        assert_eq!(state.quit, Quit::No);
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::Close)
        );
    }

    /// A queued item the engine has begun reads as analyzing; one it has not reads as waiting.
    #[test]
    fn a_queued_item_with_progress_is_analyzing() {
        let tr = Translator::new(Language::En);
        let mut board = Board::new(
            std::time::Instant::now(),
            PathBuf::from("out"),
            Default::default(),
        );
        let (started, waiting) = (ItemId(1), ItemId(2));
        board.take(run::Message::Started {
            items: vec![
                (started, PathBuf::from("clip.mp4")),
                (waiting, PathBuf::from("next.mp4")),
            ],
            progress: Default::default(),
            cancels: BTreeMap::new(),
        });
        let progress = BTreeMap::from([
            (started, Progress { done: 3, total: 10 }),
            (waiting, Progress { done: 0, total: 10 }),
        ]);
        let row = |item, input| RunRow::of(&board, item, Path::new(input), &progress, &tr);

        let analyzing = row(started, "clip.mp4");
        assert_eq!(analyzing.state, "Analyzing");
        assert!(matches!(analyzing.look, Look::Working));
        assert_eq!(analyzing.progress, Some(0.3));
        let queued = row(waiting, "next.mp4");
        assert_eq!(queued.state, "Waiting");
        assert!(matches!(queued.look, Look::Waiting));
    }

    /// The engine's progress comes without a message, so the run screen draws itself again
    /// while the run works.
    #[test]
    fn a_working_run_is_drawn_again_for_its_progress() {
        let mut state = AppState::new(Settings::default(), None, Vec::new());
        let (_send, recv) = std::sync::mpsc::channel();
        state.running = Some(run::Running::from_receiver(recv));
        let mut board = Board::new(
            std::time::Instant::now(),
            PathBuf::from("out"),
            Default::default(),
        );
        board.take(run::Message::Started {
            items: vec![(ItemId(0), PathBuf::from("clip.mp4"))],
            progress: Default::default(),
            cancels: BTreeMap::new(),
        });
        state.board = Some(board);
        let mut harness = egui_kittest::Harness::builder()
            .with_context_setup(|ctx| ctx.set_fonts(fonts::definitions(Language::En)))
            .build_ui_state(|ui, state: &mut AppState| state.ui(ui), state);
        harness.run();
        let delay = harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(delay <= PROGRESS_REDRAW, "drawn again after {delay:?}");
    }

    /// A run of hundreds of items asks for the thumbnails of the rows on screen only.
    #[test]
    fn only_the_rows_on_screen_ask_for_thumbnails() {
        let mut state = AppState::new(Settings::default(), None, Vec::new());
        let mut board = Board::new(
            std::time::Instant::now(),
            PathBuf::from("out"),
            Default::default(),
        );
        board.take(run::Message::Started {
            items: (0..300)
                .map(|i| (ItemId(i), PathBuf::from(format!("missing-{i}.jpg"))))
                .collect(),
            progress: Default::default(),
            cancels: BTreeMap::new(),
        });
        state.board = Some(board);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1100.0, 760.0))
            .with_context_setup(|ctx| ctx.set_fonts(fonts::definitions(Language::En)))
            .build_ui_state(|ui, state: &mut AppState| state.ui(ui), state);
        harness.step();
        harness.step();
        let asked = harness.state().thumbnails.as_ref().unwrap().asked();
        assert!((1..20).contains(&asked), "{asked} thumbnails asked for");
    }
}
