# Plan: our own Wayland windows, SDL3 for gamepads only

- **Written:** 2026-12-30, on top of `eec17b5a` (highest decision D1645).
- **Asked by the user (2026-12-30):** minwine owns its Wayland connection and creates its own windows.
  SDL3 stays for gamepads and joysticks only. No Wine code, Wayland only, no X11.
- **Status:** the user called the plan sound (2026-12-30) and made the two choices of section 9. No code
  is written. Each decision of section 10 is recorded with the task that first builds it.
- **Tasks:** `docs/plans/wayland-without-sdl-tasks.md` cuts the steps of section 6 into small tasks.

## 1. Goal

| | windows, keyboard, mouse, clipboard | gamepads | GDI, Vulkan and OpenGL frames |
|---|---|---|---|
| today | SDL3 on SDL's connection | SDL3 | ours, on SDL's `wl_surface` |
| after | ours, on our connection | SDL3, on a thread of its own | ours, unchanged |

The seam exists already. Everything above `crates/platform` talks to windows through the `Backend` trait
(`crates/platform/src/service.rs:360`), the commands of `platform::video::Command`
(`crates/platform/src/video.rs:9`) and the `WindowEvent`s that come back (`crates/sys/src/sdl.rs:1598`).
A second backend with the same commands and events can grow beside SDL's.

### Not in this plan

Drag and drop with other programs, a clipboard that works without focus, HDR, and closing menus with a
popup grab. SDL does not give us these today. They become possible afterwards, each as its own task.

## 2. Can SDL keep the keyboard and the mouse?

**It can, but the recommendation is no.** SDL 3.4.20 was read for this, not run.

How it would work: minwine hands SDL its `wl_display`
(`SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER`, before video starts) and each surface
(`SDL_PROP_WINDOW_CREATE_WAYLAND_WL_SURFACE_POINTER`). SDL then finds our surface when an event names
it, and delivers keyboard and pointer events for it.

Why not:

- **SDL's whole video part must still run,** with its own seat, clipboard and polling. SDL would not
  become the gamepad library this plan is about.
- **The input serials stay inside SDL.** The compositor wants the serial of the last click or key for
  the clipboard, the cursor, activation, and for moving or resizing a window. We would need our own
  `wl_seat` anyway.
- **Two owners of the cursor.** SDL sets a cursor itself when the pointer enters a surface.
- **External windows are second class.** Most of SDL's window calls do nothing on them, and SDL must be
  told each new size and each popup.

So minwine binds `wl_seat` itself.

## 3. What SDL does today, and what replaces it

Methods are those of `sys::sdl::Owner` in `crates/sys/src/sdl.rs`. Callers are in `crates/runtime/src`.

