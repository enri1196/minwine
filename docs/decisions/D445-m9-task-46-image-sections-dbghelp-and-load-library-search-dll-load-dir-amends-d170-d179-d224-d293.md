# D445. M9 Task 46: image sections, dbghelp and LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR (amends D170, D179, D224, D293)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** D901, D908, D1119, D1210
- **Superseded by:** —

Image sections (`SEC_IMAGE`, `SEC_IMAGE_NO_EXECUTE`) are implemented
through `NtCreateSection`, `CreateFileMappingA/W`, `NtMapViewOfSection`,
`MapViewOfFile(Ex)`, `NtUnmapViewOfSection`/`UnmapViewOfFile` and the new
`NtQuerySection`; dbghelp.dll becomes a guest DLL with three image-header
helpers; `LoadLibraryExW` honours `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR`.
D170 had left image sections out ("our loader maps images itself"); D444
makes loading foreign PE code faithfully core work, and image sections are
part of it. The trigger: Notepad++ 8.9.9's plugin check (public source,
`PluginsManager::getBinaryArchitectureType`) maps each plugin with
`CreateFile(GENERIC_READ, FILE_SHARE_READ)`, `CreateFileMapping(PAGE_READONLY
| SEC_IMAGE)`, `MapViewOfFile(FILE_MAP_READ)` and reads
`ImageNtHeader(view)->FileHeader.Machine`; a failure is treated as a
wrong-architecture plugin (a Yes/No box whose Yes deletes the plugin).
The feature is built for every user of image sections: plugin hosts, PE
inspectors, version and resource readers, debuggers, runtimes.

Sources: "doc" is a Microsoft Learn page listed at the end (retrieved
2026-11-25); "memory" is recalled Windows behaviour, not documentation, to
be checked by a native run; "choice" is minwine's where neither says.
No Wine or ReactOS code or table was read; the case is self-checking.

### Creation (`NtCreateSection`, `CreateFileMapping`)

