//! Functions imported from our ntdll.dll, vcruntime140.dll and ucrtbase.dll (D166),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name, whose
//! arguments say what they point at (D1460). On a
//! host `cargo check` there is nothing to link, so the wrappers fail fast
//! there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlUnwindEx(
        frame: (guest_common::ptr::GuestPtr<vcruntime_eh::StackFrame>),
        target_ip: (guest_common::ptr::GuestPtr<vcruntime_eh::Code>),
        record: (guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>),
        return_value: u64,
        context: (guest_common::ptr::GuestPtr<nt_types::abi::Context>),
        history: (guest_common::ptr::GuestPtr<vcruntime_eh::UnwindHistoryTable>),
    ) -> ();
    fn RtlPcToFileHeader(
        address: (guest_common::ptr::GuestPtr<core::ffi::c_void>), base: (guest_common::ptr::GuestPtr<guest_common::handle::HModule>),
    ) -> guest_common::handle::HModule;
}

// vcruntime140's are `extern "C"`, the same convention on x64.
guest_common::imports! { "minwine_vcruntime140", raw_vcruntime140;
    fn __current_exception() -> guest_common::ptr::GuestPtr<guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>>;
    fn __std_terminate() -> ();
}

guest_common::imports! { "minwine_ucrtbase", raw_ucrtbase;
    fn abort() -> ();
}
