use std::time::SystemTime;

use cloakframe_engine::session::SessionId;
use eframe::egui;

use crate::a11y;
use crate::editor::ReviewScreen;
use crate::style::{self, Palette, icon};

use super::{
    APP_ICON, AppState, Command, LeaveReview, LeavingReview, Screen, SessionRow, region,
    sidebar_text,
};

enum SidebarAct {
    Close,
    Open(SessionId),
    Discard(SessionId),
}

impl AppState {
    fn reviews_shown(&self, width: f32) -> bool {
        if self.review.as_ref().is_some_and(ReviewScreen::in_editor) {
            return false;
        }
        self.reviews_visible.unwrap_or_else(|| {
            self.sessions.error.is_some()
                || (!self.sessions.list.is_empty()
                    && match self.screen() {
                        Screen::Main => width >= 1000.0,
                        Screen::Run => false,
                        Screen::Review => true,
                    })
        })
    }

    // Keyboard traversal follows widget creation order, so the middle precedes the inspector.
    pub(super) fn window(&mut self, ui: &mut egui::Ui) {
        let p = *Palette::of(ui);
        let whole = ui.max_rect();
        let screen = self.screen();
        let editor = self.review.as_ref().is_some_and(ReviewScreen::in_editor);
        let reviews = self.reviews_shown(whole.width());
        let (bar, body) = whole.split_top_bottom_at_y(whole.top() + style::TOOLBAR_HEIGHT);
        let inspector = if screen == Screen::Main {
            style::INSPECTOR_WIDTH
        } else {
            0.0
        };
        let shelf = if reviews {
            style::SIDEBAR_WIDTH.min((body.width() - inspector - 300.0).max(160.0))
        } else {
            0.0
        };
        let (side, work) = body.split_left_right_at_x(body.left() + shelf);
        let (middle, panel) = work.split_left_right_at_x(body.right() - inspector);
        let line = egui::Stroke::new(1.0, p.separator);
        ui.painter().rect_filled(whole, 0.0, p.window);
        if screen == Screen::Main {
            ui.painter().rect_filled(middle, 0.0, p.empty);
        }
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, line);