| job | where | replacement |
|---|---|---|
| Connection, start | `initialize_video` :198, `wayland_display` :1179 ← `wsi.rs` :419 | our own `wayland-client` connection. The display pointer goes to Vulkan as today |
| Top-level windows | `create_window` :248, `show_window` :324, `destroy_window` :1060 ← `windows.rs`, `geometry.rs`, `shape.rs` | `wl_surface`, `xdg_surface`, `xdg_toplevel` and our own configure and ack state machine |
| Title, app id, icon | `set_title` :766, `set_identity` :701, `set_window_icon` :722 ← `windows.rs` :2786, :665, :734 | `xdg_toplevel` requests; `xdg-toplevel-icon` |
| Title bar and border | `set_bordered` :903 ← `geometry.rs` :2316 | `xdg-decoration`. On GNOME our own title bar (section 9), where SDL uses libdecor |
| Opacity | `set_opacity` :362 ← `shape.rs` :287 | `alpha-modifier` |
| Minimize, maximize, restore | `set_state` :910, `window_state` :924, `window_place` :936 ← `geometry.rs` | `xdg_toplevel` requests and the states of its configure |
| Popups (menus, tooltips) | `create_popup` :282 ← `windows.rs` :621, :1205, :1310 | `xdg_popup` with `xdg_positioner`. Menus still close when focus goes (D370) |
| Resizing | `set_size` :463 ← `geometry.rs`; size events in `pump` :1198 | configure, `set_window_geometry`, viewport |
| Fullscreen, smaller modes | `set_fullscreen` :787, `fullscreen_mode` :1729, `place_picture` :873 ← `geometry.rs` :2322 | `set_fullscreen` on an output and a `wp_viewport`. The black surface of D1228 (`bars.rs`) stays |
| Scaling | the high-density flag and window scale inside SDL (D340) | `fractional-scale` and `viewporter`; else the output's whole-number scale |
| Monitors | `displays` :965, `window_refresh` :952 ← `geometry.rs` :790 | `wl_output` and `xdg-output`. KWin's order (D1035) and the RandR question to Xwayland (D950) stay as they are. SDL also asks GNOME over D-Bus which monitor is the primary; there we use XWayland's answer, or a guess |
| Keyboard, layouts | `pump` :1225 to :1274, `keymap` :1575, `crates/keyboard/src/keymap.rs` | `wl_keyboard` and libxkbcommon. Key repeat becomes ours, with the compositor's rate |
| Dead keys and compose | SDL's text, for layouts without our own table (D407, D413, D419) | libxkbcommon's compose tables |
| Input methods | `text_input` :499, `text_area` :512, `clear_composition` :520 ← `imm.rs` | `text-input-v3`. SDL's second way over D-Bus goes (section 7) |
| Focus, activation | `raise_window` :478, `flash_window` :488 ← `focus.rs` | `xdg-activation`, with the start-up token |
| Mouse, wheel, touch, pen | `pointer_event` :1396 | `wl_pointer`, `wl_touch`, `tablet-v2`, turned into the mouse events of today (D429) |
| Relative mouse | `relative_mouse` :638 ← `mouse.rs` :184, :269 | `pointer-constraints` (lock) and `relative-pointer` |
| Confinement | `mouse_rect` :611 ← `mouse.rs` :258, :261 | `pointer-constraints` (confine to a region) |
| Moving the pointer | `warp_mouse` :600 ← `mouse.rs` :191, :276 | `pointer-warp`; without it, lock, position hint, unlock, as SDL does |
| Cursors | `set_cursor` :531, `show_cursor` :586, `free_cursor` :645 ← `cursor.rs` | `cursor-shape`, else the cursor theme; own images in `wl_shm` |
| Clipboard | `offer_clipboard` :656, `clipboard_data` :683 ← `clipboard.rs` | `wl_data_device`. A read no longer blocks the main thread |
| Drag and drop | **not used today.** Drags stay in the process (D373) | nothing changes |
| Screen saver | `set_screen_saver` :622 ← `power.rs` :52 | `idle-inhibit` |
| Vulkan surfaces | `wsi_acquire` :1104, `wsi_size_of` :1140, `wsi_release` :1165 ← `wsi.rs` | the same code with our surface. SDL makes no Vulkan surface today |
| Gamepads, joysticks | `crates/sys/src/sdl/gamepad.rs` | **stays SDL** (section 5) |

**Already ours,** and reused as it is: the `wl_shm` presenter (D1031, D1032, D1034), the pacing of Vulkan
and OpenGL frames (D1089 to D1091, D1099), the present gate and the black bars. They take raw `wl_display`
and `wl_surface` pointers and do not care who made them.

**SDL's shape above `crates/sys`,** which has to go first: key codes and lock bits
(`crates/keyboard/src/keymap.rs`, D413, D419), cursor numbers (`cursor.rs` :15), `FIXED_ONE`, and the
doctor's video probe (`probe_video_wayland`, `sdl.rs` :100).

## 4. Protocols and crates

### Crates

| crate | licence | new? | for |
|---|---|---|---|
| `wayland-client` 0.31.15 (`system`, `dlopen`) | MIT | no (D1032) | the connection |
| `wayland-protocols` 0.32.13 | MIT | **yes** | every protocol below except KWin's own |
| `xkbcommon-dl` 0.4.2 | MIT | **yes** (brings `xkeysym`) | keymaps and compose. It loads libxkbcommon at run time, which SDL does today |
| `xcursor` 0.3.12 | MIT | **yes** | reads the cursor theme where `cursor-shape` is missing |

Versions checked on crates.io on 2026-12-30. No new system library is needed at run time, and libdecor
is no longer used.

Not chosen: `smithay-client-toolkit` 0.21.1. It brings its own window and seat model, and we would work
around it for hidden windows, Vulkan's commits and Windows' focus rules. `xkbcommon` 0.9.0 links the
library, so minwine would not start without it.

### Who offers what

