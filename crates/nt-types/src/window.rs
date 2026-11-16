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
pub const LAST: u32 = ERASE_DONE;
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
