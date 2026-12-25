# D1231. M11: comctl32 registers its classes as it loads (amends D440, D1223, D1224)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

comctl32 registers every window class it has when it is loaded, not when
InitCommonControls or InitCommonControlsEx asks for the class's family, and
unregisters them when FreeLibrary unloads it. A program that creates a control
without calling either function gets it.

Observed in run 51756426351 (Windows Server 2025, `m11_updown`, `m11_hotkey`,
`m11_comboex` and their x86 twins; `docs/m11-evidence/wow64-games/`):
`msctls_updown32`, `msctls_hotkey32` and `ComboBoxEx32` exist before the
program's first InitCommonControlsEx. This differs from Learn, whose ComboBoxEx
page says that the class is registered when InitCommonControlsEx is called.

Inferred:

- the classes are registered as the DLL loads. The programs import comctl32, so
  the run shows only that they are there at the program's entry point;
- the other classes of comctl32 are there then too. `m11_updown` now prints
  which of them exist at its start, for the next run.

From Learn (RegisterClassEx): no class of a DLL goes when the DLL is unloaded; a
DLL must unregister its own. minwine did not, and its classes would have kept
procedures at addresses that were no longer mapped. At the end of the process
nothing is unregistered.

InitCommonControls and InitCommonControlsEx keep their answers (D440): TRUE when
minwine has all classes of the families asked for, FALSE with
ERROR_NOT_SUPPORTED and a diagnostic when it does not. The last error is not
changed by the registration at load. CreateUpDownControl no longer registers
its class itself.

`m11_comctl_load` and its x86 twin check loading, unloading and loading again.
They have not run on Windows yet.
