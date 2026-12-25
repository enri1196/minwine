# D923. MSI SQL is parsed on the host by sqlparser 0.64.0 and evaluated over msi-package's tables

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D1197
- **Superseded by:** —

**Decision.** The Windows Installer SQL that `msi.dll`'s views run (slice 3c of D921) is parsed on the host by the `sqlparser` crate, version 0.64.0, pinned `=0.64.0` with `default-features = false, features = ["std"]`. `crates/msi-package` uses it in a new module, `query`, which accepts the SELECT form Microsoft documents and refuses everything else. The module evaluates the parsed query itself over the tables `msi-package` already reads: it does the joins, the WHERE operations, DISTINCT and ORDER BY. The `msi` crate's own query builder (`msi::Select`, `msi::Expr`) is not used. The user asked on 2026-12-15 that minwine not write its own SQL parser and that a crate be found first. On the same day the user agreed to record `sqlparser` and start 3c.

**Why sqlparser.**
- It is the most widely used SQL parser in Rust (Apache DataFusion's), under Apache-2.0. Its own code has no `unsafe`: its manifest sets `unsafe_code = "forbid"`, and its `src/` contains the word nowhere.
- With the default features off, its only dependency is `log`, which `Cargo.lock` already holds (0.4.34). The default features `std` and `recursive-protection` would add the `recursive` crate and its stack-growing `stacker` code. minwine turns `recursive-protection` off and limits depth with the parser's own recursion limit instead.
- A probe on 2026-12-15 parsed every MSI query form with `GenericDialect`: backtick identifiers, bare names, `?` markers, comma joins with `Table`.`Column` names, ORDER BY on several columns, DISTINCT, IS NULL and IS NOT NULL, parentheses, the `_Columns` table and negative integers. The dialect is `GenericDialect` and not `MySqlDialect`, because MySQL's string escapes would read the backslashes in Windows paths as escapes. Microsoft's documentation of MSI SQL says that its strings have no escapes.

**Why the host.** D682 allows a global allocator only in bcrypt. Every guest DLL that uses `alloc` does so through an explicit allocator. `sqlparser` builds its tree with the global allocator, so it cannot run in `msi.dll`. The host already serves the package's tables (D921, `MinwineMsi`). So a view is prepared, executed and fetched on the host, and the guest sees the result rows.

**Why not `msi::Select`.** That builder exists, but it fits MSI SQL poorly:
- A join's columns are named after the joined tables, and a join of a join is named after a table with an empty name. A three-table query then names its columns `.Table.Column`.
- An unqualified column name in a join is not resolved, even where only one table has that column.
- It has no ORDER BY and no DISTINCT, and its errors are `io::Error` text rather than the MSI error codes a view must return.
- Its `Value` order ranks strings and integers against each other, but MSI SQL compares strings only with `=` and `<>`.

The query module therefore evaluates the parsed tree directly. It is a small evaluator over rows that `msi-package` already holds. It adds no new parser.

**The SQL accepted.** These rules are from Microsoft's "SQL Syntax" page for Windows Installer:
- `SELECT [DISTINCT] {column-list} FROM {table-list} [WHERE {operation-list}] [ORDER BY {column-list}]`. The column list is `*` or names. The table list is comma-separated.
- A name may be in backticks and may be qualified as `table.column`. Table and column names are case-sensitive; keywords are not.
- The WHERE operations allowed are these, grouped with AND, OR and parentheses:
  - `column = column`, which is how a join is written;
  - `column op constant` and `column op ?`, with op one of `=`, `<>`, `>`, `<`, `>=`, `<=`;
  - `column IS NULL` and `column IS NOT NULL`.
- Strings compare only with `=` and `<>`. Another operator on a string is a bad query.
- A constant is an integer or a string in single quotes. A string has no escapes.
- At most 32 expressions in a WHERE clause.
- Only inner joins.
- ORDER BY on a string column groups equal strings together. Microsoft says the order of the groups is undefined. minwine puts them in the order each string first appears in the joined rows (inferred). Integers sort ascending, with null first (inferred).

The rules below are minwine's own choices or inferences, marked in the code:
- A comparison with a null value is false, so null is tested only by IS NULL (inferred from "Object value comparisons are limited to IS NULL").
- A `column = column` operation that names two columns of one table compares them as values. Microsoft's page shows it only between tables.
- Circular joins are documented as not supported. minwine evaluates them as an ordinary filter rather than refusing them (inferred: nothing checks that they fail).

Everything else is refused as a bad query: other statements, functions, JOIN keywords, LIKE, arithmetic, aliases, subqueries, LIMIT and literals in the column list. The guest answers that with `ERROR_BAD_QUERY_SYNTAX`. Writes (INSERT, UPDATE, DELETE, CREATE, ALTER, DROP) are not part of slice 3c (D924).

**Consequences.**
- `Cargo.toml` gets the workspace dependency, and `docs/dependencies.md` gets section 1j. `crates/msi-package` is the only consumer. No guest crate depends on it.
- `nt_types::msi` gets the view operations, and `docs/abi.md` describes them (D924).
- The module is host-tested. Its tests cover each accepted form, each refusal, a three-table join, a parameter count that does not match and the WHERE limit.

**Rules out.**
- A hand-written SQL lexer or parser, in the guest or on the host.
- Running `sqlparser` in a guest DLL, or adding a global allocator to `msi.dll` for it.
- Accepting a query outside the documented form and guessing what it means.
