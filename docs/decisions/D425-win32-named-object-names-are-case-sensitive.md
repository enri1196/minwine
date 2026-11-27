# D425. Win32 named-object names are case-sensitive

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** kernelbase's named-object functions no longer give
`OBJ_CASE_INSENSITIVE`, and they recognise the `Global\` and `Local\`
prefixes only in exactly that case. The functions are the `Create*`/`Open*`
functions of events, mutexes, semaphores, waitable timers and file mappings
(`sync::create_named`, `sync::open_named`).
- **Another case of the name** is a different name. Opening it fails with
  `ERROR_FILE_NOT_FOUND` when nothing has that exact name.
- **Another case of the prefix** (`LOCAL\x`, `local\x`, `GLOBAL\x`) is not a
  prefix. The name goes to the session directory as it is, and the NT layer
  answers `STATUS_OBJECT_PATH_NOT_FOUND`, Win32 `ERROR_PATH_NOT_FOUND`,
  because a session-directory name may not contain a backslash (D75).

This amends D75's "kernelbase always gives it". D75's NT-level rules stay:
names are case-sensitive unless `OBJ_CASE_INSENSITIVE` is given, and the
directory part (`\BaseNamedObjects\`) matches in any case. Those rules are
not observed natively here.

## Evidence

Native runs of `m9_launcher_probe` on Windows Server 2025, build
10.0.26100.33828:
- run r1 45891538951 (`docs/m9-evidence/launcher-probe-r1-windows`);
- run r2 45894988321 (`docs/m9-evidence/launcher-probe-r2-windows`),
  which separates the prefix from the name.

What a child process got for a mutex the launcher created as
`Local\mwlp-<pid>-mutex`:

| Name opened | Win32 error |
|---|---|
| the whole name in upper case | 3 |
| `LOCAL\` or `local\` with the exact name | 3 |
| `Local\` with the name in upper case | 2 |
| the bare name in upper case (mutex, event, section) | 2 |

Under minwine every one of these was found. The difference is checked by
`m9_launcher`'s `B2-case` check, which passes natively (run 45896115707,
`docs/m9-evidence/launcher-r1-windows`). Its native observation is
recorded in `docs/launcher-plan.md` §6.2.

## Consequences

- A program that relies on Windows treating two names differently by case
  now sees two objects, as on Windows.
- The family catalog's lookups (D273) follow automatically: they compare
  case-insensitively only when the caller asks.

## Rules out

- Folding the case of a Win32 object name in kernelbase.
- Accepting `Global\` or `Local\` in another case as a prefix.
