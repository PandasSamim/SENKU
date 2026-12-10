//! Headless checks for the SenkuStudio session layer.

use senku_studio::session::Session;
use senku_studio::LaunchOptions;
use std::path::PathBuf;

fn options(path: PathBuf) -> LaunchOptions {
    LaunchOptions {
        db_path: path,
        ephemeral: false,
    }
}

#[test]
fn bootstraps_demo_schema_and_users() {
    let dir = tempfile::tempdir().unwrap();
    let (session, warning) = Session::bootstrap(&options(dir.path().join("studio.db")));
    assert!(warning.is_none(), "{:?}", warning);
    assert!(session.db.catalog.tables.len() >= 4);
    assert!(session.db.catalog.views.contains_key("v_student_results"));
    assert!(session.db.catalog.indexes.contains_key("idx_students_dept"));
    assert!(session.db.catalog.user("alice").is_some());
    assert!(session.db.catalog.user("admin").is_some());
    assert!(session.is_admin());
    assert_eq!(session.role(), "DBA");
}

#[test]
fn standard_user_has_read_only_privileges() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, _) = Session::bootstrap(&options(dir.path().join("studio.db")));
    session.sign_in("alice", "alice").unwrap();
    assert!(!session.is_admin());
    assert_eq!(session.role(), "USER");

    let select = session.execute("SELECT * FROM students").unwrap();
    assert_eq!(select.len(), 1);
    let denied = session.execute("INSERT INTO students VALUES (9,'x','x@x',1,'2024-01-01')");
    assert!(denied.is_err(), "standard user must not insert");

    let ddl = session.execute("DROP TABLE departments");
    assert!(ddl.is_err(), "standard user must not drop existing tables");
    let alter = session.execute("ALTER TABLE departments ADD COLUMN extra INT");
    assert!(
        alter.is_err(),
        "standard user must not alter existing tables"
    );
}

#[test]
fn persisted_database_reopens_with_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("studio.db");
    {
        let (mut session, _) = Session::bootstrap(&options(path.clone()));
        session
            .execute("INSERT INTO departments VALUES (9, 'Robotics', 1000)")
            .unwrap();
    }
    let (session, warning) = Session::bootstrap(&options(path));
    assert!(warning.is_none(), "{:?}", warning);
    assert!(session.db.catalog.table("departments").is_some());
}
