# D170. File sections, views and the VA manager (M8b Task 15)

- **Status:** active
- **Recorded:** 2026-11-04
- **Milestone:** M8b
- **Amended by:** D173, D176, D445, D974
- **Superseded by:** —

Recorded on 2026-11-04, before any code. **Approved by the user on 2026-11-04,
including its scope moves (question 1).** The Windows run (question 2) remains
open until the user decides it. It settles
D60's deferred file mappings for Tasks 16 and 17. Windows behaviour is the
reference: the Microsoft Learn pages listed at the end (all retrieved
2026-11-04). Wine was not consulted and is not a reference; where the oracle
later disagrees with this entry, the line moves to a self-check (`oracle =
no`, D49). No Wine, ReactOS or other runtime code, table or specification
was read or used.

### What the corpus needs

Imports (`x86_64-w64-mingw32-objdump -p` over `tests/corpus/bin`, and
`api-status --corpus`: `MapViewOfFile` and `UnmapViewOfFile` block 9
images, `CreateFileMappingA`/`W` 4 each, `FlushViewOfFile` and
`OpenFileMappingW` 2 each):

| image | mapping imports |
|---|---|
| rg, b3sum | `CreateFileMappingW`, `MapViewOfFile`, `UnmapViewOfFile` |
| sqlite3 | the same plus `FlushViewOfFile` |
| python313.dll | `CreateFileMappingW`, `OpenFileMappingW`, `MapViewOfFile`, `UnmapViewOfFile`, `FlushViewOfFile` |
| bat, busybox64u, curl, zstd | `CreateFileMappingA`, `MapViewOfFile`, `UnmapViewOfFile` |
| 7za | `OpenFileMappingW`, `MapViewOfFile`, `UnmapViewOfFile` (no create) |

Imports say nothing about which runs call them. Only execution decides; Task
17 reruns every case. The expected first caller is corpus-rg: a Rust
`memmap2` read-only map of each explicitly named file. That means a
`PAGE_READONLY` section of the whole file, a `FILE_MAP_READ` view at offset
0, the mapping handle closed while the view lives, and later an unmap.
python313's imports come from its `mmap` module (named, pagefile-backed and
copy-on-write mappings, flush), and sqlite3's from its WAL index and mmap
I/O. Neither is reached by their current corpus scripts (`-I -S script.py`,
`:memory:`), but they are why the subset below includes named sections,
pagefile sections, copy-on-write and flush, not only the read-only path.

### Supported subset

- **ntdll** (with `Zw*` aliases): `NtCreateSection`, `NtOpenSection`,
  `NtMapViewOfSection`, `NtUnmapViewOfSection`, `NtFlushVirtualMemory`.
- **kernelbase**, with kernel32 forwarders: `CreateFileMappingA`/`W`,
  `OpenFileMappingA`/`W`, `MapViewOfFile`, `MapViewOfFileEx`,
  `UnmapViewOfFile`, `FlushViewOfFile`.
- **In the subset:** file-backed and pagefile-backed sections; named sections
  in the existing namespace (D74, D75); read-only, read/write, copy-on-write
  and execute views; flush; open by name; `NtQueryVirtualMemory` of views;
  `NtProtectVirtualMemory` on views; duplicate, close and `NtQueryObject` of
  section handles.
- **Moved to `later`** (scope rules for Task 17, below): `NtQuerySection`,
  `NtExtendSection`, `NtCreateSectionEx`, `NtMapViewOfSectionEx`,
  `NtUnmapViewOfSectionEx`, `NtAreMappedFilesTheSame`, `CreateFileMappingNumaA`/`W`,
  `CreateFileMappingFromApp`, `CreateFileMapping2`, `MapViewOfFileExNuma`,
  `MapViewOfFileFromApp`, `MapViewOfFile2`/`3`, `MapViewOfFileNuma2`,
  `UnmapViewOfFileEx`, `UnmapViewOfFile2`, `OpenFileMappingFromApp`; image
  sections (`SEC_IMAGE`, `SEC_IMAGE_NO_EXECUTE`: our loader maps images
  itself); `SEC_RESERVE`, `SEC_LARGE_PAGES`, `SEC_NOCACHE`,
  `SEC_WRITECOMBINE`; placeholders; `MemoryMappedFilenameInformation`
  (stays `STATUS_NOT_IMPLEMENTED`). No corpus image imports any of them. Each
  fails visibly (status below), none is a success stub.
- **Scope rules** (applied by Task 17 with its code, not here): an explicit
  ntdll rule `NtCreateSection|ZwCreateSection|NtOpenSection|ZwOpenSection|NtMapViewOfSection|ZwMapViewOfSection|NtUnmapViewOfSection|ZwUnmapViewOfSection|NtFlushVirtualMemory|ZwFlushVirtualMemory  M8`
  ahead of the `later` rules at `api/scope.txt` lines 71 and 157, and a
  kernel32 rule for the eight Win32 names above as `M8`, followed by the moved
  names as `later`, ahead of the M8 glob at line 253. This moves the ntdll
  names from `later` to M8 and the moved Win32 names from M8 to `later`. Both
  directions need the user's approval (question 1).

### Windows-status table

