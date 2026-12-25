# D801. M11: God of War (2018) past its version box, and wsock32 as the Windows Sockets 1.1 DLL over ws2_32

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D806, D1074, D1203
- **Superseded by:** —

**Decision.** With D799's version rule, God of War (2018) gets past its
"You need at least Windows 10." box: its header's OS version is 10.0. The
next stop is its first call into `wsock32.dll`, `WSAStartup`, by ordinal
115. minwine now has a `wsock32.dll` (`guest-dlls/wsock32`, image base
`0x3FF8_3400_0000`, importing ws2_32). Nearly all of its functions
forward to ws2_32's of the same name. `getsockopt` and `setsockopt` are
its own: they map the Windows Sockets 1.1 option numbers.

## What the game imports

GoW.exe imports 30 functions from `WSOCK32.dll`, all by ordinal:

- the socket calls 1 to 23, except 10 (`inet_addr`);
- `gethostbyaddr` (51), `gethostbyname` (52), `gethostname` (57);
- `WSAGetLastError` (111), `WSASetLastError` (112), `WSAStartup` (115),
  `WSACleanup` (116), `__WSAFDIsSet` (151).

## The ordinals

The exports are at the ordinals of the Windows Sockets 1.1
specification. The numbers 10, 11 and 12 are `inet_addr`, `inet_ntoa` and
`ioctlsocket`. ws2_32 numbers the same three 11, 12 and 10 (observed,
`docs/m9-evidence/task46-winsock/exports-26100.9818.txt`), so
wsock32's ordinals are not ws2_32's.

- That Windows' wsock32 has these ordinals is **inferred**, from the 1.1
  specification's numbering. A program built against Microsoft's
  `wsock32.lib` imports by them, so a wrong number would call the wrong
  function.
- The next native run prints Windows' wsock32 export table: names and
  ordinals only (`m11_wsock32_probe`).

Only the functions minwine's ws2_32 has are exported: the 30 the game
imports plus `inet_addr`. A forwarder to a function ws2_32 lacks would
fail the import.

The rest of wsock32 is absent, as D54 has it for any export minwine lacks:

- the `WSAAsync*` lookups and `WSAAsyncSelect`;
- the blocking hooks;
- `getprotoby*` and `getservby*`;
- `TransmitFile`, `AcceptEx` and `GetAcceptExSockaddrs`;
- `WSARecvEx`;
- the name-space and service functions.

## getsockopt and setsockopt

`winsock.h` (Windows Sockets 1.1) and `ws2ipdef.h` number the
`IPPROTO_IP` options differently; both are the Windows SDK's header
constants:

| Option | winsock.h | ws2ipdef.h |
|---|---|---|
| `IP_OPTIONS` | 1 | 1 |
| `IP_MULTICAST_IF` | 2 | 9 |
| `IP_MULTICAST_TTL` | 3 | 10 |
| `IP_MULTICAST_LOOP` | 4 | 11 |
| `IP_ADD_MEMBERSHIP` | 5 | 12 |
| `IP_DROP_MEMBERSHIP` | 6 | 13 |
| `IP_TTL` | 7 | 4 |
| `IP_TOS` | 8 | 3 |
| `IP_DONTFRAGMENT` | 9 | 14 |

A program that imports wsock32 is built with `winsock.h`, so wsock32's
`getsockopt` and `setsockopt` map an `IPPROTO_IP` option's 1.1 number to
ws2_32's and call ws2_32's function.

- Numbers `winsock.h` does not define pass unchanged.
- Other levels pass unchanged; `SOL_SOCKET` and `IPPROTO_TCP` are the
  same in both headers.

That Windows' wsock32 maps them is **inferred** from the two headers, not
observed. Windows' `recv` and `recvfrom` may also be wsock32's own; here
they forward (`limit wsock32-own-functions`).

## How far God of War (2018) gets

Run v2 (200 s, `--steam`, headless sway):

- it creates its window (the app identity line);
- the hot-key restriction line (D798) appears;
- DXVK's Vulkan device starts on RADV;
- then it fails with a stack overflow at GoW.exe `0x1403ECCF8` and exits
  with `0xC00000FD`.

That address is the game's `__chkstk` probe, touching each page down to a
large frame on a thread whose stack is too small for it. Which thread it
is, and whether D799's 0x770 bytes at a new thread's top play a part,
is not known yet.

No frame was captured: the run ended before the first capture second.

During this run the Steam client library that minwine loads in-process
(D787) set its shader-cache environment, as it does in a game Steam
starts. With it, the host Vulkan driver and Steam's Fossilize layer
wrote under `~/.local/share/Steam/steamapps/shadercache/1593500/`. That
is outside what minwine may write. Game runs stop until the user decides
how to keep those writes out (see the report of this slice).

## Tests

`m11_security_gaps` (with D802) loads wsock32 and checks:

- ordinals 10, 11 and 12 are `inet_addr`, `inet_ntoa` and `ioctlsocket`;
- `setsockopt` by ordinal 21 with the 1.1 `IP_TTL` (7) sets the TTL
  that ws2_32's `getsockopt(IP_TTL)` (4) reads back.
