//! Relational algebra and calculus playground: visual builder, symbolic
//! input, translated SQL and live step-by-step result tables.

use crate::app::{StatusKind, StudioApp};
use crate::theme;
use eframe::egui::{self, Align, Layout, RichText, Ui};
use senkudb_core::executor::QueryResult;
use senkudb_core::value::Value;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RaOp {
    Selection,
    Projection,
    Union,
    Difference,
    Join,
}

impl RaOp {
    pub fn label(self) -> &'static str {
        match self {
            RaOp::Selection => "Selection (σ)",
            RaOp::Projection => "Projection (π)",
            RaOp::Union => "Union (∪)",
            RaOp::Difference => "Difference (−)",
            RaOp::Join => "Join (⨝)",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            RaOp::Selection => "σ",
            RaOp::Projection => "π",
            RaOp::Union => "∪",
            RaOp::Difference => "−",
            RaOp::Join => "⨝",
        }
    }

    pub fn all() -> [RaOp; 5] {
        [
            RaOp::Selection,
            RaOp::Projection,
            RaOp::Union,
            RaOp::Difference,
            RaOp::Join,
        ]
    }

    pub fn is_binary(self) -> bool {
        matches!(self, RaOp::Union | RaOp::Difference | RaOp::Join)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Operand {
    Relation(String),
    Previous,
}

impl Operand {
    fn label(&self) -> String {
        match self {
            Operand::Relation(name) => name.clone(),
            Operand::Previous => "previous step".to_string(),
        }
    }
}

#[derive(Clone)]
pub struct RaStep {
    pub op: RaOp,
    pub left: Operand,
    pub right: Operand,
    pub predicate: String,
    pub columns: String,
}

#[derive(Clone)]
pub struct StepResult {
    pub step: RaStep,
    pub sql: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub message: String,
    pub error: Option<String>,
    pub elapsed_us: u128,
}

pub struct AlgebraState {
    pub steps: Vec<RaStep>,
    pub results: Vec<StepResult>,
    pub symbolic: String,
    pub calculus: String,
    pub translated_sql: String,
    pub translated_note: String,
    pub error: Option<String>,
    pub pending_op: RaOp,
    pub pending_left: String,
    pub pending_right: String,
    pub pending_predicate: String,
    pub pending_columns: String,
}

impl Default for AlgebraState {
    fn default() -> Self {
        AlgebraState {
            steps: Vec::new(),
            results: Vec::new(),
            symbolic: "SELECT[student_id > 1](students)".to_string(),
            calculus: "{ t | t ∈ students ∧ t.student_id > 1 }".to_string(),
            translated_sql: String::new(),
            translated_note: String::new(),
            error: None,
            pending_op: RaOp::Selection,
            pending_left: "students".to_string(),
            pending_right: "courses".to_string(),
            pending_predicate: "student_id > 1".to_string(),
            pending_columns: "student_id, full_name".to_string(),
        }
    }
}

impl AlgebraState {
    pub fn invalidate(&mut self) {
        self.results.clear();
    }
}

/// Render the symbolic RA expression for a step list.
pub fn to_ra_text(steps: &[RaStep]) -> String {
    let mut expression = String::new();
    for (index, step) in steps.iter().enumerate() {
        let left = match &step.left {
            Operand::Relation(name) => name.clone(),
            Operand::Previous => {
                if index == 0 {
                    "relation".to_string()
                } else {
                    to_ra_text(&steps[..index])
                }
            }
        };
        expression = match step.op {
            RaOp::Selection => format!("SELECT[{}]({})", step.predicate, left),
            RaOp::Projection => format!("PROJECT[{}]({})", step.columns, left),
            RaOp::Union => format!("{left} UNION {}", step.right.label()),
            RaOp::Difference => format!("{left} DIFF {}", step.right.label()),
            RaOp::Join => {
                if step.predicate.trim().is_empty() {
                    format!("{left} JOIN {}", step.right.label())
                } else {
                    format!("{left} JOIN[{}] {}", step.predicate, step.right.label())
                }
            }
        };
    }
    expression
}

/// Translate the step list into an equivalent SQL query.
pub fn to_sql(steps: &[RaStep]) -> String {
    let mut sql = String::new();
    for (index, step) in steps.iter().enumerate() {
        let left_sql = match &step.left {
            Operand::Relation(name) => format!("SELECT * FROM {name}"),
            Operand::Previous => {
                if index == 0 {
                    "SELECT * FROM relation".to_string()
                } else {
                    format!("SELECT * FROM ({}) AS t_prev", to_sql(&steps[..index]))
                }
            }
        };
        sql = match step.op {
            RaOp::Selection => format!(
                "SELECT * FROM ({left_sql}) AS t_step WHERE {}",
                step.predicate
            ),
            RaOp::Projection => format!("SELECT {} FROM ({left_sql}) AS t_step", step.columns),
            RaOp::Union => format!("{left_sql} UNION SELECT * FROM {}", step.right.label()),
            RaOp::Difference => format!("{left_sql} EXCEPT SELECT * FROM {}", step.right.label()),
            RaOp::Join => {
                if step.predicate.trim().is_empty() {
                    format!("{left_sql} JOIN {}", step.right.label())
                } else {
                    format!(
                        "{left_sql} JOIN {} ON {}",
                        step.right.label(),
                        step.predicate
                    )
                }
            }
        };
    }
    sql
}

/// Translate a domain / tuple relational-calculus expression into SQL.
///
/// Supported shapes:
///
/// * `{ t | t ∈ R }`
/// * `{ t | t ∈ R ∧ t.attr op value }`
/// * `{ <x, y> | x ∈ R1 ∧ y ∈ R2 ∧ x.attr = y.attr }`
pub fn translate_calculus(input: &str) -> Result<(String, String), String> {
    let trimmed = input.trim();
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .ok_or_else(|| "a calculus expression must be enclosed in braces".to_string())?;
    let (_variables, body) = inner
        .split_once('|')
        .ok_or_else(|| "expected '{ variables | condition }'".to_string())?;
    let body = body.trim();

    let mut conditions: Vec<String> = Vec::new();
    let mut tuples: Vec<(String, String)> = Vec::new();
    for conjunct in body.split('∧').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((variable, relation)) = conjunct.split_once('∈') {
            let variable = variable.trim();
            let relation = relation.trim();
            if variable.is_empty() || relation.is_empty() {
                return Err(format!("malformed membership term '{conjunct}'"));
            }
            tuples.push((variable.to_string(), relation.to_string()));
        } else {
            conditions.push(conjunct.to_string());
        }
    }

    if tuples.is_empty() {
        return Err("the condition must bind a variable to a relation with ∈".into());
    }

    if tuples.len() == 1 {
        let (variable, relation) = &tuples[0];
        let mut sql = format!("SELECT * FROM {relation}");
        let predicate = conditions
            .iter()
            .map(|c| strip_prefix(c, variable))
            .collect::<Vec<String>>()
            .join(" AND ");
        if !predicate.trim().is_empty() {
            sql.push_str(&format!(" WHERE {predicate}"));
        }
        return Ok((sql, format!("domain calculus over {relation}")));
    }

    let (left_var, left_rel) = &tuples[0];
    let (right_var, right_rel) = &tuples[1];
    let mut sql = format!(
        "SELECT {left_var}.*, {right_var}.* FROM {left_rel} {left_var} JOIN {right_rel} {right_var} ON 1 = 1"
    );
    let mut predicates = Vec::new();
    for condition in &conditions {
        // The relation aliases are named after the tuple variables, so the
        // qualified names in the condition stay valid.
        predicates.push(condition.clone());
    }
    if !predicates.is_empty() {
        sql.push_str(&format!(" AND {}", predicates.join(" AND ")));
    }
    Ok((sql, format!("tuple calculus over {left_rel} × {right_rel}")))
}