"Doc" means the cited Learn page says it. "Choice" means the docs are silent
or contradict each other, and the minwine rule stands until a Windows run
(question 2) says otherwise.

| behaviour | Windows | minwine | basis |
|---|---|---|---|
| file handle access for section protection | `PAGE_READONLY`/`WRITECOPY` need read; `READWRITE` read+write; `EXECUTE_*` add execute | `FILE_READ_DATA`, `+FILE_WRITE_DATA`, `+FILE_EXECUTE`; missing → `STATUS_ACCESS_DENIED` | doc (CreateFileMapping) |
| size 0 on an empty file | `ERROR_FILE_INVALID` | `STATUS_MAPPED_FILE_SIZE_ZERO` | doc (CreateFileMapping, ZwCreateSection) |
| size > file, writable protection | file extended to the size; `ERROR_DISK_FULL` if not possible | extended with `set_len` (zero-filled); `ENOSPC` → `STATUS_DISK_FULL` | doc |
| size > file, not writable | fails | `STATUS_SECTION_TOO_BIG` | doc (ZwCreateSection) |
| pagefile section | `INVALID_HANDLE_VALUE`/NULL file, size required, contents 0 | memfd of that size; no size → `STATUS_INVALID_PARAMETER_4` | doc; status: choice |
| existing name | handle to it at its own size, `ERROR_ALREADY_EXISTS` | `STATUS_OBJECT_NAME_EXISTS` with the existing object; file and size ignored | doc |
| name of another type | `ERROR_INVALID_HANDLE` | `STATUS_OBJECT_TYPE_MISMATCH` | doc |
| name lifetime | name removed when the handle count reaches 0, object lives while referenced | the namespace holds only handle-level objects, views hold only the core | doc (Life Cycle of an Object) |
| views outlive handles | "can be called in any order" | a view holds the core and the backing | doc |
| view access vs. section protection | `FILE_MAP_READ`/`WRITE`/`COPY`/`EXECUTE` compatibility lists | the table below; violation → `STATUS_SECTION_PROTECTION` | doc |
| handle access for a view | `FILE_MAP_WRITE` allows read-only, COW, read/write; `FILE_MAP_READ` read-only and COW; COW needs the same as read-only | the rule below; violation → `STATUS_ACCESS_DENIED` | doc (File Mapping Security) |
| offset alignment | Win32: must be a multiple of the granularity; Zw doc: rounded down | `SectionOffset` or `*BaseAddress` not 64 KiB aligned → `STATUS_MAPPED_ALIGNMENT` | docs conflict; choice |
| view size 0 | from the offset to the end of the section | the same, rounded up to a page | doc |
| view past the section | "all bytes must be within the maximum size" | `STATUS_INVALID_VIEW_SIZE` | doc; status: choice |
| requested base in use | fails | `STATUS_CONFLICTING_ADDRESSES`; never replaces a mapping | doc |
| unmap address | any address inside the view unmaps the whole view | the same; not a view → `STATUS_NOT_MAPPED_VIEW` | doc (ZwUnmapViewOfSection) |
| COW writes | private page, never written back, lost at unmap; protection becomes read/write | `MAP_PRIVATE`; the reported protection stays `WRITECOPY` (as D98 for images) | doc; reporting is a known difference |
| coherence | views of one file coherent; ReadFile/WriteFile not guaranteed coherent | one page cache: views, `pread` and `pwrite` all coherent (stronger) | doc |
| flush | writes dirty pages, no metadata, does not wait for the disk cache; 0 = to the end of the view | `sync_file_range(WAIT_BEFORE|WRITE|WAIT_AFTER)` on the file range | doc |
| VirtualProtect on a view | must be compatible with the view's map-time access | the view's map-time protection is its maximum | doc; exact bound: choice |
| VirtualQuery of a view | `MEM_MAPPED`, allocation base and protect of the view | the same, `MEM_COMMIT`, runs per protection | doc |
| truncating a mapped file | must unmap and close first | new size ≤ current size while a section or view exists → `STATUS_USER_MAPPED_FILE`; growing allowed | doc (SetEndOfFile, MmCanFileBeTruncated) |
| deleting a mapped file | data sections do not block delete; held open "with no sharing restrictions" | unlink proceeds; views keep the inode; sections take no part in sharing checks | doc (MmFlushImageSection, UnmapViewOfFile) |
| I/O error in a view | `EXCEPTION_IN_PAGE_ERROR` | guest-code `SIGBUS`/`BUS_ADRERR` → `STATUS_IN_PAGE_ERROR` | doc (Reading and Writing From a File View) |
| timestamps | may not be updated by view writes | whatever Linux does (mtime is updated on writeback) | doc allows it |

### Ownership

- **`sys::mm::Backing`** owns one host descriptor: a private `F_DUPFD_CLOEXEC`
  duplicate of the file object's descriptor, or a `memfd_create`
  (`MFD_CLOEXEC`) of the section size for pagefile sections. Its fields are
  private. Methods: create from a `&File` or a size, map a view into the guest
  (below), and `sync_range`. Every raw `mmap`, `ftruncate` (memfd only),
  `memfd_create` and `sync_file_range` lives in `sys`. The descriptor never
  becomes a handle value and never leaves `sys`. It is closed when the last
  `Arc<Backing>` drops. After `mmap` the kernel keeps its own file reference,
  so closing it could not break a view, but it is kept for flush and the
  truncation check.
