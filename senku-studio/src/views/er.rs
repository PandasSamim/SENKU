//! Interactive ER diagram designer: draggable entities, attribute kinds,
//! relationships with cardinality and ISA hierarchies, with one-click DDL.

use crate::app::{StatusKind, StudioApp};
use crate::theme;
use eframe::egui::{self, Align, Layout, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AttributeKind {
    Key,
    Partial,
    Multivalued,
    Derived,
    Plain,
}

impl AttributeKind {
    pub fn label(self) -> &'static str {
        match self {
            AttributeKind::Key => "key",
            AttributeKind::Partial => "partial",
            AttributeKind::Multivalued => "multivalued",
            AttributeKind::Derived => "derived",
            AttributeKind::Plain => "plain",
        }
    }

    pub fn marker(self) -> &'static str {
        match self {
            AttributeKind::Key => "#",
            AttributeKind::Partial => "(#)",
            AttributeKind::Multivalued => "{ }",
            AttributeKind::Derived => "/",
            AttributeKind::Plain => "",
        }
    }

    pub fn color(self) -> egui::Color32 {
        match self {
            AttributeKind::Key => theme::AMBER,
            AttributeKind::Partial => theme::VIOLET,
            AttributeKind::Multivalued => theme::BLUE,
            AttributeKind::Derived => theme::OK,
            AttributeKind::Plain => theme::TEXT,
        }
    }

    pub fn all() -> [AttributeKind; 5] {
        [
            AttributeKind::Key,
            AttributeKind::Partial,
            AttributeKind::Multivalued,
            AttributeKind::Derived,
            AttributeKind::Plain,
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    Strong,
    Weak,
}

impl EntityKind {
    pub fn label(self) -> &'static str {
        match self {
            EntityKind::Strong => "strong",
            EntityKind::Weak => "weak",
        }
    }

    pub fn color(self) -> egui::Color32 {
        match self {
            EntityKind::Strong => theme::ACCENT,
            EntityKind::Weak => theme::VIOLET,
        }
    }
}

#[derive(Clone)]
pub struct Attribute {
    pub name: String,
    pub kind: AttributeKind,
    pub data_type: String,
}

#[derive(Clone)]
pub struct Entity {
    pub name: String,
    pub kind: EntityKind,
    pub attributes: Vec<Attribute>,
    pub position: Pos2,
    /// ISA / specialization parent.
    pub parent: Option<String>,
    /// Owner entity of a weak entity.
    pub owner: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cardinality {
    One,
    Many,
}

impl Cardinality {
    pub fn label(self) -> &'static str {
        match self {
            Cardinality::One => "1",
            Cardinality::Many => "N",
        }
    }
}

#[derive(Clone)]
pub struct Relationship {
    pub name: String,
    pub from: String,
    pub to: String,
    pub left: Cardinality,
    pub right: Cardinality,
    pub identifying: bool,
}

pub struct ErState {
    pub entities: Vec<Entity>,
    pub relationships: Vec<Relationship>,
    pub selected: Option<usize>,
    pub dragging: Option<usize>,
    pub pan_offset: Vec2,
    pub show_ddl: bool,
    pub generated_sql: String,
    pub new_entity_name: String,
    pub new_entity_kind: EntityKind,
    pub new_relationship: Option<(String, String)>,
    pub relationship_name: String,
    pub relationship_left: Cardinality,
    pub relationship_right: Cardinality,
    pub relationship_identifying: bool,
    pub message: Option<String>,
}

fn attribute(name: &str, kind: AttributeKind, data_type: &str) -> Attribute {
    Attribute {
        name: name.into(),
        kind,
        data_type: data_type.into(),
    }
}