        region(ui, bar, |ui| {
            if editor {
                if let Some(review) = &mut self.review {
                    let act = review.toolbar(ui, bar, bar.left(), &self.tr);
                    self.screen_act(act, ui.ctx());
                }
            } else {
                self.navigation(ui, reviews);
            }
        });
        if reviews {
            region(ui, side, |ui| self.sidebar_list(ui));
            ui.painter().vline(side.right() - 0.5, side.y_range(), line);
        }
        region(ui, middle, |ui| {
            if !editor {
                self.updates.bar(ui, &self.tr, self.working());
            }
            self.notices_band(ui);
            match screen {
                Screen::Main => self.main_middle(ui),
                Screen::Run => self.run_view(ui),
                Screen::Review => {
                    if !editor && let Some(review) = &mut self.review {
                        let (head, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 84.0),
                            egui::Sense::hover(),
                        );
                        let act = review.toolbar(ui, head, head.left(), &self.tr);
                        self.screen_act(act, ui.ctx());
                    }
                    self.review_view(ui);
                }
            }
        });
        if screen == Screen::Main {
            region(ui, panel, |ui| self.settings_panel(ui));
            ui.painter()
                .vline(panel.left() + 0.5, panel.y_range(), line);
        }
        if screen != self.screen()
            || reviews != self.reviews_shown(whole.width())
            || editor != self.review.as_ref().is_some_and(ReviewScreen::in_editor)
        {
            ui.ctx().request_discard("workspace layout changed");
        }
    }

    fn navigation(&mut self, ui: &mut egui::Ui, reviews: bool) {
        let tr = self.tr.clone();
        let p = *Palette::of(ui);
        let rect = ui.max_rect();
        let icon = self.icon.get_or_insert_with(|| {
            let image = image::load_from_memory_with_format(APP_ICON, image::ImageFormat::Png)
                .expect("the bundled icon decodes")
                .resize_exact(80, 80, image::imageops::FilterType::Lanczos3)
                .into_rgba8();
            let pixels = egui::ColorImage::from_rgba_unmultiplied([80, 80], image.as_raw());
            ui.ctx()
                .load_texture("app-icon", pixels, egui::TextureOptions::LINEAR)
        });
        let logo = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 26., rect.center().y),
            egui::Vec2::splat(27.),
        );
        egui::Image::new((icon.id(), logo.size())).paint_at(ui, logo);
        let name = ui.painter().text(
            egui::pos2(logo.right() + 5., rect.center().y - 1.),
            egui::Align2::LEFT_CENTER,
            "CloakFrame",
            style::medium(15.),
            p.text,
        );
        let divider = name.right() + 17.;
        ui.painter().vline(
            divider,
            rect.y_range().shrink(13.),
            egui::Stroke::new(1., p.separator),
        );

        let task = tr.get(if self.board.is_none() {
            "new-task"
        } else {
            "current-task"
        });
        let mut close = false;
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_x_y_ranges(
                    divider + 12.0..=rect.right() - 10.,
                    rect.y_range(),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 4.;
        if navigation_item(&mut row, &task, self.review.is_none(), false, None).clicked()
            && self.review.is_some()
        {
            close = true;
        }
        let n = self.sessions.list.len();
        let shelf = navigation_item(
            &mut row,
            &tr.get("review-library"),
            self.review.is_some(),
            reviews && self.review.is_none(),
            (n > 0).then_some(n),
        );
        if shelf
            .on_hover_text(tr.get(if reviews {
                "hide-reviews"
            } else {
                "show-reviews"
            }))
            .clicked()
        {
            self.reviews_visible = Some(!reviews);
        }
        let mut open_output = false;
        row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = tr.get("settings-title");
            let width = style::text_width(ui, &label) + 46.;
            ui.allocate_ui_with_layout(
                egui::vec2(width, 36.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    let item = style::sidebar_item(ui, false, &label, 36., |ui, p| {
                        ui.spacing_mut().item_spacing.x = 7.;
                        let (icon, _) =
                            ui.allocate_exact_size(egui::Vec2::splat(17.), egui::Sense::hover());
                        icon::settings(ui.painter(), icon, p.body);
                        ui.label(egui::RichText::new(&label).color(p.body));
                    });
                    if item.clicked() {
                        self.command(Command::Settings);
                    }
                },
            );
            let local = tr.get("local-only");
            let pill_width = style::text_width(ui, &local) + 34.;
            if ui.available_width() >= pill_width + 36. {
                ui.add_space(10.);
                let (line, _) = ui.allocate_exact_size(egui::vec2(1., 20.), egui::Sense::hover());
                ui.painter().vline(
                    line.left(),
                    line.y_range(),
                    egui::Stroke::new(1., p.separator),
                );
                ui.add_space(8.);
                let button = privacy_pill(ui, &local).on_hover_text(tr.get("local-hint"));
                let opts = if let Some(screen) = &self.review {
                    screen.review.options.advanced
                } else if let Some(board) = &self.board {
                    board.advanced
                } else {
                    self.settings.advanced
                };
                egui::Popup::menu(&button).show(|ui| {
                    ui.set_max_width(280.);
                    ui.spacing_mut().item_spacing.y = 6.;
                    ui.add(
                        egui::Label::new(egui::RichText::new(tr.get("local-hint")).color(p.body))
                            .wrap(),
                    );
                    ui.separator();
                    let photo_policy = if opts.keep_metadata {
                        if opts.keep_gps {
                            ("gps-kept", p.needs_review)
                        } else {
                            ("metadata-kept", p.needs_review)
                        }
                    } else {
                        ("privacy-metadata-stripped", p.saved)
                    };
                    let audio_policy = if opts.remove_audio {
                        ("audio-removed", p.saved)
                    } else {
                        ("audio-kept", p.needs_review)
                    };
                    for (key, color) in [photo_policy, audio_policy] {
                        ui.horizontal(|ui| {
                            style::status_dot(ui, color);
                            ui.label(egui::RichText::new(tr.get(key)).size(13.).color(p.text));
                        });
                    }
                    ui.add_space(2.);
                    if style::small(ui, &tr.get("privacy-open-output"), false).clicked() {
                        open_output = true;
                    }
                });
            }
        });
        if open_output {
            self.open_settings(Some(super::SettingsTab::Output), ui.ctx());
        }
        if close {
            self.sidebar_act(Some(SidebarAct::Close), ui);
        }
    }

    fn sidebar_list(&mut self, ui: &mut egui::Ui) {
        let p = *Palette::of(ui);
        let tr = &self.tr;
        let mut act = None;
        egui::ScrollArea::vertical()
            .id_salt("sidebar-sessions")
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(12, 16))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let title = tr.get("sessions-title");
                        ui.horizontal(|ui| {
                            ui.add_space(6.);
                            ui.label(
                                egui::RichText::new(&title)
                                    .font(style::medium(14.))
                                    .color(p.text),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if style::icon_button(ui, &tr.get("hide-reviews"), icon::close)
                                        .clicked()
                                    {
                                        self.reviews_visible = Some(false);
                                    }
                                },
                            );
                        });
                        ui.add_space(4.);
                        if let Some(e) = &self.sessions.error {
                            ui.label(egui::RichText::new(e).size(13.).color(p.needs_review));
                        } else if self.sessions.list.is_empty() {
                            ui.label(
                                egui::RichText::new(tr.get("reviews-empty"))
                                    .size(13.)
                                    .color(p.secondary),
                            );
                            return;
                        }
                        ui.spacing_mut().item_spacing.y = 4.;
                        let now = SystemTime::now();
                        let open_review = self.review.as_ref().map(|r| &r.review);
                        a11y::list(ui, &title, |ui| {
                            for saved in &self.sessions.list {
                                let active = open_review.filter(|r| r.id == saved.id);
                                let row = SessionRow::of(saved, active, now, tr);
                                let selected = active.is_some();
                                let response = a11y::item(ui, &row.described, |ui| {
                                    style::sidebar_item(
                                        ui,
                                        selected,
                                        &row.described,
                                        50.0,
                                        |ui, p| {
                                            let count_text = row.count.map(|c| c.to_string());
                                            let count_width = count_text
                                                .as_deref()
                                                .map_or(0.0, |t| style::text_width(ui, t) + 8.0);
                                            let name_width =
                                                (ui.available_width() - count_width).max(24.0);
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(name_width, ui.available_height()),
                                                egui::Layout::top_down(egui::Align::Min),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.y = 0.0;
                                                    ui.add(
                                                        egui::Label::new(sidebar_text(
                                                            &row.name, selected, p,
                                                        ))
                                                        .truncate(),
                                                    );
                                                    if let Some(age) = &row.age {
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(age)
                                                                    .size(12.0)
                                                                    .color(p.secondary),
                                                            )
                                                            .truncate(),
                                                        );
                                                    }
                                                },
                                            );
                                            if let Some(count) = count_text {
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.label(
                                                            egui::RichText::new(count)
                                                                .size(12.0)
                                                                .color(p.secondary),
                                                        );
                                                    },
                                                );
                                            }
                                        },
                                    )
                                });
                                let response = response.on_hover_text(&row.detail);
                                if response.clicked() && row.readable && !selected {
                                    act = Some(SidebarAct::Open(saved.id.clone()));
                                }
                                response.context_menu(|ui| {
                                    if ui
                                        .add_enabled(
                                            !active.is_some_and(|r| r.is_rendering()),
                                            egui::Button::new(tr.get("session-discard")),
                                        )
                                        .clicked()
                                    {
                                        act = Some(SidebarAct::Discard(saved.id.clone()));
                                    }
                                });
                            }
                        });
                    });
            });
        self.sidebar_act(act, ui);
    }

    fn sidebar_act(&mut self, act: Option<SidebarAct>, ui: &egui::Ui) {
        match act {
            None => {}
            Some(SidebarAct::Close) => {
                if self.review_needs_confirm() {
                    self.leaving = Some(LeavingReview::Asking(LeaveReview::Close));
                } else {
                    self.review = None;
                    self.sessions_read = false;
                }
            }
            Some(SidebarAct::Open(id)) => {
                if self.review_needs_confirm() {
                    self.leaving = Some(LeavingReview::Asking(LeaveReview::Open(id)));
                } else {
                    let ctx = ui.ctx().clone();
                    self.open_review(id, None, &ctx);
                }
            }
            Some(SidebarAct::Discard(id)) => self.discarding = Some(id),
        }
    }
}

