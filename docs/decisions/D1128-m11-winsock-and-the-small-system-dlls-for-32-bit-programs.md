# D1128. M11 WoW64: Winsock and the small system DLLs for 32-bit programs

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The 32-bit set grows from 31 to 43 DLLs: ws2_32, wsock32, iphlpapi, psapi, powrprof, userenv, wtsapi32, secur32, ncrypt, imagehlp, cfgmgr32 and cryptsp, ported by D1116's rules. Almost every program that uses the network, and many that do not, import one of them. Decided while continuing the WoW64 work the user asked for on 2026-12-23, and flagged for review with it.

## The ports

- **Winsock's structures have both layouts** in `nt-types`: `hostent`, `protoent`, `addrinfo`, `WSAPOLLFD`, `fd_set` and `WSABUF` shrink with their pointers. `WSADATA` and `servent` also have their fields in another order on x86 (the SDK's `#ifdef _WIN64`), so each has a definition of its own for that width.
- **The request to the host is the same.** `MinwineSocket` carries neutral records with 8-byte handles and addresses (D749), so the 32-bit ws2_32 fills in the same ones, and the host has no 32-bit case. A SOCKET is a handle and is sign-extended, so `INVALID_SOCKET` stays all ones.
- **secur32's tables.** x64 lets a callee ignore arguments it does not name; an x86 one pops them. Each slot's function has exactly the argument count of its prototype.
- **iphlpapi.** `ICMP_ECHO_REPLY` is 28 bytes on x86, and `IcmpSendEcho` checks for that room.

What these DLLs lack on x64 they lack here too.

## Coverage

- Cases `m11_wow64_winsock`, `m11_wow64_wsa_overlapped`, `m11_wow64_winsock_database` and `m11_wow64_winsock_address_text`: the 64-bit cases built for x86.
- Case `m11_wow64_small_dlls`: a call or more to each of the other DLLs, every slot of secur32's table included, with ESP compared before and after.
- All are self-checking against the SDK and documentation. No native run was made.

## Rules out

- A 32-bit variant of `MinwineSocket` or its records.
