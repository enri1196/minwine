# D667. M9 Task 41: native probe run r1 applied, and probe r2

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D668
- **Superseded by:** —

**Decision.** This entry applies D666's run r1. It fixes what slices 2 to 5
build, and adds probe r2 for what r1 could not show. It is recorded before
the code of any of those slices.

**Run r1.** Two runs on windows-2025 (Windows Server 2025 Datacenter,
10.0.26100.33828), both exiting 0 and filed unedited:
- **Run 46917318792** (built from 3a1d1a1): `m9_uilang_probe`, 1,150 lines,
  in `docs/m9-evidence/task41-uilang-r1-windows/`; and `m9_delayload_probe`,
  203 lines, in `task41-delayload-r1-windows/`.
- **Run 46917481133** (built from 65e530d): `m9_mui_probe`, 434 lines, in
  `task41-mui-r1-windows/`; and `m9_resupdate_probe`, 388 lines, in
  `task41-resupdate-r1-windows/`.

**How the evidence governs.** Each slice's conformance case runs the probe
under minwine and compares its lines with r1 (or r2), in order, as
`m9_console` did (D665). So the exact values, sizes, counts and errors are
the evidence's, and this entry does not repeat them. A line a case leaves
out is named in that slice's entry, with its reason.

**1. Export placement (r1 `exports`).**
- **Three names are absent.** 26100 exports none of kernel32's
  `IsValidUILanguage`, ntdll's `LdrAccessOutOfProcessResource` or ntdll's
  `LdrAlternateResourcesEnabled`. Under the user's standing rule (rows for
  names 26100 does not export are out of scope), the three rows become
  `wontfix` in `api/scope.txt`, citing this entry, as D639 did. minwine
  does not export them.
- **Where the rest live.** minwine places them where 26100 does, as D346
  did:
  - **kernel32's own entries.** kernel32 exports these itself, each one an
    entry that runs kernelbase's code where kernelbase has the same name:
    - Begin/Update/EndUpdateResourceA/W;
    - EnumLanguageGroupLocalesA/W and EnumUILanguagesA/W;
    - GetFileMUIInfo/Path;
    - every `Get*UILanguage*` and `Set*UILanguage*` name of the ledger;
    - IsValidLanguageGroup;
    - LoadStringBase(Ex)W and NotifyUILanguageChange;
    - VerLanguageNameA/W.
  - **kernel32's forwarders.** `ResolveDelayLoadedAPI` and
    `ResolveDelayLoadsFromDll` forward to ntdll's `Ldr` names.
  - **kernelbase** has code for its 24 names. `LoadStringA/W` and
    `SHLoadIndirectString` are new there, beside user32's and shlwapi's own.
  - **advapi32** has its own `RegLoadMUIStringA/W`, like kernelbase.
  - **shlwapi** has its own `GetAcceptLanguagesA/W` (ordinals 14 and 15) and
    `SHLoadIndirectString` (ordinal 487).
  - **comctl32** has `GetMUILanguage` at ordinal 38 and `InitMUILanguage` at
    ordinal 84.
  - **version.dll** forwards `VerLanguageNameA/W` to kernel32, at ordinals
    14 and 15. minwine adds a guest `version.dll` holding these two
    forwarders, which replaces the synthesized fail-closed stand-in (D54).
    Its other rows stay POST and are not exported, so a program importing
    them still fails to load, as it does today.
  - **The API sets** resolve as r1 printed: every contract on kernelbase
    except `localization-ansi`, which is on kernel32. The apiset table
    already says so.

**2. UI-language settings (r1 `query`, `set`, `nt`, `teb`, `registry`).**
- **Defaults.** Every default is en-US (0x0409): the user, system and
  thread UI language, `NtQueryDefaultUILanguage` and
  `NtQueryInstallUILanguage`. The process preferred list is empty: two
  NULs, with the count argument left untouched. The thread list's default
  is en-US followed by its parent `en`.
- **The thread list.**
  - **Contents.** A list set on the thread is kept as given. Names that are
    not installed (it-IT) are accepted.
  - **The resolved list.** The thread query returns the set list followed by
    the user's fallback: en-US, then `en`, without repeats.
  - **The merged list.** It adds each language's neutral parent after it.
  - **What clears it.** `SetThreadPreferredUILanguages(NULL)` and an empty
    list both clear it.
  - **Flags and errors.** Invalid names, both forms together, the filter
    flags and undefined bits fail as r1 shows (31, 87).
  - **`SetThreadUILanguage(0x410)`** returns 0x410 once it-IT leads the list,
    and 0x409 otherwise.
  - **No inheritance.** A new thread starts from the defaults.
