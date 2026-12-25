# Plan: 32-bit games (M11, WoW64), with several agents

- **Written:** 2026-12-24, at PR 28's head `0b336785` (D1154 is the newest
  decision, D1155 the next free number).
- **Asked by the user (2026-12-24):** "Write a multi agent plan to start
  multiple agents and fix all of those except .net stuff", about the list of
  what 32-bit programs still lack.
- **Status:** approved by the user on 2026-12-24 (answers in section 9). PR 28
  is merged (`7d0e9340`); the scope is recorded as D1155. Other decisions below
  are *proposed* until an agent records them.
- **Goal:** a 32-bit Direct3D 8 to 11 or OpenGL game from Steam starts, draws
  on the graphics card, plays sound and video, and reaches gameplay.

Labels: **[obs]** seen in this tree or on this machine for this plan;
**[inf]** inferred or from general knowledge, to be checked by the agent.

## 1. What is missing, and who takes it

| Gap | Agent | Depends on |
|---|---|---|
| 32-bit Vulkan: structure conversion | **A** Vulkan layouts | – |
| 32-bit Vulkan: the DLL, handles, mapped memory | **B** Vulkan in the process | A's table format (section 4) |
| Direct3D 8 to 11 (DXVK), `nvapi.dll`, `d3dcompiler_47.dll`, D3DKMT | **C** Direct3D | staging: none; running: A and B |
| OpenGL on the graphics card (Zink) | **C**, second half | A and B |
| `msvcp140.dll`, `msvcp140_2.dll` | **D** C++ library | – |
| `steamclient.dll` | **E** Steam | – |
| XAudio2, Media Foundation | **F** Sound and video | – |
| Another thread's registers, XSTATE, instrumentation callback, 32-bit minidumps | **G** Thread state | – |
| Real games, package, documents | **H** Games | everything above |

**Not in this plan:** .NET (a non-goal of plan §1); Direct3D 12 in 32-bit
(question 5); DirectDraw and Direct3D 1 to 7, which minwine has in neither
width, so games older than Direct3D 8 still will not run.

## 2. What the code already gives us

- **The Vulkan tables are generated.** `cargo xtask vk-gen` reads the pinned
  `vk.xml` and already computes x64 sizes and alignments
  (`Types::struct_layout`), but it keeps only each structure's total size.
  About 840 commands and 1,250 structures. [obs]
- **The host side is separate from the process.** `crates/vulkan`'s `Engine`
  goes through the traits `Memory` and `Scratch`, so conversion can be tested
  without a GPU. [obs]
- **Mapped memory has a clean answer.** The driver returns addresses above
  4 GiB, which is why D1149 left 32-bit Vulkan out. `VK_EXT_map_memory_placed`
  lets us choose the address. Both AMD devices here have it, with 4 KiB
  alignment. llvmpipe does not. [obs]
- **The x86 DLLs are already downloaded.** The pinned archives hold DXVK's
  `x32` set (d3d8, d3d9, d3d10core, d3d11, dxgi) and DXVK-NVAPI's `nvapi.dll`.
  Only their hashes and staging are missing. [obs]
- **`steam-gen` computes the Windows and Linux layouts** of every Steam
  structure. It needs a third one, for 32-bit Windows. [obs]
- **Porting has a method.** `Ptr`/`SPtr` parameters, `abi_struct!` with an
  `x86` layout, the `wow64` thunks and the `check-guest-binaries` pop check
  (D1127, D1129, D1143, D1154). [obs]
- **There is no 32-bit game on this machine.** The Isaac folder holds only
  save files. [obs]

## 3. How the agents work together

**One worktree each.** The main session makes `target/agents/<letter>` with
`git worktree add --detach` from master, links `target/deps`, `downloads` and
`tools`, and builds a codegraph index in it. No branches. Agents commit in
their own worktree and never push.

**At most four agents build at once,** each with `CARGO_BUILD_JOBS=4`: the
machine has 16 threads and 30 GB of memory. A worktree's `target` takes about
20 GB; 737 GB are free.

**The main session integrates.** It reads each agent's diff, has a reviewer
agent look for bugs in it, cherry-picks the commits onto master in the order of
section 5, and reruns the checks. Agents do not merge each other's work.

**Files several agents would touch:**

