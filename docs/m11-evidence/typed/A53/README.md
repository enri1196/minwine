# Native run A53 of the typing work

Run 52778085951 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1432: `m11_ntdll_notify2_probe` asks what A52 left open about a synchronous `NtNotifyChangeKey`. Two changes come 500
and 1000 ms after a call starts. `m11_ntdll_calls` is the test as it was at that commit: all 144 checks pass in both widths.

- **The event is not looked at.** It is neither set nor reset, and a bad handle is no error. (The part then stops at a key's
  handle in its place: no change comes, so the call waits.)
- **The first filter and the first `WatchTree` of a key handle stay** for all its later calls, whether the first one was left
  or not. minwine's NT layer takes those of each call; only a call after one that was left follows Windows.
- **`NtNotifyChangeMultipleKeys`** without a second key and `NtNotifyChangeKey` go on with each other's requests. With a second
  key a call after one that was left waits for a new change. In 32 bits the second key is not found: the name leads to the
  64-bit view, the key was made in the 32-bit one.
- **An alert comes before an APC**, and both before a change.
