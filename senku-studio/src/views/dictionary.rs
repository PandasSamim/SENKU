//! Live data-dictionary browser: three-layer sidebar, object details,
//! system catalog tables and the External / Conceptual / Physical map.

use crate::app::{StatusKind, StudioApp};
use crate::theme;
use eframe::egui::{self, Align, Layout, RichText, Ui};
use senkudb_core::catalog::Privilege;
use senkudb_core::value::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    Table(String),
    View(String),
    Index(String),
    User(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DetailTab {
    Objects,
    SystemCatalog,
    Architecture,
}

struct Preview {
    key: String,
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
    message: String,
}

pub struct DictionaryState {
    search: String,
    selected: Option<Selection>,
    tab: DetailTab,
    system_table: String,
    preview: Option<Preview>,
}

impl Default for DictionaryState {
    fn default() -> Self {
        DictionaryState {
            search: String::new(),
            selected: None,
            tab: DetailTab::Objects,
            system_table: "SYS_TABLES".to_string(),
            preview: None,
        }
    }
}

impl DictionaryState {
    pub fn invalidate(&mut self) {
        self.preview = None;
    }

    fn select(&mut self, selection: Selection) {
        self.selected = Some(selection);
        self.tab = DetailTab::Objects;
        self.preview = None;
    }
}

pub fn sidebar(app: &mut StudioApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(theme::muted("FILTER"));
        ui.add(
            egui::TextEdit::singleline(&mut app.dict.search)
                .hint_text("table, view, index...")
                .desired_width(f32::INFINITY),
        );
    });
    ui.add_space(8.0);
    let needle = app.dict.search.trim().to_ascii_lowercase();

    egui::ScrollArea::vertical()
        .id_salt("dictionary_tree")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let catalog = &app.session.db.catalog;
            let tables: Vec<(String, u64, String)> = catalog
                .show_tables()
                .into_iter()
                .map(|t| {
                    (
                        t.name.clone(),
                        catalog.row_count(&t.name),
                        t.table_type.label().to_string(),
                    )
                })
                .filter(|(name, _, _)| needle.is_empty() || name.contains(&needle))
                .collect();
            let views: Vec<(String, usize)> = catalog
                .show_views()
                .into_iter()
                .map(|v| (v.name.clone(), v.columns.len()))
                .filter(|(name, _)| needle.is_empty() || name.contains(&needle))
                .collect();
            let indexes: Vec<(String, String)> = catalog
                .indexes
                .values()
                .map(|i| (i.name.clone(), i.table.clone()))
                .filter(|(name, table)| {
                    needle.is_empty() || name.contains(&needle) || table.contains(&needle)
                })
                .collect();
            let users: Vec<(String, bool)> = catalog
                .users
                .values()
                .map(|u| (u.username.clone(), u.is_admin()))
                .filter(|(name, _)| needle.is_empty() || name.contains(&needle))
                .collect();

            theme::layer_label(
                ui,
                "EXTERNAL LAYER",
                theme::VIOLET,
                views.len() + users.len(),
            );
            ui.label(theme::muted("views, users and privileges"));
            ui.add_space(3.0);
            for (name, columns) in views {
                let selected = app.dict.selected == Some(Selection::View(name.clone()));
                if theme::list_row(ui, selected, &name, &format!("view · {columns} col")).clicked()
                {
                    app.dict.select(Selection::View(name));
                }
            }
            for (name, admin) in users {
                let selected = app.dict.selected == Some(Selection::User(name.clone()));
                let role = if admin { "DBA" } else { "user" };
                if theme::list_row(ui, selected, &name, role).clicked() {
                    app.dict.select(Selection::User(name));
                }
            }

            ui.add_space(12.0);
            theme::layer_label(ui, "CONCEPTUAL LAYER", theme::ACCENT, tables.len());
            ui.label(theme::muted("tables, columns and constraints"));
            ui.add_space(3.0);
            for (name, rows, kind) in tables {
                let selected = app.dict.selected == Some(Selection::Table(name.clone()));
                let meta = format!("{rows} rows · {kind}");
                if theme::list_row(ui, selected, &name, &meta).clicked() {
                    app.dict.select(Selection::Table(name));
                }
            }

            ui.add_space(12.0);
            theme::layer_label(ui, "PHYSICAL LAYER", theme::AMBER, indexes.len());
            ui.label(theme::muted("heap pages and access paths"));
            ui.add_space(3.0);
            for (name, table) in indexes {
                let selected = app.dict.selected == Some(Selection::Index(name.clone()));
                if theme::list_row(ui, selected, &name, &format!("on {table}")).clicked() {
                    app.dict.select(Selection::Index(name));
                }
            }
            if app.dict.search.is_empty() && app.session.db.catalog.tables.is_empty() {
                ui.add_space(8.0);
                ui.label(theme::muted("No user tables yet."));
            }
        });
}

