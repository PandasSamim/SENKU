# Lab 06 · Views and Derived Relations

**Topic:** Views  
**Tasks:** 7

## Objectives

- Create a view and query it like a table.
- Build an aggregated view with OR REPLACE.
- Inspect and drop view definitions.

## Tasks

### Task 1 · Create a view of student results

```sql
DROP VIEW IF EXISTS lab_results;
CREATE VIEW lab_results AS
SELECT s.full_name AS student, c.title AS course, e.grade
FROM enrollments e
JOIN students s ON e.student_id = s.student_id
JOIN courses c ON e.course_id = c.course_id;
```

**Expected.** The view lab_results is created over three joined tables.

---

### Task 2 · Query through the view

```sql
SELECT * FROM lab_results ORDER BY student, course;
```

**Expected.** Seven rows, exactly the enrolments of the demo schema.

---

### Task 3 · Create an aggregated view

```sql
CREATE OR REPLACE VIEW lab_dept_counts AS
SELECT d.dept_name, COUNT(s.student_id) AS students
FROM departments d
LEFT JOIN students s ON s.dept_id = d.dept_id
GROUP BY d.dept_name;
```

**Expected.** The view lab_dept_counts stores one row per department.

---

### Task 4 · Read the aggregated view

```sql
SELECT * FROM lab_dept_counts ORDER BY dept_name;
```

**Expected.** Computer Science 2, Design 1 and Mathematics 1.

---

### Task 5 · List the views

```sql
SHOW VIEWS;
```

**Expected.** lab_dept_counts, lab_results and the demo view v_student_results.

---

### Task 6 · Inspect the view definition

```sql
SELECT VIEW_NAME, OWNER, COLUMNS FROM SYS_VIEWS WHERE VIEW_NAME = 'lab_results';
```

**Expected.** The three aliased columns student, course and grade.

---

### Task 7 · Drop the scratch view

```sql
DROP VIEW IF EXISTS lab_results;
```

**Expected.** DROP 1 object(s).

---

