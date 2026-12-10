# Lab 03 · Joins Across Relations

**Topic:** Joins  
**Tasks:** 8

## Objectives

- Combine relations with inner, outer and cross joins.
- Join more than two tables and aggregate the result.
- Compare the row counts produced by every join type.

## Tasks

### Task 1 · Inner join students with departments

```sql
SELECT s.student_id, s.full_name, d.dept_name FROM students s JOIN departments d ON s.dept_id = d.dept_id ORDER BY s.student_id;
```

**Expected.** Four rows: every student that belongs to a department.

---

### Task 2 · Left join keeps every student

```sql
SELECT s.student_id, s.full_name, d.dept_name FROM students s LEFT JOIN departments d ON s.dept_id = d.dept_id ORDER BY s.student_id;
```

**Expected.** Four rows; a student without a department would keep a NULL department.

---

### Task 3 · Right join keeps every department

```sql
SELECT d.dept_id, d.dept_name, s.full_name FROM departments d RIGHT JOIN students s ON s.dept_id = d.dept_id ORDER BY d.dept_id, s.student_id;
```

**Expected.** Four rows, one per student of an existing department.

---

### Task 4 · Full outer join keeps both sides

```sql
SELECT d.dept_id, s.student_id FROM departments d FULL OUTER JOIN students s ON s.dept_id = d.dept_id ORDER BY d.dept_id, s.student_id;
```

**Expected.** Four rows; unmatched rows of either side are padded with NULL.

---

### Task 5 · Join three tables

```sql
SELECT s.full_name, c.title, e.grade FROM enrollments e JOIN students s ON e.student_id = s.student_id JOIN courses c ON e.course_id = c.course_id ORDER BY s.full_name, c.title;
```

**Expected.** Seven enrolment rows with the student, the course and the grade.

---

### Task 6 · Aggregate after a join

```sql
SELECT c.title, COUNT(e.student_id) AS taken FROM courses c LEFT JOIN enrollments e ON e.course_id = c.course_id GROUP BY c.title ORDER BY c.title;
```

**Expected.** Four courses with their enrolment counts.

---

### Task 7 · Self join pairs classmates

```sql
SELECT a.full_name AS student, b.full_name AS classmate FROM students a JOIN students b ON a.dept_id = b.dept_id AND a.student_id < b.student_id ORDER BY a.full_name, b.full_name;
```

**Expected.** One pair: Ada Lovelace and Alan Turing share the Computer Science department.

---

### Task 8 · Cross join builds the department and course grid

```sql
SELECT d.dept_name, c.title FROM departments d CROSS JOIN courses c ORDER BY d.dept_name, c.title LIMIT 6;
```

**Expected.** Six rows taken from the 3 x 4 Cartesian product.

---