- **The section object** (NT layer, `crates/nt-layer/src/sections.rs`) has two
  parts. `SectionCore` holds the `Arc<Backing>`, the exact byte size, the
  section protection, whether it is a file or pagefile section, and the file's
  device and inode. `SectionObject` holds `Arc<SectionCore>` and the
  optional full NT name. Handles hold `Object::Section(Arc<SectionObject>)`.
  The namespace holds `Weak<SectionObject>`, so a name disappears with the
  last handle, as on Windows. A view holds only `Arc<Backing>`, through the
  VA manager. So closing the creating file handle or every section handle
  never affects a live view. The section never holds `Arc<FileObject>`:
  that would delay delete-on-close and last-handle lock release beyond the
  last file handle, which Windows does not do.
- **The VA manager** (`crates/runtime/src/vm.rs`) owns views. A view is a
  `Region` of kind `Mapped` with a new `view: Option<View>`: a unique id, the
  backing (`H::Source`, an associated type of `Host`; `Arc<Backing>` in
  production and a test double in the mock), the section offset, shared or
  private, and the maximum protection. `vm.rs` stays free of NT-layer types.
- **Mapped-file registry**: `Arc<Mutex<HashMap<(dev, ino), Vec<Weak<Backing>>>>>`
  in the NT layer, like the existing range-lock list. A section registers its
  backing when it is created. A live entry, from either a handle or a view,
  marks the file as user-mapped. The lock is short and no syscall runs under
  it.

### Routing and locking

- `NtCreateSection` and `NtOpenSection` are `Broker` calls. They are object
  and namespace operations.
- `NtMapViewOfSection`, `NtUnmapViewOfSection` and `NtFlushVirtualMemory` are
  `Local`. They change or consult the address space.
- **Locks.** The NT-layer mutex and the VM mutex are never held together, in
  either order. `sys::mm`'s ownership ledger lock is taken only inside `sys`
  host calls, under the VM mutex, as today (VM → ledger). Locks used:
  1. **NT-layer mutex:** handles, objects, namespace. No host syscall in
     section code runs under it.
  2. **Per-inode I/O mutex (D95):** serializes section-time extension with
     truncation.
  3. **Registry mutex:** short, no syscalls.
  4. **VM mutex:** placement, `mmap`/`mprotect`/`munmap` and region
     bookkeeping. `mmap` without `MAP_POPULATE` reads no data.
  5. **No lock:** flush data work.
- **NtCreateSection** runs in three phases.
  - *Phase 1, under the NT lock.* Validate the arguments and the name. With
    `OBJ_OPENIF` and an existing name, open it and finish here (no data
    work). Otherwise resolve the file handle to its `Arc<FileObject>`,
    check its type and access, and return a new `Blocking::Section(op)`.
  - *Phase 2, without the NT lock, under the file's I/O mutex.* `fstat`,
    extension, `Backing` creation, registry insert.
  - *Phase 3, a new `Unblocked::Finish(prepared)`, under the NT lock again.*
    The gateway relocks and calls `NtLayer::finish_section`. It checks the
    name again: if a racing creator won, it opens that object with
    `STATUS_OBJECT_NAME_EXISTS` and drops ours (an extension already done
    stays done, as an extension by `SetEndOfFile` would). Then it inserts the
    handle and the name.

  `serves(tid)` is checked again in phase 3, as for late I/O.
- **NtMapViewOfSection**:
  1. Decode.
  2. Under the NT lock (`with_nt_layer`): resolve the handle, check its type,
     access and protection compatibility, and clone `Arc<Backing>`, the size
     and the protection. Release the lock.
  3. Probe the outputs: write the values just read back into `*BaseAddress`,
     `*ViewSize` and `*SectionOffset`. They are in/out, so this changes
     nothing. A fault is `STATUS_ACCESS_VIOLATION` before anything is mapped,
     as Windows probes its arguments first.
  4. Under the VM lock: place the view and map it, then insert the region.
  5. Release the VM lock and copy the reply out.
  6. If copy-out still fails (another thread unmapped the output page in
     between), relock the VM, unmap the view if the same view id is still
     there, and return `STATUS_ACCESS_VIOLATION`.

  A view therefore never survives without the guest having its address.
  Copy-out is not transactional, as elsewhere: a base written before a failed
  size write stays written.
- **Host mapping.** A view is one `mmap(addr, len, prot, MAP_SHARED or
  MAP_PRIVATE | MAP_FIXED_NOREPLACE, fd, offset)` that also inserts the range
  into the ledger under the ledger's write lock, as `map_fixed_noreplace` does.
  It is atomic: no anonymous reservation is replaced and nothing outside the
  VM's own placement is touched. `EEXIST` with no requested base tries the next
  granule (as `reserve(None)` does). With a requested base it is
  `STATUS_CONFLICTING_ADDRESSES`. The VM inserts the region only after the host
  call succeeds, and the insert cannot fail. So the VA manager and the
  guarded-copy ledger agree after every success and every failure.
