# D1210. M11: the directories of `PATH` end the standard DLL search (amends D445, D908, D912)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** A DLL named without a path, and without `LOAD_LIBRARY_SEARCH_*` flags, is
searched in the directories of the process's `PATH` after every other place. ntdll adds
them to the search path string it passes with `LdrLoadDll` (D912):

| `SetDllDirectory` | the string |
|---|---|
| never, or NULL | `;<current directory>;<PATH>` |
| a directory | `<directory>;;<PATH>` |
| `""` | `;<PATH>` |

- `PATH` is read at each load, so a program that changes it changes the search.
- The loader is unchanged: what follows the first empty entry comes after System32, and
  entries that are not drive-absolute, and repeats, are left out.
- The string holds at most 32766 units. A longer `PATH` loses the entries at its end
  that do not fit.
- The static imports of a DLL loaded that way, and delay loads, are searched the same
  way.

**Basis.** Microsoft documents the order for desktop programs: the application's
directory, the system directory, the Windows directory, the current directory, then the
directories of `PATH`; `SetDllDirectory` changes only the current directory's part of it.
No Windows run of ours has shown it: the probe of run 49848658812 did not look at `PATH`.
`m11_dll_directory` checks the documented order.

**Context.** minwine never searched `PATH` for a DLL. Steam's old games find `Steam.dll`
that way (D1184).

**Not done.**

- The program's own static imports at its start are not searched in `PATH`, nor in the
  current directory: ntdll does not run yet when they are loaded.
- `LOAD_WITH_ALTERED_SEARCH_PATH` (D957) still ends at System32.
- The Windows directory has no place of its own. A `PATH` that names it covers it, after
  the current directory instead of before.
