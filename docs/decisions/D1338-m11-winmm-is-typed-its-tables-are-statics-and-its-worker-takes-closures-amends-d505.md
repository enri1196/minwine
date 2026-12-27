# D1338. M11: winmm is typed, its tables are statics and its worker takes closures (amends D505)

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** winmm.dll is converted as xaudio2_9 was (D1337): its exports, its own functions, its statics and its imports take typed pointers, handles, strings and COM objects. The user approved it on 2026-12-26.

**The tables (amends D505 item 2).** The timer events, the period requests, the waveOut streams, PlaySound's slot and the open multimedia files are each a `static RwLock<…>` (D1335). Before, each was a heap block that `DllMain` made, reached through a function that took the lock and ran a closure. The lock is now a guard on a line of its own, and winmm's attach makes nothing, so it cannot fail for lack of memory.

**The worker (D513 item 2).** `worker::run` takes a closure and gives back what it returns, or `None` when the worker cannot run. Before, a caller gave a command number, the address of a block of arguments and the block's results came back through the same address. `Errand` in `ptr.rs` lends the closure to the worker, and the caller waits until the worker is done with it.

**The multimedia handles.** `HWAVEOUT`, `HWAVEIN`, `HMIDIOUT`, `HMIDISTRM`, `HMMIO`, `HMODULE`, `HRSRC` and `HGLOBAL` have a type each. They are not kernel handles, so none is a `Handle` (D1336). A `HWAVEOUT` and a `HMMIO` keep the address of winmm's own block, and are looked up in the table before they are used.

**The strings.** `Str` is an ANSI or a UTF-16 string of the program. The A and W functions share one body, and the address no longer travels beside a flag that says how to read it.

**A handle or a pointer in a static.** `Atomic<T>` in guest-common holds a `Handle` or a `GuestPtr` that several threads read. It is for winmm's own statics. A field of an object that the program holds stays a `GuestPtr` with `load` and `store` (D1337).

**What stays a number.** `dwInstance`, a timer's user value, the parameters of `waveOutMessage`, `mciSendCommand` and `mmioSendMessage`, and the callback of an open or a timer stay `Ptr`: another argument says what each is. `crates/winmm` keeps plain addresses, because its tests run on the host; the DLL converts where it calls it.

**Checks.** The 13 winmm cases pass: five of the audio-loopback profile and eight of the no-display profile. A throwaway program called what those cases leave out, among them the window and thread callbacks, the volume functions, MIDI, MCI and a program's own I/O procedure. It printed the same 964 lines with the old and the new DLL in both widths, four times. Two threads print in the callback part, and their lines interleave differently from run to run. The code of every other DLL is the same byte for byte.
