# D173. Windows probe results and the D170 amendments

- **Status:** active
- **Recorded:** 2026-11-04
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Recorded on 2026-11-04, initially as a draft. **Approved by the user on
2026-11-04, including format-2 amendments 24-28 and the recommended choices
2(b), 11 as stated, and 16(a).** These rules amend D170/D171 for Task 17.
K1/K2/K3 follow Server 2025, as separately selected earlier. No code, api
file or test changed during evidence review; implementation follows this
approval. Inference/choice parts remain explicitly distinguished from
observations, and the Windows 10 run remains deferred.

### The evidence

GitHub Actions run 41885209361 of `file-mapping-probe` (manual dispatch) at
`e15e9ca`. The text files of both jobs are kept byte for byte in
`tests/windows-probes/file_mapping/results/run-41885209361/` (`probe.exe` is
not), with normalised copies, their diff and a condensed `3.protect` matrix
in `normalised/` (see the README there).

| job | OS | build | ntdll | exit | lines |
|---|---|---|---|---|---|
| windows-latest | Windows Server 2025 Datacenter 24H2 | 26100.33674 | 10.0.26100.33648 | 0 | 829 |
| windows-2022 | Windows Server 2022 Datacenter 21H2 | 20348.5761 | 10.0.20348.5622 | 0 | 829 |

Both print `END groups=25 nonzero=0` and nothing on stderr. After
normalising addresses and handle values, 25 `CHECK` lines differ between the
two kernels: 17 are behaviour (section "The two kernels"), 8 are address
space layout or object counters. Every other line is identical, so unless a
line below names a kernel, both kernels printed it.

The probe is the only evidence here. Microsoft Learn was not fetched for this
entry. Wine was not run and is not evidence.

**Repeat evidence, 2026-11-04:** run 41898703427 at `d8e845f` repeats the
same probe source SHA-256 on the same two runner images and ntdll versions.
Both jobs exit 0, stderr is empty, and each stdout again has 829 lines with
`END groups=25 nonzero=0`. Archived text and comparisons are under
`tests/windows-probes/file_mapping/results/run-41898703427/`. The only
repeat differences are addresses, free-region sizes and object counters;
the 256 protection rows and K1/K2/K3 results reproduce. The invalid
`p2_free` case is still excluded; no new coverage or Windows 10 evidence is
added. This corroborates the evidence without approving these amendments.

**One case is not valid.** `9.nt_unmap: case=p2_free` unmapped the probe's own
view, not free memory: the "free" address came from `free_area` before the
view was mapped, the view was placed there, and the line's `q.state=0x10000`
shows the view gone. That case says nothing about free memory.

### Summary

Counting each D170/D171 rule the probe reaches once (a row of the
Windows-status table or one rule of the per-call lists, split where the
probe splits it): **37 agree, 23 contradict, 3 agree with one kernel only,
and about 18 are not covered.** The probe also answers 9 points D170 is
silent on.

The main contradictions: NOACCESS and modifier views (items 8, 9, 3), the
flush statuses (item 5), `NtFreeVirtualMemory` on a view (item 4), the
`MapViewOfFile` access translation (item 6), the section's valid access bits
and the open/wait access checks (item 7), the plain `INVALID_PARAMETER` where
D170 chose numbered statuses (item 9), and the view-size check against the
exact section size (item 2).

### The ten Windows checks

1. **Alignment: agrees, both kernels.** An offset not a multiple of 64 KiB
   (`1.nt_offset off_in=0x1000`, `0x10`, `0xFFFF`, `0x8000`) and a base not a
   multiple of 64 KiB (`1.nt_base base_in=free64k+0x1000`, `+0x10`, `+0x8000`)
   give `status=0xC0000220(MAPPED_ALIGNMENT)`; Win32 gives
   `err=1132(MAPPED_ALIGNMENT)` (`1.w32_offset`, `1.w32_base`). No rounding.
   On failure `base`, `size` and `off_out` are left as given.
2. **View past the section: status agrees, the bound contradicts.**
   - `INVALID_VIEW_SIZE` for an offset at or past the end
     (`2.nt_past_end section=pagefile:0x20000:READWRITE off_in=0x20000
     size_in=0x0`; `pagefile:0x21000 off_in=0x30000`) and for a range past it
     (`pagefile:0x21000 off_in=0x20000 size_in=0x2000`, `size_in=0x21001`).
     Win32 `err=5(ACCESS_DENIED)` (`2.w32_past_end`). Size 0 maps the rest
     (`off_in=0x20000 size_in=0x0 -> size=0x1000`). These agree.
   - **Contradicts:** for a file section of 0x20800 bytes,
     `size_in=0x20800` maps (`size=0x21000`) but `size_in=0x21000` is
     `INVALID_VIEW_SIZE`, and so is `off_in=0x20000 size_in=0x1000`. Windows
     checks offset + requested size against the exact section size; D170
     step 11 checks it against the size rounded up to a page.
   - Pagefile section without a size: `2.nt_pagefile_nosize` NULL and 0 give
     `0xC00000F2(INVALID_PARAMETER_4)`; `2.w32_pagefile_nosize` gives
     `err=87`. Agrees.
