# D866. Each Steam launch writes minwine's output to a log file in the prefix, and vkd3d-proton logs beside DXVK (amends D813, D823)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1081
- **Superseded by:** —

**Decision.** When Steam starts a game through the compatibility tool
(`minwine steam-compat run|waitforexitandrun|runinprefix`), the standard
output and standard error of `minwine run` go into one new file per launch,
`<compatdata>/<appid>/minwine/logs/minwine-<UTC date-time>.log`, for
example `minwine-2026-12-13T16-58-02Z.log`. They are also copied to the
launcher's own standard error, where they went before. `steam-compat.log`
names each launch's file. The `logs` folder keeps the 10 newest such files
and no file grows past 64 MiB. vkd3d-proton writes its log to
`logs/vkd3d-proton.log`, as DXVK already writes its logs there. The guest
diagnostic limit stays at D851's 4096 lines. The user approved the change
on 2026-12-13, so that outside testers of the D823 package can send logs
from games other than those tested here.

## Why

D813 logged only the launcher's own lines in `steam-compat.log`: the
launch and its exit status. Everything minwine itself printed went to
Steam's inherited standard output and error:

- the `minwine[guest]: ...` diagnostics (D66, D851), such as the missing
  imports and the "is not implemented" lines;
- the fatal exception and panic reports;
- DXVK's and vkd3d-proton's messages on standard error, and the game's
  own console output.

A tester who starts Steam from the desktop never sees any of it. The
package README (D823) could only tell them to start Steam from a terminal.

## The launch log

- **What it holds.** The first line names the build and the launch:
  `minwine <version>: steam-compat <verb> <program>`. Then comes every
  byte `minwine run` and its child processes write to standard output and
  standard error. Both streams share one pipe, so their lines keep the
  order in which they were written. The last line is the launcher's
  `<verb> ended with status <n>`.
- **The name.** The launch's UTC date and time, with `-` in place of
  `:`, so that the names sort by time and are valid file names everywhere.
  A second launch in the same second gets `-2`, then `-3`, and so on. A
  file is only ever created new (`create_new`), never overwritten.
- **Copied to standard error as well.** A tester or developer who runs
  Steam from a terminal still sees the output live. The copy now goes
  entirely to standard error, including the game's standard output.
- **It never stops or blocks the game.**
  - If the folder or the file cannot be made, or the pipe cannot be
    opened, `steam-compat.log` records why, and the run keeps the
    inherited streams, as before.
  - A thread reads the pipe until every writer has closed it. A write to
    the file or to standard error that fails drops that destination, and
    the reading goes on. So the game never blocks on a full pipe, and it
    never gets a broken pipe while the launcher runs.
- **When it ends.** The launcher logs the exit status when the direct
  child exits. It then waits for the pipe to close, which happens when
  every process that inherited the streams has exited, including a game a
  launcher program started. Steam's reaper already tracks those processes
  as the running game, so the wait adds no new hang.
- **Disk use.**
  - Before each launch makes its file, the oldest `minwine-*.log` files
    beyond 9 are removed, so 10 are left with the new one.
  - Only regular files named exactly as above are counted or removed.
    DXVK's and vkd3d-proton's logs, other files and folders are never
    touched.
  - A launch log stops at 64 MiB, with a line saying so. From there the
    output still goes to standard error. A runaway loop of distinct
    guest messages is already cut at 4096 lines, about 2 MiB (D851). The
    cap is for output minwine does not limit: the game's own, DXVK's and
    vkd3d-proton's.

## vkd3d-proton's log

vkd3d-proton 3.2 (`libs/vkd3d-common/debug.c`, read for behaviour)
behaves as follows:

- It reads `VKD3D_LOG_FILE` once, as a file path, and opens it with
  `fopen(path, "w")`. Each process start therefore rewrites the file.
- Without the variable, it writes to the CRT's standard error. If ntdll
  exports `__wine_dbg_output`, it writes there instead; minwine's ntdll
  does not export it.
- The level comes from `VKD3D_DEBUG` (and `VKD3D_SHADER_DEBUG`). Unset,
  it is `fixme`, which covers errors, info and fixme lines but not warn
  or trace.

The launch passes `VKD3D_LOG_FILE=<prefix>\logs\vkd3d-proton.log` as a
Windows path (`compat_path`), as `DXVK_LOG_PATH` already names the
folder. Each launch rewrites the file, as it rewrites DXVK's
`<exe>_d3d11.log` and `<exe>_dxgi.log`. `VKD3D_DEBUG` is not set, so the
default level stands.

The guest gets only the variables the launch passes with `--env` (D813).
A `VKD3D_LOG_FILE` in the launch's environment, such as a Steam launch
option `VKD3D_LOG_FILE=/tmp/v.log %command%`, therefore never reached
vkd3d-proton before. Now it is passed instead of the default: a host
path starting with `/` as Windows names it (`Z:\tmp\v.log`, or `C:\...`
inside the prefix's drive C), any other value as given. The folder that
holds the file is made before the run, with the DXVK and cache folders.

## The guest diagnostic limit

D851 caps `MinwineLog` lines at 4096 per process
(`nt_layer::diag::DEFAULT_LIMIT`, `MINWINE_GUEST_LOG_LIMIT`). Repeats are
dropped and not counted. The fatal exception reports go through D94's
separate path and are not counted. D851 measured a game run at tens to a
few hundred distinct lines, so a tester's log reaches the end of the run
well within the limit. A Steam launch therefore does not raise it. The
closing "suppressed" line names the variable, which a tester can set as a
launch option.

## What it amends

- **D813**, "Logs": `steam-compat.log` still records each launch and its
  exit status, and now also names the launch's log file. minwine's own
  output goes to that file. vkd3d-proton's log joins DXVK's in `logs`.
- **D823**, the README's "logs" and "reporting": testers send the newest
  `logs/minwine-*.log` (with `vkd3d-proton.log` and DXVK's logs) and
  `steam-compat.log`. The warning that logs name paths on the tester's
  computer, possibly with the user name, stays.

## Ruled out

- **Leaving the streams inherited and pointing testers to a terminal.**
  This is what D823's README had to say; most testers start Steam from
  the desktop.
- **Writing the file from `minwine run` itself.** The runtime prints
  through many paths: D66's diagnostics, D94's fatal reports, panics,
  and the guest's own standard handles. Child processes write too, and
  so do DXVK and vkd3d-proton in the guest. One pipe at the launcher
  catches all of them, with no runtime change.
- **Separate files for standard output and standard error.** Their
  relative order would be lost, and the order is what a crash report
  needs.
- **One log rewritten by each launch.** A tester would lose the launch
  that failed by trying again.
- **A higher guest diagnostic limit under Steam.** See above.
- **A verbose vkd3d-proton level.** At `warn` or `trace` its output grows
  by orders of magnitude and slows the game. A tester can still set
  `VKD3D_DEBUG` for one run, once the launch passes it, which is not part
  of this change.

## Files

- `crates/cli/src/game_log.rs` (new): the names, the rotation, the
  creation and the copying thread, with their tests.
- `crates/cli/src/compat.rs`: `VKD3D_LOG_FILE` in `plan`, `run_folders`,
  `capture`, and the run in `main`.
- `crates/cli/src/shared_profile.rs`: `civil` shared with the crate.
- `xtask/src/package.rs`: the README's "Logs" and "Reporting a problem"
  sections.
- `docs/m11-evidence/steam-layer/README.md`, `docs/status.md`.
