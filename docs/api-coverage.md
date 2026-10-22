# API coverage

The question this answers: *of every Windows API known to exist, which ones
do we implement, which milestone owns each of the rest, and which ones do
real programs need first?*

## The three references

1. **The known universe**, in `api/reference/`, generated from pinned
   upstream sources (see `api/reference/SOURCES.md`):
   - every x86-64 export of 1,169 DLLs (98,883 functions and data exports);
   - every NT syscall name (506 overall, 473 in 10.0.19045).
2. **The plan**, in `api/scope.txt`, maintained by hand:
   - a **tier** for each DLL: `core` (the plan's M0 to M8 scope), `later`
     (scheduled after M9), or `out`;
   - a **target** for each function, assigned by glob rules: `M0`..`M9`,
     `later`, `wontfix`, or `host` (an API set contract takes its host DLL's
     target). A function no rule matches is **unplanned**.
3. **Reality**, derived and never hand-entered:
   - `guest-dlls/*/exports.def` lists what our DLLs export, and is checked
     against the built binaries;
   - `api/status.txt` gives the status of each direct export.

## Status values

| status | meaning |
|---|---|
| `missing` | Not exported by our DLL. Derived automatically. At runtime a static import of it binds to a fail-closed thunk (plan M4). |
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
cargo xtask api-status --write               # regenerate api/STATUS.md (committed)
cargo xtask api-status --check               # consistency; CI runs this
cargo xtask api-status --strict              # also fail on any unplanned core-tier function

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
  typo). DLLs with no reference list must be declared with `noref`;
- `tested` lists no tests;
- a forwarder points to a DLL that isn't ours;
- an `nt-types` syscall is not a real syscall of the target build;
- a `tier` or `apiset` pattern matches nothing;
- `api/STATUS.md` is out of date.

## How it drives the work

1. **Plan coverage.** Shrink *unplanned* in the core tier to zero by adding
   `plan` rules, then turn on `--strict` in CI. Nothing known is then
   forgotten: every function has a milestone or an explicit `later` or
   `wontfix`.
2. **Milestone exit.** A milestone is done when everything targeting it is
   `tested`, or explicitly moved. `api/STATUS.md` has a per-milestone table.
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

- Replace the approximate `api/apiset.txt` with a dump of `apisetschema.dll`
  from a real Windows 10 22H2 install (needed by the M1 loader).
- Add export dumps of `kernelbase.dll` and `msvcp140.dll` (see SOURCES.md).
- Optionally diff the reference against a real 10.0.19045 export dump, to
  mark functions that don't exist in the target build.
- Assign targets to the remaining unplanned core functions.
