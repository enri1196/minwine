# Native run B47 of the typing work

Run 53014168120 of `m11-three-games-windows.yml`, 2026-12-31, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit. The files are as the run made them, `SHA256SUMS` included. It is for
D1454: the questions about `CancelIo` and `CancelIoEx` on sockets that run B46 did not come to.

`m11_cancel_sockets` and its 32-bit twin are the test itself as of that commit, every socket on the loopback address.
Each own part ran as a process of its own, and none got stuck. Both widths print the same but for the counts of
`C-race`. The parts that held in B46 hold again.

- `C-behind`: the cancel of one waiting receive of a stream ends the others too, those made before it, those made
  after it and those of another thread, with 995 and 0 bytes.
- `C-send`: the cancel of a send that waits behind a big one ends the big one with error 10053 (status 0xC0000241). A
  later send fails with 10053, and the peer gets 10054 without any of the data. `C-shutdown`: the peer gets the same.
- `C-closed`, `C-number` and `C-race` hold. A cancel may succeed and its receive still get the byte.
- `C-ends`: when a thread ends, the receives of other threads on the same stream end with its own, and a big send of
  another thread ends with 0xC0000241. Through a send buffer of 256 KiB, 64 MiB were complete at once, so the other
  question of that part could not be asked.
- `A-port`: a socket can have a completion port, and a cancelled receive comes there with 995.
- `A-duplicate`: `CancelIoEx` through another handle of the socket ends the receive.
- `A-blocking`: `CancelIoEx` without an `OVERLAPPED` ends a `recv` and an `accept` that another thread is blocked in
  with 10004. `CancelIo` answers TRUE and `CancelSynchronousIo` fails with 1168, and the call waits on.

The test has changed since: the parts whose answers minwine now gives as Windows does check them (`C-send`,
`C-shutdown`, `C-duplicate`, `C-blocking`), and `C-partly` is new.
