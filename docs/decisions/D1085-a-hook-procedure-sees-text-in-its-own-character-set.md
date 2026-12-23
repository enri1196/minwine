# D1085. A hook procedure sees text in the character set of the function that installed it (amends D442)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1093
- **Superseded by:** —

**Decision.** user32 exports SetWindowsHookExA. A hook it installs is
SetWindowsHookExW's hook in every way but one: its procedure sees text in the
ANSI code page. The other way round, a W hook now sees Unicode text for a
message an A function sent. This replaces two sentences of D442: that the A form
is not exported, and that "a message sent with an ANSI function reaches the hook
with the parameters as sent".

## Why

Mesa's `libgallium_wgl.dll` imports SetWindowsHookExA and calls it in its
`DllMain` (`docs/zink-plan.md` section 5.3), so OpenGL cannot load without it.
Mesa's own hook is a `WH_CALLWNDPROC` thread hook that looks at
WM_WINDOWPOSCHANGED and WM_DESTROY only (read in the 26.3.2 binary), so it does
not depend on the rule below. A program that installs a CBT or message hook with
the A form may.

## What is documented, observed and inferred

- **Documented.** Learn describes both forms on one page, with the same errors,
  scopes and chain rules. The CBTProc page says that a hook may change the
  CREATESTRUCT: "By changing these values, a CBTProc hook function can set the
  initial size and position of the window." `winuser.h` has CBT_CREATEWNDA and
  CBT_CREATEWNDW. Learn does not say what text either kind of hook sees.
- **Observed, Wine 11.23** (`m10_gl_exports.exe`): a CBT hook installed with the
  A form sees a window's names in ANSI. All other text comes as it was sent: an A
  hook sees the bytes of a UTF-16 string, and the character 0x20AC. A size that
  an A hook sets in HCBT_CREATEWND is dropped.
- **Inferred:** that Windows converts as below. No native run has checked it.
  The rule follows the two CBT structures, and what native runs showed for
  window procedures (D332, D408). Where Wine differs, the behaviour follows
  Learn or this inference, and is in the self-checking case, not in the golden.

## The rule

The text of an event has a character set: Unicode for what the system makes and
for messages in a queue, and the sending function's for a sent message. When it
is not the hook's, user32 converts:

| Hook | Text converted |
|---|---|
| WH_CBT, HCBT_CREATEWND | the CREATESTRUCT's window and class names, in a copy. Every other field the hook changes, and hwndInsertAfter, are copied back; names are not |
| WH_CALLWNDPROC, WH_CALLWNDPROCRET | WM_SETTEXT's string, WM_NCCREATE's and WM_CREATE's names, the character messages' WPARAM, in a copy |
| WH_CALLWNDPROCRET | also the text WM_GETTEXT answered, in a copy |
| WH_GETMESSAGE, WH_MSGFILTER, WH_SYSMSGFILTER | the character messages' WPARAM, in the MSG itself. A message the hook changed is converted back; one it left alone gets its exact WPARAM back |

- The conversions are those of window procedures: strings through the process's
  code page, characters through the system's (D408).
- **CallNextHookEx** takes the text in the character set of the hook whose
  procedure calls it, and the next hook gets it in its own.
- **Not converted:** strings of control messages (LB_ADDSTRING, EM_REPLACESEL
  and the like). They reach a hook as they were sent.
- Handles, UnhookWindowsHookEx, thread and global hooks, the order of a chain
  and the errors are D442's for both forms. The character set is one flag on the
  hook in the host (`docs/abi.md`, operation 110).

## Ruled out

- **An A form that shows Unicode text,** as the prototype had: a program would
  read one letter of each name.
- **Wine's behaviour:** it contradicts the CBTProc page on the size, and mixes
  two character sets in one hook.

## Tests

`steps_carry_the_character_sets` in `crates/nt-layer`; cases `m10_gl_exports`
(Wine 11.23 golden, where both agree) and `m10_gl_exports_selfcheck`.
