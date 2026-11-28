# D434. Launcher titles in the M10 target set: Unvanquished and its dedicated server

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** The user selected `unvanquished` and `unvanquished-server`
on 2026-11-28, as the launcher plan's Draft F proposed. They are the first
entries of `tests/targets/manifest.txt` with `status = selected` and tier
`gl` or `console`, and each names this entry as its `decision`. The scripts
and end states are the ones in their manifest entries, accepted as
written. `openmw` stays a candidate.

| Target | Artifact and SHA-256 | Tier | What it covers |
|---|---|---|---|
| Unvanquished 0.56.2 (`daemon.exe`) | `unvanquished_0.56.2.zip`, `81a82712e774a9c11bbe4ad9e34fc6eca0ec92e69a72cb2a9f320fadf5db66ff`; `windows-amd64.zip` `94f413228a58e2fde72f90df9237c34f4532e2d8a69ca8510847b640d3232cee`; `daemon.exe` `eec6c5c6b797521458de105171b5845fabf2f0e2f94b4a35762d75e135515b9d` | gl | listed below |
| Unvanquished dedicated server 0.56.2 (`daemonded.exe`) | the same zip; `daemonded.exe` `5e3c1e85f35dfefb61dc0372b88ec3e0075e29ff43becfa8676c93a7187d501d` | console | the same, without graphics |

What the two titles cover (launcher plan §3):
- **B1.** `nacl_loader.exe` (`973f833e31fa21d90cb4b10a6904c2e611ad7d75f67bbc1d6f2832d6e4b99dce`) is started for each game VM. It starts `CREATE_SUSPENDED`, inside a job object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, and inherits an IMC socket and a stderr handle.
- **B3.** The processes pass shared memory to each other as handles.
- **B5 and B6.** A second `daemon.exe` with the same homepath finds the first through `\\.\pipe\Unvanquished-<md5 of homepath>` (made with `FILE_FLAG_FIRST_PIPE_INSTANCE`). It writes its command line there and exits.
- **A crash reporter.** `crash_server.exe` (`123b8ad63937d1b3e37379e335892dbbd102855392ad33596c7f20faaa872b69`) runs as a child on a second pipe.

**Context.**
- Plan §5.2 makes the target set grow only through D entries. Plan M10
  chooses the 3D tiers.
- The launcher plan (§4, §6.4) asks for one game its launcher starts as a
  child, and one that needs a single-instance hand-over.
- The candidates were downloaded and their binaries inspected
  (architecture, imports, hashes). None was run. The behaviours above are
  from the Daemon engine's source.
- Unvanquished's own updater is i386 and is not part of the selection.
- No free 64-bit game that needs a store client running was found.
  Unvanquished's single-instance pipe stands in for B5.

**Consequences.**
- **OpenGL.** The `gl` tier now has a selected target. Plan M10's
  `opengl32` and WGL over the host GL ("only if a target needs it") is
  therefore needed.
- **Running them.** Running either target is Task 45's work, the target
  runner. This entry does not run them.
- **To confirm before the first scripted run.** Natively, in a scripted run:
  - the commands, the bot setup and the cvars that keep the server off the
    network;
  - a fixed scene or demo for frame times;
  - whether `nacl_loader.exe`'s x86-64 sandbox needs anything unusual of the
    host.
- **Changes.** Changing a script, an end state or a pinned hash needs an
  amendment to this entry. `cargo xtask targets --check` must report six
  selected entries.

Evidence: `tests/targets/manifest.txt`, `docs/launcher-plan.md` §6.4 and §8
(Draft F).
