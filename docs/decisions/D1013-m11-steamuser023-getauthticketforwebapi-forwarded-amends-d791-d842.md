# D1013. M11: SteamUser023 GetAuthTicketForWebApi forwarded (amends D791, D842)

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

One more Steam client method is forwarded to the Linux client
(`api/steam/interfaces.txt`, regenerated with `cargo xtask steam-gen`):
- **SteamUser023 slot 14, `GetAuthTicketForWebApi(const char
  *pchIdentity)`**, returning the `HAuthTicket` (`forward u32 ptr`). Its one
  argument is a pointer, laid out alike on Windows and Linux, and the
  client reads the identity string from the guest's memory in place. The
  ticket comes back through the `GetTicketForWebApiResponse_t` callback,
  which has no line of its own: its members are 4-byte and byte members
  only, so the Linux layout the game gets is Windows' too.

D791 left auth tickets unbridged and D842 forwarded
`GetAuthSessionTicket` alone; this amends both for this one method.
`BeginAuthSession`, `EndAuthSession` and `CancelAuthTicket` stay
unbridged.

Inferred: that the Linux client's ticket for the same account is what the
Windows client gives. Not checked against a game in this slice.
