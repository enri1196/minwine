# D1197. M11: a custom action can add temporary rows to the open package (amends D923, D924)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `MsiViewModify` works with `MSIMODIFY_INSERT_TEMPORARY`, and
`MsiDatabaseOpenView` takes ``ALTER TABLE `table` HOLD`` and `FREE`. A
temporary row lives in the host's copy of the table until the package
closes, and every reader of that opening sees it: views, and the
actions of the install that has the package open. The file is never
written, so D924's read-only database stands for everything else.

**Why.** The Visual C++ 2005 redistributable carries Microsoft's
side-by-side merge module. Its custom action `SxsInstallCA` puts one row per
shared assembly into the Registry table, for the uninstall to find. It holds the
Registry table, opens `SELECT * FROM `Registry``, and inserts through that
view without executing it. Any error fails the install. This was read from the
custom action DLL inside BioShock's `vcredist_x86.exe`.

**The rules.**
- The row's fields go to the view's columns in order, and the rest are null.
- The row is refused, with `ERROR_FUNCTION_FAILED`, when its primary key is in
  the table (Learn), when a column that takes no null has none, when a value
  is of the wrong type, and when the view is over two tables (Learn) or none.
- An integer column takes a string of digits, and a string column an integer
  (inferred).
- `HOLD` and `FREE` do nothing, because the rows need no holding here.
- A database that a program opened read-only takes temporary rows too.
  Learn rules out modifying a read-only database, and no Windows run has been
  made: this is minwine's.
- Every other mode answers `ERROR_CALL_NOT_IMPLEMENTED` with a log line.
- `MsiGetLastErrorRecord` always answers 0, which Learn gives for no error to
  report. minwine keeps no error record.
- `MsiGetTargetPath` gives a Directory row's target path after `CostFinalize`:
  the same custom action asks it where each assembly's folder is.

**In the install.** After each DLL custom action, the engine forgets its copies of the
Registry and CreateFolder tables, so later actions read them again. The tables
that costing reads (Component, File, Feature, Directory) keep the rows they had.

**Limit.** A custom action DLL of the other width runs in its own
msiexec.exe over its own opening of the package (D1151). Its temporary rows
do not reach the install. Nothing known needs that.

**Protocol.** `MinwineMsi` gets operation `INSERT` (13) and the outcome
reason `REFUSED_ROW` (8), in `nt_types::msi`.
