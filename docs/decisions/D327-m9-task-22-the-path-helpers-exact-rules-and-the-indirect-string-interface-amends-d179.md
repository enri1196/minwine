# D327. M9 Task 22: the path helpers' exact rules, and the indirect-string interface (amends D179)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D1450
- **Superseded by:** —

**Decision.** shlwapi's `Path*` helpers and the `PathCch*` functions are
the pure rules of `crates/shell` (`legacy.rs`, `cch.rs`), which reproduce
every line of native run r2's path families: 4,174 legacy lines (A and W)
and 8,399 `PathCch` lines, results, HRESULTs and buffers alike, including
the units each function writes past the terminator
(`crates/shell/tests/evidence.rs` replays the filed run,
`docs/m9-evidence/task22-shell-probe-r2-windows/`). kernelbase and shlwapi
call them over the guest's own buffer, in place. This replaces D179's
`PathCchSkipRoot` root rule, which did not model device prefixes: D179 is
amended for that one function.

**The rules worth naming** (each measured in r1 or r2):

- Roots: `X:` and `X:\`, `\`, `\\server\share\`, and behind `\\?\` a
  drive, `UNC\server\share\` or `Volume{GUID}\`. `\\.\` is a UNC root
  whose server is `.`. The A helpers know nothing of `\\?\`: such a path
  has no root, is not UNC, has no drive, and is canonicalized as written.
- Canonicalization (`PathCanonicalize` is `PathCchCanonicalize` into
  `MAX_PATH` units): `.` and `..` components go, `..` with the component
  before it (a relative path that loses its first component keeps the
  separator, `a\..\b` is `\b`), the last component loses its trailing
  dots, `X:name` is relative but a bare `X:` gains its `\` (when it fits),
  `\\?\X:` and `\\?\UNC\` lose their prefix, an empty result is `\`;
  `ALLOW_LONG_PATHS` builds behind `\\?\` and drops the prefix when the
  result fits `MAX_PATH`, `ENSURE_TRAILING_SLASH` canonicalizes as if a
  `\` followed (so the last component keeps its dots), `CANONICALIZE_SLASHES`
  also drops empty components except right after a `.`, and
  `ENSURE_IS_EXTENDED_LENGTH_PATH` keeps trailing dots.
- `PathCombine`: an absolute `more` replaces the path; a `more` starting
  with one `\` joins the path's root (drive or UNC share) and fails when
  the path is relative; `PathAppend` reads that `\` as relative. The A
  `PathCombine` refuses a part of `MAX_PATH` units or more before writing.
- Sizes: each `PathCch*` function checks `cch` its own way (some take
  `cch` above `PATHCCH_MAX_CCH`, `PathCchStripPrefix` needs no terminator
  inside it, `PathCchRemoveFileSpec` fails when the root or the cut falls
  outside it, `PathCchRemoveExtension` refuses a path of `MAX_PATH` units
  or more); `STRSAFE_E_INSUFFICIENT_BUFFER` versus
  `HRESULT_FROM_WIN32(ERROR_FILENAME_EXCED_RANGE)` as measured;
  `PathCchCombineEx` with `ALLOW_LONG_PATHS` first tries without it.

**Ownership.** The A and W helpers write the caller's buffer only; nothing
is allocated except where Windows allocates (`PathAllocCombine` and
`PathAllocCanonicalize` are not Task 22's rows and are not added).
`PathCchAppend` and the in-place forms copy the path to the process heap
first, since the output is the input.

**Indirect strings.** `crates/shell/src/indirect.rs` splits the
`@file,-id[;comment]` form (`Literal`, `Resource { file, id, rest }`,
`Package`, `Malformed`); it finds nothing and loads nothing. Task 41 owns
`SHLoadIndirectString` and the language-aware resource lookup, and builds
on this split instead of writing its own; the known-folder table's
localized names (`LocalizedName`), which are in this form, are not used
by Task 22.

**Rules out.** A second canonicalizer for the legacy helpers; reading
guest strings into fixed host buffers that would truncate what Windows
reads whole.
