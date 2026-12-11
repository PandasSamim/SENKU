//! Storage and B+tree visualizer: page map, slotted-page inspector, heap
//! chains and an interactive B+tree canvas with node occupancy.

use crate::app::{StatusKind, StudioApp};
use crate::theme;
use eframe::egui::{self, Align, Layout, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use senkudb_core::index::{BTreeInspection, BTreeNodeInspection, IndexDetails, IndexInspection};
use senkudb_core::storage::page::PageInspection;
use senkudb_core::value::Value;
use std::collections::HashMap;

/// One positioned node of the B+tree canvas.
#[derive(Clone)]
pub struct TreeNodeBox {
    pub node_id: u32,
    pub level: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub is_leaf: bool,
    pub keys: Vec<Value>,
    pub occupancy_pct: f64,
    pub entry_counts: Vec<usize>,
    pub next_leaf: Option<u32>,
}

/// Computed geometry for the whole tree.
#[derive(Clone, Default)]
pub struct TreeLayout {
    pub nodes: Vec<TreeNodeBox>,
    pub edges: Vec<(u32, u32)>,
    pub width: f32,
    pub height: f32,
}

/// Lay the B+tree out level by level: root on top, leaves at the bottom.
pub fn layout_tree(inspection: &BTreeInspection) -> TreeLayout {
    let node_height = 46.0_f32;
    let level_gap = 84.0_f32;
    let sibling_gap = 18.0_f32;
    let mut layout = TreeLayout::default();
    if inspection.levels.is_empty() {
        return layout;
    }
    let by_id: HashMap<u32, &BTreeNodeInspection> =
        inspection.nodes.iter().map(|n| (n.node_id, n)).collect();

    let level_count = inspection.levels.len();
    for (level_index, ids) in inspection.levels.iter().enumerate() {
        let max_keys = ids
            .iter()
            .filter_map(|id| by_id.get(id))
            .map(|n| n.keys.len())
            .max()
            .unwrap_or(1)
            .max(1);
        let width = (46.0 + max_keys as f32 * 34.0).max(96.0);
        let total = ids.len() as f32 * width + ids.len().saturating_sub(1) as f32 * sibling_gap;
        let mut x = 0.0_f32;
        for id in ids {
            let node = match by_id.get(id) {
                Some(node) => node,
                None => continue,
            };
            layout.nodes.push(TreeNodeBox {
                node_id: *id,
                level: level_index as u32,
                x,
                y: level_index as f32 * level_gap,
                width,
                height: node_height,
                is_leaf: node.is_leaf,
                keys: node.keys.clone(),
                occupancy_pct: node.occupancy_pct,
                entry_counts: node.entry_counts.clone(),
                next_leaf: node.next_leaf,
            });
            x += width + sibling_gap;
        }
        if level_index == 0 {
            layout.width = total;
        }
    }
    layout.height = (level_count.saturating_sub(1) as f32) * level_gap + node_height;

    // Parent → child edges.
    for node in &inspection.nodes {
        if node.is_leaf {
            continue;
        }
        for child in &node.children {
            layout.edges.push((node.node_id, *child));
        }
    }
    layout
}

/// Byte usage of a slotted page as a fraction of the payload area.
pub fn page_fill_ratio(page: &PageInspection) -> f64 {
    let total = page.used_bytes + page.free_space;
    if total == 0 {
        return 0.0;
    }
    page.used_bytes as f64 / total as f64
}

/// Total live tuples across a page chain.
pub fn chain_live_rows(chain: &[PageInspection]) -> usize {
    chain.iter().map(|p| p.live_records as usize).sum()
}

pub struct StorageState {
    pub selected_table: Option<String>,
    pub selected_index: Option<String>,
    pub selected_page: Option<u32>,
    pub chain: Vec<PageInspection>,
    pub page: Option<PageInspection>,
    pub page_map: Vec<(u32, String, usize, usize)>,
    pub index: Option<IndexInspection>,
    pub error: Option<String>,
    pub highlight_node: Option<u32>,
    pub zoom: f32,
}

impl Default for StorageState {
    fn default() -> Self {
        StorageState {
            selected_table: Some("students".to_string()),
            selected_index: None,
            selected_page: None,
            chain: Vec::new(),
            page: None,
            page_map: Vec::new(),
            index: None,
            error: None,
            highlight_node: None,
            zoom: 1.0,
        }
    }
}

impl StorageState {
    pub fn invalidate(&mut self) {
        self.chain.clear();
        self.page = None;
        self.page_map.clear();
        self.index = None;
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
            ui.label(theme::title("Storage & B+Tree Visualizer"));
            ui.label(theme::muted(
                "Page map · slotted-page layout · heap chains · live B+tree structure with \
                 node occupancy and leaf links",
            ));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(theme::accent_button("Refresh")).clicked() {
                refresh(app);
            }
            ui.add_space(4.0);
            if ui
                .add(theme::subtle_button("Load 300-row workload"))
                .clicked()
            {
                load_workload(app);
            }
        });
    });
    ui.add_space(8.0);

    let stats = app.session.db.storage.stats();
    ui.horizontal(|ui| {
        theme::stat_card(ui, "pages", stats.page_count.to_string(), theme::ACCENT);
        theme::stat_card(ui, "cached", stats.cached_pages.to_string(), theme::BLUE);
        theme::stat_card(ui, "dirty", stats.dirty_pages.to_string(), theme::AMBER);
        theme::stat_card(ui, "free", stats.free_pages.to_string(), theme::VIOLET);
        theme::stat_card(ui, "wal records", stats.wal.records.to_string(), theme::OK);
    });
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_min_width(300.0);
            selectors(app, ui);
        });
        ui.vertical(|ui| {
            tree_canvas(app, ui);
        });
    });
}