- **Unmap.**
  1. Under the VM lock: `sys::mm::unmap` of the whole view (the ledger forgets
     it first, D92), then remove the region.
  2. Drop the removed `View` (and possibly the last `Arc<Backing>`, which
     closes its descriptor) after the lock is released.
  3. If `munmap` fails, which cannot happen for a whole range we mapped, the
     region stays in the VM, so its range is never reused. The ledger has
     already forgotten it, so guarded copies refuse it. The call returns
     `STATUS_NO_MEMORY` and logs. This is the existing `release` rule.
- **Flush.** Under the VM lock, resolve the view, clone its backing and compute
  the file range. Release the lock. Then call `Backing::sync_range` inside the
  dispatcher's `blocked()` wrapper, so process exit can park the thread
  (D72, D95).
- **File position.** Nothing here reads or writes `FileObject.position`.
  `mmap`, `ftruncate` and `sync_file_range` do not change the host offset,
  and minwine's reads and writes are positional anyway. Mapping, extension and
  flush therefore leave the position unchanged (tested).
- **Process exit** needs nothing new. Dirty shared pages are in the page cache
  and reach the file without a flush, as Windows writes them lazily.

### ABI additions

Appended to `nt_types::SYSCALLS`. 75 is the last number in use; 39, 60 and 61
stay retired:

| nr | syscall | class | argc |
|---:|---|---|---:|
| 76 | NtCreateSection | Broker | 7 |
| 77 | NtOpenSection | Broker | 3 |
| 78 | NtMapViewOfSection | Local | 10 |
| 79 | NtUnmapViewOfSection | Local | 2 |
| 80 | NtFlushVirtualMemory | Local | 4 |

- `NtRequest::CreateSection { handle_out, access, object, max_size:
  Option<u64>, protection, attributes, file }` and `NtRequest::OpenSection {
  handle_out, access, object }`. `MaximumSize` is read as a `LARGE_INTEGER`
  when non-NULL; a negative value is treated as too big.
- `LocalRequest::MapViewOfSection { section, process, base_ptr, base,
  zero_bits, offset_ptr: Option, offset, size_ptr, size, inherit,
  allocation_type, protect }` (`CommitSize` is decoded and ignored, the doc
  says it matters only for pagefile `SEC_RESERVE`),
  `LocalRequest::UnmapViewOfSection { process, base }` and
  `LocalRequest::FlushVirtualMemory { process, base_ptr, base, size_ptr, size,
  io_status }`.
- Pointer rules are the gate's (abi.md): unreadable in/out values →
  `STATUS_ACCESS_VIOLATION` at decode; a handle, `PVOID`, `SIZE_T`,
  `LARGE_INTEGER` or `IO_STATUS_BLOCK` pointer not 8-aligned →
  `STATUS_DATATYPE_MISALIGNMENT` (D45). The handle out of create and open
  uses the existing orphan rule: a failed copy-out closes the new handle.
  That drops the object if nothing else holds it.
- Constants for `nt-types`: `SECTION_QUERY` 0x1, `SECTION_MAP_WRITE` 0x2,
  `SECTION_MAP_READ` 0x4, `SECTION_MAP_EXECUTE` 0x8, `SECTION_EXTEND_SIZE`
  0x10, `SECTION_MAP_EXECUTE_EXPLICIT` 0x20, `SECTION_ALL_ACCESS` 0xF001F;
  `FILE_MAP_COPY` 1, `FILE_MAP_WRITE` 2, `FILE_MAP_READ` 4, `FILE_MAP_EXECUTE`
  0x20, `FILE_MAP_ALL_ACCESS` 0xF001F, `FILE_MAP_LARGE_PAGES` 0x2000_0000,
  `FILE_MAP_TARGETS_INVALID` 0x4000_0000; `SEC_IMAGE` 0x100_0000,
  `SEC_RESERVE` 0x400_0000, `SEC_COMMIT` 0x800_0000, `SEC_NOCACHE`
  0x1000_0000, `SEC_WRITECOMBINE` 0x4000_0000, `SEC_LARGE_PAGES` 0x8000_0000,
  `SEC_IMAGE_NO_EXECUTE` 0x1100_0000; `ViewShare` 1, `ViewUnmap` 2;
  `MEM_REPLACE_PLACEHOLDER` 0x4000; the statuses `INVALID_VIEW_SIZE`
  0xC000001F, `INVALID_FILE_FOR_SECTION` 0xC0000020, `SECTION_TOO_BIG`
  0xC0000040, `SECTION_PROTECTION` 0xC000004E, `NOT_MAPPED_DATA` 0xC0000088,
  `MAPPED_FILE_SIZE_ZERO` 0xC000011E, `TOO_MANY_OPENED_FILES` 0xC000011F,
  `IO_DEVICE_ERROR` 0xC0000185, `MAPPED_ALIGNMENT` 0xC0000220,
  `USER_MAPPED_FILE` 0xC0000243, `INVALID_PARAMETER_6`/`_8`/`_9`
  0xC00000F4/F6/F7.
- **Section generic mapping:** read → `STANDARD_RIGHTS_READ | SECTION_QUERY |
  SECTION_MAP_READ`; write → `STANDARD_RIGHTS_WRITE | SECTION_MAP_WRITE`;
  execute → `STANDARD_RIGHTS_EXECUTE | SECTION_MAP_EXECUTE`; all →
  `SECTION_ALL_ACCESS`. Valid bits: `SECTION_ALL_ACCESS |
  SECTION_MAP_EXECUTE_EXPLICIT` and the standard rights; `SYNCHRONIZE` is not
  a section right (File Mapping Security). `NtDuplicateObject` uses this
  mapping explicitly; the generic file fallback in `objects.rs` must not
  apply to sections. The exact mapping is a Windows check.