Read from the running compositors (task T03, `docs/m11-evidence/own-wayland/t03-compositor-protocols/`):
KWin 6.8.4, Mutter 51.2, sway 1.12, COSMIC 1.12, gamescope 3.17.4.

| protocol | KDE | GNOME | sway | COSMIC | gamescope | when it is missing |
|---|---|---|---|---|---|---|
| `xdg_wm_base` version | 6 | 7 | 5 | 7 | 3 | version 3 is enough. Newer ones add size bounds and the suspended state |
| `xdg-decoration` | yes | **no** | yes | yes | no | GNOME: our own title bar. gamescope: no title bar is needed |
| `viewporter`, `fractional-scale` | yes | yes | yes | yes | **no** | whole-number scale. A smaller mode has its own size and gamescope scales it |
| `xdg-output` | yes | yes | yes | yes | no | position and size from `wl_output` |
| `wl_subcompositor` | yes | yes | yes | yes | from 3.17.1, above the window only | no black bars |
| `relative-pointer`, `pointer-constraints` | yes | yes | yes | yes | yes | a restriction line; the mouse stays absolute |
| `pointer-warp` | yes | yes | no | yes | no | lock, position hint, unlock |
| `cursor-shape` | yes | yes | yes | yes | no | cursor theme |
| `text-input-v3` | yes | yes | yes | yes | no | no input method; dead keys and compose work |
| `xdg-activation` | yes | yes | yes | yes | no | raising does nothing; a restriction line, as today |
| `idle-inhibit` | yes | yes | yes | yes | no | nothing |
| `alpha-modifier` | yes | no | yes | yes | no | as today (D443) |
| `xdg-toplevel-icon` | yes | no | no | no | no | the desktop entry's icon, as today (D375) |
| `tablet-v2` | yes | yes | yes | yes | no | pen input as the compositor gives it |
| `fifo` | yes | yes | no | no | no | as today (D1089, D1090) |

If `wl_compositor`, `xdg_wm_base`, `wl_shm` or `wl_seat` is missing, video fails visibly. There is no
fallback to X11 or to SDL (D217).

**gamescope** takes Wayland programs only with `--expose-wayland`. Keys, mouse and menus work there with
SDL (T03). A GDI window's picture never changed there, because gamescope reads a `wl_buffer`'s memory once
and minwine reused its buffers. Since T11 each frame has a new `wl_buffer` on gamescope, in SDL's windows and
in ours.

## 5. SDL's gamepads without its video

**It works, and this was run.** The pinned SDL 3.4.20 was built in a scratch folder with
`SDL_VIDEO=OFF`. A small program started `SDL_INIT_GAMEPAD` on a thread that is not the process's main
thread, attached a virtual pad, opened it and got its button event. SDL reported no video, and
`SDL_IsMainThread()` was true on that thread: SDL takes the thread that starts it as its main one. Real
pads, hotplug and rumble were not tried.

- **Thread.** One thread, started with the first gamepad call, makes every SDL call: start, wait, open,
  rumble, stop.
- **Polling stays, but only there.** Without SDL's video, `SDL_WaitEventTimeout` only looks every 1 ms
  [read: `SDL_events.c`]. So the thread waits on our own condition variable, which a rumble request
  signals, and pumps SDL every 4 ms with a pad open, as D454 has it, and less often without one. A
  program that never asks for pads has no such thread.
- **As in Wine.** Its `winebus.sys` runs one loop on one thread, SDL without video, and a 10 ms wait.
- **When.** Only after SDL's video is gone. While both run, SDL wants them on one thread. Until then
  pads stay on the original main thread (D454), with either window backend.
- **What stays:** the mappings (D455), the slots, the virtual pads for tests, Steam's pad information
  (D1019) and the background-events hint. SDL's focus check needs SDL windows, so it no longer matters.
- **What we gain:** opening a slow pad cannot stall windows, and the main thread no longer wakes every
  4 ms for it. The gamepad thread does.

The build turns off `SDL_VIDEO`, and with it Wayland and libdecor. Both patches of the pinned SDL
(D1100, D1105) go. `faudio-tests` keeps the audio part it uses today.

### How Wine separates the two

Read for behaviour in Wine 12.0-rc3 (`4b6832c7`), at the user's request; nothing is copied.

