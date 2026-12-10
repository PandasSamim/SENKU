//! Multi-tab SQL query editor with syntax highlighting, execution timing,
//! sortable result grid and CSV / XLSX import and export.

use crate::app::{StatusKind, StudioApp};
use crate::theme;
use eframe::egui::{self, Align, Layout, RichText, Ui};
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
}

impl Default for EditorState {
    fn default() -> Self {
        EditorState {
            tabs: vec![EditorTab {
                title: "Query 1".to_string(),
                sql: "SELECT * FROM students ORDER BY student_id;".to_string(),
                result: None,
                dirty: false,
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

/// Very small SQL tokeniser used for lightweight syntax highlighting.
fn highlight(ui: &mut Ui, sql: &str) {
    let mut job = egui::text::LayoutJob::default();
    let font = egui::FontId::monospace(13.0);
    for (index, raw_line) in sql.lines().enumerate() {
        let mut rest = raw_line;
        while !rest.is_empty() {
            let trimmed = rest.trim_start();
            let skip = rest.len() - trimmed.len();
            if skip > 0 {
                push_token(&mut job, &rest[..skip], theme::MUTED, &font);
                rest = trimmed;
                continue;
            }
            if rest.starts_with("--") {
                push_token(&mut job, rest, theme::MUTED, &font);
                break;
            }
            if rest.starts_with('\'') {
                let end = rest[1..].find('\'').map(|i| i + 2).unwrap_or(rest.len());
                push_token(&mut job, &rest[..end], theme::OK, &font);
                rest = &rest[end..];
                continue;
            }
            if let Some(word) = KEYWORDS.iter().find(|word| {
                rest.len() >= word.len()
                    && rest[..word.len()].eq_ignore_ascii_case(word)
                    && rest[word.len()..]
                        .chars()
                        .next()
                        .map(|c| !c.is_alphanumeric() && c != '_')
                        .unwrap_or(true)
            }) {
                push_token(&mut job, word, theme::VIOLET, &font);
                rest = &rest[word.len()..];
                continue;
            }
            let token: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if token.is_empty() {
                let ch = rest.chars().next().unwrap();
                push_token(&mut job, &rest[..ch.len_utf8()], theme::MUTED, &font);
                rest = &rest[ch.len_utf8()..];
                continue;
            }
            push_token(&mut job, &token, theme::TEXT, &font);
            rest = &rest[token.len()..];
        }
        if index + 1 < sql.lines().count() {
            job.append("\n", 0.0, egui::text::TextFormat::default());
        }
    }
    ui.label(egui::WidgetText::from(job));
}

fn push_token(
    job: &mut egui::text::LayoutJob,
    text: &str,
    color: egui::Color32,
    font: &egui::FontId,
) {
    let format = egui::text::TextFormat {
        font_id: font.clone(),
        color,
        ..Default::default()
    };
    job.append(text, 0.0, format);
}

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
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "WITH",
    "EXPLAIN",
];

pub fn central(app: &mut StudioApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(theme::title("SQL Query Editor"));
            ui.label(theme::muted(
                "Multi-tab editor · Ctrl+Enter executes · results are sortable · CSV / XLSX bridge",
            ));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(theme::subtle_button("Import CSV / XLSX")).clicked() {
                app.editor.show_import = true;
                app.editor.import_error = None;
            }
            ui.add_space(4.0);
            if ui.add(theme::subtle_button("Export CSV / XLSX")).clicked() {
                app.editor.show_export = true;
            }
            ui.add_space(4.0);
            if ui.add(theme::accent_button("Run  (Ctrl+Enter)")).clicked() {
                execute_active(app);
            }
        });
    });
    ui.add_space(10.0);
    tab_bar(app, ui);
    ui.add_space(8.0);

    let height = (ui.available_height() * 0.42).clamp(140.0, 320.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_min_width(ui.available_width() * 0.44);
            editor_panel(app, ui, height);
        });
        ui.vertical(|ui| {
            result_panel(app, ui);
        });
    });

    import_dialog(app, &ctx);
    export_dialog(app, &ctx);
}

fn tab_bar(app: &mut StudioApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        let count = app.editor.tabs.len();
        for index in 0..count {
            let title = app.editor.tabs[index].title.clone();
            let dirty = app.editor.tabs[index].dirty;
            let label = if dirty { format!("{title} *") } else { title };
            let selected = index == app.editor.active;
            let response = if selected {
                ui.add(theme::accent_button(&label))
            } else {
                ui.add(theme::subtle_button(&label))
            };
            if response.clicked() {
                app.editor.active = index;
                app.editor.sort = SortState::None;
            }
            let close = ui.add(egui::Button::new(
                RichText::new("x").size(11.0).color(theme::MUTED),
            ));
            if close.clicked() && count > 1 {
                app.editor.tabs.remove(index);
                app.editor.active = app.editor.active.min(app.editor.tabs.len() - 1);
            }
        }
        if ui.add(theme::subtle_button("+ New tab")).clicked() {
            let number = app.editor.tabs.len() + 1;
            app.editor.tabs.push(EditorTab {
                title: format!("Query {number}"),
                sql: String::new(),
                result: None,
                dirty: false,
            });
            app.editor.active = app.editor.tabs.len() - 1;
        }
    });
}

