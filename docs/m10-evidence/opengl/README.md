# M10: OpenGL, undrawn windows, hooks and HeapWalk on Windows

Recorded 2026-12-23. The facts behind D1091 (the pace of windows that are not
drawn), D1092 (gdi32's pixel formats) and D1093 (hooks, HeapWalk). Each Windows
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
the same lines now, all of them.

**HeapWalk** (group `heap` and the `heap_*` ones) **[observed]**. minwine follows the
order, the flags and the fields, not the sizes. Bad arguments are access violations on
Windows, and errors here (D1093).

**GetGlyphOutlineA** (group `glyph`) **[observed]**: the low byte of the character. For
a low byte of 0 Windows draws its missing-character box and minwine fails, because
the font that stands in for Arial has an empty glyph there.

## Open

- `m10_gl_exports` has no line from its global WH_GETMESSAGE hook, in either thread.
  Whether the hook was installed is not in the output. The later group `global` of
  `m10_exports_probe` prints it, and has not run on Windows.
- `m10_gl_pixel_formats` and the changed `m10_gl_exports selfcheck` have not run on
  Windows either. Their expectations are the lines above.
