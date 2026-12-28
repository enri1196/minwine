//! user32's guest-pointer boundary: guest_common's helpers, the types of its
//! structures, and the guarded callers of window, hook and timer procedures
//! (D329, D330): the only `unsafe` of user32 besides its imports.

pub use guest_common::ptr::*;
use nt_types::Ptr;

// SAFETY: `#[repr(C)]`: two `u64`s and eight `u32`/`i32`s, 48 bytes with
// no implicit padding (combo.rs asserts it); every bit pattern of each
// field is a value.
unsafe impl Pod for crate::combo::State {}

// SAFETY: `#[repr(C, packed(4))]`: `u64`s and `u32`/`i32`s, 84 bytes with
// no padding (listbox.rs asserts it); every bit pattern of each field is
// a value, and GuestPtr reads and writes it unaligned, forming no
// reference to a field.
unsafe impl Pod for crate::listbox::Block {}

// SAFETY: `#[repr(C)]`: `u32`s, pointer-sized words and byte padding that is
// a field (the layout macro's `no_padding`); every bit pattern of each field
// is a value.
unsafe impl Pod for crate::ddeconv::ConvInfo {}

// SAFETY: `#[repr(C)]`: two `u64`s, a `u32` and an `i32`, 24 bytes with no
// implicit padding (listbox.rs asserts it); every bit pattern of each
// field is a value.
unsafe impl Pod for crate::listbox::Item {}

// SAFETY: `#[repr(C, packed(4))]`: `u64`s, `u32`/`i32`s and arrays of
// them, 160 bytes with no padding (edit.rs asserts it); every bit pattern
// of each field is a value, and GuestPtr reads and writes it unaligned,
// forming no reference to a field.
unsafe impl Pod for crate::edit::Block {}

// SAFETY: `#[repr(C, packed(4))]`: `u64`s and `u32`/`i32`s, 56 bytes with
// no padding (dialog.rs asserts it); every bit pattern of each field is a
// value, and GuestPtr reads and writes it unaligned, forming no reference
// to a field.
unsafe impl Pod for crate::dialog::DialogInfo {}

// SAFETY: `#[repr(C)]`: a `u32` and four `u64`s, 40 bytes with a 4-byte
// hole after the `u32` (msgbox.rs asserts the offsets); every bit pattern
// of each field is a value, and the hole is part of no field.
unsafe impl Pod for crate::msgbox::MsgBoxInit {}

// SAFETY: `#[repr(C)]`: six `u64`/`i64`s, 48 bytes with no padding
// (geometry.rs asserts it); every bit pattern of each field is a value.
unsafe impl Pod for crate::geometry::SetPosArgs {}

// SAFETY: `#[repr(C)]`: five `u64`/`i64`s, an `i32` and a `u32`, 48 bytes
// with no padding (geometry.rs asserts it); every bit pattern of each
// field is a value.
unsafe impl Pod for crate::geometry::DeferEntry {}

// SAFETY: `#[repr(C)]`: two `u32`s; every bit pattern of each field is a value.
unsafe impl Pod for crate::longs::StyleStruct {}

// SAFETY: `#[repr(C)]`: two `u32`s; every bit pattern of each field is a value.
unsafe impl Pod for crate::longs::Restyle {}

// SAFETY: `#[repr(transparent)]` over a pointer-sized word, of which every bit pattern
// is a value.
unsafe impl Pod for crate::handle::HMenu {}

// SAFETY: `#[repr(C)]`: a handle, a `u32` and named padding (mdi.rs asserts
// it); every bit pattern of each field is a value.
unsafe impl Pod for crate::mdi::ClientCreateStruct {}

// SAFETY: `#[repr(C)]`: pointers, `i32`/`u32`s and named padding (mdi.rs asserts
// it); every bit pattern of each field is a value.
unsafe impl Pod for crate::mdi::MdiCreateStruct {}

// SAFETY: `#[repr(C)]`: five `u64`s and four `u32`s, 56 bytes with no padding
// (mdi.rs asserts it); every bit pattern of each field is a value.
unsafe impl Pod for crate::mdi::Client {}

