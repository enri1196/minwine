//! Private user32 bridge (D233). Fixed 12 scalar slots; never native pointers.
//! Since M9 Task 23 window procedures are called by user32 itself: the
//! bridge hands it sent work, callbacks and procedures to call.
pub const REGISTER: u32 = 1;
pub const UNREGISTER: u32 = 2;
/// `[CREATESTRUCTW*]`: reserve the window and its native surface; user32
/// then sends WM_NCCREATE and WM_CREATE and ends with [`CREATE_DONE`].
pub const CREATE: u32 = 3;
/// `[hwnd]`: the window is being destroyed (user32 sends WM_DESTROY and
/// WM_NCDESTROY, then [`DESTROY_DONE`]).
pub const DESTROY: u32 = 4;
pub const SHOW: u32 = 5;
pub const POST: u32 = 6;
pub const QUIT: u32 = 7;
/// `[MSG*, hwnd, min, max, flags, record*]`: one PeekMessage step.
pub const PEEK: u32 = 8;
/// As [`PEEK`], blocking until there is something.
pub const GET: u32 = 9;
/// `[hwnd, message, wparam, lparam, record*]`: the procedure to dispatch to.
pub const DISPATCH: u32 = 10;
/// `[hwnd, message, wparam, lparam]`: DefWindowProc's host part.
pub const DEFAULT: u32 = 11;
pub const LONG: u32 = 12;
pub const CLASS_LONG: u32 = 13;
pub const TRANSLATE: u32 = 14;
/// `[hwnd, ok]`: creation ended (ok 0 rolls it back).
pub const CREATE_DONE: u32 = 15;
/// `[hwnd]`: the window's notifications were sent; release it.
pub const DESTROY_DONE: u32 = 16;
/// `[hwnd, record*]`: the procedure of a window of this thread.
pub const PROC: u32 = 17;
/// `[hwnd, message, wparam, lparam, flags, timeout, proc, data, record*]`.
pub const SEND: u32 = 18;
/// `[id, record*]`: wait for a send's reply, serving sent work meanwhile.
pub const SEND_WAIT: u32 = 19;
/// `[id, result]`: sent work's window procedure returned.
pub const RECEIVED: u32 = 20;
/// `[result]`: ReplyMessage.
pub const REPLY: u32 = 21;
pub const IN_SEND: u32 = 22;
/// `[count, handles*, timeout, mask, flags]`: MsgWaitForMultipleObjectsEx;
/// the value is an NTSTATUS.
pub const MSGWAIT: u32 = 23;
pub const QUEUE_STATUS: u32 = 24;
pub const INPUT_STATE: u32 = 25;
pub const SET_TIMER: u32 = 26;
pub const KILL_TIMER: u32 = 27;
pub const POST_THREAD: u32 = 28;
/// `[which]`: 0 GetMessageTime, 1 GetMessagePos, 2 GetMessageExtraInfo.
pub const MESSAGE_INFO: u32 = 29;
pub const IS_UNICODE: u32 = 30;
/// `[value, record*]`: the procedure behind a procedure handle.
pub const CALL_PROC: u32 = 31;
/// `[hwnd, id, proc]`: does that timer exist?
pub const TIMER_PROC: u32 = 32;
/// `[]`: give the calling thread its message queue.
pub const QUEUE: u32 = 33;

// M9 Task 24 (D335 to D338): painting (user32) and GDI (gdi32). Handles of
// GDI objects are the host table's; DIB section bits are guest memory
// gdi32 allocates and frees.

