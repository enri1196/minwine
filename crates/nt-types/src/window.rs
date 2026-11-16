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
pub const LAST: u32 = QUEUE;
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
