# Lab 09 · Users, Roles and Privileges

**Topic:** Security  
**Tasks:** 12

## Objectives

- Read users and grants from the system catalog.
- Grant and revoke object privileges with SQL.
- Compare the DBA with a standard user that only holds SELECT.

## Tasks

### Task 1 · List the database users

```sql
SELECT USER_ID, USERNAME, IS_ADMIN, ROLE FROM SYS_USERS ORDER BY USER_ID;
```

**Expected.** admin with the DBA role and alice with the USER role.

---

### Task 2 · Read the current grants

```sql
SELECT GRANTEE, OBJECT_NAME, PRIVILEGE, GRANTED_BY FROM SYS_GRANTS ORDER BY GRANTEE, OBJECT_NAME, PRIVILEGE;
```

**Expected.** alice holds SELECT on the five demo relations, granted by admin.

---

### Task 3 · Create a table that alice cannot see

```sql
DROP TABLE IF EXISTS lab_secrets;
CREATE TABLE lab_secrets (
    secret_id INT PRIMARY KEY,
    payload VARCHAR(40)
);
INSERT INTO lab_secrets VALUES (1, 'classified');
```

**Expected.** The scratch table lab_secrets is created with one row.

---

### Task 4 · A standard user can read a granted relation

```sql
SELECT COUNT(*) AS students FROM students;
```

*Run this statement as `alice`.*

**Expected.** The value 4.

---

### Task 5 · A standard user cannot insert

```sql
INSERT INTO students VALUES (9, 'Mallory', 'mallory@senku.edu', 1, '2026-03-01');
```

*Run this statement as `alice`.*

> The database is expected to reject this statement.

**Expected.** authentication/permission denied: user 'alice' lacks INSERT on 'students'.

---

### Task 6 · A standard user cannot drop a table

```sql
DROP TABLE departments;
```

*Run this statement as `alice`.*

> The database is expected to reject this statement.

**Expected.** authentication/permission denied: user 'alice' does not own 'departments'.

---

### Task 7 · A standard user cannot read an ungranted table

```sql
SELECT * FROM lab_secrets;
```

*Run this statement as `alice`.*

> The database is expected to reject this statement.

**Expected.** authentication/permission denied: user 'alice' lacks SELECT on 'lab_secrets'.

---

### Task 8 · Grant SELECT to the standard user

```sql
GRANT SELECT ON lab_secrets TO alice;
```

**Expected.** GRANT 1 privilege(s).

---

### Task 9 · The grant now works

```sql
SELECT * FROM lab_secrets;
```

*Run this statement as `alice`.*

**Expected.** One row: 1, classified.

---

### Task 10 · Revoke the grant

```sql
REVOKE SELECT ON lab_secrets FROM alice;
```

**Expected.** REVOKE 1 privilege(s).

---

### Task 11 · Read is denied again

```sql
SELECT * FROM lab_secrets;
```

*Run this statement as `alice`.*

> The database is expected to reject this statement.

**Expected.** authentication/permission denied: user 'alice' lacks SELECT on 'lab_secrets'.

---

### Task 12 · Clean up

```sql
DROP TABLE IF EXISTS lab_secrets;
```

**Expected.** DROP 1 object(s).

---

