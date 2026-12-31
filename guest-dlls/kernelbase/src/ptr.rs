//! kernelbase.dll's guest-memory boundary: guest_common's helpers. A bad pointer
//! of the program's faults in the guest, as on Windows (D14).

pub use guest_common::ptr::*;

use crate::{actctx, create, dosdev, fiber, file, file2, find, memory, nt, pool, pss, volume};

// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for nt::Basic {}
// SAFETY: as above; the layout is checked where it is.
unsafe impl Pod for create::AttributeList {}
// SAFETY: as above.
unsafe impl Pod for create::AttributeEntry {}
// SAFETY: as above.
unsafe impl Pod for nt::Standard {}
// SAFETY: as above.
unsafe impl Pod for nt::NetworkOpen {}
// SAFETY: as above.
unsafe impl Pod for nt::Key {}
// SAFETY: as above; its members are as wide as a pointer, all four.
unsafe impl Pod for nt::OverlappedEntry {}
// SAFETY: as above.
unsafe impl Pod for nt::TokenPrivileges {}
// SAFETY: as above; its layout is checked where it is.
unsafe impl Pod for file2::FileIdDescriptor {}
// SAFETY: as above.
unsafe impl Pod for find::FindHead {}
// SAFETY: as above.
unsafe impl Pod for file::Device {}
// SAFETY: as above.
unsafe impl Pod for file::All {}
// SAFETY: as above.
unsafe impl Pod for file::VolumeStart {}
// SAFETY: as above.
unsafe impl Pod for volume::FullSize {}
// SAFETY: as above.
unsafe impl Pod for volume::Size {}
// SAFETY: as above.
unsafe impl Pod for volume::Volume {}
// SAFETY: as above.
unsafe impl Pod for volume::System {}
// SAFETY: as above.
unsafe impl Pod for dosdev::MountPointHeader {}
// SAFETY: as above.
unsafe impl Pod for dosdev::DiskSpace {}
// SAFETY: a number.
unsafe impl Pod for memory::HLocal {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them (`abi_struct!`).
unsafe impl Pod for memory::MoveablePrefix {}
// SAFETY: a number.
unsafe impl Pod for nt::Param {}
// SAFETY: a number.
unsafe impl Pod for crate::shl_reg::HUsKey {}
// SAFETY: a number.
unsafe impl Pod for actctx::HActCtx {}
// SAFETY: a number.
unsafe impl Pod for crate::console::HPcon {}
// SAFETY: a number.
unsafe impl Pod for actctx::Cookie {}
// SAFETY: as above; the hole before the size is a member.
unsafe impl Pod for pss::SectionBasic {}
// SAFETY: a number.
unsafe impl Pod for pool::HPool {}
// SAFETY: a number.
unsafe impl Pod for pool::HWork {}
// SAFETY: a number.
unsafe impl Pod for pool::HPoolTimer {}
// SAFETY: a number.
unsafe impl Pod for crate::module::DllDirectory {}
// SAFETY: a number.
unsafe impl Pod for pool::HPoolWait {}
// SAFETY: a number.
unsafe impl Pod for pool::HPoolIo {}
// SAFETY: a number.
unsafe impl Pod for pool::HCleanupGroup {}
// SAFETY: a number.
unsafe impl Pod for pool::HTimerQueue {}
// SAFETY: a number.
unsafe impl Pod for pool::HQueueTimer {}
// SAFETY: a number.
unsafe impl Pod for pool::HRegisteredWait {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them (`abi_struct!`).
unsafe impl Pod for fiber::FiberContext {}
// SAFETY: as above; its members before the context are as wide as a pointer, all six,
// and four of 4 bytes.
unsafe impl Pod for fiber::Fiber {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::security::GenericMapping {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::security::LuidAndAttributes {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::security::PrivilegeSet {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::tokens::QualityOfService {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::tokens::SidAndAttributes {}
// SAFETY: `#[repr(C)]`: two handles, and no padding between or behind them.
unsafe impl Pod for crate::shl_reg::Keys {}
// SAFETY: `#[repr(C)]`: a pointer and a number; it is only read, and what is behind the
// number is not looked at.
unsafe impl Pod for crate::shl_com::Interface {}
// SAFETY: a number.
unsafe impl Pod for crate::nls::Lcid {}
// SAFETY: a number.
unsafe impl Pod for crate::codepage::CodePage {}

/// `n` elements from `from` to `to`, which may lie over each other.
pub fn copy_places<T: Pod>(to: GuestPtr<T>, from: GuestPtr<T>, n: usize) {
    copy(to.addr(), from.addr(), (n * size_of::<T>()) as u64);
}

#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text

    // u64 minwine_lstr_call(void (*f)(void *), void *arg): f(arg), then 0. An exception
    // that leaves the call is caught by the frame's handler, which unwinds to
    // minwine_lstr_caught: 1 is returned.
    .globl minwine_lstr_call
    .def minwine_lstr_call; .scl 2; .type 32; .endef
    .p2align 4
minwine_lstr_call:
    .seh_proc minwine_lstr_call
    .seh_handler {guard}, @except
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, rcx
    mov rcx, rdx
    call rax
    nop
    xor eax, eax
    add rsp, 0x28
    ret
    .globl minwine_lstr_caught
minwine_lstr_caught:
    mov eax, 1
    add rsp, 0x28
    ret
    .seh_endproc
"#,
    guard = sym crate::lstr::catch,
);

#[cfg(all(windows, not(target_arch = "x86")))]
unsafe extern "system" {
    fn minwine_lstr_call(f: u64, arg: u64) -> u64;
    fn minwine_lstr_caught();
}

/// What `body` gives, or `None` when an exception leaves it, as 64-bit Windows does in
/// `lstr*`. In 32 bits the exception goes on to the program. `body` owns nothing: nothing in
/// it is dropped.
#[cfg(all(windows, not(target_arch = "x86")))]
pub fn or_fault<R, F: FnOnce() -> R>(body: F) -> Option<R> {
    struct Work<F, R> {
        body: Option<F>,
        result: Option<R>,
    }
    extern "system" fn run<F: FnOnce() -> R, R>(work: *mut Work<F, R>) {
        // SAFETY: the `Work` of the call of `or_fault` that waits for this one; it is
        // reached by this pointer alone until the call is over.
        let work = unsafe { &mut *work };
        work.result = work.body.take().map(|body| body());
    }
    let mut work = Work { body: Some(body), result: None };
    let f = run::<F, R> as extern "system" fn(*mut Work<F, R>) as usize as u64;
    // SAFETY: the stub calls `run` with its one argument, restores RSP, and returns
    // normally or through its landing point.
    let caught = unsafe { minwine_lstr_call(f, addr_of(&mut work)) };
    if caught == 0 { work.result } else { None }
}

#[cfg(not(all(windows, not(target_arch = "x86"))))]
pub fn or_fault<R, F: FnOnce() -> R>(body: F) -> Option<R> {
    Some(body())
}

/// Where [`or_fault`]'s handler unwinds to.
#[cfg(all(windows, not(target_arch = "x86")))]
pub fn caught_landing() -> GuestPtr<u8> {
    GuestPtr::new(minwine_lstr_caught as unsafe extern "system" fn() as usize as u64)
}
