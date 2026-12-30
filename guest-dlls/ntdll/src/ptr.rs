//! Raw guest memory for ntdll: the helpers moved to `guest_common::ptr` in
//! M4, so every guest DLL shares them (the guest-pointer contract, D14, is
//! documented there).
//!
//! M7 adds the calls into ntdll's exception assembly (`except.rs`): the
//! context capture and restore, and the handler calls.

pub use guest_common::ptr::*;

#[cfg(not(target_arch = "x86"))]
pub use x64::*;
#[cfg(target_arch = "x86")]
pub use x86::*;

pub(crate) use attempts::attempt;
pub(crate) use boxes::*;
pub(crate) use loads::*;
pub(crate) use texts::*;

/// The `Pod` impls of secabi.rs's structures (D1273).
mod security {
    use super::Pod;
    use crate::secabi::*;

    // Each type is `#[repr(C)]` with only integers, arrays of them and
    // `GuestPtr`s (or a structure of this list), every padding byte of its C layout
    // spelled as a `_pad` field; `abi_struct!` asserts the sizes and offsets.

    // SAFETY: as above, no padding, and every bit pattern of each field is
    // a value.
    unsafe impl Pod for Sid {}
    // SAFETY: as above.
    unsafe impl Pod for SidEntry {}
    // SAFETY: as above.
    unsafe impl Pod for SidHash {}
    // SAFETY: as above.
    unsafe impl Pod for GenericMapping {}
    // SAFETY: as above.
    unsafe impl Pod for AclSizeInformation {}
    // SAFETY: as above.
    unsafe impl Pod for Claims {}
    // SAFETY: as above.
    unsafe impl Pod for Claim {}
    // SAFETY: as above.
    unsafe impl Pod for OctetString {}
    // SAFETY: as above.
    unsafe impl Pod for AceEntry {}
    // SAFETY: as above.
    unsafe impl Pod for BoundaryHead {}
    // SAFETY: as above.
    unsafe impl Pod for Luid {}
    // SAFETY: as above.
    unsafe impl Pod for Privilege {}
    // SAFETY: as above.
    unsafe impl Pod for TokenPrivileges {}
    // SAFETY: as above.
    unsafe impl Pod for PrivilegeSet {}
    // SAFETY: as above.
    unsafe impl Pod for TokenStatistics {}
}

/// The `Pod` impls of the threads', the pool's and event tracing's types (D1427).
mod threads {
    use super::Pod;
    use crate::etw::{RegHandle, SessionHandle};
    use crate::keynotify::Block;
    use crate::pool::Outcome;
    use crate::twait::WorkItem;
    use crate::userproc::{ExtendedParameters, InitialTeb, StackSizes, UserProcessInformation};

    // Each structure is `#[repr(C)]` with only integers, handles, `GuestPtr`s and
    // structures of them, and every padding byte is spelled as a `_pad` field;
    // `abi_struct!` asserts the sizes and offsets in both widths.

    // SAFETY: as above, no padding, and every bit pattern of each field is
    // a value.
    unsafe impl Pod for Outcome {}
    // SAFETY: as above.
    unsafe impl Pod for Block {}
    // SAFETY: as above.
    unsafe impl Pod for StackSizes {}
    // SAFETY: as above.
    unsafe impl Pod for WorkItem {}
    // SAFETY: as above.
    unsafe impl Pod for InitialTeb {}
    // SAFETY: as above.
    unsafe impl Pod for UserProcessInformation {}
    // SAFETY: as above.
    unsafe impl Pod for ExtendedParameters {}
    // SAFETY: `#[repr(transparent)]` over a `u64`, of which every value is one of the
    // type.
    unsafe impl Pod for RegHandle {}
    // SAFETY: as above.
    unsafe impl Pod for SessionHandle {}
}

/// The `Pod` impls of the loader's types (D1428).
mod loader {
    use super::Pod;
    use crate::{actctx::Cookie, dllnotify::NotifyCookie, resource::KeyArg};

    // SAFETY: `#[repr(transparent)]` over a pointer-sized integer, of which every
    // value is one of the type.
    unsafe impl Pod for NotifyCookie {}
    // SAFETY: as above.
    unsafe impl Pod for KeyArg {}
    // SAFETY: as above.
    unsafe impl Pod for Cookie {}
}

/// The `Pod` impls of the types that the paths give out (D1426).
mod paths {
    use super::Pod;
    use crate::{dlldir::DirectoryCookie, path::RelativeName};

    // SAFETY: `#[repr(transparent)]` over a pointer-sized integer, of which every
    // value is one of the type.
    unsafe impl Pod for DirectoryCookie {}
    // SAFETY: `#[repr(C)]`, a `UNICODE_STRING` and pointer-sized integers: no
    // padding, which its size assert says, and every bit pattern is a value.
    unsafe impl Pod for RelativeName {}
}

/// The `Pod` impls of the exceptions' types (D1431).
mod exceptions {
    use super::Pod;
    #[cfg(target_arch = "x86")]
    use crate::{
        except::{EbpFrame, Registration},
        seh32::{Cookies, Scope},
    };

    // The structures are `#[repr(C)]` with fields of one size each, a pointer or a
    // 32-bit integer, so none has padding.

    // SAFETY: as above, no padding, and every bit pattern of each field is
    // a value.
    unsafe impl Pod for crate::except::ExceptionPointers {}
    // SAFETY: as above; its size assert says that the smaller fields leave no padding.
    #[cfg(not(target_arch = "x86"))]
    unsafe impl Pod for crate::functable::Table {}
    // SAFETY: as above.
    #[cfg(target_arch = "x86")]
    unsafe impl Pod for Registration {}
    // SAFETY: as above.
    #[cfg(target_arch = "x86")]
    unsafe impl Pod for EbpFrame {}
    // SAFETY: as above.
    #[cfg(target_arch = "x86")]
    unsafe impl Pod for Scope {}
    // SAFETY: as above.
    #[cfg(target_arch = "x86")]
    unsafe impl Pod for Cookies {}
}

/// The boxes ntdll hands out and takes back, and the `Pod` blocks it reads.
mod boxes {
    use super::*;
    use alloc::boxed::Box;

    use crate::actctx::{ActCtxObject, ActCtxRef, Frame};
    use crate::heap::ProcessHeap;
    use crate::uilang::LangBlock;

    // SAFETY: `#[repr(C)]`: a `u16`, then an array of `u16`s: 2 + 2 * N
    // bytes, 2-aligned, with no padding (uilang.rs asserts the three sizes it
    // uses); every bit pattern of each field is a value.
    unsafe impl<const N: usize> Pod for LangBlock<N> {}

    /// The activation frame `frame` back in the box it left (D689's first
    /// `unsafe` site): only `actctx::Stack::take`, with a frame it found by
    /// walking a thread's activation stack from its `ActiveFrame`.
    pub(crate) fn frame_from_raw(frame: GuestPtr<Frame>) -> Box<Frame, ProcessHeap> {
        // SAFETY: every frame on an activation stack is one `actctx::Stack::link`
        // put there with `Box::into_raw_with_allocator` of a
        // `Box<Frame, ProcessHeap>`, and the caller takes it off (or frees the
        // stack it is on) before this call, so this is the only box over it.
        // A program that writes a foreign address into the stack breaks this,
        // as it breaks Windows' own heap frames.
        unsafe { Box::from_raw_in(frame.addr() as *mut Frame, ProcessHeap::new()) } // raw-address: ntdll's memory, through a pointer
    }

    /// The context object `object` back in the box it was handed out from
    /// (D689's second `unsafe` site): only `actctx::ActCtx::release`, when the
    /// last reference goes.
    pub(crate) fn object_from_raw(object: GuestPtr<ActCtxObject>) -> Box<ActCtxObject, ProcessHeap> {
        // SAFETY: `object` is a validated handle (its magic read first), and every
        // object with the magic is one `actctx::new_object` boxed and handed out
        // with `Box::into_raw_with_allocator`. The caller's decrement took the
        // count to zero and cleared the magic, so no other release frees it
        // again. A release racing a program's use of a stale handle is the
        // program's, as on Windows (D683).
        unsafe { Box::from_raw_in(object.addr() as *mut ActCtxObject, ProcessHeap::new()) } // raw-address: ntdll's memory, through a pointer
    }

