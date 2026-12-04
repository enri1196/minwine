//! The thread pool's private layout shared by minwine's ntdll and kernelbase
//! (D268, D691): nothing else may rely on it.

nt_types::abi_struct! {
    #[layout(size = 184, no_padding)]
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
        pub kind: u32 = 0,
        pub _pad0: u32 = 4,
        pub callback: u64 = 8,
        pub context: u64 = 16,
        /// The pool its callbacks run on.
        pub pool: u64 = 24,
        /// Its callbacks queued or running, which `TpWaitFor*` waits on.
        pub pending: u64 = 32,
        /// Its references: the creator's, one per pending callback, one while
        /// a timer or wait is armed.
        pub refs: u64 = 40,
        /// Its cleanup group and the next member of that group.
        pub group: u64 = 48,
        pub group_next: u64 = 56,
        /// The cleanup group's cancel callback and the environment's
        /// finalization callback.
        pub cancel_callback: u64 = 64,
        pub finalize: u64 = 72,
        /// Timers: the due time (system time), the period (ms), whether set,
        /// the next timer in the timer list.
        pub due: u64 = 80,
        pub period: u32 = 88,
        pub set: u32 = 92,
        pub timer_next: u64 = 96,
        /// Waits: the wait thread and slot it is armed in (slot + 1; 0 when
        /// not armed), its handle and deadline (system time; `u64::MAX` for
        /// none).
        pub waiter: u64 = 104,
        pub slot: u64 = 112,
        pub handle: u64 = 120,
        pub deadline: u64 = 128,
        /// Timers: what `TpIsTimerSet` reports.
        pub reported: u32 = 136,
        pub _pad1: u32 = 140,
        /// I/O (D268): the started operations whose packet has not come, how
        /// many of them a cancelling wait discarded, and the lock over both.
        pub io_started: u64 = 144,
        pub io_discarded: u64 = 152,
        pub io_lock: u64 = 160,
        /// I/O: the application's `PTP_WIN32_IO_CALLBACK`, which kernelbase's
        /// `CreateThreadpoolIo` stores and kernelbase's own I/O callback reads
        /// (D268, D691). ntdll zeroes it when it makes the object and never
        /// touches it after.
        pub win32_callback: u64 = 168,
        /// The activation context active when the object was made, with a
        /// reference; its callbacks run with it (D315).
        pub actctx: u64 = 176,
    }
}