pub fn central(app: &mut StudioApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(theme::title("Data Dictionary"));
            ui.label(theme::muted(
                "Live catalog metadata · External / Conceptual / Physical layers",
            ));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            theme::pill(ui, "LIVE CATALOG", theme::ACCENT);
            ui.add_space(4.0);
            let tables = app.session.db.catalog.show_tables().len();
            let views = app.session.db.catalog.show_views().len();
            ui.label(theme::muted(format!("{tables} tables · {views} views")));
        });
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        for (tab, label) in [
            (DetailTab::Objects, "Schema objects"),
            (DetailTab::SystemCatalog, "System catalog"),
            (DetailTab::Architecture, "Three-layer map"),
        ] {
            let selected = app.dict.tab == tab;
            let button = if selected {
                theme::accent_button(label)
            } else {
                theme::subtle_button(label)
            };
            if ui.add(button).clicked() {
                app.dict.tab = tab;
            }
        }
    });
    ui.add_space(12.0);

    match app.dict.tab {
        DetailTab::Objects => object_detail(app, ui),
        DetailTab::SystemCatalog => system_catalog(app, ui),
        DetailTab::Architecture => architecture(app, ui),
    }
}

fn object_detail(app: &mut StudioApp, ui: &mut Ui) {
    let Some(selection) = app.dict.selected.clone() else {
        overview_cards(app, ui);
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt("object_detail")
        .auto_shrink([false, false])
        .show(ui, |ui| match selection {
            Selection::Table(name) => table_detail(app, ui, &name),
            Selection::View(name) => view_detail(app, ui, &name),
            Selection::Index(name) => index_detail(app, ui, &name),
            Selection::User(name) => user_detail(app, ui, &name),
        });
}

fn overview_cards(app: &mut StudioApp, ui: &mut Ui) {
    let catalog = &app.session.db.catalog;
    let stats = app.session.stats();
    let tables = catalog.show_tables().len();
    let columns: usize = catalog.show_tables().iter().map(|t| t.columns.len()).sum();
    let constraints = catalog.constraints.len();
    let indexes = catalog.indexes.len();
    let rows: u64 = catalog
        .show_tables()
        .iter()
        .map(|t| catalog.row_count(&t.name))
        .sum();

    ui.horizontal_wrapped(|ui| {
        theme::stat_card(ui, "TABLES", tables.to_string(), theme::ACCENT);
        theme::stat_card(ui, "COLUMNS", columns.to_string(), theme::BLUE);
        theme::stat_card(ui, "CONSTRAINTS", constraints.to_string(), theme::VIOLET);
        theme::stat_card(ui, "INDEXES", indexes.to_string(), theme::AMBER);
        theme::stat_card(ui, "STORED ROWS", rows.to_string(), theme::OK);
        theme::stat_card(ui, "4 KB PAGES", stats.page_count.to_string(), theme::TEXT);
    });
    ui.add_space(14.0);
    theme::card().show(ui, |ui| {
        ui.label(theme::heading("Select an object in the sidebar"));
        ui.add_space(4.0);
        ui.label(theme::muted(
            "The tree is grouped by the ANSI/SPARC three-layer architecture. \
             External objects are views and database users, conceptual objects are \
             base tables with columns and constraints, and physical objects are the \
             indexes and heap pages that store the rows.",
        ));
        ui.add_space(8.0);
        ui.label(theme::muted(
            "Tip: use the user switcher in the top bar to compare DBA and standard-user privileges.",
        ));
    });
    ui.add_space(12.0);
    table_summary(app, ui);
}

fn table_summary(app: &mut StudioApp, ui: &mut Ui) {
    let catalog = &app.session.db.catalog;
    let rows: Vec<(String, String, usize, usize, u64, u32)> = catalog
        .show_tables()
        .into_iter()
        .map(|t| {
            (
                t.name.clone(),
                t.owner.clone(),
                t.columns.len(),
                catalog.constraints_for(&t.name).len(),
                catalog.row_count(&t.name),
                t.first_page,
            )
        })
        .collect();
    theme::card().show(ui, |ui| {
        theme::section(ui, "Conceptual schema at a glance");
        ui.add_space(6.0);
        egui::Grid::new("table_summary_grid")
            .num_columns(6)
            .striped(true)
            .spacing([18.0, 6.0])
            .show(ui, |ui| {
                for header in [
                    "TABLE",
                    "OWNER",
                    "COLUMNS",
                    "CONSTRAINTS",
                    "ROWS",
                    "HEAP PAGE",
                ] {
                    ui.label(theme::muted(header));
                }
                ui.end_row();
                for (name, owner, columns, constraints, rows, page) in rows {
                    if ui.link(RichText::new(&name).color(theme::ACCENT)).clicked() {
                        app.dict.select(Selection::Table(name));
                    }
                    ui.label(owner);
                    ui.label(columns.to_string());
                    ui.label(constraints.to_string());
                    ui.label(rows.to_string());
                    ui.label(page.to_string());
                    ui.end_row();
                }
            });
    });
}

fn table_detail(app: &mut StudioApp, ui: &mut Ui, name: &str) {
    let Some(table) = app.session.db.catalog.table(name).cloned() else {
        ui.label(theme::muted("Table no longer exists."));
        return;
    };
    let constraints: Vec<(String, String, String, String)> = app
        .session
        .db
        .catalog
        .constraints_for(name)
        .into_iter()
        .map(|c| {
            let mut target = c.columns.join(", ");
            if let Some(ref_table) = &c.ref_table {
                target.push_str(&format!(" -> {}({})", ref_table, c.ref_columns.join(", ")));
            }
            if let Some(expr) = &c.check_expr {
                target.push_str(&format!(" : {expr}"));
            }
            (
                c.name.clone(),
                c.kind.label().to_string(),
                target,
                format!("{:?}/{:?}", c.on_delete, c.on_update),
            )
        })
        .collect();
    let indexes: Vec<(String, String, bool)> = app
        .session
        .db
        .catalog
        .indexes_for(name)
        .into_iter()
        .map(|i| (i.name.clone(), i.columns.join(", "), i.unique))
        .collect();

    detail_header(ui, &table.name, "BASE TABLE", theme::ACCENT);
    ui.horizontal_wrapped(|ui| {
        theme::pill(ui, table.table_type.label(), theme::BLUE);
        theme::pill(ui, &format!("owner: {}", table.owner), theme::VIOLET);
        if let Some(parent) = &table.parent {
            theme::pill(ui, &format!("parent: {parent}"), theme::AMBER);
        }
    });
    ui.add_space(10.0);
    theme::card().show(ui, |ui| {
        theme::key_value(ui, "Heap first page", &table.first_page.to_string());
        theme::key_value(
            ui,
            "Stored rows",
            &app.session.db.catalog.row_count(name).to_string(),
        );
        theme::key_value(ui, "Created", &table.created_at);
        theme::key_value(ui, "Columns", &table.columns.len().to_string());
    });
    ui.add_space(10.0);
    theme::card().show(ui, |ui| {
        theme::section(ui, "Columns");
        ui.add_space(6.0);
        egui::Grid::new("column_grid")
            .num_columns(5)
            .striped(true)
            .spacing([18.0, 6.0])
            .show(ui, |ui| {
                for header in ["#", "COLUMN", "DATA TYPE", "NULLABLE", "DEFAULT"] {
                    ui.label(theme::muted(header));
                }
                ui.end_row();
                for column in &table.columns {
                    ui.label(column.ordinal.to_string());
                    ui.label(RichText::new(&column.name).color(theme::ACCENT));
                    ui.label(theme::mono(column.data_type.to_string()));
                    ui.label(if column.nullable { "YES" } else { "NO" });
                    ui.label(column.default.clone().unwrap_or_else(|| "-".into()));
                    ui.end_row();
                }
            });
    });
    ui.add_space(10.0);
    theme::card().show(ui, |ui| {
        theme::section(ui, "Constraints");
        ui.add_space(6.0);
        if constraints.is_empty() {
            ui.label(theme::muted("No constraints declared."));
        } else {
            egui::Grid::new("constraint_grid")
                .num_columns(4)
                .striped(true)
                .spacing([16.0, 6.0])
                .show(ui, |ui| {
                    for header in ["NAME", "KIND", "COLUMNS / RULE", "ON DELETE / UPDATE"] {
                        ui.label(theme::muted(header));
                    }
                    ui.end_row();
                    for (cname, kind, target, actions) in constraints {
                        ui.label(cname);
                        ui.label(RichText::new(kind).color(theme::VIOLET));
                        ui.label(theme::mono(target));
                        ui.label(actions);
                        ui.end_row();
                    }
                });
        }
    });
    ui.add_space(10.0);
    theme::card().show(ui, |ui| {
        theme::section(ui, "Indexes on this table");
        ui.add_space(6.0);
        if indexes.is_empty() {
            ui.label(theme::muted("No secondary indexes."));
        }
        for (iname, columns, unique) in indexes {
            ui.horizontal(|ui| {
                if ui
                    .link(RichText::new(&iname).color(theme::ACCENT))
                    .clicked()
                {
                    app.dict.select(Selection::Index(iname));
                }
                ui.label(theme::mono(columns));
                if unique {
                    theme::pill(ui, "UNIQUE", theme::AMBER);
                }
            });
        }
    });
    ui.add_space(10.0);
    preview_section(app, ui, name, &format!("SELECT * FROM {name} LIMIT 8"));
}

fn view_detail(app: &mut StudioApp, ui: &mut Ui, name: &str) {
    let Some(view) = app.session.db.catalog.view(name).cloned() else {
        ui.label(theme::muted("View no longer exists."));
        return;
    };
    detail_header(ui, &view.name, "EXTERNAL VIEW", theme::VIOLET);
    ui.add_space(8.0);
    theme::card().show(ui, |ui| {
        theme::key_value(ui, "Owner", &view.owner);
        theme::key_value(ui, "Created", &view.created_at);
        theme::key_value(ui, "Columns", &view.columns.join(", "));
        ui.add_space(6.0);
        theme::section(ui, "View definition");
        ui.add_space(4.0);
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.label(theme::mono(&view.sql));
        });
    });
    ui.add_space(10.0);
    preview_section(app, ui, name, &format!("SELECT * FROM {name} LIMIT 8"));
}