fn selectors(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        theme::section(ui, "Table heap chain");
        ui.add_space(4.0);
        let tables: Vec<(String, u32, u64)> = app
            .session
            .db
            .catalog
            .show_tables()
            .into_iter()
            .map(|t| {
                (
                    t.name.clone(),
                    t.first_page,
                    app.session.db.catalog.row_count(&t.name),
                )
            })
            .collect();
        egui::ComboBox::from_id_salt("storage_table")
            .selected_text(
                app.storage
                    .selected_table
                    .clone()
                    .unwrap_or_else(|| "pick a table".into()),
            )
            .show_ui(ui, |ui| {
                for (name, first_page, rows) in &tables {
                    if ui
                        .selectable_label(false, format!("{name} · {rows} rows"))
                        .clicked()
                    {
                        app.storage.selected_table = Some(name.clone());
                        app.storage.selected_page = None;
                        app.storage.page = None;
                        load_chain(app, *first_page);
                    }
                }
            });
        if !app.storage.chain.is_empty() {
            ui.add_space(6.0);
            for page in app.storage.chain.clone() {
                let selected = app.storage.selected_page == Some(page.page_id);
                let label = format!(
                    "page {} · {} · {} live",
                    page.page_id, page.page_type, page.live_records
                );
                if theme::list_row(ui, selected, &label, &format!("{} B", page.used_bytes))
                    .clicked()
                {
                    app.storage.selected_page = Some(page.page_id);
                    app.storage.page = Some(page.clone());
                }
            }
            ui.add_space(4.0);
            ui.label(theme::muted(format!(
                "{} page(s), {} live row(s)",
                app.storage.chain.len(),
                chain_live_rows(&app.storage.chain)
            )));
        }
        ui.add_space(10.0);

        theme::section(ui, "Page map · 4 KB blocks");
        ui.add_space(4.0);
        if app.storage.page_map.is_empty() {
            ui.label(theme::muted("press Refresh to scan the file"));
        } else {
            let page_map = app.storage.page_map.clone();
            egui::Grid::new("page_map")
                .num_columns(8)
                .spacing([3.0, 3.0])
                .show(ui, |ui| {
                    for chunk in page_map.chunks(8) {
                        for (page_id, page_type, used, live) in chunk {
                            let color = page_color(page_type);
                            let selected = app.storage.selected_page == Some(*page_id);
                            let (rect, response) = ui
                                .allocate_exact_size(egui::vec2(32.0, 36.0), egui::Sense::click());
                            let painter = ui.painter();
                            painter.rect_filled(
                                rect,
                                egui::CornerRadius::same(4),
                                color.gamma_multiply(if selected { 0.42 } else { 0.16 }),
                            );
                            painter.rect_stroke(
                                rect,
                                egui::CornerRadius::same(4),
                                Stroke::new(
                                    1.0_f32,
                                    if selected {
                                        theme::ACCENT
                                    } else {
                                        color.gamma_multiply(0.55)
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            painter.text(
                                egui::pos2(rect.center().x, rect.top() + 11.0),
                                egui::Align2::CENTER_CENTER,
                                page_id.to_string(),
                                egui::FontId::monospace(9.0),
                                theme::TEXT,
                            );
                            let ratio = (*used as f32 / 4096.0).clamp(0.0, 1.0);
                            painter.rect_filled(
                                Rect::from_min_size(
                                    egui::pos2(rect.left() + 3.0, rect.bottom() - 8.0),
                                    egui::vec2((rect.width() - 6.0) * ratio, 2.5),
                                ),
                                egui::CornerRadius::same(1),
                                color,
                            );
                            if response.clicked() {
                                app.storage.selected_page = Some(*page_id);
                                if let Ok(page) = app.session.db.storage.inspect_page(*page_id) {
                                    app.storage.page = Some(page);
                                }
                            }
                            response.on_hover_text(format!(
                                "page {page_id} · {page_type} · {used} B / 4096 B · {live} live"
                            ));
                        }
                        for _ in chunk.len()..8 {
                            ui.allocate_exact_size(egui::vec2(32.0, 36.0), egui::Sense::hover());
                        }
                        ui.end_row();
                    }
                });
        }

        ui.add_space(10.0);
        theme::section(ui, "Index");
        ui.add_space(4.0);
        let indexes: Vec<(String, String, usize)> = app
            .session
            .db
            .catalog
            .indexes
            .values()
            .map(|i| (i.name.clone(), i.kind.label().to_string(), i.btree_order))
            .collect();
        egui::ComboBox::from_id_salt("storage_index")
            .selected_text(
                app.storage
                    .selected_index
                    .clone()
                    .unwrap_or_else(|| "pick an index".into()),
            )
            .show_ui(ui, |ui| {
                for (name, kind, order) in &indexes {
                    if ui
                        .selectable_label(false, format!("{name} · {kind} · order {order}"))
                        .clicked()
                    {
                        load_index(app, name);
                    }
                }
            });
    });

    ui.add_space(8.0);
    theme::card().show(ui, |ui| {
        theme::section(ui, "Page inspector");
        ui.add_space(4.0);
        let Some(page) = app.storage.page.clone() else {
            ui.label(theme::muted("select a page from the chain or the page map"));
            return;
        };
        theme::key_value(ui, "page", &page.page_id.to_string());
        theme::key_value(ui, "type", &page.page_type);
        theme::key_value(ui, "lsn", &page.lsn.to_string());
        theme::key_value(ui, "next page", &page.next_page.to_string());
        theme::key_value(ui, "slots", &page.slot_count.to_string());
        theme::key_value(ui, "live", &page.live_records.to_string());
        theme::key_value(ui, "used", &format!("{} B", page.used_bytes));
        theme::key_value(ui, "free", &format!("{} B", page.free_space));
        theme::key_value(
            ui,
            "fragmentation",
            &format!("{} B", page.fragmentation_bytes),
        );
        ui.add_space(4.0);
        ui.label(theme::muted(format!(
            "fill ratio {:.1}%",
            page_fill_ratio(&page) * 100.0
        )));
        if !page.slots.is_empty() {
            ui.add_space(6.0);
            theme::section(ui, "Slot directory");
            ui.add_space(4.0);
            egui::Grid::new("page_slots")
                .num_columns(4)
                .spacing([12.0, 3.0])
                .show(ui, |ui| {
                    ui.label(theme::muted("slot"));
                    ui.label(theme::muted("offset"));
                    ui.label(theme::muted("length"));
                    ui.label(theme::muted("preview"));
                    ui.end_row();
                    for slot in &page.slots {
                        ui.label(RichText::new(slot.slot_id.to_string()).size(11.5));
                        ui.label(RichText::new(slot.offset.to_string()).size(11.5));
                        ui.label(RichText::new(slot.length.to_string()).size(11.5).color(
                            if slot.deleted {
                                theme::DANGER
                            } else {
                                theme::TEXT
                            },
                        ));
                        ui.label(theme::mono(format!("{:.20}", slot.preview)));
                        ui.end_row();
                    }
                });
        }
    });
}

fn page_color(page_type: &str) -> egui::Color32 {
    match page_type {
        "data" => theme::ACCENT,
        "index" => theme::VIOLET,
        "catalog" => theme::BLUE,
        "meta" => theme::AMBER,
        "overflow" => theme::DANGER,
        _ => theme::MUTED,
    }
}

fn tree_canvas(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "B+tree canvas");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::muted(format!(
                    "zoom {:.0}%",
                    app.storage.zoom * 100.0
                )));
                if ui.small_button("-").clicked() {
                    app.storage.zoom = (app.storage.zoom - 0.1).max(0.4);
                }
                if ui.small_button("+").clicked() {
                    app.storage.zoom = (app.storage.zoom + 0.1).min(2.0);
                }
            });
        });
        ui.add_space(4.0);

        let Some(inspection) = app.storage.index.clone() else {
            ui.label(theme::muted(
                "select an index to render its B+tree structure",
            ));
            return;
        };

        ui.horizontal(|ui| {
            theme::key_value(ui, "index", &inspection.name);
            theme::key_value(ui, "table", &inspection.table);
            theme::key_value(ui, "kind", &inspection.kind);
            theme::key_value(ui, "entries", &inspection.entries.to_string());
        });

        match &inspection.details {
            IndexDetails::BTree(tree) => {
                ui.horizontal(|ui| {
                    theme::key_value(ui, "order", &tree.order.to_string());
                    theme::key_value(ui, "height", &tree.height.to_string());
                    theme::key_value(ui, "nodes", &tree.node_count.to_string());
                    theme::key_value(ui, "leaves", &tree.leaf_count.to_string());
                    theme::key_value(ui, "root", &tree.root_page.to_string());
                });
                ui.add_space(6.0);
                draw_tree(app, ui, tree);
            }
            IndexDetails::Hash {
                buckets,
                empty_buckets,
                load_factor,
                ..
            } => {
                ui.label(theme::muted(format!(
                    "hash index · {buckets} buckets · {empty_buckets} empty · load factor \
                     {load_factor:.2}"
                )));
            }
            IndexDetails::Sequential {
                first_key,
                last_key,
                entries,
                ..
            } => {
                ui.label(theme::muted(format!(
                    "sequential index · {} entries · first {first_key:?} · last {last_key:?}",
                    entries.len()
                )));
            }
            IndexDetails::Heap {
                entries, unordered, ..
            } => {
                ui.label(theme::muted(format!(
                    "heap index · {} entries · unordered {unordered}",
                    entries.len()
                )));
            }
        }
    });
}

