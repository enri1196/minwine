# D1499. M11: user32's core is typed, and looks a window up anew after every call of the program's

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The first of seven parts of user32 has types (`docs/plans/typed-guest-dlls.md`): the windows, their classes, texts,
styles and properties, the messages, the hooks, the WinEvents and the painting. What a window procedure, a hook, a
callback or another thread of the program changes while a call runs is what the rest of the call works with. The rules
follow native runs D35 to D38 (`docs/m11-evidence/typed/`), and run D39 passes the test in both widths. This amends D344, D366, D378, D442, D1139, D1201,
D1316, D1410 and D1419.

## How it is built

- `bridge.rs` has the one way to the host: `ask(operation, values)` gives a `Reply`, whose `told`, `ok` and `quiet` say
  what becomes of the last error. A value has a type (`Slot`), and so has an answer (`Answer`).
- `message.rs`: `Message`, `Charset` and the `wm` names. `window.rs`: what a window is asked for, always of the host.
  `strings.rs`: the program's texts, each read once. `proc.rs`: calls of window procedures, and the messages with a text
  between an ANSI and a Unicode side.
- What user32 keeps for itself is behind a `Monitor`, which holds a lock no longer than a closure that calls nobody.
  No procedure, hook or callback of the program runs under it.
- What a call owns while the program runs goes back when the program's exception passes (`keeping`).
- The files of the other six parts still use the old bridge, `old/`. It goes with the last of them.

## What was wrong

| before | now, as Windows | shown by, in `m11_typed_user32` |
|---|---|---|
| `CreateWindowEx` gave the handle of a window that was destroyed in WM_SIZE, WM_MOVE or WM_SHOWWINDOW, or by its parent in WM_PARENTNOTIFY. | NULL. | `creating` |
| What a program wrote into its CREATESTRUCT changed the window's style and size. | Each of WM_NCCREATE and WM_CREATE gets a copy. | `creating` |
| Making and destroying a window set the last error to 0 (D344). | Making one does for a window with a scroll bar and for a top-level one with a caption, destroying one for a top-level window, and showing one always. Else the error stays. A window that a hook keeps leaves 0. | `made-error`, `creating` |
| `DestroyWindow` in the window's own WM_DESTROY or WM_NCDESTROY failed. | It runs the whole sequence, 31 levels deep at most. The outer one answers TRUE with the error 1400. A child can be destroyed there first. | `destroying` |
| A window could be shown while it was destroyed, and moved to another parent in its WM_NCDESTROY. | FALSE and 87. | `destroying` |
| A message number above 0x1FFFF reached a window, and one of the numbers that user32 and the runtime use between them did what it does there. | Refused with 87; `SendMessageTimeout` answers 0 and leaves the error. Only `CallWindowProc` calls. | `message-numbers` |
| A WH_GETMESSAGE hook that made a message WM_QUIT, or a WM_QUIT something else, did not change `GetMessage`'s answer. | It does. | `message-quit` |
| WM_GETTEXT between an ANSI and a Unicode side wrote as much as the procedure said it had, and reserved memory for any size. | At most the size asked for. A size that the place does not have, or no place: 0, and nobody is called. | `text-sizes` |
| `DefWindowProcA`'s WM_GETTEXT with a size of -1 gave the whole text. | 0, and the place is empty. | `text-no-size` |
| WM_GETTEXTLENGTH between the sides was the other side's count. | The length of the text, which is asked for. | `text-lengths` |
| `GetWindowTextA` of another process's window failed when the text was longer than the place. | The text is cut. | `text-elsewhere` |
| A text that another thread changed was measured, and then copied without an end. | It is read once. Windows itself fails here. | `text-alters` |
| An event hook in context stayed when its thread ended, and an event for a thread that never took it kept its memory. | Both go with the thread. | `event-threads` |
| WinEvents hooks were called in the order they were set, and one that was taken away by the hook before was called or not by chance. | The newest is called first, and a removed one is not called. | `event-order` |
| A low-level hook that was late was removed (D442), and got the structure on the stack of the hook before it, which had gone meanwhile. | It hears the next event, and has a copy of the system's structure. | `late-hooks` |
| `EnumProps` listed the newest first (D378), the names of minwine's own (D1201), and called with properties that had been removed. | The oldest first; the next is looked for at its turn. The help id and the shutdown reason are not listed. | `prop-order` |
| `GetProp` and `RemoveProp` of a property whose value is 0 said that there is none. | They leave the last error. | `prop-null` |
| `GetUpdateRgn` of the desktop window failed. | 1 (NULLREGION), and the region is empty. | `desktop-region` |
| A shutdown reason stayed in memory when its window went, and another thread could read it while it was freed. A child could have one. | It goes with its window. 87 for a child. | `reason-life` |
| `SetWindowLong` of another thread's window changed nothing and answered 0. | WM_STYLECHANGING and WM_STYLECHANGED are sent there, and the style changes. | `style-changes` |
| A top-level window could lose WS_CLIPSIBLINGS; WS_EX_TOPMOST and WS_EX_WINDOWEDGE were set and cleared as numbers; a child took WS_EX_LAYERED. | The first stays, the second is not for this function, the third follows the frame, and the fourth changes nothing. | `style-bits` |
| `EnableWindow(FALSE)` of a window that was enabled in its WM_CANCELMODE left it enabled. | It is disabled. | `enable-cancel` |
| `EndPaint` of a window that was destroyed in `BeginPaint`, or of none, answered TRUE. | FALSE and 1400. | `paint-gone` |
| An exception of a window procedure or a hook that the program caught left the thread in the window's DPI context. | The context is as before. Windows ends the program for most of them. | `raise-...`, `bad-text`, `bad-gettext`, `bad-struct` |
| The same exception, or a bad pointer, lost the memory of the call: a converted text, the list of the properties, a class name. | It is freed. | `raise-...`, `bad-...` |

