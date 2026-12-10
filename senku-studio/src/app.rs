//! Application shell: top bar, workspace navigation, status bar and sign-in.

use crate::session::Session;
use crate::theme;
use crate::views;
use crate::LaunchOptions;
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Margin, RichText};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StudioView {
    Dictionary,
    Editor,
    ErDiagram,
    Algebra,
    Normalization,
    Storage,
    Workbook,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Error,
}

pub struct Status {
    pub text: String,
    pub kind: StatusKind,
}

#[derive(Default)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
    pub error: Option<String>,
}

pub struct StudioApp {
    pub session: Session,
    pub view: StudioView,
    pub status: Status,
    pub dict: views::dictionary::DictionaryState,
    pub editor: views::editor::EditorState,
    pub er: views::er::ErState,
    pub algebra: views::algebra::AlgebraState,
    pub norm: views::normalization::NormalizationState,
    pub storage: views::storage::StorageState,
    pub labs: views::labs::LabsState,
    pub login: LoginForm,
    pub show_login: bool,
}

impl StudioApp {
    pub fn new(cc: &eframe::CreationContext<'_>, options: LaunchOptions) -> Self {
        theme::install(&cc.egui_ctx);
        let (session, warning) = Session::bootstrap(&options);
        let status = match warning {
            Some(warning) => Status {
                text: warning,
                kind: StatusKind::Error,
            },
            None => Status {
                text: format!(
                    "Connected to {} · signed in as admin (DBA)",
                    session.label()
                ),
                kind: StatusKind::Info,
            },
        };
        StudioApp {
            session,
            view: StudioView::Dictionary,
            status,
            dict: views::dictionary::DictionaryState::default(),
            editor: views::editor::EditorState::default(),
            er: views::er::ErState::default(),
            algebra: views::algebra::AlgebraState::default(),
            norm: views::normalization::NormalizationState::default(),
            storage: views::storage::StorageState::default(),
            labs: views::labs::LabsState::default(),
            login: LoginForm {
                username: "admin".to_string(),
                password: "admin".to_string(),
                error: None,
            },
            show_login: false,
        }
    }

