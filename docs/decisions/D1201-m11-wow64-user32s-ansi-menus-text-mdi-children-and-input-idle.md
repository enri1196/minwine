# D1201. M11 WoW64: user32's ANSI menus and text, MDI children and WaitForInputIdle (amends D905)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1208, D1220, D1241, D1314, D1499
- **Superseded by:** —

**Decision.** user32 exports, in both widths, 14 functions that BioShock, Batman: Arkham City and the libraries beside them import and minwine lacked. They follow Microsoft's documentation; no Windows run was made for this entry.

## The ANSI functions

- `InsertMenuItemA`, `SetMenuItemInfoA`, `GetMenuItemInfoA` and `GetMenuStringA` convert the item's text with the process code page and use the W functions' code for the rest. `cbSize` may be the full size or the one without `hbmpItem`, in both widths.
- `DrawTextA` and `DrawTextExA` convert the text and call the W code. With `DT_MODIFYSTRING` the changed text is converted back.

## MDI children without MDI

`DefMDIChildProcA/W` handle the messages Learn lists for them: they send `WM_MDIGETACTIVE`, `WM_MDIACTIVATE` and `WM_MDINEXT` to the parent window, pass `WM_MENUCHAR` to the frame, size a maximized child to its client, and give everything else to `DefWindowProc`. minwine has no `MDICLIENT` class, so a program that creates one still fails there, visibly. BioShock imports the function and nothing else of MDI. `DefFrameProc`, `TranslateMDISysAccel` and the client class stay missing.

## Synthetic input

`keybd_event` takes `SendInput`'s path (D905): nothing is inserted and one log line says so. The function returns no value, so a program cannot see the refusal. It is recorded as `stub`.

## WaitForInputIdle

- A process tells that it is idle once, when it first waits for a message or finds its queue empty in `PeekMessage`. The signal is a named event with the process id in its name.
- A console program is `WAIT_FAILED` at once, as Learn says for a process without a message queue. The image's subsystem decides that (inferred).
- A process that ends first is `WAIT_FAILED` (inferred).
- Until a new child has published its image name (about 0.1 s) the call retries every 5 ms.

## The small ones

- `GetMenuCheckMarkDimensions` gives the two system metrics Learn names.
- The help context id is a window property with a name of its own. `EnumProps` lists it, which Windows does not do.
- `FlashWindow` returns whether the window was active before. Nothing flashes.

## Coverage

`m11_user_ansi` and `m11_wow64_user_ansi`, self-checking.
