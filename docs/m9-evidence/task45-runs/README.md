# M9 Task 45 slice 2: target runs in an owned headless sway

Runs of `cargo xtask targets run` on 2026-12-06 (UTC) with the sway backend
(D733) and the D732 case files. Host: Arch Linux (CachyOS kernel 7.3.6),
sway 1.12 (`sway 1:1.12-4.1`, headless backend, pixman renderer, one
1280x800 output), wtype 0.4 (`wtype 0.4-2.4`), grim 1.5.0 (`grim 1.5.0-2.1`),
GE-Proton 11-7 (D101). Revision `fef8f812` with this slice's working tree
(each `metadata.json` records the revision, the worktree diff's hash, the
tools' paths, hashes and packages, the sway configuration and the Wayland
globals; sway 1.12 offers `ext_foreign_toplevel_list_v1`,
`zwp_virtual_keyboard_manager_v1`, `zwlr_virtual_pointer_manager_v1` and
`zwlr_screencopy_manager_v1`).

Each folder `<target>/<run>/` holds that run's `metadata.json` and
`result.json`, copied unedited from `target/targets-run/<target>/<run>/`.
Runs listed without a folder were made too but not copied (same case and
verdict as a copied one, or superseded). `experiments/` holds the
experiment case files (`--case-file`) and the keyboard trace.

## Proton reference (each from fresh staging)

| Target | Run | Verdict | Key lines |
|---|---|---|---|
| chocolate-doom | `20261206T231326Z-proton` | pass | `timed 7117 gametics in 244 realtics (1020.881165 fps)`; exit 255 |
| chocolate-doom | `20261206T231337Z-proton` | pass | `timed 7117 gametics in 242 realtics (1029.318237 fps)`; exit 255 |
| chocolate-doom | `20261206T224331Z-proton`, `…224343Z-proton` (not copied) | pass | 7117 gametics in 243 and 245 realtics; exit 255 |
| sumatrapdf `bench` | `20261206T231610Z-proton`, `20261206T231614Z-proton` (`--run bench`) | pass | `page count: 3`, 3 `pageload`, 3 `pagerender`, `Finished (in 9.xx ms): fixture-a.pdf`; exit 1 |
| sumatrapdf (both runs) | `20261206T230243Z-proton`, `20261206T230447Z-proton` | fail | `bench` passes; `gui` times out at 120 s: `PageNo = 3` missing (A stays at page 2), Ctrl+Q has no effect; the second instance exits 1 in 382 and 392 ms; both files are in `FileStates` |
| openttd | `20261206T231359Z-proton`, `20261206T231505Z-proton` | pass | `openttd-end.log` equals `expected-end.log` (304 bytes: `Date: 1950-01-01`, the scheduled `scripts/month.scr`, `Date: 1950-02-01`, `Map successfully saved to 'end.sav'.`); `save/end.sav` starts with `OTTX`; exit 0 |
| openttd | `20261206T230651Z-proton`, `…230756Z-proton` (not copied) | pass | the same, on the final case before the runner's last fixes |
| openttd | `20261206T224102Z-proton`, `…224210Z-proton` (not copied) | pass | before `file-same` was added; their logs became `expected-end.log`, and their `end.sav` files were byte-identical (sha256 `904d872c…6932`) |
| notepad-plus-plus | `20261206T225837Z-proton`, `20261206T230041Z-proton` | fail | timeout at 120 s; `fixture-a.txt` unchanged (68 bytes, expected 76); the second instance exits 0 in 382 ms; `session.xml` lists A and B |

The OpenTTD fixture save was made by the game itself:
`openttd/20261206T224038Z-proton` (experiment, `tests/targets/openttd/make-fixture.txt`):
seed 20261206, 1950-01-01, `save/fixture.sav` 14,224 bytes, sha256
`9166a41c7a48cabeb5168a3d567858588d1418e18b0e3ee14cbfd5da920b6262`.

## Deliberately wrong end states (Proton, experiments)

| Target | Run | Wrong expectation | Result |
|---|---|---|---|
| chocolate-doom | `20261206T230917Z-proton` | `timed 7118 gametics …` (`experiments/wrong-doom.txt`) | fail: no matching line |
| sumatrapdf | `20261206T230929Z-proton` (`--run bench`) | `page count: 4` (`experiments/wrong-sumatra.txt`) | fail: no matching line |
| openttd | `20261206T230932Z-proton` | `Date: 1950-03-01` (`experiments/wrong-openttd.txt`) | fail: no matching line |

The unit tests (`xtask/src/target_run.rs`) also check that each kind of
wrong expectation fails, that a missing tool makes a run `not-run`, and
that leftovers fail a run.

## Keys do not reach Windows programs through wtype (open)

