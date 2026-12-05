# Plan: idiomatic Rust in the guest DLLs

Status: adopted as D682 (2026-12-02), which records where building it
changed the plan. Scope: `guest-dlls/`
(34 crates) and the host files they include. Measured on master at
1566f0c1, plus Task 41 slice 4's uncommitted `kernel32/src/resupdate.rs`.

## 1. What is wrong today

| # | Pattern | Count | Where |
|---|---|---|---|
| 1 | Hand-written `alloc`/`free` helpers over the process heap | 30 definitions | combase, dinput-core, kernelbase, mmdevapi, winmm, xaudio2_9 (`base.rs` each), oleaut32, user32 (accel, edit, listbox), imm32, ntdll pool, kernel32 resupdate |
| 2 | Direct `RtlAllocateHeap`/`HeapAlloc`/`HeapFree`/`LocalAlloc`/`CoTaskMemAlloc` calls outside allocator code | 47 files | every DLL with state; bcrypt alone has 42 call sites |
| 3 | An allocator built and then used only implicitly | 1 | bcrypt's `ptr::Heap`: a wiping `#[global_allocator]` for the whole DLL; its `Allocator` impl is never used |
| 4 | Sharing source by `#[path = "../../.."]` | 4 | kernelbase ← `crates/pe/src/resource_file.rs`, `resource_write.rs`; two crates ← `vcruntime140/src/ptr.rs`, `eh.rs` |
| 5 | Guest memory as raw `u64` with hand-computed offsets | 4,128 `read_*`/`write_*` calls, 468 `const X: u64 = N` offsets, 22 `#[repr(C)]`, 0 `offset_of!` | everywhere |
| 6 | Safe functions returning `&'a mut [T]` for an arbitrary address and lifetime | `ptr::bytes_mut`, `u16_slice_mut` (and peers) | guest-common |
| 7 | Copy-pasted per-crate `base.rs` (heap, last error, small helpers) | 6 | combase, dinput-core, kernelbase, mmdevapi, winmm, xaudio2_9 |
| 8 | Hand-rolled spin locks on `AtomicU32` "busy words" with `NtYieldExecution` | 13 | bcrypt `Locked<T>`, object busy words, others |
| 9 | `transmute::<u64, fn>` for every call through a guest address | 13 | gate, providers, callbacks |
| 10 | Ad hoc handle tables (`static LIVE: [AtomicU64; 256]`) | several | kernel32 resupdate, others |
| 11 | `global_asm!` jump labels written one by one | 51 | kernel32 own-code entries, shlwapi, advapi32, comctl32 |

Some of this is forced by real constraints and must stay in a contained
form:
- Guest memory is foreign memory. A bad pointer must fault in the guest
  (D14), and Rust references must not be formed over memory the guest
  can change concurrently.
- Guest-visible allocations must come from the process heap. A program
  may free them, and debuggers and heap walks see them.
- Windows ABI layouts are fixed.

The fix is to put each constraint behind one typed abstraction instead of
repeating the C idiom at every call site.

## 2. Target design

### 2.1 Allocators (items 1, 2, 3, 7)

There are three explicit allocators, all implementing `core::alloc::Allocator`
(stable since Rust 1.100, pinned at 1.100.1). None of them is a
`#[global_allocator]` except bcrypt's, for the reason in its own entry.

| Allocator | Crate | Backing | Use |
|---|---|---|---|
| `ProcessHeap` | `guest-common::heap` | `RtlAllocateHeap`/`RtlFreeHeap` on the process heap, honouring `Layout::align` (over-allocate and offset above 16) | minwine's own state in any guest DLL: handles, tables, scratch buffers |
| `SecretHeap` | `guest-common::heap` | `ProcessHeap` plus a wipe before free | key material and secret intermediates in bcrypt, and anywhere else secrets live |
| bcrypt's global `Heap` | `bcrypt` | `SecretHeap`, installed as `#[global_allocator]` | only as the floor for third-party crates (RustCrypto) that allocate internally and take no allocator parameter (D617, D623) |

