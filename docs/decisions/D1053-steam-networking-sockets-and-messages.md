# D1053. M11: ISteamNetworkingSockets 011 to 013, messages and fake UDP ports: a game gets the client's own message, with two functions of the bridge in it (amends D787, D1046, D1051, D1052)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1058, D1180
- **Superseded by:** —

`SteamNetworkingSockets011`, `012` and `013`, `SteamNetworkingMessages002` and
`SteamNetworkingFakeUDPPort001` are bridged: every method reaches the user's client but
the two that take a signaling object. A networking message is not copied and not wrapped.
The game holds the client's own message; only its two function pointers, which the game
calls, are the guest DLL's while it does. This is slice S14 of
`docs/steam-bridge-plan.md`, and it replaces the wrapper table that the plan had in C8.

## The interfaces

| version | slots | forwarded | refused |
|---|---:|---:|---:|
| SteamNetworkingSockets011 | 46 | 44 | 2 |
| SteamNetworkingSockets012 | 47 | 45 | 2 |
| SteamNetworkingSockets013 | 47 | 45 | 2 |
| SteamNetworkingMessages002 | 6 | 6 | 0 |
| SteamNetworkingFakeUDPPort001 | 4 | 4 | 0 |

- **No destructor.** Observed: none of these vtables has one in either client, and the order
  is the same in both. 011's last slot, 45, is `CreateFakeUDPPort`, for which God of War
  2018's DLL has no flat export. The plan had taken it for a destructor.
- **What differs between the versions.** 011 has `GetQuickConnectionStatus` where 012 has
  `GetConnectionRealTimeStatus`, and no lanes. 013's `SendMessages` has a fourth argument, a
  `bool`; without it a message that is not sent is deleted.
- **`AllocateMessage`** of `SteamNetworkingUtils004` (D1052) is bridged with them.
- **P2P, fake IPs, relay tickets, hosted servers and certificates** are forwarded (Q10,
  D1037, D1051). The methods whose effect another person's program sees are marked `social`
  (D1046): the first call of each is logged by its name.

**Refused:** `ConnectP2PCustomSignaling` and `ReceivedP2PCustomSignal`,
`why=sync-guest-call`. The connection keeps the signaling object (observed), and the client's
own thread works on the connection, so it would call guest code there and wait for the
answer. That it calls the object on that thread is inferred. Config value 206 stays out for
the same reason (D1052).

## Messages

