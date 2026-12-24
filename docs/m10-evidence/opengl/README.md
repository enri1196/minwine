# M10: OpenGL, undrawn windows, hooks and HeapWalk on Windows

Recorded 2026-12-23. The facts behind D1091 (the pace of windows that are not
drawn), D1092 and D1095 (gdi32's pixel formats), D1093, D1094 and D1097 (hooks, HeapWalk). Each Windows
claim is marked **observed** (a line of the run) or **inferred**.

## Run 51442191743

Workflow `m9-inherit-windows` with Mesa 26.3.2's OpenGL DLLs, at commit 90070506, on
a GitHub-hosted Windows Server 2025 (build 26100.34034) without a graphics card.
The output is unedited. The programs and the Mesa DLLs are not kept; their hashes
are in each folder. Every program ended with exit code 0.

- Direct3D is WARP. A real graphics card was **not observed**.
- `beside`, and the three `m10_gl_*` cases, are Mesa's Zink on lavapipe. `system` is
  Windows' own `opengl32.dll`, with its software renderer ("GDI Generic").

| Folder | What it asks | Used by |
|---|---|---|
| `m10_dxgi_hidden_probe` | the pace and the answers of `Present` in each state of a window | D1091 |
| `m10_gl_probe` | pixel formats, DCs, contexts and hidden windows, with either OpenGL | D1092, D1091; case `m10_gl_pixel_formats` |
| `m10_exports_probe` | hooks, HeapWalk, GetGlyphOutlineA | D1093; case `m10_gl_exports_selfcheck` |
| `m10_gl_exports` | the case's mode with a golden | D1093 |
| `m10_gl_window`, `m10_gl_contexts` | the cases themselves, which pass | their `case.txt` |
| `m10_gl_no_driver` | the case with Zink and no Vulkan driver | its `case.txt` |

## What it shows

**The pace** (`m10_dxgi_hidden_probe`) **[observed]**. `Present(1)` with the flip
effects, D3D11 and D3D12: 47 to 49 presents in 0.7 s and `S_OK`, whether the window is
shown, hidden, covered, minimized or off the screen. With the copying effects:
half as many while hidden, and `DXGI_STATUS_OCCLUDED` at once while minimized.

**Pixel formats** (`m10_gl_probe`, groups `formats` and `dc`) **[observed]**. The
errors 6, 87 and 2000 are answers of Windows' `opengl32.dll`. Windows' gdi32 adds
none of its own: with Mesa beside the program its answers come through as they are.

**No graphics card for Zink** (`m10_gl_no_driver`) **[observed]**. Zink takes a
Vulkan driver that runs on the processor only when asked, so Mesa has no pixel format, and every call fails without a crash. minwine draws with llvmpipe
only when nothing asked for Zink (D1087), so the case has the same outcome here.

**Hooks** (`m10_exports_probe`, groups `hooks` and `cbt`) **[observed]**. minwine has
the same lines now, but for those of a second window that Windows makes (D1097).

**HeapWalk** (group `heap` and the `heap_*` ones) **[observed]**. minwine follows the
order, the flags and the fields, not the sizes. Bad arguments are access violations on
Windows, and errors here (D1093).

**GetGlyphOutlineA** (group `glyph`) **[observed]**: the low byte of the character. For
a low byte of 0 Windows draws its missing-character box and minwine fails, because
the font that stands in for Arial has an empty glyph there.

## Run 51456555842

The same workflow, runner image and Mesa DLLs, at commit 95eb43f8, recorded
2026-12-23. The output is unedited, the programs are not kept. It answers what run
51442191743 left open.

| Folder | Exit code | Used by |
|---|---|---|
| `m10_exports_probe` | 0 | D1094: a global hook with the exe as its module is refused with 1428 |
| `m10_gl_exports` | 0 | D1094: the same, so the lines of its global hook are missing |
| `m10_gl_pixel_formats` | 10 | D1095: ten differences, without `opengl32.dll` loaded |

`m10_exports_probe` also ran `m10_gl_exports selfcheck` (group `gl_exports`, exit code
2): two checks failed, the second of two return hooks at WM_GETTEXT and the regions of
a large heap. D1094 has both. The programs are corrected since.

## Run 51538894530

The same workflow, runner image and Mesa DLLs, at commit 2fd8d690, recorded 2026-12-24:
the programs as corrected after run 51456555842, with `hook_dll.dll`. The output is
unedited, the programs are not kept.

| Folder | Exit code | Used by |
|---|---|---|
| `m10_exports_probe` | 0 | D1097: a global hook's module must be loaded (126); D1094's inferred parts hold |
| `m10_gl_exports` | 0 | the golden, line by line; its selfcheck (group `gl_exports`) passes |
| `m10_gl_pixel_formats` | 4 | D1095 holds; error 50 in place of 6 for some DCs that are gone (D1097) |