fn editor_panel(app: &mut StudioApp, ui: &mut Ui, height: f32) {
    theme::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "SQL");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::muted("Ctrl+Enter = run"));
            });
        });
        ui.add_space(4.0);
        let tab = app.editor.active_tab();
        let mut sql = tab.sql.clone();
        let response = egui::TextEdit::multiline(&mut sql)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY)
            .desired_rows((height / 18.0).ceil() as usize)
            .show(ui);
        if response.response.changed() {
            let tab = app.editor.active_tab();
            tab.sql = sql;
            tab.dirty = true;
        }
        // Lightweight highlighted mirror of the statement (read-only).
        let tab = app.editor.active_tab();
        ui.add_space(6.0);
        theme::section(ui, "Highlighted");
        egui::ScrollArea::vertical()
            .id_salt("sql_highlight")
            .max_height(height * 0.55)
            .show(ui, |ui| {
                highlight(ui, &tab.sql);
            });
    });
}

fn result_panel(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "Result");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(result) = &app.editor.active_tab().result {
                    ui.label(theme::muted(format!(
                        "{} rows · {:.2} ms",
                        result.rows.len(),
                        result.elapsed_us as f64 / 1000.0
                    )));
                }
            });
        });
        ui.add_space(6.0);
        let Some(result) = app.editor.active_tab().result.clone() else {
            ui.label(theme::muted("Run a statement to see results."));
            return;
        };
        if let Some(error) = &result.error {
            ui.colored_label(theme::DANGER, error);
            return;
        }
        if result.columns.is_empty() {
            ui.label(theme::muted(&result.message));
            return;
        }
        sortable_grid(app, ui, &result);
    });
}

fn sortable_grid(app: &mut StudioApp, ui: &mut Ui, result: &TabResult) {
    let mut rows = result.rows.clone();
    match app.editor.sort {
        SortState::Asc(column) => rows.sort_by(|a, b| compare_values(&a[column], &b[column])),
        SortState::Desc(column) => rows.sort_by(|a, b| compare_values(&b[column], &a[column])),
        SortState::None => {}
    }
    egui::ScrollArea::both()
        .id_salt("result_grid")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("result_grid_inner")
                .num_columns(result.columns.len())
                .striped(true)
                .spacing([16.0, 5.0])
                .show(ui, |ui| {
                    for (index, column) in result.columns.iter().enumerate() {
                        let arrow = match app.editor.sort {
                            SortState::Asc(c) if c == index => " ▲",
                            SortState::Desc(c) if c == index => " ▼",
                            _ => "",
                        };
                        if ui
                            .selectable_label(
                                false,
                                RichText::new(format!("{column}{arrow}")).color(theme::ACCENT),
                            )
                            .clicked()
                        {
                            app.editor.sort = match app.editor.sort {
                                SortState::Asc(c) if c == index => SortState::Desc(index),
                                SortState::Desc(c) if c == index => SortState::None,
                                _ => SortState::Asc(index),
                            };
                        }
                    }
                    ui.end_row();
                    for row in rows.iter().take(500) {
                        for value in row {
                            ui.label(theme::mono(value.to_string()));
                        }
                        ui.end_row();
                    }
                });
        });
    if result.rows.len() > 500 {
        ui.label(theme::muted(format!(
            "… {} more rows",
            result.rows.len() - 500
        )));
    }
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

fn execute_active(app: &mut StudioApp) {
    let sql = app.editor.active_tab().sql.clone();
    if sql.trim().is_empty() {
        app.set_status("Nothing to run: the editor is empty", StatusKind::Error);
        return;
    }
    let started = Instant::now();
    let outcome = app.session.execute(&sql);
    let elapsed_us = started.elapsed().as_micros();
    let tab = app.editor.active_tab();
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
        .show(ctx, |ui| {
            ui.label(theme::muted(
                "CSV, XLSX and ODS files are read with calamine; the first row is treated as \
                 the header and rows are inserted with an INSERT statement.",
            ));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::muted("File"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.editor.import_path)
                        .hint_text("C:\\path\\students.csv")
                        .desired_width(f32::INFINITY),
                );
            });
            ui.horizontal(|ui| {
                ui.label(theme::muted("Target table"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.editor.import_table)
                        .hint_text("students")
                        .desired_width(220.0),
                );
            });
            ui.add_space(6.0);
            if let Some(error) = &app.editor.import_error {
                ui.colored_label(theme::DANGER, error);
            }
            ui.add_space(8.0);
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

/// Read a CSV/XLSX/ODS file into `(header, rows)` pairs.
pub fn read_spreadsheet(
    path: &PathBuf,
) -> Result<Vec<(Vec<String>, Vec<Vec<String>>)>, anyhow::Error> {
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
        .show(ctx, |ui| {
            ui.label(theme::muted(
                "The active result grid is written as CSV or XLSX (rust_xlsxwriter).",
            ));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::muted("File"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.editor.export_path)
                        .hint_text("C:\\path\\result.csv")
                        .desired_width(f32::INFINITY),
                );
            });
            ui.add_space(8.0);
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
        execute_active(app);
    }
}
