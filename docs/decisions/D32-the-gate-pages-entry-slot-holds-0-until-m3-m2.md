# D32. The gate page's entry slot holds 0 until M3 (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** D1642
- **Superseded by:** —

The gate page at `0x7FFD0000` is mapped read-only in M2. The gate trampoline is M3 work (plan §4.2), so its first 8 bytes are 0, and a guest that calls through it faults with `0xC0000005`. That fails closed. M3 writes `sys::gate_entry` there. The 256 KiB host gate stack is still allocated with the thread, as plan M2 asks (`runtime::Thread`).
