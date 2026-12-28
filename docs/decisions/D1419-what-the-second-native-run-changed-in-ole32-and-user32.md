# D1419. What the second native run changed in ole32, user32 and the typed DLLs

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1499
- **Superseded by:** —

minwine follows what native run 52106714478 (r2) showed of Windows in ole32 and combase (D1318, D1319, D1403, D1414), in user32's lists, layered windows, DDE, hooks, WinEvents, desktops and pointers (D443, D1314, D1316, D1317), and in uxtheme (D1357). Where the run contradicts one of them, this entry holds; where it and Learn disagree, the run holds. Whatever this entry calls *inferred* was not shown by the run.

Decided by the agent that applied the run, and flagged for review in the pull request.

**Evidence.** [`docs/m11-evidence/base-api-waves/r2`](../m11-evidence/base-api-waves/r2): the `machine` runs of `m11_b_p13_input`, and the output of the cases `m11_b_p12_*`, `m11_b_p13_*`, `m11_b_p14_*` and the typed DLLs' under `cases`, in both widths. The run was made on Windows Server 2025 in a virtual machine, as an elevated administrator, with nobody at its desktop: which window is in the foreground, and what real input does, can be otherwise on a person's PC, and nothing here is taken from that. **What a program had not reached when it crashed or hung there is not confirmed.** No Wine source was opened for this entry.

**A rule refuted without an answer** stays, as D1241 has it, and its check is printed as "minwine's own": Windows answered otherwise, and the run does not show how.

## ole32 and combase

- **Views (amends D1414).** A view without a format takes an enhanced metafile before a Windows one, and that before a bitmap; that a DIB comes before `CF_BITMAP` is inferred. No other format is tried after one that fails.
- **Metafile pictures (amends D1414).** A picture in another mapping mode than `MM_ANISOTROPIC` is refused with `E_FAIL`. A stream is refused when it is loaded, by the metafile's header alone; its records are not looked at. `pfnContinue` is not asked for a short drawing. Drawn into a DC that records a Windows metafile, a metafile without `lprcWBounds` is `E_INVALIDARG`, and an enhanced one is refused with 0x80070216 where there is one. An empty rectangle is no error. `OLERENDER_NONE` and `OLERENDER_ASIS` stay `E_INVALIDARG`. The clipboard's order and its size of a picture are confirmed. The `CONTENTS` of a static enhanced metafile are not its bytes, as D1414 inferred: minwine writes a Windows metafile with the enhanced one in its comments (inferred), and Windows' form is not known.
- **Clipboard.** An object that offers a format has it on any medium for `QueryGetData`. `OleFlushClipboard` without data is `E_FAIL`, `OleGetClipboard` works before `OleInitialize`, and `OleUninitialize` drops the data. An empty global block has the size 0.
- **Creation and links.** The formats an object lists decide what can be made from it. `OLECREATE_LEAVERUNNING` runs a link only. A nested `BindToSource` is `E_FAIL`, a moved source `MK_E_NOOBJECT`, `GetMoniker` without a site `E_FAIL`, and the user type of a class that nobody registered "Unknown". That `OleCreate` of such a class is refused, which D1319 knew from Wine only, is confirmed.
- **Monikers.** `.\name` is `MK_E_CANTOPENFILE`. The common prefix and the relative path follow the run at roots and separators. An anti moniker has a largest count. An object reference moniker keeps its object. `OleLoadFromStream` takes the null class.
- **Storage and property sets (amends D1318, D1403).** A property set has a largest size: 1.5 MB are taken and 2 MB are `STG_E_MEDIUMFULL`; that the limit is 2 MB is inferred. `StgIsStorageILockBytes` takes 76 bytes for a compound file. A storage is not copied into itself (`STG_E_ACCESSDENIED`). `LockRegion` and `UnlockRegion` are `S_OK`.
- **Calls.** The blanket and cancel functions of combase have the run's error codes.

## user32