fn navigation_item(
    ui: &mut egui::Ui,
    text: &str,
    active: bool,
    drawer_open: bool,
    count: Option<usize>,
) -> egui::Response {
    let p = Palette::of(ui);
    let color = if active || drawer_open {
        p.text
    } else {
        p.secondary
    };
    let paint = ui.painter();
    let caption = paint.layout_no_wrap(text.to_owned(), style::medium(13.), color);
    let count = count.map(|n| paint.layout_no_wrap(n.to_string(), style::medium(12.), p.accent));
    let width = caption.size().x + 24. + count.as_ref().map_or(0., |c| c.size().x + 8.);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 29.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            active || drawer_open,
            text,
        )
    });
    let paint = ui.painter();
    if active {
        paint.rect_filled(rect, style::BUTTON_RADIUS, p.sidebar);
    } else if drawer_open {
        paint.rect(
            rect,
            style::BUTTON_RADIUS,
            p.empty,
            egui::Stroke::new(1., p.border),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        paint.rect_filled(rect, style::BUTTON_RADIUS, p.empty);
    }
    paint.galley(
        egui::pos2(rect.left() + 12., rect.center().y - caption.size().y / 2.),
        caption,
        color,
    );
    if let Some(count) = count {
        paint.galley(
            egui::pos2(
                rect.right() - 12. - count.size().x,
                rect.center().y - count.size().y / 2.,
            ),
            count,
            p.accent,
        );
    }
    style::focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn privacy_pill(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = Palette::of(ui);
    let caption = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(13.),
        p.secondary,
    );
    let width = caption.size().x + 32.;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, style::BUTTON_RADIUS, p.empty);
    }
    let shield = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 14., rect.center().y),
        egui::Vec2::splat(15.),
    );
    icon::shield(ui.painter(), shield, p.saved);
    ui.painter().galley(
        egui::pos2(shield.right() + 5., rect.center().y - caption.size().y / 2.),
        caption,
        if response.hovered() {
            p.text
        } else {
            p.secondary
        },
    );
    style::focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
