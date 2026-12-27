# Native run B15 of the typing work

Run 52162545230 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit c585e5884 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

`m11_socket_random` with its own seed, 17,271 lines: random calls to `socket`, to the calls about text and names, and on
a pool of sockets that starts afresh every 60 steps. It observes and judges nothing. The computer's own name is printed
as `OWN`. In three steps `GetAddrInfoExW` itself ended with an access violation, which the steps' guard caught: no node, a
service, and a name space that there is not.

The same program with the same seed under minwine gives lines to lay beside these.
