# D691. Typed guest memory for the thread pool: the pool object and its kernelbase word (amends D268)

- **Status:** active
- **Recorded:** 2026-12-04
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The thread-pool callback object that D268 shares between
ntdll and kernelbase becomes one `#[repr(C)]` struct, `TpObject`, in
guest-common's `pool` module. Both DLLs use it. Its kernelbase word,
`TP_IO_WIN32_CALLBACK`, is now the field `TpObject.win32_callback`, and the
offset constant goes. The layout does not change: every field keeps
today's offset, and the object keeps its 184 bytes (D688 rules 3, 5 and 8).
This is the step 7 audit's §D unit 10.

**Where it lives.** guest-common is the one crate both DLLs link. D268
makes this layout private to minwine's two DLLs: no host code and no other
DLL reads it, and programs see the object only as an opaque `PTP_*`
pointer. That is why it goes in guest-common and not in `nt_types`, which
holds the SDK structures and the layouts shared with the host. ntdll
declares nothing of its own over the object.

**The struct, its readers and its writers.**
- **`TpObject`, 184 bytes:** `kind` (0, a `u32`, with a named zero hole
  at 4), `callback` (8), `context` (16), `pool` (24), `pending` (32),
  `refs` (40), `group` (48), `group_next` (56), `cancel_callback` (64),
  `finalize` (72); the timer's `due` (80), `period` (88, `u32`), `set` (92,
  `u32`) and `timer_next` (96); the wait's `waiter` (104), `slot` (112),
  `handle` (120) and `deadline` (128); `reported` (136, `u32`, with a
  named zero hole at 140); the I/O object's `io_started` (144),
  `io_discarded` (152) and `io_lock` (160); `win32_callback` (168); and
  `actctx` (176).
  - **Allocation.** ntdll's pool allocates it on the process heap. A
    program can see its size in a heap walk, so the size is asserted. ntdll
    makes it whole, zeroed except for what it sets, before any other
    thread or kernelbase can reach it. It is published by being linked
    into a cleanup group and by being written to the caller's out
    pointer.
  - **The handle.** The object's address is the `PTP_WORK`, `PTP_TIMER`,
    `PTP_WAIT` or `PTP_IO` the program holds (D688 rule 4). ntdll frees it
    when its last reference goes.
  - **ntdll's pool** reads and writes every field but `win32_callback`
    through field projections, never through a Rust reference (D688 rule
    1). Other threads touch the object, and the program can reach it.
  - **The atomics stay as they are.** `pending` and `refs` change only by
    the same atomic calls on the field's address. `kind`, `period`, `set`
    and `reported` keep their 32-bit atomic loads and stores.
- **`win32_callback`, the word D268 reserves for kernelbase:**
  - **Writer:** kernelbase's `CreateThreadpoolIo` stores the application's
    `PTP_WIN32_IO_CALLBACK` there. It does so after
    `TpAllocIoCompletion` succeeds and before it returns the object to the
    program, so before any operation can start.
  - **Reader:** kernelbase's own I/O callback reads it, on a pool worker
    thread, each time it runs.
  - **ntdll** zeroes it when it makes the object and frees it with the
    object. It never reads or writes it otherwise, as D268 says.

**The SDK structures.** `TP_CALLBACK_ENVIRON_V3` (`winnt.h`, 72 bytes)
and `TP_POOL_STACK_INFORMATION` (16 bytes) join `nt_types::abi` as
`TpCallbackEnvironV3` and `TpPoolStackInformation`. They need no entry of
their own.
- **The environment.** ntdll reads only the fields it reads today, one by
  one, never the whole struct. The environment is the program's, and a V1
  environment is shorter than V3.
- **The timer queues' environment.** The copy in ntdll's `tqueue.rs` (its
  72-byte size and its pool at `+ 8`) is replaced by the struct.

**Context.** D688 rule 8 lists `TP_IO_WIN32_CALLBACK` as an entry still
to be written, and D268 as already recording the pool object. Each was to
name its struct when that lands. D268's body stays as decided. This entry
adds the struct, its home and the word's readers and writers.
`guest_common::pool::TP_IO_WIN32_CALLBACK` in D268 and in `docs/abi.md`
is now `guest_common::pool::TpObject.win32_callback`, at the same
offset, 168.

**Rules out.** A second definition of the object in ntdll or kernelbase.
Any reader of `win32_callback` other than kernelbase. A whole-struct read
of a program's callback environment.
