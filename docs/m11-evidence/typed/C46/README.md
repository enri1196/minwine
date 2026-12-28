# C46

Run 52373578846 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included.

- `m11_shlwapi_probe7`: `PathMatchSpecEx` and `PathMatchSpec` for 99 patterns and 14 names (`== patternsA`,
  `== patternsW`: each cell is the answer without a flag, with `PMSF_MULTIPLE`, with `PMSF_DONT_STRIP_SPACES`, with both,
  then after the stroke `PathMatchSpec`'s), flags that are none, texts that are none; counted searches; association strings
  of classes that lack something, by name, by key, by object and in bytes; what an enumeration without an entry writes;
  `ChrCmpIA`'s second byte; long lists in a stream; the path that a control without a font shows; predefined keys in place
  of an `HUSKEY`; `SHMessageBoxCheck` with every set of buttons. Both widths reach the end. The question "value in" asks
  for the wrong datum (4, not 6) and says nothing.
- `m11_b_p17_paths`, `m11_b_p17_paths_learn`: pass.
- `m11_b_p17_assoc_learn`: `size-a` and `app-name-file` fail. It ends at `Init` with 0xC0000005: the program takes the
  object's `IUnknown` for its `IQueryAssociations`, which is its own mistake.
- `m11_b_p17_strings_learn`: `str-n`, `str-ni` and `null-compare` fail; the lines "observe" have Windows' answers.
- `m11_b_p17_ui_learn`: `check-closed` and `check-type` fail. It ran into the time limit at `shell-box-owner`.
- `m11_b_p17_streams_learn`: `write-only` and the lines "fault" fail, as in run C40 (D1466).
- `m11_shlwapi_new_key`: all four lines fail.
- `m11_shlwapi_utf8`: texts 3 to 6 lose the letters after an incomplete character.
- `m11_shlwapi_races`: every line passes up to "the object after all that"; then two threads with one object end the
  program (0xC0000409 in 64 bits, 0xC0000005 in 32).

What follows from it is in the decisions that name this run.
