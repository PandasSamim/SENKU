//! Multi-tab SQL query editor: syntax-highlighted code surface with a line
//! gutter, execution timing, sticky-header result grid and the CSV/XLSX bridge.

use crate::app::{StatusKind, StudioApp};
use crate::theme;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Rect, RichText, Sense,
    Stroke, Ui, Vec2,
};
use senkudb_core::executor::QueryResult;
use senkudb_core::value::Value;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone)]
pub struct EditorTab {
    pub title: String,
    pub sql: String,
    pub result: Option<TabResult>,
    pub dirty: bool,
    /// A background worker is currently executing this tab.
    pub running: bool,
}

#[derive(Clone)]
pub struct TabResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub message: String,
    pub elapsed_us: u128,
    pub error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortState {
    None,
    Asc(usize),
    Desc(usize),
}

pub struct EditorState {
    pub tabs: Vec<EditorTab>,
    pub active: usize,
    pub sort: SortState,
    pub show_import: bool,
    pub import_path: String,
    pub import_table: String,
    pub import_error: Option<String>,
    pub export_path: String,
    pub show_export: bool,
    pub csv_preview: Vec<(String, Vec<Vec<String>>)>,
    /// Fraction of the workspace height used by the code surface.
    pub split: f32,
}

impl Default for EditorState {
    fn default() -> Self {
        EditorState {
            tabs: vec![EditorTab {
                title: "Query 1".to_string(),
                sql: "SELECT * FROM students ORDER BY student_id;".to_string(),
                result: None,
                dirty: false,
                running: false,
            }],
            active: 0,
            sort: SortState::None,
            show_import: false,
            import_path: String::new(),
            import_table: String::new(),
            import_error: None,
            csv_preview: Vec::new(),
            export_path: String::new(),
            show_export: false,
            split: 0.4,
        }
    }
}

impl EditorState {
    pub fn invalidate(&mut self) {
        for tab in &mut self.tabs {
            tab.result = None;
        }
        self.sort = SortState::None;
    }

    fn active_tab(&mut self) -> &mut EditorTab {
        let index = self.active.min(self.tabs.len().saturating_sub(1));
        &mut self.tabs[index]
    }
}

// ---------------------------------------------------------------------------
// Syntax highlighting
// ---------------------------------------------------------------------------

const KEYWORDS: &[&str] = &[
    "SELECT",
    "FROM",
    "WHERE",
    "INSERT",
    "INTO",
    "VALUES",
    "UPDATE",
    "SET",
    "DELETE",
    "CREATE",
    "TABLE",
    "VIEW",
    "INDEX",
    "DROP",
    "ALTER",
    "ADD",
    "PRIMARY",
    "KEY",
    "FOREIGN",
    "REFERENCES",
    "UNIQUE",
    "NOT",
    "NULL",
    "CHECK",
    "DEFAULT",
    "ORDER",
    "BY",
    "GROUP",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "JOIN",
    "INNER",
    "LEFT",
    "RIGHT",
    "FULL",
    "OUTER",
    "ON",
    "AS",
    "AND",
    "OR",
    "IN",
    "IS",
    "LIKE",
    "BETWEEN",
    "DISTINCT",
    "UNION",
    "EXCEPT",
    "MINUS",
    "INTERSECT",
    "CASE",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "WITH",
    "EXPLAIN",
    "ASC",
    "DESC",
    "GRANT",
    "REVOKE",
    "TO",
    "CASCADE",
];

const FUNCTIONS: &[&str] = &[
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "SUBSTR",
    "SUBSTRING",
    "UPPER",
    "LOWER",
    "LENGTH",
    "TRIM",
    "COALESCE",
    "CAST",
    "ABS",
    "ROUND",
];

const TYPES: &[&str] = &[
    "INT",
    "INTEGER",
    "BIGINT",
    "SMALLINT",
    "FLOAT",
    "REAL",
    "DOUBLE",
    "DECIMAL",
    "NUMERIC",
    "VARCHAR",
    "CHAR",
    "TEXT",
    "BOOLEAN",
    "BOOL",
    "DATE",
    "TIMESTAMP",
    "BLOB",
];

const COLOR_PUNCT: Color32 = Color32::from_rgb(110, 118, 129);
const COLOR_COMMENT: Color32 = Color32::from_rgb(110, 118, 129);
const COLOR_STRING: Color32 = Color32::from_rgb(126, 216, 143);
const COLOR_NUMBER: Color32 = Color32::from_rgb(227, 179, 65);