The rules:
- **Internal state is owned by a typed value:** `Box<T, ProcessHeap>`,
  `Vec<T, ProcessHeap>`, `String`-like `Vec<u16, ProcessHeap>`. A guest
  handle is `Box::into_raw` of the owner, and is taken back with
  `Box::from_raw_in` only after the handle table (2.5) has validated it.
- **Guest-visible blocks keep the Windows allocator they must use, but
  behind an owning type:** `HeapBlock` (process heap), `CoTaskBlock`,
  `LocalBlock`, `Bstr`. Each frees in `Drop`, and `into_raw` hands
  ownership to the guest. This replaces kernelbase's `Block` and every
  `free(p)` with a `p != 0` check.
- **API implementations stay what they are.** `malloc` in ucrtbase/msvcrt,
  `SysFreeString`, `CoTaskMemFree` and `PropVariantClear` *are* the
  allocation API. They are built on the same types, not replaced by them.
- **bcrypt** moves its 42 raw call sites to `Box<Object, SecretHeap>` and
  `Vec<u8, SecretHeap>`. Non-secret scratch uses `ProcessHeap`, explicitly
  and commented. The global allocator stays, documented as the floor.
- **Per-crate `base.rs` helpers** (heap, last error) are deleted in favour
  of `guest-common`.

### 2.1a Every allocation has a typed owner

**The principle:** no memory is ever held as a bare address that someone
must remember to free. Whoever owns a block owns it through a type whose
`Drop` releases it, and handing it to the guest is an explicit, typed
`into_raw`. The type system then enforces what the C idiom left to
discipline:
- no leak on an error path;
- no double free;
- no free with the wrong allocator;
- no use after free.

Standard types are used where they fit, and new owner types are written
where they don't:

| Kind of memory | Owner type | Freed by |
|---|---|---|
| minwine's own state | `Box<T, ProcessHeap>`, `Vec<T, ProcessHeap>`; `Arc`/`Rc<T, ProcessHeap>` for state shared inside minwine | `Drop` |
| secrets | the same types over `SecretHeap` | `Drop`, after the wipe |
| a block the guest must free with a specific Windows function | `CoTaskBlock` (`CoTaskMemFree`), `LocalBlock` (`LocalFree`), `GlobalBlock` (`GlobalFree`), `Bstr` (`SysFreeString`), `HeapBlock<'h>` (`HeapFree` on the heap handle it came from) | `Drop`, until `into_raw` hands it to the guest |
| COM objects (refcounted by the guest through the vtable) | `ComBox<T>`: vtable first, an atomic count, the object on `ProcessHeap` | its `Release` reaching zero |
| pages: stacks, `VirtualAlloc` regions, section views | `VirtualRegion`, `SectionView` | `Drop` (`NtFreeVirtualMemory`, `NtUnmapViewOfSection`) |
| guest objects behind handles minwine hands out | the owner type above, registered in `handles::Table` (2.5) | `Drop` when the table entry is removed |

**Taking ownership back from the guest** is the only unsafe edge, and it
lives in one place per kind: `from_raw`, behind the validation the handle
table or the API contract provides. It is never open-coded at call sites.

**The allocator implementations** (ntdll's heap, `malloc` in
ucrtbase/msvcrt, `HeapAlloc` itself) are the one place raw blocks remain,
because they *are* the allocation API. They stay confined to their
modules.

**Enforcement:** `check-lints` rejects any call to `RtlAllocateHeap`,
`RtlFreeHeap`, `HeapAlloc`, `HeapFree`, `HeapReAlloc`, `LocalAlloc`,
`GlobalAlloc`, `CoTaskMemAlloc`, `SysAllocString*`, `VirtualAlloc`,
`NtAllocateVirtualMemory` or their frees outside two places: the owner
types in `guest-common::heap`, and the allocator implementations named
above. So a new hand-written allocation fails ci instead of relying on
review.

