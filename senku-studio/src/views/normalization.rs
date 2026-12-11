//! Normalization / functional-dependency analyzer: closures, candidate keys,
//! minimal cover, normal-form detection and 3NF / BCNF decomposition.

use crate::app::{StatusKind, StudioApp};
use crate::theme;
use eframe::egui::{self, Align, Layout, RichText, Ui};
use senkudb_core::theory::{self, AttrSet, Fd, NormalForm, Schema};
use std::collections::BTreeMap;

/// One editable functional dependency.
#[derive(Clone, Default)]
pub struct FdInput {
    pub lhs: String,
    pub rhs: String,
}

/// A normal-form breach found for a single dependency.
#[derive(Clone)]
pub struct Violation {
    pub fd: Fd,
    pub level: NormalForm,
    pub reason: String,
}

/// The full result of analysing one relation.
#[derive(Clone)]
pub struct Analysis {
    pub attributes: AttrSet,
    pub fds: Vec<Fd>,
    pub cover: Vec<Fd>,
    pub candidate_keys: Vec<AttrSet>,
    pub primes: AttrSet,
    pub normal_form: NormalForm,
    pub violations: Vec<Violation>,
    pub decomposition_3nf: Vec<Schema>,
    pub decomposition_bcnf: Vec<Schema>,
    pub lossless_3nf: bool,
    pub preserving_3nf: bool,
    pub lossless_bcnf: bool,
    pub preserving_bcnf: bool,
}

/// Split a comma or space separated attribute list into an attribute set.
pub fn parse_attributes(text: &str) -> AttrSet {
    text.split([',', ';', ' ', '\t', '\n'])
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_ascii_uppercase())
        .collect()
}

/// Build a dependency from two textual attribute lists.
pub fn parse_fd(lhs: &str, rhs: &str) -> Fd {
    Fd::from_sets(parse_attributes(lhs), parse_attributes(rhs))
}

/// Explain which normal form each dependency breaks.
pub fn classify_violations(
    attributes: &AttrSet,
    fds: &[Fd],
    cover: &[Fd],
    keys: &[AttrSet],
    primes: &AttrSet,
) -> Vec<Violation> {
    let mut out = Vec::new();
    for fd in cover {
        if fd.is_trivial() {
            continue;
        }
        let lhs_is_superkey = theory::is_superkey(&fd.lhs, attributes, fds);
        if !lhs_is_superkey {
            out.push(Violation {
                fd: fd.clone(),
                level: NormalForm::Bcnf,
                reason: format!(
                    "{} is not a superkey, so {fd} violates BCNF",
                    theory::set_text(&fd.lhs)
                ),
            });
            if !fd.rhs.is_subset(primes) {
                out.push(Violation {
                    fd: fd.clone(),
                    level: NormalForm::Third,
                    reason: format!(
                        "{} is not a superkey and {} is not a prime attribute, so {fd} violates 3NF",
                        theory::set_text(&fd.lhs),
                        theory::set_text(&fd.rhs)
                    ),
                });
            }
        }
    }
    // 2NF: a proper subset of a candidate key determines a non-prime attribute.
    for key in keys {
        if key.len() > 10 {
            continue;
        }
        let members: Vec<String> = key.iter().cloned().collect();
        for size in 1..members.len() {
            let subsets = subsets_of(&members, size);
            for subset in subsets {
                let implied = theory::closure(&subset, fds);
                let offender = implied
                    .iter()
                    .find(|attr| attributes.contains(*attr) && !primes.contains(*attr));
                if let Some(attr) = offender {
                    out.push(Violation {
                        fd: fd_for(&subset, attr, fds),
                        level: NormalForm::Second,
                        reason: format!(
                            "{} is a proper subset of candidate key {} yet determines non-prime \
                             attribute {} — partial dependency, so 2NF is violated",
                            theory::set_text(&subset),
                            theory::set_text(key),
                            attr
                        ),
                    });
                }
            }
        }
    }
    out
}

fn fd_for(lhs: &AttrSet, rhs: &str, fds: &[Fd]) -> Fd {
    fds.iter()
        .find(|fd| fd.lhs == *lhs && fd.rhs.contains(rhs))
        .cloned()
        .unwrap_or_else(|| Fd::from_sets(lhs.clone(), [rhs.to_string()].into_iter().collect()))
}

