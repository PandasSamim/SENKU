# Lab 05 · Subqueries and Set Operations

**Topic:** Subqueries  
**Tasks:** 10

## Objectives

- Use scalar, IN and EXISTS subqueries.
- Compare a relation with a derived table.
- Combine relations with UNION, INTERSECT and EXCEPT.

## Tasks

### Task 1 · Scalar subquery in the projection

```sql
SELECT full_name, (SELECT COUNT(*) FROM enrollments e WHERE e.student_id = s.student_id) AS courses FROM students s ORDER BY s.student_id;
```

**Expected.** Ada and Alan took two courses, Grace one and Linus two.

---

### Task 2 · Filter with an IN subquery

```sql
SELECT student_id, full_name FROM students WHERE dept_id IN (SELECT dept_id FROM departments WHERE budget > 500000) ORDER BY student_id;
```

**Expected.** Ada Lovelace and Alan Turing, the students of the Computer Science department.

---

### Task 3 · Filter with EXISTS

```sql
SELECT course_id, title FROM courses c WHERE EXISTS (SELECT 1 FROM enrollments e WHERE e.course_id = c.course_id) ORDER BY course_id;
```

**Expected.** All four courses are taken by somebody.

---

### Task 4 · Correlated NOT EXISTS

```sql
SELECT student_id, full_name FROM students s WHERE NOT EXISTS (SELECT 1 FROM enrollments e WHERE e.student_id = s.student_id) ORDER BY s.student_id;
```

**Expected.** No rows: every student has at least one enrolment.

---

### Task 5 · Compare against a derived table

```sql
SELECT * FROM (SELECT course_id, COUNT(*) AS taken FROM enrollments GROUP BY course_id) t WHERE t.taken >= 2 ORDER BY t.course_id;
```

**Expected.** Courses 101, 102 and 103 with two enrolments each.

---

### Task 6 · Set up two lists

```sql
DROP TABLE IF EXISTS lab_track_a;
DROP TABLE IF EXISTS lab_track_b;
CREATE TABLE lab_track_a (id INT PRIMARY KEY, label VARCHAR(10));
CREATE TABLE lab_track_b (id INT PRIMARY KEY, label VARCHAR(10));
INSERT INTO lab_track_a VALUES (1, 'a'), (2, 'b'), (3, 'c');
INSERT INTO lab_track_b VALUES (2, 'b'), (3, 'c'), (4, 'd');
```

**Expected.** Two scratch tables with three rows each.

---

### Task 7 · UNION removes duplicates

```sql
SELECT id, label FROM lab_track_a UNION SELECT id, label FROM lab_track_b ORDER BY id;
```

**Expected.** Four rows: the two lists merged without duplicates.

---

### Task 8 · UNION ALL keeps duplicates

```sql
SELECT id, label FROM lab_track_a UNION ALL SELECT id, label FROM lab_track_b ORDER BY id;
```

**Expected.** Six rows, because ids 2 and 3 appear twice.

---

### Task 9 · INTERSECT keeps the common rows

```sql
SELECT id, label FROM lab_track_a INTERSECT SELECT id, label FROM lab_track_b ORDER BY id;
```

**Expected.** Ids 2 and 3.

---

### Task 10 · EXCEPT keeps the left only rows

```sql
SELECT id, label FROM lab_track_a EXCEPT SELECT id, label FROM lab_track_b ORDER BY id;
```

**Expected.** Id 1.

---

