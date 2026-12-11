# Lab 07 · Indexes and Access Paths

**Topic:** Indexes  
**Tasks:** 6

## Objectives

- Create a secondary index on a relation.
- Read index metadata from the system catalog.
- Drop an index and compare the access paths in the Storage view.

## Tasks

### Task 1 · List the indexes of the database

```sql
SELECT INDEX_NAME, TABLE_NAME, KIND, COLUMNS FROM SYS_INDEXES ORDER BY INDEX_NAME;
```

**Expected.** The secondary index idx_students_dept on students(dept_id).

---

### Task 2 · Create a B+tree index on the course titles

```sql
DROP INDEX IF EXISTS lab_courses_title;
CREATE INDEX lab_courses_title ON courses USING BTREE (title);
```

**Expected.** The index lab_courses_title is created on courses(title).

---

### Task 3 · Inspect the new index

```sql
SELECT INDEX_NAME, TABLE_NAME, KIND, MODE, COLUMNS FROM SYS_INDEXES WHERE INDEX_NAME = 'lab_courses_title';
```

**Expected.** A secondary btree index over the title column of courses.

---

### Task 4 · Use the index for a lookup

```sql
SELECT course_id, title FROM courses WHERE title = 'Databases';
```

**Expected.** One row: course 101, Databases.

---

### Task 5 · Drop the index

```sql
DROP INDEX IF EXISTS lab_courses_title;
```

**Expected.** DROP 1 object(s).

---

### Task 6 · Compare the access paths in the Storage view

**Workspace action.** Open Storage & B+Tree, select the courses table and compare the heap chain with the secondary index on dept_id of students.

**Expected.** The Storage view shows the page map, the slot inspector and the live B+tree of the selected index.

---