fn classify(word: &str) -> Color32 {
    let upper = word.to_ascii_uppercase();
    if FUNCTIONS.contains(&upper.as_str()) {
        theme::VIOLET
    } else if TYPES.contains(&upper.as_str()) {
        theme::BLUE
    } else if KEYWORDS.contains(&upper.as_str()) {
        theme::ACCENT
    } else {
        theme::TEXT
    }
}

fn append(job: &mut egui::text::LayoutJob, text: &str, font: &FontId, color: Color32) {
    job.append(
        text,
        0.0,
        egui::text::TextFormat {
            font_id: font.clone(),
            color,
            ..Default::default()
        },
    );
}

/// Tokenise SQL into a coloured layout job. Every byte of the input is emitted
/// exactly once so that the galley stays in sync with the editable buffer.
fn highlight_job(text: &str, font: &FontId, wrap_width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;

    let mut index = 0usize;
    while index < text.len() {
        let rest = &text[index..];
        let ch = rest.chars().next().unwrap();

        if ch.is_whitespace() {
            let len = ch.len_utf8();
            append(&mut job, &text[index..index + len], font, theme::TEXT);
            index += len;
            continue;
        }
        if rest.starts_with("--") {
            let end = rest.find('\n').unwrap_or(rest.len());
            append(&mut job, &rest[..end], font, COLOR_COMMENT);
            index += end;
            continue;
        }
        if ch == '\'' {
            let mut end = rest.len();
            let mut escaped = false;
            for (offset, inner) in rest.char_indices().skip(1) {
                if escaped {
                    escaped = false;
                    continue;
                }
                if inner == '\\' {
                    escaped = true;
                    continue;
                }
                if inner == '\'' {
                    end = offset + 1;
                    break;
                }
            }
            append(&mut job, &rest[..end], font, COLOR_STRING);
            index += end;
            continue;
        }
        if ch.is_ascii_digit() {
            let len: usize = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .map(char::len_utf8)
                .sum();
            append(&mut job, &rest[..len], font, COLOR_NUMBER);
            index += len;
            continue;
        }
        if ch.is_alphanumeric() || ch == '_' {
            let len: usize = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .map(char::len_utf8)
                .sum();
            let word = &rest[..len];
            append(&mut job, word, font, classify(word));
            index += len;
            continue;
        }
        let len = ch.len_utf8();
        append(&mut job, &rest[..len], font, COLOR_PUNCT);
        index += len;
    }
    job
}

// ---------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------

pub fn central(app: &mut StudioApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    egui::Frame::new()
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            header(app, ui);
            ui.add_space(10.0);
            tab_bar(app, ui);
            ui.add_space(8.0);

            let total = ui.available_height();
            let top = (total * app.editor.split).clamp(150.0, total - 140.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), top),
                Layout::top_down(Align::Min),
                |ui| {
                    editor_panel(app, ui, top);
                },
            );
            theme::split_handle(ui, &mut app.editor.split);
            result_panel(app, ui);
        });

    import_dialog(app, &ctx);
    export_dialog(app, &ctx);
}

fn header(app: &mut StudioApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.add_space(2.0);
            ui.label(theme::title("SQL Query Editor"));
            ui.label(theme::muted(
                "Multi-tab workspace · Ctrl+Enter executes · results are sortable · CSV / XLSX bridge",
            ));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(theme::accent_button("Run  (Ctrl+Enter)"))
                .clicked()
            {
                run_active(app);
            }
            ui.add_space(4.0);
            if theme::icon_button(ui, theme::Icon::Close, "Clear results").clicked() {
                app.editor.invalidate();
                app.set_status("Result grids cleared", StatusKind::Info);
            }
            ui.add_space(4.0);
            if ui
                .add(theme::subtle_button("Export CSV / XLSX"))
                .clicked()
            {
                app.editor.show_export = true;
            }
            ui.add_space(4.0);
            if ui
                .add(theme::subtle_button("Import CSV / XLSX"))
                .clicked()
            {
                app.editor.show_import = true;
                app.editor.import_error = None;
            }
        });
    });
}

// ---------------------------------------------------------------------------
// Query tabs
// ---------------------------------------------------------------------------

