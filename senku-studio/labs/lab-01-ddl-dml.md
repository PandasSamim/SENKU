# Lab 01 · Data Definition and Manipulation

**Topic:** DDL / DML  
**Tasks:** 8

## Objectives

- Create and drop tables with the Data Definition Language.
- Load, change and remove rows with the Data Manipulation Language.
- Read the catalog through SHOW TABLES and DESCRIBE.

## Tasks

### Task 1 · List every table in the database

```sql
SHOW TABLES;
```

**Expected.** Four demo tables owned by admin: departments, students, courses and enrollments.

---

### Task 2 · Describe the students table

```sql
DESCRIBE students;
```

**Expected.** Five columns; student_id carries the primary key and dept_id references departments.

---

### Task 3 · Create a classroom table

```sql
DROP TABLE IF EXISTS lab_rooms;
CREATE TABLE lab_rooms (
    room_id INT PRIMARY KEY,
    building VARCHAR(40) NOT NULL,
    seats INT CHECK (seats > 0)
);
```

**Expected.** The scratch table lab_rooms is created with a key, a NOT NULL rule and a CHECK rule.

---

### Task 4 · Insert two rooms

```sql
INSERT INTO lab_rooms VALUES (1, 'North Wing', 40), (2, 'South Wing', 25);
```

**Expected.** INSERT 2 row(s).

---

### Task 5 · Update the seat count of room 1

```sql
UPDATE lab_rooms SET seats = 32 WHERE room_id = 1;
```

**Expected.** UPDATE 1 row(s).

---

### Task 6 · Delete room 2

```sql
DELETE FROM lab_rooms WHERE room_id = 2;
```

**Expected.** DELETE 1 row(s).

---

### Task 7 · Read the surviving row

```sql
SELECT * FROM lab_rooms;
```

**Expected.** One row: room 1, North Wing, 32 seats.

---

### Task 8 · Drop the scratch table

```sql
DROP TABLE IF EXISTS lab_rooms;
```

**Expected.** DROP 1 object(s); the database is back to the demo schema.

---

