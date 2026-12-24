//! The x86 compilers' structured exception handling and `setjmp` (WoW64,
//! D1150): what the 32-bit C runtimes export for `__try`, over the
//! registration chain of [`crate::except32`]. They live here, as x64's
//! `__C_specific_handler` and `_setjmp` do (D80), and the C runtimes forward
//! to them.
//!
//! A function with `__try` pushes a registration longer than ntdll's, just
//! below its saved EBP ([`Registration`]): a *try level* it keeps current and
//! a *scope table*, whose entry of each level names the enclosing one, a
//! filter (none for `__finally`) and a handler. All of them run on the
//! function's own EBP. The word below the registration takes the
//! `EXCEPTION_POINTERS *` that `GetExceptionInformation` reads, and the
//! `__except` block's code reloads ESP itself.
//!
//! The third version (`_except_handler3`) points at the table; the fourth
//! (`_except_handler4_common`) at the table's address XORed with the image's
//! security cookie, and its table starts with where the frame's own cookies
//! are.

use core::mem::offset_of;

use crt::abi::ThrowInfo;
use guest_common::field;
use guest_common::ptr::frame32;
use nt_types::Ptr;
use nt_types::abi::{ExceptionRecord, Teb, disposition as disp};

use crate::ptr::{self, GuestPtr, addr_of, read_u32};

/// The registration of a function with `__try`, below its saved EBP.
#[repr(C)]
struct Registration {
    next: u32,
    handler: u32,
    /// The scope table, XORed with the image's cookie in the fourth version.
    scope_table: u32,
    try_level: u32,
}

/// The frame's EBP: where the function's saved EBP is, above the
/// registration.
fn ebp(frame: u32) -> u32 {
    frame + size_of::<Registration>() as u32
}

/// One entry of a scope table.
#[repr(C)]
#[derive(Clone, Copy)]
struct Scope {
    /// The try level around this one.
    enclosing: u32,
    /// The filter; 0 for a `__finally`.
    filter: u32,
    /// The `__except` or `__finally` block.
    handler: u32,
}

/// What the fourth version's scope table starts with: the EBP offsets of the
/// frame's stack (`gs`) and exception-handling cookies and of what each was
/// XORed with, then the entries.
#[repr(C)]
#[derive(Clone, Copy)]
struct Cookies {
    gs: i32,
    gs_xor: i32,
    eh: i32,
    eh_xor: i32,
}

/// No try level: the third version's, and the fourth's, whose -1 is a level
/// of the prologue's own.
const NONE3: u32 = -1i32 as u32;
const NONE4: u32 = -2i32 as u32;
/// [`Cookies::gs`] of a frame without a stack cookie.
const NO_COOKIE: i32 = -2;

/// The code of a thrown C++ exception, whose object an `__except` block
/// destroys.
const CXX_EXCEPTION: u32 = 0xE06D_7363;

/// The registration at `frame`.
fn registration(frame: u32) -> GuestPtr<Registration> {
    GuestPtr::new(frame.into())
}

/// Entry `level` of the entries at `table`.
fn scope(table: u32, level: u32) -> Scope {
    let s = GuestPtr::<Scope>::new(table.into()).add(level as usize);
    Scope {
        enclosing: field!(s, Scope.enclosing).read(),
        filter: field!(s, Scope.filter).read(),
        handler: field!(s, Scope.handler).read(),
    }
}

/// A version's scope table: where its entries start, and its [`NONE3`].
#[derive(Clone, Copy)]
struct Table {
    entries: u32,
    none: u32,
}

fn table3(frame: u32) -> Table {
    Table { entries: field!(registration(frame), Registration.scope_table).read(), none: NONE3 }
}

/// The fourth version's, decoded with the cookie at `cookie`.
fn table4(cookie: u32, frame: u32) -> Table {
    let at = field!(registration(frame), Registration.scope_table).read() ^ read_u32(cookie.into());
    Table { entries: at + size_of::<Cookies>() as u32, none: NONE4 }
}

