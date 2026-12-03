//! Functions imported from our ntdll.dll and vcruntime140.dll (D166),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name. On a
//! host `cargo check` there is nothing to link, so the wrappers fail fast
//! there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlUnwindEx(frame: u64, target_ip: u64, record: u64, retval: u64, context: u64, history: u64) -> ();
    fn RtlPcToFileHeader(pc: u64, base: u64) -> u64;
}

// vcruntime140's are `extern "C"`, the same convention on x64.
guest_common::imports! { "minwine_vcruntime140", raw_vcruntime140;
    fn __current_exception() -> u64;
    fn __std_terminate() -> ();
}
