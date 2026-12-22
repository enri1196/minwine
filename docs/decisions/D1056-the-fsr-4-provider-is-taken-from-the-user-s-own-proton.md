# D1056. The FSR 4 provider is taken from the user's own Proton (amends D1022)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** When AMD's FSR 4 provider is not installed, a `--steam` run on a
host with an AMD card looks for `contrib/amdxcffx64.dll` in the Protons Valve
ships as Steam tools (`steamapps/common/Proton*` of every Steam library
folder). The first copy that matches D1022's pinned size and SHA-256 is
copied into minwine's per-user data directory, where `minwine fsr4 install`
puts it, and used from that run on. Nothing is downloaded, and Proton's files
are only read. The user chose this on 2026-12-22.

**Context.** D1022 left the installation to a command, and the user cannot ask
every tester to run it. Observed on the user's machine on 2026-12-22: Proton
Experimental (`experimental-11.0-20261209-x86_64`) and Proton Hotfix
(`hotfix-20261207-2-x86_64`) hold the DLL with exactly the pinned SHA-256,
and their `proton` script copies it into each prefix's `system32`. Proton 11.0
(`proton-11.0-3-x86_64`) has the same script line and not the file.
GE-Proton downloads the DLL only when the user sets `PROTON_FSR4_UPGRADE`.

**How.**
- It runs only when nothing is installed, so the 66 MB are hashed once per
  user. A copy of another size is not read.
- `MINWINE_FSR_UPGRADE=0` or `off` prevents the copy too.
- A copy rather than a link to Proton's file: the installed DLL stays the
  one that was checked when Steam updates or removes Proton.
- The run's log names the source, the installed file and AMD's licence. When
  no Proton has the pinned DLL it says so, names both ways to get it, and the
  game starts without the upgrade.

**What stays of D1022.** The pin, its hash checks, and that minwine never
ships the DLL: that Valve distributes it gives minwine no right to. minwine
still never downloads it on its own. What changes is that the copy no longer
needs a command.

**Consequences.** If Valve moves to a newer provider, new users get nothing
from Proton until that version is pinned in its own entry; the command still
downloads 4.1.1.

**Rules out.** An automatic download, an unpinned version, Proton builds from
`compatibilitytools.d`, and writing to Steam's folders.