fn index_detail(app: &mut StudioApp, ui: &mut Ui, name: &str) {
    let Some(index) = app.session.db.catalog.indexes.get(name).cloned() else {
        ui.label(theme::muted("Index no longer exists."));
        return;
    };
    detail_header(ui, &index.name, "PHYSICAL INDEX", theme::AMBER);
    ui.add_space(8.0);
    theme::card().show(ui, |ui| {
        theme::key_value(ui, "Table", &index.table);
        theme::key_value(ui, "Columns", &index.columns.join(", "));
        theme::key_value(ui, "Method", index.kind.label());
        theme::key_value(ui, "Mode", index.mode.label());
        theme::key_value(ui, "Density", index.density.label());
        theme::key_value(ui, "Unique", if index.unique { "yes" } else { "no" });
        theme::key_value(ui, "B+tree order", &index.btree_order.to_string());
        theme::key_value(ui, "Owner", &index.owner);
    });
    ui.add_space(10.0);
    theme::card().show(ui, |ui| {
        ui.label(theme::heading("Primary / secondary, dense / sparse"));
        ui.add_space(4.0);
        ui.label(theme::muted(
            "The index method selects the physical access path (heap, sequential, hash or multilevel B+tree). \
             Mode distinguishes primary from secondary indexes; density records whether every row has an entry \
             (dense) or only page anchors (sparse).",
        ));
    });
}

