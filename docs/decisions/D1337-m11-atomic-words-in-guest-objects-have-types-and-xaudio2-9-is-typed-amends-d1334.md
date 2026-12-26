# D1337. M11: atomic words in guest objects have types, and xaudio2_9 is typed (amends D1334)

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** xaudio2_9.dll is converted as dsound was (D1336): its exports, its methods, its objects' fields and its own functions take typed pointers, handles and COM objects. The user approved it on 2026-12-26, with winmm to follow.

**Atomic words.** `GuestPtr<T>` has `load` and `store` where `T` is a `u32`, an `f32`, a `Handle` or a `GuestPtr`, and `GuestPtr<u32>` has `fetch_add` and `fetch_sub`. They are for the fields of an object that the program holds and several threads use: no Rust reference to it may exist (D688 rule 1), so its fields cannot be std's atomics. The engine's client is therefore loaded as a `GuestPtr<IAudioClient>`, not as a number.

**Interfaces that are not COM's (amends D1334).** The program's voice and engine callbacks have no `IUnknown` methods, and their methods return nothing. An `interface!` list can now leave out the base, and a method can name what it returns. Without a base there is no `release` to call by mistake.

**The engine.**
- What a program thread asks of the engine thread is an `enum Command`, which carries the request of the one command that has it. Before, it was a number and an address.
- The registered callbacks are inside the `GuestMutex` that protects them. It is a critical section, where it was an SRW lock. The engine thread holds it while it calls the callbacks, and a callback may unregister one: that call now takes the lock again on its own thread, where before it had to know that it must skip it.
- The turn to give a command is a `GuestMutex<()>`. It guards no field, because the engine thread reads the command without it.

**What stays.** The sizes of the three objects (528, 64 and 40 bytes) and the distances between their interface pointers stay, each with an assert (D688 rules 2 and 3). The arguments of operation 115 stay numbers: they are that call's ABI. A pointer that the program gives as a voice may be anything, so it is still checked by its vtable before it is used.

**Checks.** The eight XAudio2 cases and the two dsound cases of the audio-loopback profile pass, and so do the two msvcrt cases that make an engine. A throwaway program called the effect methods those cases leave out: 727 lines are the same with the old and the new DLL, in both widths. The code of every other DLL is the same byte for byte.