impl Default for ErState {
    fn default() -> Self {
        ErState {
            entities: vec![
                Entity {
                    name: "DEPARTMENT".into(),
                    kind: EntityKind::Strong,
                    attributes: vec![
                        attribute("dept_id", AttributeKind::Key, "INT"),
                        attribute("dept_name", AttributeKind::Plain, "VARCHAR(60)"),
                        attribute("budget", AttributeKind::Derived, "NUMBER"),
                    ],
                    position: Pos2::new(60.0, 70.0),
                    parent: None,
                    owner: None,
                },
                Entity {
                    name: "EMPLOYEE".into(),
                    kind: EntityKind::Strong,
                    attributes: vec![
                        attribute("emp_id", AttributeKind::Key, "INT"),
                        attribute("name", AttributeKind::Plain, "VARCHAR(60)"),
                        attribute("salary", AttributeKind::Plain, "NUMBER"),
                        attribute("phone", AttributeKind::Multivalued, "VARCHAR(20)"),
                    ],
                    position: Pos2::new(420.0, 70.0),
                    parent: None,
                    owner: None,
                },
                Entity {
                    name: "DEPENDENT".into(),
                    kind: EntityKind::Weak,
                    attributes: vec![
                        attribute("dep_name", AttributeKind::Partial, "VARCHAR(40)"),
                        attribute("relation", AttributeKind::Plain, "VARCHAR(20)"),
                    ],
                    position: Pos2::new(420.0, 380.0),
                    parent: None,
                    owner: Some("EMPLOYEE".into()),
                },
                Entity {
                    name: "VEHICLE".into(),
                    kind: EntityKind::Strong,
                    attributes: vec![
                        attribute("vehicle_id", AttributeKind::Key, "INT"),
                        attribute("price", AttributeKind::Plain, "NUMBER"),
                    ],
                    position: Pos2::new(60.0, 380.0),
                    parent: None,
                    owner: None,
                },
                Entity {
                    name: "CAR".into(),
                    kind: EntityKind::Strong,
                    attributes: vec![attribute("doors", AttributeKind::Plain, "INT")],
                    position: Pos2::new(60.0, 580.0),
                    parent: Some("VEHICLE".into()),
                    owner: None,
                },
            ],
            relationships: vec![
                Relationship {
                    name: "WORKS_FOR".into(),
                    from: "EMPLOYEE".into(),
                    to: "DEPARTMENT".into(),
                    left: Cardinality::Many,
                    right: Cardinality::One,
                    identifying: false,
                },
                Relationship {
                    name: "HAS_DEPENDENT".into(),
                    from: "EMPLOYEE".into(),
                    to: "DEPENDENT".into(),
                    left: Cardinality::One,
                    right: Cardinality::Many,
                    identifying: true,
                },
            ],
            selected: Some(0),
            dragging: None,
            pan_offset: Vec2::ZERO,
            show_ddl: false,
            generated_sql: String::new(),
            new_entity_name: "NEW_ENTITY".into(),
            new_entity_kind: EntityKind::Strong,
            new_relationship: None,
            relationship_name: "RELATES".into(),
            relationship_left: Cardinality::Many,
            relationship_right: Cardinality::One,
            relationship_identifying: false,
            message: None,
        }
    }
}

impl ErState {
    pub fn invalidate(&mut self) {}

    fn entity_index(&self, name: &str) -> Option<usize> {
        self.entities
            .iter()
            .position(|e| e.name.eq_ignore_ascii_case(name))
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
            ui.label(theme::title("ER Diagram Designer"));
            ui.label(theme::muted(
                "Drag entities on the canvas · strong / weak entities · key, partial, multivalued \
                 and derived attributes · relationships with cardinality · ISA hierarchies",
            ));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(theme::accent_button("Generate & run DDL")).clicked() {
                let sql = generate_ddl(&app.er);
                app.er.generated_sql = sql.clone();
                app.er.show_ddl = true;
                match app.session.execute(&sql) {
                    Ok(_) => app.set_status(
                        "Generated CREATE TABLE script executed successfully",
                        StatusKind::Success,
                    ),
                    Err(err) => app.set_status(format!("DDL failed: {err}"), StatusKind::Error),
                }
            }
            ui.add_space(4.0);
            if ui.add(theme::subtle_button("Preview SQL")).clicked() {
                app.er.generated_sql = generate_ddl(&app.er);
                app.er.show_ddl = true;
            }
        });
    });
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_min_width(258.0);
            palette(app, ui);
        });
        ui.vertical(|ui| {
            canvas(app, ui);
        });
    });

    if app.er.show_ddl {
        ddl_window(app, ui.ctx());
    }
}