/// `[hwnd, RECT*]`: GetClientRect.
pub const CLIENT_RECT: u32 = 34;
/// `[hwnd, whole]`: GetDC (0) or GetWindowDC (1); hwnd 0 is the screen.
pub const GET_DC: u32 = 35;
/// `[hwnd, hdc]`: ReleaseDC.
pub const RELEASE_DC: u32 = 36;
/// `[hwnd, PAINTSTRUCT*, record*]`: BeginPaint's host part; the record's
/// HWND slot is 1 when WM_NCPAINT is due, MESSAGE 1 when the background
/// needs WM_ERASEBKGND (user32 sends both, then sets fErase), EXTRA 1 when
/// an earlier WM_ERASEBKGND was not handled (fErase without a message).
pub const BEGIN_PAINT: u32 = 37;
/// `[hwnd, PAINTSTRUCT*]`: EndPaint.
pub const END_PAINT: u32 = 38;
/// `[hwnd, RECT* or 0, HRGN or 0, RDW_* flags]`: InvalidateRect,
/// ValidateRect and RedrawWindow's region part.
pub const INVALIDATE: u32 = 39;
/// `[hwnd, RECT* or 0]`: GetUpdateRect (the erase is [`ERASE_NOW`]).
pub const UPDATE_RECT: u32 = 40;
/// `[hwnd, HRGN]`: GetUpdateRgn.
pub const UPDATE_RGN: u32 = 41;
/// `[hwnd, record*]`: a pending WM_NCPAINT and erase now: the record's
/// HWND slot is 1 for WM_NCPAINT, PROC a DC on the update region for
/// WM_ERASEBKGND (0 for none), which user32 releases.
pub const ERASE_NOW: u32 = 42;
/// `[hwnd]`: does UpdateWindow have a WM_PAINT to send?
pub const PAINT_PENDING: u32 = 43;
/// `[index]`: GetStockObject.
pub const GDI_STOCK: u32 = 44;
/// `[hdc]`: CreateCompatibleDC.
pub const GDI_CREATE_DC: u32 = 45;
/// `[hdc, free*]`: DeleteDC; `free` gets DIB bits to free (base, size).
pub const GDI_DELETE_DC: u32 = 46;
/// `[w, h, planes, bpp, bits*]`: CreateBitmap.
pub const GDI_CREATE_BITMAP: u32 = 47;
/// `[hdc, w, h]`: CreateCompatibleBitmap.
pub const GDI_COMPAT_BITMAP: u32 = 48;
/// `[hdc, BITMAPINFO*, usage, out*]`: a DIB section's size in out[0];
/// out[1] bit 0: leave `*ppvBits` alone on failure; bit 1: set
/// ERROR_INVALID_PARAMETER on success.
pub const GDI_DIB_PREPARE: u32 = 49;
/// `[hdc, BITMAPINFO*, usage, bits]`: the section over bits gdi32 allocated.
pub const GDI_DIB_CREATE: u32 = 50;
/// `[hdc, object, free*]`: SelectObject.
pub const GDI_SELECT: u32 = 51;
/// `[object, free*]`: DeleteObject.
pub const GDI_DELETE: u32 = 52;
/// `[object, cb, buffer*, ansi]`: GetObjectW/A.
pub const GDI_OBJECT: u32 = 53;
/// `[hdc, index]`: GetDeviceCaps.
pub const GDI_CAPS: u32 = 54;
/// `[COLORREF]`: CreateSolidBrush.
pub const GDI_BRUSH: u32 = 55;
/// `[left, top, right, bottom]`: CreateRectRgn.
pub const GDI_RECT_RGN: u32 = 56;
/// `[hdc, x, y, w, h, rop]`: PatBlt.
pub const GDI_PATBLT: u32 = 57;
/// `[hdc, RECT*, brush]`: user32's FillRect.
pub const GDI_FILL_RECT: u32 = 58;
/// `[dst, x, y, w, h, src, sx, sy, sw, sh, rop, stretch]`: BitBlt and StretchBlt.
pub const GDI_BLT: u32 = 59;
/// `[hdc, x, y, w, h, xs, ys, start, lines, bits*, BITMAPINFO*, usage]`.
pub const GDI_SET_DIBITS: u32 = 60;
/// `[args*]`: StretchDIBits' thirteen arguments in a guest array.
pub const GDI_STRETCH_DIBITS: u32 = 61;
/// `[hdc, hbm, start, lines, bits*, BITMAPINFO*, usage]`: GetDIBits.
pub const GDI_GET_DIBITS: u32 = 62;
/// `[hwnd, hdc, erased]`: [`ERASE_NOW`]'s WM_ERASEBKGND returned; release
/// the DC, and remember a background nobody erased (BeginPaint's fErase).
pub const ERASE_DONE: u32 = 63;