**Wine has the split this plan is for.** `winewayland.drv` owns the connection, windows, keyboard, mouse,
input method and clipboard, and has no SDL in it. SDL2 is used by one module, `winebus.sys`. It is loaded
at run time and started with its gamepad and haptic parts only, never video.

| | Wine | this plan |
|---|---|---|
| Where SDL runs | in a driver host process (`winedevice.exe`), on its own thread. Programs see HID devices | in the program's process, on its own thread (section 5) |
| Beside SDL | udev, with hidraw for chosen pads such as the DualSense; SDL replaces its evdev devices | the same idea: SDL, and hidraw passed through (D940, D943) |
| Reading events | a thread that blocks on the connection. If it is lost, the process ends | the same thread, ringing our main loop (step 7) |
| Sending requests | the thread that owns the window | the main thread only (D231) |
| Configure | noted by the reading thread, handled by the window's thread, acknowledged with the next fitting frame | the same order: apply, then acknowledge with the frame |
| Vulkan and OpenGL frames | on a child surface of the window, which the driver commits alone | on the window's own surface (D754); the child surface is tried in step 5 |
| Title bars | always Windows' own, drawn by Wine. It never asks for `xdg-decoration` | the compositor's, and ours on GNOME |
| Move and resize | `xdg_toplevel.move` and `resize` with the serial of the last press | the same, for our title bar |
| Menus and tooltips | subsurfaces of the owner | `xdg_popup`, as today |
| Layouts | Windows tables built from the compositor's keymap, for any layout | our three native tables, else the keymap's characters |
| Mouse look | lock when the cursor is hidden and clipped; `pointer-warp`, else lock and position hint | the same |

Wine is no model for touch, pen, activation, the screen saver or compose keys: its Wayland driver has none
of them. There SDL's behaviour is the one to compare with. The driver also refuses to start without
`wl_subcompositor` and `viewporter`. Ours must not: gamescope has no `viewporter`.

### How Proton draws in gamescope

It does not use Wayland windows there. Read in gamescope's source and Proton's start scripts, not run:

- Proton's games are **X11 programs** on gamescope's own Xwayland. Gamescope hides `WAYLAND_DISPLAY` unless
  it is started with `--expose-wayland`, and Proton 10 and 11 have no switch for Wine's Wayland driver.
- Gamescope's **Vulkan layer** (`VkLayer_FROG_gamescope_wsi`) runs inside the game. It makes a plain
  top-level `wl_surface` on gamescope's private socket, and Vulkan draws on that.
- One request of gamescope's own protocol, `override_window_content`, says "show this surface in place of
  that X11 window". Frames so skip Xwayland; input still comes through it. No child surface is needed.

What it means for us:

- **Child surfaces work in gamescope from 3.17.1**: `wl_subcompositor` came with its pull request 2307, and
  gamescope draws those above the window. 3.17.0 has none. So the trial of step 5 can include gamescope.
- **The same Vulkan layer takes our native Wayland surface as it is.** It has its own path for one.
- **Steam's gamescope session is a gap we have today, with SDL too.** Steam finds windows to focus among X11
  windows only. A change for Wayland windows (gamescope pull request 2314) was still open when read. With
  Wayland only, a minwine game there depends on that change and on `--expose-wayland`. Nested gamescope on
  a desktop does not.

## 6. Steps

The new backend grows behind a setting. SDL stays the default until step 8, so games run on proven code
until then. The work is merged once, at the end, and the same conformance cases run on both backends.

The other way, replacing SDL part by part in the running path, was rejected. It needs both owners on one
connection, with two seats and two cursors, and more SDL patches that are thrown away at the end.