fn tab_bar(app: &mut StudioApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        let count = app.editor.tabs.len();
        for index in 0..count {
            let title = app.editor.tabs[index].title.clone();
            let dirty = app.editor.tabs[index].dirty;
            let selected = index == app.editor.active;
            let response = tab_chip(ui, &title, dirty, selected);
            if response.clicked() {
                app.editor.active = index;
                app.editor.sort = SortState::None;
            }
            if response.middle_clicked() && count > 1 {
                app.editor.tabs.remove(index);
                app.editor.active = app.editor.active.min(app.editor.tabs.len() - 1);
                break;
            }
        }
        if theme::icon_button(ui, theme::Icon::Plus, "New query tab").clicked() {
            let number = app.editor.tabs.len() + 1;
            app.editor.tabs.push(EditorTab {
                title: format!("Query {number}"),
                sql: String::new(),
                result: None,
                dirty: false,
                running: false,
            });
            app.editor.active = app.editor.tabs.len() - 1;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let open = app.editor.tabs.len();
            ui.label(theme::caption(format!("{open} open")));
        });
    });
}

fn tab_chip(ui: &mut Ui, title: &str, dirty: bool, selected: bool) -> egui::Response {
    let font = FontId {
        family: theme::body_font().family,
        size: 12.5,
    };
    let label = if dirty {
        format!("{title} •")
    } else {
        title.to_string()
    };
    let galley = ui.painter().layout_no_wrap(
        label,
        font,
        if selected { theme::TEXT } else { theme::MUTED },
    );
    let width = galley.size().x + 54.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());

    let painter = ui.painter();
    let fill = if selected {
        theme::CARD_ALT
    } else if response.hovered() {
        theme::CARD
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(6), fill);
    }
    if selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(rect.left() + 8.0, rect.bottom() - 2.0),
                Vec2::new(rect.width() - 16.0, 2.0),
            ),
            CornerRadius::same(1),
            theme::ACCENT,
        );
    }
    painter.galley(
        egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y * 0.5),
        galley,
        theme::TEXT,
    );
    let close_center = egui::pos2(rect.right() - 14.0, rect.center().y);
    theme::draw_icon(
        painter,
        theme::Icon::Close,
        close_center,
        9.0,
        if response.hovered() {
            theme::TEXT
        } else {
            theme::MUTED
        },
    );
    response
}

// ---------------------------------------------------------------------------
// Code surface
// ---------------------------------------------------------------------------

fn editor_panel(app: &mut StudioApp, ui: &mut Ui, height: f32) {
    theme::code_frame().show(ui, |ui| {
        ui.set_min_height(height - 18.0);
        ui.horizontal(|ui| {
            theme::section(ui, "SQL");
            ui.add_space(6.0);
            let tab = &app.editor.tabs[app.editor.active.min(app.editor.tabs.len() - 1)];
            ui.label(theme::caption(format!("· {}", tab.title)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::caption("Ctrl+Enter = run"));
            });
        });
        ui.add_space(6.0);
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme::BORDER);
        ui.add_space(6.0);

        let gutter = 40.0;
        let total_width = ui.available_width();
        let body_height = (height - 52.0).max(60.0);
        let font = ui
            .style()
            .text_styles
            .get(&egui::TextStyle::Monospace)
            .cloned()
            .unwrap_or_else(theme::mono_font);
        let row_height = ui.fonts(|f| f.row_height(&font));

        let tab_index = app.editor.active.min(app.editor.tabs.len() - 1);
        let mut sql = app.editor.tabs[tab_index].sql.clone();
        let editor_width = (total_width - gutter - 8.0).max(80.0);
        let line_count = sql.lines().count().max(1);
        let probe = ui.fonts(|f| f.layout_job(highlight_job(&sql, &font, editor_width)));
        let mut content_height = probe.size().y.max(line_count as f32 * row_height);
        content_height = content_height.max(body_height);

        egui::ScrollArea::vertical()
            .id_salt("sql_code_scroll")
            .auto_shrink([false, false])
            .max_height(body_height)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    // Line-number gutter.
                    let (gutter_rect, _) =
                        ui.allocate_exact_size(Vec2::new(gutter, content_height), Sense::hover());
                    let painter = ui.painter().with_clip_rect(gutter_rect);
                    let mut line = 1usize;
                    for (row_index, row) in probe.rows.iter().enumerate() {
                        let y = gutter_rect.top() + row.rect.center().y;
                        painter.text(
                            egui::pos2(gutter_rect.right() - 10.0, y),
                            Align2::RIGHT_CENTER,
                            line.to_string(),
                            font.clone(),
                            Color32::from_rgb(84, 94, 108),
                        );
                        if row.ends_with_newline {
                            line += 1;
                        }
                        let _ = row_index;
                    }

                    // Editable highlighted code.
                    let mut layouter = |ui: &Ui, text: &str, wrap_width: f32| {
                        let job = highlight_job(text, &font, wrap_width);
                        ui.fonts(|f| f.layout_job(job))
                    };
                    let response = egui::TextEdit::multiline(&mut sql)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY)
                        .desired_rows(line_count)
                        .margin(Margin::ZERO)
                        .frame(false)
                        .layouter(&mut layouter)
                        .show(ui);
                    if response.response.changed() {
                        let tab = app.editor.active_tab();
                        tab.sql = sql;
                        tab.dirty = true;
                    }
                });
            });
    });
}

