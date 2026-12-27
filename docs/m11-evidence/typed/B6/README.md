# Native run B6 of the typing work

Run 52149545756 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 57e02e329 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

`m11_socket_probe` only, in both widths, with six new parts: which status each kind of pending call ends with when
its socket is closed, by whom and how; what the peer of a closed socket sees; datagrams that are cut short or that
nobody receives; the socket options that B5 left open; a socket whose messages are followed by `WSAEventSelect`; and
overlapped lookups of a number and of `localhost`. D1441 says what follows.
