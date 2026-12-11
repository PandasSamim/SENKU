//! The 14-lab RDBMS practical workbook.
//!
//! The catalog below is the single source of truth for the workbook: the
//! GUI "Workbook" view renders it, the `generate_workbook` example publishes
//! it as Markdown under `senku-studio/labs/`, and the integration tests
//! execute every statement against a live session.

/// What kind of work a lab task asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    /// A statement executed against the live session.
    Sql,
    /// An action performed in another workspace view.
    Tool,
}

/// One exercise inside a lab.
#[derive(Clone, Copy)]
pub struct LabTask {
    pub title: &'static str,
    pub kind: TaskKind,
    /// SQL executed against the session (empty for tool tasks).
    pub sql: &'static str,
    /// Workspace instruction shown to the student (empty for SQL tasks).
    pub instruction: &'static str,
    /// What the student should observe.
    pub expected: &'static str,
    /// True when the statement is meant to be rejected by the database.
    pub expect_error: bool,
    /// Run the statement as another user (`alice` is the standard demo user).
    pub run_as: Option<&'static str>,
}

impl LabTask {
    const fn sql_task(title: &'static str, sql: &'static str, expected: &'static str) -> Self {
        LabTask {
            title,
            kind: TaskKind::Sql,
            sql,
            instruction: "",
            expected,
            expect_error: false,
            run_as: None,
        }
    }

    const fn failing(title: &'static str, sql: &'static str, expected: &'static str) -> Self {
        LabTask {
            title,
            kind: TaskKind::Sql,
            sql,
            instruction: "",
            expected,
            expect_error: true,
            run_as: None,
        }
    }

    const fn as_user(
        title: &'static str,
        sql: &'static str,
        expected: &'static str,
        user: &'static str,
    ) -> Self {
        LabTask {
            title,
            kind: TaskKind::Sql,
            sql,
            instruction: "",
            expected,
            expect_error: false,
            run_as: Some(user),
        }
    }

    const fn denied_for_user(
        title: &'static str,
        sql: &'static str,
        expected: &'static str,
        user: &'static str,
    ) -> Self {
        LabTask {
            title,
            kind: TaskKind::Sql,
            sql,
            instruction: "",
            expected,
            expect_error: true,
            run_as: Some(user),
        }
    }

    const fn tool(title: &'static str, instruction: &'static str, expected: &'static str) -> Self {
        LabTask {
            title,
            kind: TaskKind::Tool,
            sql: "",
            instruction,
            expected,
            expect_error: false,
            run_as: None,
        }
    }
}

/// One practical of the workbook.
#[derive(Clone, Copy)]
pub struct Lab {
    pub number: u8,
    pub slug: &'static str,
    pub title: &'static str,
    pub topic: &'static str,
    pub objectives: &'static [&'static str],
    pub tasks: &'static [LabTask],
}

impl Lab {
    /// File name of the published Markdown page, relative to `labs/`.
    pub fn file_name(&self) -> String {
        format!("lab-{:02}-{}.md", self.number, self.slug)
    }

    /// Short label used in the workbook index.
    pub fn index_label(&self) -> String {
        format!("{:02} · {}", self.number, self.title)
    }
}

