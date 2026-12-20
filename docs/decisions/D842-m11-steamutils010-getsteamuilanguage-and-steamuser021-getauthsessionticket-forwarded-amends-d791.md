# D842. M11: SteamUtils010 GetSteamUILanguage and SteamUser021 GetAuthSessionTicket forwarded (amends D791)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** D1013
- **Superseded by:** —

Two more Steam client methods are forwarded to the Linux client
(`api/steam/interfaces.txt`, regenerated with `cargo xtask steam-gen`):
- **SteamUtils010 slot 23, `GetSteamUILanguage`**, returning the client's
  `const char *` in place, as D817 forwards `GetIPCountry`: the guest reads
  the client's string where it is. The slot is from both shipped DLLs'
  flat exports (`docs/m11-evidence/steam-layer/gowr-flat-slots.txt` and
  `deadlock-flat-slots.txt`: `GetSteamUILanguage 23`).
- **SteamUser021 slot 13, `GetAuthSessionTicket(void *pTicket, int
  cbMaxTicket, uint32 *pcbTicket)`**, returning the `HAuthTicket`. The slot
  is God of War Ragnarok's flat export (`SteamUser GetAuthSessionTicket
  13`). SteamUser021's method has these three arguments; the
  `SteamNetworkingIdentity` argument came with a later interface version
  (Valve's API reference; inferred for this version, not observed). All
  three are pointers or an int, laid out alike on Windows and Linux, and
  the client writes the ticket and its length into the guest's memory in
  place. D791 left auth tickets unbridged; this amends it for this one
  method. `BeginAuthSession`, `EndAuthSession` and `CancelAuthTicket` stay
  unbridged, and the ticket's `GetAuthSessionTicketResponse_t` callback
  has no line of its own: both its members are 4 bytes, so the Linux
  layout the game gets is Windows' too.

Inferred: that the Linux client's answers (its UI language, a ticket for
the same account) are what the Windows client gives. Not run against a
game in this slice: no game or Steam was started.