// ---------------------------------------------------------------------------
// Result grid
// ---------------------------------------------------------------------------

fn result_panel(app: &mut StudioApp, ui: &mut Ui) {
    let index = app
        .editor
        .active
        .min(app.editor.tabs.len().saturating_sub(1));
    let taken = app
        .editor
        .tabs
        .get_mut(index)
        .and_then(|tab| tab.result.take());
    let running = app
        .editor
        .tabs
        .get(index)
        .map(|tab| tab.running)
        .unwrap_or(false);
    let Some(mut result) = taken else {
        theme::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                theme::section(ui, "Result");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::caption(if running {
                        "running on worker…"
                    } else {
                        "no result set yet"
                    }));
                });
            });
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                ui.add_space(14.0);
                theme::draw_icon(
                    ui.painter(),
                    theme::Icon::Terminal,
                    egui::pos2(
                        ui.cursor().min.x + ui.available_width() * 0.5,
                        ui.cursor().min.y + 8.0,
                    ),
                    22.0,
                    theme::MUTED.gamma_multiply(0.7),
                );
                ui.add_space(18.0);
                ui.label(theme::muted(if running {
                    "The engine is executing this statement in the background."
                } else {
                    "Run a statement to see its rows here."
                }));
                ui.add_space(14.0);
            });
        });
        return;
    };

    theme::card().show(ui, |ui| {
        // Result toolbar.
        ui.horizontal(|ui| {
            theme::section(ui, "Result");
            ui.add_space(6.0);
            if let Some(error) = &result.error {
                theme::badge(ui, "ERROR", theme::DANGER);
                ui.label(
                    RichText::new(error)
                        .font(theme::mono_font())
                        .size(12.0)
                        .color(theme::DANGER),
                );
            } else if result.columns.is_empty() {
                theme::badge(ui, "OK", theme::OK);
                ui.label(theme::muted(&result.message));
            } else {
                theme::badge(ui, &format!("{} ROWS", result.rows.len()), theme::ACCENT);
                ui.add_space(4.0);
                theme::badge(
                    ui,
                    &format!("{:.2} MS", result.elapsed_us as f64 / 1000.0),
                    theme::BLUE,
                );
                ui.add_space(4.0);
                ui.label(theme::caption(format!(
                    "{} column(s)",
                    result.columns.len()
                )));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(theme::subtle_button("XLSX")).clicked() {
                    app.editor.export_path = "result.xlsx".to_string();
                    app.editor.show_export = true;
                }
                if ui.add(theme::subtle_button("CSV")).clicked() {
                    app.editor.export_path = "result.csv".to_string();
                    app.editor.show_export = true;
                }
                ui.add_space(4.0);
                ui.label(theme::caption("export"));
            });
        });
        ui.add_space(6.0);
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme::BORDER);
        ui.add_space(6.0);

        if result.error.is_some() || result.columns.is_empty() {
            return;
        }
        sortable_grid(app, ui, &mut result);
    });

    if let Some(tab) = app.editor.tabs.get_mut(index) {
        tab.result = Some(result);
    }
}

fn column_widths(columns: &[String], rows: &[Vec<Value>]) -> Vec<f32> {
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            let header = column.chars().count() as f32 * 7.4 + 34.0;
            let widest = rows
                .iter()
                .take(200)
                .map(|row| {
                    row.get(index)
                        .map(|value| value.to_string().chars().count() as f32 * 7.2)
                        .unwrap_or(0.0)
                })
                .fold(0.0_f32, f32::max);
            header.max(widest + 20.0).clamp(88.0, 320.0)
        })
        .collect()
}

