//! In-process SenkuDB session used by every workspace view.

use crate::LaunchOptions;
use anyhow::{Context, Result};
use senkudb_core::catalog::Privilege;
use senkudb_core::executor::{Database, QueryResult};
use senkudb_core::storage::manager::StorageStats;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Instant;

/// One background statement batch and the tab that requested it.
pub struct PendingQuery {
    rx: Receiver<WorkerReply>,
    pub tab: usize,
    started: Instant,
}

struct WorkerReply {
    results: std::result::Result<Vec<QueryResult>, String>,
    elapsed_us: u128,
}

/// SQL used only when a brand-new, empty database is opened.
const DEMO_SCHEMA: &[&str] = &[
    "CREATE TABLE departments (dept_id INT PRIMARY KEY, dept_name VARCHAR(60) NOT NULL, budget NUMBER CHECK (budget >= 0))",
    "CREATE TABLE students (student_id INT PRIMARY KEY, full_name VARCHAR(60) NOT NULL, email VARCHAR(80) UNIQUE, dept_id INT REFERENCES departments(dept_id) ON DELETE SET NULL, admitted DATE)",
    "CREATE TABLE courses (course_id INT PRIMARY KEY, title VARCHAR(80) NOT NULL, credits INT CHECK (credits >= 1 AND credits <= 6))",
    "CREATE TABLE enrollments (student_id INT REFERENCES students(student_id) ON DELETE CASCADE, course_id INT REFERENCES courses(course_id) ON DELETE CASCADE, grade NUMBER CHECK (grade >= 0 AND grade <= 10), PRIMARY KEY (student_id, course_id))",
    "INSERT INTO departments VALUES (1, 'Computer Science', 820000), (2, 'Mathematics', 410000), (3, 'Design', 300000)",
    "INSERT INTO students VALUES (1, 'Ada Lovelace', 'ada@senku.edu', 1, '2024-08-01'), (2, 'Alan Turing', 'alan@senku.edu', 1, '2024-08-02'), (3, 'Grace Hopper', 'grace@senku.edu', 2, '2023-08-15'), (4, 'Linus Torvalds', 'linus@senku.edu', 3, '2025-01-10')",
    "INSERT INTO courses VALUES (101, 'Databases', 4), (102, 'Operating Systems', 4), (103, 'Discrete Mathematics', 3), (104, 'Human Computer Interaction', 3)",
    "INSERT INTO enrollments VALUES (1, 101, 9.4), (1, 103, 8.8), (2, 101, 9.0), (2, 102, 8.5), (3, 103, 9.7), (4, 102, 7.9), (4, 104, 8.2)",
    "CREATE VIEW v_student_results AS SELECT s.full_name AS student, c.title AS course, e.grade FROM enrollments e JOIN students s ON e.student_id = s.student_id JOIN courses c ON e.course_id = c.course_id",
    "CREATE INDEX idx_students_dept ON students (dept_id)",
];

pub struct Session {
    pub db: Database,
    pub path: PathBuf,
    pub ephemeral: bool,
    /// Credential of the signed-in user, used to restore the session after a
    /// privileged task runs as another user.
    password: String,
    pending: Option<PendingQuery>,
}

impl Session {
    /// Open the requested database, falling back to an ephemeral one on error.
    /// Returns the session and an optional non-fatal start-up warning.
    pub fn bootstrap(options: &LaunchOptions) -> (Session, Option<String>) {
        let mut warning: Option<String> = None;
        let mut ephemeral = options.ephemeral;
        let db = if options.ephemeral {
            Database::ephemeral()
        } else {
            match Database::open(&options.db_path) {
                Ok(db) => db,
                Err(err) => {
                    warning = Some(format!(
                        "could not open {} ({err}); using an ephemeral database",
                        options.db_path.display()
                    ));
                    ephemeral = true;
                    Database::ephemeral()
                }
            }
        };
        let mut session = Session {
            db,
            path: options.db_path.clone(),
            ephemeral,
            password: "admin".to_string(),
            pending: None,
        };

        if session.db.catalog.tables.is_empty() {
            if let Err(err) = session.seed_demo() {
                push_warning(&mut warning, format!("demo schema not loaded: {err:#}"));
            }
        }
        if let Err(err) = session.ensure_demo_users() {
            push_warning(&mut warning, format!("demo users not configured: {err:#}"));
        }
        (session, warning)
    }

    fn seed_demo(&mut self) -> Result<()> {
        for sql in DEMO_SCHEMA {
            self.db
                .execute(sql)
                .with_context(|| format!("running {sql}"))?;
        }
        Ok(())
    }