    /// A held context's compiled context, for as long as the reference
    /// (D689's fourth `unsafe` site, D688 rule 7's list): every lookup and
    /// query reads it in place.
    pub(crate) fn held_blob(r: &ActCtxRef) -> &[u8] {
        // SAFETY: `r` holds a reference on the object (or the object is a
        // never-freed default), so its blob is not freed while `r` is borrowed:
        // the PEB's contexts live for the process (D314) and
        // `RtlCreateActivationContext`'s copy is freed only by the last release
        // (D683 item 4). Nothing writes a compiled context once it is made;
        // bytes need no alignment.
        unsafe { r.blob_range().as_slice_unchecked() }
    }
}

/// Loads of the program's memory that may fail (D1425): of an address another
/// thread may have freed since it was read, whose fault is no error of this
/// thread's. An access violation in the assembly goes on at
/// `minwine_load_failed`, before a debugger or a handler hears of it
/// (`except.rs`, `load_failed`).
///
/// A caller may hold a lock here, so no other exception may come out of these
/// loads. None can: the runtime refuses guard pages (D36, D1156) and data
/// breakpoints (D87, D1106). Whoever adds one of them has to make [`try_load`]
/// answer that exception too, for its caller to raise once it holds nothing. A
/// program that single-steps its own thread steps through the locked stretch
/// around the load as well, and through every other one.
mod loads {
    use super::*;
    use core::mem::MaybeUninit;
    #[cfg(not(target_arch = "x86"))]
    use nt_types::abi::RuntimeFunction;

    #[cfg(not(target_arch = "x86"))]
    unsafe extern "C" {
        fn minwine_search_functions(
            table: GuestPtr<RuntimeFunction>,
            count: u32,
            offset: u32,
            found: *mut GuestPtr<RuntimeFunction>,
        ) -> u32;
    }
    unsafe extern "C" {
        fn minwine_load_bytes(to: GuestPtr<u8>, from: GuestPtr<u8>, bytes: usize) -> u32;
        fn minwine_load_1(from: GuestPtr<u8>, to: *mut u64) -> u32;
        fn minwine_load_2(from: GuestPtr<u8>, to: *mut u64) -> u32;
        fn minwine_load_4(from: GuestPtr<u8>, to: *mut u64) -> u32;
        fn minwine_load_8(from: GuestPtr<u8>, to: *mut u64) -> u32;
        fn minwine_store_8(to: GuestPtr<u8>, v: u64) -> u32;
        fn minwine_load_failed();
    }
    #[cfg(not(target_arch = "x86"))]
    unsafe extern "C" {
        fn minwine_store_4(to: GuestPtr<u8>, v: u32) -> u32;
    }
    #[cfg(target_arch = "x86")]
    unsafe extern "fastcall" {
        fn minwine_store_4(to: GuestPtr<u8>, v: u32) -> u32;
    }