/// The fourteen practicals, in order.
pub const LABS: &[Lab] = &[
    Lab {
        number: 1,
        slug: "ddl-dml",
        title: "Data Definition and Manipulation",
        topic: "DDL / DML",
        objectives: &[
            "Create and drop tables with the Data Definition Language.",
            "Load, change and remove rows with the Data Manipulation Language.",
            "Read the catalog through SHOW TABLES and DESCRIBE.",
        ],
        tasks: &[
            LabTask::sql_task(
                "List every table in the database",
                "SHOW TABLES;",
                "Four demo tables owned by admin: departments, students, courses and enrollments.",
            ),
            LabTask::sql_task(
                "Describe the students table",
                "DESCRIBE students;",
                "Five columns; student_id carries the primary key and dept_id references departments.",
            ),
            LabTask::sql_task(
                "Create a classroom table",
                "DROP TABLE IF EXISTS lab_rooms;\nCREATE TABLE lab_rooms (\n    room_id INT PRIMARY KEY,\n    building VARCHAR(40) NOT NULL,\n    seats INT CHECK (seats > 0)\n);",
                "The scratch table lab_rooms is created with a key, a NOT NULL rule and a CHECK rule.",
            ),
            LabTask::sql_task(
                "Insert two rooms",
                "INSERT INTO lab_rooms VALUES (1, 'North Wing', 40), (2, 'South Wing', 25);",
                "INSERT 2 row(s).",
            ),
            LabTask::sql_task(
                "Update the seat count of room 1",
                "UPDATE lab_rooms SET seats = 32 WHERE room_id = 1;",
                "UPDATE 1 row(s).",
            ),
            LabTask::sql_task(
                "Delete room 2",
                "DELETE FROM lab_rooms WHERE room_id = 2;",
                "DELETE 1 row(s).",
            ),
            LabTask::sql_task(
                "Read the surviving row",
                "SELECT * FROM lab_rooms;",
                "One row: room 1, North Wing, 32 seats.",
            ),
            LabTask::sql_task(
                "Drop the scratch table",
                "DROP TABLE IF EXISTS lab_rooms;",
                "DROP 1 object(s); the database is back to the demo schema.",
            ),
        ],
    },
    Lab {
        number: 2,
        slug: "constraints",
        title: "Constraints and Referential Integrity",
        topic: "Integrity",
        objectives: &[
            "Apply entity, domain and referential integrity rules.",
            "Read the declared constraints from the system catalog.",
            "Observe how referential actions clean up dependent rows.",
        ],
        tasks: &[
            LabTask::sql_task(
                "Create a supplier table with domain rules",
                "DROP TABLE IF EXISTS lab_suppliers;\nCREATE TABLE lab_suppliers (\n    supplier_id INT PRIMARY KEY,\n    name VARCHAR(40) NOT NULL,\n    country VARCHAR(2) UNIQUE,\n    rating INT CHECK (rating BETWEEN 1 AND 5)\n);",
                "The scratch table lab_suppliers is created with four integrity rules.",
            ),
            LabTask::sql_task(
                "Insert a valid supplier",
                "INSERT INTO lab_suppliers VALUES (1, 'Acme Ltd', 'US', 4);",
                "INSERT 1 row(s).",
            ),
            LabTask::failing(
                "A duplicate primary key is rejected",
                "INSERT INTO lab_suppliers VALUES (1, 'Acme Ltd', 'DE', 3);",
                "constraint violation: duplicate key for lab_suppliers_pk on 'lab_suppliers'.",
            ),
            LabTask::failing(
                "NOT NULL is enforced",
                "INSERT INTO lab_suppliers VALUES (2, NULL, 'DE', 3);",
                "constraint violation: column 'name' on 'lab_suppliers' may not be NULL.",
            ),
            LabTask::failing(
                "CHECK bounds the rating",
                "INSERT INTO lab_suppliers VALUES (2, 'Globex', 'DE', 9);",
                "constraint violation: CHECK lab_suppliers_rating_check failed on 'lab_suppliers'.",
            ),
            LabTask::failing(
                "A foreign key must match a parent row",
                "DROP TABLE IF EXISTS lab_parts;\nCREATE TABLE lab_parts (\n    part_id INT PRIMARY KEY,\n    supplier_id INT REFERENCES lab_suppliers(supplier_id) ON DELETE CASCADE,\n    label VARCHAR(30) NOT NULL\n);\nINSERT INTO lab_parts VALUES (1, 99, 'Bolt');",
                "constraint violation: foreign key lab_parts_fk_supplier_id on 'lab_parts' has no matching row in 'lab_suppliers'.",
            ),
            LabTask::sql_task(
                "A matching child row is accepted",
                "INSERT INTO lab_parts VALUES (1, 1, 'Bolt');",
                "INSERT 1 row(s).",
            ),
            LabTask::sql_task(
                "Read the catalog of constraints",
                "SELECT CONSTRAINT_NAME, TABLE_NAME, KIND, COLUMNS, REF_TABLE FROM SYS_CONSTRAINTS WHERE TABLE_NAME = 'lab_parts';",
                "The primary key of lab_parts and the foreign key that points at lab_suppliers.",
            ),
            LabTask::sql_task(
                "Delete the parent row and watch the cascade",
                "DELETE FROM lab_suppliers WHERE supplier_id = 1;",
                "DELETE 1 row(s); the child row disappears with ON DELETE CASCADE.",
            ),
        ],
    },
    Lab {
        number: 3,
        slug: "joins",
        title: "Joins Across Relations",
        topic: "Joins",
        objectives: &[
            "Combine relations with inner, outer and cross joins.",
            "Join more than two tables and aggregate the result.",
            "Compare the row counts produced by every join type.",
        ],
        tasks: &[
            LabTask::sql_task(
                "Inner join students with departments",
                "SELECT s.student_id, s.full_name, d.dept_name FROM students s JOIN departments d ON s.dept_id = d.dept_id ORDER BY s.student_id;",
                "Four rows: every student that belongs to a department.",
            ),
            LabTask::sql_task(
                "Left join keeps every student",
                "SELECT s.student_id, s.full_name, d.dept_name FROM students s LEFT JOIN departments d ON s.dept_id = d.dept_id ORDER BY s.student_id;",
                "Four rows; a student without a department would keep a NULL department.",
            ),
            LabTask::sql_task(
                "Right join keeps every department",
                "SELECT d.dept_id, d.dept_name, s.full_name FROM departments d RIGHT JOIN students s ON s.dept_id = d.dept_id ORDER BY d.dept_id, s.student_id;",
                "Four rows, one per student of an existing department.",
            ),
            LabTask::sql_task(
                "Full outer join keeps both sides",
                "SELECT d.dept_id, s.student_id FROM departments d FULL OUTER JOIN students s ON s.dept_id = d.dept_id ORDER BY d.dept_id, s.student_id;",
                "Four rows; unmatched rows of either side are padded with NULL.",
            ),
            LabTask::sql_task(
                "Join three tables",
                "SELECT s.full_name, c.title, e.grade FROM enrollments e JOIN students s ON e.student_id = s.student_id JOIN courses c ON e.course_id = c.course_id ORDER BY s.full_name, c.title;",
                "Seven enrolment rows with the student, the course and the grade.",
            ),
            LabTask::sql_task(
                "Aggregate after a join",
                "SELECT c.title, COUNT(e.student_id) AS taken FROM courses c LEFT JOIN enrollments e ON e.course_id = c.course_id GROUP BY c.title ORDER BY c.title;",
                "Four courses with their enrolment counts.",
            ),
            LabTask::sql_task(
                "Self join pairs classmates",
                "SELECT a.full_name AS student, b.full_name AS classmate FROM students a JOIN students b ON a.dept_id = b.dept_id AND a.student_id < b.student_id ORDER BY a.full_name, b.full_name;",
                "One pair: Ada Lovelace and Alan Turing share the Computer Science department.",
            ),
            LabTask::sql_task(
                "Cross join builds the department and course grid",
                "SELECT d.dept_name, c.title FROM departments d CROSS JOIN courses c ORDER BY d.dept_name, c.title LIMIT 6;",
                "Six rows taken from the 3 x 4 Cartesian product.",
            ),
        ],
    },
    Lab {
        number: 4,
        slug: "aggregation",
        title: "Aggregation and Grouping",
        topic: "Aggregation",
        objectives: &[
            "Compute aggregates over a whole relation.",
            "Group rows and filter the groups with HAVING.",
            "Bucket values with CASE expressions.",
        ],
        tasks: &[
            LabTask::sql_task(
                "Count the students",
                "SELECT COUNT(*) AS students FROM students;",
                "One row with the value 4.",
            ),
            LabTask::sql_task(
                "Aggregate a numeric column",
                "SELECT MIN(grade) AS lowest, MAX(grade) AS highest, AVG(grade) AS mean, SUM(grade) AS total FROM enrollments;",
                "lowest 7.9, highest 9.7, mean 8.7857 and total 61.5.",
            ),
            LabTask::sql_task(
                "Group by department",
                "SELECT dept_id, COUNT(*) AS students FROM students GROUP BY dept_id ORDER BY dept_id;",
                "Three groups: two students in department 1, one in 2 and one in 3.",
            ),
            LabTask::sql_task(
                "Filter groups with HAVING",
                "SELECT course_id, COUNT(*) AS taken FROM enrollments GROUP BY course_id HAVING COUNT(*) > 1 ORDER BY course_id;",
                "Courses 101, 102 and 103 with two enrolments each.",
            ),
            LabTask::sql_task(
                "Count distinct values",
                "SELECT COUNT(DISTINCT course_id) AS distinct_courses FROM enrollments;",
                "The value 4.",
            ),
            LabTask::sql_task(
                "Group by two columns",
                "SELECT s.dept_id, c.credits, COUNT(*) AS enrolments FROM enrollments e JOIN students s ON e.student_id = s.student_id JOIN courses c ON e.course_id = c.course_id GROUP BY s.dept_id, c.credits ORDER BY s.dept_id, c.credits;",
                "Department 1 holds three four-credit enrolments and one three-credit enrolment; the other departments hold one each.",
            ),
            LabTask::sql_task(
                "Bucket the grades with CASE",
                "SELECT band, COUNT(*) AS students FROM (SELECT CASE WHEN grade >= 9 THEN 'A' WHEN grade >= 8 THEN 'B' ELSE 'C' END AS band FROM enrollments) t GROUP BY band ORDER BY band;",
                "Three bands: A with 3 students, B with 3 and C with 1.",
            ),
            LabTask::sql_task(
                "Order by an aggregate",
                "SELECT course_id, AVG(grade) AS average FROM enrollments GROUP BY course_id ORDER BY average DESC;",
                "Course 103 leads with an average of 9.25, course 101 follows with 9.2.",
            ),
        ],
    },
    Lab {
        number: 5,
        slug: "subqueries",
        title: "Subqueries and Set Operations",
        topic: "Subqueries",
        objectives: &[
            "Use scalar, IN and EXISTS subqueries.",
            "Compare a relation with a derived table.",
            "Combine relations with UNION, INTERSECT and EXCEPT.",
        ],
        tasks: &[
            LabTask::sql_task(
                "Scalar subquery in the projection",
                "SELECT full_name, (SELECT COUNT(*) FROM enrollments e WHERE e.student_id = s.student_id) AS courses FROM students s ORDER BY s.student_id;",
                "Ada and Alan took two courses, Grace one and Linus two.",
            ),
            LabTask::sql_task(
                "Filter with an IN subquery",
                "SELECT student_id, full_name FROM students WHERE dept_id IN (SELECT dept_id FROM departments WHERE budget > 500000) ORDER BY student_id;",
                "Ada Lovelace and Alan Turing, the students of the Computer Science department.",
            ),
            LabTask::sql_task(
                "Filter with EXISTS",
                "SELECT course_id, title FROM courses c WHERE EXISTS (SELECT 1 FROM enrollments e WHERE e.course_id = c.course_id) ORDER BY course_id;",
                "All four courses are taken by somebody.",
            ),
            LabTask::sql_task(
                "Correlated NOT EXISTS",
                "SELECT student_id, full_name FROM students s WHERE NOT EXISTS (SELECT 1 FROM enrollments e WHERE e.student_id = s.student_id) ORDER BY s.student_id;",
                "No rows: every student has at least one enrolment.",
            ),
            LabTask::sql_task(
                "Compare against a derived table",
                "SELECT * FROM (SELECT course_id, COUNT(*) AS taken FROM enrollments GROUP BY course_id) t WHERE t.taken >= 2 ORDER BY t.course_id;",
                "Courses 101, 102 and 103 with two enrolments each.",
            ),
            LabTask::sql_task(
                "Set up two lists",
                "DROP TABLE IF EXISTS lab_track_a;\nDROP TABLE IF EXISTS lab_track_b;\nCREATE TABLE lab_track_a (id INT PRIMARY KEY, label VARCHAR(10));\nCREATE TABLE lab_track_b (id INT PRIMARY KEY, label VARCHAR(10));\nINSERT INTO lab_track_a VALUES (1, 'a'), (2, 'b'), (3, 'c');\nINSERT INTO lab_track_b VALUES (2, 'b'), (3, 'c'), (4, 'd');",
                "Two scratch tables with three rows each.",
            ),
            LabTask::sql_task(
                "UNION removes duplicates",
                "SELECT id, label FROM lab_track_a UNION SELECT id, label FROM lab_track_b ORDER BY id;",
                "Four rows: the two lists merged without duplicates.",
            ),
            LabTask::sql_task(
                "UNION ALL keeps duplicates",
                "SELECT id, label FROM lab_track_a UNION ALL SELECT id, label FROM lab_track_b ORDER BY id;",
                "Six rows, because ids 2 and 3 appear twice.",
            ),
            LabTask::sql_task(
                "INTERSECT keeps the common rows",
                "SELECT id, label FROM lab_track_a INTERSECT SELECT id, label FROM lab_track_b ORDER BY id;",
                "Ids 2 and 3.",
            ),
            LabTask::sql_task(
                "EXCEPT keeps the left only rows",
                "SELECT id, label FROM lab_track_a EXCEPT SELECT id, label FROM lab_track_b ORDER BY id;",
                "Id 1.",
            ),
        ],
    },
    Lab {
        number: 6,
        slug: "views",
        title: "Views and Derived Relations",
        topic: "Views",
        objectives: &[
            "Create a view and query it like a table.",
            "Build an aggregated view with OR REPLACE.",
            "Inspect and drop view definitions.",
        ],
        tasks: &[
            LabTask::sql_task(
                "Create a view of student results",
                "DROP VIEW IF EXISTS lab_results;\nCREATE VIEW lab_results AS\nSELECT s.full_name AS student, c.title AS course, e.grade\nFROM enrollments e\nJOIN students s ON e.student_id = s.student_id\nJOIN courses c ON e.course_id = c.course_id;",
                "The view lab_results is created over three joined tables.",
            ),
            LabTask::sql_task(
                "Query through the view",
                "SELECT * FROM lab_results ORDER BY student, course;",
                "Seven rows, exactly the enrolments of the demo schema.",
            ),
            LabTask::sql_task(
                "Create an aggregated view",
                "CREATE OR REPLACE VIEW lab_dept_counts AS\nSELECT d.dept_name, COUNT(s.student_id) AS students\nFROM departments d\nLEFT JOIN students s ON s.dept_id = d.dept_id\nGROUP BY d.dept_name;",
                "The view lab_dept_counts stores one row per department.",
            ),
            LabTask::sql_task(
                "Read the aggregated view",
                "SELECT * FROM lab_dept_counts ORDER BY dept_name;",
                "Computer Science 2, Design 1 and Mathematics 1.",
            ),
            LabTask::sql_task(
                "List the views",
                "SHOW VIEWS;",
                "lab_dept_counts, lab_results and the demo view v_student_results.",
            ),
            LabTask::sql_task(
                "Inspect the view definition",
                "SELECT VIEW_NAME, OWNER, COLUMNS FROM SYS_VIEWS WHERE VIEW_NAME = 'lab_results';",
                "The three aliased columns student, course and grade.",
            ),
            LabTask::sql_task(
                "Drop the scratch view",
                "DROP VIEW IF EXISTS lab_results;",
                "DROP 1 object(s).",
            ),
        ],
    },
    Lab {
        number: 7,
        slug: "indexes",
        title: "Indexes and Access Paths",
        topic: "Indexes",
        objectives: &[
            "Create a secondary index on a relation.",
            "Read index metadata from the system catalog.",
            "Drop an index and compare the access paths in the Storage view.",
        ],
        tasks: &[
            LabTask::sql_task(
                "List the indexes of the database",
                "SELECT INDEX_NAME, TABLE_NAME, KIND, COLUMNS FROM SYS_INDEXES ORDER BY INDEX_NAME;",
                "The secondary index idx_students_dept on students(dept_id).",
            ),
            LabTask::sql_task(
                "Create a B+tree index on the course titles",
                "DROP INDEX IF EXISTS lab_courses_title;\nCREATE INDEX lab_courses_title ON courses USING BTREE (title);",
                "The index lab_courses_title is created on courses(title).",
            ),
            LabTask::sql_task(
                "Inspect the new index",
                "SELECT INDEX_NAME, TABLE_NAME, KIND, MODE, COLUMNS FROM SYS_INDEXES WHERE INDEX_NAME = 'lab_courses_title';",
                "A secondary btree index over the title column of courses.",
            ),
            LabTask::sql_task(
                "Use the index for a lookup",
                "SELECT course_id, title FROM courses WHERE title = 'Databases';",
                "One row: course 101, Databases.",
            ),
            LabTask::sql_task(
                "Drop the index",
                "DROP INDEX IF EXISTS lab_courses_title;",
                "DROP 1 object(s).",
            ),
            LabTask::tool(
                "Compare the access paths in the Storage view",
                "Open Storage & B+Tree, select the courses table and compare the heap chain with the secondary index on dept_id of students.",
                "The Storage view shows the page map, the slot inspector and the live B+tree of the selected index.",
            ),
        ],
    },
    Lab {
        number: 8,
        slug: "transactions",
        title: "Transactions and Atomicity",
        topic: "Transactions",
        objectives: &[
            "Open, commit and roll back an explicit transaction.",
            "Observe the uncommitted state from inside the transaction.",
            "Prove that a rollback undoes every change of the transaction.",
        ],
        tasks: &[
            LabTask::sql_task(
                "Create a ledger table",
                "DROP TABLE IF EXISTS lab_ledger;\nCREATE TABLE lab_ledger (\n    entry_id INT PRIMARY KEY,\n    note VARCHAR(40),\n    amount INT\n);",
                "The scratch table lab_ledger is created.",
            ),
            LabTask::sql_task(
                "Begin a transaction",
                "BEGIN TRANSACTION;",
                "BEGIN: the transaction is now open.",
            ),
            LabTask::sql_task(
                "Insert a row inside the transaction",
                "INSERT INTO lab_ledger VALUES (1, 'opening', 100);",
                "INSERT 1 row(s), still uncommitted.",
            ),
            LabTask::sql_task(
                "Update the row inside the transaction",
                "UPDATE lab_ledger SET amount = 250 WHERE entry_id = 1;",
                "UPDATE 1 row(s), still uncommitted.",
            ),
            LabTask::sql_task(
                "Read the uncommitted state",
                "SELECT * FROM lab_ledger;",
                "One row with the amount 250.",
            ),
            LabTask::sql_task(
                "Roll the transaction back",
                "ROLLBACK;",
                "ROLLBACK: the database returns to the state before the transaction.",
            ),
            LabTask::sql_task(
                "Verify the rollback",
                "SELECT * FROM lab_ledger;",
                "No rows: the insert and the update were both undone.",
            ),
            LabTask::sql_task(
                "Commit a change",
                "BEGIN TRANSACTION;\nINSERT INTO lab_ledger VALUES (2, 'salary', 500);\nCOMMIT;",
                "BEGIN, INSERT 1 row(s) and COMMIT: the row is durable.",
            ),
            LabTask::sql_task(
                "Verify the commit",
                "SELECT * FROM lab_ledger;",
                "One row: entry 2, salary, 500.",
            ),
            LabTask::sql_task(
                "Clean up",
                "DROP TABLE IF EXISTS lab_ledger;",
                "DROP 1 object(s).",
            ),
        ],
    },
    Lab {
        number: 9,
        slug: "privileges",
        title: "Users, Roles and Privileges",
        topic: "Security",
        objectives: &[
            "Read users and grants from the system catalog.",
            "Grant and revoke object privileges with SQL.",
            "Compare the DBA with a standard user that only holds SELECT.",
        ],
        tasks: &[
            LabTask::sql_task(
                "List the database users",
                "SELECT USER_ID, USERNAME, IS_ADMIN, ROLE FROM SYS_USERS ORDER BY USER_ID;",
                "admin with the DBA role and alice with the USER role.",
            ),
            LabTask::sql_task(
                "Read the current grants",
                "SELECT GRANTEE, OBJECT_NAME, PRIVILEGE, GRANTED_BY FROM SYS_GRANTS ORDER BY GRANTEE, OBJECT_NAME, PRIVILEGE;",
                "alice holds SELECT on the five demo relations, granted by admin.",
            ),
            LabTask::sql_task(
                "Create a table that alice cannot see",
                "DROP TABLE IF EXISTS lab_secrets;\nCREATE TABLE lab_secrets (\n    secret_id INT PRIMARY KEY,\n    payload VARCHAR(40)\n);\nINSERT INTO lab_secrets VALUES (1, 'classified');",
                "The scratch table lab_secrets is created with one row.",
            ),
            LabTask::as_user(
                "A standard user can read a granted relation",
                "SELECT COUNT(*) AS students FROM students;",
                "The value 4.",
                "alice",
            ),
            LabTask::denied_for_user(
                "A standard user cannot insert",
                "INSERT INTO students VALUES (9, 'Mallory', 'mallory@senku.edu', 1, '2026-03-01');",
                "authentication/permission denied: user 'alice' lacks INSERT on 'students'.",
                "alice",
            ),
            LabTask::denied_for_user(
                "A standard user cannot drop a table",
                "DROP TABLE departments;",
                "authentication/permission denied: user 'alice' does not own 'departments'.",
                "alice",
            ),
            LabTask::denied_for_user(
                "A standard user cannot read an ungranted table",
                "SELECT * FROM lab_secrets;",
                "authentication/permission denied: user 'alice' lacks SELECT on 'lab_secrets'.",
                "alice",
            ),
            LabTask::sql_task(
                "Grant SELECT to the standard user",
                "GRANT SELECT ON lab_secrets TO alice;",
                "GRANT 1 privilege(s).",
            ),
            LabTask::as_user(
                "The grant now works",
                "SELECT * FROM lab_secrets;",
                "One row: 1, classified.",
                "alice",
            ),
            LabTask::sql_task(
                "Revoke the grant",
                "REVOKE SELECT ON lab_secrets FROM alice;",
                "REVOKE 1 privilege(s).",
            ),
            LabTask::denied_for_user(
                "Read is denied again",
                "SELECT * FROM lab_secrets;",
                "authentication/permission denied: user 'alice' lacks SELECT on 'lab_secrets'.",
                "alice",
            ),
            LabTask::sql_task(
                "Clean up",
                "DROP TABLE IF EXISTS lab_secrets;",
                "DROP 1 object(s).",
            ),
        ],
    },
    Lab {
        number: 10,
        slug: "er-design",
        title: "ER Design to Relational Schema",
        topic: "ER modelling",
        objectives: &[
            "Model entities, attributes and relationships on the canvas.",
            "Mark identifying relationships, ISA hierarchies and derived attributes.",
            "Generate and execute the relational schema of a diagram.",
        ],
        tasks: &[
            LabTask::tool(
                "Model the library domain",
                "Open ER Designer and add the entities BOOK, AUTHOR and PUBLISHER with their attributes.",
                "Three entity boxes on the canvas with the primary keys highlighted.",
            ),
            LabTask::tool(
                "Mark the identifying relationship",
                "Link AUTHOR to BOOK as a one-to-many identifying relationship and mark BOOK_ID as the partial key of BOOK.",
                "The relationship line carries the 1:N cardinality and the identifying marker.",
            ),
            LabTask::tool(
                "Add the multivalued and derived attributes",
                "Give BOOK a multivalued attribute GENRE and a derived attribute AGE derived from the published year.",
                "The attribute list shows the multivalued and derived markers.",
            ),
            LabTask::tool(
                "Generate the DDL",
                "Press Generate DDL and read the CREATE TABLE statements of the diagram.",
                "One CREATE TABLE per entity, with the foreign keys of the relationships and the bridge table of the multivalued attribute.",
            ),
            LabTask::tool(
                "Create the schema",
                "Press Execute to run the generated DDL against the live database.",
                "The status bar reports the created tables.",
            ),
            LabTask::sql_task(
                "Verify the generated schema",
                "SHOW TABLES;",
                "The demo tables plus the tables created from the diagram.",
            ),
            LabTask::sql_task(
                "Read the generated constraints",
                "SELECT CONSTRAINT_NAME, TABLE_NAME, KIND, COLUMNS, REF_TABLE FROM SYS_CONSTRAINTS WHERE KIND = 'FK' ORDER BY TABLE_NAME;",
                "The foreign keys of the schema, including the ones generated by the diagram.",
            ),
        ],
    },
    Lab {
        number: 11,
        slug: "normalization",
        title: "Normalization and Functional Dependencies",
        topic: "Normalization",
        objectives: &[
            "Declare the functional dependencies of a relation.",
            "Compute closures, candidate keys and a minimal cover.",
            "Classify the normal form and decompose a relation.",
        ],
        tasks: &[
            LabTask::tool(
                "Enter the enrolment relation",
                "Open Normalization and type R(student_id, course_id, student_name, course_title, grade) in the relation editor.",
                "Five attributes are listed in the relation.",
            ),
            LabTask::tool(
                "Declare the dependencies",
                "Add student_id -> student_name, course_id -> course_title and (student_id, course_id) -> grade.",
                "Three dependencies are shown in the dependency list.",
            ),
            LabTask::tool(
                "Compute a closure",
                "Compute the closure of student_id and read the candidate keys of the relation.",
                "The closure contains every attribute and (student_id, course_id) is a candidate key.",
            ),
            LabTask::tool(
                "Classify the normal form",
                "Read the normal form report of the analyser.",
                "The relation is reported as 2NF: it satisfies 1NF and 2NF but not 3NF.",
            ),
            LabTask::tool(
                "Decompose into third normal form",
                "Generate the decomposition SQL of the relation.",
                "Three relations: STUDENT, COURSE and ENROLLMENT.",
            ),
            LabTask::sql_task(
                "Compare with the live schema",
                "SELECT TABLE_NAME, COLUMN_NAME FROM SYS_COLUMNS WHERE TABLE_NAME = 'enrollments' ORDER BY ORDINAL;",
                "student_id, course_id and grade: the decomposed shape of the enrolment relation.",
            ),
        ],
    },
    Lab {
        number: 12,
        slug: "relational-algebra",
        title: "Relational Algebra and Calculus",
        topic: "RA / RC",
        objectives: &[
            "Evaluate selection, projection, join and set expressions.",
            "Read the symbolic algebra of a diagram.",
            "Translate a domain or tuple calculus expression into SQL.",
        ],
        tasks: &[
            LabTask::sql_task(
                "Selection",
                "SELECT[dept_id=1](students)",
                "Two rows: Ada Lovelace and Alan Turing.",
            ),
            LabTask::sql_task(
                "Projection",
                "PROJECT[full_name, dept_id](students)",
                "Four rows with two columns.",
            ),
            LabTask::sql_task(
                "Join",
                "students JOIN[students.dept_id=departments.dept_id] departments",
                "Four rows joining every student with its department.",
            ),
            LabTask::sql_task(
                "Union of two projections",
                "PROJECT[course_id](enrollments) UNION PROJECT[course_id](courses)",
                "The four course identifiers.",
            ),
            LabTask::sql_task(
                "Difference of two projections",
                "PROJECT[course_id](enrollments) DIFF PROJECT[course_id](courses)",
                "No rows: every course has an enrolment.",
            ),
            LabTask::tool(
                "Translate a calculus expression",
                "Open Algebra & Calculus, type { t | t in students and t.dept_id = 1 } and press Translate.",
                "The translated SQL reads SELECT * FROM students WHERE dept_id = 1.",
            ),
            LabTask::tool(
                "Build a pipeline visually",
                "Add a selection, a join and a projection to the visual builder and run the pipeline.",
                "Every step shows its own intermediate result table.",
            ),
        ],
    },
    Lab {
        number: 13,
        slug: "storage",
        title: "Storage, Pages and B+Tree Indexing",
        topic: "Storage",
        objectives: &[
            "Read the physical layer: pages, slots and heap chains.",
            "Inspect a live B+tree index.",
            "Compare the fill ratio of heap pages and index leaves.",
        ],
        tasks: &[
            LabTask::tool(
                "Read the page map",
                "Open Storage & B+Tree and read the page map of the database.",
                "Every table points at its first heap page and the free page list is shown.",
            ),
            LabTask::tool(
                "Inspect a slot",
                "Select a slot in the page inspector and decode its row identifier and tuple.",
                "The slot shows the row identifier, the tuple values and the live or deleted flag.",
            ),
            LabTask::tool(
                "Load the 300 row workload",
                "Press Load 300-row workload to create orders_demo together with the B+tree index idx_orders_customer.",
                "The page map grows and the index panel becomes selectable.",
            ),
            LabTask::tool(
                "Read the B+tree",
                "Select idx_orders_customer and read the levels of the tree.",
                "A root page, internal pages and leaf pages linked by sibling pointers.",
            ),
            LabTask::tool(
                "Compare the fill ratios",
                "Compare the page fill ratio of the heap chain with the fill ratio of the index leaves.",
                "The heap pages are nearly full while the leaves are split evenly.",
            ),
            LabTask::sql_task(
                "Read the physical layer from SQL",
                "SELECT TABLE_NAME, FIRST_PAGE, ROW_COUNT FROM SYS_TABLES ORDER BY TABLE_NAME;",
                "The first heap page and the row count of every table.",
            ),
            LabTask::sql_task(
                "Read the index catalog",
                "SELECT INDEX_NAME, TABLE_NAME, KIND, MODE, COLUMNS FROM SYS_INDEXES ORDER BY INDEX_NAME;",
                "The secondary btree index idx_students_dept on students(dept_id); after loading the workload, also idx_orders_customer.",
            ),
        ],
    },
    Lab {
        number: 14,
        slug: "spreadsheet-bridge",
        title: "CSV and Excel Data Bridge",
        topic: "Data bridge",
        objectives: &[
            "Import a CSV or XLSX sheet into a table.",
            "Query the imported rows together with the live schema.",
            "Export a result grid as CSV or XLSX.",
        ],
        tasks: &[
            LabTask::sql_task(
                "Create the target table",
                "DROP TABLE IF EXISTS lab_import;\nCREATE TABLE lab_import (\n    student_id INT PRIMARY KEY,\n    full_name VARCHAR(60) NOT NULL,\n    email VARCHAR(80),\n    dept_id INT\n);",
                "The scratch table lab_import is created with four columns.",
            ),
            LabTask::tool(
                "Import the CSV sheet",
                "Open SQL Editor, choose Import, select senku-studio/labs/data/lab_students.csv and import it into lab_import.",
                "The status bar reports five imported rows.",
            ),
            LabTask::sql_task(
                "Verify the import",
                "SELECT * FROM lab_import ORDER BY student_id;",
                "Five rows; the empty email of the last row is stored as NULL.",
            ),
            LabTask::sql_task(
                "Join the imported rows with the schema",
                "SELECT i.full_name, d.dept_name FROM lab_import i LEFT JOIN departments d ON i.dept_id = d.dept_id ORDER BY i.student_id;",
                "Five names with the department name of their department.",
            ),
            LabTask::tool(
                "Export the result grid",
                "Run the join above and export the grid as CSV and as XLSX.",
                "Two files on disk, one per format, with the same rows.",
            ),
            LabTask::sql_task(
                "Clean up",
                "DROP TABLE IF EXISTS lab_import;",
                "DROP 1 object(s).",
            ),
        ],
    },
];

