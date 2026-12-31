# Tasks: our own Wayland windows, SDL3 for gamepads only

- **Written:** 2026-12-30, from `docs/plans/wayland-without-sdl.md` (the plan), on top of `eec17b5a`.
- **Asked by the user (2026-12-30):** a series of small tasks, done one after the other, until the plan's
  goal is reached.
- **Status:** T01 to T34 are done. Next: **T35**.

## How to use this list

- **In order, one at a time.** Each task is its own commits on `feat/wayland-windowing`. The branch is merged
  once, at the end (the user, 2026-12-30); `typed/guest-dlls` is merged into it often.
- **Games keep working.** SDL stays the default until T36. Until then a new part runs only with the setting
  of T08.
- **A task is done when** its "done when" holds, its tests are in, and `cargo xtask ci` has passed once at the
  end (`CLAUDE.md`). Its row then gets **[DONE]** and the commit.
- **"Both"** means that a case passes with SDL and with our backend.
- **Too big?** A task that does not fit one readable change is split here first (T20a, T20b).
- **Decisions.** The letters are those of the plan's section 10. A decision is recorded in the task named here,
  with the next free number.
- **You** marks what needs the user's machine or hands.

## Step 1: measure what we have

| | task | done when |
|---|---|---|
| **T01** **[DONE]** f6e53aca | **Cost of an idle window.** `cargo xtask idle-window` counts wakeups per second and CPU time, with and without a pad. Also `startup-entry`, `gdi-window-present`, `peek-message-empty`, and even frames with `m10_gl_swap_interval_lavapipe`. | the SDL numbers are filed in `docs/m11-evidence/own-wayland/t01-sdl-baseline/` |
| **T02** **[DONE]** 7ef1cf7a | **Input delay.** `cargo xtask input-delay`: sway's virtual keyboard and pointer send at a known time; `input_delay.exe` notes when `GetMessage` and raw input return it. | two runs agree, and are filed in `docs/m11-evidence/own-wayland/t02-sdl-input-delay/` |
| **T03** **[DONE]** 48d51071 | **What each compositor offers.** `cargo xtask wayland-globals`, run on KWin, Mutter, sway, COSMIC and gamescope, the last with input and menus. | the lists are filed in `docs/m11-evidence/own-wayland/t03-compositor-protocols/`, and the plan's table agrees |
| **T04** **[DONE]** 88a26c49 | **A scripted desktop** ("the script" below). `cargo xtask scripted-desktop`: on a private sway it presses keys, moves and clicks the mouse, turns the wheel, opens menus and copies text, and `scripted_desktop.exe` prints what it got. | it passes with SDL, three rounds, filed in `docs/m11-evidence/own-wayland/t04-scripted-desktop/` |

## Step 2: our own names

Nothing changes for programs. Each task is checked with the existing cases and one game.

| | task | where | done when |
|---|---|---|---|
| **T05** **[DONE]** 074b5ce8 | **Events and monitors.** `WindowEvent`, `DisplayInfo`, `WsiSize`, `Presented` and the fixed-point unit leave `sys::sdl` for `sys::window`. | `crates/sys/src/sdl.rs`, `crates/platform/src/video.rs`, `crates/runtime` | the runtime names nothing of `sys::sdl` for events or monitors |
| **T06** **[DONE]** 073e55b2 | **Keys.** The keymap and the lock bits get our own meaning instead of SDL's key codes. SDL's backend translates. | `crates/keyboard/src/keymap.rs`, `sdl.rs` `keymap` | `m9_keyboard` and the keyboard crate's tests give the results of before (`m9_keyboard` already failed under the headless sway of the cloud machine) |
| **T07** **[DONE]** 1a9bd38d | **Cursors.** Named shapes replace SDL's cursor numbers. | `crates/runtime/src/cursor.rs`, `Command::Cursor` | `m9_focus` gives the results of before (it already failed there too) |

## Step 3: a window of our own

