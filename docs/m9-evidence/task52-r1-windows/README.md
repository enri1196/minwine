# Task 52 slice 1: native write-watch probe, run r1

| item | value |
|---|---|
| workflow | `.github/workflows/m9-inherit-windows.yml`, input `programs=m9_write_watch_probe`, `runner=windows-2025` |
| run | [47693931395](https://github.com/enri1196/minwine/actions/runs/47693931395), attempt 1, conclusion success |
| revision | `2c56b23969ff3583a7e511d5954a06b7f4b630a2` (`source-revision.txt`) |
| fixture | `tests/guest-progs/m9_write_watch_probe.c` at that revision |
| exe SHA-256 | `beac87796ae215abd2f8100d01df4ac71a3773fca47282595f5400cfdaa9e694` (`hashes-run.txt`; the exe is not retained) |
| Windows | Windows Server 2025 Datacenter 24H2, `10.0.26100.33828` (`winver.txt`), GitHub-hosted runner image win25-vs2026 20261129.326.1, 2 processors (`environment.txt`) |
| exit | `exit=0`, stderr empty |

The first run: families info, alloc, basic, others, decommit, protect, kio, query, big, threads.

The files are the workflow's output, unedited (`SHA256SUMS`, `observation.txt`);
this README is not part of it. The observed lines are in
`m9_write_watch_probe-stdout.txt`, one `observe <name> <fields>` line each;
the fixture's header comment explains the fields. The `us=` and `-us` values
are timings of a 2-processor hosted runner, informational only.

It showed that a read that first touches a committed page is reported (basic `gw-after-reads`), and every `kio` target page was one never touched before, so `kio` alone could not separate a kernel write from a first touch. Run r2 adds those cases.