/// Run the `__finally` blocks of `frame` from its try level out to `level`,
/// which stays entered, and which the table's `none` makes all of them. The
/// level is lowered before each block, so an exception or an unwind out of
/// one does not run it again.
fn local_unwind(frame: u32, level: u32, table: Table) {
    let current = field!(registration(frame), Registration.try_level);
    loop {
        let at = current.read();
        if at == table.none || (level != table.none && at <= level) {
            return;
        }
        let s = scope(table.entries, at);
        current.write(s.enclosing);
        if s.filter == 0 {
            frame32::call(s.handler, ebp(frame));
        }
    }
}

/// Unwind every frame inside `frame`, which then heads the chain.
fn global_unwind(frame: u32) {
    ptr::rtl_unwind32(frame);
}

/// Destroy the C++ object of an exception an `__except` block handles, as
/// `catch (...)` would: `ThrowInfo.pmfnUnwind`, the destructor, on it.
fn destroy_thrown(record: u32) {
    let r = GuestPtr::<ExceptionRecord>::new(record.into()).read();
    if r.exception_code != CXX_EXCEPTION || r.number_parameters < 3 {
        return;
    }
    let (object, info) = (r.exception_information[1], r.exception_information[2]);
    if object == 0 || info == 0 {
        return;
    }
    let destructor = field!(GuestPtr::<ThrowInfo>::new(info.into()), ThrowInfo.p_mfn_unwind).read();
    if destructor != 0 {
        frame32::call_this(destructor, object, &[]);
    }
}

/// `EXCEPTION_POINTERS`, in the word below the registration.
fn set_pointers(frame: u32, pointers: &mut [u32; 2]) {
    // `[pointers, registration…]`.
    let words = GuestPtr::<u32>::new(u64::from(frame) - 4);
    words.write(addr_of(pointers) as u32);
}

/// The search and the unwind of both versions. `check` validates the frame's
/// cookies, before anything of the frame is used and again after a filter ran
/// and before a handler does.
fn handle(record: u32, frame: u32, context: u32, table: Table, check: impl Fn()) -> u32 {
    check();
    let flags = field!(GuestPtr::<ExceptionRecord>::new(record.into()), ExceptionRecord.exception_flags).read();
    if flags & ExceptionRecord::UNWIND != 0 {
        local_unwind(frame, table.none, table);
        return disp::CONTINUE_SEARCH;
    }
    let mut pointers = [record, context];
    set_pointers(frame, &mut pointers);
    let current = field!(registration(frame), Registration.try_level);
    let mut level = current.read();
    while level != table.none {
        let s = scope(table.entries, level);
        if s.filter != 0 {
            let answer = frame32::call(s.filter, ebp(frame)) as i32;
            check();
            if answer < 0 {
                return disp::CONTINUE_EXECUTION;
            }
            if answer > 0 {
                destroy_thrown(record);
                global_unwind(frame);
                local_unwind(frame, level, table);
                current.write(s.enclosing);
                check();
                frame32::enter(s.handler, ebp(frame), 0)
            }
        }
        level = s.enclosing;
    }
    disp::CONTINUE_SEARCH
}

/// `int _except_handler3(PEXCEPTION_RECORD, PEXCEPTION_REGISTRATION,
/// PCONTEXT, PVOID dispatcher)`: the handler of every function with `__try`
/// a compiler built without `/GS` cookies (and clang's by default).
#[unsafe(no_mangle)]
pub extern "C" fn _except_handler3(record: u32, frame: u32, context: u32, _dc: u32) -> u32 {
    handle(record, frame, context, table3(frame), || {})
}

/// `_except_handler2`: the same, of Visual C++ 2.0.
#[unsafe(no_mangle)]
pub extern "C" fn _except_handler2(record: u32, frame: u32, context: u32, dc: u32) -> u32 {
    _except_handler3(record, frame, context, dc)
}