    /// The size of a value that one load reads.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum LoadSize {
        One,
        Two,
        Four,
        Eight,
    }

    impl LoadSize {
        pub(crate) fn new(bytes: usize) -> Option<LoadSize> {
            Some(match bytes {
                1 => LoadSize::One,
                2 => LoadSize::Two,
                4 => LoadSize::Four,
                8 => LoadSize::Eight,
                _ => return None,
            })
        }
    }

    /// The value at `p`, by one load wherever it lies in a cache line; `None`
    /// if nothing can be read there.
    pub(crate) fn try_load(p: GuestPtr<u8>, size: LoadSize) -> Option<u64> {
        let load = match size {
            LoadSize::One => minwine_load_1,
            LoadSize::Two => minwine_load_2,
            LoadSize::Four => minwine_load_4,
            LoadSize::Eight => minwine_load_8,
        };
        let mut v = 0;
        // SAFETY: each function reads its size of bytes at `p`, which may be
        // any address, writes 8 at the second argument, a local, and returns
        // 1; or, if the read faults, returns 0. It uses no stack.
        (unsafe { load(p, &mut v) } != 0).then_some(v)
    }

    /// Copy `bytes` bytes from `from` to `to`; false if some of them cannot be read or
    /// written, and then a part may be at `to`. The two do not overlap.
    pub(crate) fn try_copy(to: GuestPtr<u8>, from: GuestPtr<u8>, bytes: usize) -> bool {
        // SAFETY: the function reads `bytes` bytes at `from` and writes them at `to`, which
        // may be any addresses under the guest-pointer contract, and returns 1; or, if an
        // access faults, returns 0. It uses no stack.
        unsafe { minwine_load_bytes(to, from, bytes) != 0 }
    }

    /// The entry of the code at `offset` in a sorted table: `None` if there is none, or
    /// if the table cannot be read. One call for the whole search, which each frame of an
    /// unwind makes.
    #[cfg(not(target_arch = "x86"))]
    pub(crate) fn search_functions(
        table: GuestPtr<RuntimeFunction>,
        count: u32,
        offset: u32,
    ) -> Option<GuestPtr<RuntimeFunction>> {
        let mut found = GuestPtr::null();
        // SAFETY: the function reads some of the `count` entries at `table`, which may be
        // any address, writes the found one's address to the last argument, a local, and
        // returns 1; or, if there is none or a read faults, returns 0. It uses no stack.
        (unsafe { minwine_search_functions(table, count, offset, &mut found) } != 0).then_some(found)
    }

    /// Entry `n` of the array at `to`, whose length nobody knows; false if it cannot be
    /// written. That costs a call only for an entry that starts or crosses into a page.
    pub(crate) fn try_give<T: Pod>(to: GuestPtr<T>, n: usize, v: &mut T) -> bool {
        const PAGE: u64 = 0x1000;
        let (at, bytes) = (to.add(n), size_of::<T>() as u64);
        let last = at.addr().wrapping_add(bytes - 1) % PAGE; // raw-address: its place in the page
        if n != 0 && last >= bytes {
            at.write(*v);
            return true;
        }
        try_write(at, v)
    }

    /// The `T` at `p`, as the program has it now; `None` if it cannot be read.
    pub(crate) fn try_read<T: Pod>(p: GuestPtr<T>) -> Option<T> {
        let mut v = MaybeUninit::<T>::uninit();
        let to = GuestPtr::new(v.as_mut_ptr() as u64); // raw-address: a local that holds no `T` yet.
        // SAFETY: the copy filled `v`, and every bit pattern is a `T` (`Pod`).
        try_copy(to, p.cast(), size_of::<T>()).then(|| unsafe { v.assume_init() })
    }

    /// `v` to `p`; false if it cannot be written.
    pub(crate) fn try_write<T: Pod>(p: GuestPtr<T>, v: &mut T) -> bool {
        let from = GuestPtr::of(v);
        // Each function writes its size of bytes at `p`, which may be any address, and
        // returns 1; or, if the write faults, returns 0. It uses no stack.
        match size_of::<T>() {
            // SAFETY: as above.
            4 => unsafe { minwine_store_4(p.cast(), from.cast::<u32>().read()) != 0 },
            // SAFETY: as above.
            8 => unsafe { minwine_store_8(p.cast(), from.cast::<u64>().read()) != 0 },
            n => try_copy(p.cast(), from.cast(), n),
        }
    }

    /// Can the `T` at `p` be read? A `T` lies in two pages at most.
    pub(crate) fn can_read<T>(p: GuestPtr<T>) -> bool {
        const { assert!(size_of::<T>() != 0 && size_of::<T>() <= 0x1000) };
        let first = p.cast::<u8>();
        [first, first.add(size_of::<T>() - 1)].iter().all(|b| try_load(*b, LoadSize::One).is_some())
    }

    /// Where a fault at `pc` goes on, if it is one of [`try_load`]'s or [`try_copy`]'s.
    pub(crate) fn failed_load(pc: u64) -> Option<u64> {
        let of = |f: *const ()| f as usize as u64;
        // The loads come one after another, and this right after them.
        let failed = of(minwine_load_failed as *const ());
        (of(minwine_load_1 as *const ())..failed).contains(&pc).then_some(failed)
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    "    .text",
    "    .globl minwine_load_1, minwine_load_2, minwine_load_4, minwine_load_8, minwine_load_bytes",
    "    .globl minwine_store_4, minwine_store_8, minwine_search_functions, minwine_load_failed",
    "    .p2align 4",
    "minwine_load_1:",
    "    movzx eax, byte ptr [rcx]",
    "    mov [rdx], rax",
    "    mov eax, 1",
    "    ret",
    "minwine_load_2:",
    "    movzx eax, word ptr [rcx]",
    "    mov [rdx], rax",
    "    mov eax, 1",
    "    ret",
    "minwine_load_4:",
    "    mov eax, [rcx]",
    "    mov [rdx], rax",
    "    mov eax, 1",
    "    ret",
    "    .p2align 4",
    "minwine_load_8:",
    "    mov rax, [rcx]",
    "    mov [rdx], rax",
    "    mov eax, 1",
    "    ret",
    "minwine_store_4:",
    "    mov [rcx], edx",
    "    mov eax, 1",
    "    ret",
    "minwine_store_8:",
    "    mov [rcx], rdx",
    "    mov eax, 1",
    "    ret",
    // rcx to, rdx from, r8 bytes: the last piece overlaps the one before it.
    "    .p2align 4",
    "minwine_load_bytes:",
    "    cmp r8, 16",
    "    jb 3f",
    "    cmp r8, 64",
    "    jb 1f",
    "0:",
    "    movups xmm0, [rdx]",
    "    movups xmm1, [rdx + 16]",
    "    movups xmm2, [rdx + 32]",
    "    movups xmm3, [rdx + 48]",
    "    movups [rcx], xmm0",
    "    movups [rcx + 16], xmm1",
    "    movups [rcx + 32], xmm2",
    "    movups [rcx + 48], xmm3",
    "    add rdx, 64",
    "    add rcx, 64",
    "    sub r8, 64",
    "    cmp r8, 64",
    "    jae 0b",
    "    cmp r8, 16",
    "    jb 3f",
    "1:",
    "    movups xmm1, [rdx + r8 - 16]",
    "    lea r9, [rcx + r8 - 16]",
    "2:",
    "    movups xmm0, [rdx]",
    "    movups [rcx], xmm0",
    "    add rdx, 16",
    "    add rcx, 16",
    "    cmp rcx, r9",
    "    jb 2b",
    "    movups [r9], xmm1",
    "    mov eax, 1",
    "    ret",
    "3:",
    "    cmp r8, 8",
    "    jb 4f",
    "    mov rax, [rdx]",
    "    mov r9, [rdx + r8 - 8]",
    "    mov [rcx], rax",
    "    mov [rcx + r8 - 8], r9",
    "    mov eax, 1",
    "    ret",
    "4:",
    "    cmp r8, 4",
    "    jb 5f",
    "    mov eax, [rdx]",
    "    mov r9d, [rdx + r8 - 4]",
    "    mov [rcx], eax",
    "    mov [rcx + r8 - 4], r9d",
    "    mov eax, 1",
    "    ret",
    "5:",
    "    test r8, r8",
    "    je 6f",
    "    movzx eax, byte ptr [rdx]",
    "    mov [rcx], al",
    "    inc rdx",
    "    inc rcx",
    "    dec r8",
    "    jmp 5b",
    "6:",
    "    mov eax, 1",
    "    ret",
    // rcx table, edx count, r8d offset, r9 where the entry's address goes. The entries from
    // rcx on, edx of them, are the ones that may have it; r10 is the middle one.
    "    .p2align 4",
    "minwine_search_functions:",
    "2:",
    "    test edx, edx",
    "    je minwine_load_failed",
    "    mov eax, edx",
    "    shr eax, 1",
    "    lea r10, [rax + 2*rax]",
    "    lea r10, [rcx + 4*r10]",
    "    cmp r8d, [r10]",
    "    jb 3f",
    "    cmp r8d, [r10 + 4]",
    "    jb 4f",
    "    lea rcx, [r10 + 12]",
    "    sub edx, eax",
    "    dec edx",
    "    jmp 2b",
    "3:",
    "    mov edx, eax",
    "    jmp 2b",
    "4:",
    "    mov [r9], r10",
    "    mov eax, 1",
    "    ret",
    "minwine_load_failed:",
    "    xor eax, eax",
    "    ret",
);
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    "    .text",
    "    .globl _minwine_load_1, _minwine_load_2, _minwine_load_4, _minwine_load_8, _minwine_load_bytes, _minwine_load_failed",
    "    .globl @minwine_store_4@8, _minwine_store_8",
    "    .p2align 4",
    "_minwine_load_1:",
    "    mov ecx, [esp + 4]",
    "    movzx eax, byte ptr [ecx]",
    "    jmp 2f",
    "_minwine_load_2:",
    "    mov ecx, [esp + 4]",
    "    movzx eax, word ptr [ecx]",
    "    jmp 2f",
    "    .p2align 4",
    "_minwine_load_4:",
    "    mov ecx, [esp + 4]",
    "    mov eax, [ecx]",
    "2:",
    "    mov edx, [esp + 8]",
    "    mov [edx], eax",
    "    mov dword ptr [edx + 4], 0",
    "    mov eax, 1",
    "    ret",
    "_minwine_load_8:",
    "    mov ecx, [esp + 4]",
    "    mov edx, [esp + 8]",
    "    movq xmm0, qword ptr [ecx]",
    "    movq qword ptr [edx], xmm0",
    "    mov eax, 1",
    "    ret",
    // ecx to, edx the value.
    "@minwine_store_4@8:",
    "    mov [ecx], edx",
    "    mov eax, 1",
    "    ret",
    "_minwine_store_8:",
    "    mov ecx, [esp + 4]",
    "    mov edx, [esp + 8]",
    "    mov [ecx], edx",
    "    mov edx, [esp + 12]",
    "    mov [ecx + 4], edx",
    "    mov eax, 1",
    "    ret",
    "    .p2align 4",
    "_minwine_load_bytes:",
    "    mov ecx, [esp + 4]",
    "    mov edx, [esp + 8]",
    "    mov eax, [esp + 12]",
    "    sub eax, 16",
    "    jb 3f",
    "2:",
    "    movups xmm0, [edx]",
    "    movups [ecx], xmm0",
    "    add edx, 16",
    "    add ecx, 16",
    "    sub eax, 16",
    "    jae 2b",
    "3:",
    "    add eax, 16",
    "    sub eax, 4",
    "    jb 5f",
    "4:",
    "    movd xmm0, dword ptr [edx]",
    "    movd dword ptr [ecx], xmm0",
    "    add edx, 4",
    "    add ecx, 4",
    "    sub eax, 4",
    "    jae 4b",
    "5:",
    "    add eax, 4",
    "    je 7f",
    // The count's argument slot is this function's to use.
    "    mov [esp + 12], eax",
    "6:",
    "    mov al, [edx]",
    "    mov [ecx], al",
    "    inc edx",
    "    inc ecx",
    "    dec dword ptr [esp + 12]",
    "    jne 6b",
    "7:",
    "    mov eax, 1",
    "    ret",
    "_minwine_load_failed:",
    "    xor eax, eax",
    "    ret",
);

/// What Windows does in a `__try` with `__except (EXCEPTION_EXECUTE_HANDLER)` (D1429).
mod attempts {
    use super::*;
    #[cfg(target_arch = "x86")]
    use nt_types::Ptr;
    #[cfg(any(windows, target_arch = "x86"))]
    use nt_types::abi::{ExceptionRecord, disposition};

    /// What `f` gives; `None` if an exception ends it. The program's vectored handlers and
    /// its debugger hear of the exception first, and may repair the memory: `f` goes on
    /// then. (A load that nobody is to hear of is [`try_load`]'s.)
    ///
    /// Nothing in the frames of an `f` that ends so is dropped: it owns nothing, and
    /// reads memory of the program's.
    pub(crate) fn attempt<R, F: FnOnce() -> R>(f: F) -> Option<R> {
        struct Work<F, R> {
            f: Option<F>,
            result: Option<R>,
        }
        extern "system" fn run<F: FnOnce() -> R, R>(work: GuestPtr<Work<F, R>>) {
            // SAFETY: the `Work` of the `attempt` that waits for this call, which
            // nothing else uses until the call is over.
            let work = unsafe { &mut *(work.addr() as *mut Work<F, R>) }; // raw-address: ntdll's memory, through a pointer
            work.result = work.f.take().map(|f| f());
        }
        let mut work = Work { f: Some(f), result: None };
        let at = GuestPtr::of(&mut work);
        #[cfg(all(windows, not(target_arch = "x86")))]
        // SAFETY: the stub calls `run` with `at`, which outlives the call, and returns
        // normally or by its landing point, with the registers kept that a call keeps.
        unsafe {
            minwine_attempt(run::<F, R> as *const () as u64, at.cast());
        }
        #[cfg(all(windows, target_arch = "x86"))]
        {
            let _ = guarded_call32(ended, run::<F, R> as *const () as u64, [nt_types::narrow(at.addr())]); // raw-address: the assembly takes numbers
        }
        #[cfg(not(windows))]
        run::<F, R>(at);
        work.result
    }

