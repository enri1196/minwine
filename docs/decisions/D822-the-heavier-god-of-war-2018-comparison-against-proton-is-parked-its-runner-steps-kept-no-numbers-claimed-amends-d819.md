# D822. The heavier God of War (2018) comparison against Proton is parked; its runner steps are kept, no numbers claimed (amends D819)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M10
- **Amended by:** D826, D827
- **Superseded by:** —

**Decision.** The user parked the heavier comparison of God of War (2018)
against Proton on 2026-12-11, to come back to later. It covered launch to
the main menu, the New Game load, and uncapped frame time. The Witcher 3
is left out of it entirely (the user's call). This record claims no
numbers: no Proton run was made, so there is nothing to compare against.

## What stays in the tree (finished, unit-tested)

**In `xtask/src/target_run.rs`, new case keys:**
- `network = none`: an installed game runs in a private network namespace
  (`unshare --net`). It needs `installed`, and is refused with `steam-app`.
- `profile-state`, `save-state` and `load-state`:
  - a launch starts from a saved copy of the prefix's profile folder,
    with sha256 manifests;
  - this works for both minwine's and Proton's prefix layouts;
  - so every measured launch starts from the same save.

**New steps:**
- `wait-like`, `wait-unlike` and `wait-luma`:
  - poll grim every 200 ms against a reference frame, or a region's
    brightness;
  - magenta pixels in the reference are ignored;
  - the time of the matching capture is recorded as a mark.
- `mark <name>`.
- `log-frames`: starts MangoHud's log through its control socket.
- `end`: ends the run there, as the timeout would.

**Outputs:**
- Marks go to `result.json` and `timings.tsv`. Runs named `warm…` are left
  out of `timings.tsv`.
- `cargo xtask targets timings-compare <A> <B>` compares two runs' marks.
- The frame-time table gains the 0.1 % low, `cpu_load` and `gpu_load`.
  D819's older tables still read.

**A fix:** a capture with a region no longer passes both `-o` and `-g` to
grim, which grim refuses.

**The case:** `tests/targets/god-of-war-2018/opening.txt` with
`main-menu.ppm`, `difficulty.ppm` and `axe-prompt.ppm`:
- warmup: the first-run screens, then the profile saved as `menu`;
- warm-opening, then m1 to m5, each from `menu`;
- the marks `logos`, `menu`, `difficulty`, `confirm` and `prompt`;
- then 60 s of MangoHud frame times standing at the axe prompt;
- `the_repository_cases_are_valid_and_fixtures_current` parses it.

## Left out of the tree

These are in `target/compat-work/parked/`:
- **An `opening` mark:** the first frame without the difficulty text. It
  fires when the difficulty menu starts to fade, not when a load ends.
  God of War shows no loading screen there: the menu's 3D scene already
  is the level. Its definition needs another signal before it can be
  reported as a load time.
- **Two exploratory runs** (`skip-escape`, `skip-space`) that checked
  whether the logos skip.

## Observed while building it (minwine only, no comparison)

- **The logos:** they did not skip with Escape or Space under minwine.
- **The opening cutscene** plays in fixed real time. The time from the
  difficulty menu to the first gameplay control was the same in all five
  launches, so that span is paced by the cutscene, not by loading.
- **No uncapped measurement is possible in-game:**
  - the game's FPS Limit setting is Off by default, and its slider runs
    40–120;
  - with the limit Off, the game holds its own 160 fps cap in menus and
    in gameplay, and the GPU is mostly idle;
  - so God of War offers no uncapped, CPU-bound measurement through its
    own settings. Per the user's call, no other game replaces it.

## Picking it up again

1. Rerun `opening.txt` under minwine and under Proton (the D819 Proton
   build, a throwaway compatdata).
2. Settle how the load is signalled.
3. Run `targets timings-compare` and `frametimes-compare`.
4. Write the result as its own decision, amending this one.

The runner kills any process whose working directory is inside a running
run's directory: don't `cd` there during a run.