| File | Rule |
|---|---|
| `api/STATUS.md`, `docs/decisions/README.md`, `docs/m9-api-scope.tsv` | main session only, regenerated |
| `docs/status.md`, `docs/abi.md`, `docs/dependencies.md` | agents send the text in their report; the main session writes it |
| `api/status.txt` | an agent edits only its own DLLs' lines |
| `crates/nt-types/src/abi/`, `guest-common/src/ptr.rs` | each agent adds a file or a block of its own; no reordering |
| `crates/nt-abi/src/wow64.rs` | one arm per call, conversion in a file of the agent's own |
| `xtask/src/guest.rs` (the list of 32-bit DLLs) | one line per DLL |
| `xtask/src/package.rs` | C and H only |

**Decision numbers,** so that nobody collides as PR 28 did:

| Main | A | B | C | D | E | F | G | H |
|---|---|---|---|---|---|---|---|---|
| D1155–59 | D1160–64 | D1165–69 | D1170–74 | D1175–79 | D1180–84 | D1185–89 | D1190–94 | D1195–99 |

Numbers left over at the end stay unused.

**Checks.** Agents run only the checks for what they touched. The one full
`cargo xtask ci --release --without-math-reference` runs at the end.

**Sound.** No agent plays a tone. Audio cases run only into the private null
sink, and each brief says so.

## 4. The contract between A and B

In the tree since wave 0: `crates/vulkan/src/x86.rs`. Neither side changes a
signature there without the main session.

- **`x86::call(next, mem, scratch, handles, index, args)`** is A's. `args` holds
  one `u64` per Vulkan parameter, already joined from the 4-byte stack words by
  B's DLL. A converts the arguments to their x86-64 forms, calls `next`, and
  converts the results back.
- **`next`** is B's: the 64-bit call. It is `Engine::call`, with B's own handling
  of mapped memory in front, and sees x86-64 structures only.
- **The memory A gives `next`** reads and writes both the program's addresses and
  the scratch buffers. Today `HostScratch` refuses shared writes, so A provides
  that memory.
- **`Handles`** is called by A and implemented by B. It maps the dispatchable
  handles (`Dispatch` names the kinds). Other handles are 64 bits wide in both
  layouts.
- **Unknown structures** fail the call (`Error::Unconverted`,
  `Error::UnknownStructure`) and B logs them, once each. Never passed through.
- **The generator:** A puts the layout tables in a new file
  `xtask/src/vkgen/layouts.rs`, B the i686 thunks in a new file
  `xtask/src/vkgen/thunks86.rs`. Each changes `vkgen.rs` itself as little as
  possible.
- **The tables' types** are A's alone. For each structure: both sizes, whether the
  layouts are identical (the address then passes as it is), and the members that
  need work, with both offsets and a kind.

## 5. Order

```
wave 0  main: merge base, contract, worktrees, baseline
wave 1  A Vulkan layouts ─┐
        B Vulkan process ─┴─> M1 ─> C runs DXVK ─> M2 ─> C: Zink ─> M3
        C staging ────────────────┘
        D C++ library ──────────────────────────────┐
wave 2  E Steam · F sound, video · G thread state ──┤  (as slots free up)
wave 3  H real games <──────────────────────────────┘ ─> review, ci, report
```

A and B are the critical path and never wait for a slot.

- **M1:** `m10_vulkan_headless` built for x86 passes on the GPU.
- **M2:** the Direct3D 9 and 11 triangle programs built for x86 give the same
  picture as their 64-bit versions.
- **M3:** `m11_wow64_gl` passes on Zink.
- **M4:** one real 32-bit Direct3D game and one OpenGL game reach gameplay.

## 6. The brief every agent gets

> You are working on minwine in the worktree `<path>`. Read `CLAUDE.md` there,
> then `docs/wow64-games-plan.md` sections 3, 4 and your own part of section 7,
> then the decisions named there.
>
> **Codegraph is mandatory.** Follow the section "MANDATORY: codegraph for all
> code, every agent, every task" of `CLAUDE.md` exactly: load the deferred
> tools first, use the narrow tool for each question, run `codegraph_impact`
> before every edit, and list the tools you used, and any text search on code,
> in your report. Pass your worktree as `projectPath`.
>
> - Work only in your worktree, detached. Commit there. Never push, never
>   create a branch, never use bare `git stash`.
> - Stop only programs you started, by process id. Never use `pkill -f`.
> - Never play sound. Never open a window in the user's session: use the
>   private one the tests use.
> - No Wine code or data (D1). You may read Wine or DXVK for behaviour, never
>   copy. Label what no Windows run has shown as inferred.
> - No new dependency and no new download. If you need one, stop and report.
> - Decision numbers: only yours, from section 3.
> - Do not edit the files section 3 reserves for the main session. Put their
>   text in your report.
> - Do not run the full ci. Run fmt, clippy, `check-lints`,
>   `check-guest-unsafe`, `check-guest-binaries`, your crates' tests and your
>   conformance cases, plus the 64-bit cases of whatever you ported.
> - Something you cannot convert fails visibly and is logged.
> - Report: commits, what works, what does not and why, checks with their
>   results, decisions, codegraph tools used.

