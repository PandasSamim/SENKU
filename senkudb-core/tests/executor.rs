//! End-to-end executor tests: DDL, DML, constraints, views, relational
//! algebra and the relational-theory helpers.

use senkudb_core::executor::{Database, QueryResult};
use senkudb_core::value::Value;

fn db() -> Database {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE t (id INT PRIMARY KEY, name VARCHAR(20) NOT NULL)")
        .unwrap();
    db
}

fn rows(result: &QueryResult) -> Vec<Vec<Value>> {
    result.rows().expect("expected rows").1.to_vec()
}

fn labels(result: &QueryResult) -> Vec<String> {
    result.rows().expect("expected rows").0.to_vec()
}

#[test]
fn creates_and_reads_tables() {
    let mut db = db();
    db.execute("INSERT INTO t VALUES (1, 'ada'), (2, 'grace')")
        .unwrap();
    let out = db.execute("SELECT * FROM t ORDER BY id").unwrap();
    assert_eq!(labels(&out[0]), vec!["id", "name"]);
    assert_eq!(
        rows(&out[0]),
        vec![
            vec![Value::Int(1), Value::Text("ada".into())],
            vec![Value::Int(2), Value::Text("grace".into())],
        ]
    );
}

#[test]
fn enforces_constraints() {
    let mut db = db();
    db.execute("INSERT INTO t VALUES (1, 'ada')").unwrap();
    assert!(db.execute("INSERT INTO t VALUES (1, 'dup')").is_err());
    assert!(db.execute("INSERT INTO t VALUES (2, NULL)").is_err());
    assert!(db.execute("INSERT INTO t VALUES (2, 'ok')").is_ok());
}

#[test]
fn check_and_foreign_keys() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE dept (id INT PRIMARY KEY, budget NUMBER CHECK (budget >= 0))")
        .unwrap();
    db.execute(
        "CREATE TABLE emp (id INT PRIMARY KEY, dept_id INT REFERENCES dept(id) ON DELETE CASCADE, salary INT)",
    )
    .unwrap();
    db.execute("INSERT INTO dept VALUES (1, 10)").unwrap();
    db.execute("INSERT INTO emp VALUES (1, 1, 5)").unwrap();
    assert!(db.execute("INSERT INTO emp VALUES (2, 99, 5)").is_err());
    assert!(db.execute("INSERT INTO dept VALUES (2, -5)").is_err());
    db.execute("DELETE FROM dept WHERE id = 1").unwrap();
    let out = db.execute("SELECT COUNT(*) FROM emp").unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Int(0)]]);
}

#[test]
fn joins_groups_and_subqueries() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE d (id INT PRIMARY KEY, name VARCHAR(10))")
        .unwrap();
    db.execute("CREATE TABLE e (id INT PRIMARY KEY, d_id INT, pay INT)")
        .unwrap();
    db.execute("INSERT INTO d VALUES (1,'a'),(2,'b')").unwrap();
    db.execute("INSERT INTO e VALUES (1,1,10),(2,1,20),(3,2,30)")
        .unwrap();

    let join = db
        .execute("SELECT d.name, e.pay FROM d JOIN e ON d.id = e.d_id ORDER BY e.pay")
        .unwrap();
    assert_eq!(
        rows(&join[0]),
        vec![
            vec![Value::Text("a".into()), Value::Int(10)],
            vec![Value::Text("a".into()), Value::Int(20)],
            vec![Value::Text("b".into()), Value::Int(30)],
        ]
    );

    let grouped = db
        .execute("SELECT d_id, SUM(pay) AS total FROM e GROUP BY d_id HAVING SUM(pay) > 10 ORDER BY d_id")
        .unwrap();
    assert_eq!(
        rows(&grouped[0]),
        vec![
            vec![Value::Int(1), Value::Int(30)],
            vec![Value::Int(2), Value::Int(30)],
        ]
    );

    let sub = db
        .execute("SELECT name FROM d WHERE id IN (SELECT d_id FROM e WHERE pay > 15)")
        .unwrap();
    assert_eq!(
        rows(&sub[0]),
        vec![vec![Value::Text("a".into())], vec![Value::Text("b".into())]]
    );
}

