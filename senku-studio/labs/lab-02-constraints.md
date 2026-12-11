# Lab 02 · Constraints and Referential Integrity

**Topic:** Integrity  
**Tasks:** 9

## Objectives

- Apply entity, domain and referential integrity rules.
- Read the declared constraints from the system catalog.
- Observe how referential actions clean up dependent rows.

## Tasks

### Task 1 · Create a supplier table with domain rules

```sql
DROP TABLE IF EXISTS lab_suppliers;
CREATE TABLE lab_suppliers (
    supplier_id INT PRIMARY KEY,
    name VARCHAR(40) NOT NULL,
    country VARCHAR(2) UNIQUE,
    rating INT CHECK (rating BETWEEN 1 AND 5)
);
```

**Expected.** The scratch table lab_suppliers is created with four integrity rules.

---

### Task 2 · Insert a valid supplier

```sql
INSERT INTO lab_suppliers VALUES (1, 'Acme Ltd', 'US', 4);
```

**Expected.** INSERT 1 row(s).

---

### Task 3 · A duplicate primary key is rejected

```sql
INSERT INTO lab_suppliers VALUES (1, 'Acme Ltd', 'DE', 3);
```

> The database is expected to reject this statement.

**Expected.** constraint violation: duplicate key for lab_suppliers_pk on 'lab_suppliers'.

---

### Task 4 · NOT NULL is enforced

```sql
INSERT INTO lab_suppliers VALUES (2, NULL, 'DE', 3);
```

> The database is expected to reject this statement.

**Expected.** constraint violation: column 'name' on 'lab_suppliers' may not be NULL.

---

### Task 5 · CHECK bounds the rating

```sql
INSERT INTO lab_suppliers VALUES (2, 'Globex', 'DE', 9);
```

> The database is expected to reject this statement.

**Expected.** constraint violation: CHECK lab_suppliers_rating_check failed on 'lab_suppliers'.

---

### Task 6 · A foreign key must match a parent row

```sql
DROP TABLE IF EXISTS lab_parts;
CREATE TABLE lab_parts (
    part_id INT PRIMARY KEY,
    supplier_id INT REFERENCES lab_suppliers(supplier_id) ON DELETE CASCADE,
    label VARCHAR(30) NOT NULL
);
INSERT INTO lab_parts VALUES (1, 99, 'Bolt');
```

> The database is expected to reject this statement.

**Expected.** constraint violation: foreign key lab_parts_fk_supplier_id on 'lab_parts' has no matching row in 'lab_suppliers'.

---

### Task 7 · A matching child row is accepted

```sql
INSERT INTO lab_parts VALUES (1, 1, 'Bolt');
```

**Expected.** INSERT 1 row(s).

---

### Task 8 · Read the catalog of constraints

```sql
SELECT CONSTRAINT_NAME, TABLE_NAME, KIND, COLUMNS, REF_TABLE FROM SYS_CONSTRAINTS WHERE TABLE_NAME = 'lab_parts';
```

**Expected.** The primary key of lab_parts and the foreign key that points at lab_suppliers.

---

### Task 9 · Delete the parent row and watch the cascade

```sql
DELETE FROM lab_suppliers WHERE supplier_id = 1;
```

**Expected.** DELETE 1 row(s); the child row disappears with ON DELETE CASCADE.

---

