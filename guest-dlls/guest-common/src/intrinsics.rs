//! Symbols the linker needs that rustc must not export. The DLL entry
//! point is per DLL: see [`crate::dll_entry`].
//!
//! `core` calls `memcpy` and friends, and on `x86_64-pc-windows-gnu` they
//! normally come from msvcrt.dll, which would make every guest DLL import
//! msvcrt (and ntdll must import nothing). The sysroot's compiler_builtins
//! is built without its `mem` feature, so we provide them here.
//!
//! Win64 ABI: arguments in RCX, RDX, R8; RDI and RSI are callee-saved, so
//! functions using `rep movs/stos` save them, with SEH unwind directives.
//! The direction flag is clear on entry and exit.
//!
//! Only assembled for Windows targets; a host `cargo check` skips it.
//!
//! The i686 set (WoW64, D1126) follows below the x64 one: cdecl, arguments
//! on the stack, EBX, ESI, EDI and EBP callee-saved, C names with a
//! leading underscore, and no `.seh_*` directives (32-bit code unwinds
//! through the `fs:[0]` chain, not tables).

#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    r#"
    .text

    .globl memcpy
    .def memcpy; .scl 2; .type 32; .endef
    .seh_proc memcpy
memcpy:
    push rdi
    .seh_pushreg rdi
    push rsi
    .seh_pushreg rsi
    .seh_endprologue
    mov rax, rcx
    mov rdi, rcx
    mov rsi, rdx
    mov rcx, r8
    rep movsb
    pop rsi
    pop rdi
    ret
    .seh_endproc

    .globl memmove
    .def memmove; .scl 2; .type 32; .endef
    .seh_proc memmove
memmove:
    push rdi
    .seh_pushreg rdi
    push rsi
    .seh_pushreg rsi
    .seh_endprologue
    mov rax, rcx
    mov rdi, rcx
    mov rsi, rdx
    mov rcx, r8
    // Copy backwards when dst lies inside (src, src + n).
    cmp rdi, rsi
    jbe 2f
    lea rdx, [rsi + rcx]
    cmp rdi, rdx
    jae 2f
    lea rsi, [rsi + rcx - 1]
    lea rdi, [rdi + rcx - 1]
    std
    rep movsb
    cld
    jmp 3f
2:
    rep movsb
3:
    pop rsi
    pop rdi
    ret
    .seh_endproc

    .globl memset
    .def memset; .scl 2; .type 32; .endef
    .seh_proc memset
memset:
    push rdi
    .seh_pushreg rdi
    .seh_endprologue
    mov r9, rcx
    mov rdi, rcx
    mov eax, edx
    mov rcx, r8
    rep stosb
    mov rax, r9
    pop rdi
    ret
    .seh_endproc

    // Leaf functions without a frame need no unwind info.
    //
    // `memcmp` and `strlen` take 16 bytes at a step with SSE2 (D827): a
    // byte loop was a tenth of a game's main thread. XMM0 and XMM1 are
    // volatile in Win64.
    //
    // `memcmp` answers -1, 0 or 1 as Windows' does (D1465): the carry of the
    // comparison that differs, spread over EAX, with the lowest bit set. It
    // and its byte loop are aligned: across a 64-byte line the loop took half
    // as long again for a last byte that differs.
    //
    // A program may give a count that runs into memory it does not have,
    // when the difference comes before (native run E4, D1646). So a block is
    // read only where neither text's page ends in it, and the bytes around a
    // page's end one by one: nothing is touched that the byte loop would not
    // touch.
    .p2align 4
    .globl memcmp
    .def memcmp; .scl 2; .type 32; .endef
memcmp:
    cmp r8, 16
    jb 4f
    // Usually both texts lie within their pages.
    mov eax, ecx
    or eax, edx
    and eax, 4095
    add rax, r8
    cmp rax, 4096
    ja 2f
7:
    movdqu xmm0, [rcx]
    movdqu xmm1, [rdx]
    pcmpeqb xmm0, xmm1
    pmovmskb eax, xmm0
    xor eax, 0xffff
    jnz 9f
    add rcx, 16
    add rdx, 16
    sub r8, 16
    cmp r8, 16
    jae 7b
    jmp 4f
