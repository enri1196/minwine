# Plan: typed guest memory for activation contexts and thread start (step 7)

**Status: done** (2026-12-04), under D689. The commits:
- `c558c29e`: D689, the D entry (§4);
- `eb3d425a`: step 1, the ABI structs;
- `9b9b93a5`: step 2, the stack, the frames and their guards;
- `a56c13bf`: step 3, context objects and the blob views;
- `0d729108`: step 4, the query answers and keyed data;
- `ae208b64`: step 5, kernelbase and the shared attribute list;
- step 6's clean-up follows them.

Every step left `m9_actctx_probe`'s output under minwine as step 0
recorded it. What is left, or turned out otherwise:
- **The PEB reads.** ntdll's `init` and kernelbase's `process_blob` and
  `SET_PROCESS_DEFAULT` still read `PEB.ActivationContextData` through
  `nt_types::layout::peb`, so `actctx.rs` in both DLLs keeps a
  `computed-address` finding. They wait for the `Peb` struct.
- **The compiled blob's total size** is read as its header's third
  `u32` (`blob_total`), not through a `manifest::blob` constant, because
  `crates/manifest` was out of scope.
- **D689's fifth `unsafe` site was not needed.** `Frame` and `ActCtxObject`
  are reached only through `field!` projections, so they need no `Pod`.
- **One `unsafe` view D689 does not list was added:**
  `HeapCopy::as_slice` in guest-common's `heap.rs`. It is the view
  `copy_blob` checks its copy through before the copy is handed over.
- **`ActCtxRef` takes an object address, not an `ActCtx`,** as `Held` did.
  A frame's context may be a released one, and checking it first would
  change answers.

This plan applies step 7 of `docs/plans/guest-rust-idioms.md` (§2.1a typed
owners, §2.3 typed guest memory) to one area: activation contexts and the
code around a thread's start and exit. It is the area that D683 to D687
just changed and native runs r4 to r6 just measured, so every layout below
has evidence behind it. In the step 7 audit
(`docs/plans/guest-rust-idioms-step7-audit.md`) it covers §D unit 4
(activation contexts) and the activation-context and thread rows of §C
U10. It also takes the `PS_ATTRIBUTE_LIST` that §D unit 5 lists, because
the two thread-creation paths share it.

**The rewrite changes no behaviour.** Every commit must leave minwine's
output for `m9_actctx_probe` byte-for-byte as it was (see §5). A behaviour
change found along the way goes in its own commit, under its own D entry,
with native evidence, and never inside the rewrite.

## 1. Scope

| File | What is in scope |
|---|---|
| `guest-dlls/ntdll/src/actctx.rs` (959 lines) | context objects, the thread's activation stack and its frames, queries, section lookups, keyed data, `minwine_call_init_routine` |
| `guest-dlls/ntdll/src/pool.rs` | the frame a pool callback runs under (`run`, `push`/`pop`) |
| `guest-dlls/ntdll/src/thread.rs` | `RtlCreateUserThread`'s `PS_ATTRIBUTE_LIST`; the stack's release in `RtlExitUserThread` |
| `guest-dlls/kernelbase/src/actctx.rs` | `ACTCTXW`/`ACTCTXA` reads, `process_blob`, `active`, `with_context` |
| `guest-dlls/kernelbase/src/thread.rs` | `CreateRemoteThreadEx`'s `PS_ATTRIBUTE_LIST`, the inherited activation, `dispatch_user_apc` |
| `crates/nt-types/src/abi.rs` | the new `#[repr(C)]` structs and their asserts |
| `guest-dlls/guest-common/src/ptr.rs` | `Pod` for the new structs |

**Out of scope:** the manifest parser and compiler (`crates/manifest`),
the host runtime, comctl32 and combase (they read the compiled blob, a
format D313 owns), and the rest of `pool.rs`, which is §D unit 10.

## 2. What is there today

Every layout in the area, with the class the audit gives it and its
target. "Programs" in the reader column means any program, through
`TEB.ActivationContextStackPointer` (0x2C8) or a handle.

