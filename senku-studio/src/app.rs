//! Application shell: header bar, activity rail, schema drawer, status bar
//! and the sign-in window that hosts the whole workspace.

use crate::session::Session;
use crate::theme;
use crate::views;
use crate::LaunchOptions;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Margin, RichText, Stroke, Vec2,
};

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

impl StudioView {
    /// The label used in the activity rail tooltip.
    pub fn label(self) -> &'static str {
        match self {
            StudioView::Dictionary => "Data dictionary",
            StudioView::Editor => "SQL editor",
            StudioView::ErDiagram => "ER designer",
            StudioView::Algebra => "Relational algebra",
            StudioView::Normalization => "Normalization",
            StudioView::Storage => "Storage & B+tree",
            StudioView::Workbook => "Practical workbook",
        }
    }

    /// The vector icon used in the activity rail.
    pub fn icon(self) -> theme::Icon {
        match self {
            StudioView::Dictionary => theme::Icon::Database,
            StudioView::Editor => theme::Icon::Editor,
            StudioView::ErDiagram => theme::Icon::Diagram,
            StudioView::Algebra => theme::Icon::Algebra,
            StudioView::Normalization => theme::Icon::Normalize,
            StudioView::Storage => theme::Icon::Storage,
            StudioView::Workbook => theme::Icon::Labs,
        }
    }

    /// Every view, in rail order.
    pub fn all() -> [StudioView; 7] {
        [
            StudioView::Dictionary,
            StudioView::Editor,
            StudioView::ErDiagram,
            StudioView::Algebra,
            StudioView::Normalization,
            StudioView::Storage,
            StudioView::Workbook,
        ]
    }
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
    /// Whether the schema drawer is expanded next to the activity rail.
    pub show_schema: bool,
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
            show_schema: true,
        }
    }

    pub fn set_status(&mut self, text: impl Into<String>, kind: StatusKind) {
        self.status = Status {
            text: text.into(),
            kind,
        };
    }

    /// Open the sign-in window, pre-filled with the current user.
    fn open_login(&mut self) {
        self.login.username = self.session.user_name();
        self.login.password.clear();
        self.login.error = None;
        self.show_login = true;
    }

    // -----------------------------------------------------------------
    // Header
    // -----------------------------------------------------------------

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar")
            .exact_height(44.0)
            .frame(Frame::new().fill(theme::SURFACE))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    brand_badge(ui);
                    ui.add_space(10.0);
                    database_pill(ui, &self.session.label());
                    ui.add_space(8.0);

                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Run Query")
                                        .font(theme::body_font())
                                        .size(theme::SIZE_BUTTON)
                                        .color(Color32::from_rgb(4, 20, 18)),
                                )
                                .fill(theme::ACCENT)
                                .stroke(Stroke::new(1.0_f32, theme::ACCENT))
                                .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL)),
                            )
                            .on_hover_text("Execute the active statement (Ctrl+Enter)")
                            .clicked()
                        {
                            self.view = StudioView::Editor;
                            views::editor::run_active(self);
                        }
                        ui.add_space(4.0);
                        ui.label(theme::caption("Ctrl+Enter"));
                        ui.add_space(10.0);
                        theme::toolbar_divider(ui);
                        ui.add_space(10.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Refresh")
                                        .font(theme::body_font())
                                        .size(theme::SIZE_BUTTON)
                                        .color(theme::TEXT),
                                )
                                .fill(theme::CARD_ALT)
                                .stroke(Stroke::new(1.0_f32, theme::BORDER))
                                .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL)),
                            )
                            .clicked()
                        {
                            self.dict.invalidate();
                            views::labs::invalidate(self);
                            self.set_status(
                                "Catalog and storage statistics refreshed",
                                StatusKind::Success,
                            );
                        }
                        ui.add_space(8.0);
                        user_badge(ui, self);
                    });
                });
                let rect = ui.max_rect();
                ui.painter().hline(
                    egui::Rangef::new(rect.left(), rect.right()),
                    rect.bottom(),
                    theme::hairline(),
                );
            });
    }

    // -----------------------------------------------------------------
    // Status bar
    // -----------------------------------------------------------------

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(26.0)
            .frame(Frame::new().fill(theme::SURFACE))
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
                            .font(theme::body_font())
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.label(theme::caption("native GPU · eframe/egui · no server"));
                    });
                });
            });
    }

    // -----------------------------------------------------------------
    // Activity rail
    // -----------------------------------------------------------------

    fn activity_rail(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("activity_rail")
            .exact_width(48.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(6, 10)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let response = theme::rail_item(
                        ui,
                        self.show_schema,
                        theme::Icon::Panel,
                        "Toggle schema drawer",
                    );
                    if response.clicked() {
                        self.show_schema = !self.show_schema;
                    }
                    ui.add_space(10.0);
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(24.0, 1.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::ZERO, theme::BORDER);
                    ui.add_space(8.0);

                    for view in StudioView::all() {
                        let response =
                            theme::rail_item(ui, self.view == view, view.icon(), view.label());
                        if response.clicked() {
                            self.view = view;
                        }
                        ui.add_space(4.0);
                    }
                });
            });
    }

    // -----------------------------------------------------------------
    // Schema drawer
    // -----------------------------------------------------------------

    fn schema_drawer(&mut self, ctx: &egui::Context) {
        if !self.show_schema {
            return;
        }
        egui::SidePanel::left("schema_drawer")
            .resizable(true)
            .default_width(240.0)
            .width_range(200.0..=430.0)
            .frame(
                Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER))
                    .inner_margin(Margin::symmetric(12, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    theme::draw_icon(
                        ui.painter(),
                        theme::Icon::Search,
                        egui::pos2(ui.cursor().min.x + 7.0, ui.cursor().min.y + 10.0),
                        14.0,
                        theme::MUTED,
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.dict.search)
                            .hint_text("Filter schema")
                            .desired_width(f32::INFINITY)
                            .frame(true),
                    );
                });
                ui.add_space(10.0);
                views::dictionary::sidebar(self, ui);
            });
    }

    // -----------------------------------------------------------------
    // Sign-in
    // -----------------------------------------------------------------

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
            .frame(
                theme::card()
                    .fill(theme::SURFACE)
                    .inner_margin(Margin::symmetric(20, 18)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.horizontal(|ui| {
                    theme::draw_icon(
                        ui.painter(),
                        theme::Icon::User,
                        egui::pos2(ui.cursor().min.x + 8.0, ui.cursor().min.y + 10.0),
                        16.0,
                        theme::ACCENT,
                    );
                    ui.add_space(6.0);
                    ui.label(theme::heading("User login switcher"));
                });
                ui.label(theme::muted(
                    "Switch between the DBA and a standard, read-only user.",
                ));
                ui.add_space(14.0);
                egui::Grid::new("login_fields")
                    .num_columns(2)
                    .spacing([14.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(theme::muted("Username"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.login.username)
                                .desired_width(220.0)
                                .frame(true),
                        );
                        ui.end_row();
                        ui.label(theme::muted("Password"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.login.password)
                                .password(true)
                                .desired_width(220.0)
                                .frame(true),
                        );
                        ui.end_row();
                    });
                ui.add_space(10.0);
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
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        theme::draw_icon(
                            ui.painter(),
                            theme::Icon::Warning,
                            egui::pos2(ui.cursor().min.x + 7.0, ui.cursor().min.y + 7.0),
                            14.0,
                            theme::DANGER,
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(error)
                                .font(theme::body_font())
                                .size(12.5)
                                .color(theme::DANGER),
                        );
                    });
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::accent_button("Sign in")).clicked() {
                        submit = true;
                    }
                    if ui.add(theme::subtle_button("Cancel")).clicked() {
                        cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.label(theme::caption("press Enter to sign in"));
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

/// The application brand badge shown at the left of the header.
fn brand_badge(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(24.0, 24.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(7), theme::ACCENT);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "S",
        FontId {
            family: theme::body_font().family,
            size: 14.0,
        },
        Color32::from_rgb(4, 20, 18),
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("SenkuStudio")
                .font(theme::display_font())
                .size(15.0)
                .color(theme::TEXT),
        );
        ui.add_space(6.0);
        ui.label(theme::caption("RDBMS WORKBENCH"));
    });
}