fn palette(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        theme::section(ui, "Entities");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.er.new_entity_name).desired_width(130.0));
            egui::ComboBox::from_id_salt("entity_kind")
                .selected_text(app.er.new_entity_kind.label())
                .show_ui(ui, |ui| {
                    for kind in [EntityKind::Strong, EntityKind::Weak] {
                        ui.selectable_value(&mut app.er.new_entity_kind, kind, kind.label());
                    }
                });
        });
        if ui.add(theme::accent_button("Add entity")).clicked() {
            let name = app.er.new_entity_name.trim().to_ascii_uppercase();
            if name.is_empty() {
                app.er.message = Some("entity name cannot be empty".into());
            } else if app.er.entity_index(&name).is_some() {
                app.er.message = Some(format!("entity '{name}' already exists"));
            } else {
                let offset = app.er.entities.len() as f32 * 28.0;
                app.er.entities.push(Entity {
                    name,
                    kind: app.er.new_entity_kind,
                    attributes: vec![attribute(
                        "id",
                        if app.er.new_entity_kind == EntityKind::Weak {
                            AttributeKind::Partial
                        } else {
                            AttributeKind::Key
                        },
                        "INT",
                    )],
                    position: Pos2::new(760.0 + offset, 560.0),
                    parent: None,
                    owner: None,
                });
                app.set_status("Entity added to the diagram", StatusKind::Success);
            }
        }
        ui.add_space(10.0);
        theme::section(ui, "Relationship");
        ui.add_space(6.0);
        if app.er.new_relationship.is_none() {
            let names: Vec<String> = app.er.entities.iter().map(|e| e.name.clone()).collect();
            egui::ComboBox::from_id_salt("rel_from")
                .selected_text(
                    app.er
                        .new_relationship
                        .as_ref()
                        .map(|r| r.0.clone())
                        .unwrap_or_else(|| "from".into()),
                )
                .show_ui(ui, |ui| {
                    for name in &names {
                        if ui.selectable_label(false, name).clicked() {
                            app.er.new_relationship = Some((name.clone(), String::new()));
                        }
                    }
                });
            egui::ComboBox::from_id_salt("rel_to")
                .selected_text(
                    app.er
                        .new_relationship
                        .as_ref()
                        .map(|r| r.1.clone())
                        .unwrap_or_else(|| "to".into()),
                )
                .show_ui(ui, |ui| {
                    for name in &names {
                        if ui.selectable_label(false, name).clicked() {
                            if let Some(rel) = &mut app.er.new_relationship {
                                rel.1 = name.clone();
                            }
                        }
                    }
                });
        } else {
            let (from, to) = app.er.new_relationship.clone().unwrap();
            ui.label(format!("{from}  →  {to}"));
            ui.horizontal(|ui| {
                ui.label(theme::muted("name"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.er.relationship_name).desired_width(100.0),
                );
            });
            ui.horizontal(|ui| {
                ui.label(theme::muted("cardinality"));
                egui::ComboBox::from_id_salt("rel_left")
                    .selected_text(app.er.relationship_left.label())
                    .show_ui(ui, |ui| {
                        for card in [Cardinality::One, Cardinality::Many] {
                            ui.selectable_value(&mut app.er.relationship_left, card, card.label());
                        }
                    });
                egui::ComboBox::from_id_salt("rel_right")
                    .selected_text(app.er.relationship_right.label())
                    .show_ui(ui, |ui| {
                        for card in [Cardinality::One, Cardinality::Many] {
                            ui.selectable_value(&mut app.er.relationship_right, card, card.label());
                        }
                    });
            });
            ui.checkbox(
                &mut app.er.relationship_identifying,
                "identifying (weak relationship)",
            );
            ui.horizontal(|ui| {
                if ui.add(theme::accent_button("Add")).clicked() {
                    let from = app.er.new_relationship.as_ref().unwrap().0.clone();
                    let to = app.er.new_relationship.as_ref().unwrap().1.clone();
                    if from.is_empty() || to.is_empty() {
                        app.er.message = Some("pick both relationship endpoints".into());
                    } else {
                        app.er.relationships.push(Relationship {
                            name: app.er.relationship_name.trim().to_ascii_uppercase(),
                            from,
                            to,
                            left: app.er.relationship_left,
                            right: app.er.relationship_right,
                            identifying: app.er.relationship_identifying,
                        });
                        app.er.new_relationship = None;
                        app.set_status("Relationship added", StatusKind::Success);
                    }
                }
                if ui.add(theme::subtle_button("Cancel")).clicked() {
                    app.er.new_relationship = None;
                }
            });
        }
        ui.add_space(10.0);
        theme::section(ui, "Selected entity");
        ui.add_space(6.0);
        if let Some(index) = app.er.selected {
            if let Some(entity) = app.er.entities.get(index).cloned() {
                let name = entity.name.clone();
                let kind = entity.kind;
                ui.label(format!("{name} ({})", kind.label()));
                let attributes = entity.attributes.clone();
                for (attribute_index, attribute) in attributes.iter().enumerate() {
                    ui.horizontal(|ui| {
                        theme::dot(ui, attribute.kind.color());
                        ui.label(
                            RichText::new(format!(
                                "{} {} : {}",
                                attribute.kind.marker(),
                                attribute.name,
                                attribute.data_type
                            ))
                            .size(11.5),
                        );
                        if ui.small_button("x").clicked() {
                            if let Some(entity) = app.er.entities.get_mut(index) {
                                entity.attributes.remove(attribute_index);
                            }
                        }
                    });
                }
                ui.add_space(4.0);
                let mut attribute_name = String::new();
                let mut attribute_type = "VARCHAR(40)".to_string();
                let mut attribute_kind = AttributeKind::Plain;
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut attribute_name)
                            .hint_text("attribute")
                            .desired_width(96.0),
                    );
                    ui.add(egui::TextEdit::singleline(&mut attribute_type).desired_width(92.0));
                });
                egui::ComboBox::from_id_salt("attribute_kind")
                    .selected_text(attribute_kind.label())
                    .show_ui(ui, |ui| {
                        for kind in AttributeKind::all() {
                            ui.selectable_value(&mut attribute_kind, kind, kind.label());
                        }
                    });
                if ui.add(theme::accent_button("Add attribute")).clicked() {
                    if attribute_name.trim().is_empty() {
                        app.er.message = Some("attribute name cannot be empty".into());
                    } else if let Some(entity) = app.er.entities.get_mut(index) {
                        entity.attributes.push(Attribute {
                            name: attribute_name.trim().to_ascii_lowercase(),
                            kind: attribute_kind,
                            data_type: attribute_type.trim().to_ascii_uppercase(),
                        });
                    }
                }
                ui.add_space(6.0);
                let candidate_parents: Vec<String> = app
                    .er
                    .entities
                    .iter()
                    .filter(|other| other.name != name)
                    .map(|other| other.name.clone())
                    .collect();
                let current_parent = entity.parent.clone();
                let current_owner = entity.owner.clone();
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("isa_parent")
                        .selected_text(
                            current_parent
                                .clone()
                                .unwrap_or_else(|| "ISA parent".into()),
                        )
                        .show_ui(ui, |ui| {
                            for other in candidate_parents.iter() {
                                if ui.selectable_label(false, other).clicked() {
                                    if let Some(entity) = app.er.entities.get_mut(index) {
                                        entity.parent = Some(other.clone());
                                    }
                                }
                            }
                            if ui.selectable_label(false, "none").clicked() {
                                if let Some(entity) = app.er.entities.get_mut(index) {
                                    entity.parent = None;
                                }
                            }
                        });
                    if ui.add(theme::subtle_button("Delete entity")).clicked() {
                        app.er.entities.remove(index);
                        app.er.selected = None;
                        app.er.relationships.retain(|r| {
                            !r.from.eq_ignore_ascii_case(&name) && !r.to.eq_ignore_ascii_case(&name)
                        });
                    }
                });
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("weak_owner")
                        .selected_text(
                            current_owner
                                .clone()
                                .unwrap_or_else(|| "owner (weak)".into()),
                        )
                        .show_ui(ui, |ui| {
                            for other in candidate_parents.iter() {
                                if ui.selectable_label(false, other).clicked() {
                                    if let Some(entity) = app.er.entities.get_mut(index) {
                                        entity.owner = Some(other.clone());
                                    }
                                }
                            }
                            if ui.selectable_label(false, "none").clicked() {
                                if let Some(entity) = app.er.entities.get_mut(index) {
                                    entity.owner = None;
                                }
                            }
                        });
                });
            }
        } else {
            ui.label(theme::muted("click an entity on the canvas"));
        }
        if let Some(message) = &app.er.message {
            ui.add_space(6.0);
            ui.colored_label(theme::DANGER, message);
        }
    });
}

