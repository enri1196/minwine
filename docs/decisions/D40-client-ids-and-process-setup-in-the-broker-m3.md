# D40. Client ids and process setup in the broker (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** D426
- **Superseded by:** —

As decided for M3, client ids move to the broker (completing D37). `Broker::new` allocates them from one namespace, multiples of 4 starting at 8, never host pids or tids: the process is 8 and the main thread 12, the TEB values of M2. `NtQueryInformationProcess(ProcessBasicInformation)` reports the same `UniqueProcessId` (checked by `ntdll_io`: "pid matches teb").

**Setup interface.** Before guest code runs, the runtime reads the ids and records the PEB address (for `PebBaseAddress`) through `InProcessGateway::setup`. No `RawCall` reaches it. In phase 2 the same data travels over the setup channel.

**Handles in `RTL_USER_PROCESS_PARAMETERS`**, as decided:

- The std handles 4, 8 and 12 are the broker's, created first.
- The current-directory handle, NULL in M2, is a real broker handle for `C:\work`. The runtime opens it with an ordinary `NtOpenFile` (`FILE_TRAVERSE | SYNCHRONIZE`, directory, synchronous), as `RtlSetCurrentDirectory_U` does. It is handle 16.
