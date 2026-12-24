# D1145. M11: SHBrowseForFolder is a folder tree in comdlg32

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`SHBrowseForFolderA/W` shows a dialog with a tree of the desktop, This PC, its
drives and their folders. The dialog is comdlg32's code, behind the private
export `minwine_browse_for_folder`; shell32's exports load comdlg32 when they
are called. It amends D348 and D1139, which left the function out. The Browse
button of an NSIS installer calls it. Inno Setup has a folder tree of its own.

comdlg32 has the dialog templates, the strings and the folder reading, and it
imports shell32, so shell32 cannot import it. The tree is comctl32's
`SysTreeView32` (D1142), loaded the same way.

## What works

- `pidlRoot`, the title, the display name and the answer's ID list.
- The callback and the messages it may send: the selection by path or ID list,
  the status text, the OK button's text and state, and expanding.
- `BIF_RETURNONLYFSDIRS`, `BIF_STATUSTEXT`, `BIF_EDITBOX`, `BIF_VALIDATE`,
  `BIF_NEWDIALOGSTYLE`, `BIF_NONEWFOLDERBUTTON` and `BIF_BROWSEINCLUDEFILES`.
- A folder is read when it is opened. Hidden folders are left out, except when
  the program selects one or a folder in one.

`SHParseDisplayName` and `ILCreateFromPathA/W` are new exports, for paths on
drives and for This PC. A path that is not there has no ID list, as Learn says.

## What differs from Windows

- "Make New Folder" asks for the name in a dialog of its own. Windows edits it
  in the tree; minwine's tree view has no label editing (D1142).
- The tree has no icons, the dialog keeps its size, and a drive is "C:\".
- Only the desktop and This PC are there beside folders. Browsing for a
  computer or a printer returns NULL and says so once in the log.

## Inferred

Learn does not say these, and no native run was made:

- The root is selected before `BFFM_INITIALIZED` is sent, and
  `BFFM_SELCHANGED` for it comes after, if the callback chose nothing else.
- A selection that does not exist leaves the selection as it was.
- When the callback answers 0 to `BFFM_VALIDATEFAILED`, the dialog is cancelled.
  A wrong name without `BIF_VALIDATE` gives the selected folder.

## A list box's horizontal bar

A list box made with `WS_HSCROLL` shows its horizontal bar only while its
extent is wider than the list, or with `LBS_DISABLENOSCROLL`. It showed one
from the start, with nothing to scroll, in every Delphi program's list.

## Ruled out

- The file dialog's folder picker (D753) in its place: it has neither a root
  nor the callback, which NSIS uses to set the first folder.

Cases `m11_browse` and `m11_wow64_browse`; `m11_dialog_look` for the list box.
