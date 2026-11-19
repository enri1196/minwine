# D382. M9 Task 26: the process clipboard as built, and the OEM code page (amends D368)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** The clipboard is built in two parts: 5a, the process
clipboard of D368 with every rule of native run r3 (run 44389690549,
`cb-*`), and 5b, the Wayland bridge to other clients. Building 5a and
comparing `m9_focus_probe` under minwine with r3 settled what D368 left
open; one point needed a code page minwine did not convert.

**Decision.**
- *The host decides, user32 does the guest's part.* The clipboard state
  is the runtime's; each call's answer tells user32 what to do with the
  program's HGLOBALs (free those EmptyClipboard and a replacing
  SetClipboardData release; make a synthesized format) and which messages
  to send (WM_DESTROYCLIPBOARD to the previous owner, WM_RENDERFORMAT to
  the owner, WM_DRAWCLIPBOARD to the viewer chain's head, WM_CHANGECBCHAIN,
  WM_RENDERALLFORMATS before an owner's WM_DESTROY). The host posts
  WM_CLIPBOARDUPDATE to the listeners itself.
- *The last error.* A successful SetClipboardData with data and a
  GetClipboardData that answers a handle leave it 0, as does a
  GetClipboardData that answers NULL after a render stored nothing
  (`cb-set-unicode 1 0`, `cb-get-unicode-open same 0`,
  `cb-self-get-unrendered zero 0`); EnumClipboardFormats at the end
  answers 0 with error 0.
- *Validation*: a non-GDI format's handle must be global memory
  (GlobalFlags is not GMEM_INVALID_HANDLE), else ERROR_INVALID_HANDLE
  (`cb-set-garbage-handle 0 6`); the GDI formats (CF_BITMAP, CF_PALETTE,
  CF_ENHMETAFILE and their display forms) are not checked here.
- *CF_LOCALE* is the user's default LCID, which is the thread locale while
  nothing changes it (kernelbase has no SetThreadLocale yet).
- *Registered formats and RegisterWindowMessage* share one per-process
  table, apart from the window properties' atoms (D378), as Windows keeps
  the user atom table apart from the global one.
- *The OEM code page.* D314 keeps 437 as the OEM code page, but minwine
  converted none; CF_OEMTEXT needs it (`cb-get-oemtext ... 63616682203f203f00`).
  `rtl` gains code page 437 (the published IBM PC table for 0x80 to 0xFF,
  ASCII below, no best fit), and kernelbase converts CP_OEMCP and 437 with
  it; IsValidCodePage(437) is TRUE.

**Differences kept:** a registered format's value (Windows has many
formats registered before the program runs); the clipboard is per process
until 5b's bridge (`cb-child-*`), and after it within D368's limits.

**Amends D368:** the division of work above and the details listed.
