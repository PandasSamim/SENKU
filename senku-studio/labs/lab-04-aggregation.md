# Lab 04 · Aggregation and Grouping

**Topic:** Aggregation  
**Tasks:** 8

## Objectives

- Compute aggregates over a whole relation.
- Group rows and filter the groups with HAVING.
- Bucket values with CASE expressions.

## Tasks

### Task 1 · Count the students

```sql
SELECT COUNT(*) AS students FROM students;
```

**Expected.** One row with the value 4.

---

### Task 2 · Aggregate a numeric column

```sql
SELECT MIN(grade) AS lowest, MAX(grade) AS highest, AVG(grade) AS mean, SUM(grade) AS total FROM enrollments;
```

**Expected.** lowest 7.9, highest 9.7, mean 8.7857 and total 61.5.

---

### Task 3 · Group by department

```sql
SELECT dept_id, COUNT(*) AS students FROM students GROUP BY dept_id ORDER BY dept_id;
```

**Expected.** Three groups: two students in department 1, one in 2 and one in 3.

---

### Task 4 · Filter groups with HAVING

```sql
SELECT course_id, COUNT(*) AS taken FROM enrollments GROUP BY course_id HAVING COUNT(*) > 1 ORDER BY course_id;
```

**Expected.** Courses 101, 102 and 103 with two enrolments each.

---

### Task 5 · Count distinct values

```sql
SELECT COUNT(DISTINCT course_id) AS distinct_courses FROM enrollments;
```

**Expected.** The value 4.

---

### Task 6 · Group by two columns

```sql
SELECT s.dept_id, c.credits, COUNT(*) AS enrolments FROM enrollments e JOIN students s ON e.student_id = s.student_id JOIN courses c ON e.course_id = c.course_id GROUP BY s.dept_id, c.credits ORDER BY s.dept_id, c.credits;
```

**Expected.** Department 1 holds three four-credit enrolments and one three-credit enrolment; the other departments hold one each.

---

### Task 7 · Bucket the grades with CASE

```sql
SELECT band, COUNT(*) AS students FROM (SELECT CASE WHEN grade >= 9 THEN 'A' WHEN grade >= 8 THEN 'B' ELSE 'C' END AS band FROM enrollments) t GROUP BY band ORDER BY band;
```

**Expected.** Three bands: A with 3 students, B with 3 and C with 1.

---

### Task 8 · Order by an aggregate

```sql
SELECT course_id, AVG(grade) AS average FROM enrollments GROUP BY course_id ORDER BY average DESC;
```

**Expected.** Course 103 leads with an average of 9.25, course 101 follows with 9.2.

---

