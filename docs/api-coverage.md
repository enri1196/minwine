# API coverage

The question this answers: *of every Windows API known to exist, which ones
do we implement, which milestone owns each of the rest, and which ones do
real programs need first?*

## The three references

1. **The known universe**, in `api/reference/`, generated from pinned
   upstream sources (see `api/reference/SOURCES.md`):
   - every x86-64 export of 1,169 DLLs (98,883 functions and data exports);
   - every NT syscall name (506 overall, 489 in 10.0.26100, D596).
2. **The plan**, in `api/scope.txt`, maintained by hand:
   - a **tier** for each DLL: `core` (the plan's M0 to M8 scope), `later`
     (scheduled after M9), or `out`;
   - a **target** for each function, assigned by glob rules: `M0`..`M11`
     (the whole milestone ladder, D100), `later`, `wontfix`, or `host` (an API set contract takes its host DLL's
     target). A function no rule matches is **unplanned**.
3. **Reality**, derived and never hand-entered:
   - `guest-dlls/*/exports.def` lists what our DLLs export, and is checked
     against the built binaries;
   - `api/status.txt` gives the status of each direct export.

## Status values

| status | meaning |
|---|---|
| `missing` | Not exported by our DLL. Derived automatically. At runtime a static import of it binds to a logging thunk that fails visibly (plan M4, D89). |
| `stub` | Exported, but fails closed (for example `STATUS_NOT_IMPLEMENTED`). |
| `partial` | Works for a documented subset. Say which in a comment. |
| `implemented` | Complete for our scope, with no automated test yet. |
| `tested` | Complete and covered by the tests listed in `tests=`. **Only this counts as done.** |

Forwarders (kernel32 → kernelbase) and API set contracts
(`api-ms-win-crt-stdio-l1-1-0` → ucrtbase) take the status of their
target, so each function is implemented and tracked once.

## Commands

```sh
cargo xtask api-status                       # summary table per DLL (core and later tiers)
cargo xtask api-status --write               # regenerate api/STATUS.md and docs/m9-api-scope.tsv (committed)
cargo xtask api-status --check               # consistency
cargo xtask api-status --strict              # also fail on any unplanned core-tier function; CI runs this

# Work lists
cargo xtask api-status --list ntdll.dll --target M3 --status missing
cargo xtask api-status --list 'kernel32.dll' --status stub

# Real programs: per-program import coverage + the most-needed missing functions
cargo xtask api-status --corpus tests/corpus/bin --top 50
```

`--check` fails when:

- a direct export has no `api/status.txt` entry, or an entry refers to
  something we don't export;
- an export name is not in the reference list for that DLL (usually a
  typo). DLLs with no reference list must be declared with `noref`; a real
  export the generated list lacks is added with `ref <dll> <name>` in
  `api/scope.txt`, citing the program that imports it (D120); minwine's
  private exports, named `minwine_*`, need no reference name and count in
  no coverage figure (D687);
- `tested` lists no tests;
- a forwarder points to a DLL that isn't ours;
- an `nt-types` syscall is not a real syscall of the target build;
- a `tier` pattern matches nothing;
- `api/apiset.txt` has a malformed line or lists a contract twice;
- a `tests=` reference of `api/status.txt` or `docs/m9-private-bridges.tsv`
  names no test (D828): `conformance:<case>` must be a directory under
  `tests/conformance/`, and `<crate>::<path>` a module or function of a
  workspace crate (followed through its `mod` declarations) or one of its
  integration tests;
- an ntdll `Zw` export's status differs from its `Nt` form's (D828; the
  documented exceptions are `ZwAlertThread` and `ZwTestAlert`, D246);
- `docs/abi.md`'s syscall table differs from `nt_types::SYSCALLS` (D828;
  retired numbers stay as `reserved` rows);
- the M9 ledger generator fails, or `docs/m9-api-scope.tsv` differs from
  what it makes now (D828);
- `api/STATUS.md` is out of date.

`--strict` (CI) also fails when:

- a core-tier export has no target (*unplanned*);
- a core-tier export targets a finished milestone (up to the last finished
  one, `conformance::IMPLEMENTED`, now M8) but is still `missing`. Implement it or move it with an explicit
  rule; a `stub` with its reason is an explicit state and passes (D100).

