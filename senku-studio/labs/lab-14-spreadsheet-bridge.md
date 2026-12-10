# Lab 14 · CSV and Excel Data Bridge

**Topic:** Data bridge  
**Tasks:** 6

## Objectives

- Import a CSV or XLSX sheet into a table.
- Query the imported rows together with the live schema.
- Export a result grid as CSV or XLSX.

## Tasks

### Task 1 · Create the target table

```sql
DROP TABLE IF EXISTS lab_import;
CREATE TABLE lab_import (
    student_id INT PRIMARY KEY,
    full_name VARCHAR(60) NOT NULL,
    email VARCHAR(80),
    dept_id INT
);
```

**Expected.** The scratch table lab_import is created with four columns.

---

### Task 2 · Import the CSV sheet

**Workspace action.** Open SQL Editor, choose Import, select senku-studio/labs/data/lab_students.csv and import it into lab_import.

**Expected.** The status bar reports five imported rows.

---

### Task 3 · Verify the import

```sql
SELECT * FROM lab_import ORDER BY student_id;
```

**Expected.** Five rows; the empty email of the last row is stored as NULL.

---

### Task 4 · Join the imported rows with the schema

```sql
SELECT i.full_name, d.dept_name FROM lab_import i LEFT JOIN departments d ON i.dept_id = d.dept_id ORDER BY i.student_id;
```

**Expected.** Five names with the department name of their department.

---

### Task 5 · Export the result grid

**Workspace action.** Run the join above and export the grid as CSV and as XLSX.

**Expected.** Two files on disk, one per format, with the same rows.

---

### Task 6 · Clean up

```sql
DROP TABLE IF EXISTS lab_import;
```

**Expected.** DROP 1 object(s).

---

