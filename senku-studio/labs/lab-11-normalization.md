# Lab 11 · Normalization and Functional Dependencies

**Topic:** Normalization  
**Tasks:** 6

## Objectives

- Declare the functional dependencies of a relation.
- Compute closures, candidate keys and a minimal cover.
- Classify the normal form and decompose a relation.

## Tasks

### Task 1 · Enter the enrolment relation

**Workspace action.** Open Normalization and type R(student_id, course_id, student_name, course_title, grade) in the relation editor.

**Expected.** Five attributes are listed in the relation.

---

### Task 2 · Declare the dependencies

**Workspace action.** Add student_id -> student_name, course_id -> course_title and (student_id, course_id) -> grade.

**Expected.** Three dependencies are shown in the dependency list.

---

### Task 3 · Compute a closure

**Workspace action.** Compute the closure of student_id and read the candidate keys of the relation.

**Expected.** The closure contains every attribute and (student_id, course_id) is a candidate key.

---

### Task 4 · Classify the normal form

**Workspace action.** Read the normal form report of the analyser.

**Expected.** The relation is reported as 2NF: it satisfies 1NF and 2NF but not 3NF.

---

### Task 5 · Decompose into third normal form

**Workspace action.** Generate the decomposition SQL of the relation.

**Expected.** Three relations: STUDENT, COURSE and ENROLLMENT.

---

### Task 6 · Compare with the live schema

```sql
SELECT TABLE_NAME, COLUMN_NAME FROM SYS_COLUMNS WHERE TABLE_NAME = 'enrollments' ORDER BY ORDINAL;
```

**Expected.** student_id, course_id and grade: the decomposed shape of the enrolment relation.

---