| rule | source |
|---|---|
| `SEC_IMAGE` and `SEC_IMAGE_NO_EXECUTE` (= `SEC_IMAGE | SEC_NOCACHE`) only alone: "No other attributes are valid" → `STATUS_INVALID_PARAMETER_6` (87) | doc (CreateFileMapping) |
| The protection argument "has no effect on views ... determined by the executable file itself"; it must still be one of the seven, and the file handle must have the access it needs, as for data sections (D170: `PAGE_READONLY` needs read only, so Notepad++'s `GENERIC_READ` handle works) | doc (CreateFileMapping) |
| `SEC_IMAGE_NO_EXECUTE` "must be combined with PAGE_READONLY"; otherwise `STATUS_INVALID_PAGE_PROTECTION` (87) | doc; status: choice |
| No file (`INVALID_HANDLE_VALUE`) → `STATUS_INVALID_FILE_FOR_SECTION` (193) | choice |
| `MaximumSize` is not used: the section is `SizeOfImage` rounded up to a page | memory |
| Empty file → `STATUS_MAPPED_FILE_SIZE_ZERO` (1006, `ERROR_FILE_INVALID`): "An attempt to map a file with a length of 0 fails with ERROR_FILE_INVALID" | doc (CreateFileMapping) |
| No `MZ`, `e_lfanew` outside the file, or no `PE\0\0` at it (an NE, LE or DOS file included) → `STATUS_INVALID_IMAGE_NOT_MZ`, which minwine's table maps to 216 | D281's measured rule for a file with no PE signature, reused; Windows has distinct statuses (`INVALID_IMAGE_NE_FORMAT`, `_LE_FORMAT`, `_PROTECT`, doc MS-ERREF) whose use here is not observed |
| A PE signature with headers the memory manager refuses → `STATUS_INVALID_IMAGE_FORMAT` (193, `ERROR_BAD_EXE_FORMAT`): optional header magic not matching the machine, a machine other than i386, ARMNT, x86-64 and ARM64, `SectionAlignment` not a power of two, `FileAlignment` not a power of two in 512..=`SectionAlignment`, `SizeOfImage` 0 or above 2 GiB, `SizeOfHeaders` 0 or past the image or the file, 0 or more than 96 sections, a section unaligned, empty, overlapping, past `SizeOfImage`, or with raw data past the file | the PE format's rules (pe crate, shared with the loader); the machine list: memory (the machines Windows knows); the status: doc (MS-ERREF) |
| `SectionAlignment` below the page size needs `FileAlignment` equal to it, and the image is mapped flat (file offset = RVA), all `PAGE_EXECUTE_WRITECOPY` | the PE format ("If the SectionAlignment is less than the architecture's page size, then FileAlignment must match SectionAlignment"); flat mapping and its protection: memory |
| The entry point and data directories are not checked (a directory past the image is ignored) | memory (the loader checks them, not the memory manager) |
| x86 (PE32) images are valid image sections in this x64 process | observed through Notepad++'s public source, whose check of 32-bit plugins relies on it |

Implementation: `pe::parse_image_file` is `pe::parse`'s validation in a
second mode (the loader's mode is unchanged); the layout is `pe::layout`,
which `pe::map` now uses too, and the page protections are
`pe::page_protections`, which the runtime's `image_page_protections` now
wraps (D98's section rule moved into `pe`): one implementation, as the
loader's. `pe::section_image` gives an image section's facts (size,
layout, page protections, base, machine, `SECTION_IMAGE_INFORMATION`).
The NT layer does not depend on `pe` (D90's layering rule,
`check-nt-layer-deps`): it declares an `ImageParser` hook, which the
runtime installs once per process (`runtime::image_section`, from
`Runtime::new`) over `pe::section_image`; a process without it fails image
sections with `STATUS_NOT_SUPPORTED`. Phase 2 reads the file under its I/O
mutex, calls the parser, lays the image out in a memfd of `SizeOfImage`
bytes (headers and each section's `min(SizeOfRawData, VirtualSize)` raw
bytes at its RVA, the rest zero) and registers the file in D170's
mapped-file registry.

### Views (`NtMapViewOfSection`, `MapViewOfFile(Ex)`)

| rule | source |
|---|---|
| `Win32Protect` "has no effect" for `SEC_IMAGE`, "must be set to PAGE_READONLY" for `SEC_IMAGE_NO_EXECUTE` (else `STATUS_SECTION_PROTECTION`); the handle's access still bounds it (`FILE_MAP_WRITE` on a `PAGE_READONLY` mapping is `ERROR_ACCESS_DENIED`) | doc (ZwMapViewOfSection, MapViewOfFile3); access: D170 |
| The whole image, from offset 0: a nonzero offset → `STATUS_INVALID_PARAMETER`; the size asked is not used | memory; the offset status: choice |
| Layout: `SizeOfImage` reserved; headers read-only; each section at its RVA with its raw data, the rest zero; protection per characteristics (code `PAGE_EXECUTE_READ`, read-only data `PAGE_READONLY`, writable `PAGE_WRITECOPY`/`PAGE_EXECUTE_WRITECOPY`); copy-on-write, never written back | doc ("Page protection for views of an executable image file is determined by the executable file itself"); the protections: D98 |
| `SEC_IMAGE_NO_EXECUTE` drops execute from every page | choice, from the doc's "will not be executed" |
| VirtualQuery: `MEM_IMAGE`, `AllocationBase` the view, `AllocationProtect` `PAGE_EXECUTE_WRITECOPY`, runs per protection | doc (MEMORY_BASIC_INFORMATION); the allocation protection: D98 |
| Placement: the requested base exactly; else the image base if free, `STATUS_SUCCESS`; else wherever there is room, `STATUS_IMAGE_NOT_AT_BASE` (0x40000003) | doc (MS-ERREF: "could not be mapped at the address that is specified in the image file") |
| No relocations are applied to a view elsewhere: STATUS_IMAGE_NOT_AT_BASE says "Local fixes must be performed on this image" | doc (MS-ERREF) |
| Windows itself places a dynamic-base image at its ASLR base, relocated by the memory manager, and returns `STATUS_SUCCESS` there; minwine has no ASLR (as its loader, D28) and uses the image base | memory; a known difference |
| An image with `IMAGE_FILE_RELOCS_STRIPPED` whose base is taken (or another base asked for) → `STATUS_CONFLICTING_ADDRESSES` | doc (PE format: it "must therefore be loaded at its preferred base address. If the base address is not available, the loader reports an error"); the status: memory |
| An image of another machine (x86, ARM64) is mapped with `STATUS_IMAGE_MACHINE_TYPE_MISMATCH` (0x4000000E), which takes precedence over `IMAGE_NOT_AT_BASE` | the status's meaning: doc (MS-ERREF: "The image file %hs is valid but is for a machine type other than the current machine"); that mapping returns it: memory, and Notepad++ relies on the view of a 32-bit plugin |
| `MapViewOfFile(Ex)` treats every `NT_SUCCESS` status as success and returns the view | memory |
| `NtUnmapViewOfSection`/`UnmapViewOfFile` unmap an image view by any address in it; a module the loader mapped is not a view and stays `STATUS_NOT_SUPPORTED` (D170) | doc (ZwUnmapViewOfSection) |
| `NtProtectVirtualMemory` and `MEM_COMMIT` on an image view are bounded as on a loaded module, not by D173's view maximum; `NtFreeVirtualMemory` is `STATUS_INVALID_PARAMETER` and `NtFlushVirtualMemory` `STATUS_NOT_MAPPED_DATA`, as for images already | D170, D173 |

Implementation: `Vm::map_image_view` maps the memfd `MAP_PRIVATE`
read-only with `MAP_FIXED_NOREPLACE`, then each run of pages with its
protection, as one `MEM_IMAGE` region with a view (so unmap and the
copy-out rollback of D170 work unchanged); placement shares
`Vm::place_mapping` with data views.

### `NtQuerySection` (new syscall 149)

`SectionBasicInformation` (`BaseAddress` 0; `AllocationAttributes`
`SEC_FILE | SEC_IMAGE` for an image, `SEC_FILE | SEC_COMMIT` for a data
file, `SEC_COMMIT` for pagefile sections; `MaximumSize`) for every
section; `SectionImageInformation` (`SECTION_IMAGE_INFORMATION`: image
base + entry RVA, stack sizes, subsystem and its version (minor first),
OS version (major first), characteristics, DLL characteristics, machine,
`ImageContainsCode` from `SizeOfCode` or an executable or code section,
`ImageFlags` `ComPlusILOnly` and `ComPlusPrefer32bit` from the CLR header
and `ImageMappedFlat`, loader flags, file size, checksum) and
`SectionOriginalBaseInformation` (the image base) for image sections, else
`STATUS_SECTION_NOT_IMAGE`. Classes 2 and 4 are `STATUS_NOT_IMPLEMENTED`
(declared limits); short buffers `STATUS_INFO_LENGTH_MISMATCH`; the handle
needs `SECTION_QUERY`. The status names are documented (MS-ERREF); the
structure layouts and the `SEC_FILE` reporting are memory of the public
Windows headers and behaviour, not Learn pages: a native run should
confirm them. `ImageDynamicallyRelocated`, `ComPlusNativeReady` and
`BaseBelow4gb` are never set (no ASLR; not derived). This moves D170's
`NtQuerySection` from later to M9. `NtCreateSectionEx` does not exist in
minwine and stays later; `NtAreMappedFilesTheSame` stays later (it needs
the file identity of views, which D170's VA manager does not keep: not
trivial).

### Sharing and lifetime

| rule | source |
|---|---|
| While an image section or a view of one exists, an open of the file with `FILE_WRITE_DATA` fails with `STATUS_SHARING_VIOLATION` (`ERROR_SHARING_VIOLATION`) | doc (MmFlushImageSection: file systems call it with MmFlushForWrite "when opening a file for write access", and it returns FALSE while views exist); the status and the `FILE_WRITE_DATA` test: memory of the FASTFAT sample the page points to |
| A delete-on-close open, and a classic delete disposition, fail with `STATUS_CANNOT_DELETE` (`ERROR_ACCESS_DENIED`) | doc (MmFlushImageSection with MmFlushForDelete; FILE_DISPOSITION_INFORMATION_EX: "STATUS_CANNOT_DELETE indicates that ... there is an existing mapped view") |
| A POSIX-semantics delete checks the image only with `FILE_DISPOSITION_FORCE_IMAGE_SECTION_CHECK`; kernelbase's `DeleteFileW` passes it, so deleting a mapped image keeps failing with `ERROR_ACCESS_DENIED` | doc (the flag "Specifies the system should force an image section check"); DeleteFileW's flags: memory |
| A rename that would replace it fails (`STATUS_ACCESS_DENIED`); a rename of it is allowed; truncation through an older handle is `STATUS_USER_MAPPED_FILE` | D292 rule 12 (the record counts as an open); rename: memory (a running image can be renamed); truncation: D170 and MmCanFileBeTruncated |
| Reading and appending are not refused; existing write handles keep working (the view is the image as laid out at creation) | memory; a write through an older handle not reaching an existing view is a known difference (Windows' image pages may be read later) |
| Views outlive the section and file handles; the refusals last until the last view is unmapped | doc (CreateFileMapping: "These functions can be called in any order"; MmFlushImageSection: "If there are no mapped views") |

The refusals hold in every process of the prefix: the image's memfd
backing carries a share-catalog record (`R_IMAGE`, a record that needs
nothing of the share, so share checks pass it by) through a keep-alive
payload of `sys::mm::Backing`, dropped with the last section handle or
view. The catalog checks it in its open (after the share check) and in
`dispose`. This amends D293's catalog with a record flag; the layout and
version are unchanged. D170's "sections take no part in sharing checks"
stays true for data sections.

Named image sections, `OpenFileMapping`, duplicates within the process and
`NtQueryObject` work as for data sections (D170's handle machinery). An
image section handle is not inherited or duplicated into a child process:
that fails with `STATUS_NOT_SUPPORTED` (a declared limit; the layout does
not cross D271's descriptor transfer).

The loader is not routed through image sections; that is a possible later
step (it would give loaded modules the sharing refusals too).

### dbghelp.dll (amends D224)

A new guest DLL at `0x3FF8_1500_0000` (D444 tier 3: above the core, ours
because Notepad++ needs it and it is trivial). Its exports are forwarders
to ntdll: `ImageNtHeader` = `RtlImageNtHeader`, `ImageRvaToVa` =
`RtlImageRvaToVa`, `ImageDirectoryEntryToData` =
`RtlImageDirectoryEntryToData` (doc: dbghelp's pages describe the same
operations); ntdll's `RtlImageDirectoryEntryToData` now reads PE32
headers too, so the helpers work on an x86 view. The documentation's
"call GetLastError" line names no code; the last error is not set.
`ImageDirectoryEntryToDataEx` stays out: what it writes to `FoundHeader`
for an image mapping is not documented. The targets import only
`ImageNtHeader` (`target/m9/left-behind/targets-missing.tsv`). dbghelp
stays in `docs/known-dlls.txt`: without our DLL in System32 the stand-in
is still synthesized. `api/scope.txt`: `tier dbghelp.dll later`, `plan
dbghelp.dll ImageNtHeader|ImageRvaToVa|ImageDirectoryEntryToData M9`, the
rest later.

### `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR` (amends D179)

Task 41 does not own it (its rows are delay loads and resources; the
`LoadLibraryEx` rows had owner POST). Rules (doc, LoadLibraryExW):
- "the directory that contains the DLL is temporarily added to the
  beginning of the list of directories that are searched for the DLL's
  dependencies"; alone, "Directories in the standard search path are not
  searched"; with `LOAD_LIBRARY_SEARCH_DEFAULT_DIRS` the order is the
  DLL's directory, the application directory, (user directories,) System32.
  The directory is the loaded DLL's for every dependency of that load
  (choice for transitive dependencies).
- "The lpFileName parameter must specify a fully qualified path": a
  relative path or a bare name is `ERROR_INVALID_PARAMETER` (87, kernelbase
  and `LdrLoadDll`; the code: memory).
- `LOAD_WITH_ALTERED_SEARCH_PATH` "cannot be combined with any
  LOAD_LIBRARY_SEARCH flag": `ERROR_INVALID_PARAMETER` (the code: memory).
- The `LOAD_LIBRARY_SEARCH_*` flags apply to the DLL "and its
  dependencies": dependencies are now searched with the caller's flags
  (D179's loader searched them in the default order).

### Owners of the other load flags

`LOAD_LIBRARY_AS_DATAFILE(_EXCLUSIVE)`, `LOAD_LIBRARY_AS_IMAGE_RESOURCE`
and `DONT_RESOLVE_DLL_REFERENCES` stay refused (kernelbase's fail-closed
check, the runtime's `characteristics & 2`). The ledger gives
`LoadLibraryExA/W` to Task 46 from now on (rule `t46-loader`), so these
flags are Task 46's, not Task 41's; no target reaches them yet. On image
sections they would sit as: `AS_IMAGE_RESOURCE` an image view
(`LDR_IS_IMAGEMAPPING`, handle | 2) with no imports bound; `AS_DATAFILE`
a data view of the file (handle | 1), which the resource functions and
`RtlImageDirectoryEntryToData` already accept; `_EXCLUSIVE` the same with
a write-sharing refusal; `DONT_RESOLVE_DLL_REFERENCES` a loaded module
without imports or `DllMain`, which is the loader's, not a section's.

### Ledger

Rules `t46-sections` (NtCreateSection, NtMapViewOfSection,
NtUnmapViewOfSection and their Zw aliases, NtQuerySection/ZwQuerySection,
CreateFileMappingA/W, MapViewOfFile(Ex), UnmapViewOfFile), `t46-loader`
(LoadLibraryExA/W) and `t46-dbghelp`. The M8 rows become
M9-owned-earlier, NtQuerySection M9, dbghelp's three M9 (they take ntdll's
status as forwarders).

### Tests

`pe` unit tests (machines, magic, non-images, flat images, layout,
protections, header fields); `nt_layer::tests::sections` (layout in the
memfd, protections, statuses, `NtQuerySection`, the refusals and their
end); `nt_layer::share` (an image record across two catalog members);
`sys::mm` (memfd writes, keep-alive); `runtime::dispatch::tests::sections`
(placement, `IMAGE_NOT_AT_BASE`, machine mismatch, stripped images,
`MEM_IMAGE` query, unmap, memory calls); `runtime::modules` (the DLL load
directory); conformance `image_sections` (self-checking, `oracle = no`:
the placement rule differs from Windows' ASLR, so no golden can be
recorded; no native run yet).

### Sources (Microsoft Learn, retrieved 2026-11-25)

- CreateFileMappingW: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw
- ZwMapViewOfSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwmapviewofsection
- MapViewOfFile3: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-mapviewoffile3
- MmFlushImageSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-mmflushimagesection
- FILE_DISPOSITION_INFORMATION_EX: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntddk/ns-ntddk-_file_disposition_information_ex
- LoadLibraryExW: https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryexw
- NTSTATUS values (MS-ERREF): https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-erref/596a1078-e883-4972-9bbc-49e60bebca55
- PE format: https://learn.microsoft.com/en-us/windows/win32/debug/pe-format
