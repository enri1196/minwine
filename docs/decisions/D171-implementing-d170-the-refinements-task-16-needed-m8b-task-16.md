# D171. Implementing D170: the refinements Task 16 needed (M8b Task 16)

- **Status:** active
- **Recorded:** 2026-11-04
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded on 2026-11-04 with the Task 16 code, for the user's review. **Approved
by the user on 2026-11-04.** D170 is implemented as written; these points are where it left a detail open or
where the code had to choose. None changes a host-mapping, lifetime or
locking rule of D170.

- **Where the code lives.** `nt_types::section` (rights, generic mapping,
  `SEC_*`, `FILE_MAP_*`), `nt_abi` (`NtRequest::CreateSection`/`OpenSection`,
  `LocalRequest::MapViewOfSection(MapView)`, `UnmapViewOfSection`,
  `FlushVirtualMemory`), `nt_layer::sections` (objects, the three create
  phases, the registry, `NtLayer::view_grant` for map steps 2 to 7),
  `sys::mm::Backing`, `runtime::vm` (`Host::Source`, `Host::source`,
  `Host::map_view`, `Host::sync_view`; `Vm::map_view`, `view_at`,
  `unmap_view`), `runtime::local` (map steps 8 to 13, unmap and flush plans,
  the view protection bound) and `runtime::dispatch` (the call order and
  locks). The shared namespace becomes one map of weak entries of either
  kind (`waits::Named`), so events, mutexes, semaphores and sections collide
  and mismatch with each other as D170 requires.
- **Phase 3 re-checks the name with phase 1's rules.** A racing creator's
  name is `STATUS_OBJECT_NAME_COLLISION` without `OBJ_OPENIF`, a type
  mismatch for another type, otherwise its object with
  `STATUS_OBJECT_NAME_EXISTS`. D170 named only the last case.
- **Granted access is masked to the section's valid bits**
  (`SECTION_ALL_ACCESS | SECTION_MAP_EXECUTE_EXPLICIT`, standard rights
  included) after the generic mapping, at create, open and duplicate. So a
  `SYNCHRONIZE` request is dropped rather than granted. The exact Windows
  behaviour stays in D170's Windows checks.
- **A wait on a section is `STATUS_OBJECT_TYPE_MISMATCH` before any access
  check**, as D170's "waits on a section" line says; a section handle never
  holds `SYNCHRONIZE`, which would otherwise give `STATUS_ACCESS_DENIED`.
- **Map step 10's end check follows step 11.** The end of a view at a
  requested base is known only after its size; a base outside the range is
  still refused at step 10.
- **The file-size checks of create run on the file's `fstat` before the
  descriptor is duplicated**, so `STATUS_MAPPED_FILE_SIZE_ZERO` and
  `STATUS_SECTION_TOO_BIG` come before any `EMFILE` (D170's step order).
  An extension stays done if the duplicate then fails.
- **Closing the last section handle closes the backing's duplicate under
  the NT-layer lock**, as closing a file handle already closes its
  descriptor. `close` of a duplicate never blocks; every other host call of
  the section code runs outside the lock, and views drop their backing only
  after the VM lock is released (the dispatcher also holds a reference
  across the VM lock while mapping).
- **`SIGBUS` with `BUS_ADRERR` in guest code is `STATUS_IN_PAGE_ERROR`**
  with the parameters access kind, address and `STATUS_IO_DEVICE_ERROR`,
  so the exception record carries three parameters (D170, extending D76).
- **Isolated dispatcher tests without the in-process gateway answer
  `NtMapViewOfSection` with `STATUS_NOT_SUPPORTED`.** Production always has
  it (D93).
- **Guest cases.** The pinned oracle (wine-11.20, D17) is not installed;
  wine-11.21 is. Goldens therefore cannot be recorded, and none is written
  by hand. `ntdll_section` prints every value, ready for goldens, and also
  checks each against the documented one (`oracle = no` until goldens
  exist). `ntdll_section_selfcheck` holds D170's choices. An informal run
  under the unpinned wine-11.21 (not an oracle recording) passed
  `ntdll_section` and differed from D170 in `ntdll_section_selfcheck` on:
  the status of an offset at the section's end (`INVALID_PARAMETER`),
  inherit 0 (accepted), `MEM_RESERVE` and `PAGE_NOACCESS` views, a
  read-write view of a read-only section (mapped), a pagefile section
  without a size (`INVALID_PARAMETER`), a `PAGE_NOACCESS` section
  (accepted), `SEC_COMMIT | SEC_RESERVE` and no attributes
  (`INVALID_PARAMETER`), the protection bound of views (`WRITECOPY` on a
  shared view accepted, others `INVALID_PAGE_PROTECTION`), `MEM_COMMIT`
  read-write in a read-only view, the flush of a range past a view and of
  private memory, and the flush `IO_STATUS_BLOCK` (left unwritten). These
  are Wine's behaviour, not Windows'; D170's Windows checks stay open.
