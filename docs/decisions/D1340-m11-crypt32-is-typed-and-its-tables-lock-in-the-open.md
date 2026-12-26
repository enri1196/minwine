# D1340. M11: crypt32 is typed, and its tables lock in the open

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** crypt32.dll is converted as dinput was (D1339): its exports, its own functions and its imports take typed pointers and handles. Its tables of stores, messages, engines and chains are locked in the open, by a guard that unlocks when it drops, and a counted reference to a certificate context is a type that gives itself back. The user approved it on 2026-12-26.

**The handles.** `HCertStore`, `HCryptMsg`, `HCertChainEngine`, `HCryptProv`, `HBcryptAlg`, `HBcryptHash` and `HBcryptKey` are seven types, so a message cannot be closed as a store. The macro that declares such types moves from winmm (D1338) to guest-common as `handle_types!`; winmm.dll is the same byte for byte. Files, tokens and registry keys are `Handle` (D1336). A file, token or key that crypt32 opens itself is an `Owned` or a `RegKey`, which closes it on every way out.

**The tables.** `HandleTable<O, N, H>` is guest-common's `Table` with handles of the type `H`. `STORES.lock()` gives a guard, and `stores.get(store)` the object, which cannot outlive the guard. The lock is a spin lock, so a guard is held for short work only: never across a call into the program or into another DLL's locks. `HandleTable` is a type of its own beside `Table`, because giving `Table` the third parameter moved code in five DLLs that this change does not touch. A DLL moves to it when it is converted.

**The references.** `CertRef` is a counted reference to a context. Dropping it does what `CertFreeCertificateContext` does, and `into_raw` hands it to the program. It replaces the releases that each error path had to remember. Dropping one can call the program's `pfnFree`, so it never drops while the store table is locked, and an export sets the last error after its references are gone. What crypt32 does with a context of the program's (`store`, `certificate`, `property`, `properties`, `duplicate`) are methods of `GuestPtr<CertContext>`, in `context.rs`.

**The program's functions.** `pfnFree`, `pfnGetSignerCertificate` and `pfnAlloc` have their documented signatures.

**One change on x86.** A chain engine was widened with its sign, and the table holds the address without it. An engine above 2 GB, which only a large-address-aware program can get, was therefore not found. It is an address now, and is found.

**What stays a number.** The host crates `certs` and `dpapi` keep `u64` addresses and handles, as `crates/winmm` does (D1338): they run on the host too, and `Bcrypt` converts at that border. So do the parameters that no function reads and the callbacks' contexts.

**Checks.** The twelve cases that use crypt32 pass. A throwaway program called every export in both widths with valid and wrong arguments, the three callbacks, full tables and 94 calls with a pointer that cannot be read. It printed the same lines with the old and the new DLL (4,281 on x64, 4,290 on x86), but for the first address touched in an unreadable structure, in two calls on x64 and three on x86. Thirteen mistakes that the types are for, such as a store freed as a context or a reference given out twice, do not compile. The code of every other DLL is the same byte for byte.
