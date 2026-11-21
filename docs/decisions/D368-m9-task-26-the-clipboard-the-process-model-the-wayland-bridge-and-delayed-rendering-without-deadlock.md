# D368. M9 Task 26: the clipboard: the process model, the Wayland bridge and delayed rendering without deadlock

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D382, D383, D403
- **Superseded by:** —

**Context.** The task asks for open, close, empty, set, get, enumeration,
availability, CF_UNICODETEXT with the CF_TEXT, CF_OEMTEXT and CF_LOCALE
conversions, ownership, HGLOBAL transfer, registered formats, delayed
rendering (WM_RENDERFORMAT, WM_RENDERALLFORMATS), lost ownership
(WM_DESTROYCLIPBOARD), the owner going away, data exchanged with another
Wayland client, and never deadlocking the SDL owner while it asks a guest
owner for data. Native run r3 of `m9_focus_probe` (run 44389690549) traced
the `cb-*` family, including a child process that sets the clipboard and
exits. The pinned SDL 3.4.20 source (`SDL_waylanddatamanager.c`,
`SDL_clipboard.c`) shows how SDL serves and reads Wayland selections.

**Decision: the process clipboard** (Windows-local logic, in the runtime,
one per process).
- *State:* the opener (thread and window, or none), the owner window, the
  sequence number, and an ordered list of formats, each with a guest
  HGLOBAL, a "delayed" mark, or a "synthesized" mark. The handles are the
  program's own GlobalAlloc handles: GetClipboardData returns the handle
  SetClipboardData took (`cb-get-unicode-open same`), and EmptyClipboard
  frees them (`cb-h1-after-empty freed`).
- *Rules from r3:* every function but OpenClipboard needs the clipboard
  open by the calling thread, else ERROR_CLIPBOARD_NOT_OPEN (1418)
  (`cb-*-closed`), including EmptyClipboard by a thread that did not open
  it (`cb-other-empty-while-open`). OpenClipboard by the opening thread
  again succeeds unless the window changes to NULL (ERROR_ACCESS_DENIED,
  `cb-open-again-null`); by another thread while open, ERROR_ACCESS_DENIED.
  EmptyClipboard makes the opener's window the owner (0 if opened with
  NULL), sends WM_DESTROYCLIPBOARD to the previous owner
  (`cb-other-takes-trace W.destroycb`), frees the handles and adds 1 to the
  sequence; SetClipboardData adds 1 and returns the handle; CloseClipboard
  after changes adds the synthesized formats and 1 per synthesized format
  (`cb-seq-after-close 3`); reading changes nothing. Format 0 is refused
  with 1418, a handle that is not a global with ERROR_INVALID_HANDLE (6).
- *Synthesized text* appears at CloseClipboard, not before
  (`cb-formats-open 13`): from CF_UNICODETEXT, CF_LOCALE, CF_TEXT and
  CF_OEMTEXT, enumerated in that order (`cb-formats 13 16 1 7`); from
  CF_TEXT, CF_LOCALE, CF_OEMTEXT and CF_UNICODETEXT (`1 16 7 13`). The
  conversions use the process's ANSI and OEM code pages through the
  NLS tables (1252 and 437 in r3, unmappable characters as `?`); CF_LOCALE
  is the thread locale as a 4-byte LCID. A synthesized handle is made at
  its first GetClipboardData and is a new handle (`other`), freed with the
  rest. Asking for a format that is absent returns 0 and ERROR_NOT_FOUND
  (1168).
- *Delayed rendering* (`cb-set-delayed`, `cb-other-get-delayed*`,
  `cb-self-get-unrendered*`): SetClipboardData(format, NULL) by the owner
  marks the format delayed and returns 0 with the last error untouched.
  GetClipboardData of a delayed format sends WM_RENDERFORMAT to the owner
  window (a waiting send to its thread, or a direct call on its own
  thread); the owner's SetClipboardData during it stores the data without
  the clipboard being open, and GetClipboardData returns it. A render that
  stores nothing leaves the format delayed: GetClipboardData returns 0 and
  the next request sends WM_RENDERFORMAT again. Synthesized formats of a
  delayed source render the source once.
- *The owner going away.* DestroyWindow of the owner sends
  WM_RENDERALLFORMATS before WM_DESTROY; inside it OpenClipboard with the
  owner succeeds, SetClipboardData stores, and afterwards the owner is 0,
  the rendered formats stay and the still delayed ones are dropped
  (`cb-destroy-owner-trace`, `cb-*-after-destroy`). When the owning process
  ends without destroying the window, its immediate data stays and its
  delayed formats are dropped (`cb-child-*`); see the Wayland rule below for
  what "stays" can mean here.