fn user_detail(app: &mut StudioApp, ui: &mut Ui, name: &str) {
    let Some(user) = app.session.db.catalog.user(name).cloned() else {
        ui.label(theme::muted("User no longer exists."));
        return;
    };
    let grants: Vec<(String, String, String)> = app
        .session
        .db
        .catalog
        .grants_for(name)
        .into_iter()
        .map(|g| {
            (
                g.object.clone(),
                g.privilege.label().to_string(),
                g.granted_by.clone(),
            )
        })
        .collect();
    detail_header(ui, &user.username, "EXTERNAL USER", theme::VIOLET);
    ui.horizontal_wrapped(|ui| {
        theme::pill(
            ui,
            if user.is_admin() {
                "DBA"
            } else {
                "STANDARD USER"
            },
            if user.is_admin() {
                theme::VIOLET
            } else {
                theme::BLUE
            },
        );
        if app.session.user_name() == user.username {
            theme::pill(ui, "CURRENT SESSION", theme::OK);
        }
    });
    ui.add_space(8.0);
    theme::card().show(ui, |ui| {
        theme::key_value(ui, "User id", &user.id.to_string());
        theme::key_value(ui, "Role", &user.role);
        theme::key_value(ui, "Created", &user.created_at);
        theme::key_value(ui, "Password", "salted SHA-256 hash (hidden)");
        ui.add_space(6.0);
        if ui
            .add(theme::subtle_button("Sign in as this user"))
            .clicked()
        {
            app.login.username = user.username.clone();
            app.login.password.clear();
            app.login.error = None;
            app.show_login = true;
        }
    });
    ui.add_space(10.0);
    theme::card().show(ui, |ui| {
        theme::section(ui, "Privileges");
        ui.add_space(6.0);
        if user.is_admin() {
            ui.label(theme::muted(
                "DBA role: unrestricted DDL and DML on every object.",
            ));
        } else if grants.is_empty() {
            ui.label(theme::muted(
                "No explicit grants: this user cannot read or modify tables.",
            ));
        } else {
            egui::Grid::new("grant_grid")
                .num_columns(3)
                .striped(true)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    for header in ["OBJECT", "PRIVILEGE", "GRANTED BY"] {
                        ui.label(theme::muted(header));
                    }
                    ui.end_row();
                    for (object, privilege, grantor) in grants {
                        ui.label(object);
                        ui.label(RichText::new(privilege).color(theme::ACCENT));
                        ui.label(grantor);
                        ui.end_row();
                    }
                });
        }
    });
    ui.add_space(10.0);
    theme::card().show(ui, |ui| {
        theme::section(ui, "Privilege demonstration");
        ui.add_space(4.0);
        ui.label(theme::muted(
            "admin/admin is the DBA and may create, alter and drop objects. alice/alice is a standard user with SELECT grants only, so INSERT, UPDATE, DELETE and DDL are rejected by senkudb-core.",
        ));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(theme::subtle_button("Check SELECT on students")).clicked() {
                check_privilege(app, Privilege::Select);
            }
            if ui.add(theme::subtle_button("Check DELETE on students")).clicked() {
                check_privilege(app, Privilege::Delete);
            }
        });
    });
}

