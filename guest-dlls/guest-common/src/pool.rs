//! The thread pool's private layout shared by minwine's ntdll and kernelbase
//! (D268, D691): nothing else may rely on it.

/// A thread-pool callback object: a work item, timer, wait, simple callback
/// or I/O object of ntdll's pool (D75, D268). It is a 184-byte
/// process-heap block, a size a program can see in a heap walk (D688
/// rule 3), and its address is the `PTP_*` the program holds (rule 4).
/// Other threads and the program can reach it, so it is read and written
/// only through `GuestPtr` field projections, never a Rust reference
/// (rule 1); `pending` and `refs` change only atomically, through their
/// fields' addresses.
///
/// Every field is ntdll's, except [`win32_callback`](Self::win32_callback),
/// which is kernelbase's (D691).
#[repr(C)]
#[derive(Debug, Default)]
pub struct TpObject {
    /// What it is: ntdll's `WORK`, `TIMER`, `WAIT`, `SIMPLE` or `IO`.
    pub kind: u32,
    pub _pad0: u32,
    pub callback: u64,
    pub context: u64,
    /// The pool its callbacks run on.
    pub pool: u64,
    /// Its callbacks queued or running, which `TpWaitFor*` waits on.
    pub pending: u64,
    /// Its references: the creator's, one per pending callback, one while
    /// a timer or wait is armed.
    pub refs: u64,
    /// Its cleanup group and the next member of that group.
    pub group: u64,
    pub group_next: u64,
    /// The cleanup group's cancel callback and the environment's
    /// finalization callback.
    pub cancel_callback: u64,
    pub finalize: u64,
    /// Timers: the due time (system time), the period (ms), whether set,
    /// the next timer in the timer list.
    pub due: u64,
    pub period: u32,
    pub set: u32,
    pub timer_next: u64,
    /// Waits: the wait thread and slot it is armed in (slot + 1; 0 when
    /// not armed), its handle and deadline (system time; `u64::MAX` for
    /// none).
    pub waiter: u64,
    pub slot: u64,
    pub handle: u64,
    pub deadline: u64,
    /// Timers: what `TpIsTimerSet` reports.
    pub reported: u32,
    pub _pad1: u32,
    /// I/O (D268): the started operations whose packet has not come, how
    /// many of them a cancelling wait discarded, and the lock over both.
    pub io_started: u64,
    pub io_discarded: u64,
    pub io_lock: u64,
    /// I/O: the application's `PTP_WIN32_IO_CALLBACK`, which kernelbase's
    /// `CreateThreadpoolIo` stores and kernelbase's own I/O callback reads
    /// (D268, D691). ntdll zeroes it when it makes the object and never
    /// touches it after.
    pub win32_callback: u64,
    /// The activation context active when the object was made, with a
    /// reference; its callbacks run with it (D315).
    pub actctx: u64,
}

nt_types::assert_layout!(TpObject, size = 184, no_padding, {
    kind: 0,
    _pad0: 4,
    callback: 8,
    context: 16,
    pool: 24,
    pending: 32,
    refs: 40,
    group: 48,
    group_next: 56,
    cancel_callback: 64,
    finalize: 72,
    due: 80,
    period: 88,
    set: 92,
    timer_next: 96,
    waiter: 104,
    slot: 112,
    handle: 120,
    deadline: 128,
    reported: 136,
    _pad1: 140,
    io_started: 144,
    io_discarded: 152,
    io_lock: 160,
    win32_callback: 168,
    actctx: 176,
});

/// The offset of [`TpObject::win32_callback`], until kernelbase reaches the
/// field through the struct (the step 7 audit's §D unit 10, part C).
pub const TP_IO_WIN32_CALLBACK: u64 = core::mem::offset_of!(TpObject, win32_callback) as u64;
