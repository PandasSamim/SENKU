//! Headless checks for the ER designer: DDL generation and execution.

use senku_studio::session::Session;
use senku_studio::views::er::{generate_ddl, multivalued_tables, ErState};
use senku_studio::LaunchOptions;

fn bootstrap(dir: &std::path::Path) -> Session {
    let (session, warning) = Session::bootstrap(&LaunchOptions {
        db_path: dir.join("studio.db"),
        ephemeral: false,
    });
    assert!(warning.is_none(), "{:?}", warning);
    session
}

#[test]
fn generates_ddl_for_the_default_diagram() {
    let state = ErState::default();
    let sql = generate_ddl(&state);
    assert!(sql.contains("CREATE TABLE department"));
    assert!(sql.contains("CREATE TABLE employee"));
    assert!(sql.contains("CREATE TABLE dependent"));
    assert!(sql.contains("INHERITS (vehicle)"));
    assert!(sql.contains("FOREIGN KEY (emp_id_fk) REFERENCES employee(emp_id)"));
    assert!(sql.contains("ON DELETE CASCADE"));
    // Derived attributes are computed, not stored.
    assert!(sql.contains("derived attribute DEPARTMENT.budget"));
    // Multivalued attributes become their own relation.
    assert!(sql.contains("CREATE TABLE employee_phone"));
    assert!(multivalued_tables(&state).contains_key("employee_phone"));
}

#[test]
fn generated_ddl_executes_on_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = bootstrap(dir.path());
    let sql = generate_ddl(&ErState::default());
    session.execute(&sql).expect("generated DDL must execute");

    let tables = session.db.catalog.show_tables();
    let names: Vec<String> = tables.iter().map(|t| t.name.clone()).collect();
    assert!(names.contains(&"department".to_string()));
    assert!(names.contains(&"employee".to_string()));
    assert!(names.contains(&"dependent".to_string()));
    assert!(names.contains(&"car".to_string()));
    assert!(names.contains(&"employee_phone".to_string()));

    // The ISA child inherits the parent columns and primary key.
    let car = session.db.catalog.table("car").expect("car table");
    assert!(car.columns.iter().any(|c| c.name == "vehicle_id"));
    assert!(car.columns.iter().any(|c| c.name == "doors"));
    assert!(session.db.catalog.primary_key("car").is_some());

    // The weak entity references its owner.
    let fks = session.db.catalog.foreign_keys_for("dependent");
    assert!(!fks.is_empty());
}

#[test]
fn weak_entity_cascades_from_its_owner() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = bootstrap(dir.path());
    session.execute(&generate_ddl(&ErState::default())).unwrap();
    session
        .execute("INSERT INTO employee (emp_id, name, salary) VALUES (1, 'ada', 100)")
        .unwrap();
    session
        .execute("INSERT INTO dependent (emp_id_fk, dep_name, relation) VALUES (1, 'bob', 'son')")
        .unwrap();
    session
        .execute("DELETE FROM employee WHERE emp_id = 1")
        .unwrap();
    let results = session.execute("SELECT COUNT(*) FROM dependent").unwrap();
    match &results[0] {
        senkudb_core::executor::QueryResult::Rows { rows, .. } => {
            assert_eq!(rows[0][0].to_string(), "0");
        }
        other => panic!("unexpected result {other:?}"),
    }
}
