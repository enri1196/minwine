# D1019. A topmost monitor-sized window is fullscreen, and Steam's virtual gamepad info reaches SDL

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A visible top-level window whose window rectangle equals a monitor's and
which is `WS_EX_TOPMOST` goes fullscreen on that monitor, even when it keeps
`WS_CAPTION`/`WS_THICKFRAME`; D342/D824 required a borderless window. And the
Steam compatibility-tool entry copies `SteamVirtualGamepadInfo_Proton` to
`SteamVirtualGamepadInfo` when the latter is unset, as Proton's script does,
so SDL pairs Steam's virtual gamepad with the controller it stands for.

Context: the user reported on 2026-12-20 that God of War Ragnarök stayed
windowed with fullscreen selected, and that the Steam Controller's two sticks
both moved the camera. The window trace (run fr59) shows the game keeping
`WS_OVERLAPPEDWINDOW` and asking for (0,0,1920,1080) with `WS_EX_TOPMOST`
and no DXGI SetFullscreenState; minwine kept a decorated 1904x1041 window.
With the change (run fr60) the window commits fullscreen and the menu fills
the screen. Whether Windows' compositor treats such a window as fullscreen is
inferred, not observed natively.

For the pad, a probe through XInput showed SDL opening the physical
controller (28de:1304) beside a DualSense when Steam's variables were
missing, with the left and right Y axes moving together. With Steam's
variables and `SteamVirtualGamepadInfo` it sees only the virtual pad,
reported as the controller (28de:1302).

This rules out treating every captioned window that covers a monitor as
fullscreen: a window that is not topmost keeps its frame.
