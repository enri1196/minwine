# D1097. A global hook's module must be loaded, and what the third native run showed (amends D1092, D1093, D1094)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** `SetWindowsHookExW` and `SetWindowsHookExA` refuse a global hook
(thread 0) whose module is neither NULL nor loaded in the program: NULL with
`ERROR_MOD_NOT_FOUND` (126). This holds for `WH_KEYBOARD_LL` and `WH_MOUSE_LL` too.
A global hook that is installed with a DLL's module leaves the last error at 0. NULL
and the exe stay as D1094 has them, and hooks of one thread are not affected.

## What Windows shows

Native run 51538894530 (`docs/m10-evidence/opengl/`, Windows Server 2025, build 26100),
group `global` of `m10_exports_probe` **[observed]**:

- a module that is not loaded is refused with 126, for each of the 13 hook types. One
  such value was tried;
- after a global `WH_GETMESSAGE` hook with a DLL's module the last error is 0, by the A
  and the W function. Other types were not looked at;
- what D1094 inferred holds: every type that needs a module refuses the exe with 1428,
  the low-level ones take it, and a DLL's global hook is called in this thread and in
  another one, after the thread's own hook.

**[inferred]:** Windows asks for the module's file name first, which gives both errors.
Which error comes first when the type or the procedure is wrong as well was not
observed; minwine answers 126 then.

## What the same run says of older entries

- **D1092, a DC that is gone.** For a deleted memory DC, `ChoosePixelFormat`,
  `DescribePixelFormat` and `SetPixelFormat` leave error 50, and so does
  `ChoosePixelFormat` for a destroyed window's DC **[observed]**. Run 51442191743 had 6
  for the same calls. Windows is not consistent, the cause is not known, and minwine
  keeps 6. The case accepts both.
- **D1093, the same lines.** Windows' hooks also see a second window being made, at 0,0
  and without a size **[observed]**, in every run. That it is the thread's IME window is
  inferred; minwine has none (D410, D417). The other lines of the groups are the same.
- **D1094, the regions of a large heap.** One region's first block is at the region's
  own address, although its `cbData` is 3264 **[observed]**. What kind of region it is was
  not observed. HeapWalk's sizes stay minwine's own (D1093).
- **D1095** holds as it is: after `FreeLibrary` of `opengl32.dll` the format is
  forgotten and another one is taken **[observed]**.

## Tests

`hooks` checks the refusals and the last error; `m10_gl_pixel_formats` accepts both
errors for a DC that is gone. Wine was not compared.
