# D720. Typed memory for the fast-sync arena: who maps it, and its readers and writers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The fast-sync arena (D421, D423, D425) is described by
`#[repr(C)]` structs in `nt_types::fastsync`, the one definition that guest
code and the host both use:
- `Arena` (`0xA_0000` bytes, `SIZE`) is the whole region: the 16384 handle
  entries (`u64`) at 0, the slots at `0x2_0000` and the alert words at
  `0x6_0000`.
- `Slot` (64 bytes, `align(64)`) is one fast object's cache line: the state
  word (`u64`) at 0 and a semaphore's maximum (`u32`) at 8. The rest of the
  line is never read or written.
- `Alert` (64 bytes, `align(64)`) is one thread's cache line: the alert word
  (`u64`) at 0. `AlertWord` names the word's two halves, the owner's thread
  id and the flags half that the host futex waits on.

This is the D entry that D688 rule 8 asks for this shared region. It is
written with the commit that types the region (the step 7 audit's part 2
§J migration unit 5). Every offset is today's: the structs assert the
literals that `ENTRIES`, `SLOTS`, `SLOT_STRIDE`, `SLOT_WORD`, `SLOT_MAX`,
`ALERTS`, `ALERT_STRIDE` and `SIZE` held. Those constants, and the address
helpers `entry_addr`, `word_addr`, `max_addr` and `alert_addr` built on
them, are replaced by the fields' `offset_of!` and the elements'
`size_of`. A printed table of every offset and guest address, taken before
and after the change, matches. The arena has no version: it never leaves
the process (below), and the guest DLLs and the runtime that map it are
built from the same tree.

**How the arena is reached.** No side forms a Rust value or reference over
the arena: it is shared between guest threads and the host, and the guest
may write anything into it.
- Guest code projects `GuestPtr`s from `Arena` at `BASE` (guest-common
  `fastsync.rs`, `field!` and an index) and touches each word only with
  `ptr`'s sequentially consistent atomics: entry and word loads, the
  maximum's load, and the word and alert compare-and-swaps.
- The host reaches the words through `sys::mm::SharedRegion`'s `AtomicU64`
  and `AtomicU32` at the same offsets (nt-layer `fastsync.rs`). Every load,
  store, read-modify-write and futex call keeps its width and ordering,
  and the slot's maximum is still stored before the word that carries the
  new tag (D421).

**Who maps it.** Each process maps its own arena: the runtime makes it
(`nt_layer::fastsync::Arena::new`, a memfd of `SIZE` bytes), reserves its
range at `BASE` before any image (runtime `process.rs`'s
`map_fixed_pages`), and maps it over that range (runtime `lib.rs`). No
other process maps it; fast objects are never shared between processes
(D421).

**Readers and writers.**
- **Entries:** written by nt-layer's handle table under the NT layer's lock
  (`handles.rs`, through `Arena::publish`); read by guest code
  (guest-common `fastsync.rs`, for kernelbase's `SetEvent`, `ResetEvent`,
  `ReleaseSemaphore` and non-alertable waits in `sync.rs`).
- **Slot words:** written by nt-layer's sync engine (`sync.rs`, through
  `Arena::alloc`, `free` and `word`) and by guest code's compare-and-swaps;
  read by both.
- **Slot maximums:** written by `Arena::alloc`; read by guest code's
  `ReleaseSemaphore`.
- **Alert words:** claimed, released, set and slept on by the runtime
  (`threads.rs`, through `Arena::claim_alert`, `release_alert`,
  `alert_word` and `alert_futex`); taken by ntdll's
  `NtWaitForAlertByThreadId` path in `sync.rs` (guest-common's
  `take_alert`).
- nt-layer's tests (`fastsync/tests.rs`, `model.rs`) and the runtime's
  thread tests run the same algorithms over the host's mapping.

**What this rules out.** Moving an offset, resizing an entry, a slot, an
alert word or the arena, or changing a store's order or an ordering,
without changing every reader, `docs/abi.md` and this entry. A second
definition of the arena's layout, or an address computed from constants
beside the struct, is ruled out too.
