# D946. M11: A HID write needs only the length of the report it names (amends D942)

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`NtWriteFile` on a HID collection is refused with `STATUS_INVALID_BUFFER_SIZE`
only when the buffer is shorter than the output report its first byte names.
A buffer at that report's own length is written, as is one as long as
`OutputReportByteLength` (the longest output report). The bytes past the named
report are not sent. Reads are unchanged: a read buffer shorter than
`InputReportByteLength` still fails at once (D942).

## Context

D942 refused any write shorter than `OutputReportByteLength`, which it inferred
from Microsoft Learn's guidance to size the buffer that way. No native run
observed it.

Clair Obscur: Expedition 33 ships Sony's pad library, statically linked. For a
DualSense over Bluetooth, the library writes output report 0x31 (LEDs, rumble
and trigger state, with a CRC32 seeded with 0xA2) at 78 bytes. Its HIDP_CAPS
say `OutputReportByteLength` is 547, because the Bluetooth descriptor declares
output reports 0x31 to 0x39, the longest 547 bytes. The device sends the same
descriptor to Windows and Linux.

When minwine refused the 78-byte write (`ERROR_INVALID_USER_BUFFER`), the
library treated the pad as failed. It closed the handle without reading and
tried again every half second, so the pad never worked, and each open hid and
returned its XInput twin (D943).

This was found by a gdb run of the game on 2026-12-17, which the user allowed.
The library's slot registration returned 0x8001002b from its output-report
sender, after a `WriteFile` that failed with an error other than
`ERROR_IO_PENDING`. A probe writing 78 bytes to the same collection got error
1784; at 547 bytes it succeeded.

## What is observed and what is inferred

- Observed: the game's Windows build writes 78 bytes to a collection whose
  `OutputReportByteLength` is 547, and treats a failure as a dead pad.
- Inferred: that Windows accepts such a write, since the game is built and
  tested for Windows. The exact Windows rule for a buffer between the named
  report's length and the longest one, and for one shorter than the named
  report, is not observed. No native run has a HID device to write to.

## Consequences

- `hid::fails_at_once` checks only that a collection has output reports
  before a write. `hid::write` refuses a buffer shorter than its named report
  and sends exactly that report.
- Rules out padding or rejecting writes against `OutputReportByteLength`.
