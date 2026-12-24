# D1183. M11: the Steam bridge's request numbers, server list filters and stale objects, and SteamNetworking005's addresses (amends D1001, D1180, D1181)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** A review of D1180 to D1182 found ten defects by reading. None had been
seen in a game. These are the rules that replace what was there.

**For both widths:**

1. **SteamNetworking005 takes an address as a number.** Its `CreateListenSocket`
   and `CreateConnectionSocket` have a `uint32` IP address where SteamNetworking006
   has a `SteamIPAddress_t` of 20 bytes. D1001 gave 005 the methods of 006, so the
   host read 20 bytes at the address the number would be. Valve's 32-bit
   `steamclient.dll` pops 16 and 12 bytes for 005, and 32 and 28 for 006
   (`docs/m11-evidence/steam-layer/steamclient32-pops.txt`). D1182's change of the
   description already corrected this; it is recorded here because it also changes
   what a 64-bit game gets.
2. **A request is forgotten before the client releases it.** `ReleaseRequest` and
   `CancelServerQuery` take the entry out of the host's table first, then ask the
   client, then free the response object. The client may give the address or the
   number to another thread's request before the call is back.
3. **A method runs only on an object of its own interface.** The place of an object
   the game released with its pipe is used again (D1054). A game that keeps such a
   pointer calls the methods of the old interface: they return 0 and the log says so
   once.

**For 32-bit games:**

4. **The filters of a server list are one array.** The `ppchFilters` of
   `RequestInternetServerList` and the four like it is the address of one pointer to
   `nFilters` structs that follow each other. The client reads one pointer, so one is
   widened (the word `pointer-in`), not `nFilters` of them.
5. **A request's number is reserved before the client is asked.** With all 1024 taken
   the method returns NULL and the client has no request the game cannot name. The
   number is free again before the client releases the request.
6. **A call to a list's response object needs a request the game has.** It may come
   before the method that asked has returned, on another thread: then the response
   object says which method it is. A call for a released request is dropped.
7. **A `gameserveritem_t` goes with its request.** Its copies are freed in
   `ReleaseRequest`. Texts still stay for the life of the process (D1180).
8. **Only a struct of the described size has pointers.** The host passes a callback of
   another size as the client laid it out. The game gets the members before the first
   pointer, zeros for the rest, and the log says so once.
9. **What the client did not write stays.** `GetConfigValue` changes the game's size
   only for OK, OK (inherited) and "buffer too small". A `const char **` the client
   writes to keeps the game's value when the method fails.
10. **The client's texts are read by the kernel,** like the rest of its memory
    (D1180, item 5), in pieces that end with a page.
11. **A build without the 32-bit bridge fails only a 32-bit program.** A 64-bit run
    gets a log line. The run then removes `steamclient.dll` and
    `minwine_steamclient.dll` from the prefix's Steam folder: Valve's DLL without its
    bridge would run its own code, which D1181 rules out.

**Evidence for the filters.** `docs/m11-evidence/steam-layer/README.md`, "The filters
of a server list". Valve's public reference gives the type
`MatchMakingKeyValuePair_t **` and calls it an array, which does not settle the form;
the code of both clients does.

**What stays.** If a future client makes one of the HTML surface's structs exactly as
long as today's Windows layout, item 8 cannot tell it from that one. The addresses are
then wrong, and the kernel's copy makes them NULL or garbage text, not a crash of the
host.

**Ruled out.**

- Letting the table of numbers grow: the host has room for 1024 response objects
  (D915), so a larger table would not help a game that never releases.
- Dropping every call for a request whose method has not returned: a game waits for
  the list's last call.
- Asking the client for a filtered list to find the form out: it asks for the user's
  place in Valve's relay network, which the probe leaves alone.
