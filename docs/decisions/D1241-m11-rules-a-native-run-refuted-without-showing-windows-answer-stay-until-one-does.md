# D1241. M11: rules a native run refuted without showing Windows' answer stay until a run does (amends D1200, D1201, D1202, D1204)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1314
- **Superseded by:** —

**Decision.** Native run 51756426351 (Windows Server 2025, `docs/m11-evidence/wow64-games/run-51756426351/`) printed FAILED for the checks below, in both widths. Its programs printed no values, so the run says that Windows does something else, and not what. minwine keeps its behaviour, and the programs `m11_user_ansi`, `m11_gdi_ansi`, `m11_shell_folder` and `m11_game_calls` now print the values as "observe" lines. Until a run shows them, none of the rules here may be called Windows' behaviour.

## user32 (D1201)

- **`uiLengthDrawn`** of a line with `DT_END_ELLIPSIS | DT_MODIFYSTRING` is not the length of the whole string, or `DrawTextExA` returned 0. minwine gives the whole length.
- **`DefMDIChildProc`.** The program's MDI client was a window class of its own, but Learn says that the function "assumes that the parent window [...] was created with the MDICLIENT class". So the program was at fault, and the checks say nothing about a real MDI child. That Windows treats a child of another class's window with `DefWindowProc` fits all five lines, and is a guess. The program now asks both; minwine still has no `MDICLIENT`.
- **`FlashWindow`** of a bad window: TRUE, or another error than ERROR_INVALID_WINDOW_HANDLE.
- **`WaitForInputIdle`** with a wait of 0, after one that returned 0, is not 0. Learn says that later calls return immediately, and not what they return.

## gdi32 (D1200)

- **`ExtEscape`** without a DC does not return a negative number.
- **`GetOutlineTextMetricsA`** into 7 bytes: not 7 with the first 7 bytes written.
- **`GetCharacterPlacementA`:** one or more of the counts and arrays differ, and so does something about `GCP_MAXEXTENT`. The extent and the glyphs agree. Each is a check of its own now.
- **Text under a mapping mode:** Arial of height 20 at 2:2 and at 3:1 had neither the extent nor the pixels of the same font at 1:1, scaled. The mapping of rectangles agrees. Learn has a font's height in logical units, which is what minwine does. The checks stay, and the program prints four fonts and their metrics: a bitmap font in Arial's place would explain it (a guess).

## shell32's folders (D1204)

- `QueryInterface` of the desktop for `IPersist` is not refused.
- `ParseDisplayName` did not count the whole name in `pchEaten`, neither for a drive in This PC nor for a path on the desktop.
- `ParseDisplayName` and `GetAttributesOf` did not give exactly the attributes that were asked for and are true. The programs now check only those that were asked for, which is all Learn promises, and print the rest.
- `SHParseDisplayName` and the desktop's `ParseDisplayName` did not give lists that are equal byte for byte. Learn says that two lists of one item may differ so, and that `CompareIDs` compares them: the check was at fault.
- `IEnumIDList`: `Next` for more items than there are, `Next` at the end and `Skip` differ. The items themselves, taken one at a time, agree.

The run confirmed two answers that D1204 inferred or chose: `BindToObject` of a file is E_FAIL, and the enumerator's `Clone` is E_NOTIMPL.

## shell32's and dbghelp's calls (D1202)

- **`Shell_NotifyIcon`** never answered FALSE with ERROR_NOT_SUPPORTED, nor FALSE with ERROR_INVALID_PARAMETER for a wrong size. minwine's refusal stands for a system without a taskbar. The program now prints whether there is a taskbar, and asks for the error only as an observation.
- **`SymGetSymFromAddr64`** with a `MaxNameLength` of 6 wrote a seventh character, or failed. Learn says both that the length does not include the NUL and that it does. minwine includes it.

## What this rules out

Changing any of these from the word FAILED alone, or from what another implementation does.
