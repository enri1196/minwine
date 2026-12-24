# D1092. gdi32 answers for bad DCs and a second pixel format as Windows' opengl32 does (amends D905, D1087)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1095, D1097
- **Superseded by:** —

**Decision.** gdi32's `ChoosePixelFormat`, `DescribePixelFormat`,
`GetPixelFormat`, `SetPixelFormat` and `SwapBuffers` answer by themselves what they
can tell without OpenGL: that a DC is none, that a window has its pixel format
already, that an index is out of range. The answers are those of Windows with its
own `opengl32.dll`. Everything else is still the answer of the `opengl32.dll` that
is loaded.

## What Windows does

Native run 51442191743 (`docs/m10-evidence/opengl/`) asked twice: with Windows' own
`opengl32.dll` (`system`), and with Mesa's beside the program (`beside`).
**[observed]**

| | `system` | `beside` |
|---|---|---|
| the same format a second time | TRUE | FALSE |
| another format | FALSE, 2000 | FALSE, no error |
| a DC that is NULL, deleted, released or of a destroyed window | 0, error 6 (GetPixelFormat: the next row but one) | Mesa's answers; SetPixelFormat(NULL) is a stack overflow |
| an index that does not exist | 0 or FALSE, 87 | Mesa's answers |
| GetPixelFormat without a format | 0; error 2000 once SetPixelFormat was called in the process, also in vain | 0, no error |
| SetPixelFormat on a memory DC | FALSE, no error | TRUE, though no format of Mesa's draws to a bitmap |
| SwapBuffers on a memory DC | TRUE | FALSE |

So these are rules of Windows' opengl32, and Windows' gdi32 only passes answers on.
In minwine Mesa's DLL stands in the place of Windows' opengl32 (D546, D1087) and is
not patched. gdi32 is the one place left where the rules can hold.

**What follows for a program that brings its own `opengl32.dll`:** it gets the
same friendlier answers here, where on Windows it would get its DLL's. The two
differ only where that DLL fails, or would crash.

## The rules

- **DC validity** is asked of the runtime: window operation 121 has a new
  selector, `KIND` (`docs/abi.md`), which answers none, memory or window. A DC that
  was released is none, although minwine keeps it for the next `GetDC`.
- **SetPixelFormat:** 6 for no DC, then 87 for a bad index, then FALSE for a
  memory DC with the error left alone, then the window's first format: the same
  one is TRUE and OpenGL is not asked; another is FALSE with 2000.
- **SwapBuffers** calls OpenGL first and asks for the DC only when that failed.
  A swap that works has no gate call more than before. A memory DC is then TRUE,
  and no DC, or a window without a format, FALSE with 6. Every other failure keeps
  OpenGL's answer and error, and so does an `opengl32.dll` that does not export
  `wglGetPixelFormat`.
- A result that succeeds with Mesa on a valid window is never changed.

## Known differences, not changed

These are answers of Mesa's own `wgl*` exports, or choices only it can make
**[observed on both sides]**:

- **DescribePixelFormat without a descriptor** on a deleted memory DC: 0 with 6
  here, the count on Windows.
- **Formats:** 432 in place of Windows' 36, and other indexes.
- **ChoosePixelFormat** for a colour-index, bitmap or stereo descriptor, one
  without flags, all zero or of a wrong version: 0 here, the nearest format on
  Windows.
- **`opengl32.dll`'s own `wglSetPixelFormat`, `wglGetPixelFormat` and the others,**
  called past gdi32: Mesa's answers.
- **A format that draws to a bitmap** does not exist in Mesa, so OpenGL on a memory
  DC does not work.
- **A context that is current in another thread** can be made current, where
  Windows gives 170; deleting one there and then using it is an access violation.
- **The last errors** of `wglCreateContext`, `wglMakeCurrent`, `wglDeleteContext`
  and `wglShareLists`, and whether a failed `wglMakeCurrent` keeps the old context.
- **SwapBuffers** after the current context was deleted: an access violation in
  Mesa, TRUE on Windows. On a destroyed window whose context is still current: TRUE
  with 1400 here, FALSE with 6 on Windows.
- **GetPixel** after a swap reads black: the window's GDI surface does not have
  what OpenGL drew.

## Tests

`m10_gl_pixel_formats`, self-checking, names the native lines it follows. Unit
tests of the DC kinds in `crates/gdi`. `m10_gl_swap_bracket` checks that a failed
swap keeps the DLL's own error.