#[test]
fn updates_deletes_and_views() {
    let mut db = db();
    db.execute("INSERT INTO t VALUES (1,'a'),(2,'b')").unwrap();
    db.execute("UPDATE t SET name = 'z' WHERE id = 2").unwrap();
    db.execute("CREATE VIEW v AS SELECT id, name FROM t WHERE id > 0")
        .unwrap();
    let out = db.execute("SELECT * FROM v ORDER BY id").unwrap();
    assert_eq!(
        rows(&out[0])[1],
        vec![Value::Int(2), Value::Text("z".into())]
    );
    db.execute("DELETE FROM t WHERE id = 1").unwrap();
    let out = db.execute("SELECT COUNT(*) FROM t").unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Int(1)]]);
}

#[test]
fn isa_and_weak_entities() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE person (id INT PRIMARY KEY, name VARCHAR(20))")
        .unwrap();
    db.execute("CREATE TABLE student (id INT, gpa NUMBER) INHERITS (person)")
        .unwrap();
    db.execute("INSERT INTO student VALUES (1, 'ada', 3.9)")
        .unwrap();
    let parent = db.execute("SELECT * FROM person").unwrap();
    assert_eq!(
        rows(&parent[0]),
        vec![vec![Value::Int(1), Value::Text("ada".into())]]
    );
    let child = db.execute("SELECT * FROM student").unwrap();
    assert_eq!(rows(&child[0])[0][0], Value::Int(1));

    db.execute("CREATE TABLE room (id INT PRIMARY KEY)")
        .unwrap();
    db.execute("CREATE TABLE bed (id INT, room_id INT, label VARCHAR(10)) WEAK OF room")
        .unwrap();
    db.execute("INSERT INTO room VALUES (1)").unwrap();
    db.execute("INSERT INTO bed VALUES (1, 1, 'a')").unwrap();
    db.execute("DELETE FROM room WHERE id = 1").unwrap();
    let out = db.execute("SELECT COUNT(*) FROM bed").unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Int(0)]]);
}

#[test]
fn set_operations_and_relational_algebra() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE a (x INT)").unwrap();
    db.execute("CREATE TABLE b (x INT)").unwrap();
    db.execute("INSERT INTO a VALUES (1),(2),(3)").unwrap();
    db.execute("INSERT INTO b VALUES (2),(3),(4)").unwrap();

    let u = db.execute("SELECT x FROM a MINUS SELECT x FROM b").unwrap();
    assert_eq!(rows(&u[0]), vec![vec![Value::Int(1)]]);

    let ra = db.execute("PROJECT[x](SELECT[x > 1](a))").unwrap();
    assert_eq!(rows(&ra[0]), vec![vec![Value::Int(2)], vec![Value::Int(3)]]);

    let ra = db.execute("π[x](σ[x > 1](a))").unwrap();
    assert_eq!(rows(&ra[0]), vec![vec![Value::Int(2)], vec![Value::Int(3)]]);
}

#[test]
fn alter_table_and_describe() {
    let mut db = db();
    db.execute("ALTER TABLE t ADD COLUMN age INT DEFAULT 0")
        .unwrap();
    db.execute("INSERT INTO t VALUES (1, 'ada', 36)").unwrap();
    let out = db.execute("SELECT age FROM t").unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Int(36)]]);
    db.execute("ALTER TABLE t RENAME COLUMN age TO years")
        .unwrap();
    let d = db.execute("DESCRIBE t").unwrap();
    let names: Vec<String> = rows(&d[0])
        .into_iter()
        .map(|r| match &r[1] {
            Value::Text(s) => s.clone(),
            other => other.to_string(),
        })
        .collect();
    assert!(names.contains(&"years".to_string()));
}

#[test]
fn transactions_roll_back() {
    let mut db = db();
    db.execute("BEGIN").unwrap();
    db.execute("INSERT INTO t VALUES (1, 'a')").unwrap();
    db.execute("ROLLBACK").unwrap();
    let out = db.execute("SELECT COUNT(*) FROM t").unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Int(0)]]);
}

