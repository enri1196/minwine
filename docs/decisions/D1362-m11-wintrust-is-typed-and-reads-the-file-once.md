# D1362. M11: wintrust is typed, and reads the file once

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1417
- **Superseded by:** —

**Decision.** wintrust.dll is converted as hid was (D1361): its exports, its imports and its own functions say in their types what a pointer, a handle or an owner is, where they took a `u64`. It reads the file it verifies once, through the program's `hFile` if there is one. The user approved the conversion on 2026-12-27. It amends D739 (section 4, `limit wintrust-hfile`) and D954 (rule 10, the message from `CryptQueryObject`).

**Types.**
- `Subject` is the file to verify: `Open`, the program's handle, or `Path`.
- `Store`, `Message`, `Certificate` and `Chain` own what crypt32 gave, and give it back when they drop. A `State` holds them, so a state that cannot be finished leaves nothing behind. Before, one without memory for its block leaked all but the chain.
- `HWvtState` is `hWVTStateData`. `HWvtState::data` gives the `GuestPtr<CryptProviderData>` that the `WTHelper*` functions read.
- `Settings` is the program's `WINTRUST_SIGNATURE_SETTINGS`, and `Settings::report` stores its outputs.

**The race.** `WinVerifyTrust` read the file, verified it, and closed it. For the state it then had `CryptQueryObject` open the path again. If the file was replaced in between, the state had the signer of the file that was verified, and the store and message of the other. With the old DLL and a thread that replaces the file without a pause, about one state in ten was such. The store and the message are now made from the signature's bytes that were verified, as a secondary signature's already were (D1015).

**`hFile`.** Learn: "File handle to the open file to be verified." It was not read, so a file that the program holds open alone could not be verified, and a file that was replaced behind the handle was verified in its place. Now:
- The file behind the handle is verified. That the path does not count then is inferred. A NULL path is refused still, as Learn asks for one.
- It is read through a mapping. A read would move the file pointer, which another thread may be using. That Windows leaves it where it was is inferred.
- `INVALID_HANDLE_VALUE` is as NULL (inferred). A handle that cannot be read gives `TRUST_E_NOSIGNATURE` with the error, as a path does.
- `fOpenedFile` is TRUE if wintrust opened the file, and FALSE with an `hFile` (Learn). It was always FALSE.

**The machine's roots.** wintrust had its own copy of the code of the `machine-roots` crate, which winhttp and wininet link. It uses the crate now, which has the types too and gives the stores' values as they are with `for_each_blob`. The crate reads up to 1,024 entries of a store, as wintrust did; for winhttp and wininet it was 256. Without memory for the roots, the verdict is `ERROR_NOT_ENOUGH_MEMORY`, not that of a file whose root is not trusted.

**What stays the same.** Every verdict, last error and output, and the rest of the state. Threads verify at once: a call shares nothing but the table of states.

**What is left.** A program that never closes its states loses what they hold. With two certificates and a timestamp in each, the 44th open state lacks some of its parts, as crypt32's tables have a fixed size (256 stores), and from the 65th on there is no state. The verdicts are right all the same. Windows has no such limit that Learn names.

**What it rules out.** Going back to the path for anything after the file was read.

**Checks.**
- Cases `m11_trust_edges` and `m11_wow64_trust_edges` have 27 checks each. With the old DLL 10 fail in each width, or 9 if the race does not show, which was so in 2 of 10 runs.
- A throwaway program verified 9,000 randomly damaged files in a 64-bit program and 3,000 in a 32-bit one, with random flags and settings. The verdict, the last error, the outputs and the state are the old DLL's for each, `fOpenedFile` left out.
- A signed file of 60 MB takes 83 ms (137 before), and a small one 3.6 ms (3.7).
- Nothing was run on Windows.
