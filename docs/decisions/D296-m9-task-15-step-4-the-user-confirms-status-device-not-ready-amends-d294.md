# D296. M9 Task 15 step 4: the user confirms STATUS_DEVICE_NOT_READY (amends D294)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** An open of a regular file or directory through the drives of a
prefix whose share catalog cannot be made, sized or mapped, or holds a
catalog of another layout, fails with `STATUS_DEVICE_NOT_READY`
(`0xC00000A3`, Win32 `ERROR_NOT_READY` 21). The user confirmed this on
2026-11-14 (relayed to the implementing session by the coordinating
session). It settles the one point D294 left for the user to confirm: D294's
"The status of point 4" chose this status and called it minwine's choice
"for the user to confirm".

Nothing in the code changes: `NtStatus::DEVICE_NOT_READY`, its Win32 mapping
in `crates/rtl/src/error.rs` and the open path that returns it were added in
commit 8fc55ce, as D294 and D295 describe; `nt_layer::tests::m9_share::
an_unusable_catalog_fails_every_open_of_the_drives` checks it.

## What this changes

D294 (amended by header): its point 4 status is confirmed, no longer
pending. The rest of D294 is unchanged.

Rests on D294, D293, D295.