fn strip_prefix(condition: &str, variable: &str) -> String {
    condition
        .replace(&format!("{variable}."), "")
        .trim()
        .to_string()
}

pub fn central(app: &mut StudioApp, ui: &mut Ui) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| body(app, ui));
}

fn body(app: &mut StudioApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(theme::title("Relational Algebra & Calculus"));
            ui.label(theme::muted(
                "Visual builder and symbolic input for selection, projection, union, set \
                 difference and join · translated SQL · live step-by-step results",
            ));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(theme::accent_button("Run pipeline")).clicked() {
                run_pipeline(app);
            }
            ui.add_space(4.0);
            if ui.add(theme::subtle_button("Run symbolic")).clicked() {
                run_symbolic(app);
            }
        });
    });
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_min_width(300.0);
            builder(app, ui);
        });
        ui.vertical(|ui| {
            symbolic(app, ui);
            ui.add_space(8.0);
            steps(app, ui);
        });
    });
}

fn builder(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        theme::section(ui, "Visual builder");
        ui.add_space(6.0);
        egui::ComboBox::from_id_salt("ra_op")
            .selected_text(app.algebra.pending_op.label())
            .show_ui(ui, |ui| {
                for op in RaOp::all() {
                    ui.selectable_value(&mut app.algebra.pending_op, op, op.label());
                }
            });
        let relations: Vec<String> = app
            .session
            .db
            .catalog
            .show_tables()
            .into_iter()
            .map(|t| t.name.clone())
            .collect();
        ui.horizontal(|ui| {
            ui.label(theme::muted("left"));
            egui::ComboBox::from_id_salt("ra_left")
                .selected_text(&app.algebra.pending_left)
                .show_ui(ui, |ui| {
                    for relation in &relations {
                        ui.selectable_value(
                            &mut app.algebra.pending_left,
                            relation.clone(),
                            relation,
                        );
                    }
                    ui.selectable_value(
                        &mut app.algebra.pending_left,
                        "previous".to_string(),
                        "previous step",
                    );
                });
        });
        if app.algebra.pending_op.is_binary() {
            ui.horizontal(|ui| {
                ui.label(theme::muted("right"));
                egui::ComboBox::from_id_salt("ra_right")
                    .selected_text(&app.algebra.pending_right)
                    .show_ui(ui, |ui| {
                        for relation in &relations {
                            ui.selectable_value(
                                &mut app.algebra.pending_right,
                                relation.clone(),
                                relation,
                            );
                        }
                    });
            });
        }
        match app.algebra.pending_op {
            RaOp::Selection => {
                ui.horizontal(|ui| {
                    ui.label(theme::muted("predicate"));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.algebra.pending_predicate)
                            .desired_width(f32::INFINITY),
                    );
                });
            }
            RaOp::Projection => {
                ui.horizontal(|ui| {
                    ui.label(theme::muted("columns"));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.algebra.pending_columns)
                            .desired_width(f32::INFINITY),
                    );
                });
            }
            RaOp::Join => {
                ui.horizontal(|ui| {
                    ui.label(theme::muted("on"));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.algebra.pending_predicate)
                            .desired_width(f32::INFINITY),
                    );
                });
            }
            _ => {}
        }
        if ui.add(theme::accent_button("Add step")).clicked() {
            let left = if app.algebra.pending_left == "previous" {
                Operand::Previous
            } else {
                Operand::Relation(app.algebra.pending_left.clone())
            };
            let right = Operand::Relation(app.algebra.pending_right.clone());
            app.algebra.steps.push(RaStep {
                op: app.algebra.pending_op,
                left,
                right,
                predicate: app.algebra.pending_predicate.clone(),
                columns: app.algebra.pending_columns.clone(),
            });
            app.algebra.error = None;
        }
        ui.add_space(8.0);
        if app.algebra.steps.is_empty() {
            ui.label(theme::muted(
                "Add steps to build a pipeline, or use the symbolic input on the right.",
            ));
        }
        for (index, step) in app.algebra.steps.clone().iter().enumerate() {
            ui.horizontal(|ui| {
                theme::dot(ui, theme::ACCENT);
                ui.label(
                    RichText::new(format!(
                        "{} {}({})",
                        step.op.symbol(),
                        step.op.label(),
                        step.left.label()
                    ))
                    .size(11.5),
                );
                if ui.small_button("x").clicked() {
                    app.algebra.steps.remove(index);
                    app.algebra.invalidate();
                }
            });
        }
        if !app.algebra.steps.is_empty() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add(theme::subtle_button("Clear steps")).clicked() {
                    app.algebra.steps.clear();
                    app.algebra.invalidate();
                }
                if ui.add(theme::subtle_button("Preview SQL")).clicked() {
                    app.algebra.translated_sql = to_sql(&app.algebra.steps);
                    app.algebra.translated_note =
                        format!("pipeline of {} step(s)", app.algebra.steps.len());
                }
            });
        }
    });
}

