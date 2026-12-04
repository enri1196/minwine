# D689. Typed guest memory for activation contexts and thread start: layouts, readers, guards and unsafe sites

- **Status:** active
- **Recorded:** 2026-12-04
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Activation contexts and the code around a thread's start and
exit move to typed guest memory under D688's rules, as
`docs/plans/guest-rust-idioms-step7-actctx.md` sets out. That plan covers
§D unit 4 of the step 7 audit, the activation-context and thread rows of
§C U10, and the `PS_ATTRIBUTE_LIST` of §D unit 5. This entry is D688
rule 8's entry for the area, written before the first code commit. It
adds only what is specific to the area. **Nothing a program sees
changes:** every commit leaves minwine's output for `m9_actctx_probe`
byte-for-byte as it was. That output is step 0's baseline: two runs under
minwine at 50b10a25, identical to each other. A behaviour change found
along the way goes in its own commit, under its own D entry, with native
evidence.

## 1. The layouts and their readers

| Layout | Size | Written by | Read by |
|---|---|---|---|
| `ACTIVATION_CONTEXT_STACK`, `nt_types::abi::ActivationContextStack` | 0x28 | ntdll `actctx.rs` | ntdll; programs through `TEB.ActivationContextStackPointer` (0x2C8) |
| `RTL_ACTIVATION_CONTEXT_STACK_FRAME`, `nt_types::abi::RtlActivationContextStackFrame` | 0x18 | ntdll `actctx.rs` | ntdll; programs through the stack's `ActiveFrame` |
| minwine's frame block, `ntdll::actctx::Frame`: Windows' frame, then the cookie at 0x18 | 0x20 | ntdll `actctx.rs` | ntdll; programs (r4: Windows keeps the cookie at 0x18 too, D684) |
| the context object, `ntdll::actctx::ActCtxObject` | 40 | ntdll `actctx.rs` | ntdll only; programs hold its address as the handle |
| the compiled context | its header's total | the runtime and kernelbase (D313, D319) | unchanged: D313's format, behind `manifest::blob` |
| the query answers: `ACTIVATION_CONTEXT_BASIC_INFORMATION` (16), `_DETAILED_INFORMATION` (64), `ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION` (104), `_RUN_LEVEL_INFORMATION` (12), the `_COMPATIBILITY_INFORMATION` header (8) | as named | ntdll | programs, in their query buffers |
| `ACTCTX_SECTION_KEYED_DATA` (112, with `AssemblyMetadata`) | 112 | ntdll, up to `cbSize` | programs; combase `guid.rs` and `activate.rs` (the 0x48 form); comctl32 (the 112-byte form) |
| `ACTCTXW`, `ACTCTXA` | 56 | programs | kernelbase `actctx.rs` |
| `PS_ATTRIBUTE` (32) and `PS_ATTRIBUTE_LIST` with N entries (8 + 32N) | 40, 72 | kernelbase `CreateRemoteThreadEx` (N = 2), ntdll `RtlCreateUserThread` (N = 1) | the host, nt-abi `local.rs` `thread_attributes` |

- **Sizes.** The stack, the frame and minwine's frame block are asserted
  at 0x28, 0x18 and 0x20 (D688 rule 3), and so is the context object at 40.
  A program can see these blocks in a heap walk. The handle stays the
  object's heap address, and validation reads the `mwCX` magic first
  (rule 4).
- **Frame `Flags`.** These are `nt_types::abi` constants. The values phnt
  names come first: `RELEASE_ON_DEACTIVATION` 0x1, `NO_DEACTIVATE` 0x2,
  `ON_FREE_LIST` 0x4, `HEAP_ALLOCATED` 0x8 and `NOT_REALLY_ACTIVATED` 0x10.
  The values runs r4 to r6 showed follow, under names that say they were
  observed: 0x28 for a pushed frame (D684), 0x2B for an inherited frame
  (D686) and 0x20 for the frame of NULL around `DllMain` (D687).
- **The host's copy of `PS_ATTRIBUTE`.** nt-abi's `PS_ATTRIBUTE_SIZE`
  duplicates the guest's layout. It goes in the commit that types the
  guest's lists (rule 5).

## 2. The rulings applied

D688's rules:
- **Rule 1.** Programs can read and write the stack and the frames
  through the TEB, so no `&T` or `&mut T` is formed over either. An owner
  (`Box<_, ProcessHeap>`) allocates and frees, and reads and writes go
  through `GuestPtr` projections.
- **Rule 3.** The sizes of §1 are asserted.
- **Rule 4.** The handle stays the object's heap address.
- **Rule 5.** Windows' structures go in `nt_types::abi`. minwine's own
  `Frame` and `ActCtxObject` stay private to ntdll.
- **Rule 7.** The area's two documented `unsafe` views are the two that
  rule 7's list already names: the PEB's compiled contexts and a held
  context's blob. The plan's §4 calls this "ruling 6", the audit's
  numbering. See "The `unsafe` sites" below.
- **Rule 8.** This entry names the readers and writers.
- **Rule 10.** See §3 and §4.