## Deviations

- A bad pointer of the program raises an exception, as before. Windows answers 0 for some: `SetWindowText`,
  `GetClassName`, `GetProp`.
- `DefWindowProc` for a window that went while its procedure ran sets the error 1400. Windows leaves what the program
  had set. So `CreateWindowEx`, whose window goes in WM_SIZE, and `EnableWindow`, whose window goes in WM_ENABLE, end
  with 1400 when the procedure hands the message on.
- 32-bit Windows goes through the list of properties as it was at the start of `EnumProps`. Ours looks for the next one
  in both widths.
- A child can be made with WS_EX_LAYERED. Windows wants a manifest for Windows 8 or later for it.
- A child with a caption leaves the last error as it was. Windows leaves 6.

## Not repaired, because the host does it (stage 2)

- `SendInput` waits for a low-level hook for one second. Windows answered after a shorter time, with the error 1460.
- A long value or a style of another process's window, its shutdown reason, help id and properties: ours answer 0 or
  1400. Windows reads all of them, and changes the styles.
- `SetWindowLongPtr(GWLP_WNDPROC)` of another thread's window answers 0; Windows changes it.
- A child can be made in its parent's WM_NCDESTROY. Windows answers NULL with 87.
- The desktop window has no class values, no thread and no process.
- The messages that cannot be posted (D329, D1104). Windows refuses 115 numbers below 0x400 with
  ERROR_MESSAGE_SYNC_ONLY, ours 46 of them, and ours refuses WM_NOTIFY, CB_DIR and LB_DIR, which Windows posts.
  `SendNotifyMessage` and `SendMessageCallback` have a smaller set on Windows; for the rest it is the pointer that
  counts. The numbers are in run D37's `m11_typed_user_probe3-stdout.txt`, the program is the test of ours.

**Inferred.** That WM_GETTEXT in a process whose code page is UTF-8 answers the count of the converted text.