fn symbolic(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        theme::section(ui, "Symbolic input");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(theme::muted("RA"));
            ui.add(
                egui::TextEdit::singleline(&mut app.algebra.symbolic).desired_width(f32::INFINITY),
            );
            if ui.add(theme::accent_button("Run")).clicked() {
                run_symbolic(app);
            }
        });
        ui.horizontal(|ui| {
            ui.label(theme::muted("calculus"));
            ui.add(
                egui::TextEdit::singleline(&mut app.algebra.calculus).desired_width(f32::INFINITY),
            );
            if ui.add(theme::accent_button("Translate")).clicked() {
                match translate_calculus(&app.algebra.calculus) {
                    Ok((sql, note)) => {
                        app.algebra.translated_sql = sql;
                        app.algebra.translated_note = note;
                        app.algebra.error = None;
                    }
                    Err(err) => {
                        app.algebra.error = Some(err);
                    }
                }
            }
        });
        if let Some(error) = &app.algebra.error {
            ui.colored_label(theme::DANGER, error);
        }
        ui.add_space(6.0);
        theme::section(ui, "Translated SQL");
        ui.add_space(4.0);
        if app.algebra.translated_sql.is_empty() {
            ui.label(theme::muted(
                "Run or translate an expression to see the SQL.",
            ));
        } else {
            ui.label(theme::mono(&app.algebra.translated_sql));
            ui.label(theme::muted(&app.algebra.translated_note));
        }
    });
}