| step | what | done when |
|---|---|---|
| **1. Measure** | Record section 8's numbers with SDL. Record the protocols each compositor offers. Try gamescope with input. | the numbers and lists are filed as evidence |
| **2. Our own names** | Key codes, lock bits, cursor numbers, events and monitor records move out of `sys::sdl` and lose SDL's shape. SDL's backend translates. | nothing above `crates/platform` names SDL for windows; every case passes unchanged |
| **3. Windows and frames** | Our connection, monitors, scale, top-level windows, close, title. GDI and Vulkan frames through today's presenters. | `m9_window`, the GDI and the Vulkan cases pass on the new backend under sway |
| **4. Keyboard, mouse, cursors** | `wl_seat`, keymaps, repeat, focus, buttons, wheel, touch, pen, cursors. | the keyboard and mouse cases pass on both; Notepad++ can be used |
| **5. Window states** | Fullscreen, smaller modes, black bars, minimize and maximize, popups, title bars, opacity, icons, screen saver. | the geometry, menu and `m11_d3d9_fullscreen` cases pass on both; OpenTTD and Chocolate Doom run |
| **6. Mouse for games** | Relative mode, confinement, warp. | the relative, raw-input and DirectInput cases pass on both; God of War (2018) can be played |
| **7. Clipboard, input methods, activation, waiting** | The three parts, and the main loop sleeps on the connection instead of polling (below). | every GUI case passes on both; idle wakeups are measured |
| **8. New default** | Our backend is the default; SDL's stays behind the setting. Physical runs on KDE, GNOME and COSMIC first. | the target programs and games pass on the three desktops, and no number of section 8 is worse |
| **9. Remove SDL's video** | The SDL window code, its build options, both patches and the setting go. | SDL builds with `SDL_VIDEO=OFF`; the full checks pass |
| **10. Gamepads on their own thread** | Section 5. | the XInput and DirectInput cases pass; one real pad with hotplug and rumble; the main thread no longer polls |

**The most risk is in step 8.** It is the first step players see. What can fail there is mostly built in
step 5: the order of configure, ack, resize, hide and fullscreen while a Vulkan driver commits to the same
surface from another thread. A mistake there is a frozen game or a lost connection, which ends the
program. D1089, D1100, D1105 and D1228 all come from this corner. Three things lower the risk:

- the state machine is plain Rust without a compositor, so tests can replay configure sequences;
- a driver's commit is held back while a maximized or fullscreen size changes hands, as it is while a window is
  hidden or shown (D1089). SDL does not do that: between its two requests a frame of the driver's breaks a rule of
  xdg-shell. No compositor we tried minds; the tests of T10 do;
- each SDL workaround we know of becomes a case before step 5 ends;
- the setting goes back to SDL in one move until step 9.

**A trial in step 5.** Wine gives the driver a child surface, so the driver never commits the window's own
surface. That would remove most of this race. It needs `wl_subcompositor`, which every compositor above has,
gamescope from 3.17.1. A second surface may cost a direct scan-out. Step 5 tries it, measures frame times,
and brings the result to the user before D754 is changed. If it wins, minwine either requires that protocol
or keeps today's way for older gamescopes; that is part of the same choice. *Tried on 2026-12-31:* the frame times were the same, but gamescope held a child
to about 240 frames a second. The user kept the window's own surface
(`docs/m11-evidence/own-wayland/t26-child-surface/`).

**The main loop (step 7).** `Owner::run` (`service.rs` :626) wakes every 8 ms today, or every 4 ms with a
pad open. It must wait for three things at once: the connection, a command, and the debugger's bell,
which is a futex shared between processes (D1326). io_uring can wait for a futex and a file descriptor
together, and minwine already requires it (D218). The simpler way is Wine's: a small thread blocks on the
connection and rings the bell. The plan takes the thread, and io_uring only if the thread costs measurable
delay. Two details matter:

- The presenters and the drivers read the same socket. Whoever sleeps on it must hold libwayland's prepared
  read while it sleeps and never while it works, or an event can wait unseen. D1099 is about the same place.
- Audio records and late GDI frames (D426) also rely on the 8 ms pump. They need a wake-up or a timeout
  of their own.

## 7. What we gain, and what could get worse

**Gains**

- Keys and mouse motion arrive when the compositor sends them. Today they wait up to 8 ms.
- An idle program without a pad sleeps. Today it wakes about 125 times a second.
- The main thread no longer blocks in SDL's waits for a clipboard (up to 5 s) or a window state.
- Both SDL patches go, and with them libdecor and SDL's Wayland code (13,390 lines of C).
- What D376 and D432 list as "Absent (SDL)" can be done later: drag and drop with other programs, popup
  grabs, a clipboard without focus, raw mouse motion outside relative mode, and layout names.

**What could get worse**