### 2.2 Shared code is a crate (item 4)

- **New crate `crates/pe-core`** (`no_std`, no dependencies): the raw PE
  reader (`resource_file`), the resource writer (`resource_write`), and
  later the RT_MUI reader if it is shared. Both `crates/pe` (host,
  goblin-based tests and fuzzing) and the guest DLLs depend on it by
  path.
  - The guest workspace adds it as a path dependency with
    `default-features = false`.
  - Its lints and edition are set to satisfy both workspaces.
- **vcruntime140's `ptr.rs` and `eh.rs`** move to a guest crate the users
  depend on, either `guest-common` or a new `guest-eh` if they don't
  belong in common.
- **A rule in `cargo xtask check-lints`:** `#[path` is rejected anywhere
  under `guest-dlls/` and `crates/`, so the pattern cannot return.

### 2.3 Typed guest memory (items 5, 6, 9)

This is the largest item, and it changes the most code.

- **`GuestPtr<T>`** (a `#[repr(transparent)]` `u64` with a type parameter)
  replaces bare `u64` addresses in signatures.
  - **What it offers:** `read()`, `write(v)`, `field!(p, Struct.member)`
    projections computed with `core::mem::offset_of!`, `add(n)`, `is_null()`.
  - **How it accesses memory:** with `read_unaligned`/`write_unaligned`, as
    `ptr.rs` does today. So D14's contract (a bad pointer faults in the
    guest) is kept, and no Rust reference is ever formed over guest memory.
- **Windows structures** (`CONTEXT`, `UNICODE_STRING`, `PEB`/`TEB` fields,
  `IMAGE_*`, `DELAYLOAD_INFO`, `FILEMUIINFO`, …) are `#[repr(C)]`
  definitions in `nt-types`. A `const` assertion checks each size and
  offset against the phnt/SDK values, as D31 does for the TEB. The 468
  offset constants become field projections.
- **minwine's private layouts** (pool objects, handle blocks, the resupdate
  handle) stop being byte layouts at all. They become ordinary Rust structs
  owned through 2.1, unless the guest or another DLL must read them. In
  that case they are `#[repr(C)]` with a D entry naming the reader, as
  D268 does for the thread pool.
- **Slices over guest memory:**
  - **Removed:** `bytes_mut<'a>` and `u16_slice_mut<'a>`, which hand out
    an unbounded lifetime from a safe function.
  - **Replacing them:** copy-in and copy-out helpers (`read_bytes_into`,
    `GuestSlice::to_vec_in(ProcessHeap)`) and an explicitly `unsafe` view
    for the rare hot path that needs one. The view is documented in the
    caller.
- **`GuestFn<Sig>`** wraps a guest code address. `call(args)` holds the
  single `transmute` and its SAFETY argument, replacing the 13 copies.

### 2.4 Locks (item 8)

- `guest-common` provides one `SpinLock<T>` (or reuses `fastsync`) with a
  guard type. `Locked<T>` and the ad hoc busy words move onto it.
- Locks that must live in guest memory as Windows objects (critical
  sections, SRW locks) keep their ABI layout behind `GuestPtr` types.

### 2.5 Handle tables (item 10)

- `guest-common::handles::Table<T, A: Allocator>` provides
  insert/get/remove with generation counts. It validates a guest handle
  before `Box::from_raw_in`, and replaces each DLL's fixed `LIVE` arrays.

### 2.6 Export stubs (item 11)

- One macro in `guest-common`, `own_entry!(Name => import)`, generates the
  `global_asm!` jump label and its `exports.def` line comment. Today each
  DLL has its own hand-written copy of it, as `kernel32/src/uilang.rs` does.
  The labels themselves stay: they are how a DLL exports code at Windows'
  placement (D346, D667 item 1).

## 3. Order of work