Agents run on Opus with high effort, as the user's standing instruction says.

## 7. The parts

### A. Vulkan layouts and conversion

**Owns:** `xtask/src/vkgen.rs`, `crates/nt-types/src/vulkan*`,
`crates/vulkan/src/x86/`. **Read:** D754, D761, D948, D1086.

1. Give `vk-gen` a pointer-width parameter, and write the member tables and
   parameter descriptions of section 4. Unit-test sizes and offsets against
   the C compiler: `i686-w64-mingw32-clang` with this machine's Vulkan headers
   (`/usr/include/vulkan`; check that their version matches the pinned
   `vk.xml`). Commit the resulting numbers, not the headers.
2. The converter in both directions, driven by the tables: `pNext` chains,
   arrays with `len`, arrays of pointers, unions with their selectors, output
   arrays with a count parameter.
3. The cases tables cannot express, each with its own code and a test:
   descriptor update templates (`size_t` offsets and strides), specialization
   constants, `VkDeviceOrHostAddress*`, acceleration structure geometry.
4. A list of every structure and command that is not converted, with reasons,
   checked by a test so that it cannot grow unnoticed.

**Done when** the engine's tests pass through `x86::call` with a fake host,
and nothing in DXVK's or Zink's extension lists is on the unconverted list.

### B. Vulkan in the process

**Owns:** `guest-dlls/vulkan-1`, `crates/runtime/src/vulkan.rs`,
`crates/sys/src/vulkan.rs`. **Read:** D754, D827, D948, D1031, D1125, D1149.

1. An i686 `vulkan-1.dll`: `stdcall` thunks generated by `vk-gen`, with 64-bit
   parameters joined from two stack words. The generator file is A's; agree on
   the change through the main session.
2. `MinwineVulkan` for 32-bit callers, into `x86::call`.
3. The handle table: 32-bit values for the driver's dispatchable objects,
   freed with their parents.
4. **Mapped memory.** Reserve a range below 4 GiB in the VA manager, and map
   into it with `vkMapMemory2` and `VK_MEMORY_MAP_PLACED_BIT_EXT`. Enable the
   extension and its feature in the device minwine creates, without showing
   them to the program. Unmapping returns the range.
5. The fallback for drivers without that extension: allocate the memory below
   4 GiB and import it with `VK_EXT_external_memory_host` [inf]. A driver with
   neither fails device creation, with a log line saying why.
6. Win32 surfaces and swapchains with 4-byte window handles.
7. Speed. The 64-bit DLL calls the driver directly for hot commands (D827).
   Measure draw calls per second in both widths. Then make recording commands
   whose arguments need no conversion skip the general path. Record the
   numbers in the decision.

**Done when** `m10_vulkan_headless`, `m10_vulkan_window` and
`m10_vulkan_fifo_hidden` built for x86 pass, mapping and unmapping 10,000 times
leaks no address space, and thread suspension (D1106, D1154) still works while
a driver call runs.

### C. Direct3D, then OpenGL

**Owns:** `xtask/src/{dxvk,nvapi,mesa,package}.rs`, `xtask/deps.toml`,
`guest-dlls/gdi32/src/d3dkmt.rs`, `guest-dlls/d3dcompiler_47`.
**Read:** D762, D1082, D1087, D1088, D1149.

1. Pin and stage DXVK's `x32` DLLs and `nvapi.dll` into SysWOW64, from the
   archives already pinned. Same hash checks and licence files as x64.
2. Port `d3dkmt` (64-bit only today) and `d3dcompiler_47`.
3. x86 twins of `m10_dxvk_imports`, `m10_d3d9_triangle`, `m10_d3d11_*` and
   `m11_nvapi_d3d`. The import check runs before Vulkan does, so C starts with
   it in wave 1.