- `docs/abi.md` lists the numbers as allocated by D170. They enter the main
  table when Task 16 implements them.

### Exact behaviour per call

Checks run in the order listed. The first failure wins.

**NtCreateSection** (1 `SectionHandle`, 2 `DesiredAccess`, 3
`ObjectAttributes`, 4 `MaximumSize`, 5 `SectionPageProtection`, 6
`AllocationAttributes`, 7 `FileHandle`):

1. Pointers as above. Object attributes and name follow the event rules
   (`waits::object_name`, D74, D75).
2. Attributes:
   - an unknown bit, or no bit at all → `STATUS_INVALID_PARAMETER_6`;
   - `SEC_COMMIT` combined with `SEC_RESERVE` → `STATUS_INVALID_PARAMETER_6`;
   - `SEC_IMAGE`, `SEC_IMAGE_NO_EXECUTE`, `SEC_RESERVE`, `SEC_LARGE_PAGES`,
     `SEC_NOCACHE` or `SEC_WRITECOMBINE` → `STATUS_NOT_SUPPORTED` (moved,
     fail visibly). kernelbase supplies `SEC_COMMIT` when the caller gives
     none (CreateFileMapping).
3. Protection must be exactly one of `PAGE_READONLY`, `READWRITE`,
   `WRITECOPY`, `EXECUTE`, `EXECUTE_READ`, `EXECUTE_READWRITE`,
   `EXECUTE_WRITECOPY`. `NOACCESS`, a modifier or a combination →
   `STATUS_INVALID_PAGE_PROTECTION`.
4. A name that exists:
   - without `OBJ_OPENIF` → `STATUS_OBJECT_NAME_COLLISION`;
   - another type → `STATUS_OBJECT_TYPE_MISMATCH`;
   - otherwise a handle to the existing section, granted the mapped
     `DesiredAccess`, status `STATUS_OBJECT_NAME_EXISTS`. The file and size
     arguments are not examined.
5. File handle:
   - NULL → pagefile;
   - a pseudo handle or a non-file object → `STATUS_OBJECT_TYPE_MISMATCH`;
   - a bad or stale value → `STATUS_INVALID_HANDLE`;
   - a directory, std stream or `\Device\Null` →
     `STATUS_INVALID_FILE_FOR_SECTION`;
   - granted access short of the protection's need (table above) →
     `STATUS_ACCESS_DENIED`.
6. Size, pagefile:
   - absent or 0 → `STATUS_INVALID_PARAMETER_4`;
   - above the guest range (`0x4000_0000_0000` bytes), or overflowing page
     rounding → `STATUS_SECTION_TOO_BIG`.

   Size, file (absent or 0 means the file size):
   - an empty file then → `STATUS_MAPPED_FILE_SIZE_ZERO`;
   - larger than the file with a non-writable protection →
     `STATUS_SECTION_TOO_BIG`;
   - larger than the file with `READWRITE` or `EXECUTE_READWRITE` → extend
     the file; `ENOSPC` → `STATUS_DISK_FULL`, `EFBIG` or above `i64::MAX` →
     `STATUS_SECTION_TOO_BIG`.
7. Host failures: `EMFILE`/`ENFILE` from the duplicate or memfd →
   `STATUS_TOO_MANY_OPENED_FILES`; `ENOMEM` → `STATUS_NO_MEMORY`. Then handle
   insertion (`STATUS_INSUFFICIENT_RESOURCES` when the table is full; the
   prepared section is dropped), then the name, then `STATUS_SUCCESS`.
8. Not emulated: `STATUS_FILE_LOCK_CONFLICT`. Our byte-range locks are
   per-process and mapped access ignores them.

**NtOpenSection**: name required (none → `STATUS_OBJECT_PATH_SYNTAX_BAD`, as
`NtOpenEvent`); not found → `STATUS_OBJECT_NAME_NOT_FOUND`; another type →
`STATUS_OBJECT_TYPE_MISMATCH`; granted = mapped access (no security
descriptors, so it always succeeds).

**NtMapViewOfSection** (1 section, 2 process, 3 base, 4 zero bits, 6 offset,
7 view size, 8 inherit, 9 allocation type, 10 protection):

1. Process not `-1` → `STATUS_INVALID_HANDLE`. This matches the other
   `Local` memory calls; real process handles come with M9 (D98).
2. Section handle:
   - bad or stale → `STATUS_INVALID_HANDLE`;
   - pseudo or wrong type → `STATUS_OBJECT_TYPE_MISMATCH`.
3. Inherit not 1 or 2 → `STATUS_INVALID_PARAMETER_8`. It is recorded only:
   there are no child processes.
4. Allocation type:
   - `MEM_TOP_DOWN` is accepted as a placement hint and ignored, as
     `NtAllocateVirtualMemory` already does;
   - `MEM_LARGE_PAGES` or `MEM_REPLACE_PLACEHOLDER` → `STATUS_NOT_SUPPORTED`;
   - `MEM_RESERVE` or any other bit → `STATUS_INVALID_PARAMETER_9`.