3. **VirtualProtect bound: the bound agrees, WRITECOPY contradicts.**
   `normalised/protect-matrix.txt` condenses the 256 `3.protect` lines.
   - The bound is the view's map-time protection, not the section's
     (`3.file_protect section=file:0x2000:0x40(EXECUTE_READWRITE)
     view=0x4(READWRITE) new=0x40(EXECUTE_READWRITE) -> ret=0
     err=87(INVALID_PARAMETER)`). Agrees with D170.
   - The allowed set for a view of protection P is NOACCESS plus exactly
     the views that a section of protection P allows (D170's compatibility
     table). So a READONLY view takes NOACCESS, READONLY and WRITECOPY; an
     EXECUTE view only NOACCESS and EXECUTE; an EXECUTE_WRITECOPY view never
     READWRITE or EXECUTE_READWRITE; a NOACCESS view only NOACCESS. D170's
     "by read, write and execute rights" is close but not this set.
   - A copy-on-write view cannot take READWRITE (`view=0x8(WRITECOPY)
     new=0x4(READWRITE) -> ret=0 err=87`). Agrees.
   - **Contradicts:** a shared view takes WRITECOPY and then reports it
     (`3.file_protect section=file:0x2000:0x4(READWRITE) view=0x4(READWRITE)
     new=0x8(WRITECOPY) -> ret=1 ... q.prot=0x8(WRITECOPY)`; also
     `section=file:0x2000:0x2(READONLY) view=0x2(READONLY)`). D170 makes it
     `STATUS_NOT_SUPPORTED`.
   - A failed call returns `err=87`; both `SECTION_PROTECTION` and
     `INVALID_PAGE_PROTECTION` map to 87 (`10.dos`), so the NT status of
     `NtProtectVirtualMemory` is not observed. After a failure
     `lpflOldProtect` holds `0x1` (`old=0x1`; the probe set it to
     0xFFFFFFFF).
   - Written copy-on-write page: `3.cow_write after_write page0 ...
     q.prot=0x4(READWRITE)`, `q.aprot=0x8(WRITECOPY)`, and the file keeps
     `byte=0x41`. This confirms D170's Windows column; minwine's report of
     `WRITECOPY` stays the known difference D170 records.
4. **NtFreeVirtualMemory and MEM_COMMIT on views.**
   - **Free contradicts.** `4.nt_free` gives
     `0xC000001B(UNABLE_TO_DELETE_SECTION)` for `release_base`,
     `release_base_sized`, `decommit_page`, `decommit_all` and
     `decommit_inner`, and `0xC000009F(FREE_VM_NOT_AT_BASE)` for
     `release_inner` (MEM_RELEASE at view+0x1000). The view stays mapped.
     `4.w32_free` gives `err=87` and `err=487` respectively. D170 says
     `STATUS_INVALID_PARAMETER`.
   - **MEM_COMMIT agrees.** Inside the bound it is a protection change that
     keeps the data (`4.nt_commit ... prot=0x2(READONLY) -> SUCCESS ...
     byte0=0x5A`); outside it is `0xC000004E(SECTION_PROTECTION)` (`view=RW
     prot=EXECUTE_READ`, `view=READONLY prot=READWRITE`, `view=WRITECOPY
     prot=READWRITE`); `MEM_RESERVE` and `MEM_RESERVE|MEM_COMMIT` give
     `0xC0000018(CONFLICTING_ADDRESSES)`. `VirtualAlloc` returns the view
     address (`ret_is_view=1`) and fails with 87 and 487. The WRITECOPY
     commit on a shared view succeeds, as in item 3.
5. **Flush: mostly contradicts; the outputs differ between kernels.**
   - **A range past the view's end** is
     `0xC0000019(NOT_MAPPED_VIEW)` (`5.nt_flush_view size_in=0x100000
     addr_in=view+0x1800`, `size_in=0x2 addr_in=view+0x2FFF`,
     `size_in=0x2000 addr_in=view+0x2000`), and `FlushViewOfFile` fails with
     `err=487(INVALID_ADDRESS)`. D170: "means to the end of the view".
   - **Private, reserved and free memory and a NULL base** give
     `NOT_MAPPED_VIEW` (`5.nt_flush_private`, `5.nt_flush_free`,
     `9.nt_flush case=p2_base_null`); `FlushViewOfFile` fails with 487.
     D170: `STATUS_NOT_MAPPED_DATA`.
   - **A pagefile view and the image** give
     `0xC0000088(NOT_MAPPED_DATA)` (`5.nt_flush_pagefile`,
     `5.nt_flush_image`); `FlushViewOfFile` returns `ret=1`. D170: success
     for both at the NT level; its `FlushViewOfFile` rule (NOT_MAPPED_DATA is
     success) agrees.
   - **A shared file view and a written copy-on-write view** succeed, with the
     base rounded down (`base_minus_view=0x1000` for `addr_in=view+0x1800`).
     Agrees.
   - The written-back size and the `IO_STATUS_BLOCK` differ between kernels
     (below). Whether a flush wrote anything to disk is not observable here.