/// `int _except_handler4_common(PUINT cookie, void (__fastcall *check)(UINT),
/// PEXCEPTION_RECORD, PEXCEPTION_REGISTRATION, PCONTEXT, PVOID)`: what each
/// image's own `_except_handler4` calls with its cookie and its
/// `__security_check_cookie`, which ends the process for a wrong one.
#[unsafe(no_mangle)]
pub extern "C" fn _except_handler4_common(
    cookie: u32,
    check: u32,
    record: u32,
    frame: u32,
    context: u32,
    _dc: u32,
) -> u32 {
    let table = table4(cookie, frame);
    let c = GuestPtr::<Cookies>::new(u64::from(table.entries) - size_of::<Cookies>() as u64);
    let (gs, gs_xor) = (field!(c, Cookies.gs).read(), field!(c, Cookies.gs_xor).read());
    let (eh, eh_xor) = (field!(c, Cookies.eh).read(), field!(c, Cookies.eh_xor).read());
    let ebp = ebp(frame);
    let validate = |at: i32, xor: i32| {
        let saved = read_u32(ebp.wrapping_add_signed(at).into());
        // `__fastcall`: its one argument is in ECX, as `this` is.
        frame32::call_this(check, saved ^ ebp.wrapping_add_signed(xor), &[]);
    };
    handle(record, frame, context, table, || {
        if gs != NO_COOKIE {
            validate(gs, gs_xor);
        }
        validate(eh, eh_xor);
    })
}

/// `void _global_unwind2(PVOID frame)`
#[unsafe(no_mangle)]
pub extern "C" fn _global_unwind2(frame: u32) {
    global_unwind(frame);
}

/// `void _local_unwind2(PEXCEPTION_REGISTRATION frame, DWORD level)`: what a
/// `return` or `goto` out of a `__try` calls.
#[unsafe(no_mangle)]
pub extern "C" fn _local_unwind2(frame: u32, level: u32) {
    local_unwind(frame, level, table3(frame));
}

/// `void _local_unwind4(PUINT cookie, PEXCEPTION_REGISTRATION frame, DWORD
/// level)`
#[unsafe(no_mangle)]
pub extern "C" fn _local_unwind4(cookie: u32, frame: u32, level: u32) {
    local_unwind(frame, level, table4(cookie, frame));
}

// ------------------------------------------------------------ setjmp

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// `_JUMP_BUFFER` (`setjmp.h`, x86).
    #[repr(C)]
    struct JumpBuffer {
        ebp: u32 = 0,
        ebx: u32 = 4,
        edi: u32 = 8,
        esi: u32 = 12,
        /// At `setjmp`'s return address.
        esp: u32 = 16,
        eip: u32 = 20,
        /// `fs:[0]`.
        registration: u32 = 24,
        try_level: u32 = 28,
        /// [`JMPBUF_COOKIE`] when `_setjmp3` filled the buffer: the two fields
        /// after it are valid.
        cookie: u32 = 32,
        /// `void (__stdcall *)(_JUMP_BUFFER *)`: how to unwind the registration's
        /// function to `try_level`; 0 for [`_local_unwind2`].
        unwind_func: u32 = 36,
        unwind_data: [u32; 6] = 40,
    }
}

/// `_JUMP_BUFFER.Cookie`: "VC20".
const JMPBUF_COOKIE: u32 = 0x5643_3230;

// `int _setjmp(jmp_buf)` and `int _setjmp3(jmp_buf, int count, ...)`
// (cdecl): the buffer's registers, then the rest in Rust, which the variadic
// arguments' address goes to. `void longjmp(jmp_buf, int)`: the unwinding in
// Rust, then the registers back, ESP above the return address.
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl __setjmp
    .p2align 4
__setjmp:
    xor ecx, ecx
    jmp 1f

    .globl __setjmp3
    .p2align 4
__setjmp3:
    lea ecx, [esp + 8]
1:
    mov edx, [esp + 4]
    mov [edx], ebp
    mov [edx + 4], ebx
    mov [edx + 8], edi
    mov [edx + 12], esi
    mov [edx + 16], esp
    mov eax, [esp]
    mov [edx + 20], eax
    push ecx
    push edx
    call {fill}
    add esp, 8
    xor eax, eax
    ret

    .globl _longjmp
    .p2align 4
_longjmp:
    push dword ptr [esp + 4]
    call {unwind}
    add esp, 4
    mov edx, [esp + 4]
    mov eax, [esp + 8]
    cmp eax, 1
    adc eax, 0
    mov ebp, [edx]
    mov ebx, [edx + 4]
    mov edi, [edx + 8]
    mov esi, [edx + 12]
    mov esp, [edx + 16]
    add esp, 4
    jmp dword ptr [edx + 20]

    .section .drectve,"yni"
    .ascii " -export:_setjmp"
    .ascii " -export:_setjmp3"
    .ascii " -export:longjmp"
    .text
