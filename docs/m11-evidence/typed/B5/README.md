# Native run B5 of the typing work

Run 52148756311 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit ca5a3b47a of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

`m11_socket_probe` asks what run B4 left open: each bad pointer on a connection of its own, sends that wait,
`WSADuplicateSocket`'s number, and every socket option on each kind of socket. `m11_socket_edges` runs each part
in a process of its own for the first time. 10 of its 21 parts fail in both widths, the same ones: they expected
something that Windows does not do, or asked in a way that it does not allow (`GetAddrInfoExW` of a number never
waits there, so `N-event` has nothing to check). D1441 says for each what follows.