6. **MapViewOfFile access: contradicts.** From the `6.map_access` lines and
   the `q.aprot` of each view (four sections, a `CreateFileMappingW` handle
   and a `SECTION_ALL_ACCESS` handle for each):
   - `READ` → READONLY, `WRITE` → READWRITE, `COPY` → WRITECOPY,
     `ALL_ACCESS` → READWRITE; with `EXECUTE` added: EXECUTE_READ,
     EXECUTE_READWRITE, EXECUTE_WRITECOPY, EXECUTE_READWRITE. Agrees.
   - **`COPY|WRITE` → READWRITE** (`access=COPY|WRITE(0x3) -> ...
     q.aprot=0x4(READWRITE)`). D170 lets COPY win.
   - **0, `EXECUTE` alone, `SECTION_MAP_EXECUTE` (0x8) and
     `SECTION_EXTEND_SIZE` (0x10) map a NOACCESS view** (`access=0(0x0) ->
     ret=P err=0(SUCCESS) q.aprot=0x1(NOACCESS)`), on every section including
     PAGE_EXECUTE. D170: `ERROR_INVALID_PARAMETER`. The `SECTION_QUERY` row is
     FILE_MAP_COPY (both are 1) and maps WRITECOPY.
   - So no `FILE_MAP_*` value maps a PAGE_EXECUTE view: an EXECUTE section
     maps only NOACCESS views through MapViewOfFile.
   - Errors: the handle's access is checked first (`err=5` with the
     `CreateFileMappingW` handle, which lacks `SECTION_MAP_WRITE` or
     `SECTION_MAP_EXECUTE`), then compatibility (`err=87`, from
     `SECTION_PROTECTION`, with the all-access handle). This is D170's order.
7. **Granted access and the generic mapping.**
   - `CreateFileMappingW` grants `0xF0005` for READONLY and WRITECOPY,
     `0xF0007` for READWRITE, `0xF000D` for EXECUTE_READ and
     EXECUTE_WRITECOPY, `0xF000F` for EXECUTE_READWRITE (`7.w32_create`, file
     and pagefile alike): `STANDARD_RIGHTS_REQUIRED | SECTION_QUERY |
     SECTION_MAP_READ`, plus `MAP_WRITE`, plus `MAP_EXECUTE`. **Agrees
     exactly.** An existing name opened with READONLY is granted `0xF0005`
     with `err=183(ALREADY_EXISTS)` (`7.w32_named`). Agrees.
   - **Generic mapping agrees exactly.** `7.nt_create_access` and
     `7.dup_access`: GENERIC_READ `0x20005`, GENERIC_WRITE `0x20002`,
     GENERIC_EXECUTE `0x20008`, GENERIC_ALL `0xF001F`. The type information
     confirms it: the file reference's words w13 to w16 are
     `0x120089 0x120116 0x1200A0 0x1F01FF`, which are FILE_GENERIC_READ,
     WRITE, EXECUTE and FILE_ALL_ACCESS (`INFO reference`), and the section's
     are `w13=0x20005 w14=0x20002 w15=0x20008 w16=0xF001F`.
   - **Valid bits contradict D170 and D171.** `SYNCHRONIZE` is granted at
     create and duplicate (`desired=SYNCHRONIZE(0x100000) ->
     granted=0x100000`); `SECTION_MAP_EXECUTE_EXPLICIT` is dropped
     (`desired=0x20 -> granted=0x0`; `0xF003F -> 0xF001F`); specific bits
     above 0x1F are dropped without error (`0x40 -> 0x0`, `0xFFFF -> 0x1F`).
     The section's w17 is `0x1F001F` where the file's and the event's w17
     equal their ALL_ACCESS, which fits w17 being the valid-access mask
     (inferred from the reference objects; the field is not documented).
   - **Open contradicts.** `OpenFileMappingW` with access 0 or with
     `FILE_MAP_READ|SYNCHRONIZE` fails with `err=5(ACCESS_DENIED)`
     (`7.w32_open`). D170: open always succeeds. `FILE_MAP_COPY` opens with
     `0x4` (agrees); `FILE_MAP_EXECUTE` opens with `0x8` (D170 silent).
   - **Wait contradicts D171.** `7.wait ... handle=section:ALL_ACCESS ->
     ret=0xFFFFFFFF err=5(ACCESS_DENIED)`. D171 makes every wait on a section
     `OBJECT_TYPE_MISMATCH` before the access check.
   - Not decoded: w0, w1, w6, w7 (they vary per run, like counts), w12, w18
     (its third byte differs per build, like a type index) to w21.
8. **NOACCESS and EXECUTE sections and views.**
   - Sections agree: NOACCESS, 0, a combination and the modifiers give
     `0xC0000045(INVALID_PAGE_PROTECTION)`; PAGE_EXECUTE is accepted, file
     and pagefile (`8.nt_section`, `8.nt_file_section`).
   - **Views contradict.** A NOACCESS view maps on every section
     (`8.nt_view view=0x1(NOACCESS) -> SUCCESS ... q.aprot=0x1(NOACCESS)`,
     `3.map`, `9.nt_map case=p10_prot_noaccess`). GUARD, NOCACHE and
     WRITECOMBINE views map when the base protection is compatible
     (`view=0x104(READWRITE+GUARD) -> SUCCESS ... q.prot=0x104`,
     `0x204`, `0x404`, `0x110(EXECUTE+GUARD)` on EXECUTE sections), and are
     `SECTION_PROTECTION` when it is not. 0, `READONLY|READWRITE`, `GUARD`
     alone and `0x800` are `INVALID_PAGE_PROTECTION`. D170 step 5 refuses
     NOACCESS and every modifier.
   - `CreateFileMappingW` refuses PAGE_EXECUTE, NOACCESS, 0, a combination
     and the modifiers with `err=87` (`8.w32_section`, `7.w32_create`), though
     `NtCreateSection` accepts PAGE_EXECUTE. D170 silent.
