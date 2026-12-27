# Native run B7 of the typing work

Run 52152031260 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit b58c5b08c of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

The self-checking tests of ws2_32's repairs in both widths. `m11_socket_unload` passes. 21 of 24 parts of
`m11_socket_edges` pass, and the three others expected something wrong of Windows, the same in both widths: what
`WSAPoll` answers for a closed socket, the error of an unknown `SOL_SOCKET` option of a stream socket (`WSAENOPROTOOPT`,
of a datagram socket `WSAEINVAL`), and `MSG_PARTIAL` of a `send` on a connected datagram socket, which is taken. Run
B8 asks for the rest of these.