- **Where the state lives (TEB).** It lives where r1 saw it:
  - **0x17D0** points to the thread preferred list, a block of the default
    process heap.
  - **0x17D8 and 0x17E0** are the user and merged lists. The first merged
    query fills them.
  - **0x17E8** is a flag.

  `RtlCleanUpTEBLangLists` frees 0x17D0 and zeroes it, and thread exit
  calls it. These are minwine's TEB fields from slice 2 on. Their offsets
  are added to `crates/nt-types/src/layout.rs` and checked as D31 says.
- **System calls.**
  - `NtSetDefaultUILanguage` of the current value succeeds.
  - `NtFlushInstallUILanguage` fails with `STATUS_ACCESS_DENIED` for a
    standard user. minwine has no administrator, so it always fails that way.
  - `NtIsUILanguageComitted` returns success.
  - `NtGetMUIRegistryInfo` reports 1,232 bytes for flags 0 and 1, and
    `STATUS_INVALID_PARAMETER` for 4. Its data's layout is unknown, so r2
    dumps it (item 7).

  These are handled in minwine's ntdll, not by new gate system calls,
  because they read the registry and the process's own state.
- **Registry seed.** A new seed level writes only values r1 shows that
  describe the language and nothing about the machine:
  - `HKLM\SYSTEM\CurrentControlSet\Control\MUI\UILanguages\en-US` with
    `LCID` 0x409 and `Type` 0x111;
  - `Control\Nls\Language` with `Default` and `InstallLanguage` "0409";
  - `HKCU\Control Panel\Desktop\MuiCached` `MachinePreferredUILanguages`
    "en-US";
  - `HKCU\Control Panel\International\User Profile` `Languages` "en-US",
    with its `en-US` subkey.

  The `International` locale values already belong to D107's locale and are
  seeded only where minwine's registry lacks them.
- **Rtl getters.** `RtlGet{Thread,Process,System,User}PreferredUILanguages`
  and `RtlGetUILanguageInfo` match r1 with phnt's argument order. They are
  ntdll's code, and the kernelbase functions call them.
- **Functions r1 could not call.** These have no public declaration, so r1
  did not call them:
  - `RtlSet{Thread,Process}PreferredUILanguages(2)` and
    `RtlRestoreThreadPreferredUILanguages`;
  - `RtlGetThreadLangIdByIndex`;
  - `RtlpGetSystemDefaultUILanguage` (r1's call with 0 failed with
    `STATUS_INVALID_PARAMETER`);
  - the other `Rtlp*`.

  r2 probes them (item 7). Until a run gives their ABI they stay `missing`
  and block closure.

**3. Information functions (r1 `info`).**
- `EnumUILanguages` enumerates en-US alone, in either form.
- `GetUILanguageInfo` and `IsValidLanguageGroup` follow r1. The installed
  set is en-US, so the information for other languages is what r1 shows
  for a language that is not installed.
- `NotifyUILanguageChange` fails with 87 for every argument r1 tried.
- `GetAcceptLanguages` follows r1.
- **`VerLanguageName`.** Its names come from minwine's locale data. They are
  "English (United States)" for 0x0409 and "Language Neutral" for any
  LANGID 26100 itself calls unknown. Names of other languages need display
  names minwine does not have with documented provenance. Their lines are
  left out of the case, and the rows are `partial` with that limit named.

**4. Delay-load resolution (r1 `delay`).**
- **A successful bind.** `LdrResolveDelayLoadedAPI` loads the DLL. It stores
  the module handle in the descriptor's slot and writes the import into
  the IAT slot (protection 0x4 before and after: the slots are in
  `.data`). A DLL loaded this way can no longer be unloaded: 32
  `FreeLibrary` calls leave it loaded, as if pinned.
- **When the DLL or name is missing.** The DLL hook is called with a
  72-byte `DELAYLOAD_INFO` (reason 4), with the last error 126, 127 or 182.
  - **The hook's return value.** It becomes the result.
  - **The IAT slot.** It is written only for a missing ordinal (the hook's
    value). A missing name or DLL leaves it unchanged.
  - **When the hook returns NULL.** The system hook is called next, and its
    value is returned.
  - **With neither hook.** The result is NULL. No exception is raised.
- **`ResolveDelayLoadsFromDll`.** With flag 0 it binds every import of the
  named DLL, its name compared without regard to case, and returns 0.
  Flags 1 and 2 give `STATUS_INVALID_PARAMETER`. An absent DLL gives
  `0xC0000412` and binds nothing.
- The kernel32 names forward to these.

**5. Resource updates (r1 `resupdate`).** minwine builds them as r1 shows.
- **The rebuilt `.rsrc`.**
  - **Sizes.** It stays in place, sized to the file alignment.
  - **Later sections.** They move up to make room, and SizeOfImage grows.
  - **The tree.** Its tables are ordered as r1's offsets show: named entries
    first, then ids, each sorted. The data entries follow the directories,
    then the names, then the data.
  - **Code page.** Every entry's code page is written as 1252.
