use std::sync::Mutex;
use std::time::Instant;

use serde::Serialize;
use serde_json::{json, Value};
use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions, MySqlRow};
use sqlx::{Column, Executor, MySqlPool, Row, TypeInfo};

#[derive(Default)]
pub struct DbState {
    pool: Mutex<Option<MySqlPool>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub server_version: String,
    pub current_database: Option<String>,
    pub host: String,
    pub port: u16,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub affected_rows: u64,
    pub last_insert_id: Option<u64>,
    pub elapsed_ms: u64,
    pub is_select: bool,
}

pub(crate) fn get_pool(state: &DbState) -> Result<MySqlPool, String> {
    let guard = state
        .pool
        .lock()
        .map_err(|_| "Connection state lock poisoned.".to_string())?;
    guard
        .clone()
        .ok_or_else(|| "Not connected. Call connect_mysql first.".to_string())
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[tauri::command]
pub async fn connect_mysql(
    host: String,
    port: u16,
    user: String,
    password: String,
    database: Option<String>,
    state: tauri::State<'_, DbState>,
) -> Result<ConnectionInfo, String> {
    let mut options = MySqlConnectOptions::new()
        .host(&host)
        .port(port)
        .username(&user)
        .password(&password);
    if let Some(db) = database.as_deref().filter(|s| !s.is_empty()) {
        options = options.database(db);
    }

    let pool = MySqlPoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await
        .map_err(|e| format!("MySQL connection failed: {e}"))?;

    // Probe the live server before exposing the pool to other commands.
    let server_version: String = sqlx::query_scalar("SELECT VERSION()")
        .fetch_one(&pool)
        .await
        .map_err(|e| format!("Connection probe failed: {e}"))?;
    let current_database: Option<String> = sqlx::query_scalar("SELECT DATABASE()")
        .fetch_one(&pool)
        .await
        .map_err(|e| format!("Connection probe failed: {e}"))?;

    {
        let mut guard = state
            .inner()
            .pool
            .lock()
            .map_err(|_| "Connection state lock poisoned.".to_string())?;
        *guard = Some(pool);
    }

    Ok(ConnectionInfo {
        server_version,
        current_database: current_database.filter(|s| !s.is_empty()),
        host,
        port,
    })
}

#[tauri::command]
pub async fn list_databases(
    state: tauri::State<'_, DbState>,
) -> Result<Vec<String>, String> {
    let pool = get_pool(state.inner())?;
    sqlx::query_scalar::<_, String>("SHOW DATABASES")
        .fetch_all(&pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn execute_sql(
    query: String,
    state: tauri::State<'_, DbState>,
) -> Result<ExecuteResult, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("Query is empty.".to_string());
    }

    let pool = get_pool(state.inner())?;
    let started = Instant::now();

    let first = trimmed
        .trim_start_matches('(')
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let is_select = matches!(
        first.as_str(),
        "SELECT" | "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" | "WITH"
    );

    if is_select {
        // Describe first so column headers survive zero-row results.
        // SHOW/DESCRIBE cannot always be prepared, so fall back to the
        // metadata of the first fetched row.
        let described: Option<Vec<(String, String)>> =
            match pool.describe(trimmed).await {
                Ok(d) => Some(
                    d.columns()
                        .iter()
                        .map(|c| (c.name().to_string(), c.type_info().name().to_string()))
                        .collect(),
                ),
                Err(_) => None,
            };

        let rows = sqlx::query(trimmed)
            .fetch_all(&pool)
            .await
            .map_err(|e| format!("Query failed: {e}"))?;

        let (columns, type_names): (Vec<String>, Vec<String>) = if let Some(cols) = described
        {
            (
                cols.iter().map(|c| c.0.clone()).collect(),
                cols.iter().map(|c| c.1.clone()).collect(),
            )
        } else if let Some(first_row) = rows.first() {
            (
                first_row
                    .columns()
                    .iter()
                    .map(|c| c.name().to_string())
                    .collect(),
                first_row
                    .columns()
                    .iter()
                    .map(|c| c.type_info().name().to_string())
                    .collect(),
            )
        } else {
            (Vec::new(), Vec::new())
        };

        let out_rows: Vec<Vec<Value>> = rows
            .iter()
            .map(|row| {
                (0..columns.len())
                    .map(|i| cell_value(row, i, &type_names[i]))
                    .collect()
            })
            .collect();

        Ok(ExecuteResult {
            columns,
            rows: out_rows,
            affected_rows: 0,
            last_insert_id: None,
            elapsed_ms: elapsed_ms(started),
            is_select: true,
        })
    } else {
        let result = sqlx::query(trimmed)
            .execute(&pool)
            .await
            .map_err(|e| format!("Query failed: {e}"))?;
        Ok(ExecuteResult {
            columns: Vec::new(),
            rows: Vec::new(),
            affected_rows: result.rows_affected(),
            last_insert_id: Some(result.last_insert_id()),
            elapsed_ms: elapsed_ms(started),
            is_select: false,
        })
    }
}

fn hex_value(bytes: &[u8]) -> Value {
    let mut s = String::with_capacity(bytes.len() * 2 + 2);
    s.push_str("0x");
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    Value::String(s)
}

fn bytes_value(bytes: &[u8]) -> Value {
    match std::str::from_utf8(bytes) {
        Ok(s) => Value::String(s.to_string()),
        Err(_) => hex_value(bytes),
    }
}

/// MySQL binary-protocol temporal values: length byte, then
/// year u16le, month, day [, hour, minute, second [, microseconds u32le]].
fn decode_datetime_bytes(bytes: &[u8], type_name: &str) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        if s.chars().all(|c| !c.is_control()) {
            return s.to_string();
        }
    }
    if bytes.is_empty() {
        return String::new();
    }
    let len = bytes[0] as usize;
    let data = &bytes[1..];
    let get = |i: usize| -> u8 { data.get(i).copied().unwrap_or(0) };

    if type_name.contains("TIME") && !type_name.contains("DATE") && !type_name.contains("STAMP") {
        // Binary TIME: sign, hours, minutes, seconds, microseconds u32le.
        let micros = u32::from_le_bytes([get(4), get(5), get(6), get(7)]);
        let sign = if get(0) == 1 { "-" } else { "" };
        return if micros > 0 {
            format!(
                "{}{:02}:{:02}:{:02}.{:06}",
                sign,
                get(1),
                get(2),
                get(3),
                micros
            )
        } else {
            format!("{}{:02}:{:02}:{:02}", sign, get(1), get(2), get(3))
        };
    }

    if len < 4 || data.len() < 3 {
        return match hex_value(bytes) {
            Value::String(s) => s,
            _ => String::new(),
        };
    }
    let year = u16::from_le_bytes([get(0), get(1)]);
    let month = get(2);
    let day = get(3);
    let date = format!("{year:04}-{month:02}-{day:02}");
    if len >= 7 {
        let micros = if len >= 11 {
            u32::from_le_bytes([get(7), get(8), get(9), get(10)])
        } else {
            0
        };
        if micros > 0 {
            format!(
                "{date} {:02}:{:02}:{:02}.{:06}",
                get(4),
                get(5),
                get(6),
                micros
            )
        } else {
            format!("{date} {:02}:{:02}:{:02}", get(4), get(5), get(6))
        }
    } else {
        date
    }
}

