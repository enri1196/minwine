//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`. bcryptprimitives.dll
//! imports nothing else.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlRaiseStatus(status: u32) -> ();
    fn NtOpenFile(handle: Ptr, access: u32, oa: Ptr, iosb: Ptr, share: u32, options: u32) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtDeviceIoControlFile(file: SPtr, event: SPtr, apc_routine: Ptr, apc_context: Ptr, iosb: Ptr, code: u32, input: Ptr, input_length: u32, output: Ptr, output_length: u32) -> u32;
}
