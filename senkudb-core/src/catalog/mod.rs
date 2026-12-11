//! Three-layer catalog.
//!
//! 1. **Physical layer** – table → heap page mapping and row counts.
//! 2. **Logical layer** – table schemas, columns, constraints, views, indexes.
//! 3. **Security layer** – users, salted password hashes, grants and checks.
//!
//! The catalog persists as JSON alongside the database file and materialises
//! the seven system catalog tables (`SYS_USERS`, `SYS_TABLES`, `SYS_COLUMNS`,
//! `SYS_CONSTRAINTS`, `SYS_VIEWS`, `SYS_INDEXES`, `SYS_GRANTS`) for SQL and
//! GUI inspection.

pub mod schema;
pub mod security;

pub use schema::{
    now_string, ColumnDef, ConstraintDef, ConstraintKind, DataType, IndexDefinition, PhysicalEntry,
    ReferentialAction, TableSchema, TableType, ViewDef,
};
pub use security::{hash_password, Grant, Privilege, User};

use crate::error::{Result, SenkuError};
use crate::value::Value;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One materialised system catalog table.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SystemTable {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl SystemTable {
    pub fn column_index(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))
    }
}

/// The persisted catalog.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    dirty: bool,
    #[serde(default = "default_format")]
    pub format_version: u32,
    #[serde(default)]
    pub schema_version: u64,
    pub users: IndexMap<String, User>,
    #[serde(default)]
    pub grants: Vec<Grant>,
    pub tables: IndexMap<String, TableSchema>,
    #[serde(default)]
    pub constraints: Vec<ConstraintDef>,
    #[serde(default)]
    pub views: IndexMap<String, ViewDef>,
    #[serde(default)]
    pub indexes: IndexMap<String, IndexDefinition>,
    #[serde(default)]
    pub physical: IndexMap<String, PhysicalEntry>,
    next_user_id: i64,
    next_table_id: i64,
    next_index_id: i64,
}

fn default_format() -> u32 {
    1
}

