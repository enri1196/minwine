# D834. GetFileVersionInfo reads only the headers and the resource section, so files of any size answer, and a missing resource directory is ERROR_RESOURCE_TYPE_NOT_FOUND (amends D197)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `GetFileVersionInfoSize(Ex)A/W` and `GetFileVersionInfo(Ex)A/W`
(kernelbase `file_version.rs`) no longer read the whole file. They read the
file's headers through the end of its section table (the first 64 KiB,
or the first 16 MiB when the section table ends past 64 KiB), then the raw
data of the section that holds the resource directory, and give the
resource parser (`pe_core::resource_file::version`, unchanged) a buffer of
those headers followed by that data, with the section's `PointerToRawData`
rewritten to where the data now is (`pe_core::resource_file::resource_ranges`).
The file's size no longer matters: D197's 256 MiB file limit
(`ERROR_NOT_ENOUGH_MEMORY`) is gone. The bound left is on the resource
section's raw data, 256 MiB, still `ERROR_NOT_ENOUGH_MEMORY`: a bound on
kernelbase's heap, not a Windows limit. A file with no resource directory
now fails with `ERROR_RESOURCE_TYPE_NOT_FOUND` (1813) instead of D197's
`ERROR_RESOURCE_DATA_NOT_FOUND` (1812), the handle still zeroed.

This amends D197's "File reads have a 256 MiB implementation limit
(error 8)" and "Missing resource directory maps to 1812". The rest of
D197 stands: a resource directory without RT_VERSION is still 1814, and
malformed headers or a resource section cut short by the end of the file
still 13, as the whole-file reader answered (not observed).

**Evidence.** Native run 48995863837 of `m11_large_image_probe`
(`docs/m11-evidence/three-games/run-48995863837/m11_large_image_probe-stdout.txt`,
the `*-version-size` and `*-version-info` lines) on Windows:

- observed: the version resource answers (`version-size yes 0`,
  `version-info 1 0 fixed=1 ... [1.2.3.4]`) when it lies before
  (`ver-before`) or after (`ver-after`, past 256 MiB in the file) a section
  of 256 MiB + 64 KiB of raw data, and ahead of an overlay that takes the
  file just past 256 MiB (`overlay-256m`) or to 4 GiB + 64 KiB
  (`overlay-4g`). Windows applies no file-size limit here, not even where
  its loader refuses the same image (`overlay-4g-load no 193`);
- observed: an image with no resource directory answers
  `version-size no 1813 handle-zeroed=yes`, at every size the probe wrote
  (`gap-*`, `bss-*` with `SizeOfImage` 0x7FFFF000 to 0xF0000000, and `big`
  with 256 MiB + 64 KiB of raw data). Run r2 of `m9_actctx_probe`
  (`docs/m9-evidence/task20-actctx-probe-r2-windows/`,
  `create-exe-nores-flag invalid err=1813`) gave the same error for
  `CreateActCtx` on an exe without resources;
- inferred: that Windows maps the file as a data file
  (`LoadLibraryEx(LOAD_LIBRARY_AS_DATAFILE)`, which the probe's `*-datafile`
  lines show succeed for every one of these files) and touches only the
  pages the lookup reads. minwine reads the same bytes with two or three
  `ReadFile` calls instead of mapping.

minwine before this decision answered `ERROR_NOT_ENOUGH_MEMORY` (8) for
every file over 256 MiB (`ver-before`, `ver-after`, `overlay-256m`,
`overlay-4g`, `big`) and 1812 for the small no-resource files. After it,
every `*-version-size` and `*-version-info` line of the probe run under
minwine equals the native run's.

**Why this target.** Hogwarts Legacy's `HogwartsLegacy.exe` is 385,649,152
bytes (D831); the game, its launchers and crash reporters read their own
exe's version. D831 let the loader read such images and listed this reader
as one of the guest DLLs still bounded by file size.

**Not observed.** The 64 KiB and 16 MiB header reads and the 256 MiB
resource-section bound are minwine's. The parser's view assumes the
`VS_VERSIONINFO` data lies in the section that holds the resource
directory, as linkers write it; an image whose resource data entry points
into another section now fails with 13 (the whole-file reader found it).
No native run covered such a file.

**Rules out.** Reading a whole image file to find one resource, and a cap
on the file's size for these functions. `CreateActCtx` and
`GetFileMUIInfo`, which share the old whole-file reader for non-image
files too (manifests), keep it and its 256 MiB bound: they are not
changed here.

**Tests.** `pe_core::resource_file::tests::the_headers_and_the_resource_section_answer_as_the_whole_file`
(the compact buffer answers as the whole file, a short one fails the same,
no resource directory gives no section, a short head is `Truncated`);
conformance case `m11_file_version_large` (self-checking,
`tests/guest-progs/m11_file_version_large.c`: the probe's `ver-before`,
`ver-after`, `overlay-256m`, `overlay-4g` and a no-resource 256 MiB +
64 KiB image, W and A forms); `k32_file_version_subset` now expects 1813
for its file without a resource directory.