| | task | done when |
|---|---|---|
| **T08** **[DONE]** 5f7b7f77 | **The second backend, empty.** A setting chooses it. It connects, lists the protocols and names what is missing. Every window command answers "not built yet". `m9-check` can run a case with it. Pads and sound work as before. Records **A, B, C**; adds `wayland-protocols`. | it connects under sway and reports the list; without the setting nothing changes |
| **T09** **[DONE]** 29faae6e | **Monitors.** Position, size, scale, refresh rate, names, plugging in and out. | `Command::Displays` gives the same list as SDL under sway with one and two outputs, scaled and not |
| **T10** **[DONE]** a6420935 | **The window's state machine.** Configure, acknowledge, resize, hide and show, as plain Rust without a compositor. | tests replay recorded sequences, among them those behind D1089, D1100, D1101 and D1105 |
| **T11** **[DONE]** 09c9f393 | **The first window.** Create, show, hide, resize, close, title, app id and destroy, with GDI frames through today's `wl_shm` presenter. On gamescope each frame gets a new `wl_buffer` (T03). | `m9_gdi` and the window parts of `m9_window` pass on both |
| **T12** **[DONE]** 7cdbdec2 | **Scale.** Fractional scale with `viewporter`, else the whole-number scale. | `m9_dpi` passes on both at scale 1, 1.25 and 2 (2 on a 3840x2160 output: a 1920x1080 one is too small for the case, on SDL's windows too) |
| **T13** **[DONE]** eb6af3b5 | **Vulkan and OpenGL.** The window's surface goes to the driver as today, with today's frame pacing. | `m10_vulkan_window`, `m10_vulkan_fifo_hidden`, `m10_gl_window`, `m11_gdi_vulkan_handover` and `m11_vulkan_shared_window` pass on both |

## Step 4: keyboard, mouse, cursors

| | task | done when |
|---|---|---|
| **T14** **[DONE]** 9560913a | **Keys and focus.** Focus in and out, key down and up, our own repeat at the compositor's rate, keys released when focus goes. Adds `xkbcommon-dl`. | `m9_keyboard` runs, and the script's keys, repeat and focus changes match SDL's |
| **T15** **[DONE]** fd0611b7 | **Layouts.** Match the keymap to our tables, layout changes, lock keys, dead keys and compose for other layouts. Records **D**. | `m9_keyboard` gives the same on both (it passes on neither in a headless sway; a real desktop runs it at T35), and in the script a German and a French keymap type the right characters |
| **T16** **[DONE]** 5b006a19 | **Mouse.** Motion, buttons, wheel, enter and leave. | the script's motion, buttons, double click and wheel match SDL's (clicks in a menu wait for T22) |
| **T17** **[DONE]** 28872b52 | **Cursors.** Named shapes, a program's own images, hidden, and the cursor theme where named shapes are missing. Adds `xcursor`. | the cursor lines of `m9_focus` pass on both, and screenshots under sway show the right cursor, also with `cursor-shape` turned off |
| **T18** **[DONE]** 58cb3dbd | **Touch and pen** as mouse events, as today. | a scripted test passes. **You:** a touch screen or pen, if there is one |

After T18, Notepad++ can be used with our backend.

## Step 5: window states

| | task | done when |
|---|---|---|
| **T19** **[DONE]** 9aec3b82 | **Minimize, maximize, restore,** and the compositor's title bar on or off. | the state lines of `m9_dpi` and `m9_focus` pass on both |
| **T20** **[DONE]** 675dc056 | **Fullscreen** on the right monitor, and back. | a borderless and a topmost window (D824, D1019) go fullscreen and return on both, 100 times in a row with Vulkan drawing |
| **T21** **[DONE]** aa60ed14 | **Smaller modes.** The picture scaled to the output, with the black bars of D1228. | `m11_d3d9_fullscreen` passes on both, under sway and COSMIC |
| **T22** **[DONE]** 1287a40a | **Menus and tooltips** as popups, also over a fullscreen game. | the script opens nested menus and picks an entry on both, and SumatraPDF's menus open at the right place |
| **T23** **[DONE]** 8e8912ee | **Opacity, icon, screen saver.** | `m9_shape` passes on both; the icon shows where the compositor takes it |
| **T24** **[DONE]** 9b06e200 | **Our title bar, drawn.** Caption and buttons where the compositor draws none. Records **F**. | with `xdg-decoration` turned off, a window shows it at scale 1 and 1.5, and the client keeps its size |
| **T25** **[DONE]** 51c64360 | **Our title bar, used.** Move, resize edges, close, maximize, minimize, double click. | a scripted mouse does each of them. **You:** once on GNOME |
| **T26** **[DONE]** f5250499 | **Trial: games on a child surface,** as Wine does it. Under gamescope 3.17.1 too. | frame times and the hide, show and fullscreen loops are compared with T13's way. **The user chose** the window's own surface (2026-12-31), so D754 stays |

After T26, OpenTTD and Chocolate Doom run with our backend.

## Step 6: mouse for games

| | task | done when |
|---|---|---|
| **T27** **[DONE]** ca55e42d | **Confine and move the pointer.** `ClipCursor` and `SetCursorPos`, with `pointer-warp` and without it. | the clip and position lines of `m9_mouse_raw` pass on both, and in the script the pointer cannot leave the rectangle |
| **T28** **[DONE]** 4f662114 | **Relative mouse.** Lock, relative motion, and the pointer back in its place at the end. | all of `m9_mouse_raw` passes on both, the script's relative motion matches SDL's, and Chocolate Doom looks around with the mouse (D1653). **You:** God of War (2018) once |

## Step 7: the rest, and sleeping

| | task | done when |
|---|---|---|
| **T29** **[DONE]** 08fd6f08 | **Clipboard,** both ways, without blocking the main thread. | the script copies and pastes with another Wayland program on both; a program that never answers does not freeze ours |
| **T30** **[DONE]** eca5de6d | **Input methods** through `text-input-v3`. Records **E**. | a scripted composition passes. **You:** one real input method |
| **T31** **[DONE]** 24b1d9ae | **Activation.** Raise, ask for attention, and the start-up token. | the activation lines of `m9_focus` pass on both |
| **T32** **[DONE]** 2d4d7991 | **Sleep until something happens.** A small thread reads the connection and wakes the main loop. Sound and late frames get wake-ups of their own. Records **G**. | T01 and T02 are measured again with our backend; an idle window without a pad does not poll |

## Step 8: our backend becomes the default

| | task | done when |
|---|---|---|
| **T33** **[DONE]** 14ce6c5b | **Every window case on both, in CI.** | CI runs the list with each backend, and no case is left out without a reason |
| **T34** **[DONE]** 36b0e96c | **Compare the numbers** of the plan's section 8, old and new runs interleaved. | no number is worse, or the user accepts it |
| **T35** | **Real desktops. You:** the plan's checklist on KDE, GNOME and COSMIC, one run on NVIDIA if possible, and nested gamescope. | the results are filed and every fault is fixed or listed |
| **T36** | **Switch the default.** SDL's windows stay behind the setting. **The task with the most risk.** | the five target programs and games pass with the default. **The user says when** |

## Step 9: SDL's windows go

T37 starts only after the user has played with the new default for a while and agrees.

| | task | done when |
|---|---|---|
| **T37** | **Remove the code:** SDL's window backend, the setting and what only they used. | nothing calls SDL's video, and every case passes |
| **T38** | **Build SDL without video.** Both patches, libdecor and the packages for them go from the build, the doctor, CI and the documents. Records the build half of **H**. | `sdl-build` has `SDL_VIDEO=OFF`; pads and `faudio-tests` still work |

## Step 10: gamepads on their own thread

| | task | done when |
|---|---|---|
| **T39** | **The gamepad thread.** Every SDL call moves to it, and the main loop no longer wakes for pads. Records the rest of **H**. | `m9_xinput_scripted` and `m9_dinput_scripted` pass. **You:** a real pad, with hotplug and rumble |

When T39 is done, the plan's goal is reached. Drag and drop with other programs, a clipboard without focus
and popup grabs can then be planned on their own.