Resolved in slice 3 by D734 (xtask's own virtual keyboard); see the
slice 3 section below.

Both GUI runs with keys fail under Proton for one reason. wtype builds its
own keymap and gives the keysyms it types keycodes counting from evdev
code 1. A client that takes the scan code from the keycode then gets other
keys. With `WAYLAND_DEBUG=1`
(`sumatrapdf/20261206T225535Z-proton`, `experiments/sumatra-gui-wayland-debug*.txt`):

- the seat had keyboard and pointer only while held (`capabilities(3)`);
  the program bound `wl_keyboard`, had keyboard focus (`enter`), and
  received wtype's keymaps;
- PgDn (`wtype -k Next`) arrived as `key(…, 1, 1)`, evdev code 1 (Esc); a
  real keyboard sends 109;
- Ctrl+Q arrived as Control plus code 1, not 16 (Q).

SumatraPDF stayed on page 2 and did not quit. Notepad++ typed and saved
nothing. Windows programs see scan codes. Wine (by this behaviour) and
minwine (D407, through SDL3) both derive them from the keycode, so key
steps need a keyboard whose keymap uses real evdev codes. That needs a
decision amending D733: proposed, not recorded.

Two runner fixes came out of the same runs:

- the headless seat has no devices, and a client binds `wl_keyboard` or
  `wl_pointer` only once the seat has one, so a run holds an idle `wtype`
  (keyboard) and a virtual pointer while it runs;
- a click works: `sumatrapdf/20261206T225032Z-proton` clicked the toolbar's
  previous-page button at (175, 51) with `swaymsg seat seat0 cursor
  set|press|release` and went from page 2 to page 1 (its captures showed
  it); its key step in the same run had no effect.

## minwine (once each; where each stops: Task 46)

| Target | Run | Verdict | Stop |
|---|---|---|---|
| chocolate-doom | `20261206T231041Z-minwine` | fail, exit 1 | `chocolate-doom.exe: dsound.dll not found` (imported by the bundled `libfluidsynth-3.dll`; the bundled DLLs also import `ws2_32`, `setupapi` and `iphlpapi`, which system32 lacks) |
| sumatrapdf | `20261206T231906Z-minwine` | fail, exit 1 (both runs) | `SumatraPDF-3.6.1-64.exe: winspool.drv not found`; `comdlg32` and `crypt32` are missing too |
| openttd | `20261206T231114Z-minwine` | fail, exit 1 | `openttd.exe: opengl32.dll not found`; `usp10`, `winhttp` and `ws2_32` are missing too |
| notepad-plus-plus | `20261206T231908Z-minwine` | fail, exit 1 | `notepad++.exe: wintrust.dll not found`; `comdlg32`, `crypt32`, `msimg32`, `sensapi` and `wininet` are missing too |

The loader stops at the first missing DLL. The other missing DLLs come from
comparing each executable's import table (the manifest's `imports`) with
`target/guest/system32`. Earlier minwine runs `sumatrapdf/20261206T231043Z`,
`notepad-plus-plus/20261206T231114Z` and `…231745Z`/`…231816Z` (not copied)
stopped the same way, before the runner kept a finished program's own
status.

## Cleanup

After the runs: no sway, wtype, wineserver or marked process
(`MINWINE_TARGET_RUN`) was left, no `/tmp/minwine-target-*` directory, and
`/tmp/.X11-unix` held only the session's own `X0` and `X1`. Each Proton
run used to leave its wineserver directory
`/tmp/.wine-<uid>/server-<dev>-<inode>` (only a `lock` file); the runner
now removes its own prefix's directory after stopping the server (two
Doom runs, `231326Z` and `231337Z`, left none), and the 26 such
directories that slice 1's and this slice's earlier target runs had left
were removed by hand.

`cargo xtask m9-check --profile nested-wayland --start-compositor` with
cosmic-comp started `--no-xwayland`: 27 pass and 4 fail (`cc_ordinals`,
`dwm_attrs` and `ux_theme`: HRESULTs caught by the absolute-value check;
`m9_focus`: probe `act-show-a-trace`). The same four, started without
`--no-xwayland`, failed identically, and that start left
`/tmp/.X11-unix/X2` and `/tmp/.X2-lock` behind (removed); with
`--no-xwayland` nothing was left.

## Slice 3: keys through xtask's own virtual keyboard (D734)

Runs on 2026-12-06 (UTC) after D734, `docs/decisions/D734-m9-task-45-keys-through-xtask-s-own-virtual-keyboard-with-a-real-keymap-rustix-in-xtask-sumatrapdf-s-second-instance-exits-1.md`. Same host, sway, grim and
GE-Proton 11-7 as above; wtype is no longer used (the `tools` list in
`metadata.json` holds swaymsg and grim only). Revision `f39a4a02` with this
slice's working tree. `key` and `text` steps go through
`xtask/src/wayland.rs`'s `Keyboard`: a `zwp_virtual_keyboard_v1` on sway's
seat, created before the program starts and held to the end, with a US
keymap whose keycodes are the evdev codes plus 8 (`experiments/keymap.xkb`,
sha256 `42d7a36c…3d2b`, also recorded as `keyboard.keymap_sha256` in each
`metadata.json`), uploaded as a sealed memfd with `SCM_RIGHTS` (rustix,
D734). Each key step's events are in `result.json` and the run's
`input.log` (`+109 -109`: evdev 109 pressed and released; `m4`: the
depressed modifiers, Control).

### The keycodes the program receives