2:
    // R9 is how many blocks there are before a page's end, and R8 what
    // remains behind them.
    mov r9, rcx
    or r9, -4096
    mov rax, rdx
    or rax, -4096
    cmp r9, rax
    cmovl r9, rax
    neg r9
    shr r9, 4
    mov rax, r8
    shr rax, 4
    cmp r9, rax
    cmova r9, rax
    test r9, r9
    jz 3f
    mov rax, r9
    shl rax, 4
    sub r8, rax
8:
    movdqu xmm0, [rcx]
    movdqu xmm1, [rdx]
    pcmpeqb xmm0, xmm1
    pmovmskb eax, xmm0
    xor eax, 0xffff
    jnz 9f
    add rcx, 16
    add rdx, 16
    dec r9
    jnz 8b
    cmp r8, 16
    jae 2b
4:
    test r8, r8
    jz 5f
    .p2align 4
10:
    movzx eax, byte ptr [rcx]
    cmp al, byte ptr [rdx]
    jne 11f
    inc rcx
    inc rdx
    dec r8
    jnz 10b
5:
    xor eax, eax
    ret
9:
    // The first differing byte of the block.
    bsf eax, eax
    movzx r9d, byte ptr [rcx + rax]
    cmp r9b, byte ptr [rdx + rax]
11:
    sbb eax, eax
    or eax, 1
    ret
3:
    // A page ends within the next 16 bytes.
    mov r9d, 16
    sub r8, 16
12:
    movzx eax, byte ptr [rcx]
    cmp al, byte ptr [rdx]
    jne 11b
    inc rcx
    inc rdx
    dec r9d
    jnz 12b
    cmp r8, 16
    jae 2b
    jmp 4b

    .globl bcmp
    .def bcmp; .scl 2; .type 32; .endef
bcmp:
    jmp memcmp

    // Aligned 16-byte loads never cross a page, so reading the whole block
    // that holds the terminator cannot fault where a byte loop would not.
    .globl strlen
    .def strlen; .scl 2; .type 32; .endef
strlen:
    mov rdx, rcx
    mov rax, rcx
    and rax, -16
    pxor xmm0, xmm0
    movdqa xmm1, [rax]
    pcmpeqb xmm1, xmm0
    pmovmskb r8d, xmm1
    and ecx, 15
    shr r8d, cl
    test r8d, r8d
    jnz 7f
6:
    add rax, 16
    movdqa xmm1, [rax]
    pcmpeqb xmm1, xmm0
    pmovmskb r8d, xmm1
    test r8d, r8d
    jz 6b
    bsf r8d, r8d
    add rax, r8
    sub rax, rdx
    ret
7:
    bsf eax, r8d
    ret

    // `___chkstk_ms`: LLVM calls it before allocating a frame of 4 KiB or
    // more, with the size in RAX; it touches every page of the new frame
    // from the top down, so a frame cannot skip the guard page. Every
    // register is preserved but the flags.
    .globl ___chkstk_ms
    .def ___chkstk_ms; .scl 2; .type 32; .endef
    .seh_proc ___chkstk_ms
___chkstk_ms:
    push rcx
    .seh_pushreg rcx
    push rax
    .seh_pushreg rax
    .seh_endprologue
    lea rcx, [rsp + 24]
8:
    cmp rax, 0x1000
    jb 9f
    sub rcx, 0x1000
    or qword ptr [rcx], 0
    sub rax, 0x1000
    jmp 8b
9:
    sub rcx, rax
    or qword ptr [rcx], 0
    pop rax
    pop rcx
    ret
    .seh_endproc

    // The language handler rustc names in the unwind information of
    // functions with cleanups. With panic=abort no Rust unwinding ever
    // happens, but an SEH exception may unwind through our frames to a
    // handler above them (D81): skip the frame, `ExceptionContinueSearch`.
    .globl rust_eh_personality
    .def rust_eh_personality; .scl 2; .type 32; .endef
rust_eh_personality:
    mov eax, 1
    ret

    // core is precompiled with unwinding; with panic=abort this is never
    // reached, but the linker needs it. Trap if it ever is.

    .globl _Unwind_Resume
    .def _Unwind_Resume; .scl 2; .type 32; .endef
_Unwind_Resume:
    ud2
"#
);

#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    r#"
    .text

    .globl _memcpy
    .def _memcpy; .scl 2; .type 32; .endef
_memcpy:
    push edi
    push esi
    mov edi, [esp + 12]
    mov esi, [esp + 16]
    mov ecx, [esp + 20]
    mov eax, edi
    rep movsb
    pop esi
    pop edi
    ret

    .globl _memmove
    .def _memmove; .scl 2; .type 32; .endef