#[test]
fn predicates_and_scalar_functions() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE t (id INT, name VARCHAR(20))")
        .unwrap();
    db.execute("INSERT INTO t VALUES (1,'Ada'),(2,'bob'),(3,NULL)")
        .unwrap();
    let out = db
        .execute("SELECT id FROM t WHERE name LIKE 'A%' OR name IS NULL ORDER BY id")
        .unwrap();
    assert_eq!(
        rows(&out[0]),
        vec![vec![Value::Int(1)], vec![Value::Int(3)]]
    );

    let out = db
        .execute(
            "SELECT UPPER(name), COALESCE(name, 'none') FROM t WHERE id BETWEEN 1 AND 3 ORDER BY id",
        )
        .unwrap();
    assert_eq!(
        rows(&out[0])[0],
        vec![Value::Text("ADA".into()), Value::Text("Ada".into())]
    );
    assert_eq!(rows(&out[0])[2][1], Value::Text("none".into()));

    let out = db
        .execute(
            "SELECT id, CASE WHEN id > 1 THEN 'big' ELSE 'small' END AS size FROM t ORDER BY id",
        )
        .unwrap();
    assert_eq!(rows(&out[0])[1][1], Value::Text("big".into()));
}

#[test]
fn substring_expressions_are_evaluated() {
    let mut db = Database::ephemeral();
    let out = db.execute("SELECT SUBSTR('abcdef', 2, 3)").unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Text("bcd".into())]]);
    let out = db
        .execute("SELECT SUBSTRING('abcdef' FROM 2 FOR 3)")
        .unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Text("bcd".into())]]);
}

#[test]
fn grant_and_revoke_control_privileges() {
    let mut db = db();
    db.catalog
        .create_user_as("admin", "bob", "bob", false)
        .unwrap();
    db.execute("GRANT SELECT ON t TO bob").unwrap();
    assert!(db
        .catalog
        .has_privilege("bob", "t", senkudb_core::catalog::Privilege::Select));

    db.login("bob", "bob").unwrap();
    assert!(db.execute("SELECT * FROM t").is_ok());
    assert!(db.execute("INSERT INTO t VALUES (1, 'nope')").is_err());
    assert!(db.execute("GRANT SELECT ON t TO bob").is_err());

    db.login("admin", "admin").unwrap();
    db.execute("REVOKE SELECT ON t FROM bob").unwrap();
    assert!(!db
        .catalog
        .has_privilege("bob", "t", senkudb_core::catalog::Privilege::Select));
    db.login("bob", "bob").unwrap();
    assert!(db.execute("SELECT * FROM t").is_err());
}

#[test]
fn system_grants_are_queryable() {
    let mut db = db();
    db.catalog
        .create_user_as("admin", "bob", "bob", false)
        .unwrap();
    db.execute("GRANT SELECT, INSERT ON t TO bob").unwrap();
    let out = db
        .execute("SELECT * FROM SYS_GRANTS ORDER BY PRIVILEGE")
        .unwrap();
    assert_eq!(
        labels(&out[0]),
        vec![
            "GRANTEE",
            "OBJECT_NAME",
            "PRIVILEGE",
            "GRANT_OPTION",
            "GRANTED_BY"
        ]
    );
    assert_eq!(rows(&out[0]).len(), 2);
    assert_eq!(rows(&out[0])[0][0], Value::Text("bob".into()));
    assert_eq!(rows(&out[0])[0][2], Value::Text("INSERT".into()));
    assert_eq!(rows(&out[0])[1][2], Value::Text("SELECT".into()));
}