// M9 Task 25 (D339 to D343): DPI awareness, metrics, monitors, display
// modes and window geometry. Coordinates are in the calling thread's DPI
// view; the host converts.

/// `[selector, a, b]`: the DPI functions ([`dpi`] selectors).
pub const DPI: u32 = 64;
/// `[index, dpi, for_dpi]`: GetSystemMetrics (`for_dpi` 0) or
/// GetSystemMetricsForDpi; the value is the metric as an i32.
pub const METRICS: u32 = 65;
/// `[record*, style, menu, ex_style, dpi, for_dpi]`: AdjustWindowRect(Ex)(ForDpi):
/// the frame's thickness (left, top, right, bottom) into the record; user32
/// grows the RECT itself.
pub const ADJUST: u32 = 66;
/// `[action, uiparam, pv, winini, dpi, for_dpi, ansi]`: SystemParametersInfo's subset.
pub const SPI: u32 = 67;
/// `[out*, capacity, clip RECT* or 0]`: the monitors, 24 bytes each
/// (HMONITOR, RECT); the value is how many there are.
pub const MONITORS: u32 = 68;
/// `[hmonitor, MONITORINFO(EX)*, ansi, cbSize]`: GetMonitorInfoW/A (user32
/// reads cbSize, so a NULL pointer faults in the guest, run r2).
pub const MONITOR_INFO: u32 = 69;
/// `[kind, a, b, flags]`: MonitorFromPoint (kind 0: a x, b y),
/// MonitorFromRect (1: a RECT* or 0) or MonitorFromWindow (2: a hwnd).
pub const MONITOR_FROM: u32 = 70;
/// `[hmonitor, type, x*, y*]`: GetDpiForMonitor (types 0 to 2) and the
/// scale factors (type 100: GetScaleFactorForMonitor into x*; 101:
/// GetScaleFactorForDevice, hmonitor being the device type); the value is
/// an HRESULT or the factor.
pub const MONITOR_DPI: u32 = 71;
/// `[device name* or 0, index, DISPLAY_DEVICE*, flags, ansi]`.
pub const DISPLAY_DEVICE: u32 = 72;
/// `[device name* or 0, mode, DEVMODE*, flags, ex, ansi]`: EnumDisplaySettings(Ex).
pub const DISPLAY_SETTINGS: u32 = 73;
/// `[device name* or 0, DEVMODE* or 0, hwnd, flags, lparam, ansi]`:
/// ChangeDisplaySettings(Ex); the value is the DISP_CHANGE code.
pub const CHANGE_DISPLAY: u32 = 74;
/// `[hwnd, RECT*]`: GetWindowRect.
pub const WINDOW_RECT: u32 = 75;
/// `[from, to, POINT*, count]`: MapWindowPoints (the value is its result).
pub const MAP_POINTS: u32 = 76;
/// `[hwnd, after, x, y, cx, cy, flags, WINDOWPOS*, source]`: SetWindowPos
/// begins; WINDOWPOS is filled; the value is [`pos`] bits.
pub const POS_BEGIN: u32 = 77;
/// `[hwnd, MINMAXINFO*]`: the default MINMAXINFO; the value is 1 when
/// WM_GETMINMAXINFO is sent for this window.
pub const POS_MINMAX: u32 = 78;
/// `[WINDOWPOS*, MINMAXINFO* or 0, NCCALCSIZE_PARAMS*]`: the new rectangle
/// after WM_WINDOWPOSCHANGING; the value is [`pos`] bits.
pub const POS_CALC: u32 = 79;
/// `[WINDOWPOS*, NCCALCSIZE_PARAMS*]`: apply; WINDOWPOS's flags become
/// WM_WINDOWPOSCHANGED's; the value is [`pos`] bits.
pub const POS_COMMIT: u32 = 80;
/// `[hwnd, WINDOWPOS*, record*]`: DefWindowProc's WM_WINDOWPOSCHANGED:
/// record slot 1 WM_MOVE's lParam, 2 WM_SIZE's wParam, 3 its lParam; the
/// value is [`pos`] bits (MOVE, SIZE).
pub const POS_DEFAULT: u32 = 81;
/// `[hwnd, RECT*]`: DefWindowProc's WM_NCCALCSIZE: the window rectangle
/// becomes the client rectangle.
pub const NCCALC_DEFAULT: u32 = 82;
/// `[hwnd, command, record*, source]`: ShowWindow's plan: the value is the
/// previous visibility (24 or 0, run r2); record: 0 [`show`] bits,
/// 1 x, 2 y, 3 cx, 4 cy, 5 SetWindowPos flags.
pub const SHOW_PLAN: u32 = 83;
/// `[hwnd, WINDOWPLACEMENT*, set]`: Get/SetWindowPlacement's host part.
pub const PLACEMENT: u32 = 84;
/// `[hwnd, step, ptr]`: creation geometry: step 0 the window rectangle
/// into RECT* after WM_GETMINMAXINFO (ptr a MINMAXINFO or 0) then RECT*;
/// step 1 the client from WM_NCCALCSIZE (RECT*); step 2 WM_SIZE/WM_MOVE
/// due now (record*, as [`POS_DEFAULT`]).
pub const CREATE_GEOMETRY: u32 = 85;
/// `[hwnd, command]`: ShowWindowAsync.
pub const SHOW_ASYNC: u32 = 86;
/// `[]`: GetDesktopWindow.
pub const DESKTOP: u32 = 87;
/// `[hwnd, which]`: IsIconic (0), IsZoomed (1).
pub const WINDOW_STATE: u32 = 88;
/// `[hwnd, RECT*, record*]`: the DPI change sent to a window: record slot
/// 1 the new DPI, 2 1 for per-monitor v2 (WM_GETDPISCALEDSIZE first); RECT
/// the suggested window rectangle.
pub const DPI_CHANGE: u32 = 89;