fn subsets_of(items: &[String], size: usize) -> Vec<AttrSet> {
    let count = items.len();
    if size == 0 || size > count {
        return Vec::new();
    }
    let total = 1u64 << count;
    let mut out = Vec::new();
    for mask in 1u64..total {
        if mask.count_ones() as usize != size {
            continue;
        }
        let set: AttrSet = items
            .iter()
            .enumerate()
            .filter(|(index, _)| mask & (1u64 << index) != 0)
            .map(|(_, item)| item.clone())
            .collect();
        out.push(set);
    }
    out
}

/// Analyse a relation: closures, keys, cover, normal form and decompositions.
pub fn analyze(relation: &str, attributes: &AttrSet, fds: &[Fd]) -> Result<Analysis, String> {
    if attributes.is_empty() {
        return Err("the relation needs at least one attribute".into());
    }
    theory::validate_fds(attributes, fds).map_err(|err| err.to_string())?;
    if fds.is_empty() {
        return Err("the relation needs at least one functional dependency".into());
    }
    let cover = theory::canonical_cover(fds);
    let keys = theory::candidate_keys(attributes, fds);
    if keys.is_empty() {
        return Err("no candidate key exists for this relation".into());
    }
    let primes: AttrSet = keys.iter().flat_map(|key| key.iter().cloned()).collect();
    let normal_form = theory::normal_form(attributes, fds);
    let violations = classify_violations(attributes, fds, &cover, &keys, &primes);
    let decomposition_3nf = theory::decompose_3nf(relation, attributes, fds);
    let decomposition_bcnf = theory::decompose_bcnf(relation, attributes, fds);
    Ok(Analysis {
        attributes: attributes.clone(),
        fds: fds.to_vec(),
        cover,
        candidate_keys: keys,
        primes,
        normal_form,
        violations,
        lossless_3nf: theory::is_lossless_join(&decomposition_3nf, attributes, fds),
        preserving_3nf: theory::preserves_dependencies(&decomposition_3nf, fds),
        lossless_bcnf: theory::is_lossless_join(&decomposition_bcnf, attributes, fds),
        preserving_bcnf: theory::preserves_dependencies(&decomposition_bcnf, fds),
        decomposition_3nf,
        decomposition_bcnf,
    })
}

