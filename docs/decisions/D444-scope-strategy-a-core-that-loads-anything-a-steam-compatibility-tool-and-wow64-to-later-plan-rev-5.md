# D444. Scope strategy: a core that loads anything, a Steam compatibility tool, and WoW64 to later (plan rev. 5)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** —
- **Amended by:** D787, D852, D859, D875
- **Superseded by:** —

Decided by the user on 2026-11-25, after the M9 Task 46 runs of
Notepad++ and SumatraPDF showed how far the long tail of DLLs reaches
(SumatraPDF needs GDI+ before it opens a window; Notepad++ maps its
plugins as images).

**Direction.** There is no end to the DLLs and programs that exist, so
minwine does not try to implement every DLL a program needs. It aims for
a stable, faithful core that can load anything, and it implements
outside that core only what foreign code cannot provide. The end goal
includes a minwine-based Steam compatibility tool: Steam selects it for a
game, as it selects Proton, and the game runs on minwine.

**Three tiers.** Before a DLL or a family of functions is implemented,
it is placed in one of them (the ranked list in
`target/m9/left-behind/` and future corpus rankings are classified this
way first):
1. **The core, which is ours.** What on Windows talks to the NT kernel,
   win32k, the compositor or drivers, and what everything else is built
   on: ntdll, kernelbase/kernel32, the loader, memory, threads and
   synchronization, files, the registry, processes, exceptions,
   user32/gdi32/imm32 and the window, input and painting state behind
   them, dwmapi, the COM runtime, the CRT, and the platform forwarders
   for audio, input and graphics (`vulkan-1.dll`). Correctness here
   comes first; nothing in it is borrowed.
2. **Foreign PE code, loaded faithfully.** Loading it is core work:
   image sections, delay loads, every `LoadLibraryEx` flag, API sets,
   side-by-side, and the structures real DLLs rely on (PEB, TEB, loader
   lists, `KUSER_SHARED_DATA`). The code that may be loaded:
   - DLLs a program ships with itself (engines, middleware,
     `steam_api64.dll`);
   - pinned open-source PE projects, as the plan already does for DXVK
     and vkd3d-proton;
   - Microsoft redistributables that Steam itself downloads onto the
     user's machine (the Steamworks Common Redistributables: Visual C++
     runtimes, DirectX June 2010 with `d3dx9_*`, `xinput1_3` and
     XAudio 2.7, and others). minwine never ships or downloads them; it
     uses the copies the user's Steam fetched. How they are found and
     unpacked (they arrive as installers and cabinet files) gets its own
     decision when built.
3. **Everything else, ours only when needed.** A DLL above the core is
   implemented by minwine only when foreign code cannot serve and the
   target set needs it. Engines come from permissively licensed crates
   (as cosmic-text, zeno and zune-png already do, D385, D439, D441).

Not decided here: loading arbitrary user-supplied Windows DLLs (only the
Steam redistributables are decided). The no-Wine-code rule is unchanged.

**The Steam compatibility tool.** Planned under M11, each part with its
own decision when started:
- *Packaging.* A folder Steam discovers (`compatibilitytool.vdf`,
  `toolmanifest.vdf`) whose entry point maps Steam's per-game
  environment (`STEAM_COMPAT_DATA_PATH` and the others of Valve's
  compat-tool interface) onto `minwine run --prefix ...`.
- *A Steam client bridge.* minwine's own `steamclient64.dll`: a guest
  DLL that forwards the Steamworks interfaces through the host bridge to
  the Linux client's `steamclient.so`, with the registry keys and
  prefix layout a game's `steam_api64.dll` looks for. Without it most
  Steam games do not start and Steam's DRM does not unlock. Proton's
  lsteamclient does this job on Wine; minwine's is original code, and
  Proton is a behaviour reference only, as Wine is. The hard parts:
  hundreds of versioned C++ interfaces, Win64 and System V calling
  conventions, structure packing that differs between the Windows and
  Linux SDKs, and callbacks from the client into game code.
- *Prerequisites.* M10 graphics for most games; the M9 audio and input
  tasks (29 to 34).

**Display: Wayland only, any compositor.** minwine's SDL stays
Wayland-only (D228's build); there is no X11 or Xwayland path. The
tool targets whatever Wayland compositor Steam runs under, not one in
particular: on a desktop, Steam starts games as ordinary clients of the
distribution's compositor (KWin, Mutter, COSMIC and others). minwine
uses standard protocols and degrades where a compositor lacks an
optional one, with a restriction line (D376's matrix), as it already
does for alpha, shapes and input regions (D443).

gamescope is one of those environments (Steam Deck's gaming mode, and an
option on desktops); there minwine relies on gamescope's support for
Wayland clients (`--expose-wayland`). Evidence so far: on 2026-11-25,
gamescope 3.17.0 nested on the development desktop ran
`m9_gdi.exe hold 15000` under `--expose-wayland`: SDL chose its Wayland
driver, the window was shown, and the program exited 0. gamescope
logged `NO CURSOR IMPL XDG` (no cursor for Wayland clients) and libdecor
found no decoration plugin (harmless there). Not verified: pixels, input,
whether SteamOS's gaming session passes `--expose-wayland`, and any
dependence on `wl_subcompositor`, which gamescope does not offer
(gamescope issue #2194, why Wine's Wayland driver falls back to
Xwayland there; minwine's test did not need it). The development desktop
is COSMIC; the other major compositors are not yet tested.

**WoW64.** 32-bit guests move from the non-goals to "Later (not
scheduled)": an open possibility, not planned work.

**Open questions, to settle before the compatibility tool ships.**
- Running inside the Steam Linux Runtime (pressure-vessel) and
  Flatpak Steam, which may filter `io_uring`, while D218 makes io_uring
  a hard requirement with no fallback.
- Video playback (Media Foundation) for cutscenes stays "Later".
- Kernel anti-cheat stays out (plan §1); vendor support for Proton does
  not carry over.

**Amends.** The plan (rev. 4 to rev. 5): §1 (non-goals; "Reused, not
reimplemented"), §5 M11, "Later" and §9.
