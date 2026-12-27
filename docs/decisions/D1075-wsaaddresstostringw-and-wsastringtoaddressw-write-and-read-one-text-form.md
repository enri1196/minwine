# D1075. WSAAddressToStringW and WSAStringToAddressW write and read one text form (amends D749)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1441
- **Superseded by:** —

**Decision.** ws2_32.dll exports `WSAAddressToStringW` at ordinal 43 and
`WSAStringToAddressW` at 122, for IPv4 and IPv6. The text is `a.b.c.d` or
`a.b.c.d:port`, and `v6%scope` or `[v6%scope]:port`; a port or scope of 0 is
left out. Both work in the program, in `crates/winsock` (`text.rs`), and ask
the host nothing. The A forms stay absent: no target needs them.

**Context.** Hogwarts Legacy's Epic Online Services SDK imports both, beside
the `getprotobyname` that ended the game (D1074). No run has reached a call
to either. The user asked for them on 2026-12-22, before the next launch.

**What is known, and from where.**
- Observed: the ordinals
  (`docs/m9-evidence/task46-winsock/exports-26100.9818.txt`).
- Learn: `WSANOTINITIALISED` before `WSAStartup`; a buffer too small is
  `WSAEFAULT` with the length needed written back; text that is no address
  and a family no provider has are `WSAEINVAL`; the length of the text counts
  its NUL.
- Inferred, printed as `observe` lines by `m11_winsock_address_text`:
  - the bracketed and scoped forms, which Learn gives for
    `RtlIpv6AddressToStringEx` and not for these two;
  - the address text is `inet_pton`'s strict one, so `1.2.3` and `1` are
    refused;
  - a port is decimal, `0x` hex or leading-`0` octal, up to 65535;
  - a scope is a decimal number, never an interface's name;
  - a `sockaddr` shorter than its family's, a NULL string and a NULL length
    are `WSAEFAULT`.

**Consequences.** `lpProtocolInfo` is not looked at: every provider minwine
has would give the same text.

**Rules out.** Accepting the BSD short forms of `inet_addr` here without a
native run that shows Windows does.
