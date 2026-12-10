# D781. M10: what Witcher 3's native run 48535403403 observed (amends D775, D776, D777, D778)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D784
- **Superseded by:** —

**Decision.** Native run 48535403403 of
`.github/workflows/m10-witcher-windows.yml` ran at 5501f83f on
windows-2025 (Windows 10.0.26100). Its files are in
`docs/m10-evidence/witcher3/run-48535403403/`. `m10_witcher_imports`
died with 0xC0000005 at `GetKeyboardLayoutNameA(NULL)`, so the lines
after that call are missing. Every recorded line that differs from what
minwine printed is fixed here, and the program now survives the fault.

## The NULL fault (amends D775)

On Windows, `GetKeyboardLayoutNameA(NULL)` faults on the buffer. minwine
returned FALSE with `ERROR_NOACCESS`. Now the A function writes the
buffer's first byte itself before asking the host, so a bad buffer faults
in the caller as an access violation it can catch, as minwine's other
functions do with bad pointers.

m10_witcher_imports runs its NULL-argument probes under SEH (built with
`-fms-extensions`). An access violation is printed and the program goes
on, so on Windows the lines after it now run. `GetKeyboardLayoutNameA(NULL)`
is a check: it must fault. stdout is unbuffered, so a process that dies
keeps every line it printed.

## KnownDLLs (amends D778)

D778 seeded each KnownDLLs value's data as the file name in lower case.
Windows spells them its own way: most are the value's name plus ".dll"
(`COMDLG32.dll`, `IMAGEHLP.dll`, `SHELL32.dll`, `kernel32.dll` for
`*kernel32`), `DifxApi` is `difxapi.dll`, and `PSAPI` is `PSAPI.DLL`.
The seed now carries Windows' spelling at registry level 14. A store
seeded at level 13 has the lower-case data replaced; a value a program
changed is kept (the `superseded` rule, D595).

Windows' key also lists WOW64 and x86-emulation DLLs (`wow64.dll`,
`wow64base.dll`, `wow64con.dll`, `wow64win.dll`, `_wow64cpu`, `xtajit*`).
minwine has no WOW64 and no emulation layer, and those files are not in
its System32, so they stay out of the key. The key lists exactly the
loader's KnownDLLs (D769).

## The MMCSS Games task (amends D778)

The run lists the Games task's values. They are Windows' defaults, not
the runner's: `Affinity` 0, `Background Only` "False", `Clock Rate`
10000, `GPU Priority` 8, `Priority` 2, `Scheduling Category` "Medium",
`SFIO Priority` "Normal". They are seeded at level 14. The other tasks'
values were not recorded and stay unseeded.

## Power (amends D778)

Windows answered `CurrentMhz` equal to `MaxMhz` on every processor.
minwine read the host's momentary rate. Now `CurrentMhz` is `MhzLimit`,
and minwine no longer reads `scaling_cur_freq` at each query. The check
compares relations only, never the values.

## Device notifications (amends D775)

Windows checks only the filter's device type. A window handle that is
not a window, flags 8, a handle filter with
`DEVICE_NOTIFY_ALL_INTERFACE_CLASSES`, and a 12-byte interface filter
all got a handle. A volume filter got NULL and `ERROR_INVALID_DATA`.
minwine now does the same. A NULL filter is `ERROR_INVALID_DATA` too;
that is inferred, since the run faulted before that probe. Each recorded
case is now a check. The second `UnregisterDeviceNotification` already
matched (FALSE, `ERROR_INVALID_HANDLE`).

## SHCreateDirectoryExW (amends D776)

- A success leaves the last error 0 (minwine left 183).
- An existing directory is 183, and a relative path and a NULL path are
  161, as minwine answered.
- Forward slashes are 3 (`ERROR_PATH_NOT_FOUND`) and nothing is made.
  Parents are found at backslashes only; minwine split at both and made
  the directory.

All three are checks now.

## The processors (amends D777)

- `RelationAll` gives packages, cores, modules, caches, NUMA nodes and
  the group, in that order of first occurrence (Windows printed
  `3 0 7 2 1 4`). minwine gave cores, nodes, caches, packages, the group,
  and no modules. Now `RELATION_ALL_ORDER` is Windows' order and includes
  the modules. That each relationship's records come together is
  inferred; a new observe line prints it.
- The caches are ordered by level first. Then by first processor and
  data, instruction, unified, which is inferred.
- An unknown relationship is error 31 (`ERROR_GEN_FAILURE`, from
  `STATUS_UNSUCCESSFUL`); minwine gave 87.
- `SetThreadSelectedCpuSets` with an id that is not a CPU set's is 813
  (`ERROR_CPU_SET_INVALID`); minwine gave 87.
- `SetThreadInformation(ThreadPowerThrottling)` with 8 bytes is 87;
  minwine gave 24.

The NUMA group count, the CPU-set ids, the core index and cfgmgr32's root
answers already matched. Every recorded difference is now a check;
relations only, never the runner's layout.

## Still to observe

The lines the fault hid: `GetLogicalProcessorInformationEx` with a NULL
length, and `RegisterDeviceNotificationW` with a NULL filter. Also
whether `RelationAll`'s records are contiguous, plus D779's and D780's
observe lines.

## Files

- `guest-dlls/user32/src/keyboard.rs`, `devnotify.rs`;
  `guest-dlls/shell32/src/mkdir.rs`; `guest-dlls/kernelbase/src/cpu.rs`.
- `crates/nt-layer/src/topology.rs` (and its tests), `info.rs`;
  `crates/sys/src/cpu.rs` (`current_khz` removed).
- `crates/registry/src/seed.rs` (level 14), `tests.rs`.
- `tests/guest-progs/m10_witcher_imports.c`, its conformance case and the
  workflow's comment.