_memmove:
    push edi
    push esi
    mov edi, [esp + 12]
    mov esi, [esp + 16]
    mov ecx, [esp + 20]
    mov eax, edi
    // Copy backwards when dst lies inside (src, src + n).
    cmp edi, esi
    jbe 2f
    lea edx, [esi + ecx]
    cmp edi, edx
    jae 2f
    lea esi, [esi + ecx - 1]
    lea edi, [edi + ecx - 1]
    std
    rep movsb
    cld
    jmp 3f
2:
    rep movsb
3:
    pop esi
    pop edi
    ret

    .globl _memset
    .def _memset; .scl 2; .type 32; .endef
_memset:
    push edi
    mov edi, [esp + 8]
    mov eax, [esp + 12]
    mov ecx, [esp + 16]
    mov edx, edi
    rep stosb
    mov eax, edx
    pop edi
    ret

    // The x64 set's, with the same blocks and the same answers (D1646).
    .p2align 4
    .globl _memcmp
    .def _memcmp; .scl 2; .type 32; .endef
_memcmp:
    push esi
    push edi
    mov esi, [esp + 12]
    mov edi, [esp + 16]
    mov ecx, [esp + 20]
    cmp ecx, 16
    jb 4f
    cmp ecx, 4096
    ja 2f
    mov eax, esi
    or eax, edi
    and eax, 4095
    add eax, ecx
    cmp eax, 4096
    ja 2f
7:
    movdqu xmm0, [esi]
    movdqu xmm1, [edi]
    pcmpeqb xmm0, xmm1
    pmovmskb eax, xmm0
    xor eax, 0xffff
    jnz 9f
    add esi, 16
    add edi, 16
    sub ecx, 16
    cmp ecx, 16
    jae 7b
    jmp 4f
2:
    mov edx, esi
    or edx, -4096
    mov eax, edi
    or eax, -4096
    cmp edx, eax
    cmovl edx, eax
    neg edx
    shr edx, 4
    mov eax, ecx
    shr eax, 4
    cmp edx, eax
    cmova edx, eax
    test edx, edx
    jz 3f
    mov eax, edx
    shl eax, 4
    sub ecx, eax
8:
    movdqu xmm0, [esi]
    movdqu xmm1, [edi]
    pcmpeqb xmm0, xmm1
    pmovmskb eax, xmm0
    xor eax, 0xffff
    jnz 9f
    add esi, 16
    add edi, 16
    dec edx
    jnz 8b
    cmp ecx, 16
    jae 2b
4:
    test ecx, ecx
    jz 5f
    .p2align 4
10:
    movzx edx, byte ptr [esi]
    cmp dl, byte ptr [edi]
    jne 6f
    inc esi
    inc edi
    dec ecx
    jnz 10b
5:
    xor eax, eax
    pop edi
    pop esi
    ret
9:
    // The first differing byte of the block.
    bsf eax, eax
    movzx edx, byte ptr [esi + eax]
    cmp dl, byte ptr [edi + eax]
6:
    sbb eax, eax
    or eax, 1
    pop edi
    pop esi
    ret
3:
    // A page ends within the next 16 bytes.
    mov edx, 16
    sub ecx, 16
12:
    movzx eax, byte ptr [esi]
    cmp al, byte ptr [edi]
    jne 6b
    inc esi
    inc edi
    dec edx
    jnz 12b
    cmp ecx, 16
    jae 2b
    jmp 4b

    .globl _bcmp
    .def _bcmp; .scl 2; .type 32; .endef
_bcmp:
    jmp _memcmp

    .globl _strlen
    .def _strlen; .scl 2; .type 32; .endef
_strlen:
    // Aligned blocks, as in the x64 set.
    mov ecx, [esp + 4]
    mov eax, ecx
    and eax, -16
    pxor xmm0, xmm0
    movdqa xmm1, [eax]
    pcmpeqb xmm1, xmm0
    pmovmskb edx, xmm1
    and ecx, 15
    shr edx, cl
    test edx, edx
    jnz 7f
6:
    add eax, 16
    movdqa xmm1, [eax]
    pcmpeqb xmm1, xmm0
    pmovmskb edx, xmm1
    test edx, edx
    jz 6b
    bsf edx, edx
    add eax, edx
    sub eax, [esp + 4]
    ret