fn sortable_grid(app: &mut StudioApp, ui: &mut Ui, result: &mut TabResult) {
    let mut widths = column_widths(&result.columns, &result.rows);
    let natural: f32 = widths.iter().sum();
    let available = ui.available_width() - 6.0;
    if natural < available {
        let extra = (available - natural) / widths.len() as f32;
        for width in &mut widths {
            *width += extra;
        }
    }
    let total: f32 = widths.iter().sum();
    let header_height = 30.0;
    let row_height = 26.0;

    egui::ScrollArea::horizontal()
        .id_salt("result_horizontal")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_min_width(total);
            // Sticky header.
            let (header_rect, _) =
                ui.allocate_exact_size(Vec2::new(total, header_height), Sense::hover());
            ui.painter()
                .rect_filled(header_rect, CornerRadius::same(5), theme::CARD_ALT);
            let mut x = header_rect.left();
            for (index, column) in result.columns.iter().enumerate() {
                let width = widths[index];
                let cell = Rect::from_min_size(
                    egui::pos2(x, header_rect.top()),
                    Vec2::new(width, header_height),
                );
                let arrow = match app.editor.sort {
                    SortState::Asc(c) if c == index => " ▲",
                    SortState::Desc(c) if c == index => " ▼",
                    _ => "",
                };
                let active =
                    matches!(app.editor.sort, SortState::Asc(c) | SortState::Desc(c) if c == index);
                let painter = ui.painter().with_clip_rect(cell.shrink(4.0));
                painter.text(
                    egui::pos2(cell.left() + 9.0, cell.center().y),
                    Align2::LEFT_CENTER,
                    format!("{column}{arrow}"),
                    FontId {
                        family: theme::body_font().family,
                        size: 11.5,
                    },
                    if active { theme::ACCENT } else { theme::TEXT },
                );
                let response = ui.interact(cell, ui.id().with(("head", index)), Sense::click());
                if response.clicked() {
                    app.editor.sort = match app.editor.sort {
                        SortState::Asc(c) if c == index => SortState::Desc(index),
                        SortState::Desc(c) if c == index => SortState::None,
                        _ => SortState::Asc(index),
                    };
                    let order = match app.editor.sort {
                        SortState::Asc(column) => Some((column, true)),
                        SortState::Desc(column) => Some((column, false)),
                        SortState::None => None,
                    };
                    if let Some((column, ascending)) = order {
                        result.rows.sort_by(|a, b| {
                            let ordering = compare_values(
                                a.get(column).unwrap_or(&Value::Null),
                                b.get(column).unwrap_or(&Value::Null),
                            );
                            if ascending {
                                ordering
                            } else {
                                ordering.reverse()
                            }
                        });
                    }
                }
                response.on_hover_text("Click to sort");
                if index + 1 < result.columns.len() {
                    x += width;
                    ui.painter().vline(
                        x,
                        egui::Rangef::new(cell.top() + 6.0, cell.bottom() - 6.0),
                        Stroke::new(1.0_f32, theme::BORDER),
                    );
                } else {
                    x += width;
                }
            }
            ui.painter().hline(
                egui::Rangef::new(header_rect.left(), header_rect.right()),
                header_rect.bottom(),
                Stroke::new(1.0_f32, theme::BORDER),
            );

            // Body: egui only paints the visible row range, so a 100k-row
            // result scrolls at frame rate without walking the whole buffer.
            let body_height = ui.available_height().max(row_height * 4.0);
            egui::ScrollArea::vertical()
                .id_salt("result_vertical")
                .max_height(body_height)
                .auto_shrink([false, false])
                .show_rows(ui, row_height, result.rows.len(), |ui, range| {
                    ui.set_min_width(total);
                    for row_index in range {
                        let row = &result.rows[row_index];
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(total, row_height), Sense::hover());
                        if row_index % 2 == 1 {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::ZERO,
                                Color32::from_rgb(255, 255, 255).gamma_multiply(0.022),
                            );
                        }
                        ui.painter().hline(
                            egui::Rangef::new(rect.left(), rect.right()),
                            rect.bottom(),
                            Stroke::new(1.0_f32, theme::BORDER.gamma_multiply(0.35)),
                        );
                        let mut x = rect.left();
                        for (column_index, value) in row.iter().enumerate() {
                            let width = widths[column_index];
                            let cell = Rect::from_min_size(
                                egui::pos2(x, rect.top()),
                                Vec2::new(width, row_height),
                            );
                            let painter = ui
                                .painter()
                                .with_clip_rect(cell.shrink2(Vec2::new(7.0, 0.0)));
                            let (text, color) = match value {
                                Value::Null => {
                                    ("NULL".to_string(), theme::MUTED.gamma_multiply(0.8))
                                }
                                Value::Int(v) => (v.to_string(), Color32::from_rgb(121, 192, 255)),
                                Value::Float(v) => {
                                    (format!("{v}"), Color32::from_rgb(121, 192, 255))
                                }
                                Value::Bool(v) => (v.to_string(), theme::AMBER),
                                Value::Text(v) => (v.clone(), theme::TEXT),
                            };
                            painter.text(
                                egui::pos2(cell.left() + 9.0, cell.center().y),
                                Align2::LEFT_CENTER,
                                text,
                                theme::mono_font(),
                                color,
                            );
                            x += width;
                        }
                    }
                });
        });
}

