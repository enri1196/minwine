# D912. M11: the current directory in the standard DLL search, and GetDllDirectory's last error, as observed

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1210
- **Superseded by:** —

The current directory joins minwine's standard DLL search order. It is
searched after System32 while no DLL directory is set, and after
`SetDllDirectoryW(NULL)`. It is left out while a DLL directory or "" is
set, and for every search restricted by `LOAD_LIBRARY_SEARCH_*` flags.
ntdll therefore keeps three states: default, "" and a directory.
`GetDllDirectoryW` sets the last error to 0 on every return it makes;
`GetDllDirectoryA` leaves it alone. This amends D908, whose other rules the
native run confirmed.

## Evidence

Native run 49848658812 of `tests/guest-progs/m11_dll_directory_probe.c`
(workflow m9-inherit-windows, Windows Server 2025 Datacenter
10.0.26100.33828, built from 1c8c47d8), filed unedited at
`docs/m11-evidence/dll-directory/run-49848658812/m11_dll_directory_probe/`.

Observed:

- A DLL only in the current directory loads from there with nothing set
  (`none-a cwd`) and after `SetDllDirectoryW(NULL)` (`null-a cwd`); not
  after `SetDllDirectoryW("")` (`empty-a fail 126`) nor with a directory
  set (`set-a dd`, the DLL directory's copy). The application
  directory's copy wins over the current directory's (`none-b app`).
- Every DLL-directory line matches D908: the DLL directory after the
  application directory, for LoadLibrary, static imports of a DLL loaded
  later, the delay-load thunk and `LdrLoadDll(NULL)`;
  `LOAD_LIBRARY_SEARCH_USER_DIRS` and `_DEFAULT_DIRS` find it,
  `_SYSTEM32` and `_APPLICATION_DIR` do not; a relative directory is
  completed against the current directory at load time (`rel-moved-c
  fail 126`); `SetDllDirectoryA` and a trailing backslash work.
- `GetDllDirectoryW`: the last error is 0 after every call, whatever it
  returned (`getW-none`, `getW-none-null ret=1`, `getW-set`,
  `getW-set-null`, `-exact`, `-one`, `getW-empty`, `getW-null`, `getW-rel`,
  ...). With none set and a NULL buffer it returns 1; too small, it returns
  the length plus one and stores an empty string (`text=empty`).
- `GetDllDirectoryA`: the string is returned whole and the last error is
  left as it was (`getA-set ... e=12345 text=same`).

Not shown by the run, and so labelled:

- **The current directory's rank against System32.** The run shows that
  it is searched, not where: no case put the same name in System32 and the
  current directory. minwine searches it after System32, the documented
  safe search order (application directory, System32, System, Windows,
  current directory, PATH). The 16-bit System directory, the Windows
  directory and PATH stay unsearched (D445, D908).
- **`GetDllDirectoryA`'s return value.** The probe printed `ret=40` rather
  than `len`, so the value differs from the W call's length for the same
  directory, though the string is complete. The directory was the runner's
  `D:\a\minwine\minwine\binary\m11dd-<pid>\dd`, 37 characters plus the
  pid's digits; the pid is not in the output, so the relation cannot be
  worked out (with a four-digit pid it would be the length minus one).
  minwine keeps returning the length; a later probe that prints the
  return against the length settles it.
- How kernelbase hands "" to ntdll (here an empty `UNICODE_STRING`;
  `LdrSetDllDirectory(NULL)` is NULL).

## Design

- **ntdll** (`dlldir.rs`): the state is `Default`, `Empty` or a
  directory. `LdrLoadDll` with no `DllPath` passes:
  - `Default`: `;<current directory>`;
  - a directory: the directory made absolute (as D908);
  - `Empty`: nothing, which is the standard order without the current
    directory.
- **The search path string**: entries before the first empty entry are
  searched after the application directory and before System32, as D908
  set; entries after it are searched after System32. This is minwine's own
  convention between ntdll and the loader (`runtime::modules::DllPath`).
  A Windows `DllPath` is a whole ordered list instead; a program passing
  its own with an empty entry would have the rest searched after System32.
  An entry that repeats the application directory or System32 is not read
  again.
- **The loader** uses the string only in the standard order (application
  directory and System32 both on). A search restricted by flags never
  carries one, since bit 0 of `DllPath` tells flags apart; API set hosts and
  known DLLs (`Search::SYSTEM32`) never use it.
- **Process start**: the executable's static imports are not searched in
  the current directory. The runtime loads them before ntdll's state
  exists, and minwine's initial directory is the executable's own (README),
  which the application directory already covers.
- **kernelbase**: `SetDllDirectoryW("")` passes an empty string,
  NULL passes NULL. `GetDllDirectoryW` sets the last error to 0 on success
  and on a too-small buffer. `GetDllDirectoryA` reads ntdll directly and
  leaves the last error alone.

## Tests

`m11_dll_directory` (self-checking, `oracle = no`) now checks the run's
rules: the current-directory cases, the application directory before it,
no flag search reaching it, and the last error of both Get calls. Host
tests: `runtime::modules::tests::the_current_directory_comes_after_system32`
and the `DllPath::parse` cases. Under minwine, the probe's output equals the
run's except the `getA-set` return, which prints `len` (see above).