9. **Parameter-numbered statuses.**
   - Agree: `NtCreateSection` size `INVALID_PARAMETER_4`, attributes 0 and
     `SEC_COMMIT|SEC_RESERVE` `INVALID_PARAMETER_6` (`9.nt_create`); map and
     unmap process handles and bad section handles `INVALID_HANDLE`; base
     outside the range `INVALID_PARAMETER` (`p3_base_kernel`,
     `p3_base_top_user`); `OBJECT_ATTRIBUTES.Length` 0 `INVALID_PARAMETER`.
   - **Contradict (`NtMapViewOfSection`)**, each `0xC000000D(INVALID_PARAMETER)`
     on both kernels: zero bits 22, 25 and 32 (D170: `_4`; 32 is not used as a
     mask, 0xFFFFFFFF is, and 21 gives `NO_MEMORY`); inherit 0 and 3 (D170:
     `_8`); `MEM_RESERVE` and `MEM_COMMIT` (D170: `_9`); `MEM_LARGE_PAGES`
     and `MEM_REPLACE_PLACEHOLDER` (D170: `NOT_SUPPORTED`); a CommitSize of
     0x20000 for a 0x10000 section (D170: ignored); a view size of
     0xFFFFFFFFFFFF0000 (D170: `INVALID_VIEW_SIZE`). Allocation type bit 0 is
     accepted (`p9_type_bit0 -> SUCCESS`; D170: `_9`).
   - **Contradict (`NtCreateSection`)**: `SEC_COMMIT|1` succeeds (D170: an
     unknown bit is `_6`). The moved attributes: `SEC_RESERVE` succeeds,
     `SEC_IMAGE` with no file is `0xC0000020(INVALID_FILE_FOR_SECTION)`,
     `SEC_COMMIT|SEC_LARGE_PAGES` is `0xC0000061(PRIVILEGE_NOT_HELD)` (D170:
     `NOT_SUPPORTED`, a scope choice).
   - Kernel-dependent: below.
10. **Win32 codes: agree.** `10.dos`: `SECTION_PROTECTION` → 87,
    `SECTION_TOO_BIG` → 8, and every value D170 lists (1132, 1224, 1006, 5,
    193, 487, 4). The whole calls agree: `10.section_protection` (87),
    `10.section_too_big` (`NtCreateSection` `SECTION_TOO_BIG`,
    `CreateFileMappingW` `err=8`).

### Other D170 rows the probe reaches

- **Agree:** empty file (`X.empty_file`: `MAPPED_FILE_SIZE_ZERO`, `err=1006`);
  a name of another type (`X.name_type`: `err=6` for create and open); unmap
  through an inner address unmaps the whole view (`X.unmap_inner`,
  `9.nt_unmap p2_view_inner`); NULL, private and kernel addresses are
  `NOT_MAPPED_VIEW` (`9.nt_unmap`); views outlive the section handle
  (`X.truncate`, `section_handle=closed`); `NtQueryVirtualMemory` of views
  (`q.type=0x40000` MEM_MAPPED, `q.state=0x1000`, `q.aprot` the view's
  protection, runs per protection); the create file-handle checks
  (`9.nt_create p7_file_bogus` `INVALID_HANDLE`, `p7_file_event` and
  `p7_file_pseudo_process` `OBJECT_TYPE_MISMATCH`); negative and
  `0x7FFFFFFFFFFFFFFF` sizes `SECTION_TOO_BIG`; a read-only section larger
  than its file `SECTION_TOO_BIG`.
- **Truncation, partly contradicts.** With only a view left:
  `X.truncate case=shrink_mapped -> ret=0 err=1224(USER_MAPPED_FILE)`
  (agrees), `grow_mapped` and `shrink_after_unmap` succeed (agree), but
  **`same_size_mapped` succeeds**. D170 refuses a new size equal to the
  current one.

### The two kernels

Each difference, with the lines (normalised; `normalised/diff.txt`):

- **K1. Flush outputs on success.** `5.nt_flush_view size_in=0x0
  addr_in=view+0x1800`: 2022 `size=0x2000 io.status=0x0 io.info=0x2000`,
  2025 `size=0x0 io.status=0x0 io.info=0x0`. `size_in=0x10`: 2022
  `size=0x1000 ... io.info=0x1000`, 2025 `size=0x10 ... io.info=0x0`.
  `size_in=0x0 addr_in=view+0x0`: 2022 `size=0x3000 ... io.info=0x3000`,
  2025 `size=0x0 ... io.info=0x0`. `5.nt_flush_cow`: 2022 `size=0x2000
  io.info=0x2000`, 2025 `size=0x0 io.info=0x0`. Both write the base rounded
  down. So 2022 writes back the flushed range (size rounded up to a page,
  size 0 meaning to the end of the view) and puts its length in
  `Information`; 2025 writes the size back as given and `Information` 0.
  D170 writes back the rounded size (as 2022) with `{SUCCESS, 0}` (as 2025):
  a mix neither kernel shows. What reaches the disk for size 0 is not
  observed on either kernel; `FlushViewOfFile` returns `ret=1` on both.