// M9 Task 04 follow-up (D344): window state, window text and parents.

/// `[hwnd, which]`: a window's state ([`query`] selectors); the value is
/// the answer, with the Win32 error of a bad window.
pub const QUERY: u32 = 90;
/// `[hwnd, enable]`: EnableWindow's style change, made only when the state
/// changes; the value is 1 if the window was disabled before.
pub const ENABLE: u32 = 91;
/// `[hwnd, selector, ptr, count]`: the window's text ([`text`] selectors).
pub const TEXT: u32 = 92;
/// `[hwnd, parent]`: SetParent; the value is the previous parent (the
/// desktop window for a top-level window).
pub const SET_PARENT: u32 = 93;
pub const LAST: u32 = SET_PARENT;

/// [`QUERY`] selectors.
pub mod query {
    /// IsWindow: 1 for a window of this process, 0 (no error) otherwise.
    pub const IS_WINDOW: u64 = 0;
    /// IsWindowVisible: WS_VISIBLE on the window and every ancestor.
    pub const VISIBLE: u64 = 1;
    /// IsWindowEnabled: no WS_DISABLED.
    pub const ENABLED: u64 = 2;
    /// GetWindowThreadProcessId's thread id.
    pub const THREAD: u64 = 3;
    /// GetWindowThreadProcessId's process id.
    pub const PROCESS: u64 = 4;
    /// GetParent: the parent of a child, the owner of a popup, else 0.
    pub const PARENT: u64 = 5;
}

