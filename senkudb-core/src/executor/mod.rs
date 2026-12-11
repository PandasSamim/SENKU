//! SQL planning and execution: DDL, DML, constraints, views and relational
//! algebra, layered over the storage manager and the catalog.

pub mod eval;
pub mod query;
pub mod ra;
pub mod types;

pub use types::{Column, QueryResult, ResultSet, Scope};

use crate::catalog::{
    ColumnDef as CatalogColumn, ConstraintDef, ConstraintKind, IndexDefinition, Privilege,
    ReferentialAction, TableSchema, TableType,
};
use crate::error::{Result, SenkuError};
use crate::index::{Density, Index, IndexKind, IndexMode};
use crate::sql::{expr_text, map_data_type, object_name, parse_expr, parse_statements};
use crate::storage::{
    create_heap, heap_count, heap_delete, heap_insert, heap_scan, heap_update, Rid, StorageManager,
};
use crate::value::Value;
use sqlparser::ast::{
    Assignment, ColumnOption, Expr, FromTable, IndexColumn, Insert, ObjectName, ObjectType,
    ReferentialAction as SqlAction, Statement, TableConstraint, TableFactor, TableObject,
    TableWithJoins,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

static EPHEMERAL_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A connection to a SenkuDB database: storage, catalog, session user and
/// the statement/transaction lifecycle.
pub struct Database {
    pub storage: StorageManager,
    pub catalog: crate::catalog::Catalog,
    path: PathBuf,
    database: String,
    /// Known database files by name, including the file the session opened.
    database_paths: HashMap<String, PathBuf>,
    user: String,
    query_depth: usize,
    explicit_txn: bool,
    auto_txn: bool,
    catalog_snapshot: Option<crate::catalog::Catalog>,
    index_cache: HashMap<String, Index>,
    pending_weak: Vec<String>,
    ephemeral_files: Vec<PathBuf>,
}

impl Database {
    /// Open (or create) a database file and its catalog sidecar.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let database = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_else(|| "senkudb".into());
        let storage = StorageManager::open(&path)?;
        let catalog = crate::catalog::Catalog::open(crate::catalog::Catalog::path_for(&path))?;
        let mut database_paths = HashMap::new();
        database_paths.insert(database.clone(), path.clone());
        Ok(Database {
            storage,
            catalog,
            path,
            database,
            database_paths,
            user: "admin".into(),
            query_depth: 0,
            explicit_txn: false,
            auto_txn: false,
            catalog_snapshot: None,
            index_cache: HashMap::new(),
            pending_weak: Vec::new(),
            ephemeral_files: Vec::new(),
        })
    }

    /// A throw-away database used by tests and the `--ephemeral` CLI flag.
    pub fn ephemeral() -> Self {
        let id = EPHEMERAL_COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "senkudb-{}-{}-{}.db",
            std::process::id(),
            id,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let mut db = Database::open(&path).expect("ephemeral database");
        db.database = "senkudb".into();
        db.database_paths.clear();
        db.database_paths.insert("senkudb".into(), path.clone());
        db.ephemeral_files = vec![
            path.clone(),
            crate::storage::wal::Wal::path_for(&path),
            crate::catalog::Catalog::path_for(&path),
        ];
        db
    }

    pub fn user(&self) -> &str {
        &self.user
    }

    /// Path of the file backing the current database.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Re-open the page file and catalog after another connection wrote to it.
    /// The session user is preserved; uncommitted state is discarded.
    pub fn refresh(&mut self) -> Result<()> {
        if self.in_transaction() {
            return Err(SenkuError::Txn(
                "cannot refresh while a transaction is active".into(),
            ));
        }
        let storage = StorageManager::open(&self.path)?;
        let catalog = crate::catalog::Catalog::open(crate::catalog::Catalog::path_for(&self.path))?;
        self.storage = storage;
        self.catalog = catalog;
        self.index_cache.clear();
        self.catalog_snapshot = None;
        self.pending_weak.clear();
        Ok(())
    }

    /// Name of the database this session is currently using.
    pub fn database_name(&self) -> &str {
        &self.database
    }

    /// Path of a named database file. Databases created through SQL live next
    /// to the session's database as `<name>.senkudb`; the active file keeps the
    /// path it was opened with.
    fn database_path(&self, name: &str) -> PathBuf {
        let dir = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        dir.join(format!("{}.senkudb", name.to_ascii_lowercase()))
    }

    /// Databases visible in the session: the active one plus every sibling
    /// `.senkudb` file.
    pub fn databases(&self) -> Vec<String> {
        let mut names: Vec<String> = self.database_paths.keys().cloned().collect();
        if let Some(dir) = self.path.parent() {
            let dir = if dir.as_os_str().is_empty() {
                Path::new(".")
            } else {
                dir
            };
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("senkudb") {
                        if let Some(stem) = path.file_stem() {
                            names.push(stem.to_string_lossy().to_ascii_lowercase());
                        }
                    }
                }
            }
        }
        names.sort();
        names.dedup();
        names
    }

    /// `USE <database>`: swap the session onto another database file.
    pub fn use_database(&mut self, name: &str) -> Result<()> {
        let name = name.trim().to_ascii_lowercase();
        if self.in_transaction() || self.explicit_txn {
            return Err(SenkuError::Txn(
                "cannot switch databases inside a transaction".into(),
            ));
        }
        if name == self.database {
            return Ok(());
        }
        let path = self
            .database_paths
            .get(&name)
            .cloned()
            .unwrap_or_else(|| self.database_path(&name));
        if !path.exists() {
            return Err(SenkuError::Sql(format!("Unknown database '{name}'")));
        }
        let storage = StorageManager::open(&path)?;
        let catalog = crate::catalog::Catalog::open(crate::catalog::Catalog::path_for(&path))?;
        self.storage = storage;
        self.catalog = catalog;
        self.path = path.clone();
        self.database = name.clone();
        self.database_paths.insert(name, path);
        self.index_cache.clear();
        self.catalog_snapshot = None;
        Ok(())
    }

    fn create_database(&mut self, name: &str, if_not_exists: bool) -> Result<QueryResult> {
        let name = name.trim().to_ascii_lowercase();
        validate_database_name(&name)?;
        let path = self.database_path(&name);
        if path.exists() {
            if if_not_exists {
                return Ok(QueryResult::command(
                    format!("database '{name}' already exists"),
                    0,
                ));
            }
            return Err(SenkuError::Constraint(format!(
                "can't create database '{name}'; database exists"
            )));
        }
        // Create the page file and an initialised (admin-only) catalog.
        drop(StorageManager::open(&path)?);
        let mut catalog = crate::catalog::Catalog::open(crate::catalog::Catalog::path_for(&path))?;
        catalog.save()?;
        self.database_paths.insert(name.clone(), path);
        Ok(QueryResult::command(
            format!("Query OK, 1 row affected (database '{name}' created)"),
            1,
        ))
    }

    fn drop_database(&mut self, name: &str) -> Result<QueryResult> {
        let name = name.trim().to_ascii_lowercase();
        if name == self.database {
            return Err(SenkuError::Constraint(format!(
                "cannot drop the active database '{name}'"
            )));
        }
        let path = self
            .database_paths
            .get(&name)
            .cloned()
            .unwrap_or_else(|| self.database_path(&name));
        if !path.exists() {
            return Err(SenkuError::Sql(format!(
                "can't drop database '{name}'; database doesn't exist"
            )));
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(crate::storage::wal::Wal::path_for(&path));
        let _ = std::fs::remove_file(crate::catalog::Catalog::path_for(&path));
        self.database_paths.remove(&name);
        self.index_cache.clear();
        Ok(QueryResult::command(
            format!("Query OK, 1 row affected (database '{name}' dropped)"),
            1,
        ))
    }

    pub fn login(&mut self, username: &str, password: &str) -> Result<()> {
        self.catalog.authenticate(username, password)?;
        self.user = username.trim().to_ascii_lowercase();
        Ok(())
    }

    pub fn begin(&mut self) -> Result<()> {
        if self.storage.in_transaction() {
            return Err(SenkuError::Txn("a transaction is already active".into()));
        }
        self.catalog_snapshot = Some(self.catalog.clone());
        self.storage.begin()?;
        self.explicit_txn = true;
        self.auto_txn = false;
        Ok(())
    }

    pub fn commit(&mut self) -> Result<()> {
        if !self.explicit_txn {
            return Err(SenkuError::Txn("no active transaction".into()));
        }
        self.catalog.save_if_dirty()?;
        self.storage.commit()?;
        self.explicit_txn = false;
        self.catalog_snapshot = None;
        Ok(())
    }

    pub fn rollback(&mut self) -> Result<()> {
        if !self.explicit_txn {
            return Err(SenkuError::Txn("no active transaction".into()));
        }
        self.storage.rollback()?;
        self.restore_snapshot();
        self.explicit_txn = false;
        Ok(())
    }

    pub fn in_transaction(&self) -> bool {
        self.storage.in_transaction()
    }

    /// Read-only inspection of a materialized index, used by the storage and
    /// B+tree visualizer. Rebuilds the cached index when it is missing.
    pub fn inspect_index(&mut self, name: &str) -> Option<crate::index::IndexInspection> {
        let key = name.to_ascii_lowercase();
        if !self.index_cache.contains_key(&key) {
            self.rebuild_index(&key).ok()?;
        }
        self.index_cache.get(&key).map(|index| index.inspect())
    }

    /// Names of every index known to the catalog.
    pub fn index_names(&self) -> Vec<String> {
        self.catalog.indexes.keys().cloned().collect()
    }

    fn restore_snapshot(&mut self) {
        if let Some(snapshot) = self.catalog_snapshot.take() {
            self.catalog = snapshot;
        }
    }

    fn begin_auto(&mut self) -> Result<()> {
        if self.storage.in_transaction() {
            return Ok(());
        }
        self.catalog_snapshot = Some(self.catalog.clone());
        self.storage.begin()?;
        self.auto_txn = true;
        Ok(())
    }

    fn finish_auto(&mut self, commit: bool) -> Result<()> {
        if !self.auto_txn {
            return Ok(());
        }
        self.auto_txn = false;
        if commit {
            if let Err(e) = self.catalog.save_if_dirty() {
                let _ = self.storage.rollback();
                self.restore_snapshot();
                return Err(e);
            }
            if let Err(e) = self.storage.commit() {
                self.restore_snapshot();
                return Err(e);
            }
            self.catalog_snapshot = None;
        } else {
            let _ = self.storage.rollback();
            self.restore_snapshot();
        }
        Ok(())
    }

    pub(crate) fn enter_query(&mut self) -> Result<()> {
        self.query_depth += 1;
        if self.query_depth > 64 {
            self.query_depth -= 1;
            return Err(SenkuError::Sql(
                "query nesting is too deep (correlated subquery loop?)".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn exit_query(&mut self) {
        self.query_depth = self.query_depth.saturating_sub(1);
    }

    /// Execute a script, returning one result per statement.
    pub fn execute(&mut self, sql: &str) -> Result<Vec<QueryResult>> {
        let trimmed = sql.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        if ra::looks_like_ra(trimmed) {
            return Ok(vec![ra::execute(self, trimmed)?]);
        }
        if let Some(result) = self.meta_command(trimmed)? {
            return Ok(vec![result]);
        }

        let (rewritten, weak_parents) = rewrite_weak_of(trimmed);
        self.pending_weak = weak_parents;
        let statements = parse_statements(&rewritten)?;
        let mut out = Vec::with_capacity(statements.len());
        for stmt in &statements {
            out.push(self.execute_statement(stmt)?);
        }
        Ok(out)
    }

    /// Execute one parsed statement.
    pub fn execute_statement(&mut self, stmt: &Statement) -> Result<QueryResult> {
        let mutating = statement_mutates(stmt);
        if mutating {
            self.begin_auto()?;
        }
        let result = self.dispatch(stmt);
        if mutating {
            let ok = result.is_ok();
            if let Err(e) = self.finish_auto(ok) {
                if result.is_ok() {
                    return Err(e);
                }
            }
        }
        result
    }

    fn dispatch(&mut self, stmt: &Statement) -> Result<QueryResult> {
        match stmt {
            Statement::Query(query) => {
                let rs = query::execute_query(self, query, None)?;
                let count = rs.rows.len();
                Ok(QueryResult::from_set(rs, format!("{count} row(s)")))
            }
            Statement::Insert(insert) => self.execute_insert(insert),
            Statement::Update(update) => {
                let affected = self.execute_update(
                    &update.table,
                    &update.assignments,
                    update.selection.as_ref(),
                )?;
                Ok(QueryResult::command(
                    format!("UPDATE {affected} row(s)"),
                    affected,
                ))
            }
            Statement::Delete(delete) => {
                let tables = match &delete.from {
                    FromTable::WithFromKeyword(t) | FromTable::WithoutKeyword(t) => t,
                };
                let table = only_table(tables)?;
                let affected = self.execute_delete(&table, delete.selection.as_ref())?;
                Ok(QueryResult::command(
                    format!("DELETE {affected} row(s)"),
                    affected,
                ))
            }
            Statement::CreateTable(ct) => self.create_table(ct),
            Statement::CreateView(view) => self.create_view(view),
            Statement::CreateIndex(index) => self.create_index(index),
            Statement::AlterTable(alter) => self.alter_table(alter),
            Statement::CreateDatabase {
                db_name,
                if_not_exists,
                ..
            } => {
                let name = object_name(db_name);
                self.create_database(&name, *if_not_exists)
            }
            Statement::Use(use_expr) => {
                use sqlparser::ast::Use;
                let name = match use_expr {
                    Use::Object(name) | Use::Database(name) | Use::Schema(name) => {
                        object_name(name)
                    }
                    other => return Err(SenkuError::Sql(format!("unsupported USE form: {other}"))),
                };
                self.use_database(&name)?;
                Ok(QueryResult::command(
                    format!("Database changed to '{name}'"),
                    0,
                ))
            }
            Statement::ShowDatabases { .. } => {
                let rows = self
                    .databases()
                    .into_iter()
                    .map(|name| vec![Value::Text(name)])
                    .collect();
                Ok(QueryResult::from_set(
                    ResultSet::new(vec!["Database".into()], rows),
                    "databases",
                ))
            }
            Statement::Drop {
                object_type: ObjectType::Database,
                names,
                if_exists,
                ..
            } => {
                let mut affected = 0;
                for name in names {
                    let name = object_name(name);
                    match self.drop_database(&name) {
                        Ok(_) => {
                            affected += 1;
                        }
                        Err(err) if *if_exists => {
                            let _ = err;
                        }
                        Err(err) => return Err(err),
                    }
                }
                Ok(QueryResult::command(
                    format!("DROP DATABASE {affected} row(s)"),
                    affected,
                ))
            }
            Statement::Drop {
                object_type,
                names,
                if_exists,
                cascade,
                ..
            } => self.drop_objects(object_type, names, *if_exists, *cascade),
            Statement::StartTransaction { .. } => {
                self.begin()?;
                Ok(QueryResult::command("BEGIN", 0))
            }
            Statement::Commit { .. } => {
                self.commit()?;
                Ok(QueryResult::command("COMMIT", 0))
            }
            Statement::Rollback { .. } => {
                self.rollback()?;
                Ok(QueryResult::command("ROLLBACK", 0))
            }
            Statement::Truncate(truncate) => {
                let mut affected = 0;
                let names: Vec<String> = truncate
                    .table_names
                    .iter()
                    .map(|t| object_name(&t.name))
                    .collect();
                for name in names {
                    affected += self.truncate_table(&name)?;
                }
                Ok(QueryResult::command(
                    format!("TRUNCATE {affected} row(s)"),
                    affected,
                ))
            }
            Statement::Grant(grant) => self.execute_grant(grant),
            Statement::Revoke(revoke) => self.execute_revoke(revoke),
            other => Err(SenkuError::Sql(format!("unsupported statement: {other}"))),
        }
    }

    // ------------------------------------------------------------- DCL: grant

    /// `GRANT <privileges> ON <objects> TO <grantees>`.
    fn execute_grant(&mut self, grant: &sqlparser::ast::Grant) -> Result<QueryResult> {
        let privileges = grant_privileges(&grant.privileges)?;
        let objects = grant_objects(grant.objects.as_ref())?;
        let grantees = grant_grantees(&grant.grantees)?;
        let mut granted = 0usize;
        for grantee in &grantees {
            for object in &objects {
                for privilege in &privileges {
                    self.catalog
                        .grant_as(&self.user, grantee, object, *privilege)?;
                    granted += 1;
                }
            }
        }
        Ok(QueryResult::command(
            format!("GRANT {granted} privilege(s)"),
            granted,
        ))
    }

    /// `REVOKE <privileges> ON <objects> FROM <grantees>`.
    fn execute_revoke(&mut self, revoke: &sqlparser::ast::Revoke) -> Result<QueryResult> {
        let privileges = grant_privileges(&revoke.privileges)?;
        let objects = grant_objects(revoke.objects.as_ref())?;
        let grantees = grant_grantees(&revoke.grantees)?;
        let mut revoked = 0usize;
        for grantee in &grantees {
            for object in &objects {
                self.require_owner(object)?;
                for privilege in &privileges {
                    if self.catalog.revoke(grantee, object, *privilege) {
                        revoked += 1;
                    }
                }
            }
        }
        Ok(QueryResult::command(
            format!("REVOKE {revoked} privilege(s)"),
            revoked,
        ))
    }

    fn meta_command(&mut self, sql: &str) -> Result<Option<QueryResult>> {
        let upper = sql.trim().to_ascii_uppercase();
        if upper == "SHOW TABLES" || upper == "SHOW TABLES;" {
            let mut rows = vec![Vec::new()];
            rows.clear();
            for t in self.catalog.show_tables() {
                rows.push(vec![
                    Value::Text(t.name.clone()),
                    Value::Text(t.owner.clone()),
                    Value::Text(t.table_type.label().into()),
                    Value::Int(self.catalog.row_count(&t.name) as i64),
                ]);
            }
            return Ok(Some(QueryResult::from_set(
                ResultSet::new(
                    vec![
                        "TABLE_NAME".into(),
                        "OWNER".into(),
                        "TYPE".into(),
                        "ROWS".into(),
                    ],
                    rows,
                ),
                "tables",
            )));
        }
        if upper == "SHOW VIEWS" || upper == "SHOW VIEWS;" {
            let rows: Vec<Vec<Value>> = self
                .catalog
                .show_views()
                .into_iter()
                .map(|v| {
                    vec![
                        Value::Text(v.name.clone()),
                        Value::Text(v.owner.clone()),
                        Value::Text(v.sql.clone()),
                    ]
                })
                .collect();
            return Ok(Some(QueryResult::from_set(
                ResultSet::new(
                    vec!["VIEW_NAME".into(), "OWNER".into(), "QUERY_SQL".into()],
                    rows,
                ),
                "views",
            )));
        }
        for prefix in ["DESCRIBE ", "DESC "] {
            if upper.starts_with(prefix) {
                let name = sql[prefix.len()..].trim().trim_end_matches(';').trim();
                let table = self.catalog.describe_rows(name)?;
                return Ok(Some(QueryResult::from_set(
                    ResultSet::new(table.columns, table.rows),
                    format!("describe {name}"),
                )));
            }
        }
        Ok(None)
    }

    // ------------------------------------------------------------- DDL: table

    fn create_table(&mut self, ct: &sqlparser::ast::CreateTable) -> Result<QueryResult> {
        let name = object_name(&ct.name);
        if self.catalog.table_exists(&name) || self.catalog.view(&name).is_some() {
            if ct.if_not_exists {
                return Ok(QueryResult::command(
                    format!("relation '{name}' already exists"),
                    0,
                ));
            }
            if ct.or_replace {
                self.drop_table_cascade(&name, true)?;
            } else {
                return Err(SenkuError::Constraint(format!(
                    "relation '{name}' already exists"
                )));
            }
        }
        self.require_admin_or_new_relation(&name)?;

        let weak_parent = if self.pending_weak.is_empty() {
            None
        } else {
            Some(self.pending_weak.remove(0))
        };
        let parent = weak_parent.clone().or_else(|| {
            ct.inherits
                .as_ref()
                .and_then(|v| v.first())
                .map(object_name)
        });
        let is_weak = weak_parent.is_some();

        let (mut columns, mut constraints) = convert_columns(&name, &ct.columns)?;
        for tc in &ct.constraints {
            if let Some(c) = convert_table_constraint(&name, tc)? {
                constraints.push(c);
            }
        }

        let mut inherited_pk: Option<ConstraintDef> = None;
        if let Some(parent_name) = &parent {
            let parent_schema = self.catalog.require_table(parent_name)?.clone();
            if !is_weak {
                let mut merged: Vec<CatalogColumn> = parent_schema.columns.clone();
                for col in columns {
                    if let Some(pos) = merged
                        .iter()
                        .position(|c| c.name.eq_ignore_ascii_case(&col.name))
                    {
                        merged[pos] = col;
                    } else {
                        merged.push(col);
                    }
                }
                columns = merged;
                if let Some(pk) = self.catalog.primary_key(parent_name) {
                    inherited_pk = Some(
                        ConstraintDef::new(&name, ConstraintKind::PrimaryKey, pk.clone())
                            .named(format!("{name}_pk")),
                    );
                }
            }
        }

        let first_page;
        {
            first_page = create_heap(&mut self.storage)?;
        }
        let schema = self
            .catalog
            .register_table(&self.user, &name, columns, first_page)?;

        // Inline and table-level constraints.
        for c in constraints {
            self.catalog.add_constraint(c)?;
        }
        if self.catalog.primary_key(&name).is_none() {
            if let Some(pk) = inherited_pk {
                self.catalog.add_constraint(pk)?;
            }
        }

        if let Some(parent_name) = &parent {
            let parent_pk = self.catalog.primary_key(parent_name).unwrap_or_default();
            let child_pk = self.catalog.primary_key(&name).unwrap_or_default();
            let local_cols = if !child_pk.is_empty() && child_pk.len() == parent_pk.len() {
                child_pk.clone()
            } else {
                parent_pk
                    .iter()
                    .filter(|c| schema.column(c).is_some())
                    .cloned()
                    .collect::<Vec<_>>()
            };
            if !parent_pk.is_empty()
                && local_cols.len() == parent_pk.len()
                && !self.catalog.constraints.iter().any(|c| {
                    c.table.eq_ignore_ascii_case(&name)
                        && c.kind == ConstraintKind::ForeignKey
                        && c.ref_table
                            .as_deref()
                            .map(|r| r.eq_ignore_ascii_case(parent_name))
                            .unwrap_or(false)
                })
            {
                let fk = ConstraintDef::new(&name, ConstraintKind::ForeignKey, local_cols)
                    .references(parent_name, parent_pk)
                    .on_delete(ReferentialAction::Cascade)
                    .named(format!("{name}_parent_fk"));
                self.catalog.add_constraint(fk)?;
            }
            self.catalog.set_table_parent(
                &name,
                parent_name,
                if is_weak {
                    TableType::Weak
                } else {
                    TableType::Child
                },
            )?;
        }

        self.catalog.save_if_dirty()?;
        Ok(QueryResult::command(format!("table '{name}' created"), 0))
    }

    fn require_admin_or_new_relation(&self, name: &str) -> Result<()> {
        if self
            .catalog
            .user(&self.user)
            .map(|u| u.is_admin())
            .unwrap_or(false)
        {
            return Ok(());
        }
        if self.catalog.table(name).is_some() || self.catalog.view(name).is_some() {
            return Err(SenkuError::Auth(format!(
                "user '{}' may not modify '{}'",
                self.user, name
            )));
        }
        Ok(())
    }

    fn require_owner(&self, table: &str) -> Result<()> {
        if self
            .catalog
            .user(&self.user)
            .map(|u| u.is_admin())
            .unwrap_or(false)
        {
            return Ok(());
        }
        let owner = self
            .catalog
            .table(table)
            .map(|t| t.owner.clone())
            .or_else(|| self.catalog.view(table).map(|v| v.owner.clone()));
        if owner
            .as_deref()
            .map(|o| o.eq_ignore_ascii_case(&self.user))
            .unwrap_or(false)
        {
            Ok(())
        } else {
            Err(SenkuError::Auth(format!(
                "user '{}' does not own '{table}'",
                self.user
            )))
        }
    }

    // ------------------------------------------------------------ DDL: alter

    fn alter_table(&mut self, alter: &sqlparser::ast::AlterTable) -> Result<QueryResult> {
        let table = object_name(&alter.name);
        if !self.catalog.table_exists(&table) {
            if alter.if_exists {
                return Ok(QueryResult::command(
                    format!("table '{table}' does not exist"),
                    0,
                ));
            }
            return Err(SenkuError::NotFound(format!("table '{table}'")));
        }
        self.require_owner(&table)?;
        let mut touched = 0;
        for op in &alter.operations {
            use sqlparser::ast::AlterTableOperation as Op;
            match op {
                Op::AddColumn {
                    column_def,
                    if_not_exists,
                    ..
                } => {
                    if self
                        .catalog
                        .table(&table)
                        .and_then(|s| s.column(&column_def.name.value))
                        .is_some()
                    {
                        if *if_not_exists {
                            continue;
                        }
                        return Err(SenkuError::Constraint(format!(
                            "column '{}' already exists",
                            column_def.name
                        )));
                    }
                    let (mut cols, constraints) =
                        convert_columns(&table, std::slice::from_ref(column_def))?;
                    let col = cols.remove(0);
                    let default_value = self.default_for(&col)?;
                    self.catalog.add_column(&table, col.clone())?;
                    let width = self.catalog.require_table(&table)?.columns.len();
                    self.rewrite_rows(&table, |_db, row| {
                        let mut out = row.to_vec();
                        if out.len() + 1 == width {
                            out.push(default_value.clone());
                        }
                        Ok(out)
                    })?;
                    for c in constraints {
                        self.catalog.add_constraint(c)?;
                    }
                    touched += 1;
                }
                Op::DropColumn {
                    column_names,
                    if_exists,
                    ..
                } => {
                    for ident in column_names {
                        let col = ident.value.clone();
                        let position = self
                            .catalog
                            .table(&table)
                            .and_then(|s| s.column_index(&col));
                        let Some(pos) = position else {
                            if *if_exists {
                                continue;
                            }
                            return Err(SenkuError::NotFound(format!("column '{col}'")));
                        };
                        self.catalog.drop_column(&table, &col)?;
                        self.rewrite_rows(&table, move |_db, row| {
                            let mut out = row.to_vec();
                            if pos < out.len() {
                                out.remove(pos);
                            }
                            Ok(out)
                        })?;
                        touched += 1;
                    }
                }
                Op::ModifyColumn {
                    col_name,
                    data_type,
                    ..
                }
                | Op::ChangeColumn {
                    old_name: col_name,
                    data_type,
                    ..
                } => {
                    let dt = map_data_type(data_type);
                    let column = col_name.value.clone();
                    let idx = self
                        .catalog
                        .require_table(&table)?
                        .column_index(&column)
                        .ok_or_else(|| SenkuError::NotFound(format!("column '{column}'")))?;
                    self.catalog
                        .modify_column(&table, &column, Some(dt.clone()), None)?;
                    self.rewrite_rows(&table, move |_db, row| {
                        let mut out = row.to_vec();
                        if idx < out.len() {
                            out[idx] = dt.coerce(out[idx].clone())?;
                        }
                        Ok(out)
                    })?;
                    touched += 1;
                }
                Op::RenameColumn {
                    old_column_name,
                    new_column_name,
                } => {
                    self.rename_column(&table, &old_column_name.value, &new_column_name.value)?;
                    touched += 1;
                }
                Op::RenameTable { table_name } => {
                    let new_name = match table_name {
                        sqlparser::ast::RenameTableNameKind::As(n)
                        | sqlparser::ast::RenameTableNameKind::To(n) => object_name(n),
                    };
                    self.rename_table(&table, &new_name)?;
                    touched += 1;
                    break;
                }
                Op::AddConstraint { constraint, .. } => {
                    if let Some(def) = convert_table_constraint(&table, constraint)? {
                        self.catalog.add_constraint(def)?;
                        self.validate_all_rows(&table)?;
                        touched += 1;
                    }
                }
                Op::DropConstraint {
                    name, if_exists, ..
                } => {
                    let removed = self.catalog.drop_constraint(&name.value);
                    if !removed && !*if_exists {
                        return Err(SenkuError::NotFound(format!("constraint '{}'", name.value)));
                    }
                    touched += 1;
                }
                Op::DropPrimaryKey { .. } => {
                    if let Some(pk) = self
                        .catalog
                        .constraints_for(&table)
                        .into_iter()
                        .find(|c| c.kind == ConstraintKind::PrimaryKey)
                    {
                        let name = pk.name.clone();
                        self.catalog.drop_constraint(&name);
                        touched += 1;
                    }
                }
                other => {
                    return Err(SenkuError::Sql(format!(
                        "unsupported ALTER TABLE operation: {other}"
                    )))
                }
            }
        }
        self.rebuild_indexes_for(&table);
        self.catalog.save_if_dirty()?;
        Ok(QueryResult::command(
            format!("table '{table}' altered ({touched} operation(s))"),
            touched,
        ))
    }

    fn rename_column(&mut self, table: &str, old: &str, new: &str) -> Result<()> {
        if old.eq_ignore_ascii_case(new) {
            return Ok(());
        }
        {
            let schema = self
                .catalog
                .table_mut(table)
                .ok_or_else(|| SenkuError::NotFound(format!("table '{table}'")))?;
            if schema.column(new).is_some() {
                return Err(SenkuError::Constraint(format!(
                    "column '{new}' already exists"
                )));
            }
            let col = schema
                .columns
                .iter_mut()
                .find(|c| c.name.eq_ignore_ascii_case(old))
                .ok_or_else(|| SenkuError::NotFound(format!("column '{old}'")))?;
            col.name = new.to_string();
        }
        for c in self.catalog.constraints.iter_mut() {
            if c.table.eq_ignore_ascii_case(table) {
                for col in c.columns.iter_mut() {
                    if col.eq_ignore_ascii_case(old) {
                        *col = new.to_string();
                    }
                }
            }
            if c.ref_table
                .as_deref()
                .map(|t| t.eq_ignore_ascii_case(table))
                .unwrap_or(false)
            {
                for col in c.ref_columns.iter_mut() {
                    if col.eq_ignore_ascii_case(old) {
                        *col = new.to_string();
                    }
                }
            }
        }
        for idx in self.catalog.indexes.values_mut() {
            if idx.table.eq_ignore_ascii_case(table) {
                for col in idx.columns.iter_mut() {
                    if col.eq_ignore_ascii_case(old) {
                        *col = new.to_string();
                    }
                }
            }
        }
        self.catalog.touch();
        Ok(())
    }

    fn rename_table(&mut self, old: &str, new: &str) -> Result<()> {
        if self.catalog.table_exists(new) || self.catalog.view(new).is_some() {
            return Err(SenkuError::Constraint(format!(
                "relation '{new}' already exists"
            )));
        }
        let key = old.to_ascii_lowercase();
        let new_key = new.to_ascii_lowercase();
        let mut schema = self
            .catalog
            .tables
            .shift_remove(&key)
            .ok_or_else(|| SenkuError::NotFound(format!("table '{old}'")))?;
        schema.name = new_key.clone();
        self.catalog.tables.insert(new_key.clone(), schema);
        if let Some(mut physical) = self.catalog.physical.shift_remove(&key) {
            physical.table = new_key.clone();
            self.catalog.physical.insert(new_key.clone(), physical);
        }
        for c in self.catalog.constraints.iter_mut() {
            if c.table.eq_ignore_ascii_case(old) {
                c.table = new_key.clone();
            }
            if c.ref_table
                .as_deref()
                .map(|t| t.eq_ignore_ascii_case(old))
                .unwrap_or(false)
            {
                c.ref_table = Some(new_key.clone());
            }
        }
        for idx in self.catalog.indexes.values_mut() {
            if idx.table.eq_ignore_ascii_case(old) {
                idx.table = new_key.clone();
            }
        }
        for t in self.catalog.tables.values_mut() {
            if t.parent
                .as_deref()
                .map(|p| p.eq_ignore_ascii_case(old))
                .unwrap_or(false)
            {
                t.parent = Some(new_key.clone());
            }
        }
        self.catalog.touch();
        Ok(())
    }

    fn default_for(&mut self, col: &CatalogColumn) -> Result<Value> {
        match &col.default {
            Some(text) => {
                let expr = parse_expr(text)?;
                let value = eval::eval_expr(self, &expr, &Scope::default())?;
                col.data_type.coerce(value)
            }
            None => Ok(Value::Null),
        }
    }

    fn rewrite_rows<F>(&mut self, table: &str, mut transform: F) -> Result<usize>
    where
        F: FnMut(&mut Database, &[Value]) -> Result<Vec<Value>>,
    {
        let schema = self.catalog.require_table(table)?.clone();
        if schema.first_page == 0 {
            return Ok(0);
        }
        let rows = heap_scan(&mut self.storage, schema.first_page)?;
        let mut count = 0;
        for (rid, bytes) in rows {
            let row: Vec<Value> = bincode::deserialize(&bytes)?;
            let new_row = transform(self, &row)?;
            let encoded = bincode::serialize(&new_row)?;
            heap_update(&mut self.storage, schema.first_page, rid, &encoded)?;
            count += 1;
        }
        self.catalog.set_row_count(
            table,
            heap_count(&mut self.storage, schema.first_page)? as u64,
        );
        Ok(count)
    }

    fn validate_all_rows(&mut self, table: &str) -> Result<()> {
        let schema = self.catalog.require_table(table)?.clone();
        if schema.first_page == 0 {
            return Ok(());
        }
        let rows = heap_scan(&mut self.storage, schema.first_page)?;
        for (rid, bytes) in rows {
            let row: Vec<Value> = bincode::deserialize(&bytes)?;
            self.validate_row(table, &row, Some(rid))?;
        }
        Ok(())
    }

    // ------------------------------------------------------------- DDL: views

    fn create_view(&mut self, cv: &sqlparser::ast::CreateView) -> Result<QueryResult> {
        let name = object_name(&cv.name);
        let exists = self.catalog.view(&name).is_some();
        if exists {
            if cv.if_not_exists {
                return Ok(QueryResult::command(
                    format!("view '{name}' already exists"),
                    0,
                ));
            }
            if cv.or_replace {
                self.catalog.drop_view(&name);
            } else {
                return Err(SenkuError::Constraint(format!(
                    "relation '{name}' already exists"
                )));
            }
        } else if self.catalog.table_exists(&name) {
            return Err(SenkuError::Constraint(format!(
                "relation '{name}' already exists"
            )));
        }
        self.require_admin_or_new_relation(&name)?;

        let rs = query::execute_query(self, &cv.query, None)?;
        let mut columns: Vec<String> = cv.columns.iter().map(|c| c.name.value.clone()).collect();
        if columns.is_empty() {
            columns = rs.labels();
        }
        let sql = cv.query.to_string();
        self.catalog.create_view(&self.user, &name, &sql, columns)?;
        self.catalog.save_if_dirty()?;
        Ok(QueryResult::command(format!("view '{name}' created"), 0))
    }

    fn drop_view_cascade(&mut self, name: &str, cascade: bool) -> Result<bool> {
        let dependents: Vec<String> = self
            .catalog
            .dependent_views(name)
            .into_iter()
            .map(|v| v.name.clone())
            .filter(|n| !n.eq_ignore_ascii_case(name))
            .collect();
        if !dependents.is_empty() {
            if !cascade {
                return Err(SenkuError::Constraint(format!(
                    "view '{name}' is referenced by {}",
                    dependents.join(", ")
                )));
            }
            for d in dependents {
                self.drop_view_cascade(&d, true)?;
            }
        }
        Ok(self.catalog.drop_view(name).is_some())
    }

    // ------------------------------------------------------------ DDL: index

    fn create_index(&mut self, ci: &sqlparser::ast::CreateIndex) -> Result<QueryResult> {
        let table = object_name(&ci.table_name);
        let schema = self.catalog.require_table(&table)?.clone();
        self.require_owner(&table)?;
        let columns: Vec<String> = ci
            .columns
            .iter()
            .map(index_column_name)
            .collect::<Result<Vec<_>>>()?;
        if columns.is_empty() {
            return Err(SenkuError::Sql(
                "CREATE INDEX requires at least one column".into(),
            ));
        }
        for c in &columns {
            if schema.column(c).is_none() {
                return Err(SenkuError::NotFound(format!(
                    "column '{c}' on table '{table}'"
                )));
            }
        }
        let name = ci
            .name
            .as_ref()
            .map(object_name)
            .unwrap_or_else(|| format!("{}_{}_idx", table, columns.join("_")));
        let kind = ci
            .using
            .as_ref()
            .map(|u| u.to_string().to_ascii_uppercase())
            .map(|u| match u.as_str() {
                "HASH" => IndexKind::Hash,
                "SEQUENTIAL" | "SEQ" => IndexKind::Sequential,
                "HEAP" => IndexKind::Heap,
                _ => IndexKind::BTree,
            })
            .unwrap_or(IndexKind::BTree);
        let pk = self.catalog.primary_key(&table).unwrap_or_default();
        let mode = if !pk.is_empty()
            && pk.len() == columns.len()
            && pk
                .iter()
                .zip(columns.iter())
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            IndexMode::Primary
        } else {
            IndexMode::Secondary
        };
        let def = IndexDefinition {
            name: name.clone(),
            table: table.clone(),
            columns,
            kind,
            mode,
            density: Density::Dense,
            unique: ci.unique,
            btree_order: 8,
            owner: self.user.clone(),
        };
        self.catalog.register_index(def)?;
        self.rebuild_index(&name)?;
        self.catalog.save_if_dirty()?;
        Ok(QueryResult::command(format!("index '{name}' created"), 0))
    }

    fn rebuild_index(&mut self, name: &str) -> Result<()> {
        let Some(def) = self
            .catalog
            .indexes
            .get(&name.to_ascii_lowercase())
            .cloned()
        else {
            return Ok(());
        };
        let mut index = Index::create(def.to_meta(), def.btree_order)?;
        let schema = self.catalog.require_table(&def.table)?.clone();
        if schema.first_page != 0 {
            for (rid, bytes) in heap_scan(&mut self.storage, schema.first_page)? {
                let row: Vec<Value> = bincode::deserialize(&bytes)?;
                let key = composite_key(&schema, &row, &def.columns);
                index.insert(key, rid)?;
            }
        }
        self.index_cache
            .insert(def.name.to_ascii_lowercase(), index);
        Ok(())
    }

    fn rebuild_indexes_for(&mut self, table: &str) {
        let names: Vec<String> = self
            .catalog
            .indexes_for(table)
            .into_iter()
            .map(|i| i.name.clone())
            .collect();
        for name in names {
            let _ = self.rebuild_index(&name);
        }
    }

    // ------------------------------------------------------------------ DML

    fn execute_insert(&mut self, insert: &Insert) -> Result<QueryResult> {
        let table = match &insert.table {
            TableObject::TableName(name) => object_name(name),
            other => {
                return Err(SenkuError::Sql(format!(
                    "unsupported INSERT target: {other}"
                )))
            }
        };
        self.catalog
            .check_privilege(&self.user, &table, crate::catalog::Privilege::Insert)?;
        let schema = self.catalog.require_table(&table)?.clone();

        let target_columns: Vec<String> = if insert.columns.is_empty() {
            schema.column_names()
        } else {
            insert
                .columns
                .iter()
                .map(object_name)
                .collect::<Vec<String>>()
        };
        for c in &target_columns {
            if schema.column(c).is_none() {
                return Err(SenkuError::NotFound(format!(
                    "column '{c}' on table '{table}'"
                )));
            }
        }

        let mut input_rows: Vec<Vec<Value>> = Vec::new();
        if !insert.assignments.is_empty() {
            let mut row = self.default_row(&schema)?;
            let scope = table_scope(&schema, &row);
            for Assignment { target, value } in &insert.assignments {
                let col = assignment_column(target)?;
                let idx = schema
                    .column_index(&col)
                    .ok_or_else(|| SenkuError::NotFound(format!("column '{col}'")))?;
                row[idx] = eval::eval_expr(self, value, &scope)?;
            }
            input_rows.push(row);
        } else if let Some(source) = &insert.source {
            let rs = query::execute_query(self, source, None)?;
            if !insert.columns.is_empty() && rs.columns.len() != target_columns.len() {
                return Err(SenkuError::Sql(
                    "INSERT column count does not match source".into(),
                ));
            }
            input_rows = rs.rows;
        } else {
            return Err(SenkuError::Sql("INSERT has no source".into()));
        }

        let mut affected = 0;
        for raw in input_rows {
            let mut row = self.default_row(&schema)?;
            for (i, value) in raw.into_iter().enumerate() {
                let col = target_columns
                    .get(i)
                    .ok_or_else(|| SenkuError::Sql("too many INSERT values".into()))?;
                let idx = schema.column_index(col).unwrap();
                row[idx] = value;
            }
            self.insert_row(&table, row)?;
            affected += 1;
        }
        self.catalog.set_row_count(
            &table,
            heap_count(&mut self.storage, schema.first_page)? as u64,
        );
        self.rebuild_indexes_for(&table);
        self.catalog.save_if_dirty()?;
        Ok(QueryResult::command(
            format!("INSERT {affected} row(s)"),
            affected,
        ))
    }

    fn default_row(&mut self, schema: &TableSchema) -> Result<Vec<Value>> {
        let mut row = Vec::with_capacity(schema.columns.len());
        for col in &schema.columns {
            row.push(self.default_for(col)?);
        }
        Ok(row)
    }

    fn insert_row(&mut self, table: &str, mut row: Vec<Value>) -> Result<Rid> {
        let schema = self.catalog.require_table(table)?.clone();
        if row.len() != schema.columns.len() {
            return Err(SenkuError::Sql(format!(
                "row width {} does not match {} columns of '{table}'",
                row.len(),
                schema.columns.len()
            )));
        }
        for (i, col) in schema.columns.iter().enumerate() {
            row[i] = col.data_type.coerce(row[i].clone())?;
        }

        if schema.table_type == TableType::Child {
            if let Some(parent) = &schema.parent {
                self.ensure_parent_row(parent, &schema, &row)?;
            }
        }
        self.validate_row(table, &row, None)?;
        let rid = heap_insert(
            &mut self.storage,
            schema.first_page,
            &bincode::serialize(&row)?,
        )?;
        Ok(rid)
    }

    fn ensure_parent_row(
        &mut self,
        parent: &str,
        child: &TableSchema,
        child_row: &[Value],
    ) -> Result<()> {
        let parent_schema = self.catalog.require_table(parent)?.clone();
        let mut parent_row = Vec::with_capacity(parent_schema.columns.len());
        for col in &parent_schema.columns {
            let value = child
                .column_index(&col.name)
                .map(|i| child_row[i].clone())
                .unwrap_or(Value::Null);
            parent_row.push(col.data_type.coerce(value)?);
        }
        let pk = self.catalog.primary_key(parent).unwrap_or_default();
        if pk.is_empty() {
            return Ok(());
        }
        let key: Vec<Value> = pk
            .iter()
            .map(|c| {
                parent_schema
                    .column_index(c)
                    .map(|i| parent_row[i].clone())
                    .unwrap_or(Value::Null)
            })
            .collect();
        if key.iter().any(Value::is_null) {
            return Ok(());
        }
        if !self.find_rows_by_values(parent, &pk, &key)?.is_empty() {
            return Ok(());
        }
        // Insert the parent row without triggering the child logic again for
        // this level; the parent may itself be a child of another table.
        let parent_type = parent_schema.table_type;
        if parent_type == TableType::Child {
            if let Some(grand) = &parent_schema.parent {
                self.ensure_parent_row(grand, &parent_schema, &parent_row)?;
            }
        }
        self.validate_row(parent, &parent_row, None)?;
        heap_insert(
            &mut self.storage,
            parent_schema.first_page,
            &bincode::serialize(&parent_row)?,
        )?;
        Ok(())
    }

    fn execute_update(
        &mut self,
        table_with_joins: &TableWithJoins,
        assignments: &[Assignment],
        selection: Option<&Expr>,
    ) -> Result<usize> {
        let table = only_table(std::slice::from_ref(table_with_joins))?;
        self.catalog
            .check_privilege(&self.user, &table, crate::catalog::Privilege::Update)?;
        let schema = self.catalog.require_table(&table)?.clone();
        let candidates = self.rows_with_rids(&table)?;
        let mut affected = 0;
        for (rid, row) in candidates {
            let scope = table_scope(&schema, &row);
            if let Some(pred) = selection {
                if !eval::eval_expr(self, pred, &scope)?.is_true() {
                    continue;
                }
            }
            let mut new_row = row.clone();
            for Assignment { target, value } in assignments {
                let col = assignment_column(target)?;
                let idx = schema
                    .column_index(&col)
                    .ok_or_else(|| SenkuError::NotFound(format!("column '{col}'")))?;
                new_row[idx] = eval::eval_expr(self, value, &scope)?;
            }
            for (i, col) in schema.columns.iter().enumerate() {
                new_row[i] = col.data_type.coerce(new_row[i].clone())?;
            }
            self.validate_row(&table, &new_row, Some(rid))?;
            heap_update(
                &mut self.storage,
                schema.first_page,
                rid,
                &bincode::serialize(&new_row)?,
            )?;
            affected += 1;
        }
        self.catalog.set_row_count(
            &table,
            heap_count(&mut self.storage, schema.first_page)? as u64,
        );
        self.rebuild_indexes_for(&table);
        self.catalog.save_if_dirty()?;
        Ok(affected)
    }

    fn execute_delete(&mut self, table: &str, selection: Option<&Expr>) -> Result<usize> {
        self.catalog
            .check_privilege(&self.user, table, crate::catalog::Privilege::Delete)?;
        let schema = self.catalog.require_table(table)?.clone();
        let candidates = self.rows_with_rids(table)?;
        let mut deleted = HashSet::new();
        let mut affected = 0;
        for (rid, row) in candidates {
            let scope = table_scope(&schema, &row);
            if let Some(pred) = selection {
                if !eval::eval_expr(self, pred, &scope)?.is_true() {
                    continue;
                }
            }
            self.delete_row_recursive(table, rid, &row, &mut deleted)?;
            affected += 1;
        }
        self.catalog.set_row_count(
            table,
            heap_count(&mut self.storage, schema.first_page)? as u64,
        );
        self.rebuild_indexes_for(table);
        self.catalog.save_if_dirty()?;
        Ok(affected)
    }

    fn delete_row_recursive(
        &mut self,
        table: &str,
        rid: Rid,
        row: &[Value],
        deleted: &mut HashSet<(String, u32, u16)>,
    ) -> Result<()> {
        let marker = (table.to_ascii_lowercase(), rid.page_id, rid.slot_id);
        if !deleted.insert(marker) {
            return Ok(());
        }
        let schema = self.catalog.require_table(table)?.clone();

        // Foreign keys that reference this row.
        let referencing: Vec<ConstraintDef> = self
            .catalog
            .referencing(table)
            .into_iter()
            .cloned()
            .collect();
        for fk in referencing {
            let child = fk.table.clone();
            let parent_values: Vec<Value> = fk
                .ref_columns
                .iter()
                .map(|c| {
                    schema
                        .column_index(c)
                        .map(|i| row[i].clone())
                        .unwrap_or(Value::Null)
                })
                .collect();
            if parent_values.iter().any(Value::is_null) {
                continue;
            }
            let matches = self.find_rows_by_values(&child, &fk.columns, &parent_values)?;
            if matches.is_empty() {
                continue;
            }
            match fk.on_delete {
                ReferentialAction::Cascade => {
                    for (child_rid, child_row) in matches {
                        self.delete_row_recursive(&child, child_rid, &child_row, deleted)?;
                    }
                }
                ReferentialAction::SetNull => {
                    let child_schema = self.catalog.require_table(&child)?.clone();
                    for (child_rid, mut child_row) in matches {
                        for col in &fk.columns {
                            if let Some(i) = child_schema.column_index(col) {
                                child_row[i] = Value::Null;
                            }
                        }
                        self.validate_row(&child, &child_row, Some(child_rid))?;
                        heap_update(
                            &mut self.storage,
                            child_schema.first_page,
                            child_rid,
                            &bincode::serialize(&child_row)?,
                        )?;
                    }
                }
                ReferentialAction::SetDefault => {
                    let child_schema = self.catalog.require_table(&child)?.clone();
                    for (child_rid, mut child_row) in matches {
                        for (j, col) in fk.columns.iter().enumerate() {
                            if let Some(i) = child_schema.column_index(col) {
                                child_row[i] = parent_values.get(j).cloned().unwrap_or(Value::Null);
                            }
                        }
                        self.validate_row(&child, &child_row, Some(child_rid))?;
                        heap_update(
                            &mut self.storage,
                            child_schema.first_page,
                            child_rid,
                            &bincode::serialize(&child_row)?,
                        )?;
                    }
                }
                ReferentialAction::Restrict | ReferentialAction::NoAction => {
                    return Err(SenkuError::Constraint(format!(
                        "cannot delete from '{table}': referenced by '{}'",
                        fk.name
                    )));
                }
            }
        }

        // ISA/weak children linked by the logical parent pointer.
        let children: Vec<TableSchema> = self
            .catalog
            .tables
            .values()
            .filter(|t| {
                t.parent
                    .as_deref()
                    .map(|p| p.eq_ignore_ascii_case(table))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        let parent_pk = self.catalog.primary_key(table).unwrap_or_default();
        for child in children {
            let cols: Vec<String> = parent_pk
                .iter()
                .filter(|c| child.column(c).is_some())
                .cloned()
                .collect();
            if cols.len() != parent_pk.len() {
                continue;
            }
            let values: Vec<Value> = parent_pk
                .iter()
                .map(|c| {
                    schema
                        .column_index(c)
                        .map(|i| row[i].clone())
                        .unwrap_or(Value::Null)
                })
                .collect();
            if values.iter().any(Value::is_null) {
                continue;
            }
            if let Ok(matches) = self.find_rows_by_values(&child.name, &cols, &values) {
                for (child_rid, child_row) in matches {
                    let _ = self.delete_row_recursive(&child.name, child_rid, &child_row, deleted);
                }
            }
        }

        heap_delete(&mut self.storage, rid)?;
        Ok(())
    }

    fn truncate_table(&mut self, table: &str) -> Result<usize> {
        self.require_owner(table)?;
        let schema = self.catalog.require_table(table)?.clone();
        let rows = self.rows_with_rids(table)?;
        let count = rows.len();
        for (rid, _) in rows {
            heap_delete(&mut self.storage, rid)?;
        }
        self.catalog.set_row_count(table, 0);
        self.catalog.save_if_dirty()?;
        let _ = schema;
        Ok(count)
    }

    // -------------------------------------------------------------- validation

    fn validate_row(&mut self, table: &str, row: &[Value], exclude: Option<Rid>) -> Result<()> {
        let schema = self.catalog.require_table(table)?.clone();
        if row.len() != schema.columns.len() {
            return Err(SenkuError::Sql(format!(
                "row width {} does not match {} columns of '{table}'",
                row.len(),
                schema.columns.len()
            )));
        }
        for col in &schema.columns {
            let value = &row[schema.column_index(&col.name).unwrap()];
            if !col.nullable && value.is_null() {
                return Err(SenkuError::Constraint(format!(
                    "column '{}' on '{}' may not be NULL",
                    col.name, table
                )));
            }
        }

        let constraints: Vec<ConstraintDef> = self
            .catalog
            .constraints_for(table)
            .into_iter()
            .cloned()
            .collect();
        let existing = self.rows_with_rids(table)?;
        for c in &constraints {
            match c.kind {
                ConstraintKind::PrimaryKey | ConstraintKind::Unique => {
                    let values: Vec<Value> = c
                        .columns
                        .iter()
                        .map(|col| {
                            schema
                                .column_index(col)
                                .map(|i| row[i].clone())
                                .unwrap_or(Value::Null)
                        })
                        .collect();
                    if values.iter().all(Value::is_null) {
                        continue;
                    }
                    if c.kind == ConstraintKind::Unique && values.iter().any(Value::is_null) {
                        continue;
                    }
                    for (rid, other) in &existing {
                        if Some(*rid) == exclude {
                            continue;
                        }
                        if c.columns.iter().zip(values.iter()).all(|(col, val)| {
                            schema
                                .column_index(col)
                                .map(|i| &other[i] == val)
                                .unwrap_or(false)
                        }) {
                            return Err(SenkuError::Constraint(format!(
                                "duplicate key for {} on '{}'",
                                c.name, table
                            )));
                        }
                    }
                }
                ConstraintKind::ForeignKey => {
                    let values: Vec<Value> = c
                        .columns
                        .iter()
                        .map(|col| {
                            schema
                                .column_index(col)
                                .map(|i| row[i].clone())
                                .unwrap_or(Value::Null)
                        })
                        .collect();
                    if values.iter().any(Value::is_null) {
                        continue;
                    }
                    let ref_table = c.ref_table.clone().ok_or_else(|| {
                        SenkuError::Constraint(format!("{} has no referenced table", c.name))
                    })?;
                    let ref_cols = if c.ref_columns.is_empty() {
                        self.catalog.primary_key(&ref_table).ok_or_else(|| {
                            SenkuError::Constraint(format!(
                                "referenced table '{ref_table}' has no primary key"
                            ))
                        })?
                    } else {
                        c.ref_columns.clone()
                    };
                    if self
                        .find_rows_by_values(&ref_table, &ref_cols, &values)?
                        .is_empty()
                    {
                        return Err(SenkuError::Constraint(format!(
                            "foreign key {} on '{}' has no matching row in '{}'",
                            c.name, table, ref_table
                        )));
                    }
                }
                ConstraintKind::Check => {
                    if let Some(expr_text) = &c.check_expr {
                        let expr = parse_expr(expr_text)?;
                        let scope = table_scope(&schema, row);
                        let result = eval::eval_expr(self, &expr, &scope)?;
                        if result.is_true() {
                            continue;
                        }
                        if result.is_null() {
                            continue;
                        }
                        return Err(SenkuError::Constraint(format!(
                            "CHECK {} failed on '{}'",
                            c.name, table
                        )));
                    }
                }
                ConstraintKind::NotNull => {}
            }
        }

        // Unique indexes enforce the same uniqueness as UNIQUE constraints.
        let unique_indexes: Vec<IndexDefinition> = self
            .catalog
            .indexes_for(table)
            .into_iter()
            .filter(|i| i.unique)
            .cloned()
            .collect();
        for idx in unique_indexes {
            let values: Vec<Value> = idx
                .columns
                .iter()
                .map(|col| {
                    schema
                        .column_index(col)
                        .map(|i| row[i].clone())
                        .unwrap_or(Value::Null)
                })
                .collect();
            if values.iter().any(Value::is_null) {
                continue;
            }
            for (rid, other) in &existing {
                if Some(*rid) == exclude {
                    continue;
                }
                if idx.columns.iter().zip(values.iter()).all(|(col, val)| {
                    schema
                        .column_index(col)
                        .map(|i| &other[i] == val)
                        .unwrap_or(false)
                }) {
                    return Err(SenkuError::Constraint(format!(
                        "duplicate key for unique index '{}' on '{}'",
                        idx.name, table
                    )));
                }
            }
        }
        Ok(())
    }

    fn find_rows_by_values(
        &mut self,
        table: &str,
        columns: &[String],
        values: &[Value],
    ) -> Result<Vec<(Rid, Vec<Value>)>> {
        if !self.catalog.table_exists(table) {
            return Ok(Vec::new());
        }
        let schema = self.catalog.require_table(table)?.clone();
        let indexes: Vec<usize> = columns
            .iter()
            .map(|c| schema.column_index(c))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        let mut out = Vec::new();
        for (rid, row) in self.rows_with_rids(table)? {
            if indexes.len() == columns.len()
                && indexes
                    .iter()
                    .zip(values.iter())
                    .all(|(i, v)| &row[*i] == v)
            {
                out.push((rid, row));
            }
        }
        Ok(out)
    }

    fn rows_with_rids(&mut self, table: &str) -> Result<Vec<(Rid, Vec<Value>)>> {
        let schema = self.catalog.require_table(table)?.clone();
        if schema.first_page == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for (rid, bytes) in heap_scan(&mut self.storage, schema.first_page)? {
            let row: Vec<Value> = bincode::deserialize(&bytes)?;
            out.push((rid, row));
        }
        Ok(out)
    }

    #[allow(dead_code)]
    pub(crate) fn table_rows(&mut self, table: &str) -> Result<Vec<Vec<Value>>> {
        Ok(self
            .rows_with_rids(table)?
            .into_iter()
            .map(|(_, r)| r)
            .collect())
    }

    // ------------------------------------------------------------------- drop

    fn drop_objects(
        &mut self,
        object_type: &ObjectType,
        names: &[ObjectName],
        if_exists: bool,
        cascade: bool,
    ) -> Result<QueryResult> {
        let mut count = 0;
        for name in names {
            let n = object_name(name);
            match object_type {
                ObjectType::Table => {
                    if !self.catalog.table_exists(&n) {
                        if if_exists {
                            continue;
                        }
                        return Err(SenkuError::NotFound(format!("table '{n}'")));
                    }
                    self.require_owner(&n)?;
                    self.drop_table_cascade(&n, cascade)?;
                    count += 1;
                }
                ObjectType::View => {
                    if self.catalog.view(&n).is_none() {
                        if if_exists {
                            continue;
                        }
                        return Err(SenkuError::NotFound(format!("view '{n}'")));
                    }
                    self.require_owner(&n)?;
                    if !self.drop_view_cascade(&n, cascade)? && !if_exists {
                        return Err(SenkuError::NotFound(format!("view '{n}'")));
                    }
                    count += 1;
                }
                ObjectType::Index => {
                    if self.catalog.drop_index(&n).is_none() && !if_exists {
                        return Err(SenkuError::NotFound(format!("index '{n}'")));
                    }
                    self.index_cache.remove(&n);
                    count += 1;
                }
                other => {
                    return Err(SenkuError::Sql(format!(
                        "unsupported DROP object type: {other}"
                    )))
                }
            }
        }
        self.catalog.save_if_dirty()?;
        Ok(QueryResult::command(
            format!("DROP {count} object(s)"),
            count,
        ))
    }

    fn drop_table_cascade(&mut self, name: &str, cascade: bool) -> Result<()> {
        let dependents: Vec<String> = self
            .catalog
            .dependent_views(name)
            .into_iter()
            .map(|v| v.name.clone())
            .collect();
        if !dependents.is_empty() {
            if !cascade {
                return Err(SenkuError::Constraint(format!(
                    "table '{name}' is referenced by view(s) {}",
                    dependents.join(", ")
                )));
            }
            for d in dependents {
                self.drop_view_cascade(&d, true)?;
            }
        }
        let referencing: Vec<String> = self
            .catalog
            .referencing(name)
            .into_iter()
            .map(|c| c.table.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if !referencing.is_empty() {
            if !cascade {
                return Err(SenkuError::Constraint(format!(
                    "table '{name}' is referenced by {}",
                    referencing.join(", ")
                )));
            }
            for child in referencing {
                if self.catalog.table_exists(&child) {
                    self.drop_table_cascade(&child, true)?;
                }
            }
        }
        let children: Vec<String> = self
            .catalog
            .tables
            .values()
            .filter(|t| {
                t.parent
                    .as_deref()
                    .map(|p| p.eq_ignore_ascii_case(name))
                    .unwrap_or(false)
            })
            .map(|t| t.name.clone())
            .collect();
        for child in children {
            if self.catalog.table_exists(&child) {
                self.drop_table_cascade(&child, true)?;
            }
        }
        if let Some(schema) = self.catalog.drop_table(name) {
            self.free_heap(schema.first_page)?;
        }
        self.catalog.save_if_dirty()?;
        Ok(())
    }

    fn free_heap(&mut self, first_page: u32) -> Result<()> {
        if first_page == 0 {
            return Ok(());
        }
        let mut pages = Vec::new();
        let mut cur = first_page;
        let mut guard = 0u32;
        while cur != 0 && guard <= self.storage.page_count() {
            let page = self.storage.get_page(cur)?;
            let next = page.next_page();
            pages.push(cur);
            cur = next;
            guard += 1;
        }
        for page in pages {
            let _ = self.storage.free_page(page);
        }
        Ok(())
    }

    // --------------------------------------------------------------- helpers

    pub(crate) fn check_select(&self, relation: &str) -> Result<()> {
        self.catalog
            .check_privilege(&self.user, relation, crate::catalog::Privilege::Select)
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        if self.ephemeral_files.is_empty() {
            return;
        }
        for file in &self.ephemeral_files {
            let _ = std::fs::remove_file(file);
        }
    }
}

// -------------------------------------------------------------------- helpers

fn validate_database_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 64 {
        return Err(SenkuError::Sql(format!("invalid database name '{name}'")));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(SenkuError::Sql(format!(
            "database name '{name}' may only contain letters, digits, '_' and '-'"
        )));
    }
    if name.starts_with('.') || name.starts_with('-') {
        return Err(SenkuError::Sql(format!("invalid database name '{name}'")));
    }
    Ok(())
}

fn statement_mutates(stmt: &Statement) -> bool {
    if let Statement::Drop { object_type, .. } = stmt {
        if *object_type == ObjectType::Database {
            return false;
        }
    }
    matches!(
        stmt,
        Statement::Insert(_)
            | Statement::Update(_)
            | Statement::Delete(_)
            | Statement::CreateTable(_)
            | Statement::CreateView(_)
            | Statement::CreateIndex(_)
            | Statement::AlterTable(_)
            | Statement::Drop { .. }
            | Statement::Truncate(_)
            | Statement::Grant(_)
            | Statement::Revoke(_)
    )
}

/// Map the SQL privilege list onto the catalog privilege model.
fn grant_privileges(privileges: &sqlparser::ast::Privileges) -> Result<Vec<Privilege>> {
    use sqlparser::ast::{Action, Privileges};
    match privileges {
        Privileges::All { .. } => Ok(vec![
            Privilege::Select,
            Privilege::Insert,
            Privilege::Update,
            Privilege::Delete,
        ]),
        Privileges::Actions(actions) => {
            let mut out: Vec<Privilege> = Vec::new();
            for action in actions {
                let privilege = match action {
                    Action::Select { .. } => Privilege::Select,
                    Action::Insert { .. } => Privilege::Insert,
                    Action::Update { .. } => Privilege::Update,
                    Action::Delete => Privilege::Delete,
                    other => {
                        return Err(SenkuError::Sql(format!("unsupported privilege: {other}")))
                    }
                };
                if !out.contains(&privilege) {
                    out.push(privilege);
                }
            }
            if out.is_empty() {
                return Err(SenkuError::Sql(
                    "GRANT requires at least one privilege".into(),
                ));
            }
            Ok(out)
        }
    }
}

/// Resolve the object list of a GRANT / REVOKE statement.
fn grant_objects(objects: Option<&sqlparser::ast::GrantObjects>) -> Result<Vec<String>> {
    use sqlparser::ast::GrantObjects;
    let Some(objects) = objects else {
        return Err(SenkuError::Sql(
            "GRANT / REVOKE requires an object list, for example ON students".into(),
        ));
    };
    match objects {
        GrantObjects::Tables(names) | GrantObjects::Views(names) => {
            Ok(names.iter().map(object_name).collect())
        }
        GrantObjects::Sequences(names) => Ok(names.iter().map(object_name).collect()),
        other => Err(SenkuError::Sql(format!(
            "unsupported grant target: {other}"
        ))),
    }
}

/// Resolve the grantee list of a GRANT / REVOKE statement.
fn grant_grantees(grantees: &[sqlparser::ast::Grantee]) -> Result<Vec<String>> {
    use sqlparser::ast::{GranteeName, GranteesType};
    let mut out = Vec::new();
    for grantee in grantees {
        match (&grantee.grantee_type, &grantee.name) {
            (GranteesType::Public, _) => {
                return Err(SenkuError::Sql(
                    "PUBLIC grantees are not supported; name a user instead".into(),
                ))
            }
            (_, Some(GranteeName::ObjectName(name))) => out.push(object_name(name)),
            (_, Some(GranteeName::UserHost { user, .. })) => out.push(user.value.clone()),
            _ => {
                return Err(SenkuError::Sql(
                    "GRANT / REVOKE requires a named user".into(),
                ))
            }
        }
    }
    if out.is_empty() {
        return Err(SenkuError::Sql(
            "GRANT / REVOKE requires at least one grantee".into(),
        ));
    }
    Ok(out)
}

fn rewrite_weak_of(sql: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(sql.len() + 24);
    let mut parents = Vec::new();
    let mut rest = sql;
    loop {
        let upper = rest.to_ascii_uppercase();
        let Some(pos) = upper.find("WEAK OF") else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..pos]);
        let after = &rest[pos + "WEAK OF".len()..];
        let trimmed = after.trim_start();
        let offset = after.len() - trimmed.len();
        let ident: String = trimmed
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if ident.is_empty() {
            out.push_str(&rest[pos..]);
            break;
        }
        let end = pos + "WEAK OF".len() + offset + ident.len();
        out.push_str("INHERITS (");
        out.push_str(&ident);
        out.push(')');
        parents.push(ident.to_ascii_lowercase());
        rest = &rest[end..];
    }
    (out, parents)
}

fn only_table(tables: &[TableWithJoins]) -> Result<String> {
    if tables.len() != 1 || !tables[0].joins.is_empty() {
        return Err(SenkuError::Sql(
            "only a single base table is supported here".into(),
        ));
    }
    match &tables[0].relation {
        TableFactor::Table { name, .. } => Ok(object_name(name)),
        other => Err(SenkuError::Sql(format!(
            "expected a base table, got {other}"
        ))),
    }
}

pub(crate) fn table_scope(schema: &TableSchema, row: &[Value]) -> Scope {
    let columns = schema
        .columns
        .iter()
        .map(|c| Column::qualified(c.name.clone(), schema.name.clone()))
        .collect();
    Scope::new(columns, row.to_vec())
}

fn assignment_column(target: &sqlparser::ast::AssignmentTarget) -> Result<String> {
    match target {
        sqlparser::ast::AssignmentTarget::ColumnName(name) => Ok(object_name(name)),
        sqlparser::ast::AssignmentTarget::Tuple(names) => names
            .first()
            .map(object_name)
            .ok_or_else(|| SenkuError::Sql("empty assignment target".into())),
    }
}

fn index_column_name(col: &IndexColumn) -> Result<String> {
    match &col.column.expr {
        Expr::Identifier(i) => Ok(i.value.to_ascii_lowercase()),
        Expr::CompoundIdentifier(parts) => Ok(parts
            .last()
            .map(|i| i.value.to_ascii_lowercase())
            .unwrap_or_default()),
        other => Ok(expr_text(other).to_ascii_lowercase()),
    }
}

fn composite_key(schema: &TableSchema, row: &[Value], columns: &[String]) -> Value {
    if columns.len() == 1 {
        return schema
            .column_index(&columns[0])
            .map(|i| row[i].clone())
            .unwrap_or(Value::Null);
    }
    let parts: Vec<String> = columns
        .iter()
        .map(|c| {
            schema
                .column_index(c)
                .map(|i| row[i].to_sql_literal())
                .unwrap_or_else(|| "NULL".into())
        })
        .collect();
    Value::Text(parts.join("\u{1f}"))
}

fn referential_action(action: Option<SqlAction>) -> ReferentialAction {
    match action {
        Some(SqlAction::Cascade) => ReferentialAction::Cascade,
        Some(SqlAction::SetNull) => ReferentialAction::SetNull,
        Some(SqlAction::SetDefault) => ReferentialAction::SetDefault,
        Some(SqlAction::Restrict) => ReferentialAction::Restrict,
        _ => ReferentialAction::NoAction,
    }
}

fn convert_columns(
    table: &str,
    columns: &[sqlparser::ast::ColumnDef],
) -> Result<(Vec<CatalogColumn>, Vec<ConstraintDef>)> {
    let mut out = Vec::with_capacity(columns.len());
    let mut constraints = Vec::new();
    let mut inline_pk: Vec<String> = Vec::new();
    for (ordinal, c) in columns.iter().enumerate() {
        let mut col =
            CatalogColumn::new(c.name.value.clone(), map_data_type(&c.data_type), ordinal);
        for option in &c.options {
            match &option.option {
                ColumnOption::NotNull => col.nullable = false,
                ColumnOption::Null => col.nullable = true,
                ColumnOption::Default(expr) => col.default = Some(expr.to_string()),
                ColumnOption::PrimaryKey(_) => inline_pk.push(col.name.clone()),
                ColumnOption::Unique(_) => constraints.push(
                    ConstraintDef::new(table, ConstraintKind::Unique, vec![col.name.clone()])
                        .named(format!("{}_{}_key", table, col.name)),
                ),
                ColumnOption::ForeignKey(fk) => {
                    constraints.push(foreign_key_constraint(table, &col.name, fk)?);
                }
                ColumnOption::Check(check) => {
                    let name = check
                        .name
                        .as_ref()
                        .map(|n| n.value.clone())
                        .unwrap_or_else(|| format!("{}_{}_check", table, col.name));
                    constraints.push(
                        ConstraintDef::new(table, ConstraintKind::Check, vec![col.name.clone()])
                            .named(name)
                            .check(check.expr.to_string()),
                    );
                }
                _ => {}
            }
        }
        out.push(col);
    }
    if !inline_pk.is_empty() {
        constraints.push(
            ConstraintDef::new(table, ConstraintKind::PrimaryKey, inline_pk)
                .named(format!("{table}_pk")),
        );
    }
    Ok((out, constraints))
}

fn foreign_key_constraint(
    table: &str,
    local: &str,
    fk: &sqlparser::ast::ForeignKeyConstraint,
) -> Result<ConstraintDef> {
    let ref_table = object_name(&fk.foreign_table);
    let ref_cols: Vec<String> = fk
        .referred_columns
        .iter()
        .map(|i| i.value.clone())
        .collect();
    let mut def = ConstraintDef::new(table, ConstraintKind::ForeignKey, vec![local.to_string()])
        .references(&ref_table, ref_cols)
        .on_delete(referential_action(fk.on_delete));
    if let Some(name) = &fk.name {
        def = def.named(name.value.clone());
    }
    Ok(def)
}

fn convert_table_constraint(table: &str, tc: &TableConstraint) -> Result<Option<ConstraintDef>> {
    let (kind, columns, name, check_expr) = match tc {
        TableConstraint::PrimaryKey(pk) => (
            ConstraintKind::PrimaryKey,
            pk.columns
                .iter()
                .map(index_column_name)
                .collect::<Result<Vec<_>>>()?,
            pk.name.as_ref().map(|n| n.value.clone()),
            None,
        ),
        TableConstraint::Unique(u) => (
            ConstraintKind::Unique,
            u.columns
                .iter()
                .map(index_column_name)
                .collect::<Result<Vec<_>>>()?,
            u.name.as_ref().map(|n| n.value.clone()),
            None,
        ),
        TableConstraint::ForeignKey(f) => {
            let columns: Vec<String> = f.columns.iter().map(|i| i.value.clone()).collect();
            let ref_table = object_name(&f.foreign_table);
            let ref_cols: Vec<String> =
                f.referred_columns.iter().map(|i| i.value.clone()).collect();
            let mut def = ConstraintDef::new(table, ConstraintKind::ForeignKey, columns)
                .references(&ref_table, ref_cols)
                .on_delete(referential_action(f.on_delete))
                .on_update(referential_action(f.on_update));
            if let Some(name) = &f.name {
                def = def.named(name.value.clone());
            }
            return Ok(Some(def));
        }
        TableConstraint::Check(c) => (
            ConstraintKind::Check,
            Vec::new(),
            c.name.as_ref().map(|n| n.value.clone()),
            Some(c.expr.to_string()),
        ),
        _ => return Ok(None),
    };
    let mut def = ConstraintDef::new(table, kind, columns);
    if let Some(name) = name {
        def = def.named(name);
    }
    if let Some(expr) = check_expr {
        def = def.check(expr);
    }
    Ok(Some(def))
}