    pub fn set_status(&mut self, text: impl Into<String>, kind: StatusKind) {
        self.status = Status {
            text: text.into(),
            kind,
        };
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar")
            .exact_height(54.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (logo, _) =
                        ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(logo, egui::CornerRadius::same(8), theme::ACCENT);
                    ui.painter().text(
                        logo.center(),
                        Align2::CENTER_CENTER,
                        "S",
                        FontId::proportional(19.0),
                        Color32::from_rgb(7, 18, 20),
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.add_space(1.0);
                        ui.label(
                            RichText::new("SENKU STUDIO")
                                .size(15.0)
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.label(theme::muted("native SenkuDB workspace"));
                    });
                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(theme::muted("DATABASE"));
                        ui.label(
                            RichText::new(self.session.label())
                                .size(12.5)
                                .color(theme::TEXT),
                        );
                    });
                    ui.add_space(8.0);
                    theme::pill(ui, "IN-PROCESS", theme::VIOLET);

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(theme::subtle_button("Switch user")).clicked() {
                            self.login.username = self.session.user_name();
                            self.login.password.clear();
                            self.login.error = None;
                            self.show_login = true;
                        }
                        ui.add_space(6.0);
                        let users: Vec<String> =
                            self.session.db.catalog.users.keys().cloned().collect();
                        let current =
                            format!("{} · {}", self.session.user_name(), self.session.role());
                        let color = if self.session.is_admin() {
                            theme::VIOLET
                        } else {
                            theme::BLUE
                        };
                        egui::ComboBox::from_id_salt("user_switcher")
                            .selected_text(RichText::new(current).size(12.5).color(color))
                            .width(150.0)
                            .show_ui(ui, |ui| {
                                for user in users {
                                    if ui.selectable_label(false, &user).clicked() {
                                        self.login.username = user;
                                        self.login.password.clear();
                                        self.login.error = None;
                                        self.show_login = true;
                                    }
                                }
                            });
                        ui.add_space(8.0);
                        if ui.add(theme::subtle_button("Refresh")).clicked() {
                            self.dict.invalidate();
                            self.set_status(
                                "Catalog and storage statistics refreshed",
                                StatusKind::Success,
                            );
                        }
                    });
                });
            });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(28.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(Margin::symmetric(14, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let color = match self.status.kind {
                        StatusKind::Info => theme::BLUE,
                        StatusKind::Success => theme::OK,
                        StatusKind::Error => theme::DANGER,
                    };
                    theme::dot(ui, color);
                    ui.label(
                        RichText::new(&self.status.text)
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(theme::muted("native GPU · eframe/egui · no server"));
                    });
                });
            });
    }

    fn side_bar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("workspace_rail")
            .resizable(true)
            .default_width(288.0)
            .width_range(240.0..=430.0)
            .frame(theme::panel_frame())
            .show(ctx, |ui| {
                theme::section(ui, "Workspace");
                ui.add_space(4.0);
                let response = theme::nav_item(
                    ui,
                    self.view == StudioView::Dictionary,
                    "Data Dictionary",
                    "SYS",
                );
                if response.clicked() {
                    self.view = StudioView::Dictionary;
                }
                let response =
                    theme::nav_item(ui, self.view == StudioView::Editor, "SQL Editor", "CSV");
                if response.clicked() {
                    self.view = StudioView::Editor;
                }
                let response =
                    theme::nav_item(ui, self.view == StudioView::ErDiagram, "ER Designer", "ERD");
                if response.clicked() {
                    self.view = StudioView::ErDiagram;
                }
                let response = theme::nav_item(
                    ui,
                    self.view == StudioView::Algebra,
                    "Algebra & Calculus",
                    "RA",
                );
                if response.clicked() {
                    self.view = StudioView::Algebra;
                }
                let response = theme::nav_item(
                    ui,
                    self.view == StudioView::Normalization,
                    "Normalization",
                    "NF",
                );
                if response.clicked() {
                    self.view = StudioView::Normalization;
                }
                let response = theme::nav_item(
                    ui,
                    self.view == StudioView::Storage,
                    "Storage & B+Tree",
                    "BT",
                );
                if response.clicked() {
                    self.view = StudioView::Storage;
                }
                let response = theme::nav_item(
                    ui,
                    self.view == StudioView::Workbook,
                    "Practical Workbook",
                    "14",
                );
                if response.clicked() {
                    self.view = StudioView::Workbook;
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                views::dictionary::sidebar(self, ui);
            });
    }

    fn login_window(&mut self, ctx: &egui::Context) {
        if !self.show_login {
            return;
        }
        let mut open = self.show_login;
        let mut submit = false;
        let mut cancel = false;
        egui::Window::new("Sign in to SenkuDB")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .frame(theme::card().fill(theme::PANEL))
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.label(theme::heading("User login switcher"));
                ui.label(theme::muted(
                    "Switch between the DBA and a standard, read-only user.",
                ));
                ui.add_space(10.0);
                egui::Grid::new("login_fields")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(theme::muted("Username"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.login.username)
                                .desired_width(200.0),
                        );
                        ui.end_row();
                        ui.label(theme::muted("Password"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.login.password)
                                .password(true)
                                .desired_width(200.0),
                        );
                        ui.end_row();
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(theme::muted("Demo accounts"));
                    if ui
                        .add(theme::subtle_button("admin / admin · DBA"))
                        .clicked()
                    {
                        self.login.username = "admin".to_string();
                        self.login.password = "admin".to_string();
                    }
                    if ui
                        .add(theme::subtle_button("alice / alice · user"))
                        .clicked()
                    {
                        self.login.username = "alice".to_string();
                        self.login.password = "alice".to_string();
                    }
                });
                if let Some(error) = &self.login.error {
                    ui.add_space(6.0);
                    ui.colored_label(theme::DANGER, error);
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::accent_button("Sign in")).clicked() {
                        submit = true;
                    }
                    if ui.add(theme::subtle_button("Cancel")).clicked() {
                        cancel = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(theme::muted("press Enter to sign in"));
                    });
                });
                if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
            });
        if cancel {
            open = false;
        }
        self.show_login = open;
        if submit {
            let username = self.login.username.clone();
            let password = self.login.password.clone();
            match self.session.sign_in(&username, &password) {
                Ok(()) => {
                    let role = self.session.role();
                    self.set_status(
                        format!("Signed in as {username} ({role})"),
                        StatusKind::Success,
                    );
                    self.login.error = None;
                    self.login.password.clear();
                    self.show_login = false;
                    self.dict.invalidate();
                }
                Err(err) => {
                    self.login.error = Some(err.to_string());
                    self.show_login = true;
                }
            }
        }
    }
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.top_bar(ctx);
        self.status_bar(ctx);
        self.side_bar(ctx);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| match self.view {
                StudioView::Dictionary => views::dictionary::central(self, ui),
                StudioView::Editor => views::editor::central(self, ui),
                StudioView::ErDiagram => views::er::central(self, ui),
                StudioView::Algebra => views::algebra::central(self, ui),
                StudioView::Normalization => views::normalization::central(self, ui),
                StudioView::Storage => views::storage::central(self, ui),
                StudioView::Workbook => views::labs::central(self, ui),
            });
        views::editor::keyboard_shortcuts(self, ctx);
        self.login_window(ctx);
    }
}
