# D710. TCN_KEYDOWN's NMTCKEYDOWN flags at offset 26 (native run ctl-defects r1)

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Amends D440 (the tab control's notifications). The tab
control writes TCN_KEYDOWN's `NMTCKEYDOWN` as Windows does: `wVKey` at
offset 24 and `flags`, the key message's lParam's high word, at 26.
minwine wrote `flags` at 28. The structure is typed once, as
`nt_types::abi::NmTcKeyDown` (`#[repr(C, packed)]`, 30 bytes), because
`commctrl.h` declares it under `#include <pshpack1.h>`.

**Evidence.** Probe run r1 of `m9_ctl_defects_probe`
(`docs/m9-evidence/ctl-defects-r1-windows/`): run 47535653112 of
`m9-inherit-windows`, built from 13e8d5cb, on Windows Server 2025
Datacenter 10.0.26100.33828. The probe sends WM_KEYDOWN(VK_RIGHT,
0x014D0001) to a tab control and copies the first 32 bytes of the
notification. comctl32 5.82 and 6.16 both print:

```
sdk.nmtckeydown.flags-offset=26
sdk.nmtckeydown.size=30
cc5.tab.keydown.bytes24-32=27-00-4d-01-00-00-00-00
cc5.tab.keydown.u32-at-26=0x14d
```

- **`wVKey` is 0x27 at 24 and `flags` is 0x14D at 26,** which is
  HIWORD(0x014D0001). Bytes 28 to 32 are zero.
- **Bytes 30 and 31 lie past the 30-byte structure.** The run reads them
  as zero. It does not show whether Windows writes them.

**What changes.** comctl32 `tab.rs` `key` keeps the zeroed 32-byte block
it always passed (D688 rule 3), and writes the two fields through
`NmTcKeyDown`: bytes 24 to 26 and 26 to 30. `ctl::notify` writes NMHDR's
first 20 bytes. Nothing writes bytes 30 and 31, so they stay zero, as the
run reads them (minwine's choice of block size). `tab.rs` leaves
`COMPUTED_ADDRESS_WARNED`, its last D688 rule 13 finding cleared.
`cc_tab` (`tests/guest-progs/cc_controls.c`) checks `wVKey` and `flags` at
their SDK places.

Under minwine the probe's `tab.keydown` lines now match the run's.