- **K2. Flush `IO_STATUS_BLOCK` on failure.** For every `NOT_MAPPED_VIEW`
  and `NOT_MAPPED_DATA` line in item 5 (10 lines): 2022 writes
  `io.status=0x0 io.info=0x0`, 2025 writes the failure status, for example
  `io.status=0xC0000019 io.info=0x0`. D170 is silent. Both kernels write the
  block (the probe preset it to 0x12345678/0x77).
- **K3. Parameter numbering.** `9.nt_flush case=p2_base_kernel`: 2022
  `INVALID_PARAMETER_2`, 2025 `INVALID_PARAMETER`.
  `case=p3_size_huge_private`: 2022 `INVALID_PARAMETER_3`, 2025
  `INVALID_PARAMETER`. `9.nt_free case=p2_base_kernel` (outside D170, the
  existing call): 2022 `INVALID_PARAMETER_2`, 2025 `INVALID_PARAMETER`.
  D170's flush rule (`_2`) matches 2022.
- **Not behaviour.** `7.type_info` w0, w1, w6, w7 and w18 (counters and a
  per-build index; the generic mapping and w17 are identical); the free
  region size after an unmap (`9.nt_unmap p2_free`, `p2_view_inner`,
  `p2_view`, `X.unmap_inner`, `5.after_view`), which is address-space layout;
  handle values.

Options for K1, K2 and K3: (a) follow Server 2025; (b) follow Server 2022;
(c) implement one and let the self-check accept either kernel's value.
**Recommended: (a)** for all three. It is the current kernel, the one
Windows 11 24H2 shares. No corpus image imports `NtFlushVirtualMemory`
(D170: `FlushViewOfFile` only), and `FlushViewOfFile` gives the same result
on both. For K1 the data work stays as D170 has it: size 0 flushes to the
end of the view, which is never less than Windows writes. **The user
decides** K1 to K3.

### Approved amendments (original proposal text)

Each is: D170's rule → what Windows does → the proposed rule. "Choice"
marks a part the probe does not settle.

1. **NOACCESS views** (map step 5). Refused → accepted on every section
   (`8.nt_view`, `3.map`, `9.nt_map p10_prot_noaccess`). Proposed: accept;
   host `PROT_NONE`; the view's maximum is NOACCESS. Its handle access was
   initially unobserved; format 2 now observes SECTION_MAP_READ, with
   MAP_WRITE alone insufficient (addendum item 25 below).
2. **Modifier views** (step 5). Refused as `INVALID_PAGE_PROTECTION` →
   accepted when the base protection is compatible (`8.nt_view`). The VA
   manager refuses modifiers everywhere today (`Protect::from_win32`).
   Options: (a) support them on views; (b) `STATUS_NOT_SUPPORTED`, failing
   visibly like `SEC_NOCACHE`. Recommended: (b) now. The compatibility check
   uses the base protection either way.
3. **View-size bound** (step 11). Offset + size against the size rounded to a
   page → against the exact section size (`2.nt_past_end file:0x20800
   size_in=0x21000`). Proposed: offset at or past the exact size, or offset
   + requested size past it → `INVALID_VIEW_SIZE`; then round up; size 0
   stays "the rest, rounded up to a page".
4. **Huge view size.** `INVALID_VIEW_SIZE` → `INVALID_PARAMETER`
   (`9.nt_map p7_size_huge`). Proposed: a size larger than the guest range
   → `INVALID_PARAMETER`, before step 11. The exact threshold is a choice.
5. **CommitSize.** Ignored → `INVALID_PARAMETER` when larger than the view
   (`p5_commit_gt_view`). Proposed: CommitSize above the view's size →
   `INVALID_PARAMETER`. Choice: compared with the computed size (the probe's
   case had view size 0).
6. **Inherit** (step 3). `_8` → `INVALID_PARAMETER` (`p8_inherit_0`,
   `p8_inherit_3`).
7. **Allocation type** (step 4). `MEM_RESERVE` and other bits `_9` →
   `INVALID_PARAMETER` for `MEM_RESERVE` and `MEM_COMMIT`, bit 0 accepted.
   Proposed: bit 0 ignored; `MEM_RESERVE`, `MEM_COMMIT` and (choice) every
   other unknown bit `INVALID_PARAMETER`.
8. **`MEM_LARGE_PAGES`, `MEM_REPLACE_PLACEHOLDER`.** `NOT_SUPPORTED` →
   `INVALID_PARAMETER` on an ordinary section. Proposed:
   `INVALID_PARAMETER`. Minwine has no large-page sections (refused at
   create) and no placeholders, so every such call is the case Windows
   refuses the same way; nothing is hidden.