## How it drives the work

1. **Plan coverage.** *Unplanned* in the core tier is zero, and `--strict`
   runs in CI (M1, D25). Nothing known is forgotten: every function has a
   milestone or an explicit `later` or `wontfix`. New core-tier names need
   a rule before CI passes.
2. **Milestone exit.** A milestone is done when everything targeting it is
   `tested`, or explicitly moved; `--strict` refuses missing functions of a
   finished milestone. `api/STATUS.md` has a per-milestone table for the
   core and the later tier.
3. **Priority within a milestone.** Use `--corpus`: implement first what
   blocks the most corpus programs. The loader's logging thunks (M4) give
   the same answer at runtime, including `GetProcAddress` lookups that
   static imports miss.

## Adding a function

1. Implement it in the right guest DLL crate. Add it to that crate's
   `exports.def`, or add a forwarder line there.
2. Add `<dll> <name> <status> [tests=...]` to `api/status.txt`.
3. If the plan rules don't already give it the right target, adjust
   `api/scope.txt`.
4. Run `cargo xtask api-status --write && cargo xtask api-status --check`.

## Open items

- Add export dumps of `kernelbase.dll` and `msvcp140.dll` (see SOURCES.md).
- Optionally diff the reference against a real 10.0.26100 export dump, to
  mark functions that don't exist in the target build.

Task 21 phase 2 (D181) applies individually approved exact-name P1-P11 scope
exceptions and restores the seven D122 msvcrt targets. The extra report class
for genuinely retained missing APIs is still awaiting the user's choice;
`api/status.txt` retains its existing vocabulary. Phase-1 classification notes
remain frozen. A passing bounded subset case supports `partial`, not automatic
promotion to `tested`; the new resource/version/UCRT comments name remaining
behavior. Self-checking cases assert explicit documented/subset contracts; the
independent k32_resources oracle case subsequently received Wine 11.21 goldens
in D182, superseding D181's unavailable socket-bound capture. D196 revalidates
both cases without altering those goldens or treating the subset as complete.
IMPLEMENTED remains 7.

## M9 ownership ledger (M9 Task 01, D224)

`docs/m9-api-scope.tsv` assigns each tracked export of the core and later tiers,
the `noref` implementation DLLs and the M9 private bridges to an owner task, a
disposition and a family. It is generated, not hand-edited: the rules are
`docs/m9-scope-rules.tsv` (first match wins) and the generator is
`docs/m9-ledger.awk`. The private bridges, which have no export, are
`docs/m9-private-bridges.tsv` (bridge, owner, status, decisions, tests, scope).
Since Task 47 (D828) `cargo xtask api-status --write` writes the ledger and
`--check` compares it; by hand the recipe is:

```sh
cargo xtask api-status --list '*' > target/m9/task-47/rows.tsv
{ printf 'dll\tname\ttier\ttarget\tstatus\towner\tdisposition\tfamily\trule\n';
  awk -v rules=docs/m9-scope-rules.tsv -v scope=api/scope.txt -v status=api/status.txt \
      -v bridges=docs/m9-private-bridges.tsv \
      -f docs/m9-ledger.awk target/m9/task-47/rows.tsv | LC_ALL=C sort; } \
  > docs/m9-api-scope.tsv
```

The generator exits 1 on an unowned row, on an M9-target row that only a post-M9
rule matches, on an owner that conflicts with the coverage target, on a row
listed twice, on a row better than `missing` with a `later` or `unplanned`
target left to the `post-tracked` catch-all, on two different task owners
matching one row without a `#shadow` line in the rules file, on an unused
`#shadow` line and on a rule that owns no row (D828). The ledger
does not change any target or status: `api/scope.txt` targets change only through
the decisions and task reconciliation recorded in `docs/m9-implementation-tasks.md`.

Task 47 (D828) closed the ledger: every M9-bounded row with evidence has an
M9 `plan` line in `api/scope.txt`; the 14 missing ones stay `later` and,
with the 22 kept `wontfix` rows, the partial M9 rows and the private
bridges, are listed in `docs/m9-release-exceptions.md`.