/// All labs of the workbook.
pub fn labs() -> &'static [Lab] {
    LABS
}

/// Look up a lab by its number.
pub fn lab(number: u8) -> Option<&'static Lab> {
    LABS.iter().find(|lab| lab.number == number)
}

/// Look up a lab by its slug.
pub fn lab_by_slug(slug: &str) -> Option<&'static Lab> {
    LABS.iter().find(|lab| lab.slug == slug)
}

/// Render one lab as a Markdown page.
pub fn markdown(lab: &Lab) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Lab {:02} · {}\n\n", lab.number, lab.title));
    out.push_str(&format!("**Topic:** {}  \n", lab.topic));
    out.push_str(&format!("**Tasks:** {}\n\n", lab.tasks.len()));
    out.push_str("## Objectives\n\n");
    for objective in lab.objectives {
        out.push_str(&format!("- {objective}\n"));
    }
    out.push_str("\n## Tasks\n\n");
    for (index, task) in lab.tasks.iter().enumerate() {
        out.push_str(&format!("### Task {} · {}\n\n", index + 1, task.title));
        match task.kind {
            TaskKind::Sql => {
                out.push_str("```sql\n");
                out.push_str(task.sql);
                out.push_str("\n```\n\n");
            }
            TaskKind::Tool => {
                out.push_str(&format!("**Workspace action.** {}\n\n", task.instruction));
            }
        }
        if let Some(user) = task.run_as {
            out.push_str(&format!("*Run this statement as `{user}`.*\n\n"));
        }
        if task.expect_error {
            out.push_str("> The database is expected to reject this statement.\n\n");
        }
        out.push_str(&format!("**Expected.** {}\n\n", task.expected));
        out.push_str("---\n\n");
    }
    out
}

