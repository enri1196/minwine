# Native run B16 of the typing work

Run 52164774476 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 02643280c of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

The tests of ws2_32 again, with five new parts of `m11_socket_edges` that say what runs B14 and B15 showed. In both
widths 32 of its 34 parts hold; `m11_socket_unload`, `m9_winsock` and the four learn tests hold whole.

Two parts asked for something that Windows does not do, and were corrected:

- `S-poll`: only a number below 0, as `INVALID_SOCKET` is, passes `WSAPoll` with events that there are not. A closed
  socket's number does not: its events are judged as a socket's are, and the call is `WSAEINVAL`.
- `S-mark`: with `SO_OOBINLINE` the data before an urgent byte and the byte itself come together. The mark does not part
  them, and `SIOCATMARK` does not say FALSE before it.

What was inferred and holds: a send after the program's own `shutdown` is `WSAESHUTDOWN`; an overlapped `WSARecv` of a
datagram socket without an address is refused and does not wait; a `shutdown` before the connection leaves the later
connection whole; `SIOCATMARK` is TRUE with only ordinary data there, FALSE while an urgent byte waits, and TRUE once it is
read.

`m11_socket_random` has another seed than in B15.