A `SteamNetworkingMessage_t` has every member at the same offset on both sides (observed in
both clients' code): 216 bytes on Windows, 212 on Linux, where the client's own members
follow from 216 on. So the game may write all of its struct. Two members cannot stay as they
are, for a game calls them with the Windows convention: `m_pfnFreeData` (0xB0) and
`m_pfnRelease` (0xB8).

- **To the game** (the four receive methods and `AllocateMessage`): both pointers are
  exchanged for functions of the guest DLL. The client's are remembered once for the process,
  not for each message: the client has one release function and two that free data. Up to 8
  are told apart.
- **Release:** the client's pointer for the data goes back into the message, and one new
  bridge operation, `MESSAGE_FUNCTION`, calls the client's release function. It needs no
  interface, connection or pipe, so a game may release on any thread, when the connection is
  closed or the pipe is gone.
- **A second release** of a message finds no function in it and does nothing, logged once.
  When the memory is another message by then, that one is released, as on Windows.
- **Sending:** both pointers go back before the client gets the message.

**A game's own buffer.** A game may set `m_pData` and its own `m_pfnFreeData`. The client
would call that function on its own thread, with the System V convention. So
`SendMessages` copies the data into a host buffer (operation `MESSAGE_BUFFER`), and the
game's function runs in the calling thread, once, before `SendMessages` returns. It gets a
copy of the message, for the message is the client's by then. This differs from Windows: the
function runs earlier, and always on the sending thread. A message the client did not take
and leaves to the caller (013) is as the game made it, and its function has not run.

**Limits.** The client is asked for 64 messages at a time and given 16 at a time, whatever
the game's count is. A larger count is more calls, not an error. Data longer than the client
sends (512 KiB) is not copied: the client refuses it by its length. The client gives a
negative size for `AllocateMessage` to its allocator, so the bridge answers NULL itself.

### Why not a wrapper for each message

The plan had a wrapper on the host heap for each message, and a table from it to the client's.

| | the client's own message | a wrapper |
|---|---|---|
| receiving | four memory accesses in the guest | an allocation, a copy of 212 bytes, a table entry |
| releasing | no lock, no lookup | the table's lock and a lookup |
| lifetime | the client's | freed at the release, or with the pipe, though a game may release later |
| at most | what the client holds | a limit, and messages lost past it |

The wrapper would be needed if an offset differed. None does.

**Cost**, measured on 2026-12-22 with a release build and a pair of connections in one
process, 80,000 messages of 100 bytes: a release takes 78 ns in the client's buffers and 106
to 117 ns over 127.0.0.1. Receiving takes 16 ns for a message when 64 come with a call, 481
ns when one comes alone. An ordinary bridge method takes 390 ns. `MESSAGE_FUNCTION` is
faster because it skips the engine's lock and the check of the host environment (D804):
freeing a message changes neither.

### Also considered

- **Queueing the game's free function for a pump**, as C7's functions are. It needs a table,
  a bound and a pump, and the function would still run later than the client is done with it.
- **Leaving `m_pfnFreeData` NULL for the game.** A game that takes over the data and calls
  the function itself would leak it, or call NULL.
- **Giving the game's function the real message.** The client may have freed it.

## Option arrays

A connect or listen method takes an array of `SteamNetworkingConfigValue_t`, 16 bytes each
and the same on both sides. When a function is among them, the client gets a copy of the
array with host functions in it, by D1052's rules. Otherwise it gets the guest's array. The
guest's is never changed. A function the client may not have means that the method is not
called and answers 0, the invalid handle: a connection without its status function would look
like one that works. More than 1024 options, or an array that cannot be read, is a fault
before the call.

`RunCallbacks` has `pump=net-callbacks` now, so the functions run on its thread before it
returns.

## Objects without a version string (C6)

- `object:<version>` is the return kind of `CreateFakeUDPPort`, and names the interface line
  of the object. No game can ask for that line by its name, so the probe does not either.
- `destroys-this` marks `DestroyFakeUDPPort`. The host forgets the object before it calls the
  client, and the guest DLL's entry is claimed before the host is asked: a second call finds
  no object. Both places are used again.

## Sources

- **Signatures and constants:** Valve's reference (`ISteamNetworkingSockets`,
  `ISteamNetworkingMessages`, `steamnetworkingtypes`).
- **Not on those pages:** `RunCallbacks`, the certificate methods, the custom signals, 013's
  fourth argument and the fake UDP port. Their arguments are what Proton 11.0's
  `lsteamclient` passes (read for behaviour only) and what the client reads.
- **What was read in both clients:** `docs/m11-evidence/steam-layer/README.md`,
  "ISteamNetworkingSockets and messages".

## Checks

- **Host tests:** the messages' rules over a model of the guest's memory, with both of the
  client's functions, a full table, double release, no memory, refused messages with and
  without the fourth argument; every method with its arguments; the option arrays; an
  object's number used again; the two operations' bounds and bad pointers.
- **Live** (`cargo xtask steam-check --bridge`, app 480, 2026-12-22), six new checks. All
  connections are inside the program, over the client's buffers or 127.0.0.1:
  - `sockets.pair`: messages both ways through 012 and 013, of 5 to 100,000 bytes; releases
    on another thread, after the connection is closed and after the pipe is released;
  - `sockets.own-buffers`: `AllocateMessage` and `SendMessages` with both kinds of buffer,
    the game's function called once, a message given back;
  - `sockets.poll-group`: 100 messages in order;
  - `sockets.status`: the connection's info, status, lanes and text, with guard bytes;
  - `sockets.options`: a listen socket and a connection on 127.0.0.1 with a status function
    each, accepted from inside the function;
  - `sockets.callback`: callback 1221 in 712 bytes, from the client's 704.
- **Nothing left the computer.** The relay network's and the authentication's status are the
  same before and after ("never tried"). During a run the process had UDP sockets on
  127.0.0.1 only. The two sides of `sockets.options` set `IP_AllowWithoutAuth` to 2, without
  which the client asks Valve for a certificate (read in its code).
- **The probe does not ask for `SteamNetworkingMessages002`.** For the first use the client
  makes a P2P listen socket (read in its code), and a run that asked for it ended with the
  relay network started. The bridge gives a game the interface, and what follows from it, as
  Windows does.
- **Not exercised live:** 011's own methods, `ISteamNetworkingMessages` (one run got the
  object), fake IPs and their ports, P2P, relay tickets, hosted servers, certificates. The
  probe never calls those. No game here has asked minwine for these interfaces.

**Rules out.** A table of live messages. A function of the game's that the client calls. A
message's release behind the engine's lock.