fn steps(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "Step-by-step results");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !app.algebra.results.is_empty() {
                    ui.label(theme::muted(format!(
                        "{} step(s) executed",
                        app.algebra.results.len()
                    )));
                }
            });
        });
        ui.add_space(6.0);
        if app.algebra.results.is_empty() {
            ui.label(theme::muted(
                "Run the pipeline to see the intermediate result of every operator.",
            ));
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("ra_steps")
            .max_height(360.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (index, result) in app.algebra.results.clone().iter().enumerate() {
                    ui.horizontal(|ui| {
                        theme::dot(
                            ui,
                            if result.error.is_some() {
                                theme::DANGER
                            } else {
                                theme::OK
                            },
                        );
                        ui.label(
                            RichText::new(format!(
                                "Step {} · {} {}",
                                index + 1,
                                result.step.op.symbol(),
                                result.step.op.label()
                            ))
                            .strong()
                            .color(theme::TEXT),
                        );
                        ui.label(theme::muted(format!(
                            "{:.2} ms",
                            result.elapsed_us as f64 / 1000.0
                        )));
                    });
                    ui.label(theme::mono(&result.sql));
                    if let Some(error) = &result.error {
                        ui.colored_label(theme::DANGER, error);
                    } else {
                        value_grid(ui, &result.columns, &result.rows);
                        ui.label(theme::muted(&result.message));
                    }
                    ui.add_space(6.0);
                }
            });
    });
}

fn value_grid(ui: &mut Ui, columns: &[String], rows: &[Vec<Value>]) {
    if columns.is_empty() {
        return;
    }
    egui::Grid::new("ra_step_grid")
        .num_columns(columns.len())
        .striped(true)
        .spacing([14.0, 4.0])
        .show(ui, |ui| {
            for column in columns {
                ui.label(theme::muted(column));
            }
            ui.end_row();
            for row in rows.iter().take(50) {
                for value in row {
                    ui.label(theme::mono(value.to_string()));
                }
                ui.end_row();
            }
        });
}

fn run_symbolic(app: &mut StudioApp) {
    let expression = app.algebra.symbolic.clone();
    let started = Instant::now();
    match app.session.execute(&expression) {
        Ok(results) => {
            let elapsed_us = started.elapsed().as_micros();
            let mut columns = Vec::new();
            let mut rows = Vec::new();
            let mut message = String::new();
            for result in results {
                if let QueryResult::Rows {
                    columns: cols,
                    rows: data,
                    message: msg,
                } = result
                {
                    columns = cols;
                    rows = data;
                    message = msg;
                }
            }
            app.algebra.results = vec![StepResult {
                step: RaStep {
                    op: RaOp::Selection,
                    left: Operand::Relation("symbolic".into()),
                    right: Operand::Relation(String::new()),
                    predicate: expression.clone(),
                    columns: String::new(),
                },
                sql: expression.clone(),
                columns,
                rows,
                message,
                error: None,
                elapsed_us,
            }];
            app.algebra.error = None;
            app.set_status("Symbolic expression executed", StatusKind::Success);
        }
        Err(err) => {
            app.algebra.error = Some(err.to_string());
            app.set_status(format!("Expression failed: {err}"), StatusKind::Error);
        }
    }
}

fn run_pipeline(app: &mut StudioApp) {
    if app.algebra.steps.is_empty() {
        app.set_status("Add at least one step to the pipeline", StatusKind::Error);
        return;
    }
    let mut results = Vec::new();
    for index in 0..app.algebra.steps.len() {
        let prefix = &app.algebra.steps[..=index];
        let sql = to_sql(prefix);
        let started = Instant::now();
        let outcome = app.session.execute(&sql);
        let elapsed_us = started.elapsed().as_micros();
        let step = prefix[index].clone();
        match outcome {
            Ok(rows) => {
                let mut columns = Vec::new();
                let mut data = Vec::new();
                let mut message = String::new();
                for result in rows {
                    if let QueryResult::Rows {
                        columns: cols,
                        rows: values,
                        message: msg,
                    } = result
                    {
                        columns = cols;
                        data = values;
                        message = msg;
                    }
                }
                results.push(StepResult {
                    step,
                    sql,
                    columns,
                    rows: data,
                    message,
                    error: None,
                    elapsed_us,
                });
            }
            Err(err) => {
                results.push(StepResult {
                    step,
                    sql,
                    columns: Vec::new(),
                    rows: Vec::new(),
                    message: String::new(),
                    error: Some(err.to_string()),
                    elapsed_us,
                });
                break;
            }
        }
    }
    app.algebra.results = results;
    app.algebra.translated_sql = to_sql(&app.algebra.steps);
    app.algebra.translated_note = format!("pipeline of {} step(s)", app.algebra.steps.len());
    app.set_status("Pipeline executed", StatusKind::Success);
}