/// The edit control's text as a Rust slice: D688 rule 7's named hot path,
/// "the edit control's text in the program's LOCAL block", which
/// `controls::edit` walks on every key, paint and layout. Only for
/// [`crate::edit::Text`]'s `Store::units`.
pub(crate) fn edit_text(t: &crate::edit::Text) -> &[u16] {
    // SAFETY: `t` holds the LOCAL block locked (LocalLock) for its whole
    // life, so the block neither moves nor goes while `t` is borrowed; its
    // first `len` units are mapped and 2-aligned (a heap block's address).
    // Nothing writes them while the borrow lives:
    // - the control changes its text only through `&mut Text` (`splice`,
    //   `reserve`), which the borrow excludes;
    // - edit.rs sends no message and calls no program code while a view
    //   lives: the parent's WM_CTLCOLOR* comes before the view is taken;
    //   the caret's IME notification (WM_IME_NOTIFY), the word-break
    //   procedure, and copies into a program buffer that may be this block
    //   (EM_GETHANDLE) come after the view's last use, or go through
    //   GuestPtr with no view;
    // - another program thread writing the block meanwhile races as it
    //   does on Windows (the control's text is the window thread's).
    unsafe { t.slice().as_slice_unchecked() }
}

/// UTF-16 units in a process-heap block this value alone owns: user32's
/// form of the step 7 audit's `Vec<u16, ProcessHeap>` (user32 links no
/// `alloc`), for the edit control's undo store and scratch copies, and
/// dialog.rs's mnemonic scratch. The block is a `proc::buf` (zeroed, at
/// least 2 bytes) or a block an [`into_raw`](Self::into_raw) handed out,
/// so its sizes stay today's (D688 rule 3). As guest_common's `HeapCopy`,
/// it lends its units as a Rust slice: no other code has the block's
/// address while it is this value's.
pub(crate) struct HeapUnits {
    block: crate::imports::HeapBlock,
    /// Units the block has room for.
    cap: usize,
    /// Units in use, at most `cap`.
    len: usize,
}

impl HeapUnits {
    /// A zeroed block of `size` bytes (`proc::buf`'s, at least 2), with
    /// no units in use; `None` without memory.
    pub(crate) fn zeroed(size: u64) -> Option<HeapUnits> {
        let block = crate::old::proc::buf(size)?;
        Some(HeapUnits { block, cap: (size.max(2) / 2) as usize, len: 0 })
    }

    /// Take back a block [`into_raw`](Self::into_raw) handed out, with
    /// room for `cap` units and `len` of them in use (the edit control's
    /// undo store, whose state keeps the three); `None` for 0.
    pub(crate) fn from_raw(raw: u64, cap: usize, len: usize) -> Option<HeapUnits> {
        let block = crate::imports::HeapBlock::from_raw(raw)?;
        Some(HeapUnits { block, cap, len: len.min(cap) })
    }

    /// Hand the block to the state that keeps it (and frees it with
    /// `HeapBlock::from_raw`).
    pub(crate) fn into_raw(self) -> u64 {
        self.block.into_raw()
    }

    pub(crate) fn addr(&self) -> GuestPtr<u16> {
        GuestPtr::new(self.block.addr())
    }

    pub(crate) fn cap(&self) -> usize {
        self.cap
    }

    /// Use the first `len` units (at most the room).
    pub(crate) fn set_len(&mut self, len: usize) {
        assert!(len <= self.cap, "HeapUnits::set_len past the block");
        self.len = len;
    }

    pub(crate) fn as_slice(&self) -> &[u16] {
        // SAFETY: the block holds `cap` units, mapped and 2-aligned (a
        // heap block), of which `len` are in use; its address is this
        // value's alone (no window, program or other thread has it while
        // it is), and writes go through `&mut self`, which the borrow
        // excludes.
        unsafe { GuestSlice::new(self.addr(), self.len).as_slice_unchecked() }
    }

    pub(crate) fn as_mut_slice(&mut self) -> &mut [u16] {
        // SAFETY: as for `as_slice`; the borrow of `self` is exclusive.
        unsafe { GuestSlice::new(self.addr(), self.len).as_mut_unchecked() }
    }
}

/// A `T` one thread at a time uses: what the DDE functions and the
/// accessibility and shell hooks keep for the process (P13, D1316). It is
/// never held over a call to the program or to another window; a call that
/// came back to it on the same thread anyway gets `None`. (ole32's `Monitor`,
/// D1318.)
pub(crate) struct Monitor<T> {
    /// An `SRWLOCK`.
    lock: core::sync::atomic::AtomicU64,
    /// The thread that holds it, or 0.
    owner: core::sync::atomic::AtomicU32,
    value: core::cell::UnsafeCell<T>,
}

// SAFETY: the value is reached only in `with`, whose caller holds the lock
// exclusively and is not in `with` already, so there is one `&mut T` at a
// time; giving it to another thread needs `T: Send`.
unsafe impl<T: Send> Sync for Monitor<T> {}

