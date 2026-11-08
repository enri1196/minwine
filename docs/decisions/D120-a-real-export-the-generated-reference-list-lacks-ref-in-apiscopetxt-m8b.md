# D120. A real export the generated reference list lacks: `ref` in `api/scope.txt` (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Proposed on 2026-10-28 by the Task 07 session; approved by the user on 2026-10-28.

`api/reference/exports-x64.tsv` is the union of mingw-w64's x64 import
libraries, so it lacks an export that mingw's own CRT provides and its import
library therefore leaves out. `msvcrt.dll`'s `_onexit` is one: Windows'
msvcrt.dll exports it, and the corpus programs 7za.exe, lua54.exe, lua54.dll
and lz4.exe import it (`target/m8b/imports/msvcrt-users.txt`), so Task 07
exports it, and `api-status --check` rejects it as "not in the reference list".

- **Rule.** `ref <dll> <name>` in `api/scope.txt` adds one name to that DLL's
  reference list. A comment above it names a program that imports the name, or
  other evidence that the real DLL exports it. It is not for typos or for names
  of our own invention.
- **Limits.** `ref` only adds a name to a DLL that has a list (a DLL without one
  stays `noref`), and a name already in the list is an error, so a later
  regeneration that gains the name shows the rule is no longer needed. The
  generated list is not edited by hand (`api/reference/SOURCES.md`).
- **Now.** Two rules: `ref msvcrt.dll _onexit`, and (Task 08, same evidence:
  lua54.dll imports it) `ref msvcrt.dll tmpfile`.