9. **Zero bits** (step 8). `_4` → `INVALID_PARAMETER` for 22, 25 and 32;
   21 `NO_MEMORY`; mask 0xFFFFFFFF works. Proposed: 22 to 32
   `INVALID_PARAMETER`; 33 and up stay masks (choice, not observed).
   `local::zero_bits_limit` treats 32 as a mask today and gives `_3` for
   22..31 in `NtAllocateVirtualMemory`; that call was not probed.
10. **Unknown attribute bit** (create step 2). `_6` → `SEC_COMMIT|1`
    succeeds. Proposed: bit 0 ignored; other unknown bits stay `_6`
    (choice).
11. **Moved `SEC_*`** (create step 2). `NOT_SUPPORTED` is a scope choice, and
    Windows differs: `SEC_RESERVE` succeeds, `SEC_IMAGE` without a file is
    `INVALID_FILE_FOR_SECTION`, `SEC_LARGE_PAGES` is `PRIVILEGE_NOT_HELD`
    for an unprivileged process. Recommended: keep `NOT_SUPPORTED` for
    `SEC_RESERVE` and `SEC_IMAGE`; give `SEC_LARGE_PAGES`
    `STATUS_PRIVILEGE_NOT_HELD`, the result programs already handle by
    falling back. The user decides.
12. **Flush past the view.** "To the end of the view" → `NOT_MAPPED_VIEW`
    (`5.nt_flush_view`). Proposed: a rounded range not wholly inside one view
    → `NOT_MAPPED_VIEW`.
13. **Flush of a pagefile view.** Success → `NOT_MAPPED_DATA`
    (`5.nt_flush_pagefile`).
14. **Flush of an image.** Success → `NOT_MAPPED_DATA`
    (`5.nt_flush_image`).
15. **Flush of private, reserved or free memory, or NULL.** `NOT_MAPPED_DATA`
    → `NOT_MAPPED_VIEW`; `FlushViewOfFile` then fails with 487. D170's
    `FlushViewOfFile` rule (only `NOT_MAPPED_DATA` is success) stays.
16. **WRITECOPY on a shared view** (protect and `MEM_COMMIT`).
    `NOT_SUPPORTED` → accepted (`3.file_protect`, `4.nt_commit`). Options:
    (a) keep `NOT_SUPPORTED` as a known difference; (b) replace those pages
    with a `MAP_PRIVATE | MAP_FIXED` mapping of the same backing and offset,
    which gives copy-on-write of the current file page, at the cost of
    per-page shared/private state in the VA manager and the ledger.
    Recommended: (a) until a program needs it.
17. **The protect bound, stated exactly.** "By read, write and execute
    rights" → NOACCESS plus D170's compatibility set of the view's map-time
    protection (`protect-matrix.txt`). Proposed as the rule; violation
    stays `SECTION_PROTECTION` (NT status not observed; Win32 87 either way).
18. **`NtFreeVirtualMemory` on a view.** `INVALID_PARAMETER` →
    `MEM_RELEASE` at an address other than the view's base →
    `FREE_VM_NOT_AT_BASE`; every other release or decommit →
    `UNABLE_TO_DELETE_SECTION`. The view is unchanged. A sized release at an
    inner address is not observed.
19. **Valid access bits** (D170 ABI section, D171). `SECTION_ALL_ACCESS |
    SECTION_MAP_EXECUTE_EXPLICIT`, `SYNCHRONIZE` dropped → `SECTION_ALL_ACCESS
    | SYNCHRONIZE`; `SECTION_MAP_EXECUTE_EXPLICIT` and specific bits above
    0x1F dropped without error; `MAXIMUM_ALLOWED` grants `0xF001F` at create
    and open. Applied at create, open and duplicate. `ACCESS_SYSTEM_SECURITY`
    was granted too (`7.nt_create_access`), but the runner's privileges are
    not recorded; choice: leave it out.
20. **Open access check.** Always succeeds → access 0 and any request with
    `SYNCHRONIZE` fail with `ACCESS_DENIED` (`7.w32_open`). Proposed: those
    two cases `STATUS_ACCESS_DENIED`; the rest as D170. This stands in for
    Windows' default security descriptor; other rights are not observed.
21. **Wait on a section** (D171). `OBJECT_TYPE_MISMATCH` first → a handle
    without `SYNCHRONIZE` gets `ACCESS_DENIED` (`7.wait`). Proposed: no
    `SYNCHRONIZE` → `STATUS_ACCESS_DENIED`; with it, `OBJECT_TYPE_MISMATCH`
    stays (choice, not observed).
22. **Truncation to the same size.** Refused → allowed (`X.truncate
    same_size_mapped`). Proposed: new size below the current size →
    `USER_MAPPED_FILE`. Seen through `SetEndOfFile` only;
    `FileAllocationInformation` is not observed.
23. **`MapViewOfFile` translation** (Win32 wrappers). Proposed, from item 6:
    `FILE_MAP_WRITE` (or ALL_ACCESS) → READWRITE, else `FILE_MAP_COPY` →
    WRITECOPY, else `FILE_MAP_READ` → READONLY, else NOACCESS;
    `FILE_MAP_EXECUTE` turns the first three into their `EXECUTE_` forms and
    leaves NOACCESS as NOACCESS. No case fails in the wrapper.

### Silent points the probe answers

