# Native run B9 of the typing work

Run 52154368456 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 9ee7796bb of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

`m11_socket_probe` in both widths with two new parts, `asks` and `refused`: the triples and groups `socket` and
`WSASocket` take, `select` with a negative time limit, what a waiting call gives when its socket is closed,
`getaddrinfo`'s entries for each type, protocol, service and flag, `getnameinfo` and `inet_ntop` with small buffers,
a condition function that returns no verdict, I/O controls that there are not or that are overlapped, a refused
connection as `WSAPoll` and `SO_ERROR` see it, `FD_READ` for data that comes before the first is received, and
connection data. Both widths answer the same, except that the 32-bit `WSASocket` refuses the groups 3 and 4, which
the 64-bit one takes.