`sumatrapdf/20261206T233302Z-proton` (experiment
`experiments/sumatra-gui-keyboard-debug.txt`: the case's `gui` run with
`WAYLAND_DEBUG=1`; verdict pass). SumatraPDF's own trace,
`experiments/sumatra-gui-keyboard-trace.txt` (its `wl_seat` and
`wl_keyboard` events), with the runner's log
`experiments/sumatra-gui-keyboard-input.log`:

```
wl_seat#22.capabilities(2)
wl_keyboard#25.keymap(1, fd 20, 7331)
wl_keyboard#25.enter(5, wl_surface#3, array[0])
wl_keyboard#25.key(7, 744, 109, 1)        PgDn (key Next)
wl_keyboard#25.key(8, 759, 109, 0)
wl_keyboard#25.key(10, 2774, 29, 1)       Ctrl (key ctrl+q)
wl_keyboard#25.modifiers(11, 4, 0, 0, 0)  depressed = Control
wl_keyboard#25.key(12, 2804, 16, 1)       Q; the program quits
wl_keyboard#25.leave(14, nil)
```

`wl_keyboard.key` carries the evdev code: PgDn arrives as 109, which is
keycode 117 (109 + 8) in the keymap, and Ctrl+Q as 16, keycode 24, with
the Control mask (4) depressed. Slice 2's wtype sent both as code 1. The
keymap the client gets (7,331 bytes) is sway's re-serialization of the
uploaded one (7,865 bytes with its NUL): wlroots compiles the uploaded
text with libxkbcommon and sends its own serialization. The keymap
compiles with `xkbcli compile-keymap --format 1` (libxkbcommon 1.13.2)
without warnings and keeps `<K109> = 117` and `<K16> = 24`
(`wayland::tests::the_keymap_compiles_with_xkbcli_when_present`).

### Proton reference (each from fresh staging)

| Target | Run | Verdict | Key lines |
|---|---|---|---|
| sumatrapdf (both runs) | `20261206T233323Z-proton` | pass | `bench`: `page count: 3`, 3 `pageload`, 3 `pagerender`, `Finished (in 9.25 ms): fixture-a.pdf`, exit 1. `gui`: PgDn then Ctrl+Q; the second instance exits 1 after 392 ms (D734); `SumatraPDF-settings.txt` lists `fixture-a.pdf` and `fixture-b.pdf` and `PageNo = 3`; exit 0 |
| sumatrapdf (both runs) | `20261206T233329Z-proton` | pass | the same; second instance exits 1 after 392 ms |
| notepad-plus-plus | `20261206T233338Z-proton` | pass | Ctrl+Home, `minwine-` typed, Ctrl+S, Ctrl+F `fixture` Return Escape, second instance, Alt+F4: `fixture-a.txt` equals `expected-a.txt` (76 bytes); the second instance exits 0 after 372 ms; `session.xml` lists A (`startPos="23" endPos="30"`: the found `fixture`) and B; exit 0 |
| notepad-plus-plus | `20261206T233345Z-proton` | pass | the same; second instance exits 0 after 371 ms |
| chocolate-doom | `20261206T233414Z-proton` | pass | `timed 7117 gametics in 245 realtics (1016.714294 fps)`; exit 255 (no regression) |
| sumatrapdf `bench` | `20261206T233426Z-proton` (`--run bench`, not copied) | pass | as above (no regression) |
| openttd | `20261206T233429Z-proton` | pass | `openttd-end.log` equals `expected-end.log` (304 bytes); `save/end.sav` starts with `OTTX`; exit 0 (no regression) |

### Deliberately wrong end states (Proton, experiments)

| Target | Run | Wrong expectation | Result |
|---|---|---|---|
| sumatrapdf `gui` | `20261206T233359Z-proton` (`--run gui`) | `PageNo = 4` (`experiments/wrong-sumatra-gui.txt`) | fail: no matching line; every other check held |
| notepad-plus-plus | `20261206T233405Z-proton` | `fixture-a.txt` starting `minwine-minwine-minwine` (`experiments/wrong-notepad-plus-plus.txt`) | fail: no matching line; every other check held |

### minwine (once each; where each stops: Task 46)

| Target | Run | Verdict | Stop |
|---|---|---|---|
| chocolate-doom | `20261206T233537Z-minwine` | fail, exit 1 | `chocolate-doom.exe: dsound.dll not found` |
| sumatrapdf | `20261206T233538Z-minwine` | fail, exit 1 (both runs; `gui` ends before its window) | `SumatraPDF-3.6.1-64.exe: winspool.drv not found` |
| notepad-plus-plus | `20261206T233540Z-minwine` | fail, exit 1 (ends before its window) | `notepad++.exe: wintrust.dll not found` |
| openttd | `20261206T233542Z-minwine` | fail, exit 1 | `openttd.exe: opengl32.dll not found` |

The same stops as slice 2; none was worked on here.

### Cleanup

After the runs no sway, wineserver, program or marked process was left,
no `/tmp/minwine-target-*` directory, and `/tmp/.wine-1000` held the same
eight `server-*` directories as before the first run of this slice (none
of them from these runs). The Proton prefixes, app and engine directories
were removed by the runner (no `--keep`).