fn entity_accent(entity: &Entity) -> egui::Color32 {
    if entity.parent.is_some() {
        theme::VIOLET
    } else if entity.kind == EntityKind::Weak {
        theme::AMBER
    } else {
        theme::BLUE
    }
}

fn canvas(app: &mut StudioApp, ui: &mut Ui) {
    theme::card().show(ui, |ui| {
        let available = ui.available_size();
        let (response, painter) = ui.allocate_painter(available, egui::Sense::click_and_drag());
        let rect = response.rect;
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(theme::RADIUS_CARD),
            egui::Color32::from_rgb(10, 14, 20),
        );

        // Subtle dot-grid background that pans with the canvas.
        theme::dot_grid(
            &painter,
            rect,
            26.0,
            app.er.pan_offset,
            theme::BORDER.gamma_multiply(0.55),
        );

        // Pan with drag on empty space.
        if response.dragged() && app.er.dragging.is_none() {
            app.er.pan_offset += response.drag_delta();
        }

        let offset = app.er.pan_offset;

        // Relationships first, under the boxes: smooth bezier connectors.
        for relationship in &app.er.relationships {
            let from = app.er.entities.iter().find(|e| e.name == relationship.from);
            let to = app.er.entities.iter().find(|e| e.name == relationship.to);
            let (Some(from), Some(to)) = (from, to) else {
                continue;
            };
            let start = from.position + offset + Vec2::new(95.0, 27.0);
            let end = to.position + offset + Vec2::new(95.0, 27.0);
            let color = if relationship.identifying {
                theme::AMBER
            } else {
                theme::BORDER.gamma_multiply(1.5)
            };
            let width = if relationship.identifying { 2.0 } else { 1.5 };
            theme::connector(&painter, start, end, color, width, true);

            // Endpoint cardinality badges.
            let endpoint = |painter: &egui::Painter, center: egui::Pos2, label: &str| {
                painter.circle_filled(center, 9.0, theme::SURFACE);
                painter.circle_stroke(center, 9.0, Stroke::new(1.0_f32, color));
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(9.5),
                    color,
                );
            };
            endpoint(&painter, start, relationship.left.label());
            endpoint(&painter, end, relationship.right.label());

            // Relationship label pill at the midpoint.
            let mid = egui::Pos2::new((start.x + end.x) * 0.5, (start.y + end.y) * 0.5);
            let label = format!(
                "{} {}:{}",
                relationship.name,
                relationship.left.label(),
                relationship.right.label()
            );
            let galley =
                painter.layout_no_wrap(label, egui::FontId::proportional(10.0), theme::TEXT);
            let pad = Vec2::new(7.0, 3.0);
            let pill = Rect::from_center_size(mid, galley.size() + pad * 2.0);
            painter.rect_filled(pill, egui::CornerRadius::same(5), theme::SURFACE);
            painter.rect_stroke(
                pill,
                egui::CornerRadius::same(5),
                Stroke::new(1.0_f32, theme::BORDER),
                egui::StrokeKind::Inside,
            );
            painter.galley(pill.min + pad, galley, theme::TEXT);
        }

        // ISA hierarchies.
        for entity in &app.er.entities {
            let Some(parent) = &entity.parent else {
                continue;
            };
            let Some(parent_entity) = app.er.entities.iter().find(|e| &e.name == parent) else {
                continue;
            };
            let start = entity.position + offset + Vec2::new(95.0, 0.0);
            let end = parent_entity.position + offset + Vec2::new(95.0, 54.0);
            theme::connector(
                &painter,
                start,
                end,
                theme::VIOLET.gamma_multiply(0.85),
                1.6,
                false,
            );
            painter.text(
                end + Vec2::new(8.0, 0.0),
                egui::Align2::LEFT_CENTER,
                "ISA",
                egui::FontId::proportional(9.5),
                theme::VIOLET,
            );
        }

        // Entities: elevated cards with coloured header bars.
        let entities = app.er.entities.clone();
        for (index, entity) in entities.iter().enumerate() {
            let width = 190.0;
            let header = 28.0;
            let row = 20.0;
            let padding = 9.0;
            let height = header + entity.attributes.len() as f32 * row + padding;
            let box_rect = Rect::from_min_size(entity.position + offset, Vec2::new(width, height));
            let accent = entity_accent(entity);
            let selected = app.er.selected == Some(index);

            // Shadow + body.
            theme::shadow(&painter, box_rect, theme::RADIUS_CARD as f32, 1.0);
            painter.rect_filled(
                box_rect,
                egui::CornerRadius::same(theme::RADIUS_CARD),
                theme::CARD,
            );

            // Header bar.
            let header_rect =
                Rect::from_min_size(box_rect.min, Vec2::new(width, header)).intersect(box_rect);
            painter.rect_filled(
                header_rect,
                egui::CornerRadius {
                    nw: theme::RADIUS_CARD,
                    ne: theme::RADIUS_CARD,
                    sw: 0,
                    se: 0,
                },
                accent.gamma_multiply(0.2),
            );
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(box_rect.left(), header_rect.bottom() - 1.5),
                    Vec2::new(width, 1.5),
                ),
                egui::CornerRadius::ZERO,
                accent.gamma_multiply(0.7),
            );

            if entity.kind == EntityKind::Weak {
                // Double rectangle marks a weak entity.
                painter.rect_stroke(
                    box_rect.shrink(3.0),
                    egui::CornerRadius::same(6),
                    Stroke::new(1.0_f32, theme::AMBER.gamma_multiply(0.7)),
                    egui::StrokeKind::Inside,
                );
            }
            painter.rect_stroke(
                box_rect,
                egui::CornerRadius::same(theme::RADIUS_CARD),
                Stroke::new(
                    if selected { 2.0_f32 } else { 1.0_f32 },
                    if selected {
                        theme::ACCENT
                    } else {
                        theme::BORDER
                    },
                ),
                egui::StrokeKind::Inside,
            );

            painter.text(
                egui::pos2(box_rect.left() + 12.0, header_rect.center().y),
                egui::Align2::LEFT_CENTER,
                entity.name.clone(),
                egui::FontId {
                    family: theme::display_font().family,
                    size: 12.5,
                },
                theme::TEXT,
            );
            painter.text(
                egui::pos2(box_rect.right() - 10.0, header_rect.center().y),
                egui::Align2::RIGHT_CENTER,
                if entity.parent.is_some() {
                    "isa"
                } else {
                    entity.kind.label()
                },
                egui::FontId {
                    family: theme::body_font().family,
                    size: 9.5,
                },
                accent,
            );

            for (attribute_index, attribute) in entity.attributes.iter().enumerate() {
                let y = box_rect.top() + header + attribute_index as f32 * row + row / 2.0;
                if attribute_index % 2 == 1 {
                    painter.rect_filled(
                        Rect::from_min_size(
                            egui::pos2(box_rect.left() + 1.0, y - row / 2.0),
                            Vec2::new(box_rect.width() - 2.0, row),
                        ),
                        egui::CornerRadius::ZERO,
                        egui::Color32::from_rgb(255, 255, 255).gamma_multiply(0.018),
                    );
                }
                let marker = attribute.kind.marker();
                if !marker.is_empty() {
                    painter.text(
                        egui::pos2(box_rect.left() + 12.0, y),
                        egui::Align2::LEFT_CENTER,
                        marker,
                        egui::FontId::proportional(10.0),
                        attribute.kind.color(),
                    );
                }
                painter.text(
                    egui::pos2(box_rect.left() + 34.0, y),
                    egui::Align2::LEFT_CENTER,
                    attribute.name.clone(),
                    egui::FontId {
                        family: theme::body_font().family,
                        size: 11.5,
                    },
                    theme::TEXT,
                );
                painter.text(
                    egui::pos2(box_rect.right() - 10.0, y),
                    egui::Align2::RIGHT_CENTER,
                    attribute.data_type.clone(),
                    egui::FontId::monospace(9.5),
                    theme::MUTED,
                );
            }

            let response = ui.interact(
                box_rect,
                ui.id().with(("entity", index)),
                egui::Sense::click_and_drag(),
            );
            if response.clicked() {
                app.er.selected = Some(index);
            }
            if response.dragged() {
                app.er.dragging = Some(index);
                let delta = response.drag_delta();
                if let Some(entity) = app.er.entities.get_mut(index) {
                    entity.position += delta;
                }
            }
        }
        if !response.dragged() {
            app.er.dragging = None;
        }
        if response.clicked() && app.er.dragging.is_none() {
            let click = response.interact_pointer_pos();
            let hit = click.and_then(|click| {
                app.er.entities.iter().position(|entity| {
                    let box_rect = Rect::from_min_size(
                        entity.position + offset,
                        Vec2::new(190.0, 28.0 + entity.attributes.len() as f32 * 20.0 + 9.0),
                    );
                    box_rect.contains(click)
                })
            });
            if hit.is_none() {
                app.er.selected = None;
            }
        }
    });
}

