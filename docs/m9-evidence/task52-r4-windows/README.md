# Write watches, run 4 (Windows Server 2025): the m9_write_watch case

`m9_write_watch.exe` (tests/guest-progs/m9_write_watch.c), with
`m9_write_watch_run.exe` (tests/guest-progs/m9_write_watch_run.c) beside it,
at d568834a, built and run by `.github/workflows/m9-inherit-windows.yml`
(run [47701998149](https://github.com/enri1196/minwine/actions/runs/47701998149),
windows-2025, `programs=m9_write_watch m9_write_watch_run`): the artifact's
`m9_write_watch` folder as downloaded. Windows Server 2025 Datacenter 24H2,
10.0.26100.33828.

Every family of the comparison with native run r3 prints `ok` and the
fixture prints `m9 write watch: pass`, exit 0, empty stderr. On Windows the
D730 differences (first-touch reads, a request's whole buffer, own-process
handles) take r3's values, which the case accepts beside minwine's stated
ones. This is the case's `windows-evidence`.
