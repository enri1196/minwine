# D569. M9 Task 35: bcrypt objects and handles live in the guest heap; the cng crate, pseudo-handles, object buffers and cleanup

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D574, D580
- **Superseded by:** —

**Decision.** Provider and object state is guest-side, in `bcrypt.dll`,
allocated from the process heap as on Windows. A bcrypt handle is the
guest address of a guest-heap object (or of the object's place in a
caller's buffer) whose first field is a type tag; it is never a host
pointer, a host descriptor or an nt-layer handle. Algorithm tables,
property logic and argument validation live in a new crate `crates/cng`:
`no_std`, `forbid(unsafe_code)`, host-tested, used by `guest-dlls/bcrypt`
as `crates/crt`, `crates/xaudio2` and `crates/wasapi` are used by their
DLLs. The user decided this on 2026-11-30. Points Windows does not
document are marked **to check (probe, family)** and are settled by
`m9_bcrypt_probe` (D573) before the code that depends on them.

**Context.**
- Microsoft's documentation, read 2026-11-30: "BCryptOpenAlgorithmProvider
  function (bcrypt.h)", "BCryptCloseAlgorithmProvider function",
  "BCryptGetProperty function", "BCryptSetProperty function", "CNG
  Algorithm Pseudo-Handles"
  (https://learn.microsoft.com/en-us/windows/win32/seccng/cng-algorithm-pseudo-handles),
  "Cryptography Primitive Property Identifiers", "BCryptCreateHash
  function" (the `pbHashObject`/`cbHashObject` rule: a caller buffer of
  BCRYPT_OBJECT_LENGTH bytes, or NULL and 0 for the provider to allocate,
  Windows 7 and later).
- `bcrypt.h` sets `BCRYPT_OBJECT_ALIGNMENT` to 16.
- The pseudo-handle page defines values `0x1` to `0x4A1` (low nibble 1),
  some of them later than Windows 10 (D570 item 2), and says any
  `BCryptSetProperty` on them fails because they are shared.
- Windows' handles are, as far as public material shows, pointers into
  user-mode memory; whether they are process-heap blocks is **to check
  (probe, heap)** with `HeapValidate`/`HeapSize` on the handle.

**1. Where things live.**
- `crates/cng` (pure, host-tested): the frozen algorithm table (D570), the
  property table and the get/set rules, the flag masks and the order in
  which arguments are checked for each of the nine exports, the
  enumeration buffer layout (computed into a byte slice the DLL hands it),
  chaining-mode and other settable state as plain values, the tag
  constants and the pseudo-handle map. It depends on no other workspace
  crate and on no crypto crate.
- `guest-dlls/bcrypt`: the exports, raw guest memory through its `ptr.rs`
  (the only unsafe module, invariant 4), the heap calls and the NT calls
  through ntdll, which is its only import. No private bridge and no new
  runtime state: nothing about a bcrypt object crosses the gate.

**2. Object layout.** Every object starts with a 32-bit tag naming its
type: algorithm, and (for Tasks 36 to 38) hash, key and secret. The tag
values are minwine's own, since Windows' internal layout is undocumented;
whether a program can see a difference is **to check (probe, types)**. An
algorithm object holds the table index, the open flags
(`BCRYPT_ALG_HANDLE_HMAC_FLAG`, `BCRYPT_HASH_REUSABLE_FLAG`,
`BCRYPT_PROV_DISPATCH`, as D570 accepts them) and its settable properties
(chaining mode, effective key length, message block length, curve).
Algorithm objects hold no secret.

**3. Handle validation.** A pseudo-handle (item 4) is recognized from its
value before any memory is read. Any other handle is read as an object
and its tag compared with the type the function needs; a wrong or
missing tag returns the status Windows returns (**to check (probe,
handles, types)**, expected `STATUS_INVALID_HANDLE`). What Windows does
with a pointer to unmapped memory is **to check (probe, hazard)**: if it
faults, minwine reads through `ptr.rs` and faults the same way; if it
returns a status, minwine keeps a guest-side set of live object
addresses (a lock-protected table in `bcrypt.dll`) and checks it before
reading. On close the tag is cleared before the block is freed, so a
stale handle no longer carries a valid tag.

**4. Pseudo-handles.** The values Windows 10 19045 honours (D570 item 2)
map to table entries and share one immutable state per algorithm, with no
heap object. `BCryptGetProperty` answers them from the table;
`BCryptSetProperty` fails with the status Windows returns (**to check
(probe, pseudo)**); `BCryptCloseAlgorithmProvider` on one answers as
Windows does (**to check (probe, pseudo)**) and frees nothing. Values
with low nibble 1 outside the honoured set, and other small values, get
Windows' answer (**to check (probe, pseudo)**).

**5. Object memory.**
- `BCryptOpenAlgorithmProvider` allocates the algorithm object with
  `RtlAllocateHeap` on the process heap, 16-byte aligned (the process
  heap's alignment), and `BCryptCloseAlgorithmProvider` frees it there.
- `BCRYPT_OBJECT_LENGTH` reports Windows' value for each algorithm (table
  data from the probe), not minwine's internal size. Tasks 36 and 37 lay
  their hash and key objects out to fit inside that many bytes of a
  caller's buffer; a state that cannot fit keeps a header in the caller's
  buffer and the rest in one process-heap block it frees at destroy, and
  the owning task records that.
- A caller's object buffer: where the handle points inside it, and what a
  short or misaligned buffer returns, is **to check (probe, types)**
  (BCryptCreateHash with a caller buffer, the buffer at offset 1, one
  byte short). Task 35 records the rule; Tasks 36 and 37 apply it.
- `BCryptEnumAlgorithms` and `BCryptEnumProviders` return one block, and
  `BCryptFreeBuffer` frees it with the same allocator. That allocator is
  the process heap if the probe shows Windows' buffers are process-heap
  blocks (**to check (probe, heap)**), else a private heap created once by
  `bcrypt.dll`. `BCryptFreeBuffer(NULL)` does nothing (**to check (probe,
  freebuf)**).

**6. Cleanup and retention.** An algorithm object is zeroed (tag first)
before it is freed. Hash, key and secret objects (Tasks 36 to 38) zero
their whole object at destroy, in a caller's buffer as in a heap block,
with writes the compiler cannot drop (volatile writes followed by a
compiler fence), and keep no copy of key or message bytes elsewhere.
`bcrypt.dll` never keeps random output: `BCryptGenRandom` writes into the
caller's buffer only, and any intermediate buffer is zeroed after use
(D571).

**7. Threads.** Algorithm objects may be used from several threads at
once. Settable properties are single aligned words written and read
atomically, so `BCryptSetProperty` racing with a reader sees the old or
the new value, never a torn one. Pseudo-handle state and the tables are
immutable. The live-object set of item 3, if it exists, and the private
heap of item 5, if it exists, are the only shared mutable state and take
their own lock; no lock is held across an NT call. Closing an algorithm
handle while another thread uses it, or while hashes or keys made from it
live, is the program's error; minwine's answer follows what the probe
shows Windows does when a derived object outlives its algorithm handle
(**to check (probe, types)**).

**What this rules out.** Provider state in the runtime or nt-layer, host
pointers or nt-layer handles as bcrypt handles, minwine's internal sizes
reported as BCRYPT_OBJECT_LENGTH, Wine's object layout or tables, and
unsafe code outside `ptr.rs`.