/// The active database pill shown in the header.
fn database_pill(ui: &mut egui::Ui, label: &str) {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId {
            family: theme::body_font().family,
            size: 12.5,
        },
        theme::TEXT,
    );
    let padding = Vec2::new(10.0, 5.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + padding * 2.0, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), theme::CARD_ALT);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, theme::BORDER),
        egui::StrokeKind::Inside,
    );
    theme::draw_icon(
        ui.painter(),
        theme::Icon::Database,
        rect.left_center() + Vec2::new(9.0, 0.0),
        13.0,
        theme::ACCENT,
    );
    ui.painter().galley(
        rect.min + Vec2::new(padding.x + 4.0, padding.y),
        galley,
        theme::TEXT,
    );
}

/// The current user and role badge shown in the header.
fn user_badge(ui: &mut egui::Ui, app: &mut StudioApp) {
    let current = format!("{} · {}", app.session.user_name(), app.session.role());
    let color = if app.session.is_admin() {
        theme::VIOLET
    } else {
        theme::BLUE
    };
    let galley = ui.painter().layout_no_wrap(
        current.clone(),
        FontId {
            family: theme::body_font().family,
            size: 12.5,
        },
        color,
    );
    let padding = Vec2::new(10.0, 5.0);
    let (rect, response) =
        ui.allocate_exact_size(galley.size() + padding * 2.0, egui::Sense::click());
    let fill = if response.hovered() {
        color.gamma_multiply(0.26)
    } else {
        color.gamma_multiply(0.14)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, color.gamma_multiply(0.5)),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(rect.min + padding, galley, color);
    if response.clicked() {
        app.open_login();
    }
    response.on_hover_text("Switch user");
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        views::editor::poll_queries(self);
        if self.session.is_busy() {
            // Keep the spinner and status timer moving while the worker runs.
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        self.top_bar(ctx);
        self.status_bar(ctx);
        self.activity_rail(ctx);
        self.schema_drawer(ctx);
        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin::same(0)))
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
