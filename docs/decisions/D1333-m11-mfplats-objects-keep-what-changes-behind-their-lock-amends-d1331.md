# D1333. M11: mfplat's objects keep what changes behind their lock (amends D1331)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** mfplat's attribute stores, media types, samples and device managers use `GuestMutex` (D1331), and its functions take typed pointers (D1332). The user asked for the conversion on 2026-12-25. It needed two things that D1331 does not have.

**A lock that the program holds.** `IMFAttributes::LockStore` returns with the lock held, and `UnlockStore` lets go of it in a later call, so no guard can stand for it. `GuestMutex` has `lock_for_program` and `unlock_for_program` for such a pair, and only for that. Code of our own takes a guard.

**A Rust value behind the lock.** An attribute store is a box of the DLL's own on the process heap, and the object holds its address. The address is now inside the `GuestMutex`. `ptr::store` takes the guard and gives a `&mut Store` that cannot outlive it. That is no exception to D688 rule 1: the reference is to the DLL's box, not to the object.

**What it changes for programs.** A sample's buffers, times and flags had no lock, although its attributes did. They now share that lock. With one thread adding and removing buffers while another read them, the program ended with an access violation in 12 runs of 12, 6 of them 32-bit. `m11_mf_reader` has the test, and it passes. No native run shows what Windows does there.

- `ConvertToContiguousBuffer` holds the lock to its end, so a buffer that another thread adds meanwhile is not lost.
- `GetTotalLength` and `CopyToBuffer` take a reference on each buffer and call it without the lock, because a buffer may be the program's.
- `LockStore` on a sample also keeps other threads from its buffers.

Every other answer is the same. The objects have the same sizes.

**What stays outside the lock.** Single words that one call stores and another reads: a buffer's length and an async result's status.

**What follows.** mmdevapi is next. It needs a kind of `GuestMutex` over an SRW lock.
