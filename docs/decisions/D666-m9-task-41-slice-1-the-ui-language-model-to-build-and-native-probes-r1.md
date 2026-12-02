# D666. M9 Task 41 slice 1: the UI-language model to build, and native probes r1

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 41 owns the 152 `ui-language-mui-resources` rows of the
M9 ledger: 150 missing, plus user32's `LoadStringA/W`, which are
`implemented`. Before any of their code, slice 1 adds four
observation-only probes and runs them natively (run r1, windows-2025, build
26100). This entry fixes the model the later slices build and the design of
the probes. Each point the probes have not yet observed reads "to check
(probe, <family>)". It is recorded before the probes' source. Each later
slice applies r1, or a later run, in an entry written before its code.

**1. Scope kept apart.**
- **Locale rows are not Task 41's.** `GetUserDefaultLangID`,
  `GetSystemDefaultLCID`, `Get/SetThreadLocale`, `NtQueryDefaultLocale`,
  `LCIDToLocaleName`, `LocaleNameToLCID` and the other locale functions are
  POST rows. minwine's one locale stays English (United States) (D107,
  D177), and D214's collation partials stay as recorded. Task 41 adds UI
  languages, which are a separate setting on Windows. It does not widen the
  locale data.
- **`LOAD_LIBRARY_AS_DATAFILE` and `AS_IMAGE_RESOURCE` stay Task 46's**
  (D445). Task 41 maps MUI satellites inside ntdll, as Windows' loader does,
  and does not open those `LoadLibraryEx` flags.
- **Locale-name ↔ LCID data.** Where a UI-language call must validate or
  convert a name, the table comes from Microsoft's open specification
  [MS-LCID] (documented provenance), not from Wine. That table serves UI
  languages only and gives the POST locale rows nothing.

**2. The model: one language list, shared by every reader.**
- **Four settings, as Windows has them.**
  - The *system* UI language is the install language
    (`NtQueryInstallUILanguage`, `GetSystemDefaultUILanguage`).
  - The *user* UI language comes from `NtQueryDefaultUILanguage` and
    `GetUserDefaultUILanguage`.
  - The *process* preferred UI languages are set by
    `SetProcessPreferredUILanguages`.
  - The *thread* preferred UI languages and the thread UI language are set by
    `SetThreadPreferredUILanguages(2)` and `SetThreadUILanguage`.
- **Defaults.** minwine's installed UI language set is exactly en-US
  (0x0409), and both defaults are en-US. They are read from registry values
  at Windows' documented locations (`Control Panel\Desktop` under HKCU,
  `Control\MUI\UILanguages` under HKLM), seeded by a new registry seed level.
  The values and names are slice 2's, from r1's `registry` family.
- **Where the state lives.** The thread lists live in the TEB at Windows'
  offsets when r1 shows they are there (the `teb` family; D31's offsetof
  check confirms them before use). The process list lives in ntdll's own
  state. `RtlCleanUpTEBLangLists` frees a thread's lists, and
  `RtlExitUserThread` calls it, as Windows' thread exit does (to check
  (probe, `teb`)).
- **One fallback order.** A single ntdll function computes a module's
  resource language order. The ntdll resource lookup, `LoadString*`, the MUI
  satellite search, `GetFileMUIPath` enumeration and `GetThreadPreferredUILanguages`'
  merge flags all use it. The order (thread, process, user, system,
  neutral, then which fallbacks) is to check (probe, `fallback`). Today's
  "neutral, US English, then first" (D181, D196, `resource.rs:99-103`) is
  replaced by what r1 shows, and D196's unverified default is amended when
  that happens.
- **Sizes and flags are Windows'.** Every multi-string output keeps 26100's
  MULTI_SZ shape: the count of languages, the length in characters
  including both terminators, a NULL buffer for the size alone,
  `ERROR_INSUFFICIENT_BUFFER` with the needed size, and the
  `MUI_LANGUAGE_ID` and `MUI_LANGUAGE_NAME` forms. Errors come from r1. No
  value is taken from Wine.

