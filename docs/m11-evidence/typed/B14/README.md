# Native run B14 of the typing work

Run 52161775695 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 5395f818c of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
Loopback only.

`m11_socket_probe` has a new part, `limits`: limits of time, good and senseless. `GetAddrInfoExW` takes one only with an
overlapped structure, and then neither nothing nor a negative part; the connect calls take any, and one that refuses is
still `WSAECONNREFUSED`. The two learn tests ask for the wrong answer once each, `limited` and `list-negative`, and come
to their end in 32 bits.

`m11_socket_random` makes random calls and prints one line for each answer, to lay beside those of minwine's old and new
DLL. It ended with an access violation in its part about texts: the steps had no guard. Its first 3,000 lines say how
`socket` chooses its error: a type that there is not is `WSAESOCKTNOSUPPORT` whatever the family, then a family without
that type is `WSAEAFNOSUPPORT`, then the protocol is `WSAEPROTONOSUPPORT`. Run B15 has the rest.