7:
    bsf eax, edx
    ret

    // See the x64 set: never reached with panic=abort, SEH skips the frame.
    .globl _rust_eh_personality
    .def _rust_eh_personality; .scl 2; .type 32; .endef
_rust_eh_personality:
    mov eax, 1
    ret

    .globl __Unwind_Resume
    .def __Unwind_Resume; .scl 2; .type 32; .endef
__Unwind_Resume:
    ud2

    // The target's rsbegin.o registers its DWARF frames with these (D1126).
    // Guest DLLs never unwind through DWARF, so there is nothing to record.
    .globl ___register_frame_info
    .def ___register_frame_info; .scl 2; .type 32; .endef
___register_frame_info:
    ret

    .globl ___deregister_frame_info
    .def ___deregister_frame_info; .scl 2; .type 32; .endef
___deregister_frame_info:
    xor eax, eax
    ret
"#
);

// D123: the small safe SSE2 math instruction boundary.
/// Read this thread's MXCSR without changing it.
pub fn mxcsr() -> u32 {
    let mut value = 0u32;
    // SAFETY: STMXCSR writes exactly four bytes to a live aligned local.
    unsafe { core::arch::asm!("stmxcsr [{}]", in(reg) &mut value, options(nostack, preserves_flags)) };
    value
}

fn load_mxcsr(value: u32) {
    // SAFETY: private callers use captured MXCSR values or the baseline
    // control word with only architectural rounding/status fields changed.
    unsafe { core::arch::asm!("ldmxcsr [{}]", in(reg) &value, options(nostack, preserves_flags)) };
}

/// The x87 unit's control and status words, which 32-bit code uses beside
/// the SSE ones (D1150).
#[cfg(target_arch = "x86")]
pub mod x87 {
    pub fn control() -> u16 {
        let mut word = 0u16;
        // SAFETY: FNSTCW writes two bytes to a live local.
        unsafe { core::arch::asm!("fnstcw word ptr [{}]", in(reg) &mut word, options(nostack, preserves_flags)) };
        word
    }

    pub fn load_control(word: u16) {
        // SAFETY: FLDCW reads two bytes of a live local.
        unsafe { core::arch::asm!("fldcw word ptr [{}]", in(reg) &word, options(nostack, preserves_flags)) };
    }

    pub fn status() -> u16 {
        let word: u16;
        // SAFETY: FNSTSW writes AX only.
        unsafe { core::arch::asm!("fnstsw ax", out("ax") word, options(nomem, nostack, preserves_flags)) };
        word
    }

    /// Clear the exception flags. The register stack is left alone.
    pub fn clear() {
        // SAFETY: FNCLEX changes only the status word's exception flags.
        unsafe { core::arch::asm!("fnclex", options(nomem, nostack, preserves_flags)) };
    }

    /// Replace the exception flags by the six low bits of `flags`, through
    /// the environment: no instruction writes the status word alone.
    pub fn set_flags(flags: u16) {
        let mut environment = [0u32; 7];
        // SAFETY: FNSTENV writes the 28-byte 32-bit environment to a live
        // local and masks the exceptions, which the FLDENV below undoes.
        unsafe {
            core::arch::asm!("fnstenv [{}]", in(reg) environment.as_mut_ptr(), options(nostack, preserves_flags))
        };
        environment[1] = environment[1] & !0x80BF | u32::from(flags & 0x3F);
        // SAFETY: FLDENV reads the same local, a valid environment.
        unsafe { core::arch::asm!("fldenv [{}]", in(reg) environment.as_ptr(), options(nostack, preserves_flags)) };
    }
}

/// The calling thread's Windows control word: the SSE unit's, on x86 with
/// the x87 unit's (D1150).
pub fn control_word() -> u32 {
    let sse = crt::math::control::word(mxcsr());
    #[cfg(target_arch = "x86")]
    let sse = crt::math::control::x87::combined(crt::math::control::x87::word(x87::control()), sse);
    sse
}

/// The calling thread's Windows status flags, of both units on x86.
pub fn status_word() -> u32 {
    let sse = crt::math::control::status(mxcsr());
    #[cfg(target_arch = "x86")]
    let sse = sse | crt::math::control::status(x87::status().into());
    sse
}