4. After M1: run them, and send Vulkan faults to A or B through the main
   session.
5. After M2: let 32-bit programs use Zink where the host has a GPU, and
   llvmpipe otherwise. This amends D1149.
6. Put the new DLLs in the package and the Steam compatibility tool, and in
   `package-check`.

**Done when** M2 and M3 hold.

### D. The C++ library

**Owns:** `guest-dlls/msvcp140`, `guest-dlls/msvcp140_2`. **Read:** D166, D169,
D796, D906, D911, D1150.

1. The 319 exports have different mangled names on x86, and member functions
   are `__thiscall`. Take the names from what the MSVC-compatible compiler here
   emits for Microsoft's public declarations, never from Wine.
2. x86 object layouts in `layout.rs`, vftables and exception records in
   `ptr.rs`, on the x86 C++ exception support of D1150.
3. Build `msvcp140_abi`, `m11_msvcp_*` and `m11_mfc_crt` for x86.
4. Test with Microsoft's own x86 `msvcp140.dll` too: the redistributable is on
   this machine under `Steamworks Shared`, and many games install it.

**Done when** the x86 twins pass, and `VC_redist.x86.exe` installs silently
into a throwaway prefix with a program then running on Microsoft's DLL.

### E. Steam

**Owns:** `xtask/src/steamgen.rs`, `guest-dlls/steamclient64` and a new
`steamclient`, `crates/steam*`. **Read:** D787, D817, D1036 to D1054,
`docs/steam-bridge-plan.md`.

1. A third layout in `steam-gen`: Windows x86, 8-byte packing with 4-byte
   pointers.
2. Generate i686 thunks: `__thiscall` methods, 64-bit ids in two stack words,
   class results through a hidden pointer. Share the hand-written part of the
   64-bit DLL instead of copying it.
3. Convert structures and callbacks that hold pointers, and call the program's
   32-bit callbacks and response objects.
4. Serve a 32-bit game: `steamclient.dll` where `steam_api.dll` looks for it,
   and the registry values it reads. Find both by observation.
5. All Steam code stays in the Steam crates and DLLs. Everything the 64-bit
   bridge forwards is forwarded; no cautious refusals. The probe itself does no
   writes.

**Done when** the x86 build of the Steam probe gives the 64-bit probe's answers
against the running Steam client.

### F. Sound and video

**Owns:** `guest-dlls/{xaudio2_9,mfplat,mfreadwrite}`, `crates/xaudio2`,
`crates/media`. **Read:** D549 to D560, D945, D1002, D1005, D1147.

1. `xaudio2_9`: x86 COM interfaces, packed structures and engine callbacks.
2. `mfplat` and `mfreadwrite`: x86 interfaces, `PROPVARIANT` and the source
   reader over a program's own byte stream. Decoding stays on the host.
3. Games of this age often use `xaudio2_7.dll` from the DirectX
   redistributable [inf], which is on this machine. Check that `DXSETUP.exe`
   runs in a throwaway prefix, and that its x86 XAudio2 then plays into the
   private null sink.
4. Twins of `m9_xaudio2*` and `m11_mfplat`, and a short video read to its end.

**Done when** the twins pass. All audio goes to the private null sink; before
running any case, confirm that it cannot reach the user's device.

### G. Thread state

**Owns:** `crates/sys/src/{park,wow64}.rs`, the x86 halves of
`guest-dlls/ntdll/src/{except,xstate}.rs`, `guest-dlls/dbghelp`.
**Read:** D792, D1106, D1107, D1125, D1132, D1143, D1154.

1. `GetThreadContext` and `SetThreadContext` of another 32-bit thread: stopped
   in 32-bit code, its real registers; stopped in a call, those at the call.
2. `Wow64GetThreadContext`, `Wow64SetThreadContext` and start contexts.
3. The XSTATE functions for x86, and process instrumentation callbacks entered
   as 32-bit code.
4. 32-bit minidumps.
5. Extend `m11_wow64_suspend`: read and change registers while threads run,
   wait, hold locks and are inside a Vulkan call.

This is the riskiest code of the plan, because a mistake shows as a rare crash.
Its stress test runs 100 times before the change is accepted.