fn compare_values(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Less,
        (_, Value::Null) => Ordering::Greater,
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Value::Int(x), Value::Float(y)) => (*x as f64).partial_cmp(y).unwrap_or(Ordering::Equal),
        (Value::Float(x), Value::Int(y)) => x.partial_cmp(&(*y as f64)).unwrap_or(Ordering::Equal),
        (Value::Text(x), Value::Text(y)) => x.cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => format!("{a}").cmp(&format!("{b}")),
    }
}

// ---------------------------------------------------------------------------
// Execution
// ---------------------------------------------------------------------------

/// Execute the active tab (also called from the header run button).
///
/// Ordinary statements run on a background worker so the UI keeps painting;
/// session-state statements (`USE`, transaction control) stay synchronous
/// because they must apply to the session itself.
pub fn run_active(app: &mut StudioApp) {
    if app.session.is_busy() {
        app.set_status("A query is already running", StatusKind::Info);
        return;
    }
    let sql = app.editor.active_tab().sql.clone();
    if sql.trim().is_empty() {
        app.set_status("Nothing to run: the editor is empty", StatusKind::Error);
        return;
    }
    let tab = app.editor.active;
    if app.editor.tabs.get_mut(tab).is_some() {
        app.editor.tabs[tab].dirty = false;
        app.editor.tabs[tab].running = true;
    }
    if needs_session_thread(&sql) {
        let started = Instant::now();
        let outcome = app.session.execute(&sql);
        let elapsed_us = started.elapsed().as_micros();
        finish_tab(app, tab, outcome, elapsed_us);
        return;
    }
    match app.session.start_query(sql, tab) {
        Ok(()) => {
            app.set_status("Running query on the background worker…", StatusKind::Info);
        }
        Err(err) => {
            if let Some(tab) = app.editor.tabs.get_mut(tab) {
                tab.running = false;
            }
            app.set_status(format!("Query failed: {err}"), StatusKind::Error);
        }
    }
}

/// Poll the worker and commit its result into the requesting tab.
pub fn poll_queries(app: &mut StudioApp) {
    let Some(outcome) = app.session.poll_query() else {
        return;
    };
    finish_tab(app, outcome.tab, outcome.results, outcome.elapsed_us);
}

fn finish_tab(
    app: &mut StudioApp,
    tab_index: usize,
    outcome: anyhow::Result<Vec<QueryResult>>,
    elapsed_us: u128,
) {
    let Some(tab) = app.editor.tabs.get_mut(tab_index) else {
        return;
    };
    tab.running = false;
    tab.dirty = false;
    match outcome {
        Ok(results) => {
            let mut columns = Vec::new();
            let mut rows = Vec::new();
            let mut message = String::new();
            for result in results {
                match result {
                    QueryResult::Rows {
                        columns: cols,
                        rows: data,
                        message: msg,
                    } => {
                        if columns.is_empty() {
                            columns = cols;
                            rows = data;
                        } else {
                            rows.extend(data);
                        }
                        message = msg;
                    }
                    QueryResult::Command { message: msg, .. } => message = msg,
                }
            }
            tab.result = Some(TabResult {
                columns,
                rows,
                message,
                elapsed_us,
                error: None,
            });
            app.editor.sort = SortState::None;
            app.set_status(
                format!("Query finished in {:.2} ms", elapsed_us as f64 / 1000.0),
                StatusKind::Success,
            );
        }
        Err(err) => {
            tab.result = Some(TabResult {
                columns: Vec::new(),
                rows: Vec::new(),
                message: String::new(),
                elapsed_us,
                error: Some(err.to_string()),
            });
            app.set_status(format!("Query failed: {err}"), StatusKind::Error);
        }
    }
}

