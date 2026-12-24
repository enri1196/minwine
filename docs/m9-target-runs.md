# M9 target runs: win32-tier candidates

M9 Task 05 (`docs/m9-implementation-tasks.md`), 2026-11-10. This page lists
**candidates** for the first real GUI target programs (plan §5.2, D99). Nothing
here is selected. The user selects two or more; the selection and its exact
scripts are recorded in a D entry, and only then do the chosen entries in
`tests/targets/manifest.txt` become `status = selected`. Running the targets is
Task 45's; closing their blockers is Task 46's.

## How the candidates were found

- Selection rules from plan §5.2: x64 only, no kernel anti-cheat, freely
  obtainable, GUI without 3D (editors, tools, 2D SDL/Win32 games), preferring a
  built-in benchmark or a deterministic demo mode.
- Each binary was downloaded on 2026-11-10 from the official source in the
  table, into a new empty scratch directory outside the repository. Archives
  were unpacked there. **No downloaded program was run.** The PE headers and
  import tables were read with `x86_64-w64-mingw32-objdump -p`; all were
  `PE32+ x86-64 (GUI)`.
- Where upstream publishes checksums they were compared: PuTTY's `sha256sums`
  and Freedoom's `CHECKSUM` match. The other hashes are of the files as
  downloaded.
- Proton results: ProtonDB covers Steam titles only. "not found" means no
  public Proton result was found. No candidate has a pinned-Proton run yet;
  that run (on the pinned GE-Proton, D101) is part of selecting a target.
- No paid or local-only title is listed. Paid titles may be added later as
  `availability = local-only`; they cannot run in CI.

## Candidates

Full records (imports, hashes of the main executables, proposed scripts and end
states) are in `tests/targets/manifest.txt`. `cargo xtask targets` lists them;
`cargo xtask targets --check` validates the file.

| Id | Program, version | Licence | Official source | SHA-256 of the download | Benchmark / deterministic mode | Proton result |
|---|---|---|---|---|---|---|
| `puzzles` | Simon Tatham's Puzzles, Net (`netgame.exe`) 20260923.616da16 | MIT | chiark.greenend.org.uk/~sgtatham/puzzles | `9ec8d4af…3b376d` | fixed game ID on the command line, built-in solver | not found |
| `putty` | PuTTY 0.85 | MIT | the.earth.li/~sgtatham/putty | `d01fdb5a…a26c87` | none; dialog-only script, no network | not found |
| `notepad-plus-plus` | Notepad++ 8.9.9 portable | GPL-3.0-or-later | GitHub releases (notepad-plus-plus) | `96a82169…8761b7` | none | not found |
| `sumatrapdf` | SumatraPDF 3.6.1 portable | GPL-3.0 | sumatrapdfreader.org | `98b33a51…77a544` | `-bench <file>`, `-for-testing` | not found |
| `powder-toy` | The Powder Toy 100.1.400 | GPL-3.0 | GitHub releases (The-Powder-Toy) | `df32b616…bf460c3` | `open <save>` + `disable-network`; no benchmark | a Steam app is native Linux on ProtonDB; no Proton tier |
| `chocolate-doom` | Chocolate Doom 3.1.1 + Freedoom 0.13.0 | GPL-2.0-or-later; BSD-3-Clause | GitHub releases (chocolate-doom, freedoom) | `58c34c61…49581f` | `-timedemo demo1` | not found |
| `openttd` | OpenTTD 15.3 | GPL-2.0-only | cdn.openttd.org | `61c0a6a4…2eeb34c` | none; `-v win32` GDI driver | ProtonDB page for app 1536610 exists, mixed reports, no tier confirmed |
| `winmerge` | WinMerge 2.16.60 portable | GPL-2.0-or-later | GitHub releases (WinMerge) | `be3f850e…342522` | command-line report | not found |

## What each one would exercise, and its risks

- **puzzles**: the smallest and purest Win32/GDI program (user32, gdi32,
  comctl32, comdlg32, the UCRT). Deterministic with a game ID. Best fit for the
  Task 23–27 GUI chain. The collection is served at an unversioned URL, so the
  hash pins one download.
- **putty**: dialogs, tree view, edit controls, IMM, registry for saved
  sessions (Task 19). No network needed when the script ends at Cancel.
- **notepad-plus-plus**: a real editor (Scintilla) with file save effects that
  can be checked byte for byte. Its import set is wide (wininet, wintrust,
  dwmapi, uxtheme, sensapi, msimg32), beyond the M9 ledger.
- **sumatrapdf**: has a built-in benchmark and a test mode, which the plan
  prefers. GDI rendering of a fixture PDF; winspool for printing (not scripted).
- **powder-toy**: a 2D SDL2 game, statically linked. SDL's Windows renderer
  defaults to Direct3D, so a non-3D run needs the software renderer
  (`SDL_RENDER_DRIVER=software`, to be confirmed). Deterministic from a fixture
  save; no built-in benchmark (checked in the v100.1.400 source).
- **chocolate-doom**: deterministic demo playback with a timing result, the
  kind of run plan §5.2 prefers. SDL2, SDL2_mixer and companions are bundled
  DLLs; the same SDL renderer note applies. Not verified: whether Freedoom
  0.13's built-in demos stay in sync under Chocolate Doom.
- **openttd**: a large 2D game. The zip contains no free graphics base set:
  OpenGFX is a separate download, and the game fetches content over the network
  unless provided. Imports opengl32; the script uses the `win32` GDI driver.
