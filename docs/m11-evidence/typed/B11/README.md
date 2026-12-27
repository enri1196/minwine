# Native run B11 of the typing work

Run 52157633207 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit bfa4e699b of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

The self-checking tests of ws2_32 in both widths. `m9_winsock`, `m11_wow64_winsock` and `m11_socket_unload` pass.
`m11_socket_edges` passes 27 of 29 parts; the other two had a mistake of their own: O-gone took the other end of the
closed connection for a socket that is only writable, and S-arguments gave `WSARecvDisconnect` read-only memory.
`m11_b_p17_winsock_learn` and `m11_b_p17_lookup_learn` hold answers that D1325 inferred: the first ends at an
`accept` that waits because `WSAAccept` with an address and no length had taken the connection, the second comes to its
end with 24 answers other than the inferred ones (32 bits: 21, some of them hidden behind an exception).