struct Held<'a>(&'a core::sync::atomic::AtomicU64, &'a core::sync::atomic::AtomicU32);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.1.store(0, core::sync::atomic::Ordering::Relaxed);
        crate::imports::RtlReleaseSRWLockExclusive(self.0.as_ptr() as u64);
    }
}

impl<T> Monitor<T> {
    pub(crate) const fn new(value: T) -> Monitor<T> {
        Monitor {
            lock: core::sync::atomic::AtomicU64::new(0),
            owner: core::sync::atomic::AtomicU32::new(0),
            value: core::cell::UnsafeCell::new(value),
        }
    }

    /// Run `f` on the value; `None` when this thread already does.
    pub(crate) fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        use core::sync::atomic::Ordering;
        let me = crate::imports::GetCurrentThreadId();
        // Only this thread stores its own id, so the read is exact.
        if self.owner.load(Ordering::Relaxed) == me {
            return None;
        }
        crate::imports::RtlAcquireSRWLockExclusive(self.lock.as_ptr() as u64);
        self.owner.store(me, Ordering::Relaxed);
        let _held = Held(&self.lock, &self.owner);
        // SAFETY: the lock is held exclusively, and by no outer `with` of
        // this thread (checked above): the only reference to the value.
        Some(f(unsafe { &mut *self.value.get() }))
    }
}

/// Stable storage for `WM_DPICHANGED`'s suggested `RECT`: a small ring in
/// static memory so programs that defer `WM_DPICHANGED` with its raw `lParam`
/// (such as Unreal Engine 5's `FWindowsApplication::DeferMessage`) still read
/// the suggested rectangle after `PeekMessage` / `serve_private` returns
/// instead of a reclaimed stack slot.
pub(crate) fn dpi_rect_slot() -> GuestPtr<nt_types::abi::Rect> {
    use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
    const N: usize = 16;
    static SLOTS: [[AtomicU32; 4]; N] =
        [const { [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)] }; N];
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let i = NEXT.fetch_add(1, Ordering::Relaxed) % N;
    let at = GuestPtr::<nt_types::abi::Rect>::new(&SLOTS[i] as *const [AtomicU32; 4] as usize as u64);
    at.write(nt_types::abi::Rect::default());
    at
}

#[cfg(windows)]
use crate::proc::{fatal_handler, swallow_handler};

#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text

    // u64 minwine_user32_call_fatal(u64 *args) and
    // u64 minwine_user32_call_swallow(u64 *args): args[0](args[1], ...,
    // args[4]) under a frame whose handler applies the policy. The
    // swallowing handler unwinds to minwine_user32_caught: args[5]
    // becomes 1 and the exception code is returned.
    .globl minwine_user32_call_fatal
    .def minwine_user32_call_fatal; .scl 2; .type 32; .endef
    .p2align 4
minwine_user32_call_fatal:
    .seh_proc minwine_user32_call_fatal
    .seh_handler {fatal}, @except
    push rbx
    .seh_pushreg rbx
    sub rsp, 0x20
    .seh_stackalloc 0x20
    .seh_endprologue
    mov rbx, rcx
    mov rcx, [rbx + 8]
    mov rdx, [rbx + 16]
    mov r8, [rbx + 24]
    mov r9, [rbx + 32]
    call qword ptr [rbx]
    nop
    add rsp, 0x20
    pop rbx
    ret
    .seh_endproc

    .globl minwine_user32_call_swallow
    .def minwine_user32_call_swallow; .scl 2; .type 32; .endef
    .p2align 4
minwine_user32_call_swallow:
    .seh_proc minwine_user32_call_swallow
    .seh_handler {swallow}, @except
    push rbx
    .seh_pushreg rbx
    sub rsp, 0x20
    .seh_stackalloc 0x20
    .seh_endprologue
    mov rbx, rcx
    mov rcx, [rbx + 8]
    mov rdx, [rbx + 16]
    mov r8, [rbx + 24]
    mov r9, [rbx + 32]
    call qword ptr [rbx]
    nop
    add rsp, 0x20
    pop rbx
    ret
    .globl minwine_user32_caught
minwine_user32_caught:
    mov qword ptr [rbx + 40], 1
    add rsp, 0x20
    pop rbx
    ret
    .seh_endproc
"#,
    fatal = sym fatal_handler,
    swallow = sym swallow_handler,
);

