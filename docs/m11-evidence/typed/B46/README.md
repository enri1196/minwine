# Native run B46 of the typing work

Run 53001730640 of `m11-three-games-windows.yml`, 2026-12-31, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit. The files are as the run made them, `SHA256SUMS` included. It is for
D1453: what `CancelIo` and `CancelIoEx` do with overlapped calls on a socket.

`m11_cancel_sockets` and its 32-bit twin are the test itself as of that commit. Every socket is on the loopback
address. Both widths print the same.

- These parts hold on Windows: `C-pipe`, `C-all`, `C-routine`, `C-none`, `C-wrong` and `C-datagram`. A cancelled call
  ends with error 995, status 0xC0000120 and 0 bytes. Its completion routine is told so once, in an alertable wait,
  and its event is not set.
- `C-one` and `C-thread` fail there. The cancel of one waiting receive of a stream also ended the socket's other
  waiting receives, those of another thread too, with the same 995 and 0 bytes. The data that was sent after it stayed
  in the stream, and a receive made later waited and got it.
- `C-send` fails there. A send of 64 MiB was complete at once, so there was nothing to cancel in it. A second send
  waited and was cancelled with 995. The test's next plain send then blocked, and its watchdog ended the program with
  98.
- So Windows was not asked what comes after it in the test: a cancel after `shutdown` and after `closesocket`, a socket
  number that is used again, a cancel at the moment the data comes, a completion port, a second handle of the socket,
  and blocking calls.

The test has changed since. The parts that did not hold or were not reached are own parts (`C-behind`, `C-send` and
those after it), and a send has a time limit there.
