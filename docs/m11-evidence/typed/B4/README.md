# Native run B4 of the typing work

Run 52147562342 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 44e547eff of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

It asks what D1441 inferred about ws2_32. `m11_socket_probe` only observes. `m11_socket_edges` is the self-checking
test of the repairs, and what it reports as `FAIL` here expected something that Windows does not do: a send of
6 MiB is over at once, what `WSADuplicateSocket` gives can be used again, and an accept whose address cannot be
written loses the connection. It is stopped in both widths, by a call that never comes back. In the 32-bit probe
the part `address` hangs after `WSADuplicateSocket` faults. `m11_socket_unload` passes in both widths.

What follows from it is in D1441.
