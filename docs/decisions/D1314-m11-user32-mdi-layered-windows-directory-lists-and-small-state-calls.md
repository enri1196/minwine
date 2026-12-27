# D1314. M11: user32's MDI, layered windows, directory lists and small state calls

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1315, D1317, D1419
- **Superseded by:** —

user32 exports 154 more functions of package P12 in both widths, and 19 it had already are completed or tested where Learn says more: the multiple-document interface, UpdateLayeredWindow, the directory lists, the ANSI names, window queries, icons, broadcasts, power notifications, DPI hosting, PrintWindow and its neighbours, and settings. Pure rules are in `crates/controls` (`mdi`, `caption`, `dirlist`, `tabbed`, `popup`, `proximity`); the host does its part behind new selectors of existing operations (`docs/abi.md`). There is no new NT call.

Decided by the agent that built the package, and flagged for review in the pull request.

**Sources.** Microsoft Learn, the SDK headers, and phnt's declarations and comments for what Learn leaves out. No Wine or ReactOS source file was opened, and no native run was made: what is under "Inferred" is open.

**State that is the user's on Windows.** System colours, the caret's rate, swapped mouse buttons and system cursors are kept in the process that sets them: minwine has no session-wide store for them, and the desktop's own are the compositor's. The setters are `partial`. What is a window's of another process goes through the window table (D538): a broadcast, TileWindows(NULL) and AnyPopup see every process of the prefix, and what a process does not tell others (its DPI awareness, its input state, its picture) is refused with an error, not guessed. Two calls have no way to fail and answer FALSE: IsHungAppWindow of another process's window, and IsWindowArranged, because the compositor does not say which window the user snapped. LockWorkStation, SoundSentry and DrawAnimatedRects are `ERROR_NOT_SUPPORTED`: they are the desktop's to do.

**Rules.**

