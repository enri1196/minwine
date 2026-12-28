# Native run D37 of the typing work

Run 52367379291 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 7e7a22fdc of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

- `m11_typed_user32`, the test of D1499, in both widths: does Windows do what it expects? It does: no failure.
- `m11_typed_user_probe3`, in both widths: what D35 and D36 left open. Observation only.
  - A window that is made leaves the last error 0 when it is a top-level one with a caption or a vertical scroll bar.
    Another popup and a child leave it. A child with a caption leaves 6.
  - `RemoveProp` of a property whose value is 0 leaves the last error; for one that is not there it is 2.
  - `DefWindowProcA`'s WM_GETTEXT with a size of -1 answers 0 and empties the place.
  - `GetUpdateRgn` of the desktop window answers 1 (NULLREGION), and the region is empty.
  - A child of a window that is getting its WM_NCDESTROY is gone.
  - `CreateWindowEx` makes no child with WS_EX_LAYERED for a program without a manifest for Windows 8.
  - The message numbers that `PostMessage` and `PostThreadMessage` refuse with ERROR_MESSAGE_SYNC_ONLY, and those that
    `SendNotifyMessage` and `SendMessageCallback` refuse. The two sets differ, and WM_NOTIFY, CB_DIR and LB_DIR are in
    neither.
- `m10_edit_text`, whose golden is from Wine: the first native run of it. Windows differs in the messages that can be
  posted (above), and `EM_GETLINE` between the character sets gives an ANSI caller nothing.
