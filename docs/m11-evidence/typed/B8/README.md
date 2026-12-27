# Native run B8 of the typing work

Run 52152413497 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit e9c9ac1b5 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only. The one name in `m9_winsock`'s output is that of the throwaway runner.

What was asked:

- `m11_socket_probe` in both widths, whose last part (`last: ...`) is new: `WSAPoll` with entries that are no
  sockets, `MSG_PARTIAL` of datagrams, `WSAEventSelect` without an event, short address lengths with nothing to
  receive, and options that there are not. Both widths answer the same.
- Three older tests that had never run on Windows. `m9_winsock` finishes with 16 checks that expect something else
  than Windows gives. `m11_b_p17_winsock_learn` waits until the time limit after "invalid: ok": it expects a
  connection whose condition function returned no valid verdict to stay for the next `WSAAccept`, which it does not.
  `m11_async_sockets` raises an access violation at its last checks, which give `WSAAsyncGet*` calls a buffer that is
  none; everything before them passes.