- *MDI.* The client keeps the active child, the window menu and the child ids. A child's title bar and frame are drawn by user32 (`caption.rs`), because a child has no compositor frame. DefMDIChildProc with a parent that is no MDICLIENT is DefWindowProc: that fits the lines native run 51756426351 refuted, and is a guess still (D1241, whose "minwine still has no MDICLIENT" ends here; its other rules stay). A scroll bar of a client is not covered by its children: `Windows::without_children` cuts them out of the client area only.
- *Un-suffixed names* (`BroadcastSystemMessage`, `GetAltTabInfo`, `GetWindowModuleFileName`, `IsDialogMessage`, `RealGetWindowClass`, `TranslateAccelerator`) are the A functions (inferred from the SDK's old names). `...IndirectParamAorW` takes its character set from bit 2 of the flags.
- *Directory lists.* Read-only, hidden, system and directory entries are listed only when asked for; the archive attribute never excludes a file without DDL_EXCLUSIVE. Both controls are looked up before anything changes. DDL_POSTMSGS works with a flag of user32's own on the message, for a path the list box frees; LB_DIR and CB_DIR no longer fail (amends D396, D1104). minwine keeps no hidden attribute, so no file is hidden.
- *Layered windows.* UpdateLayeredWindow gives the window a picture that both drawing and hit testing use; it excludes SetLayeredWindowAttributes, as Learn says, until the style is cleared and set again. A child window is `ERROR_NOT_SUPPORTED` (a limit). A picture has at most 16384 pixels to a side. Amends D443.
- *DrawState* takes complex and prefixed text, icons, bitmaps and callbacks in every state (amends D905 and D1201). *FlashWindow* sends WM_NCACTIVATE with the caption's other state and remembers it (amends D1201).
- *DPI.* The hosting behaviour is the thread's, and a window keeps its creator's. The dialog behaviours are kept and answered; minwine's dialogs do not scale themselves.
- *Broadcasts* go to the top-level windows in z-order. A query stops at the first answer that is not TRUE (Learn's text of BSF_QUERY) and is denied by BROADCAST_QUERY_DENY.
- *User objects.* UOI_FLAGS sets the handle's inheritance only. The window station has a security descriptor in the process, made and changed by ntdll's security object functions with Learn's generic mapping; other user objects have none. UOI_TIMERPROC_EXCEPTION_SUPPRESSION is honoured when a TIMERPROC is called.
- *Power.* The value of a registered setting is sent once after the registration; later changes are not watched. A suspend is never told: the host does not tell programs of it.
- *Icons.* An icon remembers the module and resource it was loaded from. SetSystemCursor puts the picture in the shared cursor, whose handle stays.
- *PrintWindow* has the window paint what is due and copies its surface. A hidden window has none, so it is `ERROR_NOT_SUPPORTED`, as is another process's; the compositor's frame is not in the picture, and WM_PRINT is not sent.
- *MessageBoxTimeout* ends the box by a timer and answers 32000 (phnt's MB_TIMEDOUT). Its language is ignored, as MessageBoxEx's.
- *SwapMouseButton* changes messages, MK_ flags and SM_SWAPBUTTON. GetAsyncKeyState, raw input and DirectInput stay with the physical button (Learn on GetAsyncKeyState).
- *Proximity.* A touch inside a control scores 0 and one whose contact misses it 0xFFF (Learn, SDK). The scores in between are minwine's: the distance as a share of the contact area's diagonal.

**Left out: 19 names without a rule to build on.** GetProcAddress answers NULL for them.

- No declaration in the SDK or phnt: DragObject, InheritWindowMonitor, IsProcess16Bit, IsQueueAttached, RegisterManipulationThread, SetCursorContents, SetDebugErrorLevel.
- Declared in phnt without what the values mean: AlignRects (flags), ConsoleControl (the console host's private calls), DisplayExitWindowsWarnings (its result), DrawFrame (the DF_* flags), GetInputLocaleInfo (the structure), SetMirrorRendering, ShowSystemCursor (how it meets ShowCursor's count).
- They need what minwine has not: InitializeInputDeviceInjection and RemoveInjectionDevice (a synthetic device), GetWindowMinimizeRect (the compositor does not say where a window minimizes to), SetThreadInputBlocked (input held back from one thread).
- SetDeskWallpaper would change the user's desktop.

**Inferred, for a native run to settle.**

- *Error codes.* `ERROR_INVALID_PARAMETER` for bad flags, null pointers and wrong sizes wherever Learn names no code; `ERROR_INCORRECT_SIZE` for ULW_EX_NORESIZE; `ERROR_ACCESS_DENIED` for the module of another process's window; `ERROR_CONTROL_ID_NOT_FOUND`, `ERROR_INVALID_INDEX`; that CreateMDIWindow refuses a parent that is no client.
- *MDI.* Which child is active after one closes, the texts of the window menu and the frame's title, nine children before "More Windows", the sizes of tiled and cascaded windows, that only the old child can refuse an activation. A maximized child's buttons stand after the menu bar's items, and WM_NEXTMENU does nothing (limits).
- *Text.* Tabs after the last of several stops go on in steps of eight average widths; GrayString's count of -1 and its dither; DrawState's shadow offset; an empty string measures 0. HiliteMenuItem leaves the other items as they are; ChangeMenu's meaning is read from the SDK's flag names; LoadKeyboardLayoutEx is LoadKeyboardLayout in place of the old layout.
- *Directory lists.* DDL_EXCLUSIVE with DDL_DRIVES lists drives only; nothing found is LB_ERR; a list box with several selections answers nonzero and leaves the buffer; "." is not listed.
- *Queries.* RealChildWindowFromPoint passes hidden children over; GetTitleBarInfo's rectangle is without the window's icon; the words of Get/SetWindowWord are the low ones; a thread hangs after five seconds without looking for messages, counted from the first question; IsServerSideWindow is FALSE for every window.
- *Layered.* A source without a flag is opaque; AC_SRC_ALPHA needs 32 bits per pixel; without a source the picture stays and the constant alpha may change.
- *Broadcasts* that time out are -1 with `ERROR_TIMEOUT`; the patience is five seconds. BSF_LUID and a service's handle are `ERROR_NOT_SUPPORTED`.
- *Icons.* A system icon's module is user32.dll. A cursor has one frame, for no time: animated ones show their first (D430).
- *Settings.* An element that is no colour is passed over; a caret rate of 0 is refused; DragDetect without a pressed button is FALSE at once; which side of an excluded rectangle a pop-up window tries first; SetMessageQueue is TRUE; ImpersonateDdeClientWindow asks for no conversation and gives a copy of the process's own token, because every program runs as the same user.
