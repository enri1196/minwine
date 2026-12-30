# D376. M9 Task 26: the Wayland restriction matrix for focus, clipboard, cursor, popups and identity

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D384, D385, D406, D407, D410, D432, D437, D438, D442, D443, D599, D726, D1646
- **Superseded by:** —

**Context.** The task asks for Wayland's limits to be documented, keeping
apart what a protocol or API does not offer, what a compositor may refuse
by policy, and what minwine keeps as Windows-local logic, and for the
limits to be observable in diagnostics. D366 to D375 each name the limits
they meet; this entry collects them. It describes the pinned stack (SDL
3.4.20 on Wayland, D217, D225) and the COSMIC compositor used for the
physical runs; Task 43's Appendix A worksheet records negotiated protocol
versions.

**Categories.** *Absent (protocol):* no Wayland protocol offers it.
*Absent (SDL):* a protocol exists but the pinned SDL does not expose it,
and minwine makes no Wayland calls of its own (D337). *Policy:* the
protocol exists and the compositor may refuse, often without telling the
client. *Windows-local:* minwine keeps the Windows behaviour inside the
process and nothing native corresponds.

| Windows behaviour | Category | What minwine does | Decision |
|---|---|---|---|
| Absolute position and z-order of toplevels | Absent (protocol) | Logical positions and z-order kept per process; the compositor places toplevels | D340, D341, D366 |
| Foreground window of another process | Absent (protocol) | GetForegroundWindow is 0 while another client has the focus; WM_ACTIVATEAPP names thread 0 | D367 |
| SetForegroundWindow from the foreground process | Policy | Raise asked with an xdg-activation token and the last input serial; a denial sends no event, so the outcome is reported unconfirmed | D367 |
| Foreground from a background process | Windows-local, then policy | Refused (FALSE) as on Windows; attention asked with a token without serial | D367 |
| First window at startup | Policy | Activated with the launcher's `XDG_ACTIVATION_TOKEN`; "native focus not seen" reported if no focus ever arrives | D367 |
| Minimized state and restore by the user | Absent (protocol) | Minimize asked; no minimized state is observed | D341 |
| Clipboard offers while unfocused | Absent (protocol) | Availability reflects the last offer seen with keyboard focus | D368 |
| Setting the clipboard without recent input | Policy | Set with the last serial SDL saw; a refusal is not reported by the protocol | D368 |
| Clipboard data after the owner exits | Absent (SDL) | Kept only by a clipboard manager; data-control protocols are not in SDL | D368 |
| Unrendered delayed format for another client | Windows-local | One bounded render wait on the main thread; an empty transfer on failure, logged | D368 |
| Formats other clients understand | Absent (protocol) | Text as UTF-8; other formats only between minwine processes under a private MIME type | D368 |
| Menu closing on a click in another client | Absent (SDL) | No popup grab in SDL; closed on the owner's focus loss instead | D370 |
| Popup at an exact screen position | Policy | Positioned relative to the parent; the compositor may slide or flip it | D370 |
| Cursor shape outside the process's surfaces, global cursor position | Absent (protocol) | Cursor set only over own surfaces; GetCursorPos is Task 28's | D369 |
| Inverting (XOR) monochrome cursor pixels | Absent (protocol) | Drawn black | D369 |
| System cursor images | Windows-local | The desktop theme's shapes on screen; minwine's own images for GetIconInfo and DrawIconEx | D369 |
| Drag and drop with other clients | Absent (SDL) | Drags stay inside the starting toplevel; drops from others not delivered in this task | D373 |
| Window icon in the task list | Policy and Absent (protocol) | `xdg-toplevel-icon-v1` when offered; otherwise the desktop entry's icon | D375 |
| App identity in launchers | Windows-local | App id set; desktop entry written only on request | D375 |
| Windows, atoms and clipboard owners of other processes | Windows-local | Per process; never a handle of another process | D334 |
| Display mode changes | Absent (protocol) | Emulated per process | D342 |

**Diagnostics.** Each row that is met at run time is logged once per
process and kind on the runtime's log as `restriction <row-id>
<category>: <detail>` (row ids are the lower-case first words, such as
`foreground-denied` or `clipboard-unfocused`), with the window's app id;
the `m9_focus` fixture's physical mode prints them, and Task 43's worksheet
cites them.

**Rules out:** reporting a native result minwine did not observe;
merging a policy denial with an absent protocol in reports; working around
a compositor policy with a second display connection or protocol calls
outside SDL.
