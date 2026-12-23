# D1081. A Steam launch passes its DXVK_* and VKD3D_* variables to the game (amends D813, D866)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `minwine steam-compat` passes every variable of the launch whose
name begins with `DXVK_` or `VKD3D_` to the game, so a Steam launch option such
as `VKD3D_DISABLE_EXTENSIONS=X %command%` reaches vkd3d-proton. Where minwine
sets the same variable, the launch's value replaces minwine's. minwine also
names the prefix's `logs` folder in `DXVK_NVAPI_LOG_PATH`, and leaves
DXVK-NVAPI's logging off. The user approved the plan with this change on
2026-12-23; passing the whole two families, rather than a list, is the plan's
recommendation.

## Context

A game started by minwine sees the variables minwine gives it, not the host's
(D813). Of the graphics components' settings only `VKD3D_LOG_FILE` was taken
from the launch (D866). Every other one, `DXVK_HUD`, `DXVK_CONFIG` or
`VKD3D_CONFIG` for example, was dropped without a word, though these variables
are how DXVK, DXVK-NVAPI (D1080) and vkd3d-proton are configured and how a
fault in them is narrowed down.

## The rule

- **Names.** `DXVK_*` (DXVK-NVAPI's `DXVK_NVAPI_*` are among them) and
  `VKD3D_*`, upper case. Nothing else of the host's environment is added.
- **An empty value** counts as not set, as `VKD3D_LOG_FILE` did.
- **Host paths.** A value that starts with `/` is taken as a host path and
  written as Windows names it: `C:\...` inside the prefix's drive C, `Z:\...`
  elsewhere. Any other value is passed as given.
- **minwine's own values** apply only to the names the launch does not set:
  `DXVK_SHADER_CACHE_PATH` and `VKD3D_SHADER_CACHE_PATH` (D814),
  `DXVK_LOG_PATH`, `DXVK_NVAPI_LOG_PATH` and `VKD3D_LOG_FILE`.
- **`DXVK_ENABLE_NVAPI`** (D856) follows too: `DXVK_ENABLE_NVAPI=0 %command%`
  makes DXVK hide an NVIDIA card again.

`minwine run` is unchanged: there, `--env NAME=VALUE` sets a variable.

## DXVK-NVAPI's log

DXVK-NVAPI logs nothing unless `DXVK_NVAPI_LOG_LEVEL` is set; with
`DXVK_NVAPI_LOG_PATH` it then writes `nvapi64.log` in that folder. It appends to
the file and never shortens it (its README), so a level set by minwine would
grow the file with each launch. A user who wants the log sets the level, and
finds the file beside the others.

| Setting | Use |
|---|---|
| `DXVK_NVAPI_LOG_LEVEL=info` | which GPUs were found, which calls are missing; `trace` logs every call and is slow |
| `DXVK_NVAPI_DRIVER_VERSION=61578` | report another driver version |
| `DXVK_NVAPI_DISABLE_ENTRYPOINTS=...` | hide single functions, to isolate a fault |
| `DXVK_NVAPI_ALLOW_OTHER_DRIVERS=1` | accept a card that is not NVIDIA's: tests only, never set by minwine |
| `DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS` | best avoided: it writes to the prefix's registry, where the values stay |

## Observed

A launch through `steam-compat waitforexitandrun`, with a scratch per-game
folder and without the Steam client, of a program that prints its variables and
calls `NvAPI_Initialize`:

- without options it saw minwine's values, and no `nvapi64.log` was made;
- with `VKD3D_DISABLE_EXTENSIONS=X`, `DXVK_NVAPI_LOG_LEVEL=info` and
  `DXVK_ENABLE_NVAPI=0` it saw all three, and `logs/nvapi64.log` was written;
- with a host folder in `DXVK_NVAPI_LOG_PATH` the log went there.

## What it amends

- **D813**, "The environment": the game also gets the two families.
- **D866**, "vkd3d-proton's log": the rule for `VKD3D_LOG_FILE` is now the one
  for all of them, and `VKD3D_DEBUG` can be set for a launch.

## Rules out

- Passing the whole host environment, as Proton does.
- A list of single settings: it would lag behind each component's release.
