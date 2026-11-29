# D503. M9 Task 33: the winmm probe shares Task 32's native runs and physical session (amends D477, D496)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D504, D506, D510, D518, D529, D530
- **Superseded by:** —

**Decision.** Task 33's undocumented details are taken from an
observation-only probe, `tests/guest-progs/m9_winmm_probe.c`, run in the
same native runs as Task 32's `m9_wasapi_probe` through
`.github/workflows/m9-inherit-windows.yml`: r1 (`audio=none`), the Scream
pin run and r2 (`audio=scream`) each name both probes in `programs`. The
physical tone evidence of both tasks comes from one supervised session in
the user's PipeWire session (D477 item 3), held once Task 33's tone
fixture exists, so the loopback cable is set up once. The user chose this
on 2026-11-28 (question Q5 of the slice 0 orientation). Each push and each
run still needs the user's yes. This amends D477 items 2 and 3 and D496
item 3: their runs and session now carry Task 33's probe and tone too.

**1. The probe.** Observation only, in `m9_wasapi_probe`'s style: it
imports kernel32 only and loads winmm, ole32, advapi32, user32 and ntdll's
exports at run time; every line is `observe <name> <value...>`; it prints
no address, pid, device name, path or endpoint ID (strings print as their
shape and length); timings are rounded and are evidence only; it exits 0.
It plays silence only, except `PlaySound` of a system alias, which plays
on the runner's device or on none. Each family runs in its own thread
(at most 60 s), and the families that need a wave device print
`skipped no-device` when `waveOutGetNumDevs` is 0, which is what r1 shows.

**2. The runs.** Task 32's prepared commands (D496 item 3) gain
`m9_winmm_probe` in `programs`, in the same order: r1, then the pin run
(which stops by design after Scream's blob checks while
`SCREAM_ZIP_SHA256` is `UNPINNED`), then, after the pin is committed and
pushed, r2. The full commands are in Task 33's execution record (slice 1);
Task 32's record gains a note. The probe's folder of each run is filed
unedited under `docs/m9-evidence/task33-winmm-probe-r<N>-windows/`, the
same run number as Task 32's folders. The "to check" points of D499 to
D502 are settled from its lines, by new entries recorded before the code
they change.

**3. The physical session.** D477 item 3's rules hold unchanged (a client
only; never start, stop, signal or reconfigure the user's PipeWire,
pipewire-pulse or WirePlumber; change no default, volume, profile or
route; `pw-record` under a timeout, stopped by its exact PID). Task 33's
tone fixture plays through `WAVE_MAPPER` to the output the user selected;
its evidence goes to `docs/m9-evidence/task33-physical/`. The session
waits for that fixture (Task 33's waveOut stream slice), so Task 32's
physical evidence waits for it too, unless the user decides to hold Task
32's part alone.

**Rules out.**
- Separate native runs or a second physical session for Task 33 without
  the user's decision.
- A push, a workflow dispatch or a download without the user's yes.
- Reading a Windows answer from anything but the probe's line.
