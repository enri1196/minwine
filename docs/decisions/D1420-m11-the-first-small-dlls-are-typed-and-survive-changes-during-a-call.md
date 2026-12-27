# D1420. M11: the first small DLLs are typed, and survive changes during a call

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1422, D1423
- **Superseded by:** —

**Decision.** bcryptprimitives, ncrypt, faultrep, ntdsapi, secur32 and tbs are converted as wintrust was (D1362): their exports, their imports and their own functions say in their types what a pointer, a handle, a status or an owner is, where they took a `u64`. cryptsp has forwarders only and stays as it is. They are the first group of row A in `docs/plans/typed-guest-dlls.md`. It amends D737 (`ProcessPrng`'s unwritable buffer), D779 (how the tables are filled), D955 (contexts) and D956 (when the strings are read).

**Types.**
- An `HContext` is a `TBS_HCONTEXT` and an `HNcrypt` an `NCRYPT_HANDLE`. A `Device` closes `\Device\TPM` when it is dropped.
- Each DLL answers its own codes: `TbsResult`, `Win32`, or an enum of what it can answer.
- secur32's `FunctionTable<C>` has every function of `sspi.h` with its own signature, for `u16` and `u8`. Its fields are checked against `nt_types::abi::SecurityFunctionTable`. A credentials handle and a context handle are two types.

**What programs see.**
- `ProcessPrng` ended the process when the buffer could not be written and the program's handler made it writable, as one does that commits memory at the first touch. The device wrote into the buffer and reported a status, which cannot be continued. When the device refuses the buffer, the thread now writes the bytes itself. The exception is that of a write, with its address, and the call goes on after it.
- `DsGetSpnA` read each instance name twice, for the size and for the text. A name that another thread changed in between was written past the end of the block. Every character is read once now.
- `DsMakeSpnA` wrote its result while it still read its strings. With the result over the service name it gave a wrong name. It copies the strings first (that Windows allows this is inferred).
- tbs took a context's device out of its table and used it unlocked. A context closed by another thread meanwhile gave `TBS_E_IOERROR`, and the request could reach the object that had got the handle's value. A call has its context in use now, and the device closes after the last one. A call that comes after the close is `TBS_E_INVALID_CONTEXT`.
- `Tbsip_Submit_Command` reads `*pcbResult` before it sends the command. A bad pointer there raised its exception after the TPM had run the command.
- A `TBS_HCONTEXT` is an address, where it was a small number. It is opaque to programs.

**secur32's tables** are in the image, filled in, and no thread waits for another that fills them. They stay writable, because a program can put functions of its own in them. Whether Windows' are writable is for a native run.

**What it rules out.** Nothing takes a device out of tbs's table without a `Call`. No string of the program's is measured and then read again. While a context is in use, tbs does not touch the program's memory itself, because an exception would leave it in use.

**Left as it was.** `BCryptGenRandom` reports the device's status for a buffer that cannot be written, as `ProcessPrng` did. That is another DLL's.

**Checks.** Cases `m11_first_dlls` and `m11_wow64_first_dlls`. With the old DLLs the tbs part fails three of six checks and the ntdsapi part two of four on every run, in both widths, and the `ProcessPrng` part ends the process. With the new ones all pass. A throwaway program called every export and every function of both SSPI tables with good, missing, wrong and too small arguments: 12,000 inputs in each width. Two answers in each differ, `Tbsip_Submit_Command` with a bad command pointer and a bad `pcbResult`, where the second faults first now. The other DLLs of the set are the same byte for byte, ncrypt.dll too. `m11_first_dlls_probe.c` observes on Windows what is inferred here; it has not run there yet.