fn key(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

fn sql_mentions(sql: &str, ident: &str) -> bool {
    sql.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .any(|t| t.eq_ignore_ascii_case(ident))
}

impl Catalog {
    /// Catalog file next to the database: `<db>.catalog`.
    pub fn path_for(db_path: &Path) -> PathBuf {
        let mut s = db_path.as_os_str().to_os_string();
        s.push(".catalog");
        PathBuf::from(s)
    }

    fn empty(path: PathBuf) -> Self {
        Catalog {
            path,
            dirty: false,
            format_version: 1,
            schema_version: 1,
            users: IndexMap::new(),
            grants: Vec::new(),
            tables: IndexMap::new(),
            constraints: Vec::new(),
            views: IndexMap::new(),
            indexes: IndexMap::new(),
            physical: IndexMap::new(),
            next_user_id: 1,
            next_table_id: 1,
            next_index_id: 1,
        }
    }

    /// Open or bootstrap a catalog. A fresh catalog always contains a DBA
    /// account `admin` with password `admin`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let mut catalog = if path.exists() && path.metadata().map(|m| m.len() > 0).unwrap_or(false)
        {
            let text = std::fs::read_to_string(&path)?;
            let mut c: Catalog = serde_json::from_str(&text)
                .map_err(|e| SenkuError::Corrupt(format!("catalog: {e}")))?;
            c.path = path;
            c.dirty = false;
            c
        } else {
            let mut c = Catalog::empty(path);
            c.create_user("admin", "admin", true, "DBA")?;
            c.save()?;
            c
        };
        catalog.ensure_admin()?;
        Ok(catalog)
    }

    /// A catalog that is not backed by a file (unit-test helper).
    pub fn ephemeral() -> Self {
        let mut c = Catalog::empty(PathBuf::from(":memory:"));
        c.create_user("admin", "admin", true, "DBA").unwrap();
        c.dirty = false;
        c
    }

    fn ensure_admin(&mut self) -> Result<()> {
        if self.users.is_empty() {
            self.create_user("admin", "admin", true, "DBA")?;
            self.save()?;
        }
        Ok(())
    }

    /// Persist the catalog as JSON.
    pub fn save(&mut self) -> Result<()> {
        if self.path.as_os_str() == ":memory:" {
            self.dirty = false;
            return Ok(());
        }
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(&*self)?;
        std::fs::write(&self.path, json)?;
        self.dirty = false;
        Ok(())
    }

    pub fn save_if_dirty(&mut self) -> Result<()> {
        if self.dirty {
            self.save()?;
        }
        Ok(())
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Mark a schema change, bumping the catalog generation.
    pub fn touch(&mut self) {
        self.dirty = true;
        self.schema_version += 1;
    }

    // ---------------------------------------------------------------- users

    /// Low-level user creation (permission checks live in [`Catalog::create_user_as`]).
    pub fn create_user(
        &mut self,
        username: &str,
        password: &str,
        is_admin: bool,
        role: &str,
    ) -> Result<()> {
        security::validate_credentials(username, password)?;
        let k = key(username);
        if self.users.contains_key(&k) {
            return Err(SenkuError::Constraint(format!(
                "user '{username}' already exists"
            )));
        }
        let user = security::new_user(self.next_user_id, username.trim(), password, is_admin, role);
        self.next_user_id += 1;
        self.users.insert(k, user);
        self.touch();
        Ok(())
    }

    /// Create a user as `actor`; requires DBA privileges.
    pub fn create_user_as(
        &mut self,
        actor: &str,
        username: &str,
        password: &str,
        is_admin: bool,
    ) -> Result<()> {
        let actor_user = self
            .user(actor)
            .cloned()
            .ok_or_else(|| SenkuError::Auth(format!("unknown user '{actor}'")))?;
        if !actor_user.is_admin() {
            return Err(SenkuError::Auth(format!(
                "user '{actor}' may not create users"
            )));
        }
        self.create_user(
            username,
            password,
            is_admin,
            if is_admin { "DBA" } else { "USER" },
        )
    }

    pub fn user(&self, username: &str) -> Option<&User> {
        self.users.get(&key(username))
    }

    pub fn authenticate(&self, username: &str, password: &str) -> Result<User> {
        let user = self
            .user(username)
            .ok_or_else(|| SenkuError::Auth(format!("unknown user '{username}'")))?;
        if !user.verify_password(password) {
            return Err(SenkuError::Auth(format!(
                "invalid password for user '{username}'"
            )));
        }
        Ok(user.clone())
    }

    pub fn drop_user(&mut self, username: &str) -> Result<()> {
        let k = key(username);
        let user = self
            .users
            .get(&k)
            .ok_or_else(|| SenkuError::NotFound(format!("user '{username}'")))?;
        if user.is_admin() && self.users.values().filter(|u| u.is_admin()).count() <= 1 {
            return Err(SenkuError::Constraint(
                "cannot drop the last administrator".into(),
            ));
        }
        self.users.shift_remove(&k);
        self.grants
            .retain(|g| !g.grantee.eq_ignore_ascii_case(username));
        self.touch();
        Ok(())
    }

    // ------------------------------------------------------------ privileges

    pub fn grant(
        &mut self,
        grantee: &str,
        object: &str,
        privilege: Privilege,
        granted_by: &str,
        grant_option: bool,
    ) -> Result<()> {
        if self.user(grantee).is_none() {
            return Err(SenkuError::Auth(format!("unknown user '{grantee}'")));
        }
        let obj = if object == "*" {
            "*".to_string()
        } else {
            key(object)
        };
        if obj != "*" && !self.tables.contains_key(&obj) && !self.views.contains_key(&obj) {
            return Err(SenkuError::NotFound(format!("object '{object}'")));
        }
        if let Some(g) = self.grants.iter_mut().find(|g| {
            g.grantee.eq_ignore_ascii_case(grantee)
                && g.object.eq_ignore_ascii_case(&obj)
                && g.privilege == privilege
        }) {
            g.grant_option = grant_option;
            self.touch();
            return Ok(());
        }
        self.grants.push(Grant {
            grantee: key(grantee),
            object: obj,
            privilege,
            grant_option,
            granted_by: key(granted_by),
        });
        self.touch();
        Ok(())
    }

    pub fn grant_as(
        &mut self,
        actor: &str,
        grantee: &str,
        object: &str,
        privilege: Privilege,
    ) -> Result<()> {
        let actor_user = self
            .user(actor)
            .ok_or_else(|| SenkuError::Auth(format!("unknown user '{actor}'")))?;
        let owns = self
            .tables
            .get(&key(object))
            .map(|t| t.owner.eq_ignore_ascii_case(actor))
            .unwrap_or(false)
            || self
                .views
                .get(&key(object))
                .map(|v| v.owner.eq_ignore_ascii_case(actor))
                .unwrap_or(false);
        if !actor_user.is_admin() && !owns {
            return Err(SenkuError::Auth(format!(
                "user '{actor}' cannot grant on '{object}'"
            )));
        }
        self.grant(grantee, object, privilege, actor, false)
    }

    pub fn revoke(&mut self, grantee: &str, object: &str, privilege: Privilege) -> bool {
        let before = self.grants.len();
        self.grants.retain(|g| {
            !(g.grantee.eq_ignore_ascii_case(grantee)
                && g.object.eq_ignore_ascii_case(object)
                && g.privilege == privilege)
        });
        let changed = self.grants.len() != before;
        if changed {
            self.touch();
        }
        changed
    }

    pub fn grants_for(&self, grantee: &str) -> Vec<&Grant> {
        self.grants
            .iter()
            .filter(|g| g.grantee.eq_ignore_ascii_case(grantee))
            .collect()
    }

    pub fn has_privilege(&self, username: &str, object: &str, privilege: Privilege) -> bool {
        let Some(user) = self.user(username) else {
            return false;
        };
        if user.is_admin() {
            return true;
        }
        let obj = key(object);
        let owns = self
            .tables
            .get(&obj)
            .map(|t| t.owner.eq_ignore_ascii_case(username))
            .unwrap_or(false)
            || self
                .views
                .get(&obj)
                .map(|v| v.owner.eq_ignore_ascii_case(username))
                .unwrap_or(false);
        if owns {
            return true;
        }
        self.grants.iter().any(|g| {
            g.grantee.eq_ignore_ascii_case(username)
                && (g.object == obj || g.object == "*")
                && g.privilege.covers(privilege)
        })
    }

    /// Enforce a privilege check, returning a descriptive error otherwise.
    pub fn check_privilege(
        &self,
        username: &str,
        object: &str,
        privilege: Privilege,
    ) -> Result<()> {
        if self.user(username).is_none() {
            return Err(SenkuError::Auth(format!("unknown user '{username}'")));
        }
        if self.has_privilege(username, object, privilege) {
            Ok(())
        } else {
            Err(SenkuError::Auth(format!(
                "user '{username}' lacks {} on '{}'",
                privilege.label(),
                object
            )))
        }
    }

    // ---------------------------------------------------------------- tables

    /// Register a base table and its physical heap page.
    pub fn register_table(
        &mut self,
        owner: &str,
        name: &str,
        columns: Vec<ColumnDef>,
        first_page: u32,
    ) -> Result<TableSchema> {
        if columns.is_empty() {
            return Err(SenkuError::Constraint(
                "a table must have at least one column".into(),
            ));
        }
        let k = key(name);
        if self.tables.contains_key(&k) || self.views.contains_key(&k) {
            return Err(SenkuError::Constraint(format!(
                "relation '{name}' already exists"
            )));
        }
        let mut seen = std::collections::HashSet::new();
        for c in &columns {
            if !seen.insert(c.name.to_ascii_lowercase()) {
                return Err(SenkuError::Constraint(format!(
                    "duplicate column '{}'",
                    c.name
                )));
            }
        }
        let schema = TableSchema {
            name: k.clone(),
            owner: key(owner),
            columns,
            first_page,
            table_type: TableType::Table,
            parent: None,
            created_at: now_string(),
        };
        self.physical.insert(
            k.clone(),
            PhysicalEntry {
                table: k.clone(),
                heap_page: first_page,
                row_count: 0,
            },
        );
        self.tables.insert(k, schema.clone());
        self.touch();
        Ok(schema)
    }

    pub fn drop_table(&mut self, name: &str) -> Option<TableSchema> {
        let k = key(name);
        let schema = self.tables.shift_remove(&k)?;
        self.physical.shift_remove(&k);
        self.constraints.retain(|c| {
            !c.table.eq_ignore_ascii_case(&k)
                && !c
                    .ref_table
                    .as_deref()
                    .map(|r| r.eq_ignore_ascii_case(&k))
                    .unwrap_or(false)
        });
        let index_names: Vec<String> = self
            .indexes
            .iter()
            .filter(|(_, i)| i.table.eq_ignore_ascii_case(&k))
            .map(|(n, _)| n.clone())
            .collect();
        for n in index_names {
            self.indexes.shift_remove(&n);
        }
        self.touch();
        Some(schema)
    }

    pub fn table(&self, name: &str) -> Option<&TableSchema> {
        self.tables.get(&key(name))
    }

    pub fn table_mut(&mut self, name: &str) -> Option<&mut TableSchema> {
        self.tables.get_mut(&key(name))
    }

    pub fn require_table(&self, name: &str) -> Result<&TableSchema> {
        self.table(name)
            .ok_or_else(|| SenkuError::NotFound(format!("table '{name}'")))
    }

    pub fn table_exists(&self, name: &str) -> bool {
        self.tables.contains_key(&key(name))
    }

    pub fn relation_exists(&self, name: &str) -> bool {
        let k = key(name);
        self.tables.contains_key(&k) || self.views.contains_key(&k) || Self::is_system_table(&k)
    }

    pub fn is_system_table(name: &str) -> bool {
        matches!(
            name.to_ascii_uppercase().as_str(),
            "SYS_USERS"
                | "SYS_TABLES"
                | "SYS_COLUMNS"
                | "SYS_CONSTRAINTS"
                | "SYS_VIEWS"
                | "SYS_INDEXES"
                | "SYS_GRANTS"
        )
    }

    pub fn add_column(&mut self, table: &str, mut column: ColumnDef) -> Result<()> {
        let k = key(table);
        let schema = self
            .tables
            .get_mut(&k)
            .ok_or_else(|| SenkuError::NotFound(format!("table '{table}'")))?;
        if schema.column(&column.name).is_some() {
            return Err(SenkuError::Constraint(format!(
                "column '{}' already exists",
                column.name
            )));
        }
        column.ordinal = schema.columns.len();
        schema.columns.push(column);
        self.touch();
        Ok(())
    }

    pub fn drop_column(&mut self, table: &str, column: &str) -> Result<ColumnDef> {
        let k = key(table);
        let constraints: Vec<&ConstraintDef> = self
            .constraints
            .iter()
            .filter(|c| {
                c.table.eq_ignore_ascii_case(&k)
                    && c.columns.iter().any(|x| x.eq_ignore_ascii_case(column))
            })
            .collect();
        if let Some(c) = constraints.first() {
            return Err(SenkuError::Constraint(format!(
                "column '{column}' is used by constraint {}",
                c.name
            )));
        }
        let schema = self
            .tables
            .get_mut(&k)
            .ok_or_else(|| SenkuError::NotFound(format!("table '{table}'")))?;
        let pos = schema
            .column_index(column)
            .ok_or_else(|| SenkuError::NotFound(format!("column '{column}'")))?;
        if schema.columns.len() == 1 {
            return Err(SenkuError::Constraint("cannot drop the last column".into()));
        }
        let removed = schema.columns.remove(pos);
        for (i, c) in schema.columns.iter_mut().enumerate() {
            c.ordinal = i;
        }
        self.touch();
        Ok(removed)
    }

    pub fn modify_column(
        &mut self,
        table: &str,
        column: &str,
        new_type: Option<DataType>,
        nullable: Option<bool>,
    ) -> Result<()> {
        let schema = self
            .table_mut(table)
            .ok_or_else(|| SenkuError::NotFound(format!("table '{table}'")))?;
        let col = schema
            .columns
            .iter_mut()
            .find(|c| c.name.eq_ignore_ascii_case(column))
            .ok_or_else(|| SenkuError::NotFound(format!("column '{column}'")))?;
        if let Some(t) = new_type {
            col.data_type = t;
        }
        if let Some(n) = nullable {
            col.nullable = n;
        }
        self.touch();
        Ok(())
    }

    pub fn set_table_parent(
        &mut self,
        table: &str,
        parent: &str,
        table_type: TableType,
    ) -> Result<()> {
        if !self.table_exists(parent) {
            return Err(SenkuError::NotFound(format!("parent table '{parent}'")));
        }
        let schema = self
            .table_mut(table)
            .ok_or_else(|| SenkuError::NotFound(format!("table '{table}'")))?;
        schema.parent = Some(key(parent));
        schema.table_type = table_type;
        self.touch();
        Ok(())
    }

    pub fn isa_children(&self, parent: &str) -> Vec<&TableSchema> {
        self.tables
            .values()
            .filter(|t| t.table_type == TableType::Child)
            .filter(|t| {
                t.parent
                    .as_deref()
                    .map(|p| p.eq_ignore_ascii_case(parent))
                    .unwrap_or(false)
            })
            .collect()
    }

    pub fn weak_entities(&self, owner: &str) -> Vec<&TableSchema> {
        self.tables
            .values()
            .filter(|t| t.table_type == TableType::Weak)
            .filter(|t| {
                t.parent
                    .as_deref()
                    .map(|p| p.eq_ignore_ascii_case(owner))
                    .unwrap_or(false)
            })
            .collect()
    }

    pub fn set_row_count(&mut self, table: &str, count: u64) {
        if let Some(p) = self.physical.get_mut(&key(table)) {
            p.row_count = count;
            self.dirty = true;
        }
    }

    pub fn row_count(&self, table: &str) -> u64 {
        self.physical
            .get(&key(table))
            .map(|p| p.row_count)
            .unwrap_or(0)
    }

    // ----------------------------------------------------------- constraints

    pub fn add_constraint(&mut self, mut def: ConstraintDef) -> Result<ConstraintDef> {
        let k = key(&def.table);
        def.table = k.clone();
        let schema = self
            .tables
            .get(&k)
            .ok_or_else(|| SenkuError::NotFound(format!("table '{}'", def.table)))?;
        if self
            .constraints
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(&def.name))
        {
            return Err(SenkuError::Constraint(format!(
                "constraint '{}' already exists",
                def.name
            )));
        }
        for col in &def.columns {
            if schema.column(col).is_none() {
                return Err(SenkuError::NotFound(format!(
                    "column '{col}' on table '{}'",
                    def.table
                )));
            }
        }
        match def.kind {
            ConstraintKind::PrimaryKey => {
                if self.constraints.iter().any(|c| {
                    c.table.eq_ignore_ascii_case(&k) && c.kind == ConstraintKind::PrimaryKey
                }) {
                    return Err(SenkuError::Constraint(format!(
                        "table '{}' already has a primary key",
                        def.table
                    )));
                }
                if let Some(s) = self.tables.get_mut(&k) {
                    for col in &def.columns {
                        if let Some(c) = s
                            .columns
                            .iter_mut()
                            .find(|c| c.name.eq_ignore_ascii_case(col))
                        {
                            c.nullable = false;
                        }
                    }
                }
            }
            ConstraintKind::ForeignKey => {
                let rtable = def.ref_table.clone().ok_or_else(|| {
                    SenkuError::Constraint("FOREIGN KEY requires REFERENCES".into())
                })?;
                let parent = self
                    .tables
                    .get(&key(&rtable))
                    .ok_or_else(|| SenkuError::NotFound(format!("referenced table '{rtable}'")))?;
                if def.ref_columns.is_empty() {
                    def.ref_columns = self.primary_key(&rtable).ok_or_else(|| {
                        SenkuError::Constraint(format!(
                            "referenced table '{rtable}' has no primary key"
                        ))
                    })?;
                } else {
                    for rc in &def.ref_columns {
                        if parent.column(rc).is_none() {
                            return Err(SenkuError::NotFound(format!(
                                "referenced column '{rc}' on '{rtable}'"
                            )));
                        }
                    }
                    let pk = self.primary_key(&rtable).unwrap_or_default();
                    let matches_pk = pk.len() == def.ref_columns.len()
                        && pk
                            .iter()
                            .zip(def.ref_columns.iter())
                            .all(|(a, b)| a.eq_ignore_ascii_case(b));
                    let matches_unique = self.constraints.iter().any(|c| {
                        c.table.eq_ignore_ascii_case(&rtable)
                            && c.kind == ConstraintKind::Unique
                            && c.columns.len() == def.ref_columns.len()
                            && c.columns
                                .iter()
                                .zip(def.ref_columns.iter())
                                .all(|(a, b)| a.eq_ignore_ascii_case(b))
                    });
                    if !matches_pk && !matches_unique {
                        return Err(SenkuError::Constraint(format!(
                            "FOREIGN KEY must reference a PRIMARY KEY or UNIQUE constraint on '{rtable}'"
                        )));
                    }
                }
                if def.columns.len() != def.ref_columns.len() {
                    return Err(SenkuError::Constraint(
                        "FOREIGN KEY column count does not match referenced columns".into(),
                    ));
                }
                def.ref_table = Some(key(&rtable));
            }
            ConstraintKind::Check => {
                if def.check_expr.as_deref().unwrap_or("").trim().is_empty() {
                    return Err(SenkuError::Constraint(
                        "CHECK constraint requires an expression".into(),
                    ));
                }
            }
            _ => {}
        }
        self.constraints.push(def.clone());
        self.touch();
        Ok(def)
    }

    pub fn drop_constraint(&mut self, name: &str) -> bool {
        let before = self.constraints.len();
        self.constraints
            .retain(|c| !c.name.eq_ignore_ascii_case(name));
        let changed = self.constraints.len() != before;
        if changed {
            self.touch();
        }
        changed
    }

    pub fn constraints_for(&self, table: &str) -> Vec<&ConstraintDef> {
        self.constraints
            .iter()
            .filter(|c| c.table.eq_ignore_ascii_case(table))
            .collect()
    }

    pub fn primary_key(&self, table: &str) -> Option<Vec<String>> {
        self.constraints
            .iter()
            .find(|c| c.table.eq_ignore_ascii_case(table) && c.kind == ConstraintKind::PrimaryKey)
            .map(|c| c.columns.clone())
    }

    pub fn foreign_keys_for(&self, table: &str) -> Vec<&ConstraintDef> {
        self.constraints
            .iter()
            .filter(|c| c.table.eq_ignore_ascii_case(table) && c.kind == ConstraintKind::ForeignKey)
            .collect()
    }

    /// Foreign keys that point at `table`.
    pub fn referencing(&self, table: &str) -> Vec<&ConstraintDef> {
        self.constraints
            .iter()
            .filter(|c| {
                c.kind == ConstraintKind::ForeignKey
                    && c.ref_table
                        .as_deref()
                        .map(|t| t.eq_ignore_ascii_case(table))
                        .unwrap_or(false)
            })
            .collect()
    }

    // ---------------------------------------------------------------- views

    pub fn create_view(
        &mut self,
        owner: &str,
        name: &str,
        sql: &str,
        columns: Vec<String>,
    ) -> Result<ViewDef> {
        let k = key(name);
        if self.tables.contains_key(&k) || self.views.contains_key(&k) {
            return Err(SenkuError::Constraint(format!(
                "relation '{name}' already exists"
            )));
        }
        let view = ViewDef {
            name: k.clone(),
            owner: key(owner),
            sql: sql.trim().trim_end_matches(';').to_string(),
            columns,
            created_at: now_string(),
        };
        self.views.insert(k, view.clone());
        self.touch();
        Ok(view)
    }

    pub fn drop_view(&mut self, name: &str) -> Option<ViewDef> {
        let v = self.views.shift_remove(&key(name))?;
        self.touch();
        Some(v)
    }

    pub fn view(&self, name: &str) -> Option<&ViewDef> {
        self.views.get(&key(name))
    }

    /// Views whose SQL mentions `table` (used by DDL safety checks).
    pub fn dependent_views(&self, table: &str) -> Vec<&ViewDef> {
        self.views
            .values()
            .filter(|v| sql_mentions(&v.sql, table))
            .collect()
    }

    // --------------------------------------------------------------- indexes

    pub fn register_index(&mut self, mut def: IndexDefinition) -> Result<IndexDefinition> {
        let k = key(&def.name);
        if self.indexes.contains_key(&k) {
            return Err(SenkuError::Constraint(format!(
                "index '{}' already exists",
                def.name
            )));
        }
        let table = self
            .tables
            .get(&key(&def.table))
            .ok_or_else(|| SenkuError::NotFound(format!("table '{}'", def.table)))?;
        for col in &def.columns {
            if table.column(col).is_none() {
                return Err(SenkuError::NotFound(format!(
                    "column '{col}' on table '{}'",
                    def.table
                )));
            }
        }
        def.name = k.clone();
        def.table = key(&def.table);
        self.next_index_id += 1;
        self.indexes.insert(k, def.clone());
        self.touch();
        Ok(def)
    }

    pub fn drop_index(&mut self, name: &str) -> Option<IndexDefinition> {
        let i = self.indexes.shift_remove(&key(name))?;
        self.touch();
        Some(i)
    }

    pub fn indexes_for(&self, table: &str) -> Vec<&IndexDefinition> {
        self.indexes
            .values()
            .filter(|i| i.table.eq_ignore_ascii_case(table))
            .collect()
    }

    // ------------------------------------------------------- system catalog

    /// Materialise all seven system catalog tables.
    pub fn system_tables(&self) -> Vec<SystemTable> {
        vec![
            self.sys_users(),
            self.sys_tables(),
            self.sys_columns(),
            self.sys_constraints(),
            self.sys_views(),
            self.sys_indexes(),
            self.sys_grants(),
        ]
    }

    pub fn system_table(&self, name: &str) -> Option<SystemTable> {
        let upper = name.to_ascii_uppercase();
        self.system_tables().into_iter().find(|t| t.name == upper)
    }

    fn sys_users(&self) -> SystemTable {
        SystemTable {
            name: "SYS_USERS".into(),
            columns: vec![
                "USER_ID".into(),
                "USERNAME".into(),
                "PASSWORD_HASH".into(),
                "SALT".into(),
                "IS_ADMIN".into(),
                "ROLE".into(),
                "CREATED_AT".into(),
            ],
            rows: self
                .users
                .values()
                .map(|u| {
                    vec![
                        Value::Int(u.id),
                        Value::Text(u.username.clone()),
                        Value::Text(u.password_hash.clone()),
                        Value::Text(u.salt.clone()),
                        Value::Bool(u.is_admin()),
                        Value::Text(u.role.clone()),
                        Value::Text(u.created_at.clone()),
                    ]
                })
                .collect(),
        }
    }

    fn sys_tables(&self) -> SystemTable {
        SystemTable {
            name: "SYS_TABLES".into(),
            columns: vec![
                "TABLE_NAME".into(),
                "OWNER".into(),
                "TABLE_TYPE".into(),
                "PARENT_TABLE".into(),
                "FIRST_PAGE".into(),
                "ROW_COUNT".into(),
                "CREATED_AT".into(),
            ],
            rows: self
                .tables
                .values()
                .map(|t| {
                    vec![
                        Value::Text(t.name.clone()),
                        Value::Text(t.owner.clone()),
                        Value::Text(t.table_type.label().into()),
                        t.parent.clone().map(Value::Text).unwrap_or(Value::Null),
                        Value::Int(t.first_page as i64),
                        Value::Int(self.row_count(&t.name) as i64),
                        Value::Text(t.created_at.clone()),
                    ]
                })
                .collect(),
        }
    }

    fn sys_columns(&self) -> SystemTable {
        let mut rows = Vec::new();
        for t in self.tables.values() {
            let pk = self.primary_key(&t.name).unwrap_or_default();
            for c in &t.columns {
                let is_pk = pk.iter().any(|p| p.eq_ignore_ascii_case(&c.name));
                rows.push(vec![
                    Value::Text(t.name.clone()),
                    Value::Int(c.ordinal as i64),
                    Value::Text(c.name.clone()),
                    Value::Text(c.data_type.to_string()),
                    Value::Bool(c.nullable),
                    c.default.clone().map(Value::Text).unwrap_or(Value::Null),
                    Value::Bool(is_pk),
                ]);
            }
        }
        SystemTable {
            name: "SYS_COLUMNS".into(),
            columns: vec![
                "TABLE_NAME".into(),
                "ORDINAL".into(),
                "COLUMN_NAME".into(),
                "DATA_TYPE".into(),
                "NULLABLE".into(),
                "DEFAULT_VALUE".into(),
                "IS_PRIMARY_KEY".into(),
            ],
            rows,
        }
    }

    fn sys_constraints(&self) -> SystemTable {
        SystemTable {
            name: "SYS_CONSTRAINTS".into(),
            columns: vec![
                "CONSTRAINT_NAME".into(),
                "TABLE_NAME".into(),
                "KIND".into(),
                "COLUMNS".into(),
                "REF_TABLE".into(),
                "REF_COLUMNS".into(),
                "ON_DELETE".into(),
                "ON_UPDATE".into(),
                "CHECK_EXPR".into(),
            ],
            rows: self
                .constraints
                .iter()
                .map(|c| {
                    vec![
                        Value::Text(c.name.clone()),
                        Value::Text(c.table.clone()),
                        Value::Text(c.kind.short().into()),
                        Value::Text(c.columns.join(",")),
                        c.ref_table.clone().map(Value::Text).unwrap_or(Value::Null),
                        if c.ref_columns.is_empty() {
                            Value::Null
                        } else {
                            Value::Text(c.ref_columns.join(","))
                        },
                        Value::Text(c.on_delete.label().into()),
                        Value::Text(c.on_update.label().into()),
                        c.check_expr.clone().map(Value::Text).unwrap_or(Value::Null),
                    ]
                })
                .collect(),
        }
    }

    fn sys_views(&self) -> SystemTable {
        SystemTable {
            name: "SYS_VIEWS".into(),
            columns: vec![
                "VIEW_NAME".into(),
                "OWNER".into(),
                "QUERY_SQL".into(),
                "COLUMNS".into(),
                "CREATED_AT".into(),
            ],
            rows: self
                .views
                .values()
                .map(|v| {
                    vec![
                        Value::Text(v.name.clone()),
                        Value::Text(v.owner.clone()),
                        Value::Text(v.sql.clone()),
                        Value::Text(v.columns.join(",")),
                        Value::Text(v.created_at.clone()),
                    ]
                })
                .collect(),
        }
    }

    fn sys_indexes(&self) -> SystemTable {
        SystemTable {
            name: "SYS_INDEXES".into(),
            columns: vec![
                "INDEX_NAME".into(),
                "TABLE_NAME".into(),
                "KIND".into(),
                "MODE".into(),
                "DENSITY".into(),
                "COLUMNS".into(),
                "IS_UNIQUE".into(),
                "BTREE_ORDER".into(),
            ],
            rows: self
                .indexes
                .values()
                .map(|i| {
                    vec![
                        Value::Text(i.name.clone()),
                        Value::Text(i.table.clone()),
                        Value::Text(i.kind.label().into()),
                        Value::Text(i.mode.label().into()),
                        Value::Text(i.density.label().into()),
                        Value::Text(i.columns.join(",")),
                        Value::Bool(i.unique),
                        Value::Int(i.btree_order as i64),
                    ]
                })
                .collect(),
        }
    }

    /// Rows for `SYS_GRANTS`: every privilege granted in the database.
    fn sys_grants(&self) -> SystemTable {
        SystemTable {
            name: "SYS_GRANTS".into(),
            columns: vec![
                "GRANTEE".into(),
                "OBJECT_NAME".into(),
                "PRIVILEGE".into(),
                "GRANT_OPTION".into(),
                "GRANTED_BY".into(),
            ],
            rows: self
                .grants
                .iter()
                .map(|g| {
                    vec![
                        Value::Text(g.grantee.clone()),
                        Value::Text(g.object.clone()),
                        Value::Text(g.privilege.label().into()),
                        Value::Bool(g.grant_option),
                        Value::Text(g.granted_by.clone()),
                    ]
                })
                .collect(),
        }
    }

    /// Rows for `DESCRIBE <table>`.
    pub fn describe_rows(&self, table: &str) -> Result<SystemTable> {
        if let Some(sys) = self.system_table(table) {
            let rows = sys
                .columns
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    vec![
                        Value::Int(i as i64 + 1),
                        Value::Text(c.clone()),
                        Value::Text("TEXT".into()),
                        Value::Bool(true),
                        Value::Null,
                        Value::Text("".into()),
                    ]
                })
                .collect();
            return Ok(SystemTable {
                name: table.to_ascii_uppercase(),
                columns: vec![
                    "ORDINAL".into(),
                    "COLUMN_NAME".into(),
                    "DATA_TYPE".into(),
                    "NULLABLE".into(),
                    "DEFAULT_VALUE".into(),
                    "KEY".into(),
                ],
                rows,
            });
        }
        let schema = self.require_table(table)?;
        let pk = self.primary_key(table).unwrap_or_default();
        let uniques: Vec<&ConstraintDef> = self
            .constraints
            .iter()
            .filter(|c| c.table.eq_ignore_ascii_case(table) && c.kind == ConstraintKind::Unique)
            .collect();
        let rows = schema
            .columns
            .iter()
            .map(|c| {
                let mut key_tag = String::new();
                if pk.iter().any(|p| p.eq_ignore_ascii_case(&c.name)) {
                    key_tag.push_str("PK");
                } else if uniques
                    .iter()
                    .any(|u| u.columns.iter().any(|x| x.eq_ignore_ascii_case(&c.name)))
                {
                    key_tag.push_str("UNIQUE");
                }
                for fk in self.foreign_keys_for(table) {
                    if fk.columns.iter().any(|x| x.eq_ignore_ascii_case(&c.name)) {
                        if !key_tag.is_empty() {
                            key_tag.push(',');
                        }
                        key_tag.push_str("FK");
                    }
                }
                vec![
                    Value::Int(c.ordinal as i64 + 1),
                    Value::Text(c.name.clone()),
                    Value::Text(c.data_type.to_string()),
                    Value::Bool(c.nullable),
                    c.default.clone().map(Value::Text).unwrap_or(Value::Null),
                    Value::Text(key_tag),
                ]
            })
            .collect();
        Ok(SystemTable {
            name: schema.name.clone(),
            columns: vec![
                "ORDINAL".into(),
                "COLUMN_NAME".into(),
                "DATA_TYPE".into(),
                "NULLABLE".into(),
                "DEFAULT_VALUE".into(),
                "KEY".into(),
            ],
            rows,
        })
    }

    /// Table list used by `SHOW TABLES`.
    pub fn show_tables(&self) -> Vec<&TableSchema> {
        self.tables.values().collect()
    }

    pub fn show_views(&self) -> Vec<&ViewDef> {
        self.views.values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_catalog() -> Catalog {
        Catalog::ephemeral()
    }

    fn add_people(c: &mut Catalog) {
        c.register_table(
            "admin",
            "people",
            vec![
                ColumnDef::new("id", DataType::Int, 0),
                ColumnDef::new("name", DataType::Varchar(Some(50)), 1),
            ],
            2,
        )
        .unwrap();
        c.add_constraint(ConstraintDef::new(
            "people",
            ConstraintKind::PrimaryKey,
            vec!["id".into()],
        ))
        .unwrap();
    }

    #[test]
    fn bootstraps_admin_and_rejects_bad_passwords() {
        let c = sample_catalog();
        let admin = c.authenticate("admin", "admin").unwrap();
        assert!(admin.is_admin());
        assert!(c.authenticate("admin", "nope").is_err());
        assert!(c.authenticate("ghost", "admin").is_err());
        assert_eq!(c.users.len(), 1);
    }

    #[test]
    fn users_grants_and_privilege_checks() {
        let mut c = sample_catalog();
        add_people(&mut c);
        c.create_user_as("admin", "alice", "pw123", false).unwrap();
        c.authenticate("alice", "pw123").unwrap();
        assert!(c
            .check_privilege("alice", "people", Privilege::Select)
            .is_err());

        c.grant_as("admin", "alice", "people", Privilege::Select)
            .unwrap();
        c.check_privilege("alice", "people", Privilege::Select)
            .unwrap();
        assert!(c
            .check_privilege("alice", "people", Privilege::Insert)
            .is_err());

        c.grant_as("admin", "alice", "people", Privilege::All)
            .unwrap();
        c.check_privilege("alice", "people", Privilege::Delete)
            .unwrap();

        assert!(c.create_user_as("alice", "bob", "pw123", false).is_err());
        assert!(c
            .grant_as("alice", "bob", "people", Privilege::Select)
            .is_err());

        c.revoke("alice", "people", Privilege::All);
        assert!(c
            .check_privilege("alice", "people", Privilege::Delete)
            .is_err());
        assert!(c.has_privilege("admin", "anything", Privilege::Drop));
    }

    #[test]
    fn tables_columns_constraints_and_isa_links() {
        let mut c = sample_catalog();
        add_people(&mut c);
        assert!(c.table_exists("PEOPLE"));
        assert!(c
            .register_table(
                "admin",
                "people",
                vec![ColumnDef::new("id", DataType::Int, 0)],
                3
            )
            .is_err());

        c.register_table(
            "admin",
            "employees",
            vec![
                ColumnDef::new("id", DataType::Int, 0),
                ColumnDef::new("salary", DataType::Float, 1),
            ],
            4,
        )
        .unwrap();
        c.add_constraint(ConstraintDef::new(
            "employees",
            ConstraintKind::PrimaryKey,
            vec!["id".into()],
        ))
        .unwrap();
        c.add_constraint(
            ConstraintDef::new("employees", ConstraintKind::ForeignKey, vec!["id".into()])
                .references("people", ["id"])
                .on_delete(ReferentialAction::Cascade),
        )
        .unwrap();
        c.set_table_parent("employees", "people", TableType::Child)
            .unwrap();
        assert_eq!(c.isa_children("people").len(), 1);
        assert_eq!(c.primary_key("people").unwrap(), vec!["id"]);
        assert_eq!(c.foreign_keys_for("employees").len(), 1);
        assert_eq!(c.referencing("people").len(), 1);

        c.add_column("people", ColumnDef::new("age", DataType::Int, 0))
            .unwrap();
        assert_eq!(c.table("people").unwrap().columns.len(), 3);
        c.modify_column("people", "age", Some(DataType::BigInt), Some(false))
            .unwrap();
        assert_eq!(
            c.table("people").unwrap().column("age").unwrap().data_type,
            DataType::BigInt
        );
        c.drop_column("people", "age").unwrap();
        assert_eq!(c.table("people").unwrap().columns.len(), 2);

        c.register_table(
            "admin",
            "accounts",
            vec![
                ColumnDef::new("id", DataType::Int, 0),
                ColumnDef::new("people_id", DataType::Int, 1),
            ],
            5,
        )
        .unwrap();
        c.set_table_parent("accounts", "people", TableType::Weak)
            .unwrap();
        assert_eq!(c.weak_entities("people").len(), 1);
    }

    #[test]
    fn constraints_validate_references() {
        let mut c = sample_catalog();
        add_people(&mut c);
        let bad = ConstraintDef::new("people", ConstraintKind::ForeignKey, vec!["id".into()])
            .references("ghost", ["id"]);
        assert!(c.add_constraint(bad).is_err());
        let bad_check = ConstraintDef::new("people", ConstraintKind::Check, vec!["id".into()]);
        assert!(c.add_constraint(bad_check).is_err());
    }

    #[test]
    fn views_survive_and_report_dependencies() {
        let mut c = sample_catalog();
        add_people(&mut c);
        c.create_view(
            "admin",
            "v_people",
            "SELECT * FROM people",
            vec!["id".into(), "name".into()],
        )
        .unwrap();
        assert_eq!(c.dependent_views("people").len(), 1);
        assert!(c
            .create_view("admin", "v_people", "SELECT 1", vec![])
            .is_err());
        assert!(c.drop_view("v_people").is_some());
        assert!(c.dependent_views("people").is_empty());
    }

    #[test]
    fn system_tables_are_materialized() {
        let mut c = sample_catalog();
        add_people(&mut c);
        c.register_index(IndexDefinition {
            name: "ix_people_name".into(),
            table: "people".into(),
            columns: vec!["name".into()],
            kind: crate::index::IndexKind::BTree,
            mode: crate::index::IndexMode::Secondary,
            density: crate::index::Density::Dense,
            unique: false,
            btree_order: 8,
            owner: "admin".into(),
        })
        .unwrap();
        c.create_view("admin", "v", "SELECT id FROM people", vec!["id".into()])
            .unwrap();
        c.set_row_count("people", 7);

        let tables = c.system_tables();
        assert_eq!(tables.len(), 7);
        let names: Vec<&str> = tables.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "SYS_USERS",
                "SYS_TABLES",
                "SYS_COLUMNS",
                "SYS_CONSTRAINTS",
                "SYS_VIEWS",
                "SYS_INDEXES",
                "SYS_GRANTS"
            ]
        );
        let sys_tables = c.system_table("sys_tables").unwrap();
        assert_eq!(sys_tables.rows.len(), 1);
        assert_eq!(sys_tables.rows[0][5], Value::Int(7));
        let sys_cols = c.system_table("SYS_COLUMNS").unwrap();
        assert_eq!(sys_cols.rows.len(), 2);
        assert_eq!(sys_cols.rows[0][6], Value::Bool(true));
        let sys_idx = c.system_table("SYS_INDEXES").unwrap();
        assert_eq!(sys_idx.rows[0][2], Value::Text("btree".into()));
        let described = c.describe_rows("people").unwrap();
        assert_eq!(described.rows.len(), 2);
        assert_eq!(described.rows[0][5], Value::Text("PK".into()));
    }

    #[test]
    fn persists_and_reloads() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("catalog.json");
        {
            let mut c = Catalog::open(&path).unwrap();
            c.authenticate("admin", "admin").unwrap();
            add_people(&mut c);
            c.create_user("alice", "pw123", false, "USER").unwrap();
            c.create_view("admin", "v", "SELECT * FROM people", vec![])
                .unwrap();
            c.save().unwrap();
        }
        let c = Catalog::open(&path).unwrap();
        assert!(c.table_exists("people"));
        assert!(c.view("v").is_some());
        c.authenticate("alice", "pw123").unwrap();
        assert_eq!(c.primary_key("people").unwrap(), vec!["id"]);
    }

    #[test]
    fn duplicate_constraint_and_index_names_reject() {
        let mut c = sample_catalog();
        add_people(&mut c);
        let dup = ConstraintDef::new("people", ConstraintKind::Unique, vec!["name".into()])
            .named("people_pk_id");
        assert!(c.add_constraint(dup).is_err());
        let idx = IndexDefinition {
            name: "ix".into(),
            table: "people".into(),
            columns: vec!["name".into()],
            kind: crate::index::IndexKind::Hash,
            mode: crate::index::IndexMode::Secondary,
            density: crate::index::Density::Dense,
            unique: false,
            btree_order: 8,
            owner: "admin".into(),
        };
        c.register_index(idx.clone()).unwrap();
        assert!(c.register_index(idx).is_err());
    }
}