- **Directory lists (amends D1314).** Read-only files are listed without `DDL_READONLY`. `DDL_DRIVES` alone lists drives and no files. LB_DIR and CB_DIR answer the list's last index (inferred).
- **Layered windows (amends D443, D1314).** The mouse finds a layered window that has no attributes yet; for a child window that is inferred. `AC_SRC_ALPHA` with a source that has no alpha channel is taken. The errors for a window that is not layered, an unknown flag and a missing structure are confirmed.
- **Repainting.** Only a window with WS_CLIPSIBLINGS paints again when it comes above its siblings (the reason is inferred).
- **Broadcasts.** A bad flag, a posted query and a wrong `cbSize` answer 0, not -1, and tell nobody.
- **Small calls.** HiliteMenuItem of a missing item is TRUE. No negative index of GetWindowWord is good. A box with only an OK button that times out answers IDOK (inferred); 32000 is confirmed for Yes and No. GetCursorFrameInfo has a cursor for every step. TPM_VERTICAL moves a pop-up window above or below the excluded rectangle, and without it beside it (inferred from both readings refuted). The dialogs' DPI functions want a dialog. LogicalToPhysicalPoint takes points of the screen (inferred).
- **MDI.** The windows' order, the window menu and its titles are confirmed.
- **DDE and hooks (amends D1316).** PackDDElParam does not extend the packed value with zeros; that it extends the sign is inferred. SetWindowsHook answers NULL when there was no hook. UnhookWindowsHook without one is ERROR_HOOK_NOT_INSTALLED (inferred).
- **WinEvents (amends D1316).** A window that is shown tells of it, of the new order and of its place before the activation, and a hidden one before it too. Minimizing has its two events. A pop-up menu's events are about the window (`OBJID_WINDOW`). The children of a destroyed window raise no event of their own.
- **Desktops (amends D1317).** A name with a backslash is ERROR_BAD_PATHNAME. CreateDesktop without `DESKTOP_CREATEWINDOW` is ERROR_NOT_ENOUGH_MEMORY. A thread with a window cannot change its desktop: ERROR_BUSY. A desktop of an invisible window station cannot be shown: ERROR_ACCESS_DENIED. CreateWindowStation with a name, for an elevated program, and BlockInput's rules are confirmed; UOI_HEAPSIZE only as at least 512.
- **Pointers (amends D1317).** GetPointerType knows id 1, the mouse. SkipPointerFrameMessages, and EnableMouseInPointer(TRUE) after a FALSE, are ERROR_ACCESS_DENIED. GetGestureExtraArgs of no handle is ERROR_NO_DATA. GetPointerDeviceRects of no device is ERROR_INVALID_PARAMETER.

## uxtheme (amends D1357)

A BeginBufferedAnimation that fails does not leave its two outputs as they were; that they are NULL is inferred. Windows gave no buffer at all to a program that had not called BufferedPaintInit, as Learn says. minwine has no BufferedPaintInit and gives one, so the run confirms nothing of D1357's buffers.

## Tests that were wrong

- `m11_imm` (D1354) made its context before the thread had a window.
- `m11_control_texts` (D1347) gave a tooltip of comctl32 5.82 the larger structure of version 6.
- `m11_control_destroyed` (D1348) asks for what Windows' tree view does not survive, and `m11_dialog_events` (D1345, D1346) presses in a list box that Windows' dialog has not. They stay, as minwine's own.
- `m11_uxtheme_edges` and `ux_selfcheck` did not call BufferedPaintInit, and took visual styles for off.
- Of the p12, p13 and p14 programs, those that passed what Windows does not survive no longer do: `DrawState` with `DST_COMPLEX` and no procedure, `RegisterPowerSettingNotification` and `OleGetIconOfClass` of NULL, and BSMINFO in a 32-bit program.

## Kept different from Windows

- A stream made longer shows zeros, where Windows shows what the sector held (D1403).
- WinHelp fails with ERROR_FILE_NOT_FOUND: minwine has no Help program.
- PrintWindow of a hidden window fails with ERROR_NOT_SUPPORTED. Windows copies it. This is a missing feature.
- LockWorkStation and DrawAnimatedRects fail, as D1314 has it.
- UpdateLayeredWindow refuses a size too large for a bitmap; Windows answered TRUE.

## Not confirmed

- **ole32:** the icon picture's layout, whose label line is always counted and which is otherwise only partly as Windows', and the fallback to `DefaultIcon`; the presentation streams' bytes; which messages a shared menu gives to the object; the packager; what `m11_b_p14_embed` does after its first static object, and `m11_b_p14_link` after a link to a file.
- **user32:** which third FlashWindow changes the caption; the answers of WM_MDITILE and WM_MDICASCADE and of the functions that tile and cascade; UpdateLayeredWindow's colour key and one-bit source; the widths of tabbed text; the error codes of many NULL pointers, which the programs name; everything of DDEML after its first line; the hook functions' error codes; three more events around a move and a minimize.
- **The typed DLLs:** an event sink after Unadvise (D1346); a tool bar's or a tab's text of -1 (D1347); EM_POSFROMCHAR behind the text, which is not as D1355 has it, and D1355's threads; D1354's limits.