/// [`TEXT`] selectors. The text is UTF-16; user32 converts for ANSI.
pub mod text {
    /// `[ptr or 0]`: set the text (a NUL-terminated string, 0 for empty).
    pub const SET: u64 = 0;
    /// `[buffer, count]`: copy at most `count - 1` units and a NUL; the
    /// value is the units copied (0 and nothing written for count 0).
    pub const GET: u64 = 1;
    /// The text's length in units.
    pub const LENGTH: u64 = 2;
}

/// [`DPI`] selectors.
pub mod dpi {
    /// GetThreadDpiAwarenessContext.
    pub const THREAD: u64 = 0;
    /// `[ctx]`: SetThreadDpiAwarenessContext; the old value.
    pub const SET_THREAD: u64 = 1;
    /// `[ctx]`: SetProcessDpiAwarenessContext.
    pub const SET_PROCESS: u64 = 2;
    /// `[value]`: shcore's SetProcessDpiAwareness (an HRESULT).
    pub const SET_SHCORE: u64 = 3;
    /// SetProcessDPIAware.
    pub const SET_AWARE: u64 = 4;
    /// GetProcessDpiAwareness's value of this process.
    pub const PROCESS: u64 = 5;
    /// `[ctx]`: IsValidDpiAwarenessContext.
    pub const VALID: u64 = 6;
    /// `[ctx]`: GetAwarenessFromDpiAwarenessContext.
    pub const AWARENESS: u64 = 7;
    /// `[ctx]`: GetDpiFromDpiAwarenessContext.
    pub const CONTEXT_DPI: u64 = 8;
    /// `[a, b]`: AreDpiAwarenessContextsEqual.
    pub const EQUAL: u64 = 9;
    /// `[hwnd]`: GetWindowDpiAwarenessContext.
    pub const WINDOW: u64 = 10;
    /// `[hwnd]`: GetDpiForWindow.
    pub const WINDOW_DPI: u64 = 11;
    /// GetDpiForSystem.
    pub const SYSTEM: u64 = 12;
    /// `[awareness + 1 or 0, gdi scaling]`: the manifest's, at user32's attach.
    pub const MANIFEST: u64 = 13;
    /// `[hwnd]`: EnableNonClientDpiScaling.
    pub const NONCLIENT: u64 = 14;
    /// `[hwnd]`: before a window procedure the system calls, the thread
    /// takes the window's context; the old context to restore with
    /// [`SET_THREAD`] afterwards, or 0 when they were the same.
    pub const ENTER: u64 = 15;
}

/// SetWindowPos steps ([`POS_BEGIN`] to [`POS_DEFAULT`]).
pub mod pos {
    /// Send WM_WINDOWPOSCHANGING.
    pub const CHANGING: u64 = 1;
    /// Send WM_GETMINMAXINFO (then [`super::POS_CALC`] with it).
    pub const MINMAX: u64 = 2;
    /// Send WM_NCCALCSIZE(TRUE).
    pub const NCCALC: u64 = 4;
    /// Nothing changes: stop.
    pub const DONE: u64 = 8;
    /// Send WM_NCPAINT and WM_ERASEBKGND now.
    pub const ERASE: u64 = 16;
    /// Send WM_WINDOWPOSCHANGED.
    pub const CHANGED: u64 = 32;
    /// DefWindowProc sends WM_MOVE.
    pub const MOVE: u64 = 64;
    /// DefWindowProc sends WM_SIZE.
    pub const SIZE: u64 = 128;
    /// SetWindowPos's source: a program (0), the compositor (1).
    pub const FROM_COMPOSITOR: u64 = 1;
}

/// ShowWindow's plan bits ([`SHOW_PLAN`]).
pub mod show {
    /// Send WM_SHOWWINDOW(wParam = [`VISIBLE`] set).
    pub const SHOWWINDOW: u64 = 1;
    pub const VISIBLE: u64 = 2;
    /// Send WM_QUERYOPEN first (restoring a minimized window).
    pub const QUERYOPEN: u64 = 4;
    /// Send WM_GETMINMAXINFO first (maximizing; then [`super::SHOW_PLAN`]
    /// again with the MINMAXINFO in record slot 6).
    pub const MINMAX: u64 = 8;
    /// Then SetWindowPos with record slots 1 to 5.
    pub const SETPOS: u64 = 16;
    /// Nothing to do.
    pub const NOTHING: u64 = 32;
}

