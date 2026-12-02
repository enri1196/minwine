# D669. M9 Task 41 slice 5: delay-load resolution, and a guest call through NULL (amends D85)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Slice 5 builds D667 item 4 from native run r1 of
`m9_delayload_probe`. To match r1 it also changes the fault path, and that
change amends D85 item 4.

**1. The resolver.**
- **Where it lives.** The logic is in `crates/rtl/src/delayload.rs` and is
  tested on the host. ntdll's `LdrResolveDelayLoadedAPI` and
  `LdrResolveDelayLoadsFromDll` run it over `LdrLoadDll`, `LdrAddRefDll`
  (pin) and `LdrGetProcedureAddress`.
- **Exports, as D667 item 1 places them.** kernelbase's
  `ResolveDelayLoadedAPI` and `ResolveDelayLoadsFromDll` call ntdll's. Each
  of kernel32's is a forwarder to `NTDLL.Ldr*`, with r1's exact text.
- **Finding the import.** The descriptor must be RVA-based. The thunk's
  index in the IAT selects the import-name-table entry: an ordinal when the
  top bit is set, otherwise a hint and name.
- **Loading the DLL.** A module-handle slot that is not zero is used as it
  is. Otherwise the DLL is loaded, pinned, and stored in the slot with a
  compare-exchange.
- **The IAT write.** If the slot's page is not writable, it is made
  read-write for the write and then restored. r1's slots are in `.data`, so
  r1 did not exercise this path. A minwine run did, and a native
  observation of it is still missing.
- **Failures.**
  - **The DLL hook.** It gets reason 4 and a 72-byte `DELAYLOAD_INFO`: the
    same descriptor and thunk, a null base when the DLL did not load, and
    the last error 126, 127 or 182.
  - **The system hook.** It is called when the DLL hook is absent or
    returns 0.
  - **The IAT slot.** It takes the hook's value only for a missing ordinal
    of a loaded DLL.
  - **No hook.** With neither hook the result is NULL and no exception is
    raised.
  - The thread's last error is never changed, and `Flags` is not read.
- **`ResolveDelayLoadsFromDll`.**
  - Any nonzero flag gives `STATUS_INVALID_PARAMETER` before anything else.
  - The DLL name is compared without regard to ASCII case.
  - Every import is bound, and the first failure gives
    `STATUS_DELAY_LOAD_FAILED` (0xC0000412, from [MS-ERREF]). For an absent
    DLL nothing is bound.
- **Choices r1 did not observe** (documented in `rtl::delayload`):
  - a descriptor that is not RVA-based resolves nothing and returns 0;
  - a DLL name no descriptor carries gives `STATUS_DLL_NOT_FOUND`;
  - a failing import of a DLL that did load gives `STATUS_DELAY_LOAD_FAILED`.
- **The `partial` limit.** The DLL is found by `LdrLoadDll`'s default
  search, which does not see the directories that kernelbase's
  `SetDefaultDllDirectories` and `AddDllDirectory` keep. The four
  resolver rows are therefore `partial`.

**2. A guest call through NULL (amends D85 item 4).** r1's thunk cases
call through an unresolved slot that holds NULL. 26100 raises
`STATUS_ACCESS_VIOLATION` (`exc:0xc0000005`), which the caller's `__except`
catches. minwine used to treat that fault as fatal "in host code", because
RIP (0) is outside the guest range.
- **The new rule.** A SIGSEGV is also the guest's when it is an
  instruction fetch (RIP equals the fault address) below `GUEST_START`.
  This applies only after D85's other checks: the thread is armed, and
  `IN_HOST` is not set.
- **Why it cannot hide a runtime fault.** Host code never runs below the
  guest range, and a host fault is still caught by `IN_HOST`, which is
  checked first.
- **Unwinding.** ntdll's unwinder and `rtl::except` treat a PC below
  `GUEST_START` as a leaf. The return address is taken from RSP, as Windows
  unwinds a call into a non-executable address. Only PCs at or above
  `GUEST_END` count as host code.
- **Tests.** `a_fetch_below_the_guest_range_is_the_guests` (sys) and
  `a_call_through_null_unwinds_as_a_leaf_to_its_caller` (rtl). D85 item 4
  now reads: a fault in host code (`IN_HOST`, or RIP outside the guest
  range other than such a fetch) is fatal.

**3. The case.** `m9_delayload` compares r1's lines in order and ships
`m9_delay_present.dll` next to the program.
- **Lines left out.** It skips `delay-api-DelayLoadFailureHook` and
  `delay-api-LdrQueryOptionalDelayLoadedAPI`. They are POST rows minwine
  does not export.
- **Protections.** It reads a protection of 0x8 as 0x4. 26100 reports a
  written copy-on-write image page as `PAGE_READWRITE`, and minwine keeps
  `PAGE_WRITECOPY`, a recorded difference (D98, D170). The values before
  and after are still compared.
- **`m9_uilang`.** It now compares the six delay-load export lines, 1,102
  lines in all.