- `CreateFileMappingA/W`: PAGE_EXECUTE, NOACCESS, 0, a combination or a
  modifier in `flProtect` → NULL, `ERROR_INVALID_PARAMETER` (`8.w32_section`,
  `7.w32_create`).
- `OpenFileMappingA/W`: `FILE_MAP_EXECUTE` → `SECTION_MAP_EXECUTE`
  (`granted=0x8`). The probe never calls `NtOpenSection`, so whether
  kernelbase or ntdll translates it is not observed; put it in the wrapper,
  beside the `FILE_MAP_COPY` rule.
- Create with access 0 gives a handle with no access (`granted=0x0`).
- `DuplicateHandle` with `MAXIMUM_ALLOWED` grants 0 (`7.dup_access`), and a
  duplicate may widen access: a `SECTION_MAP_READ` handle duplicated with
  `SECTION_MAP_WRITE` is granted `0x2`.
- A failed map leaves `*BaseAddress`, `*ViewSize` and `*SectionOffset` as
  given (`1.nt_offset`, `2.nt_past_end`, `9.nt_map`).
- A NOACCESS view can only stay NOACCESS (`protect-matrix.txt`).
- After a failed `VirtualProtect` on a view, `lpflOldProtect` is 0x1.
- `VirtualAlloc(MEM_COMMIT)` inside a view returns the page address; its
  failures are 87 (`SECTION_PROTECTION`) and 487 (`CONFLICTING_ADDRESSES`).
- More `RtlNtStatusToDosError` values (`10.dos`): `IN_PAGE_ERROR` → 999,
  `IO_DEVICE_ERROR` → 1117, `UNABLE_TO_DELETE_SECTION` → 87,
  `FREE_VM_NOT_AT_BASE` → 487, `OBJECT_NAME_EXISTS` → 698.

### Not observed (needs another run)

- File handle access per section protection (the probe's files were opened
  read, write and execute); extension of a file by a writable section and
  `DISK_FULL`; directory, console and `NUL` handles; `SEC_COMMIT` sizes
  above 0x4000_0000_0000.
- `NtOpenSection` directly (not found, path syntax, type mismatch, the
  `FILE_MAP_EXECUTE` translation); a pseudo or wrong-type section handle in
  map; the handle access a NOACCESS view needs; the size argument ignored
  for an existing name; name lifetime.
- A requested base in use; unmap of free memory (the probe's case was
  invalid) and of an image; a flush range that runs into an adjacent view;
  what a flush writes for size 0 on 2025.
- `NtProtectVirtualMemory` statuses (the probe used `VirtualProtect` only);
  a sized `MEM_RELEASE` inside a view; a wait with `SYNCHRONIZE`;
  `FileAllocationInformation` truncation; other unknown `SEC_*` and `MEM_*`
  bits; zero-bits masks between 33 and 0xFFFFFFFE.
- Coherence with `ReadFile`/`WriteFile`, delete of a mapped file, in-page
  errors, timestamps (documented; not probed).
- Any client Windows (no hosted image), and the runner's privileges.

### Format-2 addendum: Server 2025 run 41902627214

The "Not observed" list and rule counts above describe the original
format-1 review. D175's expanded probe ran at `953f2a8` on Server 2025
build 26100.33674, ntdll 10.0.26100.33648, with cl 19.51.36260. MSVC
build and all 33 groups completed, stdout has 1061 lines, stderr is empty,
and the final line is `END groups=33 nonzero=0`. Source SHA-256 is
`6F6C6100B75424F8FF7C58F5418BA36ED422E18444F01A772D36DF76B30CA458`.
All nine uploaded hashes were verified. Raw text, normalized output,
derived matrices and line references are archived at
`tests/windows-probes/file_mapping/results/run-41902627214/`.

The old groups reproduce the previous Server 2025 run after accounting
for addresses/counters/free-region sizes and excluding the intentionally
corrected p2_free case. The eight new groups add 224 CHECK records. No
Server 2022 or Windows 10 run of these new groups exists. The following
numbers refer to raw and normalized stdout lines in this new capture.

**Now observed, agreeing with D170's corresponding rules:**

- **Free unmap (751).** Corrected target has MEM_FREE and outside_view=1;
  NtUnmapViewOfSection gives NOT_MAPPED_VIEW; the original view remains
  MEM_COMMIT/MEM_MAPPED. The invalid format-1 result stays excluded.
- **File creation rights (828-932), except PAGE_EXECUTE below.** R/WC need
  FILE_READ_DATA; RW needs READ+WRITE; XR/XWC need READ+EXECUTE; XRW needs
  all three. Missing rights give ACCESS_DENIED. All seven file masks open
  with the requested data rights plus SYNCHRONIZE/FILE_READ_ATTRIBUTES,
  and those actual grants are recorded separately. Win32 still refuses
  PAGE_EXECUTE with error 87, independently of the file rights.
- **Extension (934-945).** RW/XRW extend 0x1000 to 0x3000, first/last
  extended bytes read zero. R/WC refuse with SECTION_TOO_BIG / Win32 8;
  file size stays 0x1000. File position stays 9 on success and failure.
