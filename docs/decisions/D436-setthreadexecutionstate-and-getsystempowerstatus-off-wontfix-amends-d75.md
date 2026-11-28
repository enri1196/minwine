# D436. SetThreadExecutionState and GetSystemPowerStatus, off wontfix (amends D75)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

`SetThreadExecutionState` and `GetSystemPowerStatus` move from `wontfix` to
M9 and are implemented: kernelbase has them and kernel32 forwards, over a new
operation of the private window bridge, op 108 (`POWER`). The execution state
is kept per thread in the runtime, and while some thread keeps
ES_DISPLAY_REQUIRED the host's screen saver is inhibited through SDL. The
power status comes from the host's `/sys/class/power_supply`. The user made
the call to move both off wontfix, in chat on 2026-11-25. ntdll's
`NtSetThreadExecutionState` and `NtPowerInformation` stay wontfix.

**Context.**
- *Who imports them.* Chocolate Doom's `SDL2.dll` imports both; SumatraPDF
  3.6.1 imports SetThreadExecutionState (`x86_64-w64-mingw32-objdump -p`,
  `target/m9/task-22/targets/`). A missing static import ends the process,
  so either one stops Chocolate Doom at load.
- *When SDL2 calls them* (from SDL2's source, read for behaviour): the
  Windows video driver's `WIN_SuspendScreenSaver` calls
  `SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED)` when the
  screen saver is disabled and `SetThreadExecutionState(ES_CONTINUOUS)` when
  it is enabled again. `SDL_VideoInit` disables it unless
  `SDL_HINT_VIDEO_ALLOW_SCREENSAVER` is set, so Chocolate Doom calls the
  first form on its main thread at `SDL_Init(SDL_INIT_VIDEO)`.
  `GetSystemPowerStatus` is SDL's Windows `SDL_GetPowerInfo` backend, called
  only when the program asks for the power state.
- *Scope.* D75 put power requests in wontfix: in `api/scope.txt`, the
  kernel32 wontfix line naming `SetThreadExecutionState` and the later
  `*Power*` glob. A new rule ahead of both places exactly these two names in
  M9; the globs keep every
  other power name in wontfix, and ntdll's `*Power*` and
  `NtSetThreadExecutionState` lines are unchanged.

**The structure.** Windows' kernel32 wraps `NtSetThreadExecutionState` and
`NtPowerInformation(SystemBatteryState)`. minwine needs neither NT call: the
window bridge's runtime already knows the calling thread, holds per-thread
state under one lock, is told when a thread ends (`LdrShutdownThread`), and
talks to the platform service. So op 108 has two selectors,
EXECUTION_STATE `[flags]` and STATUS `[out*]` (`nt_types::window::power`,
`docs/abi.md`). It is handled before the bridge gives the calling thread a
message queue: SetThreadExecutionState does not make a thread a GUI thread
on Windows. No syscall number is added.

**SetThreadExecutionState.**
- It returns the calling thread's previous state, which always carries
  ES_CONTINUOUS; a thread starts with ES_CONTINUOUS alone. A call with
  ES_CONTINUOUS replaces the thread's requirements (ES_SYSTEM_REQUIRED,
  ES_DISPLAY_REQUIRED, ES_AWAYMODE_REQUIRED); one without it only resets
  the idle timers and leaves the state (Learn). A thread's requirements end
  with it.
- It fails with NULL, changing nothing, for what Learn rules out: an unknown
  bit, ES_USER_PRESENT ("not supported"; combined with other values "the
  call will fail") and ES_AWAYMODE_REQUIRED without ES_CONTINUOUS. The last
  error is then ERROR_INVALID_PARAMETER (an NT failure through the usual
  conversion); Learn says nothing of it and it was not observed.
- Wine 11.22 keeps one state for the whole process and checks no flag, so the
  case is the self-checking `k32_power` (`oracle = no`); there is no native
  run yet.

**The host effect (the design call).**
- While some thread holds ES_DISPLAY_REQUIRED with ES_CONTINUOUS, the runtime
  asks the platform service for `ScreenSaver { allow: false }`, and for
  `allow: true` when none does. The service runs it on the original main
  thread, as every SDL call (D220): `SDL_DisableScreenSaver` /
  `SDL_EnableScreenSaver`, which on Wayland SDL turns into the desktop's
  D-Bus screen saver inhibition or the idle-inhibit protocol on its
  windows. Only a change is sent. A request before SDL's video is initialized is kept and
  applied when it is.
- minwine now sets `SDL_HINT_VIDEO_ALLOW_SCREENSAVER` before initializing
  video. Without it SDL3 inhibits the screen saver for as long as video is
  up, so every minwine GUI process kept the display on whether or not it
  asked; Windows lets the display sleep unless a program asks, as SDL2 on
  Windows itself does through this function.
- ES_SYSTEM_REQUIRED and ES_AWAYMODE_REQUIRED are kept and returned but have
  no host effect: keeping the system awake with the display allowed to sleep
  would need a logind sleep inhibitor over D-Bus, a dependency this does not
  add. A one-off call resets no host idle timer: SDL has no such call.
- When the host cannot be asked (no platform service, no display), the
  runtime logs one `restriction screen-saver` line and the call still
  returns the state: the state is the program's and is right; the host
  effect is what is missing, and the line says so.

**GetSystemPowerStatus.**
- `sys::power` lists `/sys/class/power_supply` and reads the attribute files
  `nt_layer::power` uses, and nothing else: it only reads (D226's rule for
  probes). `nt_layer::power::status` (host-tested) makes the answer:
  - the AC line is online when a Mains, USB or UPS supply says `online` 1,
    offline when such supplies exist and none does; without one, a battery
    that is charging or full says online and one that is discharging
    offline; a machine with no system battery is on mains, as Windows reports
    for a desktop; otherwise 255;
  - system batteries only: a battery with `scope` `Device` (a mouse's, as on
    the development host) or `present` 0 is not one;
  - the charge from the summed energies (or charges) when every battery has
    them, else the mean `capacity`, as Windows' composite battery; the flag
    from it (above 66 high, below 33 low, below 5 critical with low) and 8
    while one charges; no system battery is 128 with 255 and 0xFFFFFFFF;
  - the remaining time only while discharging and not on AC:
    `time_to_empty_*`, else energy over power (or charge over current); the
    full time from the full energy; 0xFFFFFFFF otherwise (Learn: unknown or
    on AC);
  - SystemStatusFlag (battery saver) is 0: Linux has no common file for it;
  - when the directory cannot be listed, everything is unknown (255 and
    0xFFFFFFFF).
- kernelbase writes the structure itself from the 12 bytes the bridge gives
  it, so a bad pointer, NULL included, faults in the caller's thread, as
  Windows' kernel32 writes the fields itself; NULL was not observed natively.
- The values depend on the host, so `k32_power` checks only their
  consistency and prints none.

**Rules out.** A success stub for either function; a process-wide execution
state; inhibiting the screen saver for ES_SYSTEM_REQUIRED alone; a D-Bus
client for logind; reopening ntdll's power calls for this.