/// Private sent work the host queues on a window's thread (notify sends of
/// these message numbers; user32 handles them instead of the procedure).
pub mod private {
    /// The compositor shows the window on another output: SetWindowPos
    /// (wParam = x | y << 32 in the window's view) onto that monitor, its
    /// size kept (a per-monitor window's size is its WM_DPICHANGED's).
    pub const GEOMETRY: u32 = 0x7FFF_0001;
    /// The window's monitor DPI changed ([`super::DPI_CHANGE`]).
    pub const DPI_CHANGED: u32 = 0x7FFF_0002;
    /// ShowWindowAsync(wParam).
    pub const SHOW: u32 = 0x7FFF_0003;
    /// The compositor minimized (1), maximized (2) or restored (0) it.
    pub const STATE: u32 = 0x7FFF_0004;
    /// A SetWindowPos from another thread of the process (a sync send;
    /// lParam points at its six arguments in the sender's memory).
    pub const SETPOS: u32 = 0x7FFF_0005;
    /// The compositor resized the window: a size only, as [`GEOMETRY`]'s
    /// (the host reads the size again when user32 does it).
    pub const SIZE: u32 = 0x7FFF_0006;
    /// The first private message number.
    pub const FIRST: u32 = 0x7FFF_0000;
}
pub const ARG_BYTES: usize = 96;
pub const RESULT_BYTES: usize = 16;

/// The record user32 passes for answers with more than one value: eight
/// little-endian u64 slots.
pub mod record {
    pub const SIZE: usize = 64;
    pub const KIND: usize = 0;
    pub const HWND: usize = 8;
    pub const MESSAGE: usize = 16;
    pub const WPARAM: usize = 24;
    pub const LPARAM: usize = 32;
    pub const PROC: usize = 40;
    /// [`FLAG_UNICODE`], [`FLAG_ANSI_SOURCE`].
    pub const FLAGS: usize = 48;
    /// A send's id, a callback's data, a reply's result.
    pub const EXTRA: usize = 56;

    pub const EMPTY: u64 = 0;
    pub const MESSAGE_KIND: u64 = 1;
    /// Sent work: call PROC(HWND, MESSAGE, WPARAM, LPARAM), then RECEIVED.
    pub const SENT: u64 = 2;
    /// A callback result: call PROC(HWND, MESSAGE, EXTRA, LPARAM=result).
    pub const CALLBACK: u64 = 3;
    /// A send ended: EXTRA is its result.
    pub const DONE: u64 = 4;
    /// A send to a window of this thread: call PROC yourself.
    pub const LOCAL: u64 = 5;
    /// A send that waits: EXTRA is its id, for SEND_WAIT.
    pub const PENDING: u64 = 6;
    /// A notify or callback send queued on another thread.
    pub const QUEUED: u64 = 7;
    /// DispatchMessage of a WM_TIMER with a registered procedure: call
    /// PROC(HWND, WM_TIMER, WPARAM, time) under the timer guard.
    pub const TIMER: u64 = 8;

    pub const FLAG_UNICODE: u64 = 1;
    pub const FLAG_ANSI_SOURCE: u64 = 2;
}

/// SEND's flags.
pub mod send {
    pub const ANSI: u64 = 1;
    /// 0 SendMessage, 1 SendMessageTimeout, 2 SendNotifyMessage,
    /// 3 SendMessageCallback.
    pub const KIND_SHIFT: u32 = 4;
    pub const SYNC: u64 = 0;
    pub const TIMEOUT: u64 = 1;
    pub const NOTIFY: u64 = 2;
    pub const CALLBACK: u64 = 3;
    /// `SMTO_*` flags.
    pub const SMTO_SHIFT: u32 = 8;
}