- **Direct open/name errors (947-962,967).** QUERY/READ/WRITE/EXECUTE and
  generic masks open with D170's mapped grants; MAXIMUM_ALLOWED grants
  0xF001F. Missing object gives OBJECT_NAME_NOT_FOUND; missing name with
  valid attributes gives OBJECT_PATH_SYNTAX_BAD; NULL attributes give
  INVALID_PARAMETER; event name gives OBJECT_TYPE_MISMATCH. The NULL
  attributes result already matches nt-abi::read_object_attributes.
- **Name lifetime (964-966).** After the last section handle closes,
  opens fail with OBJECT_NAME_NOT_FOUND / error 2 while a live view still
  contains 0x5A, and fail again after unmap.
- **Section handle types (969-975).** NULL/bogus/stale give INVALID_HANDLE;
  process/thread pseudo, file and event handles give OBJECT_TYPE_MISMATCH.
- **Occupied base (1026-1027).** NT CONFLICTING_ADDRESSES, Win32 487;
  private allocation and byte 0xA5 survive.
- **Shared/COW effects (1044-1058).** Shared writes appear in an independent
  section/view and ReadFile. COW byte 0x43 stays private; file/shared view
  keep 0x41. Position remains 9 across mapping/flush. Views survive closing
  all creating handles; late write 0x4C reaches the other view and file.
  Reopening after all unmaps reads the shared and second/third-page markers.
  This observes cache-visible file data, not physical durability/writeback.

**Additions/refinements (24-28), approved with D173:**

24. **PAGE_EXECUTE file access.** D170 and `file_access_for` require read
    for every section, adding execute for executable ones. The native
    section succeeds with FILE_EXECUTE alone (895) and fails with read
    but no execute (850). Proposed: PAGE_EXECUTE needs FILE_EXECUTE only;
    preserve the observed read/write requirements of the other six values.
    This does not change Win32's separate PAGE_EXECUTE rejection.
25. **Read/COW/NOACCESS view rights.** On both a file and pagefile RW
    section, MAP_READ allows NOACCESS/R/WC; MAP_WRITE alone allows RW but
    rejects NOACCESS/R/WC with ACCESS_DENIED (977-1024). QUERY, EXECUTE and
    zero alone permit none of those four views. Proposed: require MAP_READ
    for those three protections, not D170/handle_allows' READ-or-WRITE
    fallback. This also replaces item 1's initial NOACCESS access choice
    with an observation. Restricted handles with executable view protections
    were not probed; applying the same read rule to their executable forms
    remains an inference/choice, with the separate execute requirement kept.
26. **Direct open access check.** On the default named section, NtOpenSection
    with access 0, 0x20, SYNCHRONIZE or READ|SYNCHRONIZE is ACCESS_DENIED
    (947,952-954). This confirms that item 20 belongs in the NT open path,
    alongside item 19's valid-right mask; Win32 FILE_MAP_EXECUTE translation
    remains in the wrapper (7.w32_open grants 0x8 for input 0x20, while raw
    NtOpenSection 0x20 fails). Proposed: extend item 20 to zero effective
    access, including the observed stripped 0x20 request. Other invalid
    masks, custom security descriptors and mixed-error precedence remain
    unobserved; the generalized rule is a minwine choice for the subset.
27. **Existing Win32 name with bogus file handle.** The existing-name call
    with file 0x1234 and requested size 0x20000 fails with ERROR_INVALID_HANDLE
    (963), rather than opening the existing mapping as D170's broad ignored
    file/size rule would imply. Proposed: enforce this Win32 bad-handle result
    before returning the existing mapping. The probe does not establish
    whether Windows rejects it in kernelbase or NtCreateSection; do not
    infer NT named-create validation order from this wrapper observation.
    The subsequent size-zero view branch was not reached, so the exact
    existing-name size rule is still unobserved here.
28. **Cross-view flush failure outputs.** A range from view+0xF800 of
    size 0x1000 crossing a separate adjacent view returns NOT_MAPPED_VIEW /
    Win32 487 for both same-file and different-file backing (1029-1042).
    The failed native call writes base=view+0xF000 (rounded down), preserves
    size 0x1000, and writes failure status/Information=0. Proposed: item 12's
    rejection remains, with this rounded base copy-out on the observed
    boundary failure. Do not assume every failure class modifies base in
    the same way. Size-zero calls succeed with size 0 and Information 0;
    which pages reach storage remains unobserved.

**Remaining gaps:** Windows 10, disk-full and unusual backing types; direct
NtProtectVirtualMemory statuses, image unmap, restricted executable-view
handle masks, direct named NtCreateSection validation order and existing
maximum-size readback. WriteFile-to-a-live-view coherence and an actual RO
view write fault were not added; the new data covers mapped writes seen by
ReadFile. Other odd parameter combinations and physical flush durability
stay unobserved. No new Wine golden or API status promotion follows from
this evidence review; unobserved rules retain D170-only self-check coverage.

### Approval and remaining coverage

The user selected Server 2025 for K1/K2/K3 (D174), then approved the
updated D173 on 2026-11-04, including items 24-28 and choices 2(b), 11 as
stated and 16(a). The implementation approval gate is resolved. D176
records the implementation choices; Task 17 records validation. Inferred
rules remain choices, separate from Windows observations. The expanded
Server 2025 run is complete. Windows 10 remains deferred by the user;
retain the listed gaps and collect a new run when it adds coverage.
