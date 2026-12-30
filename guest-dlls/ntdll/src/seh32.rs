//! The x86 compilers' structured exception handling and `setjmp` (WoW64,
//! D1150): what the 32-bit C runtimes export for `__try`, over the
//! registration chain of [`crate::except32`]. They live here, as x64's
//! `__C_specific_handler` and `_setjmp` do (D80), and the C runtimes forward
//! to them.
//!
//! A function with `__try` pushes a registration longer than ntdll's, just
//! below its saved EBP ([`TryFrame`]): a *try level* it keeps current and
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
use nt_types::abi::{Context32, ExceptionRecord, disposition as disp};

use crate::except::{CHAIN_END, ExceptionPointers, Registration, chain_head, unwinding};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};

/// The registration of a function with `__try`, below its saved EBP.
#[repr(C)]
pub struct TryFrame {
    registration: Registration,
    /// Where the scope table is, XORed with the image's cookie in the fourth version.
    scope_table: u32,
    try_level: u32,
}

/// The frame's EBP: where the function's saved EBP is, above the
/// registration.
fn ebp(frame: GuestPtr<TryFrame>) -> u32 {
    frame.add(1).addr() as u32 // raw-address: a register.
}

/// One entry of a scope table. Its code runs on the function's frame, by address.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Scope {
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
pub(crate) struct Cookies {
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

/// A version's scope table: where its entries start, and its [`NONE3`].
#[derive(Clone, Copy)]
struct Table {
    entries: GuestPtr<Scope>,
    none: u32,
}

fn table3(frame: GuestPtr<TryFrame>) -> Table {
    // A number: a word that the fourth version encodes.
    Table { entries: GuestPtr::new(field!(frame, TryFrame.scope_table).read().into()), none: NONE3 } // raw-address: a word that the fourth version encodes
}

/// Where the fourth version's starts, decoded with the image's cookie.
fn cookies(cookie: GuestPtr<u32>, frame: GuestPtr<TryFrame>) -> GuestPtr<Cookies> {
    GuestPtr::new((field!(frame, TryFrame.scope_table).read() ^ cookie.read()).into()) // raw-address: decoded.
}

fn table4(cookies: GuestPtr<Cookies>) -> Table {
    Table { entries: cookies.add(1).cast(), none: NONE4 }
}

/// Run the `__finally` blocks of `frame` from its try level out to `level`,
/// which stays entered, and which the table's `none` makes all of them. The
/// level is lowered before each block, so an exception or an unwind out of
/// one does not run it again.
fn local_unwind(frame: GuestPtr<TryFrame>, level: u32, table: Table) {
    let current = field!(frame, TryFrame.try_level);
    loop {
        let at = current.read();
        if at == table.none || (level != table.none && at <= level) {
            return;
        }
        let s = table.entries.add(at as usize).read();
        current.write(s.enclosing);
        if s.filter == 0 {
            frame32::call(s.handler, ebp(frame));
        }
    }
}

/// Unwind every frame inside `frame`, which then heads the chain.
fn global_unwind(frame: GuestPtr<TryFrame>) {
    ptr::rtl_unwind32(frame.cast());
}

/// Destroy the C++ object of an exception an `__except` block handles, as
/// `catch (...)` would: `ThrowInfo.pmfnUnwind`, the destructor, on it.
fn destroy_thrown(record: GuestPtr<ExceptionRecord>) {
    let r = record.read();
    if r.exception_code != CXX_EXCEPTION || r.number_parameters < 3 {
        return;
    }
    let (object, info) = (r.exception_information[1], r.exception_information[2]);
    if object == 0 || info == 0 {
        return;
    }
    // A number: a parameter of the exception.
    let destructor = field!(GuestPtr::<ThrowInfo>::new(info.into()), ThrowInfo.p_mfn_unwind).read(); // raw-address: a parameter of the exception
    if destructor != 0 {
        frame32::call_this(destructor, object, &[]);
    }
}

/// The search and the unwind of both versions. `check` validates the frame's
/// cookies, before anything of the frame is used and again after a filter ran
/// and before a handler does.
fn handle(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<TryFrame>,
    context: GuestPtr<Context32>,
    table: Table,
    check: impl Fn(),
) -> u32 {
    check();
    if unwinding(record) {
        local_unwind(frame, table.none, table);
        return disp::CONTINUE_SEARCH;
    }
    let mut pointers = ExceptionPointers { record, context };
    // `GetExceptionInformation` reads the word below the registration.
    frame.cast::<GuestPtr<ExceptionPointers>>().sub(1).write(GuestPtr::of(&mut pointers));
    let current = field!(frame, TryFrame.try_level);
    let mut level = current.read();
    while level != table.none {
        let s = table.entries.add(level as usize).read();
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
pub extern "C" fn _except_handler3(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<TryFrame>,
    context: GuestPtr<Context32>,
    _dc: GuestPtr<GuestPtr<Registration>>,
) -> u32 {
    handle(record, frame, context, table3(frame), || {})
}

/// `_except_handler2`: the same, of Visual C++ 2.0.
#[unsafe(no_mangle)]
pub extern "C" fn _except_handler2(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<TryFrame>,
    context: GuestPtr<Context32>,
    dc: GuestPtr<GuestPtr<Registration>>,
) -> u32 {
    _except_handler3(record, frame, context, dc)
}

/// An image's `__security_check_cookie`: `__fastcall`, so its argument is in ECX, as
/// `this` is.
type CheckCookie = extern "C" fn(cookie: u32);

/// `int _except_handler4_common(PUINT cookie, void (__fastcall *check)(UINT),
/// PEXCEPTION_RECORD, PEXCEPTION_REGISTRATION, PCONTEXT, PVOID)`: what each
/// image's own `_except_handler4` calls with its cookie and its
/// `__security_check_cookie`, which ends the process for a wrong one.
#[unsafe(no_mangle)]
pub extern "C" fn _except_handler4_common(
    cookie: GuestPtr<u32>,
    check: FnPtr<CheckCookie>,
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<TryFrame>,
    context: GuestPtr<Context32>,
    _dc: GuestPtr<GuestPtr<Registration>>,
) -> u32 {
    let at = cookies(cookie, frame);
    let c = at.read();
    let validate = |saved: i32, xor: i32| {
        let ebp = ebp(frame);
        // A number: on the function's frame.
        let saved = GuestPtr::<u32>::new(ebp.wrapping_add_signed(saved).into()).read(); // raw-address: relative to the function's EBP
        frame32::call_this(check.addr() as u32, saved ^ ebp.wrapping_add_signed(xor), &[]); // raw-address: relative to the function's EBP
    };
    handle(record, frame, context, table4(at), || {
        if c.gs != NO_COOKIE {
            validate(c.gs, c.gs_xor);
        }
        validate(c.eh, c.eh_xor);
    })
}

/// `void _global_unwind2(PVOID frame)`
#[unsafe(no_mangle)]
pub extern "C" fn _global_unwind2(frame: GuestPtr<TryFrame>) {
    global_unwind(frame);
}

/// `void _local_unwind2(PEXCEPTION_REGISTRATION frame, DWORD level)`: what a
/// `return` or `goto` out of a `__try` calls.
#[unsafe(no_mangle)]
pub extern "C" fn _local_unwind2(frame: GuestPtr<TryFrame>, level: u32) {
    local_unwind(frame, level, table3(frame));
}

/// `void _local_unwind4(PUINT cookie, PEXCEPTION_REGISTRATION frame, DWORD
/// level)`
#[unsafe(no_mangle)]
pub extern "C" fn _local_unwind4(cookie: GuestPtr<u32>, frame: GuestPtr<TryFrame>, level: u32) {
    local_unwind(frame, level, table4(cookies(cookie, frame)));
}

// ------------------------------------------------------------ setjmp

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// `_JUMP_BUFFER` (`setjmp.h`, x86).
    #[repr(C)]
    pub struct JumpBuffer {
        ebp: u32 = 0,
        ebx: u32 = 4,
        edi: u32 = 8,
        esi: u32 = 12,
        /// At `setjmp`'s return address.
        esp: u32 = 16,
        eip: u32 = 20,
        /// `fs:[0]`.
        registration: GuestPtr<TryFrame> = 24,
        try_level: u32 = 28,
        /// [`JMPBUF_COOKIE`] when `_setjmp3` filled the buffer: the two fields
        /// after it are valid.
        cookie: u32 = 32,
        /// How to unwind the registration's function to `try_level`; NULL for
        /// [`_local_unwind2`].
        unwind_func: FnPtr<UnwindFunction> = 36,
        unwind_data: [u32; 6] = 40,
    }
}

type UnwindFunction = extern "system" fn(GuestPtr<JumpBuffer>);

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

/// What `_setjmp` (`args` NULL) and `_setjmp3` (`args` at the count) keep
/// besides the registers. The compiler passes `_setjmp3` the unwind function
/// of the caller's own frame, its try level and what the function needs; with
/// none of them the level is read where every registration of a `__try` has
/// it.
extern "C" fn fill_jump_buffer(b: GuestPtr<JumpBuffer>, args: GuestPtr<u32>) {
    let frame = chain_head().read().cast::<TryFrame>();
    let framed = frame.cast() != CHAIN_END;
    field!(b, JumpBuffer.registration).write(frame);
    let count = if args.is_null() { 0 } else { args.read() };
    let arg = |i: u32| args.add(1 + i as usize).read();
    if !args.is_null() {
        field!(b, JumpBuffer.cookie).write(JMPBUF_COOKIE);
        // A number: one of the variadic arguments.
        let function = if framed && count > 0 { FnPtr::new(arg(0).into()) } else { FnPtr::null() }; // raw-address: one of the variadic arguments
        field!(b, JumpBuffer.unwind_func).write(function);
    }
    let level = if !framed {
        NONE3
    } else if count > 1 {
        arg(1)
    } else {
        field!(frame, TryFrame.try_level).read()
    };
    field!(b, JumpBuffer.try_level).write(level);
    if framed && count > 2 {
        let data = GuestSlice::from(field!(b, JumpBuffer.unwind_data));
        for i in 0..(count - 2).min(6) {
            data.set(i as usize, arg(2 + i));
        }
    }
}

/// `longjmp`'s unwinding: the frames inside the one that called `setjmp`,
/// then that one to its try level.
extern "C" fn longjmp_unwind(b: GuestPtr<JumpBuffer>) {
    let frame = field!(b, JumpBuffer.registration).read();
    if chain_head().read() != frame.cast() {
        // The end of the chain too: every registration goes.
        global_unwind(frame);
    }
    if frame.cast() == CHAIN_END {
        return;
    }
    let versioned = field!(b, JumpBuffer.cookie).read() == JMPBUF_COOKIE;
    match field!(b, JumpBuffer.unwind_func).read().get() {
        Some(unwind) if versioned => unwind.call((b,)),
        _ => _seh_longjmp_unwind(b),
    }
}

/// `void __stdcall _seh_longjmp_unwind(_JUMP_BUFFER *)`: the unwind function
/// of a third-version frame.
#[unsafe(no_mangle)]
pub extern "system" fn _seh_longjmp_unwind(b: GuestPtr<JumpBuffer>) {
    let frame = field!(b, JumpBuffer.registration).read();
    local_unwind(frame, field!(b, JumpBuffer.try_level).read(), table3(frame));
}

/// `void __stdcall _seh_longjmp_unwind4(_JUMP_BUFFER *)`: of a
/// fourth-version one, whose cookie's address the buffer has.
#[unsafe(no_mangle)]
pub extern "system" fn _seh_longjmp_unwind4(b: GuestPtr<JumpBuffer>) {
    // A number: one of `_setjmp3`'s variadic arguments.
    let cookie = GuestPtr::new(GuestSlice::from(field!(b, JumpBuffer.unwind_data)).get(0).into()); // raw-address: one of the variadic arguments
    let frame = field!(b, JumpBuffer.registration).read();
    local_unwind(frame, field!(b, JumpBuffer.try_level).read(), table4(cookies(cookie, frame)));
}