fn cell_value(row: &MySqlRow, idx: usize, type_name: &str) -> Value {
    let t = type_name.to_ascii_uppercase();

    if t.contains("JSON") {
        if let Ok(v) = row.try_get::<Option<String>, usize>(idx) {
            return match v {
                Some(s) => serde_json::from_str::<Value>(&s).unwrap_or(Value::String(s)),
                None => Value::Null,
            };
        }
    }

    if t.contains("DECIMAL") || t.contains("NUMERIC") {
        if let Ok(v) = row.try_get::<Option<String>, usize>(idx) {
            return v.map(Value::String).unwrap_or(Value::Null);
        }
        if let Ok(v) = row.try_get::<Option<f64>, usize>(idx) {
            return v.map(|n| json!(n)).unwrap_or(Value::Null);
        }
    }

    if t.contains("BLOB") || t.contains("BINARY") {
        if let Ok(v) = row.try_get::<Option<Vec<u8>>, usize>(idx) {
            // Metadata/text stored as VARBINARY/BLOB (e.g. DESCRIBE,
            // SHOW CREATE TABLE in MySQL 8+/9) is usually valid UTF-8:
            // prefer readable text, fall back to 0x hex for true binary.
            return v.map(|b| bytes_value(&b)).unwrap_or(Value::Null);
        }
        if let Ok(v) = row.try_get::<Option<String>, usize>(idx) {
            return v.map(Value::String).unwrap_or(Value::Null);
        }
    }

    if t == "BIT" || t.contains("BIT(") {
        if let Ok(v) = row.try_get::<Option<Vec<u8>>, usize>(idx) {
            return v.map(|b| hex_value(&b)).unwrap_or(Value::Null);
        }
        if let Ok(v) = row.try_get::<Option<String>, usize>(idx) {
            return v.map(Value::String).unwrap_or(Value::Null);
        }
    }

    if t.contains("FLOAT") || t.contains("DOUBLE") || t == "REAL" {
        if let Ok(v) = row.try_get::<Option<f64>, usize>(idx) {
            return v.map(|n| json!(n)).unwrap_or(Value::Null);
        }
        if let Ok(v) = row.try_get::<Option<String>, usize>(idx) {
            return v.map(Value::String).unwrap_or(Value::Null);
        }
    }

    if t.contains("DATE") || t.contains("TIME") || t.contains("STAMP") {
        if let Ok(v) = row.try_get::<Option<String>, usize>(idx) {
            return v.map(Value::String).unwrap_or(Value::Null);
        }
        if let Ok(v) = row.try_get::<Option<Vec<u8>>, usize>(idx) {
            return v
                .map(|b| Value::String(decode_datetime_bytes(&b, &t)))
                .unwrap_or(Value::Null);
        }
    }

    if t.contains("INT") || t.contains("YEAR") || t.contains("BOOL") {
        if let Ok(v) = row.try_get::<Option<i64>, usize>(idx) {
            return v.map(|n| json!(n)).unwrap_or(Value::Null);
        }
        if let Ok(v) = row.try_get::<Option<u64>, usize>(idx) {
            return v.map(|n| json!(n)).unwrap_or(Value::Null);
        }
        if let Ok(v) = row.try_get::<Option<String>, usize>(idx) {
            return v.map(Value::String).unwrap_or(Value::Null);
        }
    }

    // Text and everything else.
    if let Ok(v) = row.try_get::<Option<String>, usize>(idx) {
        return v.map(Value::String).unwrap_or(Value::Null);
    }
    if let Ok(v) = row.try_get::<Option<Vec<u8>>, usize>(idx) {
        return v.map(|b| bytes_value(&b)).unwrap_or(Value::Null);
    }
    if let Ok(v) = row.try_get::<Option<i64>, usize>(idx) {
        return v.map(|n| json!(n)).unwrap_or(Value::Null);
    }
    if let Ok(v) = row.try_get::<Option<f64>, usize>(idx) {
        return v.map(|n| json!(n)).unwrap_or(Value::Null);
    }

    Value::String(format!("<unsupported type: {type_name}>"))
}
