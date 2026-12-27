# D1359. M11: setupapi is typed, and a device set keeps its devices

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** setupapi.dll is converted as dbghelp was (D1358): its exports, its imports and its own functions say in their types what a pointer, a handle, a device or an error is, where they took a `u64`. The user approved the conversion on 2026-12-27. A device information set now owns the devices it was made with. It amends D764, D800, D825, D907, D942 and D944.

**Types.**
- `HDevInfo` is a set's handle. `with`, `device`, `nth`, `add` and `destroy` are all that can be done with one. Each takes the lock of the sets once and gives copies out, so that no reference into a set outlives the lock.
- `DevInst` is a device node's number, and `Device` a device as it was when it was listed: a monitor's record or a HID collection's. The records' offsets are used in `device.rs` only.
- `Chars` is the program's text buffer, of bytes or of UTF-16. An A function's buffer cannot be passed as a W function's. `Error` is the last error a function leaves, and `ConfigRet` what a `CM_*` function returns.

**A set keeps its devices.** Learn has `SetupDiGetClassDevs` return a set that contains the devices, present at that time with `DIGCF_PRESENT`. minwine's held only which kinds it was of, and every call listed the devices again and took one by its place. What that did, each seen with the old DLL:
- A monitor or HID device that was plugged in or out while a program went through a set moved the others. The program saw one twice and missed another, and an interface it asked for in the next call could be another device's.
- `CM_Get_Device_ID_ListW` listed the monitors for the size and again for the ids. A monitor that came between the two was written past the end of the program's buffer: 37 times in 2,000,000 calls while monitors came and went. It uses one list.

**A device keeps its number** while the process runs. `node.rs` has the instance ids that were seen, and a number is a place there. The numbers are the same as before for a program during which nothing is plugged in or out: the monitors from 1 (D907), the HID collections from `0x20000` (D942). `CM_Get_Device_IDA/W` answers for one that is unplugged by now too (inferred).

**Races that are gone.** Handles were addresses of 64 markers, looked up under the lock and acted on after it was released.
- Of two threads that destroyed one set both could succeed, and the second then destroyed a set that another thread had just made. One succeeds.
- `SetupDiGetClassDevsExW` with a set that another thread destroyed meanwhile brought the set back, and nobody could free it. The set stays gone, and the call fails with `ERROR_INVALID_HANDLE`.

**What programs see, besides.**
- As many as 65,535 sets at once. The 65th failed with `ERROR_NOT_ENOUGH_MEMORY`, and so did devices for an existing set when 64 were there.
- A handle whose set was destroyed names no newer set. It has a count of the sets that were in its place, which comes round after 32,767 of them.
- The enumerator is read. `SetupDiGetClassDevs(NULL, L"USB", NULL, DIGCF_ALLCLASSES | DIGCF_PRESENT)` returned the monitors and the HID collections; D800's reason, that every device is `DISPLAY`'s, ended with D942. A device instance id chooses that device (Learn). Case is ignored, an empty enumerator is none, and one that no device has gives an empty set (inferred).
- Devices that `SetupDiGetClassDevsExW` puts into a set come after those it has. The monitors were always first.

**What stays the same.** The order of the checks, the error codes, and what a device answers. The id lists and `CM_Locate_DevNodeW` give the monitors only (D909).

**What is left.** The devices are listed one by one. If one is plugged in or out in that moment, another can be missing from the new set; none is in it twice.

**The test script.** `MINWINE_TEST_HID`'s file is read again whenever the devices are listed (`ScriptFile`), so a test plugs devices in and out by changing it. Before, it was read once. A file that cannot be read or parsed then changes nothing.

**What it rules out.** A `SpinLock` for the sets: their memory is the process heap's, and a thread that waits for a spin lock cannot be stopped, while the heap's owner can. They are behind `RwLock`s (D1335).

**Checks.**
- Cases `m11_setupapi_edges` and `m11_wow64_setupapi_edges` have 34 checks each in four groups. With the old DLL some fail in every group, in both widths.
- A throwaway program made 60,000 random calls per width over three monitors and four HID collections, without an enumerator and without devices added to a set. All results are the same as the old DLL's.
- To list four HID collections, go through them and end the set takes 26 to 28 µs, and took 61 to 64.
- Nothing was run on Windows.
