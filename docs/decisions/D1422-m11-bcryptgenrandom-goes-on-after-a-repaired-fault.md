# D1422. M11: BCryptGenRandom goes on after a repaired fault

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** When the random device answers `BCryptGenRandom` with `STATUS_ACCESS_VIOLATION`, the calling thread writes the bytes to the program's buffer itself. The user approved this on 2026-12-27. It amends D571 (nothing of the output is ever kept), D574 item 8 and D576 item 5 (the status is raised with `RtlRaiseStatus`) and D1420, which left this function as it was. D737's `ProcessPrng` does the same since D1420.

**What programs saw.** The device wrote into the program's buffer. Where it could not, the function raised an exception without the address and without saying that a write failed, and the request was over. A program whose handler makes the memory writable, as one does that commits memory at the first touch, got `0xC0000005` as the function's result and no random bytes.

**What it does now.** The bytes come from the device into 1 KiB of the DLL's stack, and from there into the buffer by this thread's writes. A write that faults raises the exception of that write, with its address. Once a handler has made the memory writable, the call goes on and fills the whole buffer. The copy is wiped before the function returns. Without a handler the program ends with `STATUS_ACCESS_VIOLATION`, as before.

**What stays.** A buffer that can be written is filled by the device, as before. Another status of the device is returned. The argument checks and the providers that programs register are the same, and so are bcrypt.dll's other functions, some of which raise the status for a NULL pointer.

**Inferred.** Windows' function raises an access violation, and has written some or all of the writable bytes before it, because its generator runs in user mode (native runs r1 and r2, D574 item 8). minwine's now does so too. That Windows' goes on after a handler has repaired the memory follows from that, but is not observed: `m11_first_dlls_probe.c` observes it, and has not run on Windows yet.

**What it rules out.** The status of a refused buffer is not raised as an exception of its own here. A program that leaves the call by an exception of the write (a `__except` around it) leaves the bytes of one KiB at most on its stack, unwiped, as it does with `ProcessPrng`.

**Checks.** The `gen` part of the cases `m11_first_dlls` and `m11_wow64_first_dlls`: a page that can only be read, a page without access, memory committed at the first touch, a buffer of more than one device request whose second meets the missing page, and two processes without a handler. With the old bcrypt.dll 11 of its 13 checks fail on every run, in both widths; with the new one all pass. The other DLLs of the set are the same byte for byte.
