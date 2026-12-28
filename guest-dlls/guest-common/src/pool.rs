//! The thread pool's private layout shared by minwine's ntdll and kernelbase
//! (D268, D691): nothing else may rely on it.

nt_types::abi_struct! {
    #[layout(size = 184, no_padding)]
    /// A callback object of ntdll's thread pool (D75, D268), whose address is the
    /// `PTP_*` the program holds: ntdll's `pool::Object`, of which kernelbase has
    /// one word (D691).
    #[repr(C)]
    pub struct TpObject {
        /// ntdll's.
        _ntdll0: [u8; 168] = 0,
        /// I/O: the application's `PTP_WIN32_IO_CALLBACK`, which kernelbase's
        /// `CreateThreadpoolIo` stores and kernelbase's own I/O callback reads
        /// (D268, D691). ntdll zeroes it when it makes the object and never
        /// touches it after.
        pub win32_callback: u64 = 168,
        /// ntdll's.
        _ntdll1: [u8; 8] = 176,
    }
}
