# D623. M9 Task 38: bcrypt.dll's Rust allocator: process-heap blocks wiped before they are freed, and its global allocator (amends D580, D609, D617)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D682
- **Superseded by:** —

**Decision.** bcrypt.dll gets a Rust allocator, `ptr::Heap`
(`guest-dlls/bcrypt/src/ptr.rs`): blocks of the process heap through
ntdll's `RtlAllocateHeap` and `RtlFreeHeap` with flags 0, the two heap
functions bcrypt.dll already imports for its objects, each block wiped
with volatile writes before it is freed. `Heap` implements the now-stable
`core::alloc::Allocator` (D622) and `GlobalAlloc`, and it is bcrypt.dll's
`#[global_allocator]`, so the allocations `rsa` and `dsa` make inside
themselves reach it. This settles D617 item 4: the user decided on
2026-12-01 for its option (a), built as a custom allocator over the
stable trait ("You could update Rust to version 1.100 which stabilizes the
allocator API Trait and create a custom allocator for these features").
Only bcrypt.dll has a Rust allocator; every other guest DLL stays without
one. Recorded in slice 1b, with the allocator and its tests and no
Task 38 crate yet: `rsa` and `dsa` join in slice 2.

**1. Blocks.** The logic is `cng::heap` (safe, `no_std`, host-tested;
bcrypt.dll's `ptr.rs` only turns addresses into pointers, invariant 4):
- A layout aligned to at most 16 bytes is one heap block of its size (1
  byte for a zero size, so every allocation, a zero-sized `Allocator` one
  included, is a distinct block that its deallocation frees). The x64 heap
  aligns every block to `MEMORY_ALLOCATION_ALIGNMENT`, 16 (`winnt.h`); a
  block that is not aligned to the layout is freed again and the
  allocation fails, so no misaligned pointer is ever returned.
- A layout aligned to more is a block of `size + align` bytes; the
  pointer is the first multiple of `align` at least 8 bytes into it, and
  the 8 bytes before it hold the block's address. D617 item 4 (a) had
  refused alignments above 16 and failed fast; Rust's allocator contract
  asks for any valid `Layout`, so they are served instead.
- `size + align` overflowing, and the heap's own failure, are a failed
  allocation (item 4).

**2. Wiping.** Deallocation zeroes the layout's bytes (an over-aligned
block whole, its saved address included) with `zeroize`'s volatile
writes, the D586 rule for sensitive data, before `RtlFreeHeap`: no
private-key integer of a `BoxedUint`, no padding buffer and no
temporary survives in freed heap memory. `realloc`, `grow` and `shrink`
keep Rust's default bodies (allocate, copy, deallocate), so a block that
moves is wiped as well; `RtlReAllocateHeap` is never used, since it may
move a block without wiping the old one. `alloc_zeroed` and
`allocate_zeroed` keep their defaults too.

**3. How `rsa` and `dsa` reach it.** Both crates (and `crypto-bigint`'s
`BoxedUint`, `signature`, `der` and `zeroize` with `alloc`, D617 item 4)
allocate through `alloc::vec::Vec` and `alloc::boxed::Box` with the
default allocator parameter, `Global`, and offer no allocator parameter of
their own. `Global` forwards to the binary's `#[global_allocator]`, so a
global allocator is the only route to their allocations, and it is
defined once, in `guest-dlls/bcrypt/src/lib.rs` (rustc allows one per
linked binary; the DLL is that binary). The same type is also an
`Allocator`, so minwine's own key objects may hold `Box<T, Heap>` and
`Vec<T, Heap>` where naming the allocator keeps ownership and wiping
visible; both routes give the same blocks. bcrypt.dll's existing objects
(algorithm handles, hash, KDF and cipher keys) keep their own
`RtlAllocateHeap` blocks and wipes.

**4. Failure.** `GlobalAlloc::alloc` returns a null pointer and
`Allocator::allocate` an `AllocError`; nothing unwinds (`panic =
"abort"`), and no panic crosses an export.
- Where minwine's code allocates (a key object, a buffer before a crate
  call), it uses the fallible routes, `Heap.allocate` and
  `Vec::try_reserve_exact`, and the export returns `STATUS_NO_MEMORY`.
  `Box::try_new_in` is unstable on 1.100.1 (D622), so a fallible box goes
  through `Allocator::allocate`.
- Inside a crate a failed allocation calls `handle_alloc_error`, which in
  a `no_std` binary panics; guest-common's panic handler ends the process
  with `STATUS_INTERNAL_ERROR` and never returns (`rt::fail_fast`, as for
  any panic). As D617 item 4 records, crate calls are sized and their
  lengths checked before the call, so this is the one remaining
  process-ending path.

**5. Unwinding symbols.** `liballoc` is precompiled with unwinding, so it
references `_Unwind_Resume` and names `rust_eh_personality` in its unwind
information. guest-common already defines both in `global_asm!` (D11):
`_Unwind_Resume` traps (`ud2`; with `panic = "abort"` no landing pad
runs), and the personality returns `ExceptionContinueSearch`, so an SEH
exception unwinding through these frames (D81) skips them. bcrypt.dll
links guest-common, so no new stub is needed; the scratch crate of D617
item 5 needed it only because it did not link guest-common.

**6. Checks.** D580's and D609's "no allocator symbol in bcrypt.dll"
(checked by hand with `nm` in Tasks 36 and 37) no longer holds; in its
place:
- `cargo xtask check-guest-unsafe` refuses a `#[global_allocator]` in any
  guest source other than `guest-dlls/bcrypt/src/lib.rs`. A guest DLL
  without one cannot link `alloc` at all (rustc refuses "no global memory
  allocator found"), so no other guest DLL allocates through Rust.
- `cargo xtask check-guest-binaries` keeps bcrypt.dll's import direction
  (ntdll.dll only, D569 item 1) and its exports equal to its
  `exports.def`, so the allocator shim exports nothing. The heap functions
  it imports stay `RtlAllocateHeap` and `RtlFreeHeap`.
- The unsafe code is `ptr.rs`'s two `unsafe impl`s, each with its
  `SAFETY` argument; `cng::heap`'s host tests check placement, alignment,
  the wipe before every free, failure, and that nothing leaks.

**Amends** D580 ("which `bcrypt.dll` links `no_std` without an
allocator": bcrypt.dll now has this allocator, and only it), D609 (its
exclusion of "a crate with `alloc` ... enabled in `bcrypt.dll`": the
crates D617 lists with `alloc` are allowed, through this allocator) and
D617 (item 4 is decided as above, with the changes of items 1 and 4).

**What this rules out.** A Rust allocator in any other guest DLL; a
private heap, `HEAP_NO_SERIALIZE` or `RtlReAllocateHeap` for these blocks;
freeing a block without wiping it; a crate allocating through anything but
`Heap`; an unwinding or `catch_unwind`-based answer to allocation failure.
