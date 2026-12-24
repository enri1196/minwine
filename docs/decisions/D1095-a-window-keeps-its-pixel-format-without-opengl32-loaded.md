# D1095. A window keeps its pixel format, whether or not opengl32.dll is loaded (amends D1092)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** D1092's rules stay as they are for every program: a window has its
first pixel format until it is destroyed. Windows does so only while the program
has `opengl32.dll` loaded. minwine does not copy what happens without it.

## What Windows shows

Native run 51456555842 (`docs/m10-evidence/opengl/`), `m10_gl_pixel_formats`, which
did not load `opengl32.dll` then **[observed]**: after a first `SetPixelFormat`,
another format is TRUE as well, and `GetPixelFormat` gives 0 with error 2000. A call
that succeeds leaves error 87, and `ChoosePixelFormat` on a deleted DC leaves 50.

In run 51442191743 `m10_gl_probe` saw D1092's rules, though it had not loaded the DLL
at that point either. `opengl32.dll` was not loaded after its first
`ChoosePixelFormat` **[observed]**. Later the probe calls `ChoosePixelFormat` without a
descriptor, which is an access violation **[observed]**.

**[inferred]:** Windows' gdi32 loads `opengl32.dll` for each call and frees it after,
and the formats are in that DLL's memory. The access violation skipped the freeing,
so the DLL stayed for the rest of the probe.

## Why it is not copied

A program that draws with OpenGL has the DLL loaded, by import or by
`LoadLibrary`, so it sees D1092's rules on Windows. One that sets a format without
it gets nothing it could use there. minwine's gdi32 keeps the DLL once it is loaded.

## Tests

`m10_gl_pixel_formats` loads `opengl32.dll` first, as such programs do, and prints what
a second format does after `FreeLibrary`. That form has not run on Windows yet.
