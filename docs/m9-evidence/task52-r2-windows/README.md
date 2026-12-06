# Task 52 slice 1: native write-watch probe, run r2

| item | value |
|---|---|
| workflow | `.github/workflows/m9-inherit-windows.yml`, input `programs=m9_write_watch_probe`, `runner=windows-2025` |
| run | [47694833061](https://github.com/enri1196/minwine/actions/runs/47694833061), attempt 1, conclusion success |
| revision | `b2b9931133ae47db746cbc77262e2f64081c3429` (`source-revision.txt`) |
| fixture | `tests/guest-progs/m9_write_watch_probe.c` at that revision |
| exe SHA-256 | `af0c6851f29b117ead004c9c8e762258c8b87b010deb1919c10e9064bda44480` (`hashes-run.txt`; the exe is not retained) |
| Windows | Windows Server 2025 Datacenter 24H2, `10.0.26100.33828` (`winver.txt`), GitHub-hosted runner image win25-vs2026 20261129.326.1, 2 processors (`environment.txt`) |
| exit | `exit=0`, stderr empty |

r1's families (their lines are identical to r1's, timings aside) plus touch, kio2, region and misc.

The files are the workflow's output, unedited (`SHA256SUMS`, `observation.txt`);
this README is not part of it. The observed lines are in
`m9_write_watch_probe-stdout.txt`, one `observe <name> <fields>` line each;
the fixture's header comment explains the fields. The `us=` and `-us` values
are timings of a 2-processor hosted runner, informational only.

`kio2` stopped at `kio2-nobuf-ov-read-eof-28`: that read failed at once with `ERROR_HANDLE_EOF` and set no event, and the probe waited on the event (`family-timeout-kio2 258`), so the rest of `kio2` did not run. `region` asked for information class 2, which is the mapped file name (`0xc0000141` for private memory). Run r3 fixes both.
