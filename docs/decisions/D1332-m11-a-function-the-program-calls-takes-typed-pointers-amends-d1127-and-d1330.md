# D1332. M11: a function the program calls takes typed pointers (amends D1127 and D1330)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1334
- **Superseded by:** —

**Decision.** `GuestPtr<T>` is pointer-sized: it stores a `Ptr`, 8 bytes in a 64-bit DLL and 4 in a 32-bit one, where it stored a `u64` in both. An export, a COM method or a thread procedure can therefore take a `GuestPtr<T>` as its argument, and it does in the files converted to it. The user asked for this on 2026-12-25, starting with mfreadwrite.

**An example.** `IMFSourceReader::GetStreamSelection` is `fn get_stream_selection(this: GuestPtr<Reader>, index: u32, out: GuestPtr<u32>) -> u32`. It took three integers, and its first line turned two of them into addresses.

**What it amends.**
- **D1330** says that an export takes `Ptr` and `SPtr` and converts them in its first lines. A pointer to a known type is now typed in the signature. `Ptr` stays for an argument whose type the DLL has no name for, such as the program's own COM objects.
- **D1127** rules out newtype wrappers around pointers, because they would change the x64 types of every body. `Ptr` and `SPtr` stay plain integers. `GuestPtr` was already a type of its own, and `addr()` still gives the `u64` that the DLLs compute with.

**What the type says.** It says what the argument should point to. The program can still pass NULL or a bad address, so the checks stay, and a bad address faults as before (D14).

**Why not before.** With 8 bytes in both widths, a 32-bit method that took a `GuestPtr` would have read two argument slots for one and popped too many. A compile-time assertion now holds its size to a pointer's.

**Cost.** The x64 code of all 85 DLLs is the same byte for byte, mfreadwrite's included. In 32-bit, 36 of 78 DLLs have different code, most of it a little smaller, because an address is no longer kept in two registers.

**What follows.** Other files change their signatures when they are converted, one DLL at a time.