/// [`control_fp`] on x86, over both units: a bit that is no control is
/// ignored, and the precision control is the x87 unit's.
#[cfg(target_arch = "x86")]
pub fn control_fp(value: u32, mask: u32, preserve_denormal_exception: bool) -> Option<u32> {
    use crt::math::control;
    let mask = mask & control::x87::ALL & if preserve_denormal_exception { !0x80000 } else { !0 };
    let sse = mask & (control::EXCEPTIONS | control::ROUNDING | control::DENORMALS);
    let desired = control::update(mxcsr(), value, sse, false)?;
    if desired & !supported_mxcsr_mask() != 0 {
        return None;
    }
    x87::load_control(control::x87::update(x87::control(), value, mask));
    load_mxcsr(desired);
    Some(control_word())
}

/// Apply validated portable Windows x64 controls to the current thread.
#[cfg(not(target_arch = "x86"))]
pub fn control_fp(value: u32, mask: u32, preserve_denormal_exception: bool) -> Option<u32> {
    let old = mxcsr();
    let desired = crt::math::control::update(old, value, mask, preserve_denormal_exception)?;
    let supported = supported_mxcsr_mask();
    if desired & !supported != 0 {
        return None;
    }
    load_mxcsr(desired);
    Some(crt::math::control::word(desired))
}

fn supported_mxcsr_mask() -> u32 {
    // The FXSAVE image: 512 bytes, 16-aligned.
    let mut state = nt_types::abi::XmmSaveArea32::default();
    // SAFETY: baseline x64 FXSAVE observes the processor mask and writes
    // exactly 512 bytes to this live aligned local without changing FP state.
    unsafe { core::arch::asm!("fxsave [{}]", in(reg) &mut state, options(nostack, preserves_flags)) };
    let raw = state.mx_csr_mask;
    if raw == 0 { 0xffbf } else { raw }
}

/// D160 restore only documented portable SSE control/status fields. Reject
/// unsupported values and CPU bits before touching hardware; retain x87 and
/// every unrelated field. No arbitrary raw MXCSR word is accepted.
pub fn restore_fp_environment(control: u32, status: u32) -> bool {
    use crt::math::control::{self, DENORMALS, EXCEPTIONS, ROUNDING};
    let fields = EXCEPTIONS | ROUNDING | DENORMALS;
    if control & !fields != 0 || status & !EXCEPTIONS != 0 {
        return false;
    }
    let old = mxcsr();
    let Some(word) = control::update(old, control, fields, false) else { return false };
    let desired = (word & !0x3f) | control::exception_bits(status);
    if desired & !supported_mxcsr_mask() != 0 {
        return false;
    }
    #[cfg(target_arch = "x86")]
    {
        // The status first: an exception it leaves unmasked waits for the
        // program's next x87 instruction, as Windows' does.
        x87::set_flags(control::exception_bits(status) as u16);
        x87::load_control(control::x87::update(x87::control(), control, EXCEPTIONS | ROUNDING));
    }
    load_mxcsr(desired);
    true
}

/// Set selected standard FE sticky flags without raising a new exception.
/// Other flags, all controls and the x87 environment remain unchanged.
pub fn set_exception_flags(flags: u32, mask: u32) {
    let selected = mask & 0x1f;
    let bits = crt::math::control::exception_bits(selected);
    let desired = (mxcsr() & !bits) | crt::math::control::exception_bits(flags & selected);
    load_mxcsr(desired);
}

/// Candidate `_fpreset`: return the x87 unit to its initial state and SSE to
/// the documented x64 default (all exceptions masked, nearest, no flags).
pub fn reset_fp() {
    // SAFETY: FNINIT takes no operands and only reinitializes the x87 environment.
    unsafe { core::arch::asm!("fninit", options(nostack)) };
    // Windows' own default is the 53-bit precision, not FNINIT's 64.
    #[cfg(target_arch = "x86")]
    x87::load_control(0x27F);
    load_mxcsr(0x1f80);
}

/// Clear only the exception flags, the x87 unit's too on x86; return the
/// previous portable status.
pub fn clear_fp() -> u32 {
    let status = status_word();
    #[cfg(target_arch = "x86")]
    x87::clear();
    load_mxcsr(mxcsr() & !0x3f);
    status
}

/// Clear only the requested standard Windows FE_* exception status flags.
pub fn clear_exceptions(flags: u32) {
    let mask = crt::math::control::exception_bits(flags & 0x1f);
    #[cfg(target_arch = "x86")]
    x87::set_flags(x87::status() & !(mask as u16));
    load_mxcsr(mxcsr() & !mask);
}

