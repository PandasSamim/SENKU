//! The practical workbook view: fourteen labs with runnable SQL tasks, tool
//! instructions and the live result of every attempt.

use crate::app::{StatusKind, StudioApp};
use crate::theme;
use crate::workbook::{self, TaskKind};
use eframe::egui::{self, Align, Layout, RichText, Ui};
use senkudb_core::executor::QueryResult;
use senkudb_core::value::Value;
use std::time::Instant;

/// The outcome of one executed task.
#[derive(Clone)]
pub struct TaskOutcome {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub message: String,
    pub error: Option<String>,
    pub elapsed_us: u128,
    pub as_user: Option<String>,
}

pub struct LabsState {
    pub selected: usize,
    pub outcomes: Vec<Vec<Option<TaskOutcome>>>,
}

impl Default for LabsState {
    fn default() -> Self {
        let labs = workbook::labs();
        LabsState {
            selected: 0,
            outcomes: labs.iter().map(|_| vec![None; 8]).collect(),
        }
    }
}

/// Demo accounts use their own name as the password.
fn demo_password(user: &str) -> &str {
    user
}

pub fn central(app: &mut StudioApp, ui: &mut Ui) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| body(app, ui));
}

fn body(app: &mut StudioApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(theme::title("Practical Workbook"));
            ui.label(theme::muted(
                "Fourteen RDBMS practicals · run every SQL task against the live database and \
                 check the result against the expected outcome",
            ));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(theme::accent_button("Run lab")).clicked() {
                run_lab(app);
            }
            ui.add_space(4.0);
            if ui.add(theme::subtle_button("Clear results")).clicked() {
                app.labs.outcomes = workbook::labs()
                    .iter()
                    .map(|lab| vec![None; lab.tasks.len()])
                    .collect();
                app.set_status("Workbook results cleared", StatusKind::Info);
            }
        });
    });
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_min_width(250.0);
            ui.set_max_width(300.0);
            index(app, ui);
        });
        ui.vertical(|ui| {
            detail(app, ui);
        });
    });
}

fn index(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        theme::section(ui, "Labs");
        ui.add_space(6.0);
        for (position, lab) in workbook::labs().iter().enumerate() {
            let response = theme::list_row(
                ui,
                app.labs.selected == position,
                &format!("{:02}  {}", lab.number, lab.title),
                lab.topic,
            );
            if response.clicked() {
                app.labs.selected = position;
            }
        }
        ui.add_space(8.0);
        ui.label(theme::muted(
            "The same pages are published in senku-studio/labs/ as Markdown.",
        ));
    });
}

fn detail(app: &mut StudioApp, ui: &mut Ui) {
    let position = app.labs.selected.min(workbook::labs().len() - 1);
    let lab = &workbook::labs()[position];
    egui::ScrollArea::vertical()
        .id_salt("lab_detail")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            theme::card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Lab {:02}", lab.number))
                            .size(12.0)
                            .strong()
                            .color(theme::ACCENT),
                    );
                    ui.label(theme::title(lab.title));
                    theme::pill(ui, lab.topic, theme::VIOLET);
                });
                ui.add_space(6.0);
                theme::section(ui, "Objectives");
                ui.add_space(2.0);
                for objective in lab.objectives {
                    ui.label(RichText::new(format!("· {objective}")).size(12.5));
                }
            });
            ui.add_space(8.0);

            for (task_index, task) in lab.tasks.iter().enumerate() {
                task_card(app, ui, position, task_index, task);
                ui.add_space(8.0);
            }
        });
}

fn task_card(
    app: &mut StudioApp,
    ui: &mut Ui,
    lab_index: usize,
    task_index: usize,
    task: &workbook::LabTask,
) {
    theme::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Task {}", task_index + 1))
                    .size(11.5)
                    .strong()
                    .color(theme::MUTED),
            );
            ui.label(theme::heading(task.title));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if task.kind == TaskKind::Sql {
                    if ui.add(theme::accent_button("Run")).clicked() {
                        run_task(app, lab_index, task_index);
                    }
                } else {
                    theme::pill(ui, "WORKSPACE", theme::AMBER);
                }
            });
        });
        ui.add_space(6.0);

        match task.kind {
            TaskKind::Sql => {
                ui.label(theme::mono(task.sql));
            }
            TaskKind::Tool => {
                ui.label(theme::muted(task.instruction));
            }
        }

        if let Some(user) = task.run_as {
            ui.label(
                RichText::new(format!("run as {user} · password {user}"))
                    .size(11.0)
                    .color(theme::AMBER),
            );
        }
        if task.expect_error {
            ui.label(
                RichText::new("the database is expected to reject this statement")
                    .size(11.0)
                    .color(theme::AMBER),
            );
        }
        ui.label(
            RichText::new(format!("Expected. {}", task.expected))
                .size(12.0)
                .color(theme::MUTED),
        );

        if let Some(Some(outcome)) = app
            .labs
            .outcomes
            .get(lab_index)
            .and_then(|v| v.get(task_index))
        {
            ui.add_space(6.0);
            match &outcome.error {
                Some(error) => {
                    ui.horizontal(|ui| {
                        theme::dot(ui, theme::DANGER);
                        ui.label(theme::mono(error));
                    });
                }
                None => {
                    ui.horizontal(|ui| {
                        theme::dot(ui, theme::OK);
                        ui.label(theme::muted(&outcome.message));
                        ui.label(theme::muted(format!(
                            "{:.2} ms",
                            outcome.elapsed_us as f64 / 1000.0
                        )));
                        if let Some(user) = &outcome.as_user {
                            ui.label(theme::muted(format!("as {user}")));
                        }
                    });
                    if !outcome.columns.is_empty() {
                        ui.add_space(4.0);
                        value_grid(ui, &outcome.columns, &outcome.rows);
                    }
                }
            }
        }
    });
}

