# D1349. M11: msvcp140 is typed, and a stream function that throws unlocks its buffer

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1418
- **Superseded by:** —

**Decision.** msvcp140.dll is converted as comctl32 was (D1348): its exports, its vftables and its own functions take the C++ object that the pointer is, where they took a `u64`. The user approved it on 2026-12-26.

**An object is a type.** `Obj<Ostream<u8>>` is a `std::ostream *`, and what the class does is its methods. A narrow and a wide stream are two types. The layouts are Microsoft's and are written as `#[repr(C)]` structs, as before (D169, D688, D1176). A slot of a vftable has its signature. C++ holds the objects, so they are reached through pointers, and no method forms a reference to one.

**An exception runs no `Drop`.** A C++ exception leaves through our frames without running their destructors (D169). Two rules follow:
- A function that may have to throw while a guard is held returns `Result<_, Failure>`. `?` drops the guards on the way out, and the export raises the failure when none is left.
- An input or output function ends with `sentry.finish(state)`. It sets the state, ends the sentry, and only then throws.

**What programs see.** Microsoft's STL headers give the rules (`basic_ostream::sentry`, `_Sentry_base`, `_Osfx`, `basic_istream::sentry`):
- A stream function that threw `ios_base::failure` from its sentry, or from `flush`, left the stream buffer locked. The next thread that used `cout` or a file stream then waited without end. The buffer is now unlocked first.
- `_Osfx`, which flushes a `unitbuf` stream, is `noexcept` there. Ours threw if the flush failed and `exceptions()` had `badbit`. It now only sets `badbit`.
- The state is set before the sentry ends, so a stream that a `put` left bad is not flushed any more.

A program's own stream buffer that throws is as D169 says: the exception leaves through our function, `badbit` is not set and `_Unlock` does not run.

**Races this ended.**
- The system category and the `bad_alloc` exception for a process without memory were built at first use, without any ordering between the threads. They are built when the DLL is loaded.
- `_Cnd_do_broadcast_at_thread_exit` unlocked the program's mutexes and wrote its flags under our spin lock. It now takes the entries out first.
- The owner of a mutex and a `locale::id` were read and written without atomics. They are atomic now, at the same cost.

**32-bit programs.** The generated x86 entries (D1175) turn a slot into the function's own type with `guest_common::entry32`, and the result back. A type that has no rule there does not compile. guest-build counted the bytes of an import's arguments only up to the first `)`, so an import with a type in parentheses got too small a number. The linker then took the name from another library or from the undecorated name, with a warning at most. It counts to the end of the list now. The only import of an earlier DLL that this moved is comctl32's `LoadStringW`, now user32's in 32 bits, as its source says.

**What it rules out.** An export does not throw while it holds a guard. An address in a signature is not a `u64`.

**Checks.** Cases `m11_msvcp_sentry` and `m11_wow64_msvcp_sentry` have a stream buffer that counts its locks. The old DLL fails eleven of the nineteen checks in both widths, and the new one passes all. They check the headers' rules; there is no run on Windows yet. A throwaway program called the inserters, extractors, conversions, collation, `time_put`, locales, file modes and error tables with some 100,000 random inputs. The old and the new DLL gave the same results in both widths, apart from the flush after a failed `put`. The instructions of every other DLL are the same.