fn check_privilege(app: &mut StudioApp, privilege: Privilege) {
    let user = app.session.user_name();
    let allowed = app
        .session
        .db
        .catalog
        .has_privilege(&user, "students", privilege);
    let text = format!(
        "{user}: {} on students = {}",
        privilege.label(),
        if allowed { "GRANTED" } else { "DENIED" }
    );
    app.set_status(
        text,
        if allowed {
            StatusKind::Success
        } else {
            StatusKind::Error
        },
    );
}

fn preview_section(app: &mut StudioApp, ui: &mut Ui, key: &str, sql: &str) {
    theme::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "Row preview");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(theme::subtle_button("Run preview")).clicked() {
                    app.dict.preview = None;
                }
            });
        });
        ui.add_space(6.0);
        if app.dict.preview.as_ref().map(|p| p.key.as_str()) != Some(key) {
            let result = app.session.execute(sql);
            app.dict.preview = Some(match result {
                Ok(results) => {
                    let mut preview = Preview {
                        key: key.to_string(),
                        columns: Vec::new(),
                        rows: Vec::new(),
                        message: "no rows returned".to_string(),
                    };
                    for result in results {
                        if let senkudb_core::executor::QueryResult::Rows {
                            columns,
                            rows,
                            message,
                        } = result
                        {
                            preview.columns = columns;
                            preview.rows = rows;
                            preview.message = message;
                        }
                    }
                    preview
                }
                Err(err) => Preview {
                    key: key.to_string(),
                    columns: Vec::new(),
                    rows: Vec::new(),
                    message: format!("error: {err}"),
                },
            });
        }
        if let Some(preview) = &app.dict.preview {
            value_grid(ui, "preview_grid", &preview.columns, &preview.rows, 8);
            ui.add_space(4.0);
            ui.label(theme::muted(&preview.message));
        }
    });
}