/// Render `CREATE TABLE` statements for a decomposition.
pub fn decomposition_sql(
    schemas: &[Schema],
    keys: &[AttrSet],
    types: &BTreeMap<String, String>,
) -> String {
    let mut sql = String::new();
    for schema in schemas {
        let mut columns = Vec::new();
        for attr in &schema.attributes {
            let data_type = types
                .get(&attr.to_ascii_lowercase())
                .cloned()
                .unwrap_or_else(|| "VARCHAR(80)".to_string());
            columns.push(format!("{} {data_type}", attr.to_ascii_lowercase()));
        }
        let key = keys
            .iter()
            .find(|key| key.is_subset(&schema.attributes))
            .map(|key| {
                format!(
                    ",\n  PRIMARY KEY ({})",
                    key.iter()
                        .map(|a| a.to_ascii_lowercase())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .unwrap_or_default();
        sql.push_str(&format!(
            "CREATE TABLE {} (\n  {}{}\n);\n",
            schema.name.to_ascii_lowercase(),
            columns.join(",\n  "),
            key
        ));
    }
    sql
}

/// Attribute closure of a seed set under the given dependencies.
pub fn closure_of(seed: &AttrSet, fds: &[Fd]) -> AttrSet {
    theory::closure(seed, fds)
}

pub struct NormalizationState {
    pub relation: String,
    pub attributes: Vec<String>,
    pub fds: Vec<FdInput>,
    pub types: BTreeMap<String, String>,
    pub analysis: Option<Analysis>,
    pub error: Option<String>,
    pub closure_seed: Vec<String>,
    pub closure_result: AttrSet,
    pub new_attribute: String,
    pub selected_decomposition: bool,
}

impl Default for NormalizationState {
    fn default() -> Self {
        NormalizationState {
            relation: "ENROLLMENT".to_string(),
            attributes: vec![
                "student_id".into(),
                "course_id".into(),
                "grade".into(),
                "instructor_id".into(),
                "hours".into(),
            ],
            fds: vec![
                FdInput {
                    lhs: "student_id, course_id".into(),
                    rhs: "grade".into(),
                },
                FdInput {
                    lhs: "student_id".into(),
                    rhs: "instructor_id".into(),
                },
                FdInput {
                    lhs: "instructor_id".into(),
                    rhs: "hours".into(),
                },
            ],
            types: BTreeMap::new(),
            analysis: None,
            error: None,
            closure_seed: vec!["course_id".into()],
            closure_result: AttrSet::new(),
            selected_decomposition: false,
            new_attribute: String::new(),
        }
    }
}

impl NormalizationState {
    pub fn invalidate(&mut self) {
        self.analysis = None;
        self.error = None;
        self.closure_result = AttrSet::new();
    }

    /// Load the columns and primary key of a live table as a starting point.
    pub fn load_table(&mut self, table: &senkudb_core::catalog::TableSchema, pk: &[String]) {
        self.relation = table.name.to_ascii_uppercase();
        self.attributes = table.column_names();
        self.types = table
            .columns
            .iter()
            .map(|column| {
                (
                    column.name.to_ascii_lowercase(),
                    column.data_type.to_string(),
                )
            })
            .collect();
        self.fds.clear();
        if !pk.is_empty() {
            let rest: Vec<String> = table
                .columns
                .iter()
                .map(|c| c.name.clone())
                .filter(|name| !pk.iter().any(|p| p.eq_ignore_ascii_case(name)))
                .collect();
            self.fds.push(FdInput {
                lhs: pk.join(", "),
                rhs: rest.join(", "),
            });
        }
        self.invalidate();
    }
}

pub fn central(app: &mut StudioApp, ui: &mut Ui) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| body(app, ui));
}

fn body(app: &mut StudioApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(theme::title("Normalization Analyzer"));
            ui.label(theme::muted(
                "Functional dependencies, attribute closures, candidate keys, minimal cover \
                 and 3NF / BCNF decomposition with lossless-join checks",
            ));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(theme::accent_button("Analyze")).clicked() {
                analyze_now(app);
            }
            ui.add_space(4.0);
            if ui.add(theme::subtle_button("Reset")).clicked() {
                app.norm = NormalizationState::default();
                app.set_status("Analyzer reset", StatusKind::Info);
            }
        });
    });
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_min_width(330.0);
            definition(app, ui);
        });
        ui.vertical(|ui| {
            results(app, ui);
        });
    });
}

fn definition(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        theme::section(ui, "Relation definition");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(theme::muted("name"));
            ui.add(egui::TextEdit::singleline(&mut app.norm.relation).desired_width(f32::INFINITY));
        });
        ui.add_space(6.0);

        theme::section(ui, "Load from database");
        ui.add_space(4.0);
        let tables: Vec<(String, Vec<String>)> = app
            .session
            .db
            .catalog
            .show_tables()
            .into_iter()
            .map(|table| {
                let pk = app
                    .session
                    .db
                    .catalog
                    .primary_key(&table.name)
                    .unwrap_or_default();
                (table.name.clone(), pk)
            })
            .collect();
        egui::ComboBox::from_id_salt("norm_table")
            .selected_text("pick a table")
            .show_ui(ui, |ui| {
                for (name, pk) in &tables {
                    if ui.selectable_label(false, name).clicked() {
                        let table = app
                            .session
                            .db
                            .catalog
                            .table(name)
                            .cloned()
                            .expect("table still exists");
                        app.norm.load_table(&table, pk);
                        app.set_status(
                            format!("Loaded {name} into the analyzer"),
                            StatusKind::Success,
                        );
                    }
                }
            });
        ui.add_space(8.0);

        theme::section(ui, "Attributes");
        ui.add_space(4.0);
        for (index, attribute) in app.norm.attributes.clone().iter().enumerate() {
            ui.horizontal(|ui| {
                theme::dot(ui, theme::ACCENT);
                ui.label(RichText::new(attribute).size(12.0).color(theme::TEXT));
                if ui.small_button("x").clicked() {
                    app.norm.attributes.remove(index);
                    app.norm.invalidate();
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.norm.new_attribute)
                    .hint_text("new attribute")
                    .desired_width(f32::INFINITY),
            );
            if ui.add(theme::subtle_button("Add")).clicked() {
                let name = app.norm.new_attribute.trim().to_ascii_lowercase();
                if !name.is_empty()
                    && !app
                        .norm
                        .attributes
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(&name))
                {
                    app.norm.attributes.push(name);
                    app.norm.new_attribute.clear();
                    app.norm.invalidate();
                }
            }
        });
        ui.add_space(8.0);

        theme::section(ui, "Functional dependencies");
        ui.add_space(4.0);
        for index in 0..app.norm.fds.len() {
            ui.horizontal(|ui| {
                ui.label(theme::muted("lhs"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.norm.fds[index].lhs).desired_width(110.0),
                );
            });
            ui.horizontal(|ui| {
                ui.label(theme::muted("rhs"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.norm.fds[index].rhs).desired_width(110.0),
                );
                if ui.small_button("x").clicked() {
                    app.norm.fds.remove(index);
                    app.norm.invalidate();
                }
            });
        }
        if ui.add(theme::subtle_button("Add dependency")).clicked() {
            app.norm.fds.push(FdInput::default());
        }
        if let Some(error) = &app.norm.error {
            ui.add_space(6.0);
            ui.colored_label(theme::DANGER, error);
        }
    });
}