Each step is a commit, or a short series, verified by the affected DLLs'
existing conformance cases, clippy `-D warnings` on both targets,
`check-guest-unsafe` and `check-guest-binaries`. Each lands under a D entry
written first.

1. **The D entry for these rules,** with the `check-lints` rules added in
   warn mode, so new code follows them from day one.
2. **`guest-common::heap`:** `ProcessHeap`, `SecretHeap`, and the owner
   types of 2.1a (`HeapBlock`, `CoTaskBlock`, `LocalBlock`, `GlobalBlock`,
   `Bstr`, `ComBox`, `VirtualRegion`, `SectionView`), with host tests on a
   mock `RawHeap` (bcrypt's `cng::heap` pattern).
3. **Task 41 slice 4 rewritten on step 2** before it is committed:
   `Box<UpdateState, ProcessHeap>`, `Vec` tables, a `Vec<u8, ProcessHeap>`
   output and the handle table of step 6. No offsets, no `free`.
4. **`crates/pe-core`**, with kernelbase and `crates/pe` moved onto it; the
   vcruntime140 sharing moved to a crate; `#[path]` lint to deny.
5. **The 30 helper definitions and 47 raw-call files moved to step 2's
   types**, DLL by DLL (the copied `base.rs` files go). bcrypt last,
   onto `SecretHeap`. Lint for raw heap calls outside `guest-common::heap`
   to deny.
6. **`handles::Table`, `SpinLock<T>`, `GuestFn<Sig>`, `own_entry!`.**
7. **`GuestPtr<T>` and the `#[repr(C)]` ABI structs:** an audit first,
   sorting each of the 468 offset constants into ABI layout or private
   layout, then migration area by area (ntdll, kernelbase, user32, combase,
   …). The unbounded-lifetime slice functions are removed last, when no
   caller is left. This step spans several sessions.
   The audit is `docs/plans/guest-rust-idioms-step7-audit.md`
   (2026-12-03): its counts, the rulings the step's D entry settles,
   the defects it found and the order of the units.
   Its part 2 covers the layouts defined or handled in `crates/` (shared
   no_std crates, host crates and their byte buffers), which part 1
   missed, and corrects rulings 5 (packed SDK headers, one definition for
   both sides) and 8. D688 settles the rulings of both parts and is
   the step's D entry.
   **Progress (2026-12-04): the foundations are in** (audit §5 step 1
   and §P2.4 step 1), in three commits:
   - `4f732931`: rule 13's `computed-address` rule in `check-lints`,
     warning everywhere but the files of `COMPUTED_ADDRESS_DENIED`
     (3,671 findings in 258 files when it landed);
   - `56796d1d`: typed access on both sides. Host code cannot use
     `unsafe`, so it goes through a safe codec, `nt_types::abi::Plain`,
     with `abi_struct!`/`assert_layout!` (literal offsets, packed
     structs, `no_padding`); guest-mem's `read_pod`/`write_pod`/`field!`;
     guest-common's `GuestSlice`, copy helpers, `wide_str`, `to_vec_in!`
     and `field!` on packed structs;
   - `dd0c0851`: the shared `nt_types::abi` structs (`abi::user`,
     `abi::win32`), `crt::abi`, and the first unit's user, guest-common's
     `lconv`, which is the first file on the deny list.

   Left for the units that need them: `PROPVARIANT` (a 24-byte struct
   with typed accessors, not a Rust `union`) and the audio structures
   (audio is last); whether `crt` should depend on `nt-types` to share
   `abi_struct!` (it has a local assert macro today); and how a hot path
   reaches `GuestSlice`'s unsafe views, since `check-guest-unsafe` allows
   `unsafe` only in each DLL's `ptr.rs`. The next units are part 1's §5
   step 2 (ntdll, then kernelbase) with part 2's pairs.

   **Progress (2026-12-04): ntdll's units are in** (audit §D units 1 to
   12, with part 2's §G unit 1 for the PE headers), under three new D
   entries: D689 (activation contexts and thread start, with its own
   plan), D690 (the vcruntime thread block, consolidation parameters and
   catch records, amending D168) and D691 (the thread pool's shared
   object, amending D268). The audit's §D "Done" note lists each unit's
   commits and what is left: the TEB, PEB and KUSD reads wait for part 2's
   §I unit 6 structs, and the exception frame for §I unit 9. A guest
   hot path reaches `unsafe` through a typed wrapper in its DLL's
   `ptr.rs` (ntdll's frame, context-object and pool-block `from_raw`, the
   held blob view) or an owner view in guest-common's `heap.rs`
   (`HeapCopy`, `VirtualRegion::as_mut_bytes`). `computed-address`
   findings went from 3,671 to 2,967, and 33 files are on the deny list.
   Next: kernelbase and kernel32 (§C units 2 to 11) with part 2's pairs.

   **Progress (2026-12-04): kernelbase's and kernel32's units are in**
   (audit §C units 2 to 11), with part 2's pairs: §H unit 2 (the console
   request blocks, under the new D692) and §H unit 9 (the registry
   information classes) change both sides in one commit, and the pipe
   FSCTL buffers, `FILE_RENAME_INFORMATION`, `SYSTEM_PROCESSOR_INFORMATION`
   and `MEMORY_BASIC_INFORMATION` moved their host side with them, which
   retired four more `nt_types::layout` modules and the console's offset
   modules. kernelbase keeps its private blocks (find handles, the
   moveable prefix, the attribute list) as `#[repr(C)]` views read by
   field, since it has no `ptr.rs`. The audit's §C "Done" note lists the
   commits and what is left (the create_process request for §H unit 11,
   `SYSTEM_BASIC_INFORMATION` and the TEB/PEB reads for part 2's structs,
   the strides of U13). `computed-address` findings went from 2,967 to
   2,727, and 39 files are on the deny list. Next: the CRTs (§E units E2
   to E9).

   **Progress (2026-12-04): the CRTs' units are in** (audit §E units E2
   to E9). Both CRTs read kernelbase's file answers into typed locals and
   write `_stat64`, `_finddata` and `__utimbuf64` through `crt::abi`
   (msvcrt's copies of `crt::fileinfo` are gone); the per-thread blocks
   (ucrtbase 624 bytes, msvcrt 488), msvcrt's heap streams and descriptor
   table, and ucrtbase's thread block, onexit tables and `CONTEXT` reads
   are typed and reached only through `GuestPtr` projections, since the
   program writes through their interior pointers. msvcp140's STL
   classes became hand-laid `repr(C)` structs checked against
   docs/abi.md's tables, virtual bases and vtordisps included. No D entry
   was needed: none of these layouts is shared between minwine's own
   components. The audit's §E "Done" note lists the commits and what is
   left (ucrtbase's `_dpoly` tables wait for a case). `computed-address`
   findings went from 2,727 to 2,303, and 81 files are on the deny
   list. Next, per the audit's §5: COM and controls (§B), then user32 and
   the display DLLs (§A).

   **Progress (2026-12-04): COM's and comctl32's units are in** (audit §B
   units 1 to 14), under one new D entry: D693 (the SAFEARRAY prefix, the
   BSTR header, and calling COM methods through typed vtables in
   `nt_types::abi::ole`, amending D321). combase's objects keep their
   vtable heads in today's order with `offset_of!` container-of; its
   cross-thread records keep their atomics. comctl32's controls are
   private `repr(C)` blocks over a typed `Items<T>` store (no `Vec`:
   comctl32 links no alloc and the program can reach its blocks), the SDK
   structs live in `nt_types::abi::commctrl`, and each control now finds
   an item again after a send instead of keeping its address. Two
   program-visible defects surfaced and wait for their own changes
   (NMTCKEYDOWN's packing, RBN_DELETINGBAND's mask); the audit's §B "Done"
   note lists them with the uncovered paths. `computed-address` findings
   went from 2,303 to 1,669, and 99 files are on the deny list. Next:
   user32 and the display DLLs (§A), after §3 item 7's cases.

   **Progress (2026-12-04): user32's and the display DLLs' units are in**
   (audit §A units 0 to 12), coverage first: a new self-checking
   `user32_selfcheck` (and `k32_selfcheck` additions) checks every
   structure §3 item 7 listed before any of them was typed. Three new D
   entries: D694 (the window bridge's envelope, result, record, property
   entries and window lists), D695 (the font enumeration record) and D696
   (the IMM block, amending D688 rule 8). The window bridge's call
   envelope and result, the property entries and the IMM block moved on
   both sides; the record and several host-side writers stay on their
   offsets for part 2 (the audit's §A "Done" note lists them).
   `abi_struct!` now implements `Plain` only on request (`plain`), and
   every private guest struct uses it too, so each offset sits next to
   its field. `computed-address` findings went from 1,669 to 1,406, and
   136 files are on the deny list. Next, per the audit's §5: input before
   audio (dinput and xinput, §F 2–3), then bcrypt (§C 12 and 15).

   **Progress (2026-12-04): the input units are in** (audit §F units 2 and
   3 with part 2's §H units 6 and 5): DirectInput, XInput and raw input
   have one definition each in `nt_types::abi`, used by the guest DLLs,
   nt-layer and runtime, and the host's size constants and dinput-core's
   duplicates are gone. No D entry was needed (SDK structures).
   `computed-address` findings went from 1,406 to 1,374, and 161 files
   are on the deny list. Next: bcrypt (§C 12 and 15, with §G's cng
   units); the audio units wait for the user's go-ahead.

   **Progress (2026-12-04): bcrypt's units are in** (audit §C units 12,
   13(d) and 15 with part 2's §G units 11 to 16), in eight commits: one
   definition of each BCrypt SDK struct and of every cng object (the
   shared `ObjectHead`, the 48-byte `ObjectHeader`, the key objects, the
   router's wrapper and forwarder) in cng, which now depends on nt-types;
   cng's answers and blob headers as `Plain` structs over bytes; the five
   bulk cipher paths as D688 rule 7's documented unsafe views, and
   `ptr::state` retired. `computed-address` findings went from 1,374 to
   1,087, and 170 files are on the deny list. What remains of step 7:
   the audio DLLs (§F 1 and 4–9, the user's go-ahead first), the slice
   callers of §C U14 and §E E10, part 2's host-only units, and the final
   `check-lints` rule.

   **Progress (2026-12-05): part 2, the guest strides and slice callers,
   and the final rule are in** (100 commits, `b203987e` to `fd9477c1`).
   Every unit of part 2 but audio is done: §G 1–25, §H 1–13 and §I 1–13,
   15–17, with the guest groups' leftovers (§C U13 and U14, §E E9's
   polynomial tables and E10). Twelve new D entries name the layouts
   minwine shares: D697 (the KUSD counter mapping), D698 (the exception
   frame), D699 (the inverted function table), D700 (the fail-closed
   stub's `RawCall`), D701 (the CreateProcess request), D702–D704 (the
   console record, the family arena, the share catalog with the pipe lock
   files and lock hints: no offset moved, so no `VERSION` changed), D705
   (the user APC record), D706 (the window bridge's small records), D707
   (the platform and callback bridges) and D708 (the compiled activation
   context's records). Where no case reached a path, a host test or a
   self-checking case (`math_polynomial`, `crt_text_read`) landed first,
   passing on the untyped code (rule 13). crt, manifest, com, controls,
   registry, shell, text and display now depend on nt-types, as cng did
   (platform may not: `check-platform-deps`); kernelbase and ucrtbase link `alloc` through
   `explicit_allocators_only!`, as kernel32 does. `read_raw`'s text
   translation works in 4 KiB windows (copy in, translate, copy out) and
   `strftime` streams into the program's buffer. One pre-existing defect
   was fixed on its own (`f41c1563`, termios padding read as bytes).
   `computed-address` findings went from 1,087 to 375, all in the audio
   files, winmm `time.rs` and comctl32 `tab.rs`; `191f5b24` makes the rule
   an error everywhere else, with those 25 files on a warn list that
   `check-lints` only lets shrink. What remains of step 7: the audio
   units (§F 1 and 4–9, part 2 §I 14 and §J, the user's go-ahead first),
   with them winmm's MMTIME/TIMECAPS and the removal of `ptr::bytes_mut`
   and `u16_slice_mut` (only audio callers are left); NMTCKEYDOWN's
   packing, a behaviour fix of its own. The audit's part 2 "Done" notes
   list each unit's commits and what is left.
   **Progress (2026-12-05): step 7 is done.** The audio units are in:
   part 2 §J 6–11 with §I 14 and §I 16's xaudio2 records, and part 1 §F 1
   and 4–9, in four batches (wasapi and the shared records, winmm,
   mmdevapi, xaudio2_9), each layout behind a test or self-checking line
   that passed on the old code first. D709 and D715 name the writers and
   readers of operation 114's and 115's records. The SDK structures
   (`mmreg.h`, `mmsystem.h`, `audioclient.h`, `mmdeviceapi.h`,
   `xaudio2.h`, XAPO and X3DAudio) are packed where their headers are, in
   `nt_types::abi`; `crates/xaudio2/src/layout.rs` is gone, and wasapi,
   winmm and xaudio2 depend on nt-types. `76e7b2dc` makes
   `computed-address` deny everywhere with no warn list (0 findings, from
   1,087), and `2fd40e47` removes `ptr::bytes_mut` and `u16_slice_mut`;
   mmdevapi's and winmm's unbounded `ptr::obj` went with their owners.
   `ptr::bytes` stays for its 26 short-lived read-only callers, as D688
   rule 7 and the audit's rows keep them. NMTCKEYDOWN's packing and the
   other recorded control defects were settled by a native run instead
   (`docs/m9-evidence/ctl-defects-r1-windows`, D710–D714; the audit's §B
   and §A notes).
   **Progress (2026-12-05): typed by check, not only by audit.** A second
   `check-lints` rule, `byte-offset` (D716, D721), flags layouts spelled as
   byte offsets into buffers (`h[8 + 8 * i..16 + 8 * i]`,
   `from_le_bytes(b[12..16]…)`, `u32_at(b, 8)`), which `computed-address`
   could not see. Measured in warn mode at 192 findings in 45 files, it
   went to 0 in six batches (B1–B6, tests first, D717–D720): the guest SDK
   structs in local buffers, the runtime's POINTs and shared records, the
   NT information classes and both security-descriptor forms, PE resources,
   TLS and relocations onto `pe_core::image`, the DIB, WAVE and cng key
   blob readers, and the fastsync arena (part 2 §J unit 5, missed until
   then). It denies since `07c38cdf`: tests, the typed-access machinery and
   rule 12 format parsers are homes, and the 30 codec lines in otherwise
   typed files carry a `// byte-offset: <reason>` marker. A native run
   (`docs/m9-evidence/task28-mouse-controls-r3-windows`) corrected one new
   FORMATETC check. What neither rule can see is listed in D721.

Steps 2 to 4 are small and unblock everything else. Step 7 is most of the
effort.

## 4. Risks

- **Behaviour must not change.** Allocation sizes and heap blocks that
  guest programs can observe (heap walks, `HeapSize` on returned blocks)
  stay as they are, and the cases that compare native lines catch drift.
- **The guest workspace and the host workspace must both accept
  `pe-core`:** edition, lints, `no_std`, and no `std` feature leaking in.
- **`Allocator`'s contract** (zero-sized allocations, alignment,
  `grow`/`shrink`) must be met exactly. Host tests cover it before any DLL
  switches.
- **Step 7 touches nearly every file.** It goes area by area, never as one
  sweeping commit.