#[test]
fn distinct_order_limit_and_aggregates() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE s (grp VARCHAR(5), val INT)")
        .unwrap();
    db.execute("INSERT INTO s VALUES ('a',1),('a',1),('a',2),('b',5)")
        .unwrap();

    let out = db
        .execute("SELECT DISTINCT grp, val FROM s ORDER BY grp, val")
        .unwrap();
    assert_eq!(rows(&out[0]).len(), 3);

    let out = db
        .execute(
            "SELECT grp, COUNT(*) AS n, SUM(val) AS s, MIN(val) AS m, MAX(val) AS x FROM s GROUP BY grp ORDER BY grp",
        )
        .unwrap();
    assert_eq!(
        rows(&out[0])[0],
        vec![
            Value::Text("a".into()),
            Value::Int(3),
            Value::Int(4),
            Value::Int(1),
            Value::Int(2),
        ]
    );

    let out = db
        .execute("SELECT val FROM s ORDER BY val DESC LIMIT 2")
        .unwrap();
    assert_eq!(
        rows(&out[0]),
        vec![vec![Value::Int(5)], vec![Value::Int(2)]]
    );
}

#[test]
fn all_some_and_derived_tables() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE p (id INT, qty INT)").unwrap();
    db.execute("INSERT INTO p VALUES (1, 5), (2, 10)").unwrap();

    let out = db
        .execute("SELECT id FROM p WHERE qty >= ALL (SELECT qty FROM p)")
        .unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Int(2)]]);

    let out = db
        .execute("SELECT id FROM p WHERE qty > SOME (SELECT qty FROM p WHERE qty < 10)")
        .unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Int(2)]]);

    let out = db
        .execute("SELECT x.id FROM (SELECT id, qty * 2 AS double FROM p) AS x WHERE x.double > 10")
        .unwrap();
    assert_eq!(rows(&out[0]), vec![vec![Value::Int(2)]]);
}

#[test]
fn outer_joins_keep_unmatched_rows() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE a (id INT)").unwrap();
    db.execute("CREATE TABLE b (id INT)").unwrap();
    db.execute("INSERT INTO a VALUES (1),(2)").unwrap();
    db.execute("INSERT INTO b VALUES (2),(3)").unwrap();
    let out = db
        .execute("SELECT a.id, b.id FROM a LEFT JOIN b ON a.id = b.id ORDER BY a.id")
        .unwrap();
    assert_eq!(
        rows(&out[0]),
        vec![
            vec![Value::Int(1), Value::Null],
            vec![Value::Int(2), Value::Int(2)],
        ]
    );
}

#[test]
fn indexes_and_meta_commands() {
    let mut db = db();
    db.execute("CREATE UNIQUE INDEX t_name_idx ON t (name)")
        .unwrap();
    db.execute("INSERT INTO t VALUES (1,'a')").unwrap();
    assert!(db.execute("INSERT INTO t VALUES (2,'a')").is_err());
    let show = db.execute("SHOW TABLES").unwrap();
    let names: Vec<String> = rows(&show[0])
        .into_iter()
        .map(|r| match &r[0] {
            Value::Text(s) => s.clone(),
            other => other.to_string(),
        })
        .collect();
    assert!(names.contains(&"t".to_string()));
}

#[test]
fn views_block_parent_drops() {
    let mut db = db();
    db.execute("CREATE VIEW v AS SELECT * FROM t").unwrap();
    assert!(db.execute("DROP TABLE t").is_err());
    db.execute("DROP TABLE t CASCADE").unwrap();
    assert!(db.execute("SELECT * FROM t").is_err());
    assert!(db.execute("SELECT * FROM v").is_err());
}

#[test]
fn relational_algebra_set_operators() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE a (x INT, y INT)").unwrap();
    db.execute("CREATE TABLE b (x INT, y INT)").unwrap();
    db.execute("INSERT INTO a VALUES (1,10),(2,20)").unwrap();
    db.execute("INSERT INTO b VALUES (2,20),(3,30)").unwrap();

    let out = db.execute("a UNION b").unwrap();
    assert_eq!(rows(&out[0]).len(), 3);

    let out = db.execute("a × b").unwrap();
    assert_eq!(rows(&out[0]).len(), 4);

    let out = db.execute("a ⨝ b").unwrap();
    assert_eq!(rows(&out[0]).len(), 1);

    let out = db.execute("RENAME[c1,c2](a)").unwrap();
    assert_eq!(labels(&out[0]), vec!["c1", "c2"]);
}