5. Protection must be one of the seven values of `NtCreateSection`; anything
   else (`NOACCESS` and modifiers included) → `STATUS_INVALID_PAGE_PROTECTION`.
6. Handle access: `READONLY` or `WRITECOPY` needs `SECTION_MAP_READ` or
   `SECTION_MAP_WRITE`; `READWRITE` needs `SECTION_MAP_WRITE`; an `EXECUTE_*`
   value also needs `SECTION_MAP_EXECUTE` or `SECTION_MAP_EXECUTE_EXPLICIT`.
   Missing → `STATUS_ACCESS_DENIED`.
7. Compatibility with the section protection (allowed views; anything else is
   `STATUS_SECTION_PROTECTION`):

   | section | allowed views |
   |---|---|
   | `READONLY`, `WRITECOPY` | `READONLY`, `WRITECOPY` |
   | `READWRITE` | `READONLY`, `WRITECOPY`, `READWRITE` |
   | `EXECUTE` | `EXECUTE` |
   | `EXECUTE_READ`, `EXECUTE_WRITECOPY` | `READONLY`, `WRITECOPY`, `EXECUTE`, `EXECUTE_READ`, `EXECUTE_WRITECOPY` |
   | `EXECUTE_READWRITE` | all seven |

8. Zero bits as `NtAllocateVirtualMemory` (`local::zero_bits_limit`), but a
   bad value is `STATUS_INVALID_PARAMETER_4`.
9. Offset (NULL means 0) not a multiple of 64 KiB, or a nonzero base not a
   multiple of 64 KiB → `STATUS_MAPPED_ALIGNMENT`.
10. Base or end outside the guest range → `STATUS_INVALID_PARAMETER`, as
    `NtAllocateVirtualMemory`.
11. Let `S` be the section size rounded up to a page. An offset at or beyond
    `S` → `STATUS_INVALID_VIEW_SIZE`. Size 0 → `S - offset`; otherwise the
    size rounded up to a page, where overflow, or offset + size > `S`, →
    `STATUS_INVALID_VIEW_SIZE`.
12. Output probe (above), then placement:
    - a requested base in use → `STATUS_CONFLICTING_ADDRESSES`;
    - no room → `STATUS_NO_MEMORY`;
    - a placement above the zero-bits limit is undone → `STATUS_NO_MEMORY`.
13. Host `mmap` failure: `EACCES` or `EPERM` (for example `PROT_EXEC` on a
    `noexec` mount) → `STATUS_ACCESS_DENIED`; `ENOMEM` → `STATUS_NO_MEMORY`.
14. Success writes the base, the size and the offset (unchanged), status
    `STATUS_SUCCESS`.

The view:
- **Host mapping:** `MAP_SHARED`, except `MAP_PRIVATE` for `WRITECOPY` and
  `EXECUTE_WRITECOPY`. Host protection: read-only, `+write` for `READWRITE`
  and the copy-on-write values, `+exec` for `EXECUTE_*`. `PAGE_EXECUTE` is
  host `PROT_EXEC`.
- **VA manager record:** allocation protection = the requested protection;
  every page committed with it; maximum = that protection.
- **Partial last page:** the bytes past the section size in its last page
  read as zero (Linux zero-fills past end of file within a page). Write-backs
  past the size are not kept, as on Windows.

**NtUnmapViewOfSection**:
- process not `-1` → `STATUS_INVALID_HANDLE`;
- an address inside a view → the whole view is unmapped, `STATUS_SUCCESS`;
- an image region → `STATUS_NOT_SUPPORTED` (images are the loader's; their
  unmap is out of scope);
- anything else (free, private, NULL, outside the range) →
  `STATUS_NOT_MAPPED_VIEW`.

**NtFlushVirtualMemory**:
- process not `-1` → `STATUS_INVALID_HANDLE`.
- The base is rounded down and the size up to a page. A size of 0, or a range
  past the view's end, means to the end of the view.
- Address in a view:
  - shared file view → `sync_range`;
  - copy-on-write or pagefile view → nothing to write;
  - result: `STATUS_SUCCESS`, the rounded base and size written back,
    `IO_STATUS_BLOCK` = {`STATUS_SUCCESS`, 0}; an I/O error from
    `sync_file_range` → `STATUS_IN_PAGE_ERROR`.
- Image region → `STATUS_SUCCESS`, nothing written (images are copy-on-write).
- Private or free memory → `STATUS_NOT_MAPPED_DATA`.
- Outside the guest range → `STATUS_INVALID_PARAMETER_2`.

**Existing calls on views**:
- `NtProtectVirtualMemory` must stay within the view's maximum, by read,
  write and execute rights. A shared view cannot take `WRITECOPY`: the host
  cannot turn shared pages private, so that is `STATUS_NOT_SUPPORTED`, failing
  visibly. A copy-on-write view cannot take `READWRITE`. Outside the maximum →
  `STATUS_SECTION_PROTECTION`. Old protection and rounding are unchanged.
- `NtFreeVirtualMemory` on a view (release or decommit) →
  `STATUS_INVALID_PARAMETER`, as for image regions today (`local::free`).