fn system_catalog(app: &mut StudioApp, ui: &mut Ui) {
    let names = [
        "SYS_USERS",
        "SYS_TABLES",
        "SYS_COLUMNS",
        "SYS_CONSTRAINTS",
        "SYS_VIEWS",
        "SYS_INDEXES",
    ];
    ui.horizontal(|ui| {
        ui.label(theme::muted("SYSTEM TABLE"));
        egui::ComboBox::from_id_salt("system_table")
            .selected_text(&app.dict.system_table)
            .show_ui(ui, |ui| {
                for name in names {
                    ui.selectable_value(&mut app.dict.system_table, name.to_string(), name);
                }
            });
        ui.add_space(8.0);
        ui.label(theme::muted(
            "Materialised on demand from the three catalog layers.",
        ));
    });
    ui.add_space(10.0);
    let selected = app.dict.system_table.clone();
    match app.session.db.catalog.system_table(&selected) {
        Some(table) => {
            theme::card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::heading(&table.name));
                    theme::pill(ui, &format!("{} rows", table.rows.len()), theme::ACCENT);
                });
                ui.add_space(8.0);
                egui::ScrollArea::both()
                    .id_salt("system_catalog_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        value_grid(ui, "system_grid", &table.columns, &table.rows, 200);
                    });
            });
        }
        None => {
            ui.label(theme::muted("Unknown system table."));
        }
    }
}