/// Statements that must mutate the live session rather than a worker copy.
fn needs_session_thread(sql: &str) -> bool {
    let first = sql
        .trim_start()
        .split(|c: char| c.is_whitespace() || c == ';')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        first.as_str(),
        "use" | "begin" | "start" | "commit" | "rollback" | "savepoint" | "release"
    )
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

fn import_dialog(app: &mut StudioApp, ctx: &egui::Context) {
    if !app.editor.show_import {
        return;
    }
    let mut open = true;
    let mut confirmed = false;
    let mut cancelled = false;
    egui::Window::new("Import spreadsheet into a table")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(560.0)
        .frame(theme::card().fill(theme::SURFACE))
        .show(ctx, |ui| {
            ui.label(theme::muted(
                "CSV, XLSX and ODS files are read with calamine; the first row is treated as \
                 the header and rows are inserted with an INSERT statement.",
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(theme::muted("File"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.editor.import_path)
                        .hint_text("C:\\path\\students.csv")
                        .desired_width(f32::INFINITY)
                        .frame(true),
                );
            });
            ui.horizontal(|ui| {
                ui.label(theme::muted("Target table"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.editor.import_table)
                        .hint_text("students")
                        .desired_width(220.0)
                        .frame(true),
                );
            });
            ui.add_space(6.0);
            if let Some(error) = &app.editor.import_error {
                ui.colored_label(theme::DANGER, error);
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(theme::accent_button("Import")).clicked() {
                    confirmed = true;
                }
                if ui.add(theme::subtle_button("Cancel")).clicked() {
                    cancelled = true;
                }
            });
        });
    if cancelled {
        open = false;
    }
    if confirmed {
        match run_import(app) {
            Ok(message) => {
                open = false;
                app.set_status(message, StatusKind::Success);
            }
            Err(err) => {
                app.editor.import_error = Some(err.to_string());
                open = true;
            }
        }
    }
    app.editor.show_import = open;
}

fn run_import(app: &mut StudioApp) -> Result<String, String> {
    let path = PathBuf::from(app.editor.import_path.trim());
    if path.as_os_str().is_empty() {
        return Err("choose a file to import".into());
    }
    let table = app.editor.import_table.trim().to_ascii_lowercase();
    if table.is_empty() {
        return Err("name the target table".into());
    }
    let inserted =
        import_sheet(&mut app.session.db, &path, &table).map_err(|err| err.to_string())?;
    app.editor.invalidate();
    Ok(format!(
        "Imported {inserted} row(s) from {} into {table}",
        path.display()
    ))
}

/// Import the first sheet of a CSV/XLSX/ODS file into a table.
pub fn import_sheet(
    db: &mut senkudb_core::executor::Database,
    path: &PathBuf,
    table: &str,
) -> Result<usize, String> {
    let sheets = read_spreadsheet(path).map_err(|err| err.to_string())?;
    if sheets.is_empty() {
        return Err("the file contains no sheets".into());
    }
    let (columns, rows) = &sheets[0];
    if columns.is_empty() {
        return Err("the sheet has no header row".into());
    }
    let column_list = columns.join(", ");
    let mut inserted = 0usize;
    for row in rows {
        let values: Vec<String> = row
            .iter()
            .map(|cell| {
                if cell.trim().is_empty() {
                    "NULL".to_string()
                } else {
                    format!("'{}'", cell.replace('\'', "''"))
                }
            })
            .collect();
        let statement = format!(
            "INSERT INTO {table} ({column_list}) VALUES ({})",
            values.join(", ")
        );
        db.execute(&statement).map_err(|err| err.to_string())?;
        inserted += 1;
    }
    Ok(inserted)
}

/// Header and rows of a parsed spreadsheet sheet.
pub type SheetRows = Vec<(Vec<String>, Vec<Vec<String>>)>;

/// Read a CSV/XLSX/ODS file into `(header, rows)` pairs.
pub fn read_spreadsheet(path: &PathBuf) -> Result<SheetRows, anyhow::Error> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if extension == "csv" || extension == "txt" || extension == "tsv" {
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(if extension == "tsv" { b'\t' } else { b',' })
            .flexible(true)
            .from_path(path)?;
        let headers = reader
            .headers()?
            .iter()
            .map(|h| h.trim().to_string())
            .collect::<Vec<String>>();
        let mut rows = Vec::new();
        for record in reader.records() {
            let record = record.map_err(|err| anyhow::anyhow!("{err}"))?;
            rows.push(
                record
                    .iter()
                    .map(|c| c.trim().to_string())
                    .collect::<Vec<String>>(),
            );
        }
        return Ok(vec![(headers, rows)]);
    }
    use calamine::Reader;
    let mut workbook = calamine::open_workbook_auto(path)?;
    let sheet = workbook
        .sheet_names()
        .first()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("workbook has no sheets"))?;
    let data = workbook
        .worksheet_range(&sheet)
        .map_err(|err| anyhow::anyhow!("cannot read sheet '{sheet}': {err:?}"))?;
    let mut rows: Vec<Vec<String>> = data
        .rows()
        .map(|row| {
            row.iter()
                .map(|cell| cell.to_string().trim().to_string())
                .collect()
        })
        .collect();
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let headers = rows.remove(0);
    Ok(vec![(headers, rows)])
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

