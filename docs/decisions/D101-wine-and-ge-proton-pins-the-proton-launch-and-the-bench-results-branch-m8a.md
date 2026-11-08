# D101. Wine and GE-Proton pins, the Proton launch, and the bench-results branch (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** —
- **Superseded by:** —

Decided with the user on 2026-10-27: Proton is GE-Proton, Wine is a pinned
11.20 tarball (updated when needed), and results go to a `bench-results`
branch.

- **Pin.** `tests/bench/engines.txt` pins **GE-Proton11-7** (published
  2026-09-16): the x86_64 release archive's URL, its single top-level
  directory and the SHA-512 GloriousEggroll publishes with it. It is the
  newest release over two weeks old; 11-8 to 11-11 came out in quick
  succession within the last two weeks. `cargo xtask bench-engines`
  downloads the archive, checks the SHA-512, unpacks it in a fresh
  directory, checks the top-level directory and that the `version` file
  names the release, and only then moves it to
  `target/bench/engines/GE-Proton11-7/` with a marker holding the pin line.
  A verified directory is reused. Changing the pin is a new D entry.
- **Launch.** `proton run` goes through Proton's `steam.exe`, which expects
  a running Steam client: headless, without Steam, it waited until the
  10-minute timeout without starting the program. `proton runinprefix`
  runs the program with Proton's Wine, prefix setup and environment
  (ntsync, its DLL overrides, protonfixes) without that bridge, so the
  adapter uses it. No Steam Runtime container is used: GE-Proton runs
  directly on this host, like the plain Wine engine. A game that needs the
  Steam API bridge is a target-set question, not a microbenchmark one.
  Starting a Steam client in the background would also make `run` work,
  but it adds a client process (and its updates) to every measurement for
  nothing these workloads use.
- **Server.** As for Wine, the run creates Proton's prefix untimed
  (`runinprefix cmd /c exit`), waits for that server to exit, and starts a
  persistent `files/bin/wineserver -p` for `compatdata/pfx`; every sample
  sees a warm server, and teardown stops it.
- **Wine pin.** Plain Wine is **wine-11.20**, the oracle's version (D17):
  Kron4ek's vanilla upstream build `wine-11.20-amd64.tar.xz` (no staging
  patches; WineHQ itself publishes only sources and distribution packages).
  The release publishes SHA-256 digests only, so the pinned SHA-512 was
  computed from the archive after its SHA-256 matched. `bench-engines`
  checks it like the Proton archive and that the unpacked `bin/wine
  --version` prints `wine-11.20` beside a `bin/wineserver`; the run checks
  the version again. It runs on the host's libraries, like the installed
  Wine. Moving to a newer Wine is a pin-line change, logged here or in a
  new entry.
- **Pinned flag.** `bench` defaults to minwine, Wine and Proton, and Wine
  and Proton default to their pinned engines. A `--wine`/`$WINE` or
  `--proton`/`$PROTON` program counts as pinned only if it is the pinned
  one. Each engine's `pinned=` line in `metadata.txt` and the report header
  say which engines are pinned.
- **Results store.** `cargo xtask bench-publish [RUN]` adds a run to the
  orphan branch `bench-results` through a worktree at
  `target/bench-results`, creating the branch on first use. A run is
  `results/<commit>/<host>/<run>/` with `metadata.txt`, `samples.tsv`,
  `summary.tsv`, `report.md` and `final-conditions.txt`; launch logs stay
  local. `index.tsv` gets one line per run with each engine's pin. Only
  complete runs of a clean commit are accepted, and a run is published
  once. The branch is committed locally; pushing it is the user's step.
- **Clean means no tracked changes.** Untracked files (local notes,
  scratch) are not part of the commit, so they don't mark a run `-dirty`
  and are left out of the recorded `git status`. `.codegraph/daemon.pid`,
  which the codegraph daemon rewrites, was tracked by mistake; it is now
  untracked and ignored with the daemon socket.
