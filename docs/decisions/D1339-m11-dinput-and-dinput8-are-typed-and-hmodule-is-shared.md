# D1339. M11: dinput and dinput8 are typed, and HMODULE is shared

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** dinput.dll, dinput8.dll and the crate they share (D460) are converted as winmm was (D1338): the exports, the COM methods, the crate's own functions and its imports take typed pointers and handles. The user approved it on 2026-12-26.

**The interface pointers.** A method takes a `GuestPtr<IDirectInput>` or a `GuestPtr<IDirectInputDevice>`. Each stands for every generation of its interface, W and A, because one method body serves them all. `Object` is the block behind either pointer. `Object::of` finds it from the pointer and says whether the pointer was the W one, and only `Object` reads or writes the block's fields.

**The host's device.** `Host` is a device id that cannot be 0. A device that was never initialized has none, so its `host` is `None`, and a method has to say what it answers then before it can ask the host anything. Before, each method compared a number with 0. The order of every method's checks is unchanged.

**Operation 113's answer.** `Answer` has the HRESULT, the count or id, and whether the operation could not read a pointer of the program's. Before, it was one `u64` with two halves, or a Win32 error. The arguments of the operation stay numbers: they are that call's ABI, as operation 115's are (D1337).

**The enumerations.** `EnumDevices` and `EnumObjects` share one loop, over the record type that the program's callback takes. The check of a creation's module and version is also written once, where three functions had it.

**HMODULE.** `HModule` moves from winmm to guest-common, beside `Handle`, because DirectInput takes one too. It is the address of an image and widens as an address does; a `Handle` widens with its sign (D1336). winmm.dll is the same byte for byte.

**What stays a number.** An enumeration's callback and context, the parameters that no method reads, and the numbers of operation 113. A property's `REFGUID` is a `GuestPtr<Guid>` although a program may pass a small number there (`MAKEDIPROP`): the operation tells the two apart, and the DLL never reads it.

**Checks.** `m9_dinput_scripted` and `m11_wow64_dinput_scripted` pass. `m9_dinput_nopads` was not run as a case, because its compositor (D238) is not on the machine. Its fixture was run by hand under a headless sway with the old and the new DLLs: it printed the same 664 lines with both, and failed with both, because no window gets the focus there. A throwaway program called every method through both DLLs and both character sets, with wrong arguments, uninitialized objects and pointers that cannot be read. It printed the same 1,717 lines with the old and the new DLLs in both widths. The code of every other DLL is the same byte for byte.