**Done when** the x86 build of `m11_k32_suspend` passes whole, and a stack
walker reads a running 32-bit thread.

### H. Real games

**Starts after M2.** Owns no code: it finds faults, fixes small ones, and sends
the rest to the agent that wrote the part.

1. The games of question 2, headless, each in a throwaway prefix, first without
   Steam and then with `--steam`.
2. For each: starts, draws, gameplay, sound into the null sink, clean exit, and
   what the log says is missing.
3. Long sessions, to see address space use. A 32-bit game has 2 to 4 GiB in
   all, and the driver's mappings now share it.
4. Frame rate next to Proton, since "faster than Wine" needs a number.
5. The package on a clean container.

## 8. Risks

| Risk | What we do |
|---|---|
| Address space runs out below 4 GiB | B counts mappings; H watches long sessions; DLL bases stay compact |
| Conversion makes draw calls slow | measured in B's step 7, before games |
| A structure converts wrongly and only corrupts the picture | A checks offsets with a compiler; M2 compares pictures with the 64-bit runs |
| NVIDIA behaves differently | only AMD is on this machine; say so in the report, and ask a tester |
| Two agents change the same file | the ownership table; the main session integrates one at a time |
| An agent reports more than it checked | the main session reruns its cases; a reviewer reads the diff without the report |

## 9. The user's answers (2026-12-24)

1. **Base:** "Yes merge it!!" PR 28 is merged.
2. **Games:** "We need to find a game!" Section 10 has the candidates; the user
   installed BioShock and Batman: Arkham City GOTY. Both were started through the
   user's Steam, with their agreement, and reach their menus (section 11).
3. **Pushing:** once, to master, at the end, after the full ci passes.
4. **Windows runs:** up to three of the manual workflow. They build a pushed ref,
   and there is only one push, at the end: see section 10.
5. **Direct3D 12:** "D3d12 doesn't need to be 32bit leave it out".
6. **Larger package:** yes.

## 10. Notes from wave 0

- **Candidate games.** The FEX wiki lists the processor type and graphics API of
  the games its testers ran (<https://wiki.fex-emu.com>). 32-bit on Windows
  there: Among Us (Direct3D, 945360); Batman: Arkham City GOTY (Direct3D 11,
  200260); Tomb Raider 2013 (Direct3D 9 and 11, 203160); The Room Two (Direct3D 9
  and 11, 425580); BioShock (Direct3D 9 and 10, 7670); The Binding of Isaac:
  Rebirth (OpenGL, 250900); Cry of Fear (OpenGL, 223710). A game may have been
  updated since: check the PE machine field (`0x014C`) once it is installed.
- **Windows probes.** The workflow builds a pushed ref and one push is approved,
  so agents write their probes, commit them, and list them in their report. They
  start no run. The main session runs them after the final push, or asks the user
  for an earlier push if an answer blocks an agent.
- **A window on the user's desktop.** `m9-check --profile nested-wayland
  --start-compositor` starts cosmic-comp on the inherited `WAYLAND_DISPLAY`. An
  agent's run opened that window in the user's session for about a minute on
  2026-12-24. Run the profile only inside a private headless sway, and clear
  `DISPLAY` and `WAYLAND_DISPLAY` for programs started by hand.

## 11. Results (2026-12-25)

All parts are done, but for what is listed here.

- **Games.** BioShock reaches its main menu, Batman: Arkham City its title screen, both
  at 62 frames per second (`docs/m11-evidence/wow64-games/README.md`).
- **`DXSETUP.exe`** is left for later. The user, 2026-12-25: "Leave it for later". Its
  needs and a design are in `docs/m11-evidence/dxsetup/README.md`.
- **Part H, not done:** gameplay past the menus, long sessions, the frame rate next to
  Proton, and the package on a clean container.
- **Windows runs:** one of the three. Run 51756426351 (43 programs, 2026-12-25) is filed in
  `docs/m11-evidence/wow64-games/run-51756426351/`. What it showed is applied in D1231 to
  D1234, D1240, D1241, D1250 to D1256 and D1260 to D1267. It also led to two defects that
  no answer named: the keys of a combo box in its edit control (D1235, D1236), and names
  that two processes create at once (D1257).
- **For the next run:** the programs that were corrected after the first one, and the new
  `m11_comctl_load` and `m11_combo_keys`. All are in the list of
  `.github/workflows/m11-three-games-windows.yml`.
