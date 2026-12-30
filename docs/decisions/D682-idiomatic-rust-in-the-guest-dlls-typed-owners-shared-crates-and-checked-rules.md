# D682. Idiomatic Rust in the guest DLLs: typed owners, shared crates and checked rules (amends D14, D623)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D688, D860, D1490, D1627
- **Superseded by:** —

**Decision.** The guest DLLs move from C idioms to typed Rust, as
`docs/plans/guest-rust-idioms.md` proposes, in the order of its §3. The
user asked on 2026-12-02 for the plan to be carried out task by task, one
commit per task, and for any further C idiom found on the way to be added
as a task and fixed. This entry records the rules the work follows, the
places where building them showed the plan had to change, and the checks
that keep the rules.

This entry was recorded as D674 on its branch and renumbered D682 at the
merge into master, because master's M9 Task 42 had taken D674 to D681.

**1. Every allocation has a typed owner.** minwine's own state in a guest
DLL is owned by `Box<T, ProcessHeap>`, `Vec<T, ProcessHeap>` and peers; a
secret by the same types over `SecretHeap`. A block the guest receives
and frees with a Windows function is owned by a type whose `Drop` frees
it until an explicit `into_raw` hands it over (`HeapBlock`, and the other
owner types of the plan's §2.1a). No code holds a bare address it must
remember to free. Taking ownership back from the guest (`from_raw`) is
done in one place per kind, behind the validation a handle table or the
API contract provides.

**2. The allocators** live in `guest-common::heap` and implement
`core::alloc::Allocator` (stable since 1.100, D622):
- `ProcessHeap`: blocks of the process heap through ntdll's
  `RtlAllocateHeap`/`RtlFreeHeap` (flags 0; `allocate_zeroed` passes
  `HEAP_ZERO_MEMORY`).
- `SecretHeap`: the same blocks, wiped with volatile writes before they
  are freed (D623 items 1 and 2).
- Both are generic over the DLL's own imports: guest-common cannot import
  from ntdll (ntdll links it too), so each DLL names its two heap imports
  once with `guest_common::process_heap!`, which defines the DLL's
  `ProcessHeap`, `SecretHeap` and `HeapBlock` aliases.
- The layout logic (the block for a layout, over-alignment, the wipe) is
  D623's `cng::heap`, moved unchanged in behaviour to a new `no_std` host
  crate, `crates/heap-core`, and host-tested there against a mock heap,
  with Rust's `Allocator` contract (zero-sized layouts, every alignment,
  `grow`, `shrink`) covered before any DLL switches.

**3. rustc requires a global allocator.** The plan said no DLL but bcrypt
would have a `#[global_allocator]`. rustc refuses to link a binary that
uses the `alloc` crate without one ("no global memory allocator found but
one is required"), even when every `Box` and `Vec` names its allocator;
checked on 2026-12-02 by building version.dll with one `Vec<u8, A>`. So a
DLL that uses `alloc` installs `guest_common::explicit_allocators_only!()`:
a global allocator that never allocates and fails fast
(`STATUS_INTERNAL_ERROR`, as a panic does) if anything reaches it. An
implicit `Global` allocation is then a visible bug, never a silent heap
block, which keeps the plan's intent. bcrypt keeps its real global
allocator, now `SecretHeap`, as the floor for the RustCrypto crates that
allocate internally (D623 item 3).

**4. Unsafe confinement (amends D14).** Besides each DLL's `ptr.rs` and
`imports.rs` and guest-common's `rt.rs` and `intrinsics.rs`, `unsafe` is
allowed in guest-common's `heap.rs` (the `Allocator` impls and the owner
types' `from_raw`), `handles.rs` (taking a validated handle back as its
owner) and `sync.rs` (the spin lock's cell). `#[global_allocator]` is
allowed in bcrypt's `lib.rs` (D623) and in guest-common's `heap.rs`, where
the macro of item 3 is defined.

**5. Shared code is a crate.** Source is never shared by a `#[path]` that
leaves its own crate (`../`). `crates/pe-core` (`no_std`, no
dependencies) holds the PE resource reader and writer that kernelbase,
kernel32 and `crates/pe` share; vcruntime140's `eh.rs` and `ptr.rs` move to
a crate their users depend on. A `#[path]` to a sibling file inside the
same crate (test modules, generated tables in `crates/`) is not sharing
and stays: the plan's "rejected anywhere" is narrowed to that.

**6. Typed guest memory, locks, handles, calls and entries** follow the
plan's §2.3 to §2.6: `GuestPtr<T>` with `offset_of!` projections over
`read_unaligned`/`write_unaligned` (D14's fault contract unchanged), one
`SpinLock<T>`, one `handles::Table`, one `GuestFn` holding the
`transmute`, one `own_entry!` macro. The safe functions that return a
`&'a mut` slice for an arbitrary address and lifetime are removed once no
caller is left.

**7. The checks.** `cargo xtask check-lints` gains two source rules over
`guest-dlls/` and `crates/`:
- a `#[path]` that leaves its crate (item 5);
- a call to `RtlAllocateHeap`, `RtlReAllocateHeap`, `RtlFreeHeap`,
  `HeapAlloc`, `HeapReAlloc`, `HeapFree`, `LocalAlloc`, `LocalReAlloc`,
  `LocalFree`, `GlobalAlloc`, `GlobalReAlloc`, `GlobalFree`,
  `CoTaskMemAlloc`, `CoTaskMemRealloc`, `CoTaskMemFree`, `SysAllocString*`,
  `SysReAllocString*`, `SysFreeString`, `VirtualAlloc`, `VirtualFree`,
  `NtAllocateVirtualMemory` or `NtFreeVirtualMemory` outside
  guest-common's `heap.rs`, the DLLs' `imports.rs` (which declare them)
  and the allocator implementations, which *are* those functions:
  ntdll's `heap.rs` and its syscall stubs, kernelbase's `memory.rs`,
  ucrtbase's and msvcrt's `heap.rs`, combase's `memory.rs` and
  oleaut32's `bstr.rs`.

Each rule starts as a warning and becomes an error in the step that
removes its last violation (step 4 for `#[path]`, step 5 for raw
allocations), so code written meanwhile follows the rules from the start.

**8. Behaviour does not change.** Blocks a program can observe (heap
walks, `HeapSize` of a returned block) keep their sizes and heaps;
minwine's private blocks may change size when they become Rust structs.
Every step is checked by clippy `-D warnings` on both targets,
`check-guest-unsafe`, `check-lints`, the guest build and
`check-guest-binaries`, plus the affected DLLs' conformance cases where
the host runtime can be built.

**Rules out:** hand-written `alloc`/`free` helpers in a DLL; a raw heap
block as the owner of minwine's own state; a `#[global_allocator]` that
allocates anywhere but bcrypt; copying source between crates by path.