#[cfg(all(windows, not(target_arch = "x86")))]
unsafe extern "system" {
    fn minwine_user32_call_fatal(args: *mut [u64; 6]) -> u64;
    fn minwine_user32_call_swallow(args: *mut [u64; 6]) -> u64;
    fn minwine_user32_caught();
}

/// Call guest code `f` with four arguments under the fatal frame (an exception ends the
/// process) or the swallowing one: `None` if an exception left it and was swallowed (its
/// frames unwound).
pub fn guarded_call4(fatal: bool, f: u64, args: [Ptr; 4]) -> Option<Ptr> {
    #[cfg(all(windows, target_arch = "x86"))]
    {
        let handler = if fatal { fatal_handler } else { swallow_handler };
        guarded_call32(handler, f, args).ok().map(nt_types::narrow)
    }
    #[cfg(all(windows, not(target_arch = "x86")))]
    {
        let [a, b, c, d] = args;
        let mut args = [f, a, b, c, d, 0];
        // SAFETY: the stubs call `f` with the Win64 convention and four
        // register arguments, restore RBX and RSP, and return normally or
        // through their landing point; `f` is a window, hook or timer procedure
        // the program registered, called under the guest-pointer contract.
        let r = unsafe {
            if fatal { minwine_user32_call_fatal(&mut args) } else { minwine_user32_call_swallow(&mut args) }
        };
        if args[5] != 0 { None } else { Some(r) }
    }
    #[cfg(not(windows))]
    {
        let _ = (fatal, f, args);
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}

/// Call the hook procedure `f` with its three arguments under the fatal frame. 32-bit
/// code takes them off the stack itself, so it gets no fourth.
#[cfg(target_arch = "x86")]
pub fn guarded_call3(f: u64, args: [Ptr; 3]) -> Ptr {
    #[cfg(windows)]
    {
        guarded_call32(fatal_handler, f, args).map_or(0, nt_types::narrow)
    }
    #[cfg(not(windows))]
    {
        let _ = (f, args);
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}

/// Where the swallowing handler unwinds to.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))]
pub fn caught_landing() -> u64 {
    #[cfg(windows)]
    {
        minwine_user32_caught as unsafe extern "system" fn() as usize as u64
    }
    #[cfg(not(windows))]
    {
        0
    }
}

// wsprintfW (M9 Task 26, D387) and wsprintfA (D1134): C variadic functions.
// Their arguments after
// the format are where the x64 convention puts them, the four register
// arguments spilled to their home slots first, so the third argument's
// home slot starts the list wvsprintf reads.
#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text
    .globl wsprintfW
    .def wsprintfW; .scl 2; .type 32; .endef
    .p2align 4
wsprintfW:
    mov [rsp + 8], rcx
    mov [rsp + 16], rdx
    mov [rsp + 24], r8
    mov [rsp + 32], r9
    lea r8, [rsp + 24]
    jmp {target}

    // rustc exports only Rust items (D12).
    .section .drectve,"yni"
    .ascii " -export:wsprintfW"
"#,
    target = sym crate::text::wvsprintfW,
);
#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text
    .globl wsprintfA
    .def wsprintfA; .scl 2; .type 32; .endef
    .p2align 4
wsprintfA:
    mov [rsp + 8], rcx
    mov [rsp + 16], rdx
    mov [rsp + 24], r8
    mov [rsp + 32], r9
    lea r8, [rsp + 24]
    jmp {target}

    // rustc exports only Rust items (D12).
    .section .drectve,"yni"
    .ascii " -export:wsprintfA"
"#,
    target = sym crate::text::wvsprintfA,
);
// On x86 the arguments are on the stack already: the list starts after the
// format. cdecl: the caller takes its arguments back.
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    r#"
    .text
    .globl _wsprintfW
    .def _wsprintfW; .scl 2; .type 32; .endef
    .p2align 4
_wsprintfW:
    lea eax, [esp + 12]
    push eax
    push dword ptr [esp + 12]
    push dword ptr [esp + 12]
    call {target}
    ret

    .section .drectve,"yni"
    .ascii " -export:wsprintfW"
"#,
    target = sym crate::text::wvsprintfW,
);
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    r#"
    .text
    .globl _wsprintfA
    .def _wsprintfA; .scl 2; .type 32; .endef
    .p2align 4
_wsprintfA:
    lea eax, [esp + 12]
    push eax
    push dword ptr [esp + 12]
    push dword ptr [esp + 12]
    call {target}
    ret

    .section .drectve,"yni"
    .ascii " -export:wsprintfA"
"#,
    target = sym crate::text::wvsprintfA,
);
