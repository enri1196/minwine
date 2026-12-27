# D1335. M11: an SRW lock contains what it protects, and mmdevapi is typed (amends D1331 and D1334)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** mmdevapi has typed pointers, typed COM interfaces and locks that contain what they protect, as mfplat and mfreadwrite do. Its locks are SRW locks, so guest-common's `sync.rs` has them in two forms. The user asked for this on 2026-12-25.
- **`GuestMutex<T>`**, D1331's type, takes either kind of lock. It is for fields of an object the program holds.
- **`RwLock<T>`** is for the DLL's own data in a `static`. `read()` and `write()` give guards, and the guards give references, as std's `RwLock` does.

`srw_locks!` in a DLL's `imports.rs` makes both over the four functions the DLL imports.

**An example.** `IAudioClient::GetBufferSize` was `fn get_buffer_size(this: Ptr, out: Ptr) -> u32`, and it read the capacity from the object in a closure that ran under the lock. Nothing stopped a read outside the closure. It is now:

```rust
extern "system" fn get_buffer_size(this: GuestPtr<AudioClient>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let s = this.lock();
    match s.query() {
        Ok(()) => {
            out.write(s.capacity());
            hr::S_OK
        }
        Err(h) => h,
    }
}
```

**What differs from a critical section.**
- Zero is a free SRW lock, so it is neither made nor ended. `init` and `delete` do not exist for it.
- A thread that takes an SRW lock it already holds waits for ever. With a critical section it goes on. A function that needs the lock held therefore takes the guard as an argument and does not lock again.

**The audio client.** Everything that changes after a client's creation is in `State`, inside its `GuestMutex`. `this.lock()` gives a `ClientGuard`: the lock, and a copy of the `wasapi::client::Client` that decides what a call does. Dropping it writes the copy back and then lets go of the lock.

**The DLL's own data.** The notification clients, the session events' registrations and the session table are each in one `RwLock`. The first two are held to read while the program's callbacks run, as before, so none is called after its Unregister returned. The session table keeps its `session::with` closure, because each use has work to do after the lock is released.

**What it amends.**
- **D1331** has one kind of lock and names SRW locks as the next one to add.
- **D1334** converts mfplat and mfreadwrite. The Core Audio interfaces are now in `guest_common::com` too, with the same source: Microsoft's `windows` crate 0.62.2. An argument can also be a float or a `PROPERTYKEY` by value.

**What stays the same.** No block changes its size (D688 rule 3), and the order of locks, checks, faults and writes is as it was. Two things are stricter: `GetService` reads the client's session under the lock, and so does the last `Release`. Only `mmdevapi.dll`'s code changes; the other DLLs' is the same byte for byte in both widths.

**Ruled out.** `RwLock` for an object the program holds. Its guards give references, and the program can write to that memory while one lives (D688 rule 1).
