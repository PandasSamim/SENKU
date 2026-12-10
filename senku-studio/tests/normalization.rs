//! Headless checks for the normalization / FD analyzer.

use senku_studio::views::normalization::{
    analyze, classify_violations, closure_of, decomposition_sql, parse_attributes, parse_fd,
};
use senkudb_core::theory::{self, AttrSet};

#[test]
fn parses_attributes_and_dependencies() {
    let attributes = parse_attributes("course_id, semester ; instructor_id, room");
    assert_eq!(attributes.len(), 4);
    assert!(attributes.contains("COURSE_ID"));

    let fd = parse_fd("course_id, semester", "room, hours");
    assert_eq!(fd.lhs.len(), 2);
    assert_eq!(fd.rhs.len(), 2);
    assert_eq!(fd.to_string(), "{COURSE_ID, SEMESTER} -> {HOURS, ROOM}");
}

#[test]
fn computes_closures_and_candidate_keys() {
    // {student_id, course_id} -> grade, {student_id} -> instructor_id,
    // {instructor_id} -> hours.
    let fds = vec![
        parse_fd("student_id, course_id", "grade"),
        parse_fd("student_id", "instructor_id"),
        parse_fd("instructor_id", "hours"),
    ];
    let seed = parse_attributes("student_id");
    let closure = closure_of(&seed, &fds);
    assert!(closure.contains("STUDENT_ID"));
    assert!(closure.contains("INSTRUCTOR_ID"));
    assert!(closure.contains("HOURS"));
    assert!(!closure.contains("GRADE"));

    let attributes = parse_attributes("student_id, course_id, grade, instructor_id, hours");
    let keys = theory::candidate_keys(&attributes, &fds);
    assert!(!keys.is_empty());
    assert!(keys[0].contains("STUDENT_ID"));
    assert!(keys[0].contains("COURSE_ID"));
}

#[test]
fn detects_normal_form_and_violations() {
    let attributes = parse_attributes("student_id, course_id, grade, instructor_id, hours");
    let fds = vec![
        parse_fd("student_id, course_id", "grade"),
        parse_fd("student_id", "instructor_id"),
        parse_fd("instructor_id", "hours"),
    ];
    let analysis = analyze("ENROLLMENT", &attributes, &fds).unwrap();
    // {student_id} -> instructor_id is a partial dependency, so 2NF is broken.
    assert!(analysis.normal_form < senkudb_core::theory::NormalForm::Second);
    assert!(!analysis.violations.is_empty());
    assert!(analysis
        .violations
        .iter()
        .any(|v| v.level == senkudb_core::theory::NormalForm::Second));
    assert!(!analysis.decomposition_3nf.is_empty());
    assert!(!analysis.decomposition_bcnf.is_empty());
    assert!(analysis.lossless_3nf);
}

#[test]
fn detects_second_normal_form_violation() {
    // {a} -> {b} with key {a, c}: b depends on part of the key only.
    let attributes = parse_attributes("a, b, c");
    let fds = vec![parse_fd("a", "b"), parse_fd("a, c", "a, b")];
    let cover = theory::canonical_cover(&fds);
    let keys = theory::candidate_keys(&attributes, &fds);
    let primes: AttrSet = keys.iter().flat_map(|k| k.iter().cloned()).collect();
    let violations = classify_violations(&attributes, &fds, &cover, &keys, &primes);
    assert!(violations
        .iter()
        .any(|v| v.level == senkudb_core::theory::NormalForm::Second));
}

#[test]
fn renders_decomposition_sql() {
    let attributes = parse_attributes("student_id, course_id, grade, instructor_id, hours");
    let fds = vec![
        parse_fd("student_id, course_id", "grade"),
        parse_fd("student_id", "instructor_id"),
    ];
    let schemas = theory::decompose_3nf("ENROLLMENT", &attributes, &fds);
    let keys = theory::candidate_keys(&attributes, &fds);
    let sql = decomposition_sql(&schemas, &keys, &std::collections::BTreeMap::new());
    assert!(sql.contains("CREATE TABLE"));
    assert!(sql.contains("PRIMARY KEY"));
}

#[test]
fn rejects_unknown_attributes() {
    let attributes = parse_attributes("a, b");
    let fds = vec![parse_fd("a", "zzz")];
    assert!(analyze("T", &attributes, &fds).is_err());
    assert!(analyze("T", &AttrSet::new(), &fds).is_err());
}