fn value_grid(ui: &mut Ui, columns: &[String], rows: &[Vec<Value>]) {
    egui::Grid::new("lab_result_grid")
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

fn run_task(app: &mut StudioApp, lab_index: usize, task_index: usize) {
    let Some(lab) = workbook::labs().get(lab_index) else {
        return;
    };
    let Some(task) = lab.tasks.get(task_index) else {
        return;
    };
    if task.kind != TaskKind::Sql {
        app.set_status(
            format!("Task {} is performed in the workspace view", task_index + 1),
            StatusKind::Info,
        );
        return;
    }
    let outcome = execute(app, task);
    let failed = outcome.error.is_some();
    if let Some(slot) = app
        .labs
        .outcomes
        .get_mut(lab_index)
        .and_then(|v| v.get_mut(task_index))
    {
        *slot = Some(outcome);
    }
    if failed {
        app.set_status(
            format!("Task {} rejected by the database", task_index + 1),
            StatusKind::Error,
        );
    } else {
        app.set_status(
            format!("Task {} executed", task_index + 1),
            StatusKind::Success,
        );
    }
}

/// Execute one SQL task and flatten the result for the grid.
fn execute(app: &mut StudioApp, task: &workbook::LabTask) -> TaskOutcome {
    let started = Instant::now();
    let outcome = match task.run_as {
        Some(user) => app
            .session
            .execute_as(user, demo_password(user), task.sql)
            .map_err(|err| err.to_string()),
        None => app.session.execute(task.sql).map_err(|err| err.to_string()),
    };
    let elapsed_us = started.elapsed().as_micros();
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
                        columns = cols;
                        rows = data;
                        message = msg;
                    }
                    other => {
                        if message.is_empty() {
                            message = other.message().to_string();
                        }
                    }
                }
            }
            TaskOutcome {
                columns,
                rows,
                message,
                error: None,
                elapsed_us,
                as_user: task.run_as.map(str::to_string),
            }
        }
        Err(error) => TaskOutcome {
            columns: Vec::new(),
            rows: Vec::new(),
            message: String::new(),
            error: Some(error),
            elapsed_us,
            as_user: task.run_as.map(str::to_string),
        },
    }
}

fn run_lab(app: &mut StudioApp) {
    let position = app.labs.selected.min(workbook::labs().len() - 1);
    let lab = &workbook::labs()[position];
    let mut executed = 0usize;
    let mut rejected = 0usize;
    for task_index in 0..lab.tasks.len() {
        let task = &lab.tasks[task_index];
        if task.kind != TaskKind::Sql {
            continue;
        }
        let outcome = execute(app, task);
        let failed = outcome.error.is_some();
        if failed {
            rejected += 1;
        } else {
            executed += 1;
        }
        if let Some(slot) = app
            .labs
            .outcomes
            .get_mut(position)
            .and_then(|v| v.get_mut(task_index))
        {
            *slot = Some(outcome);
        }
        if failed && !task.expect_error {
            app.set_status(
                format!(
                    "Lab {} stopped at task {}: the statement failed",
                    lab.number,
                    task_index + 1
                ),
                StatusKind::Error,
            );
            return;
        }
    }
    let kind = if rejected == 0 {
        StatusKind::Success
    } else {
        StatusKind::Info
    };
    app.set_status(
        format!(
            "Lab {} executed: {executed} ok, {rejected} rejected as expected",
            lab.number
        ),
        kind,
    );
}

/// Reset the recorded outcomes so a fresh lab starts clean.
pub fn invalidate(app: &mut StudioApp) {
    app.labs.outcomes = workbook::labs()
        .iter()
        .map(|lab| vec![None; lab.tasks.len()])
        .collect();
}
