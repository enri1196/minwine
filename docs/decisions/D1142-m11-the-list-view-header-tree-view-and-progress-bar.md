# D1142. M11: the list view, header, tree view and progress bar

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

comctl32 has four more window classes, for both widths: `SysListView32`,
`SysHeader32`, `SysTreeView32` and `msctls_progress32`. An NSIS installer's
component page is a tree view and its last page a progress bar and a list
view; most desktop programs have a list or a tree. They are built as D440's
classes are: a heap block of state at the window's extra bytes, drawing
through gdi32 and user32, the classic look, no visual styles.

What decides where things are and what a click or key selects is in the host
crate `controls` (`listview`, `treeview`, `progress`), with its tests; the
guest DLL has the messages, the notifications and the drawing.

- *List view.* The icon, report, small icon and list views; items and further
  columns; text, images and states the parent keeps (callbacks); lists whose
  items the parent keeps (LVS_OWNERDATA); the sorting styles and
  LVM_SORTITEMS(EX); check boxes, grid lines, whole rows and images in further
  columns; custom drawing and owner drawing. The columns are the items of its
  header, a child window, as on Windows.
- *Tree view.* An HTREEITEM is a small number, not an address, so a program's
  wrong handle is an error and not a wild read. Of the two rules Learn gives
  for TVM_EXPAND, both hold: it tells the parent only the first time
  (TVIS_EXPANDEDONCE), and the user's own expanding tells it each time.
- *State images.* A list view's state image 1 is its list's first image; a
  tree view's is the second, the first being unused.
- *Not there yet:* label editing, groups, tiles, dragging a rectangle round a
  list's items, positions a program gives to icons, dragging header items,
  the insertion mark, and tree items higher than one row. A message for one
  of them gets DefWindowProc's 0, and LVM_SETVIEW with LV_VIEW_TILE -1.

Two things around them:

- *Hidden pages.* A child window's DCs draw nothing while it or a window
  above it is hidden: their visible region is empty (this amends D366, whose
  DCs draw in the top-level frame). An installer makes a page hidden at the
  corner of its window and moves it before it shows it, and the page's
  progress bar had drawn over the window's banner.
- *shlwapi's `IsOS` (#437) and shell32's `IsUserAnAdmin` (#680).* NSIS asks
  for both by ordinal. Without `IsOS(OS_WOW6432)` it takes Windows for a
  32-bit one, so `$PROGRAMFILES64` was `C:\Program Files (x86)` and the
  Notepad++ installer took its own copy there for the 64-bit version. `IsOS`
  answers for NT, 2000 and XP or later, workstation or server, the home
  edition and WOW64; the other questions, about older Windows and about
  features minwine does not have, are FALSE. `IsUserAnAdmin` is
  CheckTokenMembership with the Administrators group (Learn), which is
  enabled when the process runs elevated (D1138).

Tests: `m11_list_tree` and `m11_wow64_list_tree`; `m11_setup_calls` and
`m11_wow64_setup` for the two functions.