/// Render the workbook index as Markdown.
pub fn index_markdown() -> String {
    let mut out = String::new();
    out.push_str("# SenkuDB Practical Workbook\n\n");
    out.push_str(
        "Fourteen practicals that drive the native SenkuStudio workspace. Every SQL task runs \
         against the live in-process database; the tool tasks are performed in the matching \
         workspace view.\n\n",
    );
    out.push_str("| # | Lab | Topic | Tasks |\n");
    out.push_str("| --: | ---- | ----- | -----: |\n");
    for lab in LABS {
        out.push_str(&format!(
            "| {:02} | [{}]({}) | {} | {} |\n",
            lab.number,
            lab.title,
            lab.file_name(),
            lab.topic,
            lab.tasks.len()
        ));
    }
    out.push_str("\n## How to work through a lab\n\n");
    out.push_str(
        "1. Open the **Workbook** view in the left rail and pick a lab.\n\
         2. Read the objective, then run the task with the **Run** button.\n\
         3. Compare the result grid with the *Expected* line of the task.\n\
         4. Use **Run lab** to replay every task of the lab in order.\n\n",
    );
    out.push_str("## Demo accounts\n\n");
    out.push_str(
        "- `admin` / `admin` — database administrator, owner of every demo object.\n\
         - `alice` / `alice` — standard user with SELECT on the five demo relations.\n\n",
    );
    out.push_str(
        "The workbook statements are published from `senku-studio/src/workbook.rs`; regenerate \
         the pages with `cargo run -p senku-studio --example generate_workbook`.\n",
    );
    out
}

/// Every published file of the workbook: `(file name, content)`.
pub fn files() -> Vec<(String, String)> {
    let mut out = Vec::with_capacity(LABS.len() + 1);
    out.push(("README.md".to_string(), index_markdown()));
    for lab in LABS {
        out.push((lab.file_name(), markdown(lab)));
    }
    out
}
