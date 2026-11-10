# Task 04 native Windows evidence (WinBoat)

Run on 2026-11-09 in a WinBoat Windows VM (Podman container, dockur/windows image), started over RDP from `~/winboat-test` in the Linux home. The VM reports build `10.0.26300.9457` from `ver`; `ProductName` in the registry reads "Windows 10 Enterprise Evaluation", and `DisplayVersion` is 26H2.

| File | Contents |
|---|---|
| `run.cmd` | the runner: records `ver` and the registry build, copies `m9_window.exe` to `%TEMP%`, runs it, writes `m9-stdout.txt`, `m9-stderr.txt` and `m9-exit.txt` |
| `winver.txt` | the build capture |
| `m9-stdout.txt` | `m9 window: pass` |
| `m9-stderr.txt` | empty |
| `m9-exit.txt` | `exit=0` |
| `m9_window.exe` | not committed (binaries stay out of git). It is the build of `tests/guest-progs/m9_window.c` with the drain before the quit check; its SHA-256 `30a85f2cb344b7318f0a01f28935f8d37439f580d7ed5933862a4de6724125a0` is in `SHA256SUMS`. Rebuild with `cargo xtask guest-progs` and check the hash |
| `SHA256SUMS` | hashes of the files above |
| `observation.txt` | added by M9 Task 05 on 2026-11-10, after the run: the observation manifest (schema `minwine-m9-observation/1`) that `cargo xtask m9-check --profile native-windows m9_window` replays. It is not in `SHA256SUMS`, which predates it. Its source revision `092e4f6` is inferred, as the file explains |

Earlier probe outputs (queue rules, follow-up and window queue) are not kept in this folder. They produced the rule in D240, and their probe sources are in `tests/guest-progs/m9_queue_rules.c`, `m9_queue_followup.c` and `m9_window_queue.c`.

GitHub Actions runs that hung on the Windows Server 2025 runner, before the fixture drain was added: [42670207909](https://github.com/enri1196/minwine/actions/runs/42670207909) and [42674265865](https://github.com/enri1196/minwine/actions/runs/42674265865).
