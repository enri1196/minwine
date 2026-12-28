# Native run B18 of the typing work

Run 52176390013 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 075be440b of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

Asked: do the tests of ws2_32's review hold on Windows (D1441)?

- `m11_socket_edges`, both widths: 38 of 39 parts. `N-texts` fails: `getaddrinfo`, `GetAddrInfoExA` and
  `WSAConnectByNameA` keep a block of the process heap for each call whose second text is not there, and a later
  call of the part ends its process with an access violation. That part is now a case of its own that is not asked
  of Windows.
- `m11_socket_unload` and `m11_wsa_overlapped`, both widths: they hold.
- `m11_clair_gaps`: the part changed for D1441 (`InetNtopW`) holds. Two others fail, which are not ws2_32's:
  `wer-17th` and `pv-bstr`.