| Layout | Today | Class | Who reads it | Target |
|---|---|---|---|---|
| `ACTIVATION_CONTEXT_STACK` | `mod st` (5 offsets), 0x28 bytes on the process heap | abi | programs (probe lines `teb-stack`, `thread-inherited-frame`) | `nt_types::abi::ActivationContextStack` |
| `RTL_ACTIVATION_CONTEXT_STACK_FRAME` | `mod fr` (3 offsets, 0x18 bytes) | abi | programs (`stack-frame-*`, `thread-dll-attach-stack`) | `nt_types::abi::RtlActivationContextStackFrame` |
| minwine's frame block: Windows' frame, then the cookie at 0x18 | `fr::COOKIE`, `fr::SIZE` 0x20 | shared | programs (r4: the word at 0x18 is the cookie on Windows too) | `ntdll::actctx::Frame { frame, cookie }`, `#[repr(C)]`, 0x20 |
| frame `Flags` values | `fr::PUSHED` 0x28, `RELEASE_ON_DEACTIVATION` 0x1, `NO_DEACTIVATE` 0x2, `INIT_ROUTINE` 0x20 | abi values | programs | `nt_types::abi::frame_flags` consts: phnt names, plus the observed values 0x28, 0x2B and 0x20 under names that say they were observed (D684, D686, D687) |
| context object | `mod obj` (6 offsets), 40 bytes, magic `mwCX`, handle = its address | private | ntdll only (grep `mwCX`); programs hold the address | `ntdll::actctx::ActCtxObject`, `#[repr(C)]`, 40 bytes |
| compiled context | `Blob` over `ptr::bytes` | shared (D313, D319) | comctl32, combase, kernelbase | unchanged format; the views are §3.5's |
| `ACTIVATION_CONTEXT_BASIC_INFORMATION` (16) | literal offsets | abi | programs (query buffers) | `nt_types::abi` struct |
| `ACTIVATION_CONTEXT_DETAILED_INFORMATION` (64) | `detailed`, 8 literal offsets | abi | programs | `nt_types::abi` struct |
| `ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION` (104) | `assembly`, 12 literal offsets | abi | programs | `nt_types::abi` struct |
| run-level and compatibility answers | literal offsets | abi | programs | `nt_types::abi` structs (the compatibility header; the elements stay the blob's bytes) |
| `ACTCTX_SECTION_KEYED_DATA` | `fill_keyed`, `check_keyed`, 10 literal offsets, `cbSize >= 0x40/68/72` | abi | programs | `nt_types::abi::ActCtxSectionKeyedData`; the thresholds become `offset_of!` ends |
| `ACTCTXW` | `create`: `actctx + 4/8/24/32` | abi | programs pass it | `nt_types::abi::ActCtxW` |
| `ACTCTXA` | `CreateActCtxA`: read as `[u64; 7]` | abi | programs pass it | `nt_types::abi::ActCtxA` |
| `PS_ATTRIBUTE_LIST` | `[u64; 9]` in kernelbase, `[u64; 5]` in ntdll | abi | ntdll's `NtCreateThreadEx` stub and the host | `nt_types::abi::PsAttribute` and `PsAttributeList<N>` |

In numbers: 16 offset constants and 41 literal sites in ntdll's
`actctx.rs` (audit §D unit 4), 5 + 1 in kernelbase's (`ACTCTXW`,
`ACTCTXA`), and the two attribute arrays. Raw-address helpers in the
area: `push`, `pop`, `free_frame`, `stack`, `top`, `active`,
`push_init_frame`, `pop_init_frame`, `new_object`, `is_object`,
`add_ref`, `release`, `Held`, `blob_at`, `copy_blob`, `process_obj`.

The audit's U10 row for kernelbase's `ContextStart` trampoline is obsolete:
D685 removed the trampoline.

## 3. Target design

### 3.1 ABI structs in `nt_types::abi`

Each one is `#[repr(C)]`, with a `const` block asserting its size and every
field offset against phnt or the SDK, as `abi.rs` does for
`UNICODE_STRING`. Addresses are `u64` fields, following `abi.rs`'s rule
(these types describe memory, they do not own or borrow it); code projects
them with `GuestPtr::new(field)`.

**Explicit padding.** A struct that minwine writes whole into a program's
buffer must have no implicit padding: every hole is a named `_pad` field
set to zero. `write_unaligned` copies padding bytes too, and a program can
see them. Today `detailed` and `assembly` zero the whole fixed part first
and then write the fields. With explicit zeroed padding a whole-struct
write gives the same bytes, and a `const` assert (the size equals the sum
of the field sizes) keeps it so.

**Partial structs stay field by field.** `ACTCTX_SECTION_KEYED_DATA` is
written up to the program's `cbSize` (0x40, then 68, then 72), so its
fields are written through `field!` projections, never whole. The
thresholds 68 and 72 become the ends of `ulAssemblyRosterIndex` (at 64)
and `ulFlags` (at 68), computed with `offset_of!` from the struct. `ACTCTXW` is read field by field as
today. `CreateActCtxA` keeps reading the whole 56 bytes (today's
`[u64; 7]`) as one `ActCtxA` read, so the bytes it touches stay the same.

### 3.2 The activation stack and its frames (ntdll)