fn draw_tree(app: &mut StudioApp, ui: &mut Ui, tree: &BTreeInspection) {
    let layout = layout_tree(tree);
    if layout.nodes.is_empty() {
        ui.label(theme::muted("the index is empty"));
        return;
    }
    let zoom = app.storage.zoom;
    let size = Vec2::new(
        (layout.width * zoom + 40.0).max(200.0),
        (layout.height * zoom + 40.0).max(120.0),
    );
    let (response, painter) = ui.allocate_painter(size, egui::Sense::hover());
    let origin = response.rect.left_top() + Vec2::new(20.0, 20.0);

    let positions: HashMap<u32, Pos2> = layout
        .nodes
        .iter()
        .map(|n| (n.node_id, origin + Vec2::new(n.x * zoom, n.y * zoom)))
        .collect();

    // Edges first so nodes draw on top.
    for (parent, child) in &layout.edges {
        let (Some(from), Some(to)) = (positions.get(parent), positions.get(child)) else {
            continue;
        };
        let start = *from + Vec2::new(0.0, 44.0 * zoom);
        let end = *to;
        painter.line_segment(
            [start, end],
            Stroke::new(1.0_f32, theme::BORDER.gamma_multiply(1.4)),
        );
    }

    for node in &layout.nodes {
        let Some(pos) = positions.get(&node.node_id) else {
            continue;
        };
        let rect = Rect::from_min_size(*pos, Vec2::new(node.width * zoom, node.height * zoom));
        let color = if node.is_leaf {
            theme::ACCENT
        } else {
            theme::VIOLET
        };
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(6),
            color.gamma_multiply(0.16),
        );
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(6),
            Stroke::new(1.0_f32, color.gamma_multiply(0.8)),
            egui::StrokeKind::Middle,
        );
        painter.text(
            rect.left_top() + Vec2::new(6.0, 11.0),
            egui::Align2::LEFT_CENTER,
            format!("n{} · {}", node.node_id, node.level),
            egui::FontId::proportional(10.0),
            color,
        );
        painter.text(
            rect.right_top() + Vec2::new(-6.0, 11.0),
            egui::Align2::RIGHT_CENTER,
            format!("{:.0}%", node.occupancy_pct),
            egui::FontId::proportional(9.5),
            theme::MUTED,
        );
        // Keys, laid out left to right inside the node.
        let key_texts: Vec<String> = node.keys.iter().map(|k| format!("{k}")).collect();
        let mut x = rect.left() + 8.0;
        let limit = rect.right() - 6.0;
        for text in key_texts {
            let galley =
                painter.layout_no_wrap(text.clone(), egui::FontId::monospace(10.5), theme::TEXT);
            if x + galley.size().x > limit {
                painter.text(
                    egui::pos2(limit, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    "…",
                    egui::FontId::proportional(10.0),
                    theme::MUTED,
                );
                break;
            }
            let key_width = galley.size().x;
            painter.galley(
                egui::pos2(x, rect.center().y - key_width / 2.0),
                galley,
                theme::TEXT,
            );
            x += key_width + 8.0;
        }
        if node.is_leaf {
            let entries: usize = node.entry_counts.iter().sum();
            painter.text(
                rect.left_bottom() + Vec2::new(8.0, -8.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{entries} entr{}", if entries == 1 { "y" } else { "ies" }),
                egui::FontId::proportional(9.5),
                theme::MUTED,
            );
            if let Some(next) = node.next_leaf {
                painter.text(
                    rect.right_bottom() + Vec2::new(-8.0, -8.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("→ leaf {next}"),
                    egui::FontId::proportional(9.5),
                    theme::BLUE,
                );
            }
        }
    }
}

fn refresh(app: &mut StudioApp) {
    let mut map = Vec::new();
    let page_count = app.session.db.storage.page_count();
    for page_id in 1..=page_count {
        match app.session.db.storage.inspect_page(page_id) {
            Ok(page) => map.push((
                page.page_id,
                page.page_type.clone(),
                page.used_bytes,
                page.live_records as usize,
            )),
            Err(_) => continue,
        }
    }
    app.storage.page_map = map;
    if let Some(table) = app.storage.selected_table.clone() {
        if let Some(schema) = app.session.db.catalog.table(&table) {
            let first_page = schema.first_page;
            load_chain(app, first_page);
        }
    }
    if let Some(index) = app.storage.selected_index.clone() {
        load_index(app, &index);
    }
    app.set_status("Storage layout refreshed", StatusKind::Success);
}

fn load_chain(app: &mut StudioApp, first_page: u32) {
    if first_page == 0 {
        app.storage.chain.clear();
        app.storage.page = None;
        return;
    }
    match app.session.db.storage.inspect_chain(first_page) {
        Ok(chain) => {
            app.storage.chain = chain;
            app.storage.page = app.storage.chain.first().cloned();
            app.storage.selected_page = app.storage.chain.first().map(|p| p.page_id);
        }
        Err(err) => {
            app.storage.error = Some(err.to_string());
        }
    }
}

fn load_index(app: &mut StudioApp, name: &str) {
    app.storage.selected_index = Some(name.to_string());
    match app.session.db.inspect_index(name) {
        Some(inspection) => {
            app.storage.index = Some(inspection);
            app.storage.error = None;
        }
        None => {
            app.storage.index = None;
            app.storage.error = Some(format!("index '{name}' is not materialized"));
        }
    }
}

/// Create a larger table with a B+tree index so the tree has several levels.
fn load_workload(app: &mut StudioApp) {
    let mut sql = String::from(
        "CREATE TABLE IF NOT EXISTS orders_demo (order_id INT PRIMARY KEY, customer_id INT \
         NOT NULL, region VARCHAR(20) NOT NULL, total NUMBER NOT NULL);\n",
    );
    let mut values = Vec::new();
    for n in 1..=300 {
        values.push(format!(
            "({n}, {}, 'R{}', {})",
            1000 + n,
            n % 7,
            10 + (n % 90)
        ));
    }
    sql.push_str(&format!(
        "INSERT INTO orders_demo VALUES {};\n",
        values.join(", ")
    ));
    sql.push_str("CREATE INDEX idx_orders_customer ON orders_demo (customer_id);\n");
    match app.session.execute(&sql) {
        Ok(_) => {
            app.storage.selected_table = Some("orders_demo".to_string());
            app.storage.selected_index = Some("idx_orders_customer".to_string());
            refresh(app);
            app.set_status("300-row workload loaded", StatusKind::Success);
        }
        Err(err) => app.set_status(format!("Workload failed: {err}"), StatusKind::Error),
    }
}
