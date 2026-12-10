# Lab 13 · Storage, Pages and B+Tree Indexing

**Topic:** Storage  
**Tasks:** 7

## Objectives

- Read the physical layer: pages, slots and heap chains.
- Inspect a live B+tree index.
- Compare the fill ratio of heap pages and index leaves.

## Tasks

### Task 1 · Read the page map

**Workspace action.** Open Storage & B+Tree and read the page map of the database.

**Expected.** Every table points at its first heap page and the free page list is shown.

---

### Task 2 · Inspect a slot

**Workspace action.** Select a slot in the page inspector and decode its row identifier and tuple.

**Expected.** The slot shows the row identifier, the tuple values and the live or deleted flag.

---

### Task 3 · Load the 300 row workload

**Workspace action.** Press Load 300-row workload to create orders_demo together with the B+tree index idx_orders_customer.

**Expected.** The page map grows and the index panel becomes selectable.

---

### Task 4 · Read the B+tree

**Workspace action.** Select idx_orders_customer and read the levels of the tree.

**Expected.** A root page, internal pages and leaf pages linked by sibling pointers.

---

### Task 5 · Compare the fill ratios

**Workspace action.** Compare the page fill ratio of the heap chain with the fill ratio of the index leaves.

**Expected.** The heap pages are nearly full while the leaves are split evenly.

---

### Task 6 · Read the physical layer from SQL

```sql
SELECT TABLE_NAME, FIRST_PAGE, ROW_COUNT FROM SYS_TABLES ORDER BY TABLE_NAME;
```

**Expected.** The first heap page and the row count of every table.

---

### Task 7 · Read the index catalog

```sql
SELECT INDEX_NAME, TABLE_NAME, KIND, MODE, COLUMNS FROM SYS_INDEXES ORDER BY INDEX_NAME;
```

**Expected.** The secondary btree index idx_students_dept on students(dept_id); after loading the workload, also idx_orders_customer.

---