- **`Stack`**: a newtype over `GuestPtr<ActivationContextStack>`.
  - `Stack::current()` and `Stack::of(teb)` read the TEB slot.
  - `Stack::get_or_make(teb)` makes one, with `Flags` 2 or 0 as D686 says.
  - Its methods are `top`, `frames` (an iterator walking `previous`),
    `push`, `pop_cookie`, `pop_through(frame)` and `free`. They replace the
    free functions `stack`, `top`, `active`, `push`, `pop`,
    `push_init_frame`, `pop_init_frame` and the body of
    `RtlFreeThreadActivationContextStack`.
- **`Frame`** (`#[repr(C)]`: Windows' frame, then the cookie) is allocated as
  `Box<Frame, ProcessHeap>`. `push` hands it to the stack with
  `Box::into_raw`; the pop paths take it back with `Box::from_raw` in one
  place, `Stack::unlink`.
- **Owned references.** An owned frame type, `OwnedFrame(Box<Frame,
  ProcessHeap>)`, has a `Drop` that releases the context when `Flags` has
  `RELEASE_ON_DEACTIVATION` (D686). `free_frame` disappears into it.
- **No Rust reference over a frame or a stack.** Programs can read and
  write both (they are behind the TEB), so §3 ruling 1 applies. The `Box`
  allocates and frees; reads and writes go through `GuestPtr` projections.
  `Box::from_raw` is called only on a frame this stack's code put there,
  found by walking the stack.

### 3.3 Activations as guards

Three places push a frame and pop it when a call returns. Each gets a guard
whose `Drop` does exactly what the code does today, nothing more:

| Where | Today | Guard |
|---|---|---|
| ntdll `pool.rs` `run` | `push`, then `let _ = pop(cookie)`: an error is ignored | `PoolActivation`: pops by cookie, ignores the result |
| ntdll `minwine_call_init_routine` | `push_init_frame`, then `pop_init_frame` by identity, through frames left above it (D687) | `InitFrame`: the same, by identity |
| kernelbase `with_context` (APC dispatch) | `RtlActivateActivationContext`, then `RtlDeactivateActivationContext` (raises on early deactivation), then release | `Activated`: the same imports, in the same order |

The guards keep today's differences on purpose. Making them pop the same
way would change behaviour, and that is not part of this rewrite.

**What a guard does not change.** A guest exception that unwinds past one
of these Rust frames skips its `Drop`, because the guest DLLs build with
`panic = "abort"` and have no landing pads. That is what today's code does
too: the pop after the call is skipped in the same way. The frame stays
until the thread's stack is freed (D685).

### 3.4 Context objects and handles (ntdll)

- **`ActCtxObject`** (`#[repr(C)]`, 40 bytes, kept by §3 ruling 3: a
  program can see the block in a heap walk): `magic`, `flags`, `refs`,
  `blob`, `len`, `owned`. It is allocated as `Box<ActCtxObject,
  ProcessHeap>` and handed out as its address (ruling 4: the handle stays
  the heap address, and validation reads the magic first).
- **`ActCtx`**: a validated handle, `GuestPtr<ActCtxObject>`, made only by
  `ActCtx::from_handle(h)`. It rejects 0, `INVALID_HANDLE_VALUE` and a bad
  magic, as `is_object` does. Every export takes `h: u64` and converts once.
- **`ActCtxRef`**: today's `Held`, renamed and built from an `ActCtx`.
  - It adds a reference and releases it in `Drop`.
  - `blob(&self) -> Option<Blob<'_>>` borrows for as long as the reference.
  - The defaults (`STATIC`) take no reference, as today.
- **Reference counts** stay atomic operations on the field's address
  (`fetch_add_u32` on `field!(p, ActCtxObject.refs)`). They are never
  `&AtomicU32` held across a call: another thread's release can free the
  object (D683's open race).
- **Freeing** happens in one place: `release` reaching zero clears the
  magic, frees the owned blob copy (`copy_blob`'s block) and then the box.

### 3.5 Views over the compiled context

| Site | Today | Target |
|---|---|---|
| `blob_at`, the PEB's contexts | `ptr::bytes` → `Blob<'static>` | a documented `unsafe` view for the life of the process: the PEB blobs are never freed or changed (D314) |
| `ActCtxRef::blob` | `ptr::bytes` while the reference is held | a documented `unsafe` view tied to `&self`, added to §3 ruling 6's list of hot paths (every lookup and query) |
| `copy_blob` | copies first, then checks the copy (D683) | `GuestSlice::to_vec_in(ProcessHeap)` once group C unit 1's helpers exist; until then it stays as it is |
| kernelbase `process_blob` | `ptr::bytes` → `Blob<'static>` | the same documented view as `blob_at`, one shared helper |

## 4. The D entry, written first

One D entry for the area, before the first code commit. It cites D688
(step 7's rules) and adds only what is specific to this area. It states:
1. **The layouts and their readers.** `ActivationContextStack`,
   `RtlActivationContextStackFrame` and minwine's `Frame` are read by
   programs through the TEB, and their sizes are asserted (0x28, 0x18,
   0x20). `ActCtxObject` is private, 40 bytes, and its handle is its
   address. The compiled blob stays D313's format.
2. **The rulings applied:** 1 (no references), 3 (sizes), 4 (handles), 5
   (`nt_types::abi`), 6 (the two named unsafe views), 8 (the readers named
   here).
3. **The padding rule** of §3.1, for every struct written whole.
4. **The partial-struct rule** of §3.1, for `cbSize`-bounded structs.
5. **The guards** of §3.3, with today's semantics kept for each.
6. **What is removed:** `mod obj`, `mod st`, `mod fr` and every literal
   offset in the files of §1.

## 5. Order of work

Each step is one commit, or a short series. It is done by an Opus
subagent, then reviewed and verified here.

0. **Baseline.** Build today's DLLs, run `m9_actctx_probe` under minwine
   twice with a fresh prefix and the observer DLL next to it, and keep
   both outputs. Lines that differ between the two runs (if any) are the
   only lines allowed to differ later. Also keep `m9_actctx`'s output.
1. **The ABI structs** (§3.1) in `nt_types::abi`, with asserts, host unit
   tests and `Pod` impls. Nothing uses them yet.
2. **The stack and frames** (§3.2) in ntdll, with the pool and init-routine
   guards (§3.3).
3. **Context objects** (§3.4) and the blob views (§3.5).
4. **Queries and keyed data** onto the structs of step 1 (`detailed`,
   `assembly`, the basic, run-level and compatibility answers,
   `fill_keyed`, `check_keyed`).
5. **kernelbase:**
   - `ActCtxW` and `ActCtxA`;
   - `PsAttributeList` (shared with ntdll's `RtlCreateUserThread`);
   - the `Activated` guard in `with_context`;
   - the shared PEB-blob view.
6. **Clean-up.**
   - Remove the offset modules and the last literal offsets.
   - Mark §D unit 4 and the U10 rows done in the audit, noting the
     obsolete `ContextStart` row.
   - Turn on the `check-lints` rule of the audit's §5 item 9 for these
     files.

**Checks after every step:**
- **Builds:** `cargo xtask guest-dlls` and `guest-progs`.
- **The probe:** under minwine its output must equal step 0's baseline,
  except the lines step 0 found varying.
- **Named cases:** `m9_actctx`, `m9_com`, `k32_pool`, `m9_pool_races`,
  `k32_threads`, `k32_tlsthreads`, `k32_dllmain`, `m6_selfcheck`.
- **Default conformance**, with no audio case.
- **Guest checks:** `check-guest-unsafe`, `check-lints`,
  `check-guest-binaries`, guest clippy with `-D warnings`, and `fmt`.
- **Host tests** for `nt-types` (step 1).

At the end, `cargo xtask ci --release --without-math-reference`: no CRT
math changes. No native run is needed, because nothing a program can see
changes. If a step finds that it cannot keep the probe output identical,
it stops and reports instead of adjusting the baseline.

## 6. Risks and open questions

- **Bytes a program sees.** The padding rule (§3.1) and the partial-struct
  rule exist because a whole-struct write or read can touch bytes today's
  code does not. The probe baseline catches the query answers it prints,
  but not every padding byte. A host test per struct compares its bytes
  against today's field-by-field writer for a few inputs.
- **Concurrent release.** A handle a program passes can be freed by another
  thread between validation and use, as today. `ActCtx` does not make this
  safe; `ActCtxRef` narrows it as `Held` does. Pinning is the open item D683
  recorded.
- **`Drop` and guest exceptions** (§3.3): the same as today, documented,
  not fixed.
- **The `unsafe` count.** `check-guest-unsafe` counts the sites:
  `Box::from_raw` in `Stack::unlink` and in `release`, plus the two named
  views. The D entry lists them.
- **Typed addresses in `nt_types::abi`.** Its fields stay `u64`, by its
  rule, so `GuestPtr` (which lives in guest-common, above `nt-types`)
  wraps them at use. An alternative is a pointer type in `nt-types` that
  `GuestPtr` converts from, as `BuffPtr` does. That decision belongs to
  step 7 as a whole, not to this area.
- **Not covered by a minwine case:** the thread-pool callback's frame
  flags, the APC frame and a `DllMain` that leaves frames active (D686,
  D687 list them as unobserved). The rewrite keeps their behaviour, but no
  case checks that it does except `k32_pool` for the first.