**3. MUI satellites.**
- A language-neutral (LN) image carries an `RT_MUI` configuration resource.
  Its localized resources sit in `<dir>\<language>\<file>.mui`. ntdll maps a
  satellite as an image section the first time a lookup needs it (D445's
  sections), and keeps it as the module's alternate resource module until
  the module unloads or `LdrUnloadAlternateResourceModule(Ex)` drops it.
- **The `RT_MUI` layout.** It is not publicly specified in full. r1 dumps it
  from 26100's own files (the `muiconfig` family): offsets, field values and
  sizes, not code. A later run then checks that a file minwine's own
  generator writes in that layout loads on Windows, before any claim rests
  on it.
- **minwine's own DLLs ship no satellites.** Their resources stay in the
  image, and `GetFileMUIPath` and `GetFileMUIInfo` report them as Windows
  reports a file without MUI data (to check (probe, `muipath`)).

**4. Resource updates.** The handle from `BeginUpdateResource` holds the
path and an in-memory table of type, name and language to data. Nothing
touches the file until `EndUpdateResource`.
- **`fDiscard` TRUE** frees the table and leaves the file byte-identical.
- **Commit.** It writes a complete new image to a temporary file in the same
  directory, flushes it, and renames it over the original (an atomic rename
  on Linux, D292's rules). A failure at any step leaves the original
  untouched and removes the temporary file.
- **The new `.rsrc`.** It is laid out with the image's file and section
  alignment. The headers are fixed up: SizeOfImage, the section table, the
  resource data directory, and any section that must move.
- **Checksum and certificates.** What 26100 does to `CheckSum`, to an
  existing certificate table and to `.rsrc` when it is not the last section
  is to check (probe, `resupdate`). Whatever 26100 does, minwine never
  presents an edited signed file as still trusted.
- **The writer.** It is original no_std code shared into kernelbase by
  `#[path]`, as `resource_file.rs` is (D181). Host tests check it with
  goblin, and a fuzz target is added because it parses input.

**5. Delay-load resolution.**
- ntdll walks `IMAGE_DELAYLOAD_DESCRIPTOR`s (the documented PE format). It
  loads the target through the module manager's own reference count, binds
  the thunk, and makes a protected `.didat` IAT writable only for the write.
- Failures go to the caller's failure hook and then the system hook, with a
  `DELAYLOAD_INFO` (documented in `winnt.h`).
- Where each name lives across kernel32, kernelbase and ntdll, and which
  errors and exceptions a missing DLL or name gives, are to check (probe,
  `delay`).

**6. Private ntdll helpers.** The rows `LdrRes*`, `LdrpRes*`, `Ldr*Alternate*`,
`LdrRscIsTypeExist`, `LdrSetMUICacheType`, `LdrAccessOutOfProcessResource`,
`LdrResGetRCConfig` and `Rtlp*UILanguage*` have no Microsoft documentation.
- **Where their signatures come from.** The probes call them through the
  public phnt or ReactOS NDK declarations, the method D663 used: each call
  runs under `__try`, every out-pointer starts as a sentinel, and the line
  prints what each holds afterwards.
- **What happens per row.** A row is implemented only where a native
  observation gives its ABI and behaviour. Any other row stays `missing`,
  blocks closure as instruction 4 says, and its entry names the gap.

**7. The probes** (all observation-only, kernel32-only, freestanding,
`m9probe.h`).
- **Line format.** Every line is `observe <family>-<key> <values...>`, with
  NTSTATUS, flags and LANGIDs in hex, counts and sizes in decimal, and
  strings with non-printables escaped as `\uXXXX`.
- **What never prints.** Pointers, handle values, the runner's user name,
  and any value specific to the VM or hypervisor (D607). Paths print
  relative to `%SystemRoot%` or to the probe's work directory.
- **Run-time resolution.** Every function outside kernel32's link-time set
  is resolved at run time, so a missing export prints `observe missing
  <name>` and the probe goes on.
- **Exit.** Each probe exits 0 within run.ps1's 300 s.

- **`m9_uilang_probe`.**
  - **`exports`.** For each of the 152 ledger names in its ledger DLL: present
    or not, code or forwarder (and the forwarder's target), and the
    ordinal. This is task 22's export-placement method.
  - **`query`.** The `Get*UILanguage*` and `Get*PreferredUILanguages` results
    for every flag combination: `MUI_LANGUAGE_ID` and `NAME`, the
    `MUI_MERGE_*` flags, `MUI_UI_FALLBACK`, `MUI_THREAD_LANGUAGES`,
    `MUI_MACHINE_LANGUAGE_SETTINGS`, and an undefined bit. Each with a NULL
    buffer, an exact buffer, a buffer one short and a zero size: return
    value, count, size, error and the bytes written.
  - **`set`.** `SetThreadPreferredUILanguages` and
    `SetThreadPreferredUILanguages2` with one, two and six languages, an
    invalid name, a language that is not installed, an empty list, NULL and
    `MUI_RESET_FILTERS`. `RestoreThreadPreferredUILanguages`.
    `SetThreadUILanguage` with 0, 0x0409, 0x0410 and an invalid id.
    `Set/GetProcessPreferredUILanguages`. After each, the thread, process and
    user queries again, and whether a new thread inherits the setting.
  - **`teb`.** Which of the TEB's bytes from 0x17C0 to the end change across
    `SetThreadPreferredUILanguages`. It prints offsets only, and whether the
    new value is a pointer into the process heap.
  - **`info`.** `GetUILanguageInfo` for en-US, de-DE, an invalid name and
    every flag; `IsValidUILanguage`; `EnumUILanguagesA/W` with each flag
    (the callback's arguments and count); `IsValidLanguageGroup` and
    `EnumLanguageGroupLocalesA/W` for a few groups; `VerLanguageNameA/W`
    for 0, 0x0409, 0x0410, 0x0804, 0x1234 and 0xFFFF, with buffers of 0, 1,
    8 and 128; `GetAcceptLanguagesA/W` with each buffer size; and
    `NotifyUILanguageChange`'s result.
  - **`nt`.** `NtQueryDefaultUILanguage`, `NtQueryInstallUILanguage`,
    `NtIsUILanguageComitted`, `NtGetMUIRegistryInfo` (size query only),
    `NtSetDefaultUILanguage` of the current value, and
    `NtFlushInstallUILanguage`'s status. The `Rtl*PreferredUILanguages`,
    `RtlGetUILanguageInfo`, `RtlGetThreadLangIdByIndex` and `Rtlp*`
    counterparts through their public declarations, guarded as item 6 says.
  - **`registry`.** The MUI and `Control Panel\Desktop` and `International`
    values that hold UI languages: name, type and data. Nothing
    machine-specific prints.

- **`m9_mui_probe`.**
  - **`fallback`.** A resource DLL written by the probe with
    `tests/fixtures/task21/resource_fixture.h`: one `RT_STRING` block and
    one custom type, each in the languages 0x0000, 0x0400, 0x0409, 0x0809,
    0x0410 and 0x0407, plus ids present in only some of them. It is then
    loaded and searched by `FindResourceW`, `FindResourceExW` (0, 0x0400,
    0x0800, each language), `LoadStringW` and `LoadStringA` from user32 and
    kernelbase, `LoadStringBaseW`, `LoadStringBaseExW`, `LdrFindResource_U`
    and `RtlLoadString`. This happens under default settings, then with the
    thread preferred list set to it-IT, de-DE then en-GB, the thread UI
    language set to 0x0410, and the process list set to de-DE. The line
    gives which language each call returned, found from the data's
    contents.
  - **`muipath`.** `GetFileMUIPath` with each flag on a system file that has
    a satellite (kernelbase.dll), on one with none, on the probe's
    generated DLL and on a missing file. It prints the enumeration order,
    the language and path relative to `%SystemRoot%`, and the sizes and
    errors. `GetFileMUIInfo` with each flag, with its size query and the
    `FILEMUIINFO` fields.
  - **`muiconfig`.** The `RT_MUI` resource of kernelbase.dll and of its
    en-US satellite: size, and a field-by-field hex dump of the
    configuration header, with offsets. This is structure, not code.
  - **`ldrres`.** `LdrResFindResource`, `LdrResSearchResource`,
    `LdrResFindResourceDirectory`, `LdrResRelease`, `LdrResGetRCConfig`,
    `LdrRscIsTypeExist`, `LdrpResGetMappingSize`,
    `LdrpResGetResourceDirectory`, `LdrAlternateResourcesEnabled`,
    `LdrLoadAlternateResourceModule(Ex)`,
    `LdrUnloadAlternateResourceModule(Ex)`,
    `LdrFlushAlternateResourceModules`, `LdrSetMUICacheType` and
    `LdrAccessOutOfProcessResource`. Each is called on kernelbase.dll and on
    the generated DLL with the public declaration's arguments, guarded as
    item 6 says.
  - **`indirect`.** `SHLoadIndirectString` (shlwapi and kernelbase) and
    `RegLoadMUIStringW/A` on `@%SystemRoot%\system32\shell32.dll,-<id>`,
    on the generated DLL, on a literal, on a malformed string, on a missing
    file and with short buffers. Each prints its result, error, size and
    text.

- **`m9_resupdate_probe`.** On copies of a DLL written by the fixture
  writer, each case runs `BeginUpdateResourceW/A`, `UpdateResourceW/A` and
  `EndUpdateResourceW/A`. Its families:
  - adding a type, a name and a language;
  - replacing data in place;
  - deleting with NULL data;
  - `bDeleteExistingResources`;
  - names given as strings in mixed case and as `#123`;
  - `fDiscard` TRUE (the file's hash is unchanged);
  - a file with no `.rsrc`;
  - `.rsrc` before another section;
  - a file carrying a certificate table (a `WIN_CERTIFICATE` the probe
    appends) and a nonzero `CheckSum`;
  - the file loaded by `LoadLibraryW` at `EndUpdateResource`;
  - a read-only file;
  - a missing file, a non-PE file and a truncated PE;
  - two handles on one file;
  - a file 0 bytes long.

  After each commit, the new file is parsed by the probe itself and by
  `LoadLibraryExW(AS_DATAFILE)` and `FindResourceExW`, and the probe
  prints:
  - the file size and the section table (names, raw and virtual sizes and
    offsets);
  - the resource directory's RVA and size, and the tree's order and offsets
    (whether Windows sorts names and ids, and where it puts data);
  - `CheckSum` before and after, and the security directory before and
    after;
  - each found resource's language and contents;
  - every error.

- **`m9_delayload_probe`.**
  - **The setup.** It is linked with `-Wl,-delayload` of a probe DLL that
    is present and of one that is absent at run time.
  - **`delay`.** It finds its own delay descriptors and prints what each
    call does to the IAT slot (bound or not), the return value, and which
    hooks ran, with their `DELAYLOAD_INFO` fields:
    - `ResolveDelayLoadedAPI` on a present name, an absent name, an ordinal
      and the absent DLL, with no failure hook, with a hook that returns a
      stub, and with a hook that returns NULL;
    - `ResolveDelayLoadsFromDll` with each flag on the present and the
      absent DLL;
    - the `Ldr` counterparts with the same arguments.

    It also prints the exception code when no hook handles a failure, the
    module's load count before and after (through `GetModuleHandleExW` and
    `FreeLibrary` pairs), and the IAT section's protection.

**8. Running r1.**
- **The dispatch.** `gh workflow run m9-inherit-windows.yml --ref master -f
  programs="m9_uilang_probe m9_mui_probe m9_resupdate_probe
  m9_delayload_probe" -f dlls=<the delay probe's DLL> -f
  runner=windows-2025`.
- **Filing.** The output is filed unedited under
  `docs/m9-evidence/task41-<probe>-r1-windows/`.
- **Probes under minwine.** They also run under minwine for comparison.
  Lines that differ are the later slices' work, not failures of slice 1.
- **Authorization.** The user authorized native pushes and workflow runs for
  all of Task 41 (2026-12-02).
