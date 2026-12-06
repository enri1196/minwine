# Task 52 slice 1: native write-watch probe, run r3

| item | value |
|---|---|
| workflow | `.github/workflows/m9-inherit-windows.yml`, input `programs=m9_write_watch_probe`, `runner=windows-2025` |
| run | [47695812491](https://github.com/enri1196/minwine/actions/runs/47695812491), attempt 1, conclusion success |
| revision | `51e9b6de49ceab581d84615770566a3545a37a84` (`source-revision.txt`) |
| fixture | `tests/guest-progs/m9_write_watch_probe.c` at that revision |
| exe SHA-256 | `f0023623060b3070e68cbed93f53ffce89d672dbf128d915c9837f173fe089d8` (`hashes-run.txt`; the exe is not retained) |
| Windows | Windows Server 2025 Datacenter 24H2, `10.0.26100.33828` (`winver.txt`), GitHub-hosted runner image win25-vs2026 20261129.326.1, 2 processors (`environment.txt`) |
| exit | `exit=0`, stderr empty |

r2's program with bounded overlapped waits and information classes 3 and 7. Its lines equal r2's apart from timings, `threads-once`/`threads-more` (4089 and 7, against 4096 and 0) and the `kio2` lines r2 did not reach, which r3 completes.

The files are the workflow's output, unedited (`SHA256SUMS`, `observation.txt`);
this README is not part of it. The observed lines are in
`m9_write_watch_probe-stdout.txt`, one `observe <name> <fields>` line each;
the fixture's header comment explains the fields. The `us=` and `-us` values
are timings of a 2-processor hosted runner, informational only.

No question is left open by the probe; see `../task52-README.md`.
