# Native run B13 of the typing work

Run 52160850274 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit c38856c27 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

All of ws2_32's own tests at the end of D1441, in both widths. `m11_socket_edges` passes its 29 parts, `m11_socket_unload`
its 7 checks, `m9_winsock` passes. Of the two older ones, `m11_b_p17_winsock_learn` has one answer other than the test
asked for: `list-negative`, `WSAConnectByList` takes a negative limit. `m11_b_p17_lookup_learn` has one too: `limited`,
`GetAddrInfoExW` with a limit and no overlapped structure.

In 32 bits `m11_b_p17_lookup_learn` did not end: `WSAGetServiceClassNameByClassIdW` raises a C++ exception there, and the
test's guard inside another guard ran the same lines again at the next one. That is the test's mistake, not Windows'
answer; it makes the long file. Run B14 asks again.