Reference counts stay atomic operations on the field's address
(`field!(p, ActCtxObject.refs)`). They are never an `&AtomicU32` held
across a call, because another thread's release can free the object
(D683's open race).

## 3. The padding rule

A struct that minwine writes whole into a program's buffer has no
implicit padding:
- each hole is a named `_pad` field, set to zero;
- `#[layout(size = N, no_padding)]` asserts that the field sizes add up to
  the size.

This covers the five query answers, the stack and the frame. Today
`detailed` and `assembly` zero the fixed part and then write fields, and
`push` writes the frame's 4 bytes after `Flags` as zero. A whole-struct
write with zeroed padding gives the same bytes. A host test per struct
compares its bytes with a copy of today's field-by-field writer.

## 4. The partial-struct rule

A structure bounded by the caller's `cbSize` is never written whole.
- **`ACTCTX_SECTION_KEYED_DATA`.** Its fields are written through `field!`
  projections, up to `cbSize`. The thresholds 68 and 72 become the ends of
  `ulAssemblyRosterIndex` (at 64) and `ulFlags` (at 68), taken from the
  struct with `offset_of!`. `AssemblyMetadata` (72 to 112) is part of the
  struct, and ntdll does not write it, as today.
- **`ACTCTXW`.** It is read field by field, as today.
- **`ACTCTXA`.** It is read as one 56-byte `ActCtxA`, the bytes today's
  `[u64; 7]` reads.

## 5. The guards

| Where | Guard | What its `Drop` does (today's code, unchanged) |
|---|---|---|
| ntdll `pool.rs` `run` | `PoolActivation` | pops by cookie and ignores the result |
| ntdll `minwine_call_init_routine` | `InitFrame` | pops its frame by identity, through frames left above it (D687) |
| kernelbase `with_context` (APC dispatch) | `Activated` | calls `RtlDeactivateActivationContext`, which raises on early deactivation, then releases, with the same imports in the same order |

The three differ today, and the guards keep them different. Making them
pop the same way would change behaviour.

**Guest exceptions.** A guest exception that unwinds past one of these
Rust frames skips its `Drop`, because the guest DLLs build with
`panic = "abort"` and have no landing pads. Today's pop after the call is
skipped the same way. The frame stays until the thread's stack is freed
(D685). This is documented, not fixed.

## 6. What is removed

By the end of the plan's step 6:
- `mod obj`, `mod st` and `mod fr` in ntdll `actctx.rs`;
- the free functions over raw addresses that the typed `Stack`, `Frame`,
  `ActCtx` and `ActCtxRef` replace: `stack`, `top`, `active`, `push`,
  `pop`, `push_init_frame`, `pop_init_frame`, `free_frame`, `new_object`,
  `is_object`, `add_ref`, `release` and `Held`;
- every literal offset in the plan's §1 files, the two attribute arrays
  included.

`check-lints`' `computed-address` rule becomes an error for these files.

## The `unsafe` sites

`cargo xtask check-guest-unsafe` allows `unsafe` only in each DLL's
`ptr.rs` and `imports.rs`, and in guest-common's listed files. The area's
sites therefore live in thin, typed wrappers there, each with a `SAFETY`
comment naming the invariant its caller keeps. `actctx.rs`, `pool.rs` and
`thread.rs` stay free of `unsafe`. The sites:

1. **`Box::from_raw` of a frame,** in `Stack::unlink`: an ntdll `ptr.rs`
   wrapper typed on `Frame`.
   - **Its invariant:** the address was found by walking this stack from
     its `ActiveFrame`, and this stack's code put it there with
     `Box::into_raw`.
   - **Its callers:** the cookie pop, the init frame's pop and
     `RtlFreeThreadActivationContextStack`.
2. **`Box::from_raw` of a context object,** in `release` when the count
   reaches zero: an ntdll `ptr.rs` wrapper typed on `ActCtxObject`.
   - **Its invariant:** the magic was valid, the count reached zero, and
     the magic is cleared before the box is freed.
3. **The PEB's compiled contexts** (D688 rule 7's list): a `'static` view
   of a blob in `PEB.ActivationContextData` or
   `PEB.SystemDefaultActivationContextData`.
   - **Where:** guest-common `ptr.rs`, because ntdll's `blob_at` and
     kernelbase's `process_blob` share it.
   - **Its invariant:** those blobs are published once and never freed or
     changed while the process runs (D314, D683 item 4).
4. **A held context's blob** (D688 rule 7's list): a view tied to the
   borrow of `ActCtxRef`, in an ntdll `ptr.rs` wrapper.
   - **Its invariant:** the object's reference is held for the view's life,
     so `RtlCreateActivationContext`'s copy cannot be freed under it.
   - **Where it is used:** every lookup and query.
5. **`Pod` for minwine's private `Frame` and `ActCtxObject`**, which
   `GuestPtr` needs in order to project into them: `unsafe impl Pod` in
   ntdll `ptr.rs`, under the same `SAFETY` wording as guest-common's `pod!`
   list. Windows' structures get theirs in guest-common's list.

`copy_blob` copies the program's data with group C unit 1's helpers
(`GuestSlice`, `read_bytes_into`, in guest-common since 56796d1d), with
no new `unsafe`.

## Not covered by a minwine case

No minwine case checks these, and the rewrite keeps their behaviour:
- the thread-pool callback's frame flags (`k32_pool` runs the path);
- the APC frame;
- a `DllMain` that leaves frames active.

D686 and D687 list them as unobserved.

**Rules out:**
- `&T` or `&mut T` over the stack, a frame or a context object;
- a whole-struct write with implicit padding into a program's buffer;
- a whole-struct write of a `cbSize`-bounded structure;
- a guard whose `Drop` does more or less than today's pop;
- `unsafe` in `actctx.rs`, `pool.rs` or `thread.rs`.