- `NtAllocateVirtualMemory` `MEM_COMMIT` inside a view with a protection
  within the maximum succeeds as a protection change and keeps the data.
  Outside the maximum → `STATUS_SECTION_PROTECTION`. `MEM_RESERVE` there →
  `STATUS_CONFLICTING_ADDRESSES` (the VM already refuses).
- `NtQueryVirtualMemory`: `MEM_MAPPED`, `MEM_COMMIT`, the view's base and
  allocation protection, `RegionSize` = the run of equal protection inside
  the view. A written copy-on-write page keeps reporting `PAGE_WRITECOPY`
  (D98's rule extended to views; Windows reports `PAGE_READWRITE`). Tracking
  first writes, for example from `/proc/self/pagemap`, is deferred until a
  program needs it.
- Section handles: `NtQueryObject` gives type `Section`, the full name or an
  empty one, and the basic information. `NtClose` drops the handle only. Waits,
  file I/O and the file information calls on a section →
  `STATUS_OBJECT_TYPE_MISMATCH`.
- **Truncation:** `FileEndOfFileInformation` or `FileAllocationInformation`
  with a new size ≤ the current size, while the registry has a live backing
  for the inode → `STATUS_USER_MAPPED_FILE`. The check runs in the blocking
  I/O phase under the inode's I/O mutex, so it is atomic with section-time
  extension.
- **Delete:** delete, delete-on-close and POSIX delete are unchanged. Linux
  keeps the inode for the views.
- **Guest faults:** a guest-code `SIGBUS` with `BUS_ADRERR` (a page past the
  end of a file truncated outside minwine, or a memfd/tmpfs out of space)
  becomes `STATUS_IN_PAGE_ERROR` with three parameters: access kind, address,
  and `STATUS_IO_DEVICE_ERROR`. This extends D76's translation; other `SIGBUS`
  codes stay access violations. A guarded host copy that hits it still returns
  `STATUS_ACCESS_VIOLATION` (D92), a known difference reachable only by
  external truncation.

### Win32 wrappers (Task 17)

- **CreateFileMappingW**:
  - `INVALID_HANDLE_VALUE` → NULL file handle (pagefile). A NULL handle passes
    through as NULL.
  - The low protection bits are split from the `SEC_*` bits; `SEC_COMMIT` is
    added when no `SEC_*` bit is given.
  - Desired access: `STANDARD_RIGHTS_REQUIRED | SECTION_QUERY |
    SECTION_MAP_READ`, plus `SECTION_MAP_WRITE` for the read/write protections
    and `SECTION_MAP_EXECUTE` for the execute ones. This is "requests access
    with the protection that flProtect specifies", and makes
    `MapViewOfFile(FILE_MAP_WRITE)` of a `PAGE_READONLY` mapping fail with
    `ERROR_ACCESS_DENIED`.
  - `OBJ_OPENIF`, `OBJ_INHERIT` from `lpAttributes`, names through the event
    helpers (`Global\`/`Local\`, D75), size `(hi << 32) | lo`, NULL when 0.
  - Result: `STATUS_OBJECT_NAME_EXISTS` → the handle with `ERROR_ALREADY_EXISTS`;
    plain success → the handle with last error 0; failure → NULL with
    `RtlNtStatusToDosError`.
- **CreateFileMappingA** converts the name with the ANSI code page, as the
  other A wrappers do.
- **OpenFileMappingA/W**: `FILE_MAP_COPY` is treated as `FILE_MAP_READ` (doc);
  a NULL name is handled as `OpenEvent` does.
- **MapViewOfFile(Ex)**:
  - `FILE_MAP_COPY` → `WRITECOPY`; else `FILE_MAP_WRITE` or
    `FILE_MAP_ALL_ACCESS` → `READWRITE`; else `FILE_MAP_READ` → `READONLY`.
    `FILE_MAP_EXECUTE` selects the `EXECUTE_*` form. No read, write or copy
    bit → `ERROR_INVALID_PARAMETER`.
  - `FILE_MAP_LARGE_PAGES` → `MEM_LARGE_PAGES` (`ERROR_NOT_SUPPORTED`).
    `FILE_MAP_TARGETS_INVALID` is accepted and ignored: minwine has no CFG.
  - `ViewShare`, offset `(hi << 32) | lo`, the requested base.
- **UnmapViewOfFile** and **FlushViewOfFile** pass through. `FlushViewOfFile`
  treats `STATUS_NOT_MAPPED_DATA` as success.
- **Error codes:** `rtl::error` gains the new statuses. The values expected
  are `MAPPED_ALIGNMENT` → 1132, `USER_MAPPED_FILE` → 1224,
  `MAPPED_FILE_SIZE_ZERO` → 1006, `INVALID_VIEW_SIZE` → 5,
  `INVALID_FILE_FOR_SECTION` → 193, `NOT_MAPPED_DATA` → 487,
  `SECTION_TOO_BIG` → 8, `TOO_MANY_OPENED_FILES` → 4; for
  `SECTION_PROTECTION` and the `INVALID_PARAMETER_n` values, Windows' code.
  Each is checked against the oracle by `ntdll_rtl`, as every table entry is.

### Tests

| level | what | proves |
|---|---|---|
| nt-layer unit (`VecMemory`) | create file/pagefile/named sections; every status of the create and open lists; null, bad, stale, pseudo and wrong-type file and section handles; access and protection matrices; size 0, empty file, overflow, too big, extension; `OBJ_OPENIF` and collision; name gone after the last handle with a core still held; duplicate mapping and `SAME_ACCESS`; `NtQueryObject`; close; orphaned handle copy-out; misaligned and unreadable pointers; `USER_MAPPED_FILE` with a handle, with only a view (a held backing), and after both go | object, access and status logic |
| runtime unit (mock `Host`) | map/unmap/flush/protect/query/free bookkeeping; every map status; placement, conflict and zero-bits rollback; probe failure maps nothing; late copy-out failure unmaps exactly that view id; failed host map changes nothing; munmap failure keeps the region; views as their own allocations | VA manager and ledger agree |
| sys native | two views of one backing see each other's writes; `pread` sees view writes and a view sees `pwrite`; `MAP_PRIVATE` writes stay private and unwritten pages follow the file; memfd sharing; `sync_range`; host offset unchanged; `NOREPLACE` refuses an occupied range; ledger covers views exactly; guarded copies into views | real sharing, no byte-copy stand-in |
| guest `k32_file_mapping` (oracle) | two views see writes; read-only view write faults; COW isolation and file unchanged; offsets and size-0 views; invalid handles and flags; closing file and mapping handles with a live view; unmap errors; VirtualQuery fields; file contents after flush and close; unchanged file position; named create/open, `ERROR_ALREADY_EXISTS`, type mismatch; pagefile sharing between two views; extension; `ERROR_USER_MAPPED_FILE` | Win32 behaviour, effects seen through another view or the file |
| guest self-check (`oracle = no`) | every line where the oracle differs from this entry, and the Windows checks once observed | Windows over Wine (D49) |
| corpus | rerun all 19 cases; each mapping failure recorded in the ledger | no remaining mapping blocker |

### Windows checks (question 2)

Until a Windows run says otherwise, the rules above stand:

- `STATUS_MAPPED_ALIGNMENT` versus rounding for unaligned offsets and bases;
- the status of a view past the section, and of a pagefile section without a
  size;
- the exact `VirtualProtect` bound: the view's protection or the section's,
  and `WRITECOPY` on a shared view;
- `NtFreeVirtualMemory` and `MEM_COMMIT` on views;
- `FlushViewOfFile` on private memory, and a flush range past the view;
- `MapViewOfFile` with `FILE_MAP_EXECUTE` alone or 0;
- the granted access of `CreateFileMapping`'s handle, and the section generic
  mapping (`NtQueryObject` type information);
- `PAGE_NOACCESS` and `PAGE_EXECUTE` sections and views;
- the parameter-numbered statuses;
- the Win32 codes of `SECTION_PROTECTION` and `SECTION_TOO_BIG`.

None of these is a host-mapping or lifetime choice. Each changes one status or
one check.

### Resource note

Each live backing holds one host descriptor: a section, or the views of an
unmapped section, until the last view goes. This is the same limit open
file handles already have. `EMFILE` surfaces as
`STATUS_TOO_MANY_OPENED_FILES`. Raising the soft `RLIMIT_NOFILE` is a
separate CLI decision, not taken here.

### Questions for the user

1. **Scope moves** (above): the five Nt calls from `later` to M8, and the
   NUMA, FromApp, `2`/`3` and `Ex` Win32 variants from M8 to `later`.
   Recommended: approve.
2. **A Windows run** of a small probe for the Windows checks, as was done for
   the MSVC fixtures (D167), before Task 17 records goldens. Recommended: yes.
   Without it, the rules above stand and the items stay listed as open.
3. **D170 itself.** Recommended: approve before Task 16 starts.

### Sources (Microsoft Learn, retrieved 2026-11-04)

- CreateFileMappingW: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw
- MapViewOfFileEx: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-mapviewoffileex
- UnmapViewOfFile: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-unmapviewoffile
- FlushViewOfFile: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-flushviewoffile
- OpenFileMappingW: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-openfilemappingw
- File Mapping Security and Access Rights: https://learn.microsoft.com/en-us/windows/win32/memory/file-mapping-security-and-access-rights
- Reading and Writing From a File View: https://learn.microsoft.com/en-us/windows/win32/memory/reading-and-writing-from-a-file-view
- MEMORY_BASIC_INFORMATION: https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-memory_basic_information
- VirtualProtect: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualprotect
- VirtualFree: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualfree
- SetEndOfFile: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-setendoffile
- ZwCreateSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwcreatesection
- ZwMapViewOfSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwmapviewofsection
- ZwUnmapViewOfSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwunmapviewofsection
- MmCanFileBeTruncated: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-mmcanfilebetruncated
- MmFlushImageSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-mmflushimagesection
- Life Cycle of an Object: https://learn.microsoft.com/en-us/windows-hardware/drivers/kernel/life-cycle-of-an-object
- Section Objects and Views: https://learn.microsoft.com/en-us/windows-hardware/drivers/kernel/section-objects-and-views

The `SEC_*`, `SECTION_*` and `FILE_MAP_*` values are the SDK's `winnt.h`
interface constants. No code or table was taken from any other runtime.
