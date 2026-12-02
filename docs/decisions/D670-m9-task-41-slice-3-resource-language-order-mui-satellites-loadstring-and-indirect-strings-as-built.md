# D670. M9 Task 41 slice 3: resource language order, MUI satellites, LoadString and indirect strings as built (amends D668, D183, D196, D387)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D672
- **Superseded by:** —

**Decision.** Slice 3 reproduces `m9_mui_probe`'s run r2. This entry
records the rules r2's lines fix, where D668 item 3 described them
loosely, and the contracts of earlier entries that change with them. It
is recorded before the slice's code is committed.

**1. The resource language order (amends D668 item 3).** It lives in
`rtl::mui::order` and is used by every lookup in ntdll, kernelbase, user32
and `RtlLoadString`. The language asked for is always tried first.
- **A named language L** (low 10 bits not zero): L, then 0x0000, then a
  failure (1815, or `0xC0000204` from ntdll). D668 said "exactly or 1815";
  the lines show the 0x0000 step.
- **0x0800:** itself, then the thread's resolved list, then the
  directory's first entry. It does not try 0x0000 before the list. D668
  said "the system UI language"; the lines show the thread's list (it-IT
  under a thread list of it-IT).
- **0x0000 and 0x0400:** themselves, then 0x0000, then the resolved list,
  then the first entry. D668 said 0x0400 is "the user UI language"; the
  lines show it matching itself first.
- **The resolved list** is slice 2's: thread, process, user, with an
  installed language's parent. By default it is en-US, then en. It is
  computed without writing the TEB.
- **A limit.** r2's process-list lines cannot tell this order apart from
  others, because de-DE is also each directory's first entry. The order
  above is the simplest one consistent with every line.

**2. MUI satellites.**
- **Which types go to the satellite.** For an image whose `RT_MUI` marks
  it language-neutral, a type in its MUI lists is looked up only in
  `<dir>\<lang>\<file>.mui`. A named language tries that language's
  satellite, and a neutral value tries the resolved list. A type in both
  the main and the MUI lists falls back to the module.
- **How a satellite is mapped.** It is a flat, read-only data view (r2:
  `mapped-other`, `size=4096`), not an image section. ntdll's resource tree
  gained a flat layout for it. D445's data-file `LoadLibraryEx` flags stay
  Task 46's.
- **Misses.** Each module and language pair is tried once. The first miss
  gives `0xC00B0001` (15100), and later misses give `0xC00B0006` (15105).
- **Release.** The state is released when the module unloads, and by
  `LdrUnloadAlternateResourceModule(Ex)` and
  `LdrFlushAlternateResourceModules`.
- **Not checked.** The checksums of a language-neutral file and its
  satellite are not compared with each other (no native evidence).

**3. Strings (amends D183, D196, D387).**
- **`RtlLoadString`.** An empty string now succeeds with length 0. A
  language name selects the language. The name output receives the found
  resource's language: empty, length 1, for neutral. Only nonzero flags
  still give `STATUS_NOT_IMPLEMENTED`. This replaces D183's and D196's
  retained subset (NULL language only, empty string giving
  `RESOURCE_NAME_NOT_FOUND`), and `ntdll_rtlmessage21_windows` follows
  r2.
- **user32's `LoadStringA/W`.** An empty slot now returns 0 and leaves the
  last error unchanged, as r2 shows. The earlier 1812 (D387's era) had no
  native citation.
- **`LoadStringBaseExW`.** It is kernel32's own code, and its fifth
  argument is a LANGID.

**4. `GetFileMUIInfo`, `GetFileMUIPath` and `LdrRes*`.** They follow r2.
- **Choices r2 does not fix,** recorded here and kept `partial` where a
  row depends on them:
  - `GetFileMUIPath`'s enumerator encoding (minwine's own value);
  - its all-languages search over minwine's language table, in table
    order;
  - 122 for a short language buffer;
  - `GetFileMUIInfo` reporting the lists at 0x54 and 0x5C as the main
    lists for a language-neutral file and as the MUI lists for a
    satellite;
  - `LdrResFindResource`'s flags 0x200 (a flat handle) and 0x400 and above
    (`STATUS_INVALID_PARAMETER`);
  - `LdrResGetRCConfig`'s handling of its length and `AlternateResource`;
  - `LdrpResGetMappingSize` returning SizeOfImage (kernelbase's native
    value differs).
- **`RtlGetFileMUIPath`** stays missing: no run calls it.

**5. Indirect strings.**
- **How the file is opened.** `SHLoadIndirectString` (kernelbase and
  shlwapi) and `RegLoadMUIStringA/W` (kernelbase and advapi32) map their
  file as an image section outside the loader's lists. So a
  language-neutral file's satellites are not searched for them. These rows
  are `partial` with that limit.
- **Malformed references.** `RegLoadMUIString` treats D327's `Malformed`
  "@,-1" as file-not-found (2), as r2 shows.

**6. The case's exclusions.** The full list, with reasons, is in
`m9_mui.c`'s header.
- **Windows' own files (D667 item 6):** kernelbase's and ntdll's MUI
  paths, info and configuration; `ldrres-kernelbase`; the real satellite;
  and shell32's strings.
- **The two wontfix exports** of D668 item 6.
- **The `loadcheck` family.** It covers 26100's refusal of
  stripped-relocation images, and also its placement of relocatable DLLs
  away from their ImageBase, where minwine maps them at it when the base
  is free. Both are the loader's (Task 46), and D668 item 2 is widened to
  include placement.
