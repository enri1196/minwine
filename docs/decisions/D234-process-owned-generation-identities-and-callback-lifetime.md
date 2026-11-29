# D234. Process-owned generation identities and callback lifetime

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** —
- **Amended by:** D538
- **Superseded by:** —

Recorded 2026-11-08 before implementation. A process-owned nt-layer Windows
state allocates HWNDs from generation-stamped slots, in a namespace distinct
from NT handles. Classes use 16-bit atoms with slot/generation fields; exhausted
generations retire rather than wrap. Names plus hInstance identify classes;
live/creating windows prevent unregister. Windows bind the current Windows
thread/process; mutating owner operations reject foreign threads. Class WndProc
addresses are validated/pinned through D232. Invocation uses the registered
current-thread callback adapter and D230 full-width RAX. No state/loader/service
lock spans callbacks or native round trips. CREATESTRUCTW is caller-owned guest
storage live for the synchronous create; all reads use GuestMemory.