    /// What `guarded_call32` gives its handler.
    #[cfg(target_arch = "x86")]
    type Word = Ptr; // raw-address: the assembly gives numbers

    /// The handler of the frame that [`attempt`] calls in: the call ends there.
    #[cfg(target_arch = "x86")]
    extern "system" fn ended(record: Word, frame: Word, _context: Word, _dispatcher: Word) -> u32 {
        let record = GuestPtr::<ExceptionRecord>::new(record.into()); // raw-address: the assembly gives numbers
        if crate::except::unwinding(record) {
            return disposition::CONTINUE_SEARCH;
        }
        rtl_unwind32(GuestPtr::new(frame.into())); // raw-address: guest-common's `guarded_call32` has numbers.
        guarded_caught32(frame.into(), 0)
    }

    /// The handler of the frame that [`attempt`] calls in: the call ends there.
    #[cfg(all(windows, not(target_arch = "x86")))]
    extern "system" fn ended(
        record: GuestPtr<ExceptionRecord>,
        frame: GuestPtr<crate::except::StackFrame>,
        context: GuestPtr<crate::except::ThreadContext>,
        _dispatcher: GuestPtr<rtl::except::DispatcherContext>,
    ) -> u32 {
        if !crate::except::unwinding(record) {
            let landing = GuestPtr::new(minwine_attempt_ended as *const () as u64); // raw-address: a label's.
            crate::except::RtlUnwindEx(frame, landing, record, 0, context, GuestPtr::null());
        }
        disposition::CONTINUE_SEARCH
    }

    // void minwine_attempt(f, work): f(work), under a frame whose handler is `ended`.
    #[cfg(all(windows, not(target_arch = "x86")))]
    core::arch::global_asm!(
        r#"
    .text
    .globl minwine_attempt, minwine_attempt_ended
    .def minwine_attempt; .scl 2; .type 32; .endef
    .p2align 4
minwine_attempt:
    .seh_proc minwine_attempt
    .seh_handler {ended}, @except
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, rcx
    mov rcx, rdx
    call rax
    // Not an epilogue at the return address: the frame's handler is found only for a
    // PC in the body.
    nop
minwine_attempt_ended:
    add rsp, 0x28
    ret
    .seh_endproc
"#,
        ended = sym ended,
    );

    #[cfg(all(windows, not(target_arch = "x86")))]
    unsafe extern "system" {
        fn minwine_attempt(f: u64, work: GuestPtr<u8>);
        fn minwine_attempt_ended();
    }
}

/// The x64-only half: the exception assembly (D1127; x86 has its own, D1131).
#[cfg(not(target_arch = "x86"))]
mod x64 {
    use super::*;
    use crate::except::{Code, ConsolidateCallback, FrameHandler, StackFrame};
    use crate::stubs::UserApc;
    use crate::thread::ThreadStart;
    use core::ffi::c_void;
    use guest_common::handle::HModule;
    use nt_types::NtStatus;
    use nt_types::abi::ExceptionRecord;
    use rtl::except::DispatcherContext;
    use rtl::unwind::Context;

    unsafe extern "system" {
        fn RtlCaptureContext(context: *mut Context);
        fn minwine_load_context(context: GuestPtr<Context>) -> !;
        fn minwine_execute_handler_for_exception(
            record: GuestPtr<ExceptionRecord>,
            frame: GuestPtr<StackFrame>,
            context: GuestPtr<Context>,
            dc: GuestPtr<DispatcherContext>,
            handler: FnPtr<FrameHandler>,
        ) -> u32;
        fn minwine_execute_handler_for_unwind(
            record: GuestPtr<ExceptionRecord>,
            frame: GuestPtr<StackFrame>,
            context: GuestPtr<Context>,
            dc: GuestPtr<DispatcherContext>,
            handler: FnPtr<FrameHandler>,
        ) -> u32;
        fn minwine_copy_mapped_done();
        fn minwine_tls_callback_done();
        fn minwine_call_tls_callback(
            callback: unsafe extern "system" fn(),
            dll: HModule,
            reason: u32,
            reserved: GuestPtr<c_void>,
        );
        fn DbgBreakPoint();
        fn minwine_consolidate(
            target: *const Context,
            record: GuestPtr<ExceptionRecord>,
            callback: FnPtr<ConsolidateCallback>,
        ) -> GuestPtr<Code>;
        fn minwine_call_user_apc(routine: FnPtr<UserApc>, argument1: u64, argument2: u64, argument3: u64);
        fn minwine_instrumentation_return(status: NtStatus, callback: GuestPtr<Code>) -> NtStatus;
        fn DbgUiRemoteBreakin(context: GuestPtr<c_void>) -> !;
        fn RtlUserThreadStart(start: FnPtr<ThreadStart>, parameter: GuestPtr<c_void>) -> !;
        fn minwine_call_from_host();
    }

    /// Return `status` from a system call through the process's
    /// instrumentation callback (icb.rs, D990): the callback runs with R10 the
    /// address it goes on at, and gives back the status it found in RAX.
    pub(crate) fn instrumentation_return(status: NtStatus, callback: GuestPtr<Code>) -> NtStatus {
        // SAFETY: `minwine_instrumentation_return` jumps to `callback` with EAX
        // the status, RSP at its own return address and R10 the `ret` the
        // callback jumps back to; a callback that keeps RSP and RAX, as Windows
        // requires of one, returns the status here. The callback is guest code
        // the program installed with `NtSetInformationProcess`, run under the
        // guest-pointer contract.
        unsafe { minwine_instrumentation_return(status, callback) }
    }

    /// Call a user APC's `ApcRoutine(ApcArgument1, ApcArgument2, ApcArgument3)`
    /// in the APC dispatch frame (stubs.rs, D249, D251), whose unwind handler
    /// delivers the APCs still queued when an unwind leaves the routine.
    pub(crate) fn call_user_apc(routine: FnPtr<UserApc>, [first, second, third]: [u64; 3]) {
        // SAFETY: `minwine_call_user_apc` calls `routine` with the Win64
        // convention and the three arguments, and restores RSP before it
        // returns. The routine is guest code the guest queued, called under the
        // guest-pointer contract, as `call3` calls it.
        unsafe { minwine_call_user_apc(routine, first, second, third) }
    }

    /// Call a `STATUS_UNWIND_CONSOLIDATE` callback in a frame whose unwind
    /// information restores `target` (except.rs, D168); returns where to
    /// continue.
    pub(crate) fn consolidate(
        target: &Context,
        record: GuestPtr<ExceptionRecord>,
        callback: FnPtr<ConsolidateCallback>,
    ) -> GuestPtr<Code> {
        // SAFETY: `minwine_consolidate` copies the CONTEXT at a 16-byte
        // aligned address and calls `callback(record)` with the Win64
        // convention, restoring every register it changes. The callback is
        // guest code named by the record, called under the guest-pointer
        // contract, as Windows' RtlRestoreContext does.
        unsafe { minwine_consolidate(target, record, callback) }
    }

    /// `DbgUiRemoteBreakin`'s address (except.rs), a thread start routine.
    pub(crate) fn dbg_ui_remote_breakin() -> FnPtr<ThreadStart> {
        FnPtr::new(DbgUiRemoteBreakin as *const () as u64) // raw-address: a function of the assembly
    }

    /// `RtlUserThreadStart`'s address (thread.rs), where a new thread starts.
    pub(crate) fn rtl_user_thread_start() -> GuestPtr<Code> {
        GuestPtr::new(RtlUserThreadStart as *const () as u64) // raw-address: a function of the assembly
    }

    /// `minwine_call_from_host`'s address (thread.rs), where the runtime goes to
    /// call a function.
    pub(crate) fn call_from_host() -> GuestPtr<Code> {
        GuestPtr::new(minwine_call_from_host as *const () as u64) // raw-address: a function of the assembly
    }