- *Listeners and viewers.* AddClipboardFormatListener registers a window
  once (twice: ERROR_INVALID_PARAMETER; RemoveClipboardFormatListener of
  one not registered: the same); a change (a CloseClipboard after a
  change, or a change from another client) posts WM_CLIPBOARDUPDATE; an
  open and close with no change posts nothing. SetClipboardViewer adds a
  window at the head of the viewer chain, sends it WM_DRAWCLIPBOARD at once
  and returns the next viewer; a change sends WM_DRAWCLIPBOARD to the head;
  ChangeClipboardChain unlinks the window (removing the only viewer sent
  nothing, `cb-viewer-remove-trace -`); with more viewers it sends
  WM_CHANGECBCHAIN to the head, as documented.
  GetClipboardSequenceNumber starts at 0 in a new process (`cb-seq-start
  zero`; Windows' is per window station and a fresh runner's was 0).
- *Registered formats* share the atom table with RegisterWindowMessage
  (`cb-register-windowmessage-same`): names are case-insensitive, start at
  0xC000, the A and W forms agree, an empty name returns 0 and a NULL name
  is ERROR_INVALID_PARAMETER. GetClipboardFormatNameA/W of a predefined
  format is ERROR_INVALID_PARAMETER, of a value never registered
  ERROR_INVALID_HANDLE, with a zero-length buffer ERROR_INSUFFICIENT_BUFFER.
  The atom table is per process (D334).
- GetClipboardOwner and GetOpenClipboardWindow name windows of this process
  only; while another client owns the Wayland selection the owner is 0.

**Decision: the Wayland bridge.**
- *Publishing.* After a CloseClipboard that changed the clipboard,
  user32 passes the bytes of each format the native side can carry to the
  runtime (GlobalLock in the guest, the bytes copied by the bridge), and
  the runtime asks the platform owner to set the selection with
  `SDL_SetClipboardData`, offering the MIME types of every format,
  rendered or delayed: CF_UNICODETEXT (and so CF_TEXT and CF_OEMTEXT) as
  `text/plain;charset=utf-8`, `text/plain` and `UTF8_STRING` (UTF-8, no
  terminating NUL); every other format as
  `application/x-minwine-clipboard;format=<name>` (registered names, or
  `CF_<number>` for predefined ones), so minwine processes exchange them
  through the compositor. No other mapping is made until a target needs
  it (images and `text/html` are not offered).
- *Serving another client* happens in SDL's data-source callback on the
  original main thread (SDL calls it from the Wayland dispatch and writes
  the result to the peer's pipe). The callback reads only the runtime's
  byte snapshot and never calls guest code. For a delayed format it does
  the one bounded wait described next.
- *The render wait and why it cannot deadlock.* The callback queues a
  WM_RENDERFORMAT for the owner window as a notify send (the main thread
  never waits on a send) and waits, at most 1000 ms, for one of: the
  render stored the format (it answers with the bytes); the render
  finished without storing it, or the owner thread exited (it answers with
  no data); the owner thread submitted a platform command (it answers with
  no data at once); the deadline (no data). The main thread waits only for
  that one thread and abandons the wait the moment that thread needs the
  main thread, so a cycle of waits is impossible; other threads' platform
  commands wait at most the deadline. The guest render runs on the owner's
  thread as on Windows, with no lock held across it (D332's sent-message
  path). A peer that gets no data receives an empty transfer, the only
  answer Wayland allows once a type was offered; the diagnostics record
  each such render failure.
- *Reading another client's selection.* SDL's clipboard update event
  (owner = another client) ends the process's ownership: the previous
  owner gets WM_DESTROYCLIPBOARD, the sequence number advances, listeners
  and viewers are told, and the available formats become those the
  offered MIME types map to (text gives CF_UNICODETEXT and its synthesized
  formats; the minwine MIME type gives its format). GetClipboardData of
  such a format asks the platform owner for `SDL_GetClipboardData` (SDL
  reads the peer's pipe on the main thread, bounded by SDL's own 5 s
  timeout per read) and stores the result in a new HGLOBAL owned by the
  clipboard until the next change. The calling thread waits; the main
  thread waits only on the other client, never on a guest.
- *What Wayland withholds.* A client receives selection offers only while
  it has keyboard focus, and the compositor may ignore a selection set
  without a recent input serial (SDL uses the last one it saw). So
  IsClipboardFormatAvailable reflects the last offer the process saw, and
  a set made before any input may not reach other clients; neither is
  reported by the protocol, and the restriction matrix (D376) lists both.
- *Process exit.* When the process ends, its Wayland data source ends
  with it, and other clients keep the data only if a clipboard manager
  took it. Windows keeps the rendered data (r3, `cb-child-*`). Keeping it
  without a manager needs a process that outlives the program and sets the
  selection through a data-control protocol, which SDL does not provide;
  that is not done here and is recorded as a difference. Inside one
  process the r3 rules hold exactly.
- The primary selection is not used: Windows has none, and no target asks
  for it.

**Rules out:** calling guest code from the SDL callback; an unbounded wait
on the main thread; posting a pointer or a guest handle to another
process; offering formats the bridge cannot serve; a success answer for a
transfer that delivered no data.
