# Native run D14 of the typing work

Run 52182834466 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit c03c08551 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: what does a drop target hear that is revoked, replaced or registered during a drag? Both widths answer alike:

- A target that is registered for the window under the pointer is not entered while the pointer stays over that window,
  whether the window had another target before or none (`drag-replaces-itself`, `drag-registers-late`).
- A target that was revoked hears no `DragLeave` when the pointer goes to another window (`drag-revokes-itself`).
- When the source drops over a target that was revoked, the target hears `DragLeave` and no `Drop`; the drag is
  `DRAGDROP_S_DROP` without an effect. When the source cancels, it hears `DragLeave` (`drops-on-revoked`,
  `cancels-on-revoked`).

`menu-meanwhile` fails as in run D12.