    /// Where `RtlCopyMappedMemory` returns its status (except.rs).
    pub fn copy_mapped_done() -> GuestPtr<Code> {
        GuestPtr::new(minwine_copy_mapped_done as *const () as u64) // raw-address: a label's
    }

    /// Where `minwine_call_tls_callback` resumes after an exception ended the
    /// callback (except.rs, D981).
    pub fn tls_callback_done() -> GuestPtr<Code> {
        GuestPtr::new(minwine_tls_callback_done as *const () as u64) // raw-address: a label's
    }

    /// `DbgBreakPoint()`, whose exception ends here if nothing deals with it
    /// (D1326): in the frame of a TLS callback, whose handler does that.
    pub fn guarded_break() {
        // SAFETY: `minwine_call_tls_callback` calls the function, which takes
        // no arguments, with the Win64 convention, and returns; an exception
        // it raises and nothing handles is unwound to the frame.
        unsafe { minwine_call_tls_callback(DbgBreakPoint, HModule::NULL, 0, GuestPtr::null()) }
    }

    /// Is `address` [`guarded_break`]'s breakpoint?
    pub fn is_guarded_break(address: u64) -> bool {
        address == DbgBreakPoint as *const () as usize as u64
    }

    /// The caller's context (D1326). Always inlined, so that it is that of the
    /// function that calls this.
    #[inline(always)]
    pub fn here() -> Context {
        let mut c = Context::default();
        capture_context(&mut c);
        c
    }

    /// Where `c` is.
    pub fn pc_of(c: &Context) -> u64 {
        c.rip
    }

    /// Capture the caller's registers into `c`, as of the return from the
    /// capture: RIP is a return address in the caller. Always inlined, so the
    /// caller is the function that calls this.
    #[inline(always)]
    pub fn capture_context(c: &mut Context) {
        // SAFETY: `RtlCaptureContext` (except.rs) writes a whole CONTEXT to a
        // 16-byte aligned buffer, which `Context` is, and changes no register
        // the Win64 convention keeps.
        unsafe { RtlCaptureContext(c) }
    }

    /// Load every register from `c` and continue there (`iretq`).
    pub fn load_context(c: GuestPtr<Context>) -> ! {
        // SAFETY: `minwine_load_context` reads the CONTEXT at a 16-byte aligned
        // address and never returns. Where it continues is guest-controlled, as
        // `NtContinue` is on Windows: the guest-pointer contract.
        unsafe { minwine_load_context(c) }
    }

    /// Call a language handler through `RtlpExecuteHandlerForException` or
    /// `...ForUnwind`, whose frames mark a nested exception or a collided
    /// unwind (D77).
    pub fn execute_handler(
        unwinding: bool,
        record: GuestPtr<ExceptionRecord>,
        frame: GuestPtr<StackFrame>,
        context: GuestPtr<Context>,
        dc: GuestPtr<DispatcherContext>,
        handler: FnPtr<FrameHandler>,
    ) -> u32 {
        // SAFETY: both stubs call `handler` with the Win64 convention and the
        // four arguments; the handler is guest code the image's unwind data
        // names, called under the guest-pointer contract.
        unsafe {
            if unwinding {
                minwine_execute_handler_for_unwind(record, frame, context, dc, handler)
            } else {
                minwine_execute_handler_for_exception(record, frame, context, dc, handler)
            }
        }
    }
}

/// The x86 half: calls into the 32-bit exception assembly (except32.rs,
/// D1131).
#[cfg(target_arch = "x86")]
mod x86 {
    use super::{FnPtr, GuestPtr};
    use crate::except::{ChainHandler, Code, Registration};
    use crate::stubs::UserApc;
    use crate::thread::ThreadStart;
    use core::ffi::c_void;
    use nt_types::NtStatus;
    use nt_types::abi::{Context32, ExceptionRecord};

    unsafe extern "C" {
        fn minwine_call_handler32(
            record: GuestPtr<ExceptionRecord>,
            frame: GuestPtr<Registration>,
            context: GuestPtr<Context32>,
            dc: GuestPtr<GuestPtr<Registration>>,
            handler: FnPtr<ChainHandler>,
            guard: ChainHandler,
        ) -> u32;
        fn minwine_load_context32(context: GuestPtr<Context32>) -> !;
        fn minwine_call_user_apc32(routine: FnPtr<UserApc>, argument1: u32, argument2: u32, argument3: u32);
        fn minwine_instrumentation_return(status: NtStatus, callback: GuestPtr<Code>) -> NtStatus;
        fn minwine_guarded_break32();
    }
    unsafe extern "system" {
        fn RtlRaiseException(record: GuestPtr<ExceptionRecord>);
        fn RtlCaptureContext(context: *mut Context32);
        fn RtlUnwind(
            target: GuestPtr<Registration>,
            target_ip: GuestPtr<Code>,
            record: GuestPtr<ExceptionRecord>,
            value: u32,
        );
        fn DbgUiRemoteBreakin(context: GuestPtr<c_void>) -> !;
    }

    /// Return `status` from a system call through the process's
    /// instrumentation callback (icb.rs, D1192), which runs with ECX the
    /// address it goes on at and gives back the status it found in EAX.
    pub(crate) fn instrumentation_return(status: NtStatus, callback: GuestPtr<Code>) -> NtStatus {
        // SAFETY: the assembly jumps to `callback` with EAX the status, ESP at
        // its own return address and ECX the `ret` the callback jumps back to;
        // a callback that keeps ESP, EAX and the registers cdecl keeps, as
        // Windows requires of one, returns the status here. It is guest code
        // the program installed, run under the guest-pointer contract.
        unsafe { minwine_instrumentation_return(status, callback) }
    }

    /// `DbgUiRemoteBreakin`'s address (except32.rs), a thread start routine.
    pub(crate) fn dbg_ui_remote_breakin() -> FnPtr<ThreadStart> {
        FnPtr::new(DbgUiRemoteBreakin as *const () as u64) // raw-address: a function of the assembly
    }

    /// Call an x86 exception handler, `handler(record, frame, context, dc)`,
    /// behind a registration whose handler is `guard` (D1131).
    pub(crate) fn call_handler32(
        record: GuestPtr<ExceptionRecord>,
        frame: GuestPtr<Registration>,
        context: GuestPtr<Context32>,
        dc: GuestPtr<GuestPtr<Registration>>,
        handler: FnPtr<ChainHandler>,
        guard: ChainHandler,
    ) -> u32 {
        // SAFETY: the assembly calls `handler` with the four arguments and
        // takes ESP back from EBP, so either calling convention returns; it
        // restores `fs:[0]` and the registers cdecl keeps. The handler is
        // guest code the registration chain names, called under the
        // guest-pointer contract, as Windows calls it.
        unsafe { minwine_call_handler32(record, frame, context, dc, handler, guard) }
    }

    /// Call a user APC's `ApcRoutine(ApcArgument1, ApcArgument2, ApcArgument3)`
    /// in the APC dispatch frame (except32.rs, D1143). The record's words hold
    /// 32-bit values; a status block's address has the mark the host knows it
    /// by above them (`nt_abi::iosb32`).
    pub(crate) fn call_user_apc(routine: FnPtr<UserApc>, [first, second, third]: [u64; 3]) {
        // SAFETY: the assembly calls `routine` with the three arguments,
        // takes ESP back from EBP and restores `fs:[0]` and the registers
        // cdecl keeps. The routine is guest code the guest queued, called
        // under the guest-pointer contract.
        unsafe { minwine_call_user_apc32(routine, first as u32, second as u32, third as u32) }
    }

    /// `DbgBreakPoint()`, whose exception ends here if nothing deals with it
    /// (D1326).
    pub fn guarded_break() {
        // SAFETY: the assembly keeps the registers cdecl keeps, puts its
        // registration on the stack and takes it off, and returns.
        unsafe { minwine_guarded_break32() }
    }

    /// The caller's context (D1326). Always inlined, so that it is that of the
    /// function that calls this.
    #[inline(always)]
    pub fn here() -> Context32 {
        let mut c = Context32::default();
        // SAFETY: the export writes one CONTEXT to its argument, which `c`
        // is, and changes no register stdcall keeps.
        unsafe { RtlCaptureContext(&mut c) };
        c
    }

    /// Where `c` is.
    pub fn pc_of(c: &Context32) -> u32 {
        c.eip
    }