fn export_dialog(app: &mut StudioApp, ctx: &egui::Context) {
    if !app.editor.show_export {
        return;
    }
    let mut open = true;
    let mut confirmed = false;
    let mut cancelled = false;
    egui::Window::new("Export result set")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(520.0)
        .frame(theme::card().fill(theme::SURFACE))
        .show(ctx, |ui| {
            ui.label(theme::muted(
                "The active result grid is written as CSV or XLSX (rust_xlsxwriter).",
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(theme::muted("File"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.editor.export_path)
                        .hint_text("C:\\path\\result.csv")
                        .desired_width(f32::INFINITY)
                        .frame(true),
                );
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(theme::accent_button("Export")).clicked() {
                    confirmed = true;
                }
                if ui.add(theme::subtle_button("Cancel")).clicked() {
                    cancelled = true;
                }
            });
        });
    if cancelled {
        open = false;
    }
    if confirmed {
        match run_export(app) {
            Ok(message) => {
                open = false;
                app.set_status(message, StatusKind::Success);
            }
            Err(err) => {
                app.set_status(format!("Export failed: {err}"), StatusKind::Error);
            }
        }
    }
    app.editor.show_export = open;
}

fn run_export(app: &mut StudioApp) -> Result<String, String> {
    let path = PathBuf::from(app.editor.export_path.trim());
    if path.as_os_str().is_empty() {
        return Err("choose a destination file".into());
    }
    let Some(result) = app.editor.active_tab().result.clone() else {
        return Err("run a query first".into());
    };
    if result.columns.is_empty() {
        return Err("the last statement returned no rows".into());
    }
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if extension == "xlsx" {
        export_xlsx(&path, &result.columns, &result.rows).map_err(|err| err.to_string())?;
    } else {
        export_csv(&path, &result.columns, &result.rows).map_err(|err| err.to_string())?;
    }
    Ok(format!(
        "Exported {} row(s) to {}",
        result.rows.len(),
        path.display()
    ))
}

/// Write a result set as CSV.
pub fn export_csv(
    path: &PathBuf,
    columns: &[String],
    rows: &[Vec<Value>],
) -> Result<(), anyhow::Error> {
    let mut writer = csv::Writer::from_path(path)?;
    writer.write_record(columns)?;
    for row in rows {
        let record: Vec<String> = row.iter().map(|v| v.to_string()).collect();
        writer.write_record(record)?;
    }
    writer.flush()?;
    Ok(())
}

/// Write a result set as an XLSX workbook.
pub fn export_xlsx(
    path: &PathBuf,
    columns: &[String],
    rows: &[Vec<Value>],
) -> Result<(), anyhow::Error> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("result")?;
        for (index, column) in columns.iter().enumerate() {
            sheet.write(0, index as u16, column.as_str())?;
        }
        for (row_index, row) in rows.iter().enumerate() {
            for (column_index, value) in row.iter().enumerate() {
                match value {
                    Value::Int(v) => {
                        sheet.write((row_index + 1) as u32, column_index as u16, *v as f64)?
                    }
                    Value::Float(v) => {
                        sheet.write((row_index + 1) as u32, column_index as u16, *v)?
                    }
                    Value::Bool(v) => {
                        sheet.write((row_index + 1) as u32, column_index as u16, *v)?
                    }
                    Value::Null => sheet.write((row_index + 1) as u32, column_index as u16, "")?,
                    Value::Text(v) => {
                        sheet.write((row_index + 1) as u32, column_index as u16, v.as_str())?
                    }
                };
            }
        }
    }
    workbook.save(path)?;
    Ok(())
}

/// Ctrl+Enter executes the active statement.
pub fn keyboard_shortcuts(app: &mut StudioApp, ctx: &egui::Context) {
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::Enter)) {
        run_active(app);
    }
}
