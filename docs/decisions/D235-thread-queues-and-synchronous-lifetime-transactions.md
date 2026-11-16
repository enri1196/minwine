# D235. Thread queues and synchronous lifetime transactions

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** —
- **Amended by:** D329
- **Superseded by:** —

Recorded 2026-11-08 before implementation. nt-layer owns one lazy queue per
Windows TID within the process, including HWND-less posts and a coalesced quit
code. Peek supports remove/no-remove, HWND/thread-only and inclusive message
filters; quit bypasses filters after ordinary matching messages. Get returns
positive/zero/-1 and blocks with bounded platform polling while waiting for
native close/expose/configure events. Unified NT queue waits/sent envelopes
remain Tasks 06/23. Create reserves class/window state, creates an SDL object,
then calls WM_NCCREATE and WM_CREATE synchronously on the Windows owner.
Rejection or a reentrant destroy rolls back; successful destroy sends WM_DESTROY
then WM_NCDESTROY before releasing native/state resources. WM_CLOSE's default
handler destroys only that window and never exits the process or posts quit.
The application chooses PostQuitMessage. Reentrant callbacks see coherent
creating/destroying state and no mutex is held across them.

Authority: Microsoft [WM_CREATE](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-create),
[WM_NCCREATE](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-nccreate),
[GetMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getmessagew),
and [PostQuitMessage](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-postquitmessage).
Native Windows capture is required separately; documentation is not capture.
