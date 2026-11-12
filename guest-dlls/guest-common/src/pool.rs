//! The thread pool's private layout shared by minwine's ntdll and kernelbase
//! (D268): nothing else may rely on it.

/// The offset of the word every `TP_IO` object of ntdll reserves for
/// kernelbase: `CreateThreadpoolIo` stores the application's
/// `PTP_WIN32_IO_CALLBACK` there, and kernelbase's own callback reads it.
/// ntdll never reads or writes it after zeroing the object.
pub const TP_IO_WIN32_CALLBACK: u64 = 168;
