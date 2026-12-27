# D1074. The Winsock protocol and service lookups, over compiled-in tables (amends D749, D801, D806)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1441
- **Superseded by:** —

**Decision.** ws2_32.dll exports `getprotobyname` 53, `getprotobynumber` 54,
`getservbyname` 55 and `getservbyport` 56. wsock32.dll forwards the same
four ordinals to them. They answer from two tables compiled into
`crates/winsock` (`database.rs`), not from files in the prefix and not from
the host's `/etc/protocols` and `/etc/services`.

**Context.** Hogwarts Legacy ended at start on 2026-12-22 with
`ws2_32.dll!#53 is not implemented`. Its Epic Online Services SDK
(`EOSSDK-Win64-Shipping.dll`) imports `getprotobyname` by ordinal, the only
file of the game's own process whose import table names it, so it is taken
to be the caller. D749 left 53, 55 and 56 out as an open question for the user. The user
asked for the four functions on 2026-12-22.

**What is known, and from where.**
- Observed: ws2_32's ordinals
  (`docs/m9-evidence/task46-winsock/exports-26100.9818.txt`) and wsock32's
  forwards (`docs/m11-evidence/steam-layer/run-48747319914/`).
- Learn: `WSANOTINITIALISED` before `WSAStartup`; `WSAEFAULT` for a bad name
  pointer; a NULL protocol matches any; ports in network order, protocol
  numbers in host order; one structure of each kind per thread, reused by
  the next call.
- Inferred, printed as `observe` lines by `m11_winsock_database`:
  - an entry that is not found is `WSANO_DATA` (Learn also lists
    `WSAHOST_NOT_FOUND`);
  - names, aliases and protocols compare without ASCII case;
  - `getservbyport` looks at the low 16 bits of the port only;
  - a number as a name ("80") finds nothing;
  - which entries and aliases a Windows installation lists, and their order.

**The tables.** 19 protocols and the long-standing Internet and Microsoft
services. The service entries were checked against IANA's port list; four
differ from it in name on purpose (`cmd`, `radacct`, `nfsd`, `ipsec-msft`).
The tables are shorter than Windows' files. `m11_winsock_database` prints the
entries of Windows' own two files, so one native run settles the tables.

**Consequences.**
- A program that edits `drivers\etc\services` does not change the answers.
  minwine's prefix has neither file.
- `getaddrinfo` still resolves service names through the host's glibc
  (D749), so a name outside the table can resolve there and not here.
- The `WSAAsyncGet*By*` lookups stay absent.

**Rules out.** Answering from the host's databases: programs would see a
Linux distribution's names and aliases.
