# D541. Native run r3: timed-out sends are withdrawn, SMTO_ABORTIFHUNG waits out its timeout

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M10
- **Amended by:** D548
- **Superseded by:** —

**Decision.** Native run r3 (46121042150) of `m9_launcher_probe` added a
hung-receiver family (`docs/m9-evidence/launcher-probe-r3-windows`). In it,
a child sends with `SendMessageTimeout` to a launcher window whose thread
reads no messages for 7 s. Taking what it shows:

- **A send whose sender times out is withdrawn.** If the receiving
  procedure has not started, it never runs, across processes as within one
  (`hung-late-mask 0xc2`: only the sends that were answered reached the
  procedure). minwine did run them later (`0xfe`) and now withdraws them:
  - if the receiver has not taken the record yet, the sender frees it;
  - if it has, the record is marked *withdrawn* and the receiver's inbox
    event is set. The inbox thread withdraws the local send it made unless
    that send's procedure has started, and frees the record.
  - A reply that still comes back finds no outgoing envelope and is
    dropped (D540).
- **`SMTO_ABORTIFHUNG` waits out its timeout.** This holds even when the
  receiver's thread is hung by `IsHungAppWindow` (1 after 5.6 s without
  reading): the send returned 0 with `ERROR_TIMEOUT` after its full
  1,000 ms (`hung-child-hung-abortifhung`). minwine's model already does
  this: the flag only adds a timeout, and no hung test cuts it short. The
  limit D540 listed for it is closed.
- **A broadcast post's last error 5 is not imitated.** `PostMessage` and
  `SendNotifyMessage` to `HWND_BROADCAST` return TRUE and set the last
  error to 5 (`ERROR_ACCESS_DENIED`). This happens from the launcher and
  from the child, and also over a preset last error. The value comes from
  windows of the runner's session that refuse the message (UIPI), not from
  the program. minwine's prefix has no such windows. Its broadcast leaves
  the last error as it was, and the difference stays recorded until a
  target reads it.
- **`IsHungAppWindow` is missing.** minwine exports no such function.
  Windows calls a thread hung after 5 s without reading its queue, and not
  hung again once it reads. A task adds it when a target imports it; the
  shared region would need each window thread's last read time.

`SMTO_NOTIMEOUTIFNOTHUNG` with a hung receiver was not decided by this
run: the stall ended before its 300 ms timeout would have.

It amends **D540**'s limits.
