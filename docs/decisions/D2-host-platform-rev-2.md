# D2. Host platform (rev. 2)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D89, D216
- **Superseded by:** —

Linux x86-64, kernel 5.11 or newer: `openat2`, `MAP_FIXED_NOREPLACE` and Syscall User Dispatch are all required. Yama `ptrace_scope` must be 0 or 1 for the split gateway.

*Superseded for the host minimum from M9 by D216 (2026-11-07). This text is kept as history.*
