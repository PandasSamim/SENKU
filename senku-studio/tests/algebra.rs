//! Headless checks for the relational algebra / calculus playground.

use senku_studio::session::Session;
use senku_studio::views::algebra::{to_ra_text, to_sql, translate_calculus, Operand, RaOp, RaStep};
use senku_studio::LaunchOptions;

fn bootstrap(dir: &std::path::Path) -> Session {
    let (session, warning) = Session::bootstrap(&LaunchOptions {
        db_path: dir.join("studio.db"),
        ephemeral: false,
    });
    assert!(warning.is_none(), "{:?}", warning);
    session
}

fn step(op: RaOp, left: Operand, right: Operand, predicate: &str, columns: &str) -> RaStep {
    RaStep {
        op,
        left,
        right,
        predicate: predicate.to_string(),
        columns: columns.to_string(),
    }
}

#[test]
fn renders_symbolic_and_sql_forms() {
    let steps = vec![
        step(
            RaOp::Selection,
            Operand::Relation("students".into()),
            Operand::Relation(String::new()),
            "student_id > 1",
            "",
        ),
        step(
            RaOp::Projection,
            Operand::Previous,
            Operand::Relation(String::new()),
            "",
            "full_name",
        ),
    ];
    let ra = to_ra_text(&steps);
    assert!(ra.starts_with("PROJECT[full_name]"));
    assert!(ra.contains("SELECT[student_id > 1](students)"));

    let sql = to_sql(&steps);
    assert!(sql.contains("WHERE student_id > 1"));
    assert!(sql.contains("SELECT full_name FROM"));
}

#[test]
fn translates_calculus_expressions() {
    let (sql, note) = translate_calculus("{ t | t ∈ students ∧ t.student_id > 1 }").unwrap();
    assert!(sql.contains("FROM students"));
    assert!(sql.contains("student_id > 1"));
    assert!(note.contains("domain calculus"));

    let (sql, note) = translate_calculus(
        "{ <x, y> | x ∈ students ∧ y ∈ enrollments ∧ x.student_id = y.student_id }",
    )
    .unwrap();
    assert!(sql.contains("JOIN enrollments"));
    assert!(sql.contains("x.student_id = y.student_id"));
    assert!(note.contains("tuple calculus"));

    assert!(translate_calculus("students").is_err());
    assert!(translate_calculus("{ t | t ∈ students").is_err());
}

#[test]
fn pipeline_executes_step_by_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = bootstrap(dir.path());
    let sql = to_sql(&[
        step(
            RaOp::Selection,
            Operand::Relation("students".into()),
            Operand::Relation(String::new()),
            "dept_id = 1",
            "",
        ),
        step(
            RaOp::Projection,
            Operand::Previous,
            Operand::Relation(String::new()),
            "",
            "full_name",
        ),
    ]);
    let results = session.execute(&sql).expect("pipeline SQL must run");
    match &results[0] {
        senkudb_core::executor::QueryResult::Rows { columns, rows, .. } => {
            assert_eq!(columns, &vec!["full_name".to_string()]);
            assert_eq!(rows.len(), 2);
        }
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn symbolic_ra_executes_on_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = bootstrap(dir.path());
    let results = session
        .execute("SELECT[dept_id = 1](students)")
        .expect("relational algebra must run");
    match &results[0] {
        senkudb_core::executor::QueryResult::Rows { rows, .. } => {
            assert_eq!(rows.len(), 2);
        }
        other => panic!("unexpected result {other:?}"),
    }
}