    /// Load the integer and control registers of the x86 `CONTEXT` at
    /// `context` and continue there (`iretd`).
    pub(crate) fn load_context32(context: GuestPtr<Context32>) -> ! {
        // SAFETY: the assembly reads the CONTEXT and never returns. Where it
        // continues is guest-controlled, as `NtContinue` is on Windows: the
        // guest-pointer contract.
        unsafe { minwine_load_context32(context) }
    }

    /// `RtlUnwind(target, NULL, NULL, 0)` through the export, which continues
    /// at this caller: every frame inside `target` unwound, and `target` at
    /// the head of the chain (D1150).
    pub(crate) fn rtl_unwind32(target: GuestPtr<Registration>) {
        // SAFETY: the export takes four stdcall arguments and comes back as a
        // call does, its registers restored; the handlers it calls are guest
        // code under the guest-pointer contract.
        unsafe { RtlUnwind(target, GuestPtr::null(), GuestPtr::null(), 0) }
    }

    /// `RtlRaiseException(record)` through the export, which captures this
    /// caller's context and returns if a handler continues execution.
    pub(crate) fn raise_exception32(record: GuestPtr<ExceptionRecord>) {
        // SAFETY: the export takes one stdcall argument, the record's
        // address, which the caller owns; it returns as a call when a
        // handler continues execution, its registers restored.
        unsafe { RtlRaiseException(record) }
    }
}

/// A variadic export of `$fixed` arguments and `...` (D984, D1271): stable
/// Rust cannot define a C-variadic function, so the export is this thunk,
/// as msvcrt's (D103). `$target` takes the fixed arguments and then the
/// address of the first variable one, a `va_list`.
///
/// x64: the four registers go to the caller's home slots, which makes the
/// arguments one run of 8-byte slots (Win64 passes every variadic argument
/// in one); `$slot` is the first variable one, past 56 bytes of ours, the
/// return address and the fixed ones. The stack stays 16-byte aligned at
/// the call. x86 (cdecl, D1150): the arguments are on the stack already;
/// the fixed ones, the last at `$last` with one word pushed, again, then
/// the address. rustc exports only Rust items, so the `.drectve` section
/// exports the thunk (D12).
macro_rules! variadic {
    ($name:literal, 1, $target:path) => {
        variadic!(@ $name, $target, "72", "    mov rdx, rax\n", "8",
            "    push dword ptr [esp + 8]\n");
    };
    ($name:literal, 2, $target:path) => {
        variadic!(@ $name, $target, "80", "    mov r8, rax\n", "12",
            "    push dword ptr [esp + 12]\n    push dword ptr [esp + 12]\n");
    };
    ($name:literal, 3, $target:path) => {
        variadic!(@ $name, $target, "88", "    mov r9, rax\n", "16",
            "    push dword ptr [esp + 16]\n    push dword ptr [esp + 16]\n    push dword ptr [esp + 16]\n");
    };
    ($name:literal, 4, $target:path) => {
        variadic!(@ $name, $target, "96", "    mov [rsp + 32], rax\n", "20",
            "    push dword ptr [esp + 20]\n    push dword ptr [esp + 20]\n    push dword ptr [esp + 20]\n    push dword ptr [esp + 20]\n");
    };
    (@ $name:literal, $target:path, $slot:literal, $pass:literal, $last:literal, $again:literal) => {
        #[cfg(all(windows, target_arch = "x86_64"))]
        core::arch::global_asm!(
            concat!(
                "    .text\n",
                "    .globl ", $name, "\n",
                "    .def ", $name, "; .scl 2; .type 32; .endef\n",
                "    .p2align 4\n",
                $name, ":\n",
                "    .seh_proc ", $name, "\n",
                "    mov [rsp + 8], rcx\n",
                "    mov [rsp + 16], rdx\n",
                "    mov [rsp + 24], r8\n",
                "    mov [rsp + 32], r9\n",
                "    sub rsp, 56\n",
                "    .seh_stackalloc 56\n",
                "    .seh_endprologue\n",
                "    lea rax, [rsp + ", $slot, "]\n",
                $pass,
                "    call {target}\n",
                "    add rsp, 56\n",
                "    ret\n",
                "    .seh_endproc\n",
                "    .section .drectve,\"yni\"\n",
                "    .ascii \" -export:", $name, "\"\n",
                "    .text\n",
            ),
            target = sym $target,
        );
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!(
            concat!(
                "    .text\n",
                "    .globl _", $name, "\n",
                "    .def _", $name, "; .scl 2; .type 32; .endef\n",
                "    .p2align 4\n",
                "_", $name, ":\n",
                "    lea eax, [esp + ", $last, "]\n",
                "    push eax\n",
                $again,
                "    call {target}\n",
                "    add esp, ", $last, "\n",
                "    ret\n",
                "    .section .drectve,\"yni\"\n",
                "    .ascii \" -export:", $name, "\"\n",
                "    .text\n",
            ),
            target = sym $target,
        );
    };
}

variadic!("sprintf", 2, crate::crtfmt::vsprintf);
variadic!("swprintf", 2, crate::crtfmt::_vswprintf);
variadic!("_swprintf", 2, crate::crtfmt::_vswprintf);
variadic!("sscanf", 2, crate::crtfmt::sscanf_va);
variadic!("sscanf_s", 2, crate::crtfmt::sscanf_s_va);
variadic!("swscanf_s", 2, crate::crtfmt::swscanf_s_va);
variadic!("_snprintf", 3, crate::crtfmt::_vsnprintf);
variadic!("_snwprintf", 3, crate::crtfmt::_vsnwprintf);
variadic!("sprintf_s", 3, crate::crtfmt::vsprintf_s);
variadic!("swprintf_s", 3, crate::crtfmt::vswprintf_s);
variadic!("_snscanf_s", 3, crate::crtfmt::snscanf_s_va);
variadic!("_snwscanf_s", 3, crate::crtfmt::snwscanf_s_va);
variadic!("_snprintf_s", 4, crate::crtfmt::_vsnprintf_s);
variadic!("_snwprintf_s", 4, crate::crtfmt::_vsnwprintf_s);
variadic!("DbgPrint", 1, crate::dbgprint::dbg_print);
variadic!("DbgPrintReturnControlC", 1, crate::dbgprint::dbg_print_control_c);
variadic!("DbgPrintEx", 3, crate::dbgprint::dbg_print_ex);

// `int memcmp(const void *, const void *, size_t)`: guest-common's symbol,
// which returns the difference of the bytes, and of that the sign alone, as
// Windows' two ntdlls do (run r1, D1400). A thunk because Rust's own calls are
// to the symbol `memcmp`.
#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    "    .text",
    "    .globl nt_memcmp",
    "    .def nt_memcmp; .scl 2; .type 32; .endef",
    "    .p2align 4",
    "nt_memcmp:",
    "    .seh_proc nt_memcmp",
    "    sub rsp, 40",
    "    .seh_stackalloc 40",
    "    .seh_endprologue",
    "    call memcmp",
    "    mov ecx, eax",
    "    neg ecx",
    "    sar eax, 31",
    "    shr ecx, 31",
    "    or eax, ecx",
    "    add rsp, 40",
    "    ret",
    "    .seh_endproc",
    "    .section .drectve,\"yni\"",
    "    .ascii \" -export:memcmp=nt_memcmp\"",
    "    .text",
);
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    "    .text",
    "    .globl _nt_memcmp",
    "    .def _nt_memcmp; .scl 2; .type 32; .endef",
    "    .p2align 4",
    "_nt_memcmp:",
    "    push dword ptr [esp + 12]",
    "    push dword ptr [esp + 12]",
    "    push dword ptr [esp + 12]",
    "    call _memcmp",
    "    add esp, 12",
    "    mov ecx, eax",
    "    neg ecx",
    "    sar eax, 31",
    "    shr ecx, 31",
    "    or eax, ecx",
    "    ret",
    "    .section .drectve,\"yni\"",
    "    .ascii \" -export:memcmp=nt_memcmp\"",
    "    .text",
);

