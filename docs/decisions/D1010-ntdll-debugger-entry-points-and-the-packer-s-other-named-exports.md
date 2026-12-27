# D1010. ntdll's debugger entry points and the PS PC SDK packer's other named exports

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** D1029, D1326, D1400
- **Superseded by:** —

ntdll exports `DbgBreakPoint` and `DbgUserBreakPoint` as `int3; ret`, `DbgUiRemoteBreakin` (break when `PEB.BeingDebugged`, then `RtlExitUserThread(0)`), `DbgUiIssueRemoteBreakin` (a thread in the process at `DbgUiRemoteBreakin`, one page committed, its handle closed), `RtlpQueryProcessDebugInformationRemote` (ends its thread with `STATUS_NOT_IMPLEMENTED`: minwine has no `RtlQueryProcessDebugInformation`), `NtCreateThread` (a context that starts at `RtlUserThreadStart`, RCX the routine and RDX its parameter, made as `RtlCreateUserThread` makes a thread; `InitialTeb`'s stack and the access mask unused; another start `STATUS_NOT_SUPPORTED`), `NtCreateSectionEx` (`NtCreateSection` without extended parameters, `STATUS_NOT_SUPPORTED` with any), `NtCreateWorkerFactory` (`STATUS_NOT_IMPLEMENTED`), `LdrEnumerateLoadedModules` and `RtlRandomEx`, with `ZwCreateThread`, `ZwCreateSectionEx` and `ZwCreateWorkerFactory` aliases.

**Context (observed under minwine, not on Windows).** God of War Ragnarök's PS PC SDK `runtime.dll` packer resolves ntdll exports by name hash (`docs/m11-evidence/pspc-appmgr/nullcall-trace.txt`), then patches some and reads the first bytes of others. A temporary diagnostic log of `NtProtectVirtualMemory`'s arguments in AppMgr's runtime processes (reverted) showed its one-byte `PAGE_EXECUTE_READWRITE` patches, in order, on `DbgBreakPoint`, `DbgUserBreakPoint`, `DbgUiIssueRemoteBreakin`, `DbgUiRemoteBreakin` and `RtlpQueryProcessDebugInformationRemote`; with a name missing it patched address 0, got `STATUS_INVALID_PARAMETER`, and called its fatal reporter (0xE0670101). A temporary log in `KiUserExceptionDispatcher` (reverted) then showed the reporter's check 0x6D: it reads the first byte of `NtCreateThread`, and an `int3` there (a placeholder) or a byte that is not a Rust prologue fails it. Exporting the remaining names of the trace's hash list as real functions moves the packer past both checks.

**Rules.** Every rule above is the function's documented or phnt-described behaviour; the parts marked inferred in the code (the statuses for a NULL `ThreadContext`/`InitialTeb`, a set reserved flag, a NULL callback, and `RtlRandomEx`'s sequence: the multiplicative generator modulo 2^31 − 1 with multiplier 16807, below `MAXLONG`) were not observed on Windows. `KiUserApcDispatcher`, `KiUserCallbackDispatcher` and `LdrInitializeThunk` stay unexported: minwine delivers APCs, user callbacks and thread start through its own entry points, and an export the system never calls would be a fake.

**Tests.** `tests/guest-progs/m11_dbg_exports.c`, conformance case `m11_dbg_exports` (self-checking, `oracle = no`).

**Ruled out.** Special-casing the packer, or answering its patch of address 0 with success.

**What it leaves open.** Raw `syscall` instructions run the `Zw*` export's own code (D953), so once the packer has patched an export's first bytes, its own raw `NtProtectVirtualMemory` reaches its hook, which refuses a range inside `runtime.dll` with `STATUS_SECTION_PROTECTION`. On Windows a raw `syscall` enters the kernel and bypasses user-mode patches. Fixing that changes how ntdll's exports are laid out and is proposed, not recorded, in the task's report.