"#,
    fill = sym fill_jump_buffer,
    unwind = sym longjmp_unwind,
);

const _: () = assert!(offset_of!(JumpBuffer, eip) == 20 && offset_of!(JumpBuffer, esp) == 16);

/// What `_setjmp` (`args` 0) and `_setjmp3` (`args` at the count) keep
/// besides the registers. The compiler passes `_setjmp3` the unwind function
/// of the caller's own frame, its try level and what the function needs; with
/// none of them the level is read where every registration of a `__try` has
/// it.
extern "C" fn fill_jump_buffer(buffer: u32, args: u32) {
    let b = GuestPtr::<JumpBuffer>::new(buffer.into());
    let teb: GuestPtr<Teb> = ptr::this_teb();
    let frame = field!(teb, Teb.exception_list).read();
    field!(b, JumpBuffer.registration).write(frame);
    let count = if args == 0 { 0 } else { read_u32(args.into()) };
    let arg = |i: u32| read_u32((args + 4 + 4 * i).into());
    if args != 0 {
        field!(b, JumpBuffer.cookie).write(JMPBUF_COOKIE);
        field!(b, JumpBuffer.unwind_func).write(if frame != NONE3 && count > 0 { arg(0) } else { 0 });
    }
    let level = if frame == NONE3 {
        NONE3
    } else if count > 1 {
        arg(1)
    } else {
        field!(registration(frame), Registration.try_level).read()
    };
    field!(b, JumpBuffer.try_level).write(level);
    if frame != NONE3 && count > 2 {
        let data = guest_common::ptr::GuestSlice::from(field!(b, JumpBuffer.unwind_data));
        for i in 0..(count - 2).min(6) {
            data.set(i as usize, arg(2 + i));
        }
    }
}

/// `longjmp`'s unwinding: the frames inside the one that called `setjmp`,
/// then that one to its try level.
extern "C" fn longjmp_unwind(buffer: u32) {
    let b = GuestPtr::<JumpBuffer>::new(buffer.into());
    let (frame, level) = (field!(b, JumpBuffer.registration).read(), field!(b, JumpBuffer.try_level).read());
    let teb: GuestPtr<Teb> = ptr::this_teb();
    if field!(teb, Teb.exception_list).read() != frame {
        // The end of the chain too: every registration goes.
        global_unwind(frame);
    }
    if frame == NONE3 {
        return;
    }
    let unwind = field!(b, JumpBuffer.unwind_func).read();
    if field!(b, JumpBuffer.cookie).read() == JMPBUF_COOKIE && unwind != 0 {
        ptr::GuestFn::<extern "system" fn(Ptr)>::new(unwind.into()).call((buffer,));
    } else {
        local_unwind(frame, level, table3(frame));
    }
}

/// `void __stdcall _seh_longjmp_unwind(_JUMP_BUFFER *)`: the unwind function
/// of a third-version frame.
#[unsafe(no_mangle)]
pub extern "system" fn _seh_longjmp_unwind(buffer: u32) {
    let b = GuestPtr::<JumpBuffer>::new(buffer.into());
    let frame = field!(b, JumpBuffer.registration).read();
    local_unwind(frame, field!(b, JumpBuffer.try_level).read(), table3(frame));
}

/// `void __stdcall _seh_longjmp_unwind4(_JUMP_BUFFER *)`: of a
/// fourth-version one, whose cookie's address the buffer has.
#[unsafe(no_mangle)]
pub extern "system" fn _seh_longjmp_unwind4(buffer: u32) {
    let b = GuestPtr::<JumpBuffer>::new(buffer.into());
    let frame = field!(b, JumpBuffer.registration).read();
    let cookie = guest_common::ptr::GuestSlice::from(field!(b, JumpBuffer.unwind_data)).get(0);
    local_unwind(frame, field!(b, JumpBuffer.try_level).read(), table4(cookie, frame));
}
