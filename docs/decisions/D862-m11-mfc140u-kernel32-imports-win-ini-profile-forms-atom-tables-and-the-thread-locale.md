# D862. M11: mfc140u's KERNEL32 imports: the win.ini profile forms, atom tables and the thread locale

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** kernel32 gains the seven KERNEL32 functions Microsoft's
`mfc140u.dll` (D859) imports that minwine lacked, and the forms that share
their code: the win.ini profile functions (`GetProfileInt`,
`GetProfileString`, `GetProfileSection`, `WriteProfileString`,
`WriteProfileSection`, A and W), the local and global atom functions
(`AddAtom`, `FindAtom`, `DeleteAtom`, `GetAtomName` and their `Global`
forms, A and W) and `GetThreadLocale`/`SetThreadLocale`. The profile
functions are the private-profile ones (D740, D798) with a NULL file name,
which they already resolve to `win.ini` in the Windows directory. The atom
functions are kernel32 Rust code over a new private window-bridge
operation, `ATOM` (120), whose global table is the window atom table D378
made for window property names, so `GetProp` by an atom `GlobalAddAtom`
returned finds the property. The thread locale is the TEB's
`CurrentLocale` field (x64 offset 0x108), which the loader sets to 0x409
for every thread.

## Context

The Last of Us Part I loads `mfc140u.dll` from the user's Visual C++
redistributable (D859). Run r22 stops at `kernel32.dll!GetProfileIntW is
not implemented`; `docs/m11-evidence/vc-redist/mfc140u-missing-imports.tsv`
lists its seven missing KERNEL32 imports: `GetProfileIntW`,
`GlobalAddAtomW`, `GlobalDeleteAtom`, `GlobalFindAtomW`,
`GlobalGetAtomNameW`, `GetAtomNameW` and `GetThreadLocale`.

## Exports

kernel32 exports the atom and win.ini profile functions as its own code
(plain `Name` lines, D860: on Windows they are kernel32 code too).
`GetThreadLocale` and `SetThreadLocale` are kernelbase code and kernel32
forwards them (`Name = k32_Name`, D860), as Windows' kernel32 does through
`api-ms-win-core-localization-l1-2-0`. No syscall number, NT call or
ntdll export is added: `NtAddAtom` and the `Rtl*AtomTable*` functions stay
missing until a program needs them.

## The win.ini profile functions

`GetProfileXxx(section, ...)` is `GetPrivateProfileXxx(section, ..., NULL)`
and `WriteProfileXxx` likewise, per the Learn pages (the "win.ini" forms
exist for 16-bit compatibility and read the same file). As for the private
forms, `IniFileMapping` is not consulted (the `profile-ini-mapping` limit of
D740); a missing file or key gives the default. `WriteProfileSection`
replaces the section's keys, as Learn documents; Wine 10 kept the old
keys under the oracle, and minwine follows Learn.

## Atom tables

Documented (Learn: About Atom Tables, GlobalAddAtomW, AddAtomW,
DeleteAtom, GetAtomNameW, MAKEINTATOM):

- integer atoms are 0x0001 to 0xBFFF; string atoms 0xC000 to 0xFFFF;
- a string `#1234` names the integer atom 1234; `#0` and `#` with a value
  of 0xC000 or more fail; `MAKEINTATOM(n)` passes the atom itself;
- names compare case-insensitively and keep the case of the first add;
  a name is at most 255 characters;
- every add of a string atom counts a reference and every delete drops
  one; the atom goes away at zero. Deleting an integer atom does nothing
  and succeeds; `DeleteAtom` returns 0 on success and the atom on failure;
- `GetAtomName` of an integer atom answers `#n`;
- the local table is the process's, the global one is shared with window
  properties (r3 of `m9_focus_probe`: `prop-get-by-atom`,
  `prop-set-atom`, `prop-get-atom-by-name`, `prop-remove-atom`, D378).

Inferred, not observed (no native run of this case yet; Wine 10 answered
the same under a throwaway prefix, but Wine is not Windows):

- a name longer than 255, or a bad `#` integer, fails with
  `ERROR_INVALID_PARAMETER` (87); an empty name with `ERROR_INVALID_NAME`
  (123, as `SetProp`'s empty name, D366);
- `FindAtom` of an unknown name fails with `ERROR_FILE_NOT_FOUND` (2, as
  `GetProp`, D366); a stale string atom fails with `ERROR_INVALID_HANDLE` (6);
- `GetAtomName` with a size of 0 fails with `ERROR_INSUFFICIENT_BUFFER`
  (122); a short buffer gets the first size - 1 characters and a NUL;
- `#` followed by anything but decimal digits is a string name;
- case folding is per UTF-16 unit (`RtlUpcaseUnicodeChar`'s table);
- freed atom numbers are reused, lowest first;
- an atom a window property pinned (`SetProp` by name, D378) is never
  removed by `GlobalDeleteAtom`.

Limit (minwine's, recorded as `partial` in `api/status.txt`): Windows
keeps the global atom table per window station, shared by every process
on it; minwine's is the process's own table, like its window table.

The naming rules are host-tested in `crates/rtl/src/atom.rs`, the counted
table in `crates/nt-layer/src/atoms.rs`; the local table lives in the
runtime's `Desktop`, the global one is `Windows::atoms`. The bridge
operation (`docs/abi.md`, "M11 atom tables and the thread locale") is
handled before the runtime makes the thread a GUI thread, like `POWER`.

## The thread locale

`GetThreadLocale` reads the TEB's `CurrentLocale`; the offset 0x108 and
the field name are phnt's, and Windows' use of the field for this is
inferred. The loader writes 0x409 into every new TEB: r3 of
`m9_focus_probe` observed thread-locale 0x409 on an en-US Windows, and
en-US is the only locale minwine has (D107). `SetThreadLocale` takes
`LOCALE_SYSTEM_DEFAULT`, `LOCALE_USER_DEFAULT` and 0x409 (stored as the
user default LCID), `LOCALE_INVARIANT` (stored as 0x7F) and fails any
other LCID with `ERROR_INVALID_PARAMETER` (87, inferred: Learn says only
that it fails for an invalid locale; other installed locales do not
exist in minwine).

## Consequences

- `tests/guest-progs/m11_mfc_kernel32.c` and the self-checking
  conformance case `m11_mfc_kernel32` (`oracle = no`, D49: the inferred
  codes and the per-process global table are minwine's answers) check all
  of it, including r3's four property lines D378 could not yet reproduce.
- `m9_focus` still skips its thread-locale and global-atom property lines;
  they could now run, but that case needs a nested Wayland profile.
- This rules out a second atom table for window properties (D378) and
  any host-side or file-backed global atom table.
