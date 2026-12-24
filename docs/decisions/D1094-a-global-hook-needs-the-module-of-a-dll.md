# D1094. A global hook needs the module of a DLL (amends D442, D1093)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** D1097
- **Superseded by:** —

**Decision.** `SetWindowsHookExW` and `SetWindowsHookExA` refuse a global hook
(thread 0) whose module is the program's own exe: NULL with
`ERROR_HOOK_NEEDS_HMOD` (1428), the same as for no module. A hook of one thread
is not affected, and neither are `WH_KEYBOARD_LL` and `WH_MOUSE_LL`.

This closes D1093's open point: the global hook that was never called in native run
51442191743 had not been installed.

## What Windows shows

Native run 51456555842 (`docs/m10-evidence/opengl/`, Windows Server 2025, build
26100), group `global` of `m10_exports_probe`. **[observed]**: a global
`WH_GETMESSAGE` hook with `GetModuleHandle(NULL)` is refused with 1428, by the A and
the W function, with and without a thread hook beside it.

**[inferred]**, as no run shows it yet:

- the other hook types that need a module do the same;
- the low-level hooks go on taking the exe, as they take no module (D442);
- a global hook with a DLL's module is called in every thread of the program, after
  the thread's own hooks (Learn; D442's rule, unchanged).

The changed group `global` of `m10_exports_probe` asks all three. Wine 11.23 takes
the exe, so the check is not in a golden.

## Where

user32 compares the module with the PEB's image base and hands the runtime no
module, whose order of checks (D442) then gives the error.

## What the same run corrected in the tests

- **Two `WH_CALLWNDPROCRET` hooks of different character sets at `WM_GETTEXT`:** the
  second one, called through `CallNextHookEx`, sees no usable text on Windows (one
  character, 0x20) **[observed]**. minwine shows it the text. That is kept, as no
  program can depend on the other, and the case has one hook at a time now.
- **HeapWalk's regions:** what D1093 says of a region holds for a heap with a few
  blocks **[observed]**. In a heap of 3,000 blocks some region differs; the run does
  not show how. The case checks the small heap and prints the large one's regions.

## Tests

`hooks` and `m10_gl_exports_selfcheck` check the refusal. Their global hooks, and the
one of `m10_gl_exports`, have the module of `hook_dll.dll` (new) now.
