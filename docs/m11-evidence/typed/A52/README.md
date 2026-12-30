# Native run A52 of the typing work

Run 52775449568 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included. Both widths gave the same lines.

For D1432: `m11_ntdll_notify_probe` asks which change ends a synchronous `NtNotifyChangeKey` after an APC or an alert ended
the one before, and what a call does with an APC routine and beside another call. "At once" is within 150 ms; the change
that a call waits for comes after 500 ms. `m11_ntdll_calls` is the test as it was at that commit: 143 of its 144 checks pass,
`notify.the-next.event` does not, because a synchronous call does not set the event. The test expects that now.

- **A request that an APC or an alert ended is taken back.** The next call waits if there was no change since, and answers at
  once if there was one.
- **An alert or an APC that is there already** comes before a change that is.
- **The filter.** A call with the filter NAME after one with VALUE does not end when a key is added. The part stops there, so
  what a changed `WatchTree` does has no answer in this run.
- **An APC routine** of a synchronous call is not called.
- **Several calls** on one handle wait beside each other, synchronous and asynchronous ones.
- **`NtAllocateUuids`** writes nothing when one of its places is bad.
- **`RtlGetProductInfo`** raises for a bad place in 32 bits too.