/// SSE2 square root in the requested mode (0 nearest, 1 down, 2 up, 3 zero),
/// with gradual underflow and masked exceptions. Restore the caller exactly.
pub fn sqrt(bits: u64, single: bool, rounding: u32) -> (u64, u32) {
    let old = mxcsr();
    load_mxcsr(0x1f80 | ((rounding & 3) << 13));
    let result = if single {
        let mut value = f32::from_bits(bits as u32);
        // SAFETY: SSE2 is the x86-64 baseline; the operand is a register.
        // Deliberately not `pure`: MXCSR rounding/status are observable.
        unsafe { core::arch::asm!("sqrtss {v}, {v}", v = inout(xmm_reg) value, options(nostack, preserves_flags)) };
        u64::from(value.to_bits())
    } else {
        let mut value = f64::from_bits(bits);
        // SAFETY: as above, binary64 precision without excess intermediates.
        unsafe { core::arch::asm!("sqrtsd {v}, {v}", v = inout(xmm_reg) value, options(nostack, preserves_flags)) };
        value.to_bits()
    };
    let flags = mxcsr() & 0x3f;
    load_mxcsr(old);
    (result, flags)
}

/// Publish only the requested architectural exception bits. Preserve every
/// control bit and old sticky flag. Generate an actual SSE exception when
/// the caller has unmasked one of the requested exceptions.
pub fn publish(flags: u32) {
    let flags = flags & 0x3f;
    if flags == 0 {
        return;
    }
    let old = mxcsr();
    // D829: most calls find their flags already raised (a game's INEXACT
    // stays set); LDMXCSR is then a no-op and is skipped.
    if old | flags != old {
        load_mxcsr(old | flags);
    }
    let pending = flags & !(old >> 7);
    if pending == 0 {
        return;
    }
    let (a, b, multiply) = if pending & 1 != 0 {
        (0, 0, false)
    } else if pending & 4 != 0 {
        (0x3ff0_0000_0000_0000, 0, false)
    } else if pending & 2 != 0 {
        (1, 0x3ff0_0000_0000_0000, true)
    } else if pending & 8 != 0 {
        (0x7fef_ffff_ffff_ffff, 0x7fef_ffff_ffff_ffff, true)
    } else if pending & 16 != 0 {
        (0x0010_0000_0000_0000, 0x0010_0000_0000_0000, true)
    } else {
        (0x4000_0000_0000_0000, 0x4008_0000_0000_0000, false)
    };
    let mut left = f64::from_bits(a);
    let right = f64::from_bits(b);
    if multiply {
        // SAFETY: register-only SSE2 operation; the caller explicitly
        // unmasked the exception that this instruction must deliver.
        unsafe {
            core::arch::asm!("mulsd {a}, {b}", a = inout(xmm_reg) left, b = in(xmm_reg) right, options(nostack, preserves_flags))
        };
    } else {
        // SAFETY: as above. No Rust division or optimizer-controlled flags.
        unsafe {
            core::arch::asm!("divsd {a}, {b}", a = inout(xmm_reg) left, b = in(xmm_reg) right, options(nostack, preserves_flags))
        };
    }
    core::hint::black_box(left);
}

/// C integer division's undefined zero/overflow domain raises the actual x86
/// divide exception at the permitted instruction boundary (D130).
pub fn integer_divide_fault(numerator: i64, denominator: i64, wide: bool) -> ! {
    #[cfg(target_arch = "x86_64")]
    if wide {
        // SAFETY: reached only for zero divisor or MIN/-1, both of which
        // architecturally raise #DE. No memory operands. UD2 forbids return
        // even if a guest exception handler repairs and resumes the division.
        unsafe {
            core::arch::asm!("cqo","idiv rcx","ud2",in("rax") numerator,in("rcx") denominator,options(noreturn,nostack))
        };
    }
    // i686 has no 64-bit idiv: the same #DE comes from the 32-bit one, with
    // MIN/-1 or a zero divisor in its own width.
    #[cfg(target_arch = "x86")]
    let (numerator, denominator) = if wide {
        (if denominator == -1 { i64::from(i32::MIN) } else { numerator }, denominator.signum())
    } else {
        (numerator, denominator)
    };
    {
        // SAFETY: same conditions at the 32-bit Windows int/long width.
        unsafe {
            core::arch::asm!("cdq","idiv ecx","ud2",in("eax") numerator as i32,in("ecx") denominator as i32,options(noreturn,nostack))
        };
    }
}