/// The C runtime's loops over the program's memory, sixteen bytes at a time (D1436).
///
/// The rule of all of them: a page is touched only when a loop over single units would touch
/// it, which is when everything before it has passed. A block that lies in one page
/// raises where its first unit does, so what comes before a bad page is found, compared and
/// copied. Each unit is read once: what is answered and what is written come from the same
/// look, whatever another thread does to the text.
mod texts {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(not(target_arch = "x86"))]
    use core::arch::x86_64::*;

    use crt::cstring::Char;

    use super::{GuestPtr, Pod};

    const BLOCK: usize = 16;
    const PAGE: usize = 4096;
    /// The first units are looked at alone: many texts have no more, and a program that has just
    /// written them waits when it reads more at once than it wrote.
    const ALONE: usize = 2;

    /// A unit of a text: a byte, or a UTF-16 unit.
    pub(crate) trait Text: Char + Pod {}
    impl<T: Char + Pod> Text for T {}

    /// Does a block at `at` end in the page that it begins in?
    fn is_in_page(at: usize) -> bool {
        at % PAGE <= PAGE - BLOCK
    }

    /// Sixteen bytes in a register. `C` says what units they are.
    #[derive(Clone, Copy)]
    struct Block(__m128i);

    impl Block {
        /// The block at `at`, a multiple of 16, read once.
        #[inline(always)]
        fn aligned(at: usize) -> Block {
            // SAFETY: the guest-pointer contract; `at` is aligned, and the block lies in one page
            // with the unit that the caller is to look at.
            Block(unsafe { core::ptr::read_volatile(at as *const __m128i) })
        }

        /// The block at `at`, read once.
        #[inline(always)]
        fn at(at: usize) -> Block {
            let block;
            // An instruction of its own, since a volatile read that need not be aligned becomes
            // four of a register each.
            // SAFETY: the guest-pointer contract; the load is unaligned.
            unsafe {
                core::arch::asm!("movdqu {}, [{}]", out(xmm_reg) block, in(reg) at, options(nostack, preserves_flags, readonly));
            }
            Block(block)
        }

        #[inline(always)]
        fn store(self, at: usize) {
            // SAFETY: the guest-pointer contract; the store is unaligned.
            unsafe { _mm_storeu_si128(at as *mut __m128i, self.0) }
        }

        /// `c` in every unit.
        #[inline(always)]
        fn all<C: Char>(c: C) -> Block {
            let c: u32 = c.into();
            // SAFETY: SSE2 is in both targets' baseline.
            Block(unsafe { if C::WIDE { _mm_set1_epi16(c as i16) } else { _mm_set1_epi8(c as i8) } })
        }

        /// The bytes of the units that are as `other`'s, a bit for each.
        #[inline(always)]
        fn equal<C: Char>(self, other: Block) -> u32 {
            // SAFETY: SSE2 is in both targets' baseline.
            unsafe {
                let same = if C::WIDE { _mm_cmpeq_epi16(self.0, other.0) } else { _mm_cmpeq_epi8(self.0, other.0) };
                _mm_movemask_epi8(same) as u32
            }
        }

        /// A to Z as a to z.
        #[inline(always)]
        fn lower<C: Char>(self) -> Block {
            // Moved so that `A` is the least signed number.
            // SAFETY: SSE2 is in both targets' baseline.
            Block(unsafe {
                if C::WIDE {
                    let moved = _mm_add_epi16(self.0, _mm_set1_epi16(i16::MIN.wrapping_sub(0x41)));
                    let capital = _mm_cmpgt_epi16(_mm_set1_epi16(i16::MIN + 26), moved);
                    _mm_or_si128(self.0, _mm_and_si128(capital, _mm_set1_epi16(0x20)))
                } else {
                    let moved = _mm_add_epi8(self.0, _mm_set1_epi8(i8::MIN.wrapping_sub(0x41)));
                    let capital = _mm_cmpgt_epi8(_mm_set1_epi8(i8::MIN + 26), moved);
                    _mm_or_si128(self.0, _mm_and_si128(capital, _mm_set1_epi8(0x20)))
                }
            })
        }

        /// The eight bytes from `byte` on, at most 8; what is behind the block is zero.
        #[inline(always)]
        fn eight_at(self, byte: usize) -> Block {
            let bits = (byte * 8) as i32;
            // SAFETY: SSE2 is in both targets' baseline. A shift by 64 bits leaves zero.
            Block(unsafe {
                let low = _mm_srl_epi64(self.0, _mm_cvtsi32_si128(bits));
                let high = _mm_sll_epi64(_mm_unpackhi_epi64(self.0, self.0), _mm_cvtsi32_si128(64 - bits));
                _mm_or_si128(low, high)
            })
        }

        /// The first four bytes.
        #[inline(always)]
        fn low(self) -> u32 {
            // SAFETY: SSE2 is in both targets' baseline.
            unsafe { _mm_cvtsi128_si32(self.0) as u32 }
        }

        /// The unit whose first byte is `byte`.
        #[inline(always)]
        fn unit<C: Char>(self, byte: usize) -> C {
            // SAFETY: SSE2 is in both targets' baseline.
            let half = unsafe {
                let half = if byte < 8 { self.0 } else { _mm_unpackhi_epi64(self.0, self.0) };
                Block(_mm_srl_epi64(half, _mm_cvtsi32_si128((byte % 8 * 8) as i32)))
            };
            C::from_u32(half.low() & if C::WIDE { 0xffff } else { 0xff })
        }

        /// Write the first `n` bytes, 1 to 16, at `at`: the first and the last ones, which may be
        /// the same.
        #[inline(always)]
        fn store_first(self, at: usize, n: usize) {
            // SAFETY: the guest-pointer contract; the store is unaligned.
            let eight = |at: usize, b: Block| unsafe { _mm_storel_epi64(at as *mut __m128i, b.0) };
            match n {
                1 => save(at, self.low() as u8),
                2 | 3 => {
                    save(at, self.low() as u16);
                    save(at + n - 2, (self.low() >> (8 * (n - 2))) as u16);
                }
                4..=7 => {
                    save(at, self.low());
                    save(at + n - 4, self.eight_at(n - 4).low());
                }
                _ => {
                    eight(at, self);
                    eight(at + n - 8, self.eight_at(n - 8));
                }
            }
        }
    }

    #[inline(always)]
    fn save<T: Pod>(at: usize, v: T) {
        GuestPtr::new(at as u64).write(v); // raw-address: a place in a block
    }

    /// The first unit among `max` that is one of `stop`: its index and whether it is the first of
    /// the two; `max` and false when there is none.
    #[inline]
    pub(crate) fn seek<C: Text>(text: GuestPtr<C>, stop: [C; 2], max: usize) -> (usize, bool) {
        let start = text.addr() as usize; // raw-address: which block it is in
        for i in 0..ALONE {
            if i == max {
                return (max, false);
            }
            let c = text.add(i).read_once();
            if c == stop[0] || c == stop[1] {
                return (i, c == stop[0]);
            }
        }
        if !start.is_multiple_of(size_of::<C>()) {
            return seek_odd(text, stop, max);
        }
        let [a, b] = stop.map(Block::all);
        let skip = start % BLOCK;
        let look = |at| {
            let block = Block::aligned(at);
            (block.equal::<C>(a), block.equal::<C>(b))
        };
        let (mut at, mut seen) = (start - skip, 0);
        let (mut first, mut second) = look(at);
        first >>= skip;
        second >>= skip;
        let mut here = (BLOCK - skip) / size_of::<C>();
        loop {
            if first | second != 0 {
                let byte = (first | second).trailing_zeros();
                let i = seen + byte as usize / size_of::<C>();
                return if i < max { (i, first >> byte & 1 != 0) } else { (max, false) };
            }
            seen += here;
            if seen >= max {
                return (max, false);
            }
            here = BLOCK / size_of::<C>();
            at += BLOCK;
            (first, second) = look(at);
        }
    }

    /// [`seek`] for units that no block has whole.
    #[cold]
    fn seek_odd<C: Text>(text: GuestPtr<C>, stop: [C; 2], max: usize) -> (usize, bool) {
        for i in 0..max {
            let c = text.add(i).read_once();
            if c == stop[0] || c == stop[1] {
                return (i, c == stop[0]);
            }
        }
        (max, false)
    }

    /// The last `c` of the text at `text`, its NUL included.
    pub(crate) fn seek_last<C: Text>(text: GuestPtr<C>, c: C) -> Option<usize> {
        let (mut from, mut last) = (0, None);
        loop {
            match seek(text.add(from), [c, C::from_u32(0)], usize::MAX) {
                (i, true) => {
                    last = Some(from + i);
                    if c == C::from_u32(0) {
                        return last;
                    }
                    from += i + 1;
                }
                _ => return last,
            }
        }
    }

    /// The set of `strspn`, `strtok_s` and their relatives. Its first units are in a register,
    /// which is all of most sets; no more of it is touched than a unit that is looked for needs.
    pub(crate) struct Set<C> {
        text: GuestPtr<C>,
        first: Option<First>,
    }

    /// The first units of a [`Set`].
    #[derive(Clone, Copy)]
    struct First {
        block: Block,
        /// The bytes of `block` that belong to the set, a bit for each.
        members: u32,
        /// How many units of the text are looked at, and whether its NUL is behind them.
        seen: usize,
        ended: bool,
    }

    impl<C: Text> Set<C> {
        pub(crate) fn new(text: GuestPtr<C>) -> Set<C> {
            Set { text, first: None }
        }

        fn load(text: GuestPtr<C>) -> First {
            let start = text.addr() as usize; // raw-address: which block it is in
            let nul = Block::all(C::from_u32(0));
            if !is_in_page(start) {
                return First { block: nul, members: 0, seen: 0, ended: false };
            }
            let block = Block::at(start);
            match block.equal::<C>(nul) {
                0 => First { block, members: 0xffff, seen: BLOCK / size_of::<C>(), ended: false },
                end => First { block, members: (1 << end.trailing_zeros()) - 1, seen: 0, ended: true },
            }
        }

        /// Whether `c`, which is not NUL, is in the set.
        #[inline(always)]
        fn holds(&mut self, c: C) -> bool {
            let text = self.text;
            let first = *self.first.get_or_insert_with(|| Set::load(text));
            first.block.equal::<C>(Block::all(c)) & first.members != 0
                || !first.ended && seek(text.add(first.seen), [c, C::from_u32(0)], usize::MAX).1
        }

        /// The first unit of `s` that is in the set or not in it, as `member` says, or its NUL:
        /// where it is, and what.
        #[inline]
        pub(crate) fn first(&mut self, s: GuestPtr<C>, member: bool) -> (GuestPtr<C>, C) {
            let mut at = s;
            loop {
                let c = at.read_once();
                if c == C::from_u32(0) || self.holds(c) == member {
                    return (at, c);
                }
                at = at.add(1);
            }
        }
    }

    /// The first units of two texts that differ, or the NUL that both end at; two NULs when `max`
    /// are the same. With `FOLD`, A to Z are a to z; without `ENDS`, a NUL is a unit like any other.
    #[inline]
    pub(crate) fn difference<C: Text, const FOLD: bool, const ENDS: bool>(
        a: GuestPtr<C>,
        b: GuestPtr<C>,
        max: usize,
    ) -> (C, C) {
        let nul = C::from_u32(0);
        let (from_a, from_b) = (a.addr() as usize, b.addr() as usize); // raw-address: which pages they are in
        let fold = |c: C| if FOLD { crt::cstring::ascii_lower(c) } else { c };
        let mut i = 0;
        while i < max.min(ALONE) {
            let (x, y) = (fold(a.add(i).read_once()), fold(b.add(i).read_once()));
            if x != y || ENDS && x == nul {
                return (x, y);
            }
            i += 1;
        }
        while i < max {
            let (at_a, at_b) = (from_a.wrapping_add(i * size_of::<C>()), from_b.wrapping_add(i * size_of::<C>()));
            if is_in_page(at_a) && is_in_page(at_b) {
                let (mut x, mut y) = (Block::at(at_a), Block::at(at_b));
                if FOLD {
                    (x, y) = (x.lower::<C>(), y.lower::<C>());
                }
                let ends = if ENDS { x.equal::<C>(Block::all(nul)) } else { 0 };
                let stops = x.equal::<C>(y) ^ 0xffff | ends;
                if stops == 0 {
                    i += BLOCK / size_of::<C>();
                    continue;
                }
                let byte = stops.trailing_zeros() as usize;
                return if i + byte / size_of::<C>() < max { (x.unit(byte), y.unit(byte)) } else { (nul, nul) };
            }
            let (x, y) = (fold(a.add(i).read_once()), fold(b.add(i).read_once()));
            if x != y || ENDS && x == nul {
                return (x, y);
            }
            i += 1;
        }
        (nul, nul)
    }

    /// Copy units up to and with the first `stop`, at most `max`: the index of the `stop`, or
    /// `None` when it was not among them.
    #[inline]
    pub(crate) fn copy_until<C: Text>(to: GuestPtr<C>, from: GuestPtr<C>, stop: C, max: usize) -> Option<usize> {
        let (start, target) = (from.addr() as usize, to.addr() as usize); // raw-address: which pages they are in
        let pattern = Block::all(stop);
        let mut i = 0;
        while i < max.min(ALONE) {
            let c = from.add(i).read_once();
            to.add(i).write(c);
            if c == stop {
                return Some(i);
            }
            i += 1;
        }
        while i < max {
            let (source, place) = (start.wrapping_add(i * size_of::<C>()), target.wrapping_add(i * size_of::<C>()));
            if is_in_page(source) && is_in_page(place) {
                let block = Block::at(source);
                let hits = block.equal::<C>(pattern);
                let left = max - i;
                if hits == 0 && left >= BLOCK / size_of::<C>() {
                    block.store(place);
                    i += BLOCK / size_of::<C>();
                    continue;
                }
                // With no `stop`, `trailing_zeros` is 32: more than are left.
                let at = hits.trailing_zeros() as usize / size_of::<C>();
                block.store_first(place, size_of::<C>() * left.min(at.saturating_add(1)));
                return (at < left).then_some(i + at);
            }
            let c = from.add(i).read_once();
            to.add(i).write(c);
            if c == stop {
                return Some(i);
            }
            i += 1;
        }
        None
    }
}

