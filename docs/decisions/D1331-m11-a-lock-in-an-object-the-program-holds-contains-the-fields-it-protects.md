# D1331. M11: a lock in an object the program holds contains the fields it protects

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1333, D1335
- **Superseded by:** —

**Decision.** When an object the program holds has a lock, the fields that need the lock are inside it: `GuestMutex<T>` in guest-common's `sync.rs`, a field of the object's struct. The only way to those fields is to lock it. The fields outside need no lock, and the struct's comment says why. The user asked for this on 2026-12-25, starting with mfreadwrite.

**How it works.**
- **Locking.** `field!(at(o), Reader.state).lock()` gives a guard. Dropping the guard lets go of the lock, on every path. A function that needs the lock held takes the guard as an argument.
- **Reaching the fields.** `locked_field!(state, State.len)` gives a `LockedPtr`, which borrows the guard. Using it after the lock is released does not compile. The fields are private to `GuestMutex`, so `field!` does not reach them either.
- **No reference.** The program can write the memory at any time, so a `LockedPtr` reads and writes copies, as `GuestPtr` does (D688 rule 1).
- **The lock.** It is a critical section in the object, so the thread that holds it may take it again. `GuestMutex` keeps 40 bytes for it in both widths. An object whose lock is an SRW lock needs a second kind, added with the first DLL that has one.
- **The imports.** A DLL names its four critical section imports once, with `guest_mutex!` in `imports.rs`, as it does for its heap (D682).

**Why.** The DLLs lock with free functions that take an address, beside fields that anyone can read. Nothing ties the two together, so a function can forget the lock and still compile. mfreadwrite had such a function. `GetCurrentMediaType` read the current type's address and added its reference without the lock, while `SetCurrentMediaType` on another thread could release that type. A test that does both at once ended with an access violation in 6 runs of 6, 64-bit and 32-bit, and passes with the fields inside the lock.

**What it changes for programs.** In mfreadwrite, `GetCurrentMediaType`, `GetStreamSelection` and `SetStreamSelection` now take the reader's lock, as `SetCurrentMediaType`, `SetCurrentPosition` and `Flush` did. They wait while another thread's `ReadSample` decodes. The reader's size is the same.

**What was rejected.**
- **A guard alone, with the fields beside the lock.** It unlocks by itself, but the fields can still be read without it.
- **A guard that gives a `GuestPtr`.** That pointer can be copied and used after the lock is released. The first version of this change did so by accident in two places, inside `field!`, and it compiled.
- **`MutexPtr<T>` for the whole object.** The name says that everything behind it needs the lock, and that is not true of such an object.

**What it does not do.** Someone still decides which fields go inside. A `GuestPtr` made from the object's address and an offset gets around the type, as it gets around any other.

**What follows.** mfplat and mmdevapi are next. Data that is the DLL's own, not in an object the program holds, needs no `GuestMutex`: an ordinary mutex that owns its value can give references, as `SpinLock` does.