- **`CheckSum`** is left as it was, so an image whose checksum was valid no
  longer is.
- **A certificate table** is dropped from the file, while the security
  directory keeps its old offset and size. So the edited file carries no
  signature, and its directory points past its end. minwine reproduces
  this, and never presents the result as signed (D666 item 4).
- **Errors.** `BeginUpdateResource` fails as follows:
  - a read-only file: 19;
  - a missing file: 2;
  - a file that is not PE: 193;
  - an empty file: 1006.

  `UpdateResource` and `EndUpdateResource` with a NULL handle give 87.
  `EndUpdateResource` with a bad handle gives 6.
- **Odd inputs.** Two handles on one file both commit, and the last one
  wins. A truncated file is rebuilt as r1 shows. `fDiscard` leaves the file
  byte-identical.
- **Not shown yet.** The `loaded` case did not run, because the generated
  DLL did not load (item 7). Updating a file open as a data file succeeds:
  the mapping keeps the old bytes, and the file has the new ones.

**6. MUI (r1 `muipath`, `muiinfo`, `muiconfig`, `ldrres`, `indirect`).**
- **`GetFileMUIPath`.** For kernelbase it enumerates the en-US satellite,
  then ends with 18. For a file without an `RT_MUI` resource (the
  generated DLL) it fails at once with 18.
  - **minwine's own files.** Its guest DLLs carry their resources and no
    `RT_MUI`, so they answer as the generated DLL does.
  - **The kernelbase lines.** They depend on Windows' own satellite file, so
    the case leaves them out.
- **`RT_MUI`.** The layout is the one r1 dumped:
  - signature 0xFECDFECD;
  - length;
  - version 0x10000;
  - file type;
  - system attributes;
  - two 16-byte checksums;
  - offset and size pairs for the type lists and language names.

  The configuration is read only through that layout. Before minwine
  relies on satellites, r2 confirms that a file written in it works on
  Windows.
- **`LdrRes*`.** `LdrResFindResource`, `LdrResSearchResource`,
  `LdrResFindResourceDirectory`, `LdrResGetRCConfig`, `LdrResRelease`,
  `LdrpResGetMappingSize`, `LdrpResGetResourceDirectory` and the alternate
  module functions behave on kernelbase as r1 shows, with phnt's
  declarations. Their behaviour on an image that has no satellite comes
  from r2.
- **`SHLoadIndirectString` and `RegLoadMUIString`.** They follow r1's
  `indirect` lines. The lines that read shell32's strings ("Documents",
  "Recycle Bin") show Windows' own resources, which minwine's shell32 does
  not carry, so the case leaves them out.

**7. Probe r2.** Changes to D666's probes:
- **`pe_writer.h` writes a loadable image.** Windows refused r1's with 487.
  r2 writes an image Windows' loader accepts: an ImageBase in the user
  range with a relocation directory, valid alignments and a DLL
  characteristic set. `fallback`, resupdate's `loaded` case and `ldrres`
  on the generated DLL then run.
- **`m9_mui_probe` gains `satellite`.** It writes a language-neutral DLL
  carrying an `RT_MUI` configuration in r1's layout, plus `it-IT\` and
  `de-DE\` satellites. Then it runs `GetFileMUIPath`, `GetFileMUIInfo`,
  `FindResourceExW`, `LoadStringW` and `LdrResFindResource` under the
  default list and under thread lists that name it-IT and de-DE.
- **`m9_uilang_probe`.**
  - **`NtGetMUIRegistryInfo`.** Its flags-1 data prints as a hex dump of
    offsets and values. Any part that is machine-specific prints as its
    length only.
  - **`rtlset`.** Each `RtlSet*`, `RtlRestore*` and
    `RtlGetThreadLangIdByIndex` is called guarded, with the argument list
    of its documented Win32 counterpart. The effect is checked through the
    documented getters, so a signature is accepted only when the effect
    shows it.
  - **`RtlpGetSystemDefaultUILanguage`** is called with a pointer as its
    first argument.
  - **`LdrRscIsTypeExist` and `LdrSetMUICacheType`** are called guarded with
    their likeliest arguments, and the line says whether anything observable
    changed.
- **Dispatch.** r2 runs with the same command as r1 and is filed as
  `task41-<probe>-r2-windows`.

**8. The slices.**
- **Slice 2:** UI-language settings, information, the system calls, the TEB
  fields, the registry seed, the placements of item 1, comctl32's
  `Get/InitMUILanguage` and `version.dll`.
- **Slice 3:** the resource language fallback, `LoadString*`, MUI
  satellites and paths, the `LdrRes*` helpers and indirect strings. It
  waits for r2.
- **Slice 4:** resource updates.
- **Slice 5:** delay-load resolution.

Slices 4 and 5 need only r1, except the `loaded` case, which r2 adds.
