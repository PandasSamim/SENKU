use std::collections::HashMap;

use serde::Serialize;
use sqlx::Row;

use crate::db::{get_pool, DbState};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckConstraintInfo {
    pub constraint_name: String,
    pub check_clause: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    pub column_type: String,
    pub is_nullable: bool,
    pub column_key: String,
    pub extra: String,
    pub ordinal_position: u32,
    pub checks: Vec<CheckConstraintInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexInfo {
    pub index_name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub index_type: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerInfo {
    pub trigger_name: String,
    pub timing: String,
    pub event: String,
    pub action_statement: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    pub name: String,
    pub engine: Option<String>,
    pub columns: Vec<ColumnInfo>,
    pub primary_key: Vec<String>,
    pub indexes: Vec<IndexInfo>,
    pub triggers: Vec<TriggerInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyInfo {
    pub constraint_name: String,
    pub table: String,
    pub column: String,
    pub referenced_table: String,
    pub referenced_column: String,
    pub delete_rule: String,
    pub update_rule: String,
    pub ordinal_position: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaSnapshot {
    pub database: String,
    pub tables: Vec<TableInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
}

fn get_string(row: &sqlx::mysql::MySqlRow, idx: usize) -> String {
    if let Ok(v) = row.try_get::<String, usize>(idx) {
        return v;
    }
    if let Ok(bytes) = row.try_get::<Vec<u8>, usize>(idx) {
        return String::from_utf8_lossy(&bytes).into_owned();
    }
    String::new()
}

fn get_opt_string(row: &sqlx::mysql::MySqlRow, idx: usize) -> Option<String> {
    row.try_get::<Option<String>, usize>(idx).unwrap_or(None)
}

fn get_u32(row: &sqlx::mysql::MySqlRow, idx: usize) -> u32 {
    if let Ok(v) = row.try_get::<u32, usize>(idx) {
        return v;
    }
    if let Ok(v) = row.try_get::<i64, usize>(idx) {
        return u32::try_from(v).unwrap_or(u32::MAX);
    }
    0
}

/// Extracts `backticked` identifiers from a normalized CHECK clause,
/// e.g. "`marks` >= 0 and `marks` <= 100" -> ["marks"].
fn backtick_identifiers(clause: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_tick = false;
    for ch in clause.chars() {
        match ch {
            '`' => {
                if in_tick {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                    in_tick = false;
                } else {
                    in_tick = true;
                }
            }
            _ if in_tick => cur.push(ch),
            _ => {}
        }
    }
    out
}

/// Reverse-engineers one database from INFORMATION_SCHEMA.
/// Returns base tables with columns/storage engines and foreign keys
/// (including DELETE/UPDATE rules) as a single snapshot.
#[tauri::command]
pub async fn introspect_schema(
    database: String,
    state: tauri::State<'_, DbState>,
) -> Result<SchemaSnapshot, String> {
    let database = database.trim().to_string();
    if database.is_empty() {
        return Err("Select a database first.".to_string());
    }

    let pool = get_pool(state.inner())?;

    let table_rows = sqlx::query(
        "SELECT CAST(TABLE_NAME AS CHAR), CAST(ENGINE AS CHAR) \
         FROM INFORMATION_SCHEMA.TABLES \
         WHERE TABLE_SCHEMA = ? AND TABLE_TYPE = 'BASE TABLE' \
         ORDER BY TABLE_NAME",
    )
    .bind(&database)
    .fetch_all(&pool)
    .await
    .map_err(|e| format!("Failed to introspect tables: {e}"))?;

    let mut tables: Vec<TableInfo> = Vec::with_capacity(table_rows.len());
    let mut table_index: HashMap<String, usize> = HashMap::with_capacity(table_rows.len());
    for row in &table_rows {
        let name = get_string(row, 0);
        table_index.insert(name.clone(), tables.len());
        tables.push(TableInfo {
            name,
            engine: get_opt_string(row, 1),
            columns: Vec::new(),
            primary_key: Vec::new(),
            indexes: Vec::new(),
            triggers: Vec::new(),
        });
    }

    let column_rows = sqlx::query(
        "SELECT CAST(TABLE_NAME AS CHAR), CAST(COLUMN_NAME AS CHAR), CAST(COLUMN_TYPE AS CHAR), \
                CAST(IS_NULLABLE AS CHAR), CAST(COLUMN_KEY AS CHAR), CAST(EXTRA AS CHAR), ORDINAL_POSITION \
         FROM INFORMATION_SCHEMA.COLUMNS \
         WHERE TABLE_SCHEMA = ? \
         ORDER BY TABLE_NAME, ORDINAL_POSITION",
    )
    .bind(&database)
    .fetch_all(&pool)
    .await
    .map_err(|e| format!("Failed to introspect columns: {e}"))?;

    for row in &column_rows {
        let table_name = get_string(row, 0);
        let Some(&idx) = table_index.get(&table_name) else {
            continue;
        };
        let column_key = get_string(row, 4);
        let column = ColumnInfo {
            name: get_string(row, 1),
            column_type: get_string(row, 2),
            is_nullable: get_string(row, 3).eq_ignore_ascii_case("YES"),
            column_key: column_key.clone(),
            extra: get_string(row, 5),
            ordinal_position: get_u32(row, 6),
            checks: Vec::new(),
        };
        if column_key.eq_ignore_ascii_case("PRI") {
            tables[idx].primary_key.push(column.name.clone());
        }
        tables[idx].columns.push(column);
    }

    let fk_rows = sqlx::query(
        "SELECT CAST(kcu.CONSTRAINT_NAME AS CHAR), CAST(kcu.TABLE_NAME AS CHAR), CAST(kcu.COLUMN_NAME AS CHAR), \
                CAST(kcu.REFERENCED_TABLE_NAME AS CHAR), CAST(kcu.REFERENCED_COLUMN_NAME AS CHAR), \
                kcu.ORDINAL_POSITION, CAST(rc.DELETE_RULE AS CHAR), CAST(rc.UPDATE_RULE AS CHAR) \
         FROM INFORMATION_SCHEMA.KEY_COLUMN_USAGE kcu \
         JOIN INFORMATION_SCHEMA.REFERENTIAL_CONSTRAINTS rc \
           ON rc.CONSTRAINT_SCHEMA = kcu.CONSTRAINT_SCHEMA \
          AND rc.CONSTRAINT_NAME = kcu.CONSTRAINT_NAME \
          AND rc.TABLE_NAME = kcu.TABLE_NAME \
         WHERE kcu.CONSTRAINT_SCHEMA = ? \
           AND kcu.REFERENCED_TABLE_NAME IS NOT NULL \
         ORDER BY kcu.TABLE_NAME, kcu.CONSTRAINT_NAME, kcu.ORDINAL_POSITION",
    )
    .bind(&database)
    .fetch_all(&pool)
    .await
    .map_err(|e| format!("Failed to introspect foreign keys: {e}"))?;

    let foreign_keys: Vec<ForeignKeyInfo> = fk_rows
        .iter()
        .map(|row| ForeignKeyInfo {
            constraint_name: get_string(row, 0),
            table: get_string(row, 1),
            column: get_string(row, 2),
            referenced_table: get_string(row, 3),
            referenced_column: get_string(row, 4),
            ordinal_position: get_u32(row, 5),
            delete_rule: get_string(row, 6),
            update_rule: get_string(row, 7),
        })
        .collect();

    let check_rows = sqlx::query(
        "SELECT CAST(tc.TABLE_NAME AS CHAR), CAST(tc.CONSTRAINT_NAME AS CHAR), CAST(cc.CHECK_CLAUSE AS CHAR) \
         FROM INFORMATION_SCHEMA.TABLE_CONSTRAINTS tc \
         JOIN INFORMATION_SCHEMA.CHECK_CONSTRAINTS cc \
           ON cc.CONSTRAINT_SCHEMA = tc.CONSTRAINT_SCHEMA \
          AND cc.CONSTRAINT_NAME = tc.CONSTRAINT_NAME \
         WHERE tc.CONSTRAINT_SCHEMA = ? AND tc.CONSTRAINT_TYPE = 'CHECK' \
         ORDER BY tc.TABLE_NAME, tc.CONSTRAINT_NAME",
    )
    .bind(&database)
    .fetch_all(&pool)
    .await
    .map_err(|e| format!("Failed to introspect check constraints: {e}"))?;

    for row in &check_rows {
        let table_name = get_string(row, 0);
        let Some(&idx) = table_index.get(&table_name) else {
            continue;
        };
        let constraint_name = get_string(row, 1);
        let clause = get_string(row, 2);
        let columns = backtick_identifiers(&clause);
        for column in tables[idx].columns.iter_mut() {
            if columns
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&column.name))
                && !column
                    .checks
                    .iter()
                    .any(|c| c.constraint_name == constraint_name)
            {
                column.checks.push(CheckConstraintInfo {
                    constraint_name: constraint_name.clone(),
                    check_clause: clause.clone(),
                });
            }
        }
    }

    let index_rows = sqlx::query(
        "SELECT CAST(s.TABLE_NAME AS CHAR), CAST(s.INDEX_NAME AS CHAR), CAST(s.COLUMN_NAME AS CHAR), \
                s.NON_UNIQUE, CAST(s.INDEX_TYPE AS CHAR) \
         FROM INFORMATION_SCHEMA.STATISTICS s \
         WHERE s.TABLE_SCHEMA = ? \
         ORDER BY s.TABLE_NAME, s.INDEX_NAME, s.SEQ_IN_INDEX",
    )
    .bind(&database)
    .fetch_all(&pool)
    .await
    .map_err(|e| format!("Failed to introspect indexes: {e}"))?;

    for row in &index_rows {
        let table_name = get_string(row, 0);
        let Some(&idx) = table_index.get(&table_name) else {
            continue;
        };
        let index_name = get_string(row, 1);
        let column_name = get_string(row, 2);
        if let Some(pos) = tables[idx]
            .indexes
            .iter()
            .position(|i| i.index_name == index_name)
        {
            tables[idx].indexes[pos].columns.push(column_name);
        } else {
            tables[idx].indexes.push(IndexInfo {
                index_name,
                columns: vec![column_name],
                unique: get_u32(row, 3) == 0,
                index_type: get_string(row, 4),
            });
        }
    }

    let trigger_rows = sqlx::query(
        "SELECT CAST(TRIGGER_NAME AS CHAR), CAST(ACTION_TIMING AS CHAR), \
                CAST(EVENT_MANIPULATION AS CHAR), CAST(ACTION_STATEMENT AS CHAR), \
                CAST(EVENT_OBJECT_TABLE AS CHAR) \
         FROM INFORMATION_SCHEMA.TRIGGERS \
         WHERE TRIGGER_SCHEMA = ? \
         ORDER BY EVENT_OBJECT_TABLE, TRIGGER_NAME",
    )
    .bind(&database)
    .fetch_all(&pool)
    .await
    .map_err(|e| format!("Failed to introspect triggers: {e}"))?;

    for row in &trigger_rows {
        let table_name = get_string(row, 4);
        let Some(&idx) = table_index.get(&table_name) else {
            continue;
        };
        tables[idx].triggers.push(TriggerInfo {
            trigger_name: get_string(row, 0),
            timing: get_string(row, 1),
            event: get_string(row, 2),
            action_statement: get_string(row, 3),
        });
    }

    Ok(SchemaSnapshot {
        database,
        tables,
        foreign_keys,
    })
}