fn results(app: &mut StudioApp, ui: &mut Ui) {
    let Some(analysis) = app.norm.analysis.clone() else {
        theme::card().show(ui, |ui| {
            ui.label(theme::muted(
                "Define attributes and dependencies, then press Analyze to see closures, \
                 candidate keys, the minimal cover, the normal form and a decomposition.",
            ));
        });
        return;
    };

    theme::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "Analysis");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let color = match analysis.normal_form {
                    NormalForm::Bcnf => theme::OK,
                    NormalForm::Third => theme::ACCENT,
                    NormalForm::Second => theme::AMBER,
                    NormalForm::First => theme::DANGER,
                };
                theme::pill(ui, analysis.normal_form.label(), color);
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            theme::stat_card(
                ui,
                "normal form",
                analysis.normal_form.label().to_string(),
                theme::ACCENT,
            );
            theme::stat_card(
                ui,
                "candidate keys",
                analysis.candidate_keys.len().to_string(),
                theme::VIOLET,
            );
            theme::stat_card(
                ui,
                "dependencies",
                analysis.fds.len().to_string(),
                theme::BLUE,
            );
            theme::stat_card(
                ui,
                "violations",
                analysis.violations.len().to_string(),
                if analysis.violations.is_empty() {
                    theme::OK
                } else {
                    theme::DANGER
                },
            );
        });
        ui.add_space(8.0);

        theme::section(ui, "Candidate keys");
        ui.add_space(4.0);
        if analysis.candidate_keys.is_empty() {
            ui.label(theme::muted("none"));
        } else {
            ui.horizontal_wrapped(|ui| {
                for key in &analysis.candidate_keys {
                    theme::badge(ui, &theory::set_text(key), theme::VIOLET);
                }
            });
        }
        ui.add_space(6.0);
        theme::section(ui, "Prime attributes");
        ui.add_space(4.0);
        theme::code_frame().show(ui, |ui| {
            ui.label(theme::mono(theory::set_text(&analysis.primes)));
        });
        ui.add_space(6.0);
        theme::section(ui, "Minimal cover");
        ui.add_space(4.0);
        theme::code_frame().show(ui, |ui| {
            for fd in &analysis.cover {
                ui.label(theme::mono(fd.to_string()));
            }
        });
    });

    ui.add_space(8.0);
    theme::card().show(ui, |ui| {
        theme::section(ui, "Attribute closure");
        ui.add_space(4.0);
        let mut seed = app.norm.closure_seed.clone();
        for attribute in analysis.attributes.iter() {
            let key = attribute.to_ascii_lowercase();
            let selected = seed.iter().any(|s| s == &key);
            if ui
                .selectable_label(selected, attribute.to_ascii_lowercase())
                .clicked()
            {
                if selected {
                    seed.retain(|s| s != &key);
                } else {
                    seed.push(key);
                }
            }
        }
        let seed_set: AttrSet = seed.iter().cloned().collect();
        let closure = closure_of(&seed_set, &analysis.fds);
        app.norm.closure_seed = seed;
        app.norm.closure_result = closure.clone();
        ui.add_space(6.0);
        ui.label(theme::mono(format!(
            "{} → {}",
            theory::set_text(&seed_set),
            theory::set_text(&closure)
        )));
        if closure == analysis.attributes {
            ui.label(theme::muted("the closure is a superkey"));
        }
    });

    if !analysis.violations.is_empty() {
        ui.add_space(8.0);
        theme::card().show(ui, |ui| {
            theme::section(ui, "Normal-form violations");
            ui.add_space(4.0);
            for violation in &analysis.violations {
                ui.horizontal(|ui| {
                    theme::dot(ui, theme::DANGER);
                    ui.label(
                        RichText::new(violation.level.label())
                            .size(11.0)
                            .strong()
                            .color(theme::AMBER),
                    );
                    ui.label(
                        RichText::new(&violation.reason)
                            .size(11.5)
                            .color(theme::TEXT),
                    );
                });
            }
        });
    }

    ui.add_space(8.0);
    theme::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "Decomposition");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (label, color) = if app.norm.selected_decomposition {
                    ("BCNF", theme::OK)
                } else {
                    ("3NF", theme::ACCENT)
                };
                theme::pill(ui, label, color);
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut app.norm.selected_decomposition, false, "3NF synthesis");
            ui.selectable_value(&mut app.norm.selected_decomposition, true, "BCNF");
        });
        ui.add_space(6.0);

        let schemas = if app.norm.selected_decomposition {
            &analysis.decomposition_bcnf
        } else {
            &analysis.decomposition_3nf
        };
        for schema in schemas {
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    schema.name,
                    theory::set_text(&schema.attributes)
                ))
                .monospace()
                .size(12.0)
                .color(theme::TEXT),
            );
        }
        ui.add_space(6.0);
        let (lossless, preserving) = if app.norm.selected_decomposition {
            (analysis.lossless_bcnf, analysis.preserving_bcnf)
        } else {
            (analysis.lossless_3nf, analysis.preserving_3nf)
        };
        ui.horizontal(|ui| {
            theme::dot(ui, if lossless { theme::OK } else { theme::DANGER });
            ui.label(theme::muted("lossless join"));
            theme::dot(ui, if preserving { theme::OK } else { theme::DANGER });
            ui.label(theme::muted("dependency preserving"));
        });

        let sql = decomposition_sql(schemas, &analysis.candidate_keys, &app.norm.types);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(theme::subtle_button("Copy DDL")).clicked() {
                app.editor.tabs[app.editor.active].sql = sql.clone();
                app.set_status(
                    "Decomposition DDL copied to the SQL editor",
                    StatusKind::Success,
                );
            }
            if ui.add(theme::accent_button("Create tables")).clicked() {
                match app.session.execute(&sql) {
                    Ok(_) => app.set_status("Decomposed relations created", StatusKind::Success),
                    Err(err) => app.set_status(format!("DDL failed: {err}"), StatusKind::Error),
                }
            }
        });
    });
}

fn analyze_now(app: &mut StudioApp) {
    let attributes = parse_attributes(&app.norm.attributes.join(", "));
    let fds: Vec<Fd> = app
        .norm
        .fds
        .iter()
        .map(|input| parse_fd(&input.lhs, &input.rhs))
        .filter(|fd| !fd.lhs.is_empty() && !fd.rhs.is_empty())
        .collect();
    match analyze(&app.norm.relation, &attributes, &fds) {
        Ok(analysis) => {
            app.norm.analysis = Some(analysis);
            app.norm.error = None;
            app.set_status("Normalization analysis complete", StatusKind::Success);
        }
        Err(err) => {
            app.norm.analysis = None;
            app.norm.error = Some(err.clone());
            app.set_status(format!("Analysis failed: {err}"), StatusKind::Error);
        }
    }
}