| | |
|---|---|
| **Compositor quirks** | SDL has years of workarounds. We meet some of them again, mostly in resizing and fullscreen. |
| **GNOME title bars** | libdecor draws them today. Ours will not look like GNOME's own. |
| **Input methods without `text-input-v3`** | SDL can also reach ibus and fcitx over D-Bus. We would not. Of the five compositors above, only gamescope is affected. |
| **Touch and pen** | Few of us can test them. They get scripted cases only. |
| **NVIDIA** | Explicit sync has bitten before (D949, D1033). It needs a run on such a machine. |
| **Two backends** | From step 3 to step 9 a window change may have to be made twice. |

## 8. How we measure

All numbers are taken before (step 1) and after (steps 7 and 8), with old and new runs interleaved.

| question | measurement |
|---|---|
| Input delay | sway's virtual keyboard and pointer send at a known time; a guest program notes when `GetMessage` and raw input return it. Median and 99th percentile, idle and at full frame rate |
| Idle cost | wakeups per second and CPU time of an idle window, with and without a pad |
| Start | `startup-entry`, and the time to the first frame on screen |
| Frames | `gdi-window-present`, the even frames of `m10_gl_swap_interval`, and the frame times of God of War |
| No regression | `peek-message-empty`, and every GUI conformance case on both backends |
| Correct protocol use | `WAYLAND_DEBUG` streams of the same case on both, filed as in `docs/m11-evidence/shm-presenter/` |
| Real desktops | one physical checklist on KDE, GNOME and COSMIC: resize, fullscreen on the second monitor, Alt+Tab, menus, layouts, input method, mouse look, clipboard both ways, pad hotplug |

A gain is claimed only with these numbers. "Input up to 8 ms sooner" comes from reading the loop, not from
a measurement.

## 9. The user's choices

1. **Title bars on GNOME: our own small title bar** (the user, 2026-12-30). Mutter does not offer
   `xdg-decoration`. We draw the caption, close, maximize, minimize and resize edges in subsurfaces. It
   keeps one path for every window, but does not look like GNOME's own. Rejected: libdecor, which wants
   to create the window itself, and no title bar at all.
2. **Dependencies: the three new crates of section 4** (the user, 2026-12-30). Rejected: copying the XML
   files into the repository and writing the libxkbcommon and cursor-theme code ourselves.

## 10. Proposed decisions

The user called the plan sound on 2026-12-30. Each decision is recorded with the task that builds it: A is
D1647, B is D1648, C is D1649, D is D1650, E is D1654 and F is D1652. G is D1655. H is not recorded yet.

| | proposed decision | touches |
|---|---|---|
| A | minwine owns the Wayland connection, its windows and its input. SDL is used for gamepads only, and SDL's external windows are not used | amends D236 until SDL's windows are removed, then replaces it; amends D217, D220, D228, D231, D337, D376, D432, D1031, D1032 |
| B | The new backend grows behind a setting. SDL is the default until step 8 and is removed in step 9. There is never an automatic fallback | amends D217 |
| C | `wayland-protocols`, `xkbcommon-dl` and `xcursor` are dependencies, pinned exactly (agreed by the user, 2026-12-30) | amends D1032, D1035 |
| D | Keymaps, repeat, dead keys and text come from libxkbcommon | amends D406, D407, D413, D419 |
| E | Input methods use `text-input-v3` only | amends D410, D418 |
| F | minwine draws a small title bar of its own where the compositor draws none (agreed by the user, 2026-12-30) | amends D341, D1228 |
| G (D1655) | The main thread sleeps on the connection, commands and the bell. It does not poll | amends D220, D231, D454, D1326 |
| H | SDL is built without video, and all its calls are on one gamepad thread | amends D225, D454, D497; supersedes D1100 and D1105 |

## 11. What was checked, and how

- **Our code:** through codegraph on `eec17b5a`. Nothing was built and no test was run.
- **SDL 3.4.20:** source of the pinned archive. Only section 5's experiment was run.
- **Wine 12.0-rc3:** `winewayland.drv` (its connection, windows, surfaces, keyboard and mouse) and
  `winebus.sys` were read for behaviour only. Wine was not run.
- **Compositors:** wayland.app's captures and gamescope's source; since T03 the running compositors too.
- **Open:** whether SteamOS starts gamescope with `--expose-wayland`, and how popups look in gamescope (a
  menu's input works there, T03).
- **gamescope and Proton:** `wlserver.cpp` of 3.17.0 to 3.17.2 and of the main branch, the Vulkan layer, and
  the `proton` script of 10.0 and 11.0. Read, not run.