/// Build a `CREATE TABLE` script from the diagram.
pub fn generate_ddl(state: &ErState) -> String {
    let mut sql = String::new();
    let mut multivalued_tables: Vec<(String, String, String)> = Vec::new();

    for entity in &state.entities {
        let table = entity.name.to_ascii_lowercase();
        sql.push_str(&format!(
            "-- {} entity: {}\n",
            entity.kind.label(),
            entity.name
        ));
        let mut column_defs: Vec<String> = Vec::new();
        let mut key_columns: Vec<String> = Vec::new();
        let mut owner_fk: Option<(String, String, String)> = None;

        for attribute in &entity.attributes {
            match attribute.kind {
                AttributeKind::Key => {
                    column_defs.push(format!(
                        "{} {} NOT NULL",
                        attribute.name, attribute.data_type
                    ));
                    key_columns.push(attribute.name.clone());
                }
                AttributeKind::Partial => {
                    column_defs.push(format!(
                        "{} {} NOT NULL",
                        attribute.name, attribute.data_type
                    ));
                    if entity.kind == EntityKind::Weak {
                        // Weak entities are identified by owner key + partial key.
                        key_columns.push(attribute.name.clone());
                    }
                }
                AttributeKind::Derived => {
                    // Derived attributes are computed, not stored.
                    sql.push_str(&format!(
                        "--   derived attribute {}.{} (computed)\n",
                        entity.name, attribute.name
                    ));
                }
                AttributeKind::Multivalued => {
                    multivalued_tables.push((
                        format!("{}_{}", table, attribute.name),
                        table.clone(),
                        attribute.name.clone(),
                    ));
                    sql.push_str(&format!(
                        "--   multivalued attribute {}.{} stored in {}_{}\n",
                        entity.name, attribute.name, table, attribute.name
                    ));
                }
                AttributeKind::Plain => {
                    column_defs.push(format!("{} {}", attribute.name, attribute.data_type));
                }
            }
        }

        if entity.kind == EntityKind::Weak {
            if let Some(owner) = &entity.owner {
                let owner_table = owner.to_ascii_lowercase();
                let owner_key = state
                    .entities
                    .iter()
                    .find(|e| &e.name == owner)
                    .and_then(|e| e.attributes.iter().find(|a| a.kind == AttributeKind::Key))
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| "id".to_string());
                let fk_column = format!("{}_fk", owner_key);
                column_defs.push(format!("{} INT NOT NULL", fk_column));
                key_columns.push(fk_column.clone());
                owner_fk = Some((fk_column, owner_table, owner_key));
            }
        }

        let mut table_constraints: Vec<String> = Vec::new();
        if !key_columns.is_empty() {
            table_constraints.push(format!("PRIMARY KEY ({})", key_columns.join(", ")));
        }
        if let Some((fk_column, owner_table, owner_key)) = &owner_fk {
            table_constraints.push(format!(
                "FOREIGN KEY ({fk_column}) REFERENCES {owner_table}({owner_key}) ON DELETE CASCADE"
            ));
        }

        let mut body = column_defs;
        body.extend(table_constraints);
        let inherits = entity
            .parent
            .as_ref()
            .map(|parent| format!(" INHERITS ({})", parent.to_ascii_lowercase()))
            .unwrap_or_default();
        sql.push_str(&format!(
            "CREATE TABLE {table} (\n  {}\n){inherits};\n",
            body.join(",\n  ")
        ));
    }

    for (table, owner_table, attribute) in multivalued_tables {
        let owner_key = state
            .entities
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(&owner_table))
            .and_then(|e| e.attributes.iter().find(|a| a.kind == AttributeKind::Key))
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "id".to_string());
        sql.push_str(&format!(
            "-- multivalued attribute {attribute} of {owner_table}\n\
             CREATE TABLE {table} (\n  \
             {owner_key} INT NOT NULL,\n  \
             {attribute} VARCHAR(100) NOT NULL,\n  \
             PRIMARY KEY ({owner_key}, {attribute}),\n  \
             FOREIGN KEY ({owner_key}) REFERENCES {owner_table}({owner_key}) ON DELETE CASCADE\n\
             );\n"
        ));
    }

    for relationship in &state.relationships {
        sql.push_str(&format!(
            "-- relationship {} : {} {} : {}{}\n",
            relationship.name,
            relationship.from,
            relationship.left.label(),
            relationship.right.label(),
            if relationship.identifying {
                " (identifying)"
            } else {
                ""
            }
        ));
    }
    sql
}

