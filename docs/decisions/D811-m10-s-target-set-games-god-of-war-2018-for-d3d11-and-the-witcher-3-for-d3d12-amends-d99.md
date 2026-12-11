# D811. M10's target-set games: God of War (2018) for D3D11 and The Witcher 3 for D3D12 (amends D99)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M10
- **Amended by:** D819
- **Superseded by:** —

**Decision.** The user decided on 2026-12-11 ("Yes, record it") that
God of War (2018) is M10's D3D11 target-set game. The Witcher 3, which
the user picked on 2026-12-10, is the D3D12 one. Both are `status =
selected` in `tests/targets/manifest.txt` and name this entry:

- `[god-of-war-2018]`, tier `d3d11`;
- `[witcher3]`, tier `d3d12`.

They are the first 3D-tier entries. This is how D99's rule, "the 3D
tiers in M10", chose the 3D tiers.

| Target | Steam app | Artifact and SHA-256 | Graphics |
|---|---|---|---|
| God of War (2018), build GoW-4757534 | 1593500 | `GoW.exe`, `caebcb027980d7eac9203d190f9ee649eebc549f8defce138e2114dc91f40452` | D3D11 through DXVK 3.2.1 (D762) |
| The Witcher 3 (DX12 build), Steam buildid 26940956 | 292030 | `bin/x64_dx12/witcher3.exe`, `6d0d60127b4fdd9b06d7f4027350bcb2386c1d4b3369424bb41b5510ed5fa534` (91,227,088 bytes) | D3D12 through vkd3d-proton 3.2 (D765) |

## Steam titles, local only

Both are the user's own Steam copies. minwine never downloads or
redistributes them; it reads the installed game folder, mounted
read-only.

- **The manifest:** the entries are `availability = local-only`, and
  their `source` and `licence` fields say so.
- **`cargo xtask targets fetch`** now refuses a local-only target.
- **The hashes** are of the installed executables, taken read-only on
  2026-12-11:
  - God of War's by the slice 9 subagent;
  - The Witcher 3's by the main session. Subagents keep to the rule
    against reading that folder.
- **God of War needs `minwine run --steam`** and a running Steam client
  the user logged in to:
  - the Steam layer only queries it (D787, D790);
  - it writes nothing under `~/.local/share/Steam/` (D804).
  - The manifest says so in `script` and `notes`; the format needed no
    new key.
- **The Witcher 3 runs without Steam**, in a private network namespace.

## What "reaches in-game rendering" was measured as (plan M10 exit)

The criterion is a frame captured from the nested headless compositor
(grim on HEADLESS-1) that shows the game world under player control. A
menu or a cutscene does not count.

- **God of War (2018), at d8b852e9 (D809, D810).**
  - Steps: the brightness screen confirmed; the PlayStation
    data-collection dialog declined; NEW GAME; "Give me a balanced
    experience"; the opening cutscene.
  - Then gameplay: the prompt to swing the Leviathan Axe, which left
    clicks answer until the tree falls.
  - Committed frames: `docs/m11-evidence/steam-layer/gow-frames/`
    (`main-menu.png`, `gameplay-axe-prompt.png`, `gameplay-tree.png`).
- **The Witcher 3, at 2f2d4c3c (D782 to D785).**
  - Run 29 went: NEW GAME, difficulty, the tutorial choice, the Witcher
    2 simulation choice, loading, the cutscene, then Space.
  - In game at Kaer Morhen with the HUD (frame `r29-d09`), walking with W
    held (`r29-d10`), and still in game after 8 minutes (`r29-d12`).
  - The three frames are filed under `docs/m10-evidence/witcher3/frames/`
    (`r29-d09-in-game-hud.png`, `r29-d10-walking.png`,
    `r29-d12-in-game-8min.png`).

Both runs were silent (no audio device), headless, and driven by
`cargo xtask keys` (D785), which never touches the user's display.

## Not yet

- Neither run is a scripted `tests/targets/<id>/` case. The manifest's
  `script` and `end-state` describe the runs that were made.
- The frame-time comparison against Proton (plan M10 exit) is a separate
  task. The entries' `proton` field says "not measured yet".

## Files

- `tests/targets/manifest.txt` (the two stanzas).
- `xtask/src/target_run.rs` (`fetch` refuses a local-only target).
- `xtask/src/targets.rs` (the format comment, and the test of the
  repository manifest's selected entries).
- `docs/status.md`.
