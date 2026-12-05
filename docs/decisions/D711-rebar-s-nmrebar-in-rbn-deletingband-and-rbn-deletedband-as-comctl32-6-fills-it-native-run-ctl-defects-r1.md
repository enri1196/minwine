# D711. The rebar's NMREBAR in RBN_DELETINGBAND and RBN_DELETEDBAND, as comctl32 6 fills it (native run ctl-defects r1)

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Amends D440 (RB_DELETEBAND). RB_DELETEBAND fills
`NMREBAR` as comctl32 6.16 does on Windows. minwine has one rebar
implementation for both of its comctl32 versions, so this applies to both.

- **RBN_DELETINGBAND:** `dwMask` is `RBNM_ID | RBNM_STYLE | RBNM_LPARAM`
  (0x7). `uBand` is the band's index, and `fStyle`, `wID` and `lParam`
  are the band's.
- **RBN_DELETEDBAND:** `dwMask` is `RBNM_ID` (0x1) and `uBand` is 0. `wID`
  is the deleted band's id, and `fStyle` and `lParam` are 0.

Before this, minwine put `RBBIM_STYLE | RBBIM_ID | RBBIM_LPARAM` (0x501, the
REBARBANDINFO bits) in RBN_DELETINGBAND's mask. Its RBN_DELETEDBAND had a
zero mask and id, and `uBand` was the index.

**Evidence.** Probe run r1 of `m9_ctl_defects_probe`
(`docs/m9-evidence/ctl-defects-r1-windows/`): run 47535653112 of
`m9-inherit-windows`, built from 13e8d5cb, on Windows Server 2025
Datacenter 10.0.26100.33828. The probe inserts two bands: id 7, and id
0x1234 with style 0x84 and lParam 0x5678ABCD. It then sends
RB_DELETEBAND(1) and copies each notification's `NMREBAR`. On comctl32
6.16:

```
cc6.rebar.deleting.dwmask=0x7
cc6.rebar.deleting.uband=1
cc6.rebar.deleting.fstyle=0x84
cc6.rebar.deleting.wid=0x1234
cc6.rebar.deleting.lparam=0x5678abcd
cc6.rebar.deleted.dwmask=0x1
cc6.rebar.deleted.uband=0
cc6.rebar.deleted.fstyle=0x0
cc6.rebar.deleted.wid=0x1234
cc6.rebar.deleted.lparam=0x0
```

RBN_DELETINGBAND came first (order 1), then RBN_DELETEDBAND (order 2),
both from the rebar.

- **RBN_DELETEDBAND's `uBand` is 0 although the band deleted was index 1.**
  minwine writes 0 as observed. The run does not show why, or what
  another index would give. Writing 0 for every index is minwine's choice.
- **comctl32 5.82 shows nothing here.** In the same run, Windows' version
  5 inserted no band for this probe (`cc5.rebar.bands=0`), so it sent no
  notification. minwine runs the probe on 5.82, because an in-process
  activation context does not redirect `LoadLibrary` (D372). Its single
  rebar now answers both versions with what 6.16 shows.

**What changes.** comctl32 `rebar.rs` `delete` names the `RBNM_*` bits.
For RBN_DELETEDBAND, it reads the id of the band it removes, after
RBN_DELETINGBAND and the child's hiding. The parent may have changed the
bands by then; the run's parent did not, so the id read at that point is
minwine's choice. `cc_rebar` (`tests/guest-progs/cc_controls.c`) checks
both masks, both `uBand` values and RBN_DELETEDBAND's id.

Under minwine the probe's `cc6.rebar` lines now match the run's. The
`cc5.rebar` lines still differ, since Windows' 5.82 inserted no band.
