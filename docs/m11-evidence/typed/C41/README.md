# C41

Run 52348517945 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included.

What was asked, for shlwapi:

- `m11_shlwapi_probe`: every text function with its limits (sizes, `STRRET`, `wnsprintf`, comparing, paths, patterns,
  colours, GUIDs), NULL and bad pointers included.
- `m11_shlwapi_probe2`: shared memory, lists in a stream, connection points, associations. It ends with 0xC0000374 at
  "free while locked": Windows keeps the own process's shared memory in its heap.
- `m11_shlwapi_probe3`: dates, `HUSKEY`s, version, dialogs, more about paths.
- `m11_b_p17_*`: the existing tests. `assoc`, `paths`, `registry`, `strings` and `ui` pass in both widths. The `_learn`
  ones do not: their FAIL lines are expectations from Microsoft Learn that Windows refutes. `strings_learn` and
  `assoc_learn` end with an access violation where they pass a NULL that Windows does not take, `ui_learn` waits in a
  box that nobody closes.

The 32-bit probes end with their first fault: the frames of their handlers were not in the order that Windows asks for.
They were repaired and run again in C42.

What follows from it is in the decisions that name this run.