fn architecture(app: &mut StudioApp, ui: &mut Ui) {
    let catalog = &app.session.db.catalog;
    let stats = app.session.stats();
    let views = catalog.show_views().len();
    let users = catalog.users.len();
    let grants = catalog.grants.len();
    let tables = catalog.show_tables().len();
    let column_count: usize = catalog.show_tables().iter().map(|t| t.columns.len()).sum();
    let constraints = catalog.constraints.len();
    let indexes = catalog.indexes.len();
    let rows: u64 = catalog
        .show_tables()
        .iter()
        .map(|t| catalog.row_count(&t.name))
        .sum();

    egui::ScrollArea::vertical()
        .id_salt("architecture_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.columns(3, |columns| {
                let cards = [
                    (
                        "1 · EXTERNAL",
                        theme::VIOLET,
                        "User views and security",
                        vec![
                            format!("{views} views"),
                            format!("{users} users"),
                            format!("{grants} privilege grants"),
                            "Per-user logical view of the same data".to_string(),
                        ],
                    ),
                    (
                        "2 · CONCEPTUAL",
                        theme::ACCENT,
                        "Community logical schema",
                        vec![
                            format!("{tables} base tables"),
                            format!("{column_count} columns"),
                            format!("{constraints} constraints"),
                            "Keys, checks and referential integrity".to_string(),
                        ],
                    ),
                    (
                        "3 · PHYSICAL",
                        theme::AMBER,
                        "Pages, heaps and indexes",
                        vec![
                            format!("{} pages × {} B", stats.page_count, stats.page_size),
                            format!("{rows} stored rows"),
                            format!("{indexes} indexes"),
                            format!(
                                "{} cached · {} dirty pages",
                                stats.cached_pages, stats.dirty_pages
                            ),
                        ],
                    ),
                ];
                for (column, (title, color, subtitle, lines)) in columns.iter_mut().zip(cards) {
                    theme::card().show(column, |ui| {
                        ui.label(RichText::new(title).size(14.0).strong().color(color));
                        ui.label(theme::muted(subtitle));
                        ui.add_space(8.0);
                        for line in lines {
                            ui.label(RichText::new(line).size(12.5).color(theme::TEXT));
                        }
                    });
                }
            });
            ui.add_space(14.0);
            theme::card().show(ui, |ui| {
                theme::section(ui, "Physical storage");
                ui.add_space(6.0);
                egui::Grid::new("storage_stats")
                    .num_columns(4)
                    .spacing([22.0, 6.0])
                    .show(ui, |ui| {
                        for (label, value) in [
                            ("Database file", stats.path.clone()),
                            ("Page size", format!("{} bytes", stats.page_size)),
                            ("Free pages", stats.free_pages.to_string()),
                            (
                                "Active transaction",
                                stats
                                    .active_transaction
                                    .map(|t| t.to_string())
                                    .unwrap_or_else(|| "none".into()),
                            ),
                            ("WAL records", stats.wal.records.to_string()),
                            ("WAL bytes", stats.wal.bytes.to_string()),
                            ("Next WAL LSN", stats.wal.next_lsn.to_string()),
                            ("Cache", format!("{} pages", stats.cached_pages)),
                        ] {
                            ui.label(theme::muted(label));
                            ui.label(value);
                        }
                    });
            });
        });
}

fn detail_header(ui: &mut Ui, name: &str, kind: &str, color: eframe::egui::Color32) {
    ui.horizontal(|ui| {
        ui.label(theme::title(name));
        theme::pill(ui, kind, color);
    });
}

/// Read-only value grid shared by previews and SYS_* tables.
fn value_grid(ui: &mut Ui, id: &str, columns: &[String], rows: &[Vec<Value>], limit: usize) {
    if columns.is_empty() {
        ui.label(theme::muted("No result columns."));
        return;
    }
    egui::Grid::new(id)
        .num_columns(columns.len())
        .striped(true)
        .spacing([16.0, 5.0])
        .show(ui, |ui| {
            for column in columns {
                ui.label(theme::muted(column));
            }
            ui.end_row();
            for row in rows.iter().take(limit) {
                for value in row {
                    ui.label(theme::mono(value.to_string()));
                }
                ui.end_row();
            }
        });
    if rows.len() > limit {
        ui.label(theme::muted(format!("… {} more rows", rows.len() - limit)));
    }
}