    /// Create the standard user used by the DBA / read-only privilege demo.
    fn ensure_demo_users(&mut self) -> Result<()> {
        if self.db.catalog.user("alice").is_none() {
            self.db
                .catalog
                .create_user_as("admin", "alice", "alice", false)?;
        }
        for object in [
            "departments",
            "students",
            "courses",
            "enrollments",
            "v_student_results",
        ] {
            if self.db.catalog.relation_exists(object)
                && !self
                    .db
                    .catalog
                    .has_privilege("alice", object, Privilege::Select)
            {
                self.db
                    .catalog
                    .grant_as("admin", "alice", object, Privilege::Select)?;
            }
        }
        self.db.catalog.save_if_dirty()?;
        Ok(())
    }

    pub fn label(&self) -> String {
        if self.ephemeral {
            "ephemeral".to_string()
        } else {
            self.path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| self.path.display().to_string())
        }
    }

    pub fn user_name(&self) -> String {
        self.db.user().to_string()
    }

    pub fn is_admin(&self) -> bool {
        self.db
            .catalog
            .user(self.db.user())
            .map(|u| u.is_admin())
            .unwrap_or(false)
    }

    pub fn role(&self) -> String {
        self.db
            .catalog
            .user(self.db.user())
            .map(|u| {
                if u.is_admin() {
                    "DBA".to_string()
                } else {
                    u.role.clone()
                }
            })
            .unwrap_or_else(|| "USER".to_string())
    }

    pub fn sign_in(&mut self, username: &str, password: &str) -> Result<()> {
        self.db.login(username, password)?;
        self.password = password.to_string();
        Ok(())
    }

    /// Execute SQL as another user and restore the previous session afterwards.
    pub fn execute_as(
        &mut self,
        username: &str,
        password: &str,
        sql: &str,
    ) -> Result<Vec<QueryResult>> {
        let previous_user = self.user_name();
        let previous_password = self.password.clone();
        self.db.login(username, password)?;
        let result = self.db.execute(sql);
        if let Err(err) = self.db.login(&previous_user, &previous_password) {
            self.password = previous_password;
            return Err(err.into());
        }
        Ok(result?)
    }

    pub fn stats(&self) -> StorageStats {
        self.db.storage.stats()
    }

    /// Execute SQL or relational algebra and flatten the results for the UI.
    pub fn execute(&mut self, sql: &str) -> Result<Vec<QueryResult>> {
        Ok(self.db.execute(sql)?)
    }

    /// True while a background statement batch is running.
    pub fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Time already spent in the running background batch.
    pub fn pending_elapsed(&self) -> Option<std::time::Duration> {
        self.pending
            .as_ref()
            .map(|pending| pending.started.elapsed())
    }

    /// Run SQL on a worker thread against the same database file. The UI keeps
    /// rendering from the last snapshot until [`Session::poll_query`] reloads
    /// the catalog and page cache.
    pub fn start_query(&mut self, sql: String, tab: usize) -> Result<()> {
        if self.pending.is_some() {
            anyhow::bail!("a query is already running");
        }
        let path = self.db.path().to_path_buf();
        let user = self.db.user().to_string();
        let password = self.password.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let reply = (|| -> std::result::Result<Vec<QueryResult>, String> {
                let mut db = Database::open(&path).map_err(|err| err.to_string())?;
                db.login(&user, &password).map_err(|err| err.to_string())?;
                db.execute(&sql).map_err(|err| err.to_string())
            })();
            let _ = tx.send(WorkerReply {
                results: reply,
                elapsed_us: 0,
            });
        });
        self.pending = Some(PendingQuery {
            rx,
            tab,
            started: Instant::now(),
        });
        Ok(())
    }

    /// Collect a finished background batch (if any) and reload the session.
    pub fn poll_query(&mut self) -> Option<QueryOutcome> {
        let pending = self.pending.as_ref()?;
        let reply = match pending.rx.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => WorkerReply {
                results: Err("the query worker stopped unexpectedly".into()),
                elapsed_us: 0,
            },
        };
        let tab = pending.tab;
        let elapsed_us = if reply.elapsed_us == 0 {
            pending.started.elapsed().as_micros()
        } else {
            reply.elapsed_us
        };
        self.pending = None;
        if let Err(err) = self.db.refresh() {
            return Some(QueryOutcome {
                tab,
                results: Err(err.into()),
                elapsed_us,
            });
        }
        Some(QueryOutcome {
            tab,
            results: reply.results.map_err(anyhow::Error::msg),
            elapsed_us,
        })
    }
}

/// Completed background work, tagged with the requesting editor tab.
pub struct QueryOutcome {
    pub tab: usize,
    pub results: Result<Vec<QueryResult>>,
    pub elapsed_us: u128,
}

fn push_warning(slot: &mut Option<String>, message: String) {
    match slot {
        Some(existing) => {
            existing.push_str(" | ");
            existing.push_str(&message);
        }
        None => *slot = Some(message),
    }
}
