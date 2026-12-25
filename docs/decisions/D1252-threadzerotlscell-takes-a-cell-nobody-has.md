# D1252. ThreadZeroTlsCell takes a cell nobody has (amends D1216)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`NtSetInformationThread(ThreadZeroTlsCell)` answers `STATUS_SUCCESS` for a cell
from 64 + 1024 on, and does nothing. D1216 had inferred
`STATUS_INVALID_PARAMETER`. The handle is checked first: another thread's is
`STATUS_INVALID_PARAMETER` whatever the cell is (that order is inferred).

Native run 51756426351 (Windows Server 2025, `docs/m11-evidence/wow64-games/run-51756426351/`) gave 0 for the cells 64 + 1024
and 0xFFFFFFFF, in both widths (`m11_tls_free` and `m11_wow64_tls_free`, the
lines "a cell past the last (rule)" and "no cell at all (rule)"). The other rules
of D1216's table that the programs ask about passed there and are observed now.

`TlsFree` itself never asks for such a cell.
