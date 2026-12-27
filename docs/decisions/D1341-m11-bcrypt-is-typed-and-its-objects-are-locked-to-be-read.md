# D1341. M11: bcrypt is typed, and its objects are locked to be read

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1424
- **Superseded by:** —

**Decision.** bcrypt.dll is converted as crypt32 was (D1340): its exports, its own functions and its imports take typed pointers, buffers and handles. A key's or a hash's secret contents can be reached only through the guard that `lock()` returns. The user approved it on 2026-12-26.

**The handles.** `HBcryptAlg`, `HBcryptHash`, `HBcryptKey` and `HBcryptSecret` are four types, so a hash cannot be destroyed as a key. `HProvider` is a handle that a third-party provider gave the router, which a program never sees. `HBcryptObject` is what `BCryptGetProperty` and `BCryptSetProperty` take, which work on all of them. A buffer and its length are one `GuestSlice<u8>`.

**The objects.** `Object::named(h, tag)` is the object that a handle names, and `downcast` the kind of key it is: `Object<KdfKey>`, `Object<CipherKey>`, `Object<AsymKey>` or `Object<Secret>`. The words that never change or are read alone (the algorithm, the flags) are methods of it. What the object's busy word covers (D581 item 8) is not: the key block, the IV, a hash's state, a secret's value and the RC4 position are methods of `Contents`, which only three types reach:

- the guard of `object.lock()`, which lets the word go when it drops;
- `NewObject`, which is not a handle yet: `publish()` writes the tag last and gives the handle;
- `Retired`, whose tag `retire()` cleared, so that no other thread can name it: it is freed once.

The busy word's rule stays (D586 item 6): short work only, never across a call into the program, a wait, or the program's own memory.

**A state is built in place.** `ptr::init` takes the function that makes a hash's state, not the state. The state holds key material, and one passed by value left a copy on the stack.

**The router.** A provider's entry is an `Entry`, and `args!` turns typed arguments into the numbers it is called with. `WrapperPtr` and `ForwarderPtr` are the router's own objects (D645).

**Three small changes inside.** None of them changes an answer. A secret or a hash's state is copied under the lock, and written to the program's memory or to the new object after it. A hash's old key, N and S are copied under the lock before the new block is built from them. Exchanging a block for another is done inside the lock.

**In guest-common.** `BusyWord::lock` takes a `GuestPtr<u32>`; bcrypt is its only user. `LockedPtr::new` makes a locked pointer for a guard of a DLL's own. `GuestSlice` gains `is_null` and `chunks`, and `Atomic<Handle>` and `GuestPtr<u32>` a `compare_exchange`.

**What stays a number.** The host crate `cng` keeps `u64` addresses and handles, as `certs` does (D1340), and its `Provider`, `Loader` and `Registry` traits with it.

**For the merge.** The work in progress for D1308 and D1309 adds an export, `minwine_generate_rsa_key`, to `asym.rs`. After a merge it has to take a `GuestPtr<HBcryptKey>` and call `algorithm` and `make_key` with their new arguments.

**Checks.** The conformance cases that use bcrypt pass, but for one check in `m9_bcrypt_config` that fails as often with the old DLL (below). The six probe programs of M9 were run with the old and the new DLL in both widths, the 32-bit builds with a throwaway replacement for `__try`: 10,331 lines on x64 and 10,273 on x86, a third-party provider behind the router included. The lines are the same but for random values, handle values, timing, and up to two unused bytes of an AES-CMAC state that a caller's buffer holds. Fourteen mistakes that the types are for, such as reading a key's block without the lock or freeing an object twice, do not compile. The code of every other DLL is the same byte for byte.

**A race that was there before.** `notify-child-change` in `m9_bcrypt_config` fails with the old and the new DLL alike: in 10 of 10 runs each on an idle machine, in 3 of 8 each on a loaded one. The likely cause is the watcher of D639 item 4. After a write of this process it waits for 50 ms without a change, then sets no event, because the write was its own; a write of another process within that time would be lost with it. This is not proven here, and this change does not alter it.
