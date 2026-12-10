# Lab 12 · Relational Algebra and Calculus

**Topic:** RA / RC  
**Tasks:** 7

## Objectives

- Evaluate selection, projection, join and set expressions.
- Read the symbolic algebra of a diagram.
- Translate a domain or tuple calculus expression into SQL.

## Tasks

### Task 1 · Selection

```sql
SELECT[dept_id=1](students)
```

**Expected.** Two rows: Ada Lovelace and Alan Turing.

---

### Task 2 · Projection

```sql
PROJECT[full_name, dept_id](students)
```

**Expected.** Four rows with two columns.

---

### Task 3 · Join

```sql
students JOIN[students.dept_id=departments.dept_id] departments
```

**Expected.** Four rows joining every student with its department.

---

### Task 4 · Union of two projections

```sql
PROJECT[course_id](enrollments) UNION PROJECT[course_id](courses)
```

**Expected.** The four course identifiers.

---

### Task 5 · Difference of two projections

```sql
PROJECT[course_id](enrollments) DIFF PROJECT[course_id](courses)
```

**Expected.** No rows: every course has an enrolment.

---

### Task 6 · Translate a calculus expression

**Workspace action.** Open Algebra & Calculus, type { t | t in students and t.dept_id = 1 } and press Translate.

**Expected.** The translated SQL reads SELECT * FROM students WHERE dept_id = 1.

---

### Task 7 · Build a pipeline visually

**Workspace action.** Add a selection, a join and a projection to the visual builder and run the pipeline.

**Expected.** Every step shows its own intermediate result table.

---

