# D114. Seven kernel32 gaps move into M8b (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** D179
- **Superseded by:** —

Decided on 2026-10-28 at the user's request, from the corpus import table (see
`target/m8b/imports/`). The user can overturn any of these.

**Milestone-M4 functions still missing.** `ReadFileEx`, `WriteFileEx` and
`AddDllDirectory` are targeted at M4, which finished, so they are a defect in
M4's exit, not new scope. They are fixed inside M8b, as part of Task 19 (reached
corpus blockers), before Task 24. `ReadFileEx` and `WriteFileEx` complete through
a completion routine delivered as an APC on the calling thread. Task 19 checks
that the runtime's APC path supports this before coding, and records the
Windows completion semantics it implements. `AddDllDirectory` is implemented
through the loader's search list if it has one. If it does not, the function fails
closed with `ERROR_CALL_NOT_IMPLEMENTED` and is recorded as `partial`, and the
gap is closed by Task 19.

**`wontfix` functions the corpus imports.**

- `EnumSystemLocalesW` (imported by ninja and sqlite3) moves from `wontfix` to M8.
  It is an NLS function, and NLS is already M8. It is implemented as a documented
  subset: it enumerates the locales of the D107 accepted-locale contract, and that
  subset is recorded as `partial` with a test. Task 18 implements it. The
  `api/scope.txt` change is applied by Task 21, with this decision as its record.
- `FindFirstStreamW`, `FindNextStreamW` (imported by 7za) and `CancelIoEx` (imported
  by python) also move to M8b, implemented in Task 19. The user chose this on
  2026-10-28 over leaving them `wontfix`. Each is implemented to the Windows
  behaviour, and checked against the oracle where it is observable.
