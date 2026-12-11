# Lab 08 · Transactions and Atomicity

**Topic:** Transactions  
**Tasks:** 10

## Objectives

- Open, commit and roll back an explicit transaction.
- Observe the uncommitted state from inside the transaction.
- Prove that a rollback undoes every change of the transaction.

## Tasks

### Task 1 · Create a ledger table

```sql
DROP TABLE IF EXISTS lab_ledger;
CREATE TABLE lab_ledger (
    entry_id INT PRIMARY KEY,
    note VARCHAR(40),
    amount INT
);
```

**Expected.** The scratch table lab_ledger is created.

---

### Task 2 · Begin a transaction

```sql
BEGIN TRANSACTION;
```

**Expected.** BEGIN: the transaction is now open.

---

### Task 3 · Insert a row inside the transaction

```sql
INSERT INTO lab_ledger VALUES (1, 'opening', 100);
```

**Expected.** INSERT 1 row(s), still uncommitted.

---

### Task 4 · Update the row inside the transaction

```sql
UPDATE lab_ledger SET amount = 250 WHERE entry_id = 1;
```

**Expected.** UPDATE 1 row(s), still uncommitted.

---

### Task 5 · Read the uncommitted state

```sql
SELECT * FROM lab_ledger;
```

**Expected.** One row with the amount 250.

---

### Task 6 · Roll the transaction back

```sql
ROLLBACK;
```

**Expected.** ROLLBACK: the database returns to the state before the transaction.

---

### Task 7 · Verify the rollback

```sql
SELECT * FROM lab_ledger;
```

**Expected.** No rows: the insert and the update were both undone.

---

### Task 8 · Commit a change

```sql
BEGIN TRANSACTION;
INSERT INTO lab_ledger VALUES (2, 'salary', 500);
COMMIT;
```

**Expected.** BEGIN, INSERT 1 row(s) and COMMIT: the row is durable.

---

### Task 9 · Verify the commit

```sql
SELECT * FROM lab_ledger;
```

**Expected.** One row: entry 2, salary, 500.

---

### Task 10 · Clean up

```sql
DROP TABLE IF EXISTS lab_ledger;
```

**Expected.** DROP 1 object(s).

---