fn ddl_window(app: &mut StudioApp, ctx: &egui::Context) {
    let mut open = app.er.show_ddl;
    egui::Window::new("Generated DDL")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(620.0)
        .default_height(420.0)
        .show(ctx, |ui| {
            egui::ScrollArea::both().show(ui, |ui| {
                ui.label(theme::mono(&app.er.generated_sql));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add(theme::accent_button("Execute")).clicked() {
                    let sql = app.er.generated_sql.clone();
                    match app.session.execute(&sql) {
                        Ok(_) => app.set_status(
                            "Generated CREATE TABLE script executed successfully",
                            StatusKind::Success,
                        ),
                        Err(err) => app.set_status(format!("DDL failed: {err}"), StatusKind::Error),
                    }
                }
                if ui.add(theme::subtle_button("Copy to SQL editor")).clicked() {
                    app.editor.tabs[app.editor.active].sql = app.er.generated_sql.clone();
                    app.set_status("DDL copied to the SQL editor", StatusKind::Success);
                }
            });
        });
    app.er.show_ddl = open;
}

/// Multivalued attributes are materialised into their own relation.
pub fn multivalued_tables(state: &ErState) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for entity in &state.entities {
        for attribute in &entity.attributes {
            if attribute.kind == AttributeKind::Multivalued {
                out.insert(
                    format!("{}_{}", entity.name.to_ascii_lowercase(), attribute.name),
                    entity.name.clone(),
                );
            }
        }
    }
    out
}
