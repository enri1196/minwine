# D606. M9 Task 51: the client run confirms dwmapi's attribute set; the colorization colour is 0xE3006FC4, opaque (amends D437, D599)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `DwmGetColorizationColor` answers 0xE3006FC4 with an opaque
blend, the answer of both the Windows 11 client run
(`docs/m9-evidence/task51-version-r2-win11-client/run2/out-a.txt`:
`dwm-colorization-color hr=0x0 color=0xe3006fc4 opaque=1`) and Server
2025's run r1. D599's attribute rules stand unchanged as the client's: run
2's 49 `dwm-attribute` lines (0 to 48: `get4`, `get16` and `set4-zero`)
and `dwm-composition-enabled hr=0x0 value=1` are identical to r1's, so the
settable set, the E_INVALIDARG and `ERROR_INSUFFICIENT_BUFFER` refusals and
the `DwmGetWindowAttribute` answers D599 recorded hold for the target.

**Context.** D437 answered Windows 10's default accent, 0xC40078D7, not
opaque, read from documentation; D599 kept it because r1's value was a
server profile's and a profile's colour is not a build value. The client
answers the same as the server. The colour belongs to the theme: a user who
picks another accent colour or theme changes it on Windows, and a
customised profile would answer differently. minwine has no theme to pick
(uxtheme runs with visual styles off, D437), so it answers the default of
a 10.0.26100 profile, as two independent machines show it, and nothing
changes it.

**Amends.** D437 (the colorization colour and blend) and D599 (its "What
waits" is settled; the attribute set is confirmed by the client).

**Rules out.** Reading a colour from the host desktop's theme; claiming a
`DwmGetWindowAttribute` implementation (still not exported).
