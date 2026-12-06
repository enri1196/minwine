# D242. M9 win32-tier target set: Notepad++, SumatraPDF, Chocolate Doom and OpenTTD (M9 Task 05)

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** D542, D732
- **Superseded by:** —

The user selected four of the Task 05 candidates on 2026-11-10: Notepad++ (8.9.9), SumatraPDF (3.6.1), Chocolate Doom with the Freedoom IWAD ("doom", 3.1.1 / Freedoom 0.13.0) and OpenTTD (15.3). They are the first win32-tier entries of `tests/targets/manifest.txt` with `status = selected`, each naming this entry as its `decision`. The scripts and end states are the proposals recorded in the manifest in the Task 05 candidate table, accepted as written. Each is listed below with the open confirmations that must be closed before its first run.

**Context.** Plan §5.2 (D99) makes the target set grow only through D entries, comparable across releases. Task 05 completion item 3 requires the user to select two or more programs and record their exact scripts. The candidates, hashes, licences and imports are in `tests/targets/manifest.txt` and `docs/m9-target-runs.md`. No Proton result was found for any of the four (`not found`, or for OpenTTD a ProtonDB page with no confirmed tier); the Proton column stays open until it is recorded on the pinned Proton build (plan §5.2).

**Selected targets and scripts**

| Target | Artifact and SHA-256 | Script | End state | Open before first run |
|---|---|---|---|---|
| Notepad++ 8.9.9 (portable, x64) | `npp.8.9.9.portable.x64.zip`, `96a8216930f5316ed5961663b2cc92a62ec7d303b6c3077b92a7cfc38a8761b7`; `notepad++.exe` `b1bb271b558f6e33f357276fa530363c18494a4e9d3be973e3ccd8cb626b867d` | start with a fixture text file and auto-update disabled; type a fixed string; Ctrl+S; Ctrl+F search; close with Alt+F4 | the saved fixture file has the expected bytes; exit status 0 | fixed string, fixture bytes and the auto-update setting to be written into the case file; wide import set (wininet, wintrust, dwmapi, uxtheme) is beyond the M9 ledger |
| SumatraPDF 3.6.1 (portable, 64-bit) | `SumatraPDF-3.6.1-64.zip`, `98b33a518d42986856d225064b0cd2d3643ecf78cbf84ab873d26cc51877a544`; `SumatraPDF-3.6.1-64.exe` `719f689b34f47be8ca105ce8484948474dafde0e106bab599e4a89326070c3d0` | `-for-testing -bench <fixture.pdf>` (built-in rendering benchmark), then a GUI run: open the fixture at `-page 2`, PgDn, Ctrl+Q | benchmark prints per-page timings; GUI run shows page 3 and exits with status 0 | fixture PDF to be chosen and pinned by hash; the benchmark is not a pass/fail oracle, so the case must check its output format |
| Chocolate Doom 3.1.1 with Freedoom 0.13.0 (IWAD) | `chocolate-doom-3.1.1-win64.zip`, `58c34c61ae954493fce5ff01fd553898240a0de25658aa97b43ac9510c49581f`; `chocolate-doom.exe` `15e81c194df270fbd71450222e71846247926fabfb889e72e7d855903454d752`; Freedoom `freedoom-0.13.0.zip` `3f9b264f3e3ce503b4fb7f6bdcb1f419d93c7b546f4df3e874dd878db9688f59` | `chocolate-doom.exe -iwad freedoom1.wad -timedemo demo1 -nosound -nomusic` | the demo plays to its end and the timedemo result (gametics/realtics) is printed; exit status 0 | whether Freedoom 0.13's built-in demos stay in sync under Chocolate Doom is not verified; SDL2 renderer needs `SDL_RENDER_DRIVER=software` for a non-3D run (to confirm) |
| OpenTTD 15.3 (Windows x64) | `openttd-15.3-windows-win64.zip`, `61c0a6a43d81008c7ff4330fb56351bbf66a980cdad041f1d0e08b51f2eeb34c`; `openttd.exe` `360f615cb74cafcedf0486398a396577e8f1470e0f8158f66b7e29557fdb711d` | start with `-v win32` (GDI video driver, not OpenGL) and a fixture save; let the title game run a fixed time; quit from the menu | the window shows the game; exit status 0 | OpenGFX base graphics (GPL-2.0) is a separate download and must be pinned; OpenTTD fetches content over the network unless it is provided, so the case must run with the network off; the `opengl32` import must not be exercised under `-v win32` |

The `milestone` of each is M9. Each target's `imports` list is read from the PE import table and is the input to the M9 ledger, not a claim that the imports are implemented.

**Rules that apply.** A selected target is run only by the scripted case above, and its pass counts only in the profile it declares (`physical-desktop` for any window that needs a real desktop, `nested-wayland` once cosmic-comp is verified under D238). Freely obtainable programs only; no paid or local-only title is added by this entry. Downloaded binaries stay out of the repository; the manifest pins them by hash. Changing a script, its end state or a pinned hash needs an amendment to this entry.

**Rejected for now.** Puzzles (Net), PuTTY, Powder Toy and WinMerge stay `candidate`. They may be selected later by a new D entry.

**Consequences.** `cargo xtask targets --check` must report four selected entries and every selected entry must name a recorded D entry (D242). Running any of the four targets is Task 45's reproducible GUI runner (`targets run`); this entry does not run them. The Proton comparison for each is still open.

Evidence: `tests/targets/manifest.txt`, `docs/m9-target-runs.md`, `docs/m9-implementation-tasks.md` Task 05 execution record.
