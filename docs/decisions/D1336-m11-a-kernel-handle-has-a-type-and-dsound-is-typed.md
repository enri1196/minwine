# D1336. M11: a kernel handle has a type, and dsound is typed

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** dsound.dll is converted as mmdevapi was (D1335): its exports, its COM methods and its own functions take typed pointers, and its state is reached only through a lock's guard. The user asked on 2026-12-26 for the remaining guest pointers and locks to get types. dsound is the first DLL of that work, because no other branch changes it.

**Handles.** `guest_common::handle::Handle` is a `HANDLE`: an event, a thread, or another kernel object. It is `repr(transparent)` over `SPtr` and widens with its sign, as `Hwnd` does. D1330 left each handle family to the first file that needs it. It does not close the object when it is dropped.

**dsound's state.**
- The table of device objects and buffers is `static STATE: RwLock<State>`. A method that only looks takes `STATE.read()`, and one that changes something takes `STATE.write()`. Before, every method took the lock alone.
- The table is in the DLL's data. Before, it was a heap block made at attach, so the state could be used before it existed. That case is gone, with the check for it.
- A lookup by the program's pointer is a method of `State`, so it needs the guard. It gives references that cannot outlive the guard.
- The program's memory is written after the guard is gone, as before: a bad pointer faults in the caller, whose handler must not run with the lock held. The compiler does not check this rule. `state.rs` states it.

**COM objects.** What the program holds is an `Object<Device>` or an `Object<Buffer>`, so one cannot be passed for the other. dsound calls mmdevapi's objects by their methods' names (D1334). The audio interface lists got the arguments of those methods, from the same Microsoft crate.

**What stays a number.** The addresses that `GetProcAddress` gives are kept as numbers in atomics. `GuestFn` with the function's signature is made where one is called.

**Checks.** The two dsound cases of the audio-loopback profile and the two without a device pass. A throwaway program called the methods those cases leave out: 69 results and the log lines are the same with the old and the new DLL, in both widths. The code of every other DLL is the same byte for byte.
