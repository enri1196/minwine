# D332. M9 Task 23: ANSI and Unicode classes, procedures and message conversion

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D408, D1098, D1103, D1104
- **Superseded by:** —

**Context.** The user chose (2026-11-16) an ANSI twin for every Unicode
function the ledger gives Tasks 04 and 23, with the timers,
CallWindowProcA/W, IsWindowUnicode, RegisterClassA/W,
GetMessageTime/Pos/ExtraInfo and GetInputState. Rules are run r1's aw
family (code page 1252 on the runner), by line.

**Decision.**
- *Character sets.* A class registered with an ANSI function has an ANSI
  procedure, and so do its windows (IsWindowUnicode FALSE); setting a
  window's procedure with SetWindowLongPtrA/W gives it that function's set
  (aw-set-*). Class names are shared between the sets (RegisterClassA of a
  Unicode class's name: ERROR_CLASS_ALREADY_EXISTS; UnregisterClassW of an
  ANSI class succeeds). user32 converts ANSI names and titles to UTF-16
  before the bridge; the host keeps only UTF-16.
- *Procedure handles.* GetWindowLongPtr/GetClassLongPtr of GWLP_WNDPROC
  through the other character set returns a handle `0xFFFF0000 | index`
  (aw-long-*-high 0xffff), one per procedure, character set and
  window-or-class (a window's and its class's differ,
  aw-long-w-of-a-equals-class). CallWindowProcA/W of a handle converts from
  the caller's set to the procedure's; of a plain procedure it calls it
  unchanged (aw-callproc-*); of NULL it returns 0. SetWindowLongPtr
  resolves a handle back to its procedure and set and returns the old
  value as the caller's set sees it.
- *Converted messages* (between the caller's set and the procedure's, in
  user32, for sends of any kind, dispatch, CallWindowProc and the
  creation notifications): WM_SETTEXT's string; WM_GETTEXT, with an ANSI
  procedure given twice the units in bytes, the text converted into the
  caller's buffer as far as it fits, a terminator only if one fits, and
  the procedure's result unchanged (aw-send-*-gettext-*);
  WM_GETTEXTLENGTH's result unchanged; WM_CHAR, WM_DEADCHAR, WM_SYSCHAR
  and WM_SYSDEADCHAR's character (ANSI to Unicode the low byte converts and
  the bits above it move up a byte, aw-send-a-char-high-to-w 0x100E9;
  Unicode to ANSI, `?` for a character the code page lacks); the names in
  WM_NCCREATE's and WM_CREATE's CREATESTRUCT (aw-create-*). Every other
  message passes unchanged, 64 bits wide (aw-send-a-other-to-w).
- *Posted characters* are queued as Unicode: PostMessageA and
  PostThreadMessageA convert, GetMessageA and PeekMessageA convert back,
  DispatchMessageA treats the message as ANSI (aw-post-*).
- *Not provided*: window text storage (DefWindowProc's WM_SETTEXT and
  WM_GETTEXT), DBCS lead bytes beyond what the code page tables give,
  dialog and control conversions (Task 26).

**Rules out:** converting in the host; an ANSI copy of host state.
