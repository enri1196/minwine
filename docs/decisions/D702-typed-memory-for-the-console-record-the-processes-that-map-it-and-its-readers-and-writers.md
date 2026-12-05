# D702. Typed memory for the console record: the processes that map it, and its readers and writers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The console record (D651 item 1), the memfd
`minwine-console` that every process attached to a console maps
`MAP_SHARED`, is described by `#[repr(C)]` structs in nt-layer
`console.rs`:
- `RecordHeader` (512 bytes) holds the magic, the version, the size, the
  64-byte robust mutex at 64 and the console's words from 128 to 232. It
  also holds the VT parser's pending bytes at 232 and the saved termios at
  320.
- `ListedIds` (8 bytes) is one attached process's Windows id and host id.
- `Slot` (256 bytes) is one screen buffer's state.
- `RecordLayout` (67,334,144 bytes, `RECORD_SIZE`) is the whole record:
  the head, the attached processes' ids at 512, their start times, groups,
  event words and sequence numbers, the two titles at 8192 and 73728, the
  input queue of `INPUT_RECORD`s at 139264, eight `Slot`s at 221184 and
  their cells at 225280.

This is the D entry that D688 rule 8 asks for the first of nt-layer's
regions shared between processes. It is written with the commit that types
the region (the step 7 audit's part 2 §H unit 10). Every offset is today's:
the structs assert the literals that the `at::` and `slot::` constants held.
A printed table of every constant, taken before and after the change,
matches, so `VERSION` stays 5 (D688 rule 11).

**How the record is reached.** No process forms a Rust value or reference
over the mapping. `sys::shm::SharedMap` hands out `AtomicU32` and
`AtomicU64` words at offsets, and runs the mutex functions at `LOCK`. The
`at::` and `slot::` constants are now each field's `offset_of!`. The
per-process lists are reached through `at::windows_id(i)`, `host_id`,
`start`, `group`, `events` and `seq`, which index the struct's arrays. Every
load and store keeps its width and its ordering:
- The creator stores `version` and `size` (relaxed), then `magic`
  (release).
- An attaching process loads `magic` (acquire), then `version` and `size`.
- The other words are relaxed and read under the record's lock.
- The event words are the exception: `fetch_or` (acq-rel) and futex wakes
  without the lock.

**Who maps it.** Every minwine process attached to the console maps it:
- **The creator** makes it through `Console::create` or `new_console`: the
  first process on a terminal, `AllocConsole`, a `CREATE_NEW_CONSOLE` child
  or a pseudoconsole (`console/pseudo.rs`).
- **Children** get its descriptor and `nt_layer::console::VERSION` through
  the bootstrap (runtime `launch.rs`, `children.rs`), and refuse another
  version.
- **`AttachConsole`** opens another family member's descriptor again
  through `/proc` (D655 item 3).

A child runs `minwine-child` from the parent's directory, so parent and
child are normally one build. A process of another build attaches only when
its magic, `VERSION` and size match, and then reads the same words at the
same offsets.

**Readers and writers.** All of them are in nt-layer:
- `console.rs`: `Record` and its accessors, the attached list, titles,
  termios, control events and the queue.
- `console/input.rs`: input mode, code page, Ctrl-C and cursor reports.
- `console/output.rs`: slots, cells, terminal size, SGR state and
  cursor-known.
- `console/pseudo.rs`: through `Console`.

The runtime reaches the record only through nt-layer's `Console`:
- `ctrl.rs`'s watcher uses `take_events`;
- `children.rs` and `launch.rs` pass the descriptor on.

No guest code and no program sees the record.

**What this rules out.** Moving an offset, resizing a field or the record,
or changing a store's order or ordering without bumping `VERSION`, every
reader and this entry. A second definition of the record's layout is ruled
out too.