// `NTSTATUS RtlInitializeSidEx(PSID, PSID_IDENTIFIER_AUTHORITY, UCHAR, ...)`
// (D1273), a thunk as `_snwprintf_s`'s: the first variadic argument is in R9
// on x64, stored to its home slot (32 above the return address's own place)
// so that they are all in memory, and the address of that slot is the fourth
// argument.
#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    "    .text",
    "    .globl RtlInitializeSidEx",
    "    .def RtlInitializeSidEx; .scl 2; .type 32; .endef",
    "    .p2align 4",
    "RtlInitializeSidEx:",
    "    .seh_proc RtlInitializeSidEx",
    "    sub rsp, 40",
    "    .seh_stackalloc 40",
    "    .seh_endprologue",
    // 40 bytes of ours, the return address, the three home slots before it.
    "    mov [rsp + 72], r9",
    "    lea r9, [rsp + 72]",
    "    call {target}",
    "    add rsp, 40",
    "    ret",
    "    .seh_endproc",
    "    .section .drectve,\"yni\"",
    "    .ascii \" -export:RtlInitializeSidEx\"",
    "    .text",
    target = sym crate::sid::initialize_sid_va,
);

// The same on x86 (cdecl): the three fixed arguments again, then the address
// of the fourth slot. The SDK's import library calls it `@0`, which pops as
// little as cdecl does (D1127).
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    "    .text",
    "    .globl _RtlInitializeSidEx@0",
    "    .def _RtlInitializeSidEx@0; .scl 2; .type 32; .endef",
    "    .p2align 4",
    "_RtlInitializeSidEx@0:",
    "    lea eax, [esp + 16]",
    "    push eax",
    "    push dword ptr [esp + 16]",
    "    push dword ptr [esp + 16]",
    "    push dword ptr [esp + 16]",
    "    call {target}",
    "    add esp, 16",
    "    ret",
    "    .section .drectve,\"yni\"",
    "    .ascii \" -export:RtlInitializeSidEx=RtlInitializeSidEx@0\"",
    "    .text",
    target = sym crate::sid::initialize_sid_va,
);

/// `STATUS_BREAKPOINT` in the calling thread.
pub(crate) fn breakpoint() {
    // SAFETY: `int3` raises an exception and touches neither registers nor
    // memory.
    unsafe { core::arch::asm!("int3", options(nostack)) }
}

/// `__fastfail(code)`: the process ends with `STATUS_STACK_BUFFER_OVERRUN`.
pub(crate) fn fast_fail(code: u32) -> ! {
    // SAFETY: `int 0x29` raises the fast-fail exception, which the runtime
    // turns into process termination; it never returns.
    unsafe { core::arch::asm!("int 0x29", in("ecx") code, options(noreturn, nostack)) }
}