- **winmerge**: MFC, gdiplus (untracked in M9), a command-line report whose
  output can be compared with an expected file.

## Grammar of the interfaces (frozen for Task 45)

- `tests/targets/manifest.txt`: stanzas `[id]` + `key = value`; keys and checks
  in `xtask/src/targets.rs`. `status` is `candidate`, `selected` or `rejected`;
  `selected` needs `decision = D<n>` naming a recorded entry, and a pinned hash.
- `cargo xtask targets [--check] [--tier T] [--status S]`: validate, or list.
  `--check` also validates each selected target's case file.

## Running the selected targets (M9 Task 45)

- `tests/targets/<id>/case.txt`: how a selected target is staged and run,
  and its end state; its fixtures sit beside it. Grammar and checks:
  `xtask/src/target_run.rs`. A companion download's hash must already be in
  the manifest entry, so downloads still grow only through D entries.
- `cargo xtask targets fetch <id>...|--all`: download the pinned files into
  `target/targets-cache/<sha256>/`, kept only when the SHA-256 matches; a
  verified file is never fetched again.
- `cargo xtask targets run <id> --engine minwine|proton [--keep]
  [--debug|--release] [--case-file F] [--run R]`: stage from the cache into a fresh
  `target/targets-run/<id>/<UTC time>-<engine>/`, start sway headless in an
  owned runtime directory with an owned configuration (D733: one 1280x800
  output `HEADLESS-1`, the pixman renderer, no bar, wallpaper, idle daemon,
  Xwayland, bindings or borders; `xtask/src/sway.rs`), run each `[run]`
  section with no audio, and write `metadata.json` (with sway's, swaymsg's
  and grim's paths, hashes, versions and packages, the sway configuration,
  the Wayland globals and the virtual keyboard's keymap, `keymap.xkb`, and
  its hash) and `result.json`. sway is stopped
  on every path. `--case-file` runs an experiment, labelled as one.
  `tests/targets/openttd/opengl.txt` is one: OpenTTD drawn with OpenGL (M10).
- The minwine engine is the release build (`target/release/minwine`,
  built by the run) unless `--debug` asks for the debug build; `--release`
  is accepted and changes nothing (D741, the user's call of 2026-12-07).
  `metadata.json` names the profile (`engine.profile`). The guest DLLs are
  whatever `target/guest/system32` holds, hashed in
  `system32.sha256sums`. A release engine run refuses that set unless
  `target/guest/system32.profile`, the marker `cargo xtask guest-dlls`
  writes, says it is a release set and its files still match it (D821);
  build them with `cargo xtask guest-dlls --release`. A `--debug` run
  takes any set. `metadata.json` records the marker's profile, commit and
  set hash (`engine.guest_set`). Chocolate Doom's timedemo, the timed
  target, ends in about 220 realtics with both release builds and 267
  with the debug engine (GE-Proton 11-7: 240 to 250;
  `docs/m9-evidence/task46-doom-perf/`).
- Steps reach that sway only: `key` and `text` through xtask's own
  virtual keyboard (D734; `xtask/src/wayland.rs`), `click` through
  `swaymsg seat seat0 cursor set|press|release`, `capture` through
  `grim -o HEADLESS-1` into the run directory. The virtual keyboard
  (`zwp_virtual_keyboard_manager_v1`) uploads a US keymap whose keycodes
  are the evdev codes plus 8, as a physical keyboard's are, so a program
  gets the scan code Windows would give (PgDn evdev 109, Q evdev 16);
  modifiers go down as keys and as the depressed mask (Shift 1, Control 4,
  Mod1 8, Mod4 64). `text` takes printable ASCII on the US layout, Shift
  where needed. The headless seat has no devices, and a client binds a
  keyboard or pointer only once the seat has one, so a run with key steps
  holds that keyboard and a run with click steps holds a virtual pointer
  (`zwlr_virtual_pointer_manager_v1`, from the same client code) from
  before the program starts until it ends. A run whose steps need a missing tool is `not-run`, naming it, and
  its program is not started; the verdict is then `not-run`, never `pass`.
  `wait-window` uses sway's `ext_foreign_toplevel_list_v1`.
- Slice 2 typed through `wtype`, which gives each keysym a keycode of its
  own keymap counting from evdev code 1: PgDn and Ctrl+Q reached
  SumatraPDF as code 1 (Esc). D734 replaced it with the keyboard above;
  under Proton a `WAYLAND_DEBUG=1` trace shows PgDn arriving as 109 and
  Ctrl+Q as 16 with Control depressed, and the SumatraPDF GUI run and the
  Notepad++ run pass twice each from fresh staging
  (`docs/m9-evidence/task45-runs/README.md`, slice 3).
- `cargo xtask targets fixtures`: write the generated fixtures (the
  SumatraPDF PDFs). OpenTTD's fixture save was made by the game itself:
  `tests/targets/openttd/make-fixture.txt`.
- Runs and their verdicts: `docs/m9-evidence/task45-runs/README.md`.

## Questions for the user

1. Which two or more candidates form the first win32 target set?
2. For each, is the proposed script and end state in the manifest right?
3. Should Proton runs on the pinned GE-Proton be recorded for the chosen ones
   before they are selected (plan §5.2 wants the Proton result in the entry)?
4. Are any paid titles to be listed as `local-only`?
