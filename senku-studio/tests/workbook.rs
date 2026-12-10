//! Verification of the 14-lab practical workbook: every SQL task must run
//! against a live session and the published Markdown must match the catalog.

use senku_studio::session::Session;
use senku_studio::workbook::{self, TaskKind};
use senku_studio::LaunchOptions;
use std::path::PathBuf;

fn options(path: PathBuf) -> LaunchOptions {
    LaunchOptions {
        db_path: path,
        ephemeral: false,
    }
}

fn session(dir: &tempfile::TempDir) -> Session {
    let (session, warning) = Session::bootstrap(&options(dir.path().join("workbook.db")));
    assert!(warning.is_none(), "{:?}", warning);
    session
}

#[test]
fn workbook_has_fourteen_numbered_labs() {
    let labs = workbook::labs();
    assert_eq!(labs.len(), 14);
    for (index, lab) in labs.iter().enumerate() {
        assert_eq!(
            lab.number as usize,
            index + 1,
            "lab numbering must be dense"
        );
        assert!(!lab.title.is_empty());
        assert!(!lab.slug.is_empty());
        assert!(!lab.objectives.is_empty());
        assert!(lab.tasks.len() >= 5, "lab {} is too short", lab.number);
        assert_eq!(workbook::lab(lab.number).unwrap().slug, lab.slug);
        assert_eq!(workbook::lab_by_slug(lab.slug).unwrap().number, lab.number);
    }
}

#[test]
fn every_lab_file_is_published() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("labs");
    for lab in workbook::labs() {
        let path = root.join(lab.file_name());
        assert!(path.exists(), "{} is missing", path.display());
        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            content,
            workbook::markdown(lab),
            "{} is stale",
            path.display()
        );
    }
    let index = std::fs::read_to_string(root.join("README.md")).unwrap();
    assert_eq!(index, workbook::index_markdown());
    for lab in workbook::labs() {
        assert!(
            index.contains(&lab.file_name()),
            "index misses {}",
            lab.file_name()
        );
    }
}

#[test]
fn every_sql_task_runs_against_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(&dir);
    for lab in workbook::labs() {
        for (index, task) in lab.tasks.iter().enumerate() {
            if task.kind != TaskKind::Sql {
                continue;
            }
            let outcome = match task.run_as {
                Some(user) => session.execute_as(user, user, task.sql),
                None => session.execute(task.sql),
            };
            match (&outcome, task.expect_error) {
                (Ok(_), false) => {}
                (Ok(_), true) => panic!(
                    "lab {} task {} was expected to fail but succeeded",
                    lab.number,
                    index + 1
                ),
                (Err(_), true) => {}
                (Err(err), false) => panic!(
                    "lab {} task {} failed: {err}\nSQL:\n{}",
                    lab.number,
                    index + 1,
                    task.sql
                ),
            }
        }
    }
}

#[test]
fn workbook_demo_accounts_are_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(&dir);
    session.sign_in("alice", "alice").unwrap();
    assert!(session.execute("SELECT * FROM students").is_ok());
    assert!(session
        .execute("INSERT INTO students VALUES (9,'x','x@x',1,'2026-01-01')")
        .is_err());
    assert!(session.execute("DROP TABLE departments").is_err());
    session.sign_in("admin", "admin").unwrap();
    assert!(session.execute("SELECT * FROM students").is_ok());
}

#[test]
fn markdown_mentions_every_objective_and_task() {
    for lab in workbook::labs() {
        let page = workbook::markdown(lab);
        for objective in lab.objectives {
            assert!(
                page.contains(objective),
                "objective missing in lab {}",
                lab.number
            );
        }
        for task in lab.tasks {
            assert!(
                page.contains(task.title),
                "task title missing in lab {}",
                lab.number
            );
            if task.kind == TaskKind::Sql {
                assert!(page.contains(task.sql), "sql missing in lab {}", lab.number);
            }
        }
    }
}

#[test]
fn workbook_sample_sheet_matches_the_import_task() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("labs")
        .join("data")
        .join("lab_students.csv");
    assert!(path.exists(), "{} is missing", path.display());
    let sheets = senku_studio::views::editor::read_spreadsheet(&path).unwrap();
    assert_eq!(sheets.len(), 1);
    let (columns, rows) = &sheets[0];
    assert_eq!(
        columns,
        &vec![
            "student_id".to_string(),
            "full_name".to_string(),
            "email".to_string(),
            "dept_id".to_string()
        ]
    );
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[4][2], "");
}
