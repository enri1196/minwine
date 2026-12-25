# D1184. M11: `--steam` gives old 32-bit games the user's own Steam.dll, Valve's, unmodified and findable by name (amends D790, D837, D1181)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1207
- **Superseded by:** —

**Decision.** Under `--steam` the prefix's `C:\Program Files (x86)\Steam` also gets
`Steam.dll`, Valve's 32-bit library of the time before `steam_api.dll`:

- **Where it comes from.** The user's own Steam client has it at
  `~/.steam/root/legacycompat/Steam.dll`. minwine reads it there, copies it into the
  prefix with its bytes unchanged, and ships none.
- **Only Valve's.** The file is copied when it is a PE32 DLL whose Authenticode digest
  and signature hold, whose signer is Valve ("Valve" until 2018, "Valve Corp." today),
  and whose chain ends in DigiCert Assured ID Root CA or DigiCert Trusted Root G4. The
  two roots are known by their SHA-256 (`crates/cli/src/valve.rs`).
- **Without it** a log line says so and the program starts as before. The same goes
  for a file that is not Valve's.
- **It runs as it is.** Unlike `steamclient.dll` (D1181) it is not redirected: its own
  code runs in the game, and it asks the bridge as any 32-bit program does. Nothing
  answers in its place.
- **By its plain name** a game finds it in the client's folder, which the `steam.exe`
  helper puts in front of the game's `PATH` for the app ids 1001 to 79999, as the
  Windows client does. Other apps get their `PATH` unchanged. The loader searches
  `PATH` since D1210.

**Context.** BioShock's wrapper loads `Steam.dll` from its own folder, then from every
folder above, then by name alone, and ends with "Application load error" when there is
none.

**What was read in Valve's code** (not observed in a Windows run;
`docs/m11-evidence/steam-layer/README.md`, "Steam.dll"):

- The Windows client's `PATH` rule is in its 32-bit `steamclient.dll`: the install
  folder, a `;` and the old `PATH`, for ids above 1000 and below 80000.
- `Steam.dll` of today's client is a small layer over `steamclient.dll`. It loads the
  client that `HKCU\Software\Valve\Steam\ActiveProcess` names and asks it for
  SteamClient017, SteamUser019, SteamUtils009 and the apps interface 008. All of that
  was already described for the bridge, so the bridge did not change.
- Whether an app is owned is the answer of the user's own client, through the bridge.

**Not checked.** The time of the signature. The file is of 2017 and its timestamp leads
to a root that no current list has, so the chain is judged at the end of the signer's
certificate.

**Dependencies.** The CLI now uses `rsa` and `crypto-bigint`, at the versions the
workspace already pins for `crates/cng`.

**Ruled out.** A `Steam.dll` of ours; a patched one; decoding a game's wrapper; taking
a file that is not Valve's from that folder.
