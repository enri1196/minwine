# D1119. LoadLibraryEx maps data files and image resources behind tagged handles

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1158, D1416
- **Superseded by:** —

**Decision.** `LoadLibraryEx` with `LOAD_LIBRARY_AS_DATAFILE`,
`LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE` or `LOAD_LIBRARY_AS_IMAGE_RESOURCE`
maps the file itself, in kernelbase (`datafile.rs`), and gives its base with
bit 0 set (a flat read-only view) or bit 1 set (an image view). ntdll's
resource functions take either handle. This replaces the
`ERROR_NOT_SUPPORTED` of D445 and the data-file part D181 left out. The user
agreed the scope on 2026-12-24.

**Documented** (Learn, `LoadLibraryExW`, `FindResourceExW`,
`GetModuleFileNameW`):

- no `DllMain`, no imports; the module lists, `GetModuleHandle`,
  `GetModuleFileName` and `GetProcAddress` do not know the handle;
- a DLL already loaded as a module answers its own handle and gains a
  reference; otherwise every load is a new mapping, which `FreeLibrary` ends;
- an exclusive data file cannot be opened for writing by others until then;
- the search order and the default `.dll` extension are the loader's; a path
  that starts with `.\` or `..\` is not searched for.

An image of another machine loads, 32-bit ones included: only its headers
and resources are read.

**Inferred:** a file that is not found is `ERROR_FILE_NOT_FOUND`, one that is
no PE file `ERROR_BAD_EXE_FORMAT` (Wine answers both the same); a plain data
file is opened with all sharing; a data-file flag together with
`LOAD_LIBRARY_AS_IMAGE_RESOURCE` maps an image, and a data file when that
fails ("the loader chooses"); an ARM64 image is an image resource like any
other (Wine refuses it with `ERROR_BAD_EXE_FORMAT`).

**Not done:** MUI satellites are not looked for beside a tagged handle, so a
language-neutral file's own resources are all it has. `SetDllDirectory("")`
is not told from no DLL directory in the search. `DONT_RESOLVE_DLL_REFERENCES`
stays `ERROR_NOT_SUPPORTED`.

**Ruled out.** Loading these files through the loader (`LdrLoadDll`): it
would list them as modules, and the loader refuses other machines.
