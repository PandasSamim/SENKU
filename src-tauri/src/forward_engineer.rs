use std::collections::{HashMap, HashSet, VecDeque};

use serde::Deserialize;

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckIn {
    pub constraint_name: String,
    pub check_clause: String,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColIn {
    pub name: String,
    pub column_type: String,
    pub is_nullable: bool,
    pub column_key: String,
    pub extra: String,
    pub ordinal_position: u32,
    pub checks: Vec<CheckIn>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdxIn {
    pub index_name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub index_type: String,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableIn {
    pub name: String,
    pub engine: Option<String>,
    pub columns: Vec<ColIn>,
    pub primary_key: Vec<String>,
    pub indexes: Vec<IdxIn>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FkIn {
    pub constraint_name: String,
    pub table: String,
    pub column: String,
    pub referenced_table: String,
    pub referenced_column: String,
    pub delete_rule: String,
    pub update_rule: String,
    pub ordinal_position: u32,
    pub on_delete: Option<String>,
    pub on_update: Option<String>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelIn {
    pub database: String,
    pub tables: Vec<TableIn>,
    pub foreign_keys: Vec<FkIn>,
}

fn quote_ident(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

fn quote_list(names: &[&str]) -> String {
    names
        .iter()
        .map(|n| quote_ident(n))
        .collect::<Vec<_>>()
        .join(", ")
}

fn referential_rule(v: &str) -> &'static str {
    match v.trim().to_uppercase().as_str() {
        "CASCADE" => "CASCADE",
        "RESTRICT" => "RESTRICT",
        "SET NULL" => "SET NULL",
        "SET DEFAULT" => "SET DEFAULT",
        _ => "NO ACTION",
    }
}

fn normalize_check(clause: &str) -> String {
    let mut s = clause.trim().trim_end_matches(';').trim().to_string();
    if s.get(..5).map(|p| p.eq_ignore_ascii_case("CHECK")).unwrap_or(false) {
        s = s[5..].trim_start().to_string();
    }
    if s.starts_with('(') {
        s
    } else {
        format!("({s})")
    }
}

/// Kahn topological sort: parents (referenced tables) before children.
/// Self-references are ignored for ordering; tables left in cycles are
/// appended in original model order (their FKs are deferred to ALTERs).
fn topo_sort(model: &ModelIn) -> Vec<usize> {
    let index_of: HashMap<&str, usize> = model
        .tables
        .iter()
        .enumerate()
        .map(|(i, t)| (t.name.as_str(), i))
        .collect();
    let mut indegree = vec![0usize; model.tables.len()];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); model.tables.len()];
    for fk in &model.foreign_keys {
        let (Some(&child), Some(&parent)) = (
            index_of.get(fk.table.as_str()),
            index_of.get(fk.referenced_table.as_str()),
        ) else {
            continue;
        };
        if child == parent {
            continue;
        }
        if !children[parent].contains(&child) {
            children[parent].push(child);
            indegree[child] += 1;
        }
    }
    let mut ready: VecDeque<usize> = (0..model.tables.len())
        .filter(|&i| indegree[i] == 0)
        .collect();
    let mut ordered: Vec<usize> = Vec::with_capacity(model.tables.len());
    while let Some(n) = ready.pop_front() {
        ordered.push(n);
        for &child in &children[n] {
            indegree[child] -= 1;
            if indegree[child] == 0 {
                ready.push_back(child);
            }
        }
    }
    if ordered.len() < model.tables.len() {
        let seen: HashSet<usize> = ordered.iter().copied().collect();
        for i in 0..model.tables.len() {
            if !seen.contains(&i) {
                ordered.push(i);
            }
        }
    }
    ordered
}

fn group_fks<'a>(model: &'a ModelIn, table: &str) -> Vec<(String, Vec<&'a FkIn>)> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<&FkIn>> = HashMap::new();
    for fk in model.foreign_keys.iter().filter(|f| f.table == table) {
        if !groups.contains_key(&fk.constraint_name) {
            order.push(fk.constraint_name.clone());
        }
        groups
            .entry(fk.constraint_name.clone())
            .or_default()
            .push(fk);
    }
    order
        .into_iter()
        .map(|name| {
            let mut pairs = groups.remove(&name).unwrap_or_default();
            pairs.sort_by_key(|f| f.ordinal_position);
            (name, pairs)
        })
        .collect()
}

fn referential_clause(fk: &FkIn) -> String {
    let on_delete = referential_rule(fk.on_delete.as_deref().unwrap_or(&fk.delete_rule));
    let on_update = referential_rule(fk.on_update.as_deref().unwrap_or(&fk.update_rule));
    format!("ON DELETE {on_delete} ON UPDATE {on_update}")
}

/// Compiles a draft ErModel into a MySQL DDL script (CREATE TABLEs in
/// dependency order, deferred ALTER TABLE ... ADD CONSTRAINT for cycles).
pub fn compile(model: &ModelIn) -> Result<String, String> {
    let header = format!(
        "-- Forward engineered by DB Architect\n-- Database: {}\n\n",
        model.database
    );
    if model.tables.is_empty() {
        return Ok(format!("{header}-- (no tables)\n"));
    }

    let table_by_name: HashMap<&str, &TableIn> = model
        .tables
        .iter()
        .map(|t| (t.name.as_str(), t))
        .collect();

    let mut emitted: HashSet<&str> = HashSet::new();
    let mut deferred: Vec<String> = Vec::new();
    let mut statements: Vec<String> = Vec::new();

    for &ti in &topo_sort(model) {
        let table = &model.tables[ti];
        let col_names: HashSet<&str> =
            table.columns.iter().map(|c| c.name.as_str()).collect();
        let mut cols: Vec<&ColIn> = table.columns.iter().collect();
        cols.sort_by_key(|c| c.ordinal_position);

        let mut lines: Vec<String> = Vec::new();
        for col in &cols {
            let typ = col.column_type.trim();
            if typ.is_empty() {
                return Err(format!(
                    "Column `{}`.`{}` has an empty data type.",
                    table.name, col.name
                ));
            }
            let ai = col.extra.to_lowercase().contains("auto_increment");
            let mut line = format!("  {} {}", quote_ident(&col.name), typ);
            line += if col.is_nullable && !ai {
                " DEFAULT NULL"
            } else {
                " NOT NULL"
            };
            if ai {
                line += " AUTO_INCREMENT";
            }
            lines.push(line);
        }

        let pk: Vec<&str> = table
            .primary_key
            .iter()
            .map(|s| s.as_str())
            .filter(|n| col_names.contains(n))
            .collect();
        if !pk.is_empty() {
            lines.push(format!("  PRIMARY KEY ({})", quote_list(&pk)));
        }

        for idx in &table.indexes {
            if !idx.unique || idx.index_name == "PRIMARY" {
                continue;
            }
            let idx_cols: Vec<&str> = idx
                .columns
                .iter()
                .map(|s| s.as_str())
                .filter(|n| col_names.contains(n))
                .collect();
            if idx_cols.is_empty() {
                continue;
            }
            lines.push(format!(
                "  UNIQUE KEY {} ({})",
                quote_ident(&idx.index_name),
                quote_list(&idx_cols)
            ));
        }

        let mut seen_checks: HashSet<&str> = HashSet::new();
        for col in &cols {
            for chk in &col.checks {
                if !seen_checks.insert(chk.constraint_name.as_str()) {
                    continue;
                }
                lines.push(format!(
                    "  CONSTRAINT {} CHECK {}",
                    quote_ident(&chk.constraint_name),
                    normalize_check(&chk.check_clause)
                ));
            }
        }

        for (constraint, pairs) in group_fks(model, &table.name) {
            let parent = table_by_name.get(pairs[0].referenced_table.as_str());
            let valid: Vec<&&FkIn> = pairs
                .iter()
                .filter(|fk| {
                    col_names.contains(fk.column.as_str())
                        && parent
                            .map(|p| {
                                p.columns
                                    .iter()
                                    .any(|c| c.name == fk.referenced_column)
                            })
                            .unwrap_or(false)
                })
                .collect();
            if valid.is_empty() {
                continue;
            }
            let child_cols: Vec<&str> =
                valid.iter().map(|f| f.column.as_str()).collect();
            let ref_cols: Vec<&str> =
                valid.iter().map(|f| f.referenced_column.as_str()).collect();
            let first = valid[0];
            let clause = format!(
                "CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({}) {}",
                quote_ident(&constraint),
                quote_list(&child_cols),
                quote_ident(&first.referenced_table),
                quote_list(&ref_cols),
                referential_clause(first)
            );
            if first.referenced_table == table.name
                || emitted.contains(first.referenced_table.as_str())
            {
                lines.push(format!("  {clause}"));
            } else {
                deferred.push(format!(
                    "ALTER TABLE {} ADD {clause};",
                    quote_ident(&table.name)
                ));
            }
        }

        statements.push(format!(
            "CREATE TABLE {} (\n{}\n) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;",
            quote_ident(&table.name),
            lines.join(",\n")
        ));
        emitted.insert(table.name.as_str());
    }

    statements.extend(deferred);
    Ok(format!("{header}{}\n", statements.join("\n\n")))
}

#[tauri::command]
pub fn forward_engineer_ddl(model: ModelIn) -> Result<String, String> {
    compile(&model)
}
