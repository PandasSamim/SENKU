# SenkuDB Practical Workbook

Fourteen practicals that drive the native SenkuStudio workspace. Every SQL task runs against the live in-process database; the tool tasks are performed in the matching workspace view.

| # | Lab | Topic | Tasks |
| --: | ---- | ----- | -----: |
| 01 | [Data Definition and Manipulation](lab-01-ddl-dml.md) | DDL / DML | 8 |
| 02 | [Constraints and Referential Integrity](lab-02-constraints.md) | Integrity | 9 |
| 03 | [Joins Across Relations](lab-03-joins.md) | Joins | 8 |
| 04 | [Aggregation and Grouping](lab-04-aggregation.md) | Aggregation | 8 |
| 05 | [Subqueries and Set Operations](lab-05-subqueries.md) | Subqueries | 10 |
| 06 | [Views and Derived Relations](lab-06-views.md) | Views | 7 |
| 07 | [Indexes and Access Paths](lab-07-indexes.md) | Indexes | 6 |
| 08 | [Transactions and Atomicity](lab-08-transactions.md) | Transactions | 10 |
| 09 | [Users, Roles and Privileges](lab-09-privileges.md) | Security | 12 |
| 10 | [ER Design to Relational Schema](lab-10-er-design.md) | ER modelling | 7 |
| 11 | [Normalization and Functional Dependencies](lab-11-normalization.md) | Normalization | 6 |
| 12 | [Relational Algebra and Calculus](lab-12-relational-algebra.md) | RA / RC | 7 |
| 13 | [Storage, Pages and B+Tree Indexing](lab-13-storage.md) | Storage | 7 |
| 14 | [CSV and Excel Data Bridge](lab-14-spreadsheet-bridge.md) | Data bridge | 6 |

## How to work through a lab

1. Open the **Workbook** view in the left rail and pick a lab.
2. Read the objective, then run the task with the **Run** button.
3. Compare the result grid with the *Expected* line of the task.
4. Use **Run lab** to replay every task of the lab in order.

## Demo accounts

- `admin` / `admin` — database administrator, owner of every demo object.
- `alice` / `alice` — standard user with SELECT on the five demo relations.

The workbook statements are published from `senku-studio/src/workbook.rs`; regenerate the pages with `cargo run -p senku-studio --example generate_workbook`.
