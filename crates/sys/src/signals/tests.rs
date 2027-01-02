use super::*;

#[test]
fn simd_status_uses_unmasked_mxcsr_and_preserves_exception_priority() {
    let statuses = [
        NtStatus::FLOAT_INVALID_OPERATION,
        NtStatus::FLOAT_DENORMAL_OPERAND,
        NtStatus::FLOAT_DIVIDE_BY_ZERO,
        NtStatus::FLOAT_OVERFLOW,
        NtStatus::FLOAT_UNDERFLOW,
        NtStatus::FLOAT_INEXACT_RESULT,
    ];
    assert_eq!(simd_exception(0x1f80 | 0x3f), None);
    for (bit, status) in statuses.into_iter().enumerate() {
        assert_eq!(simd_exception((0x1f80 & !(1 << (7 + bit))) | (1 << bit)), Some(status));
        assert_eq!(simd_exception((0x1f80 & !(1 << (7 + bit))) | (0x3f & !(1 << bit))), None);
    }
    assert_eq!(simd_exception((0x1f80 & !0x180) | 3), Some(NtStatus::FLOAT_INVALID_OPERATION));
    assert_eq!(simd_exception((0x1f80 & !0x300) | 6), Some(NtStatus::FLOAT_DIVIDE_BY_ZERO));
    assert_eq!(simd_exception((0x1f80 & !0x1800) | 0x30), Some(NtStatus::FLOAT_UNDERFLOW));
}

/// Called only in the bounded copy-test child. Even an otherwise eligible
/// copy fixup must not hide a fault during SEH delivery.
pub(crate) fn nested_copy_fault(mem: crate::guest_copy::GuestAccess, addr: u64) {
    DELIVERING.with(|s| s.set(Some(First { sig: SIGSEGV, code: STATUS_ACCESS_VIOLATION, rip: 0x1234, addr: 0 })));
    let _ = mem.read(addr, &mut [0]);
    panic!("a nested delivery fault returned");
}

#[test]
fn a_fetch_below_the_guest_range_is_the_guests() {
    // In the guest range: the guest's, whatever the address.
    assert!(guest_rip(SIGSEGV, GUEST_START, 0));
    assert!(guest_rip(SIGILL, GUEST_END - 1, 0));
    // A call through NULL or a small pointer: the fetch at RIP faulted.
    assert!(guest_rip(SIGSEGV, 0, 0));
    assert!(guest_rip(SIGSEGV, 0x1234, 0x1234));
    // Not a fetch (a data fault with RIP below the range), another signal,
    // or a RIP above the range (the runtime, the gate): host code.
    assert!(!guest_rip(SIGSEGV, 0x1234, 0));
    assert!(!guest_rip(SIGBUS, 0, 0));
    assert!(!guest_rip(SIGILL, 0, 0));
    assert!(!guest_rip(SIGSEGV, GUEST_END, GUEST_END));
    assert!(!guest_rip(SIGSEGV, 0x7f00_0000_0000, 0x7f00_0000_0000));
}

#[test]
fn statuses() {
    assert_eq!(status_for(SIGSEGV).0, 0xC000_0005);
    assert_eq!(status_for(SIGBUS).0, 0xC000_0005);
    assert_eq!(status_for(SIGILL).0, 0xC000_001D);
    assert_eq!(status_for(SIGFPE).0, 0xC000_0094);
    assert_eq!(status_for(SIGTRAP).0, 0x8000_0003);
}

#[test]
fn fault_line_format() {
    let l = fault_line(SIGSEGV, 0xC000_0005, 0x1_4000_1000, 0, b"");
    assert_eq!(
        std::str::from_utf8(l.as_bytes()).unwrap(),
        "minwine: unhandled SIGSEGV at rip=0x140001000, fault address 0x0; exiting with 0xC0000005\n"
    );
    let l = fault_line(SIGFPE, 0xC000_0094, u64::MAX, u64::MAX, b"in host code");
    assert_eq!(
        std::str::from_utf8(l.as_bytes()).unwrap(),
        "minwine: unhandled SIGFPE at rip=0xFFFFFFFFFFFFFFFF, fault address 0xFFFFFFFFFFFFFFFF (in host code); \
         exiting with 0xC0000094\n"
    );
    assert_eq!(std::str::from_utf8(fault_line(SIGSEGV, 0xC000_00FD, 1, 2, b"stack overflow").as_bytes()).unwrap(), {
        "minwine: unhandled SIGSEGV at rip=0x1, fault address 0x2 (stack overflow); exiting with 0xC00000FD\n"
    });
}

#[test]
fn vulkan_line_names_the_command() {
    let l = vulkan_line("vkCmdCopyBufferToImage2KHR");
    assert_eq!(
        std::str::from_utf8(l.as_bytes()).unwrap(),
        "minwine: fault in host code during vulkan-1.dll's vkCmdCopyBufferToImage2KHR: the Vulkan driver was \
         most likely given a bad pointer, which ends the process (D761)\n"
    );
    // The longest command name still fits the line.
    let longest = nt_types::vulkan::COMMANDS.iter().map(|c| c.name).max_by_key(|n| n.len()).unwrap();
    assert!(vulkan_line(longest).as_bytes().ends_with(b"(D761)\n"), "{longest}");
}

/// D837: a host extension's call is named in the fault line, and recorded
/// per thread, nested calls restoring the outer one.
#[test]
fn host_calls_are_recorded_per_thread_and_named() {
    assert_eq!(host_call(), None);
    in_host_call("a.dll", "Outer", || {
        assert_eq!(host_call(), Some(("a.dll", "Outer")));
        in_host_call("a.dll", "Inner", || assert_eq!(host_call(), Some(("a.dll", "Inner"))));
        assert_eq!(host_call(), Some(("a.dll", "Outer")));
        std::thread::spawn(|| assert_eq!(host_call(), None, "per thread")).join().unwrap();
    });
    assert_eq!(host_call(), None);
    let l = host_call_line("a.dll", "Iface001::Method");
    assert_eq!(
        std::str::from_utf8(l.as_bytes()).unwrap(),
        "minwine: fault in host code during a.dll's Iface001::Method: the host library was most likely given a \
         bad pointer, which ends the process (D761)\n"
    );
}

const RIP: u64 = 0x1_4000_1000;

fn regs() -> [u64; reg::COUNT] {
    let mut g = [0u64; reg::COUNT];
    for (i, r) in g.iter_mut().enumerate() {
        *r = 0x1000 + i as u64;
    }
    g[reg::RIP] = RIP;
    g[reg::RSP] = 0x20_0000;
    g[reg::EFL] = 0x246;
    g
}

/// Instruction bytes at `RIP`.
fn code(bytes: &'static [u8]) -> impl FnMut(u64) -> u8 {
    move |at| {
        let i = at.checked_sub(RIP).expect("read before RIP") as usize;
        *bytes.get(i).expect("read past the instruction")
    }
}

fn no_code(_: u64) -> u8 {
    panic!("no instruction bytes needed")
}

#[test]
fn page_faults_report_the_access_and_the_address() {
    let mut g = regs();
    g[reg::TRAPNO] = TRAP_PAGE_FAULT;
    for (err, kind) in [(0x4, 0), (0x6, 1), (0x14, 8), (0x15, 8)] {
        g[reg::ERR] = err;
        let e = classify(SIGSEGV, 1, 0x1234, &g, None, no_code).unwrap();
        assert_eq!((e.code, e.address, e.nparams, e.params), (0xC000_0005, RIP, 2, [kind, 0x1234, 0]), "err {err:#x}");
        // D170: SIGBUS BUS_ADRERR (a view past its file's end) is an in-page error.
        let e = classify(SIGBUS, 2, 0x1234, &g, None, no_code).unwrap();
        assert_eq!((e.code, e.nparams, e.params), (0xC000_0006, 3, [kind, 0x1234, 0xC000_0185]), "err {err:#x}");
    }
    // Not a page fault: the error code means nothing.
    g[reg::TRAPNO] = 17;
    g[reg::ERR] = 0x6;
    let e = classify(SIGBUS, 1, 0x99, &g, None, no_code).unwrap();
    assert_eq!(e.params, [0, 0x99, 0]);
}

#[test]
fn general_protection_faults_decode_the_instruction() {
    let g = regs();
    let priv_ = NtStatus::PRIVILEGED_INSTRUCTION.to_raw();
    for bytes in [
        &[0xF4][..],
        &[0xFA],
        &[0xFB],
        &[0xEC],
        &[0xE6, 0x80],
        &[0x6C],
        &[0x66, 0xEF],
        &[0xF3, 0x48, 0x6F],
        &[0x0F, 0x30],
        &[0x0F, 0x32],
        &[0x0F, 0x22, 0xD8],
        &[0x0F, 0x01, 0xD0],
        &[0x0F, 0x09],
    ] {
        let e = classify(SIGSEGV, SI_KERNEL, 0, &g, None, code(bytes)).unwrap();
        assert_eq!((e.code, e.nparams), (priv_, 0), "{bytes:02X?}");
    }
    // Anything else is an access violation at an unknown address.
    for bytes in [&[0x8B, 0x00][..], &[0x0F, 0x0B], &[0xCD, 0x2E], &[0x48, 0x0F, 0x05]] {
        let e = classify(SIGSEGV, SI_KERNEL, 0, &g, None, code(bytes)).unwrap();
        assert_eq!((e.code, e.nparams, e.params), (0xC000_0005, 2, [0, u64::MAX, 0]), "{bytes:02X?}");
    }
    // More prefixes than an instruction can hold stop the decoder.
    let e = classify(SIGSEGV, SI_KERNEL, 0, &g, None, code(&[0x66; 15])).unwrap();
    assert_eq!(e.code, 0xC000_0005);
}

#[test]
fn fast_fail_is_not_an_exception() {
    assert_eq!(classify(SIGSEGV, SI_KERNEL, 0, &regs(), None, code(&[0xCD, 0x29])), None);
}

#[test]
fn other_signals_map_by_code() {
    let g = regs();
    assert_eq!(classify(SIGILL, 2, 0, &g, None, no_code).unwrap().code, 0xC000_001D);
    for (c, want) in [
        (2, 0xC000_0095),
        (3, 0xC000_008E),
        (4, 0xC000_0091),
        (5, 0xC000_0093),
        (6, 0xC000_008F),
        (7, 0xC000_0090),
        (8, 0xC000_008C),
    ] {
        let e = classify(SIGFPE, c, 0, &g, None, no_code).unwrap();
        assert_eq!((e.code, e.address, e.nparams), (want, RIP, 0), "si_code {c}");
    }
    let e = classify(SIGTRAP, SI_KERNEL, 0, &g, None, no_code).unwrap();
    assert_eq!((e.code, e.address, e.nparams, e.params, e.clear_tf), (0x8000_0003, RIP - 1, 1, [0, 0, 0], false));
    let e = classify(SIGTRAP, TRAP_TRACE, 0, &g, None, no_code).unwrap();
    assert_eq!((e.code, e.address, e.nparams, e.clear_tf), (0x8000_0004, RIP, 0, true));
    // A hardware breakpoint (D1656): at RIP, never a BREAKPOINT at RIP - 1.
    let e = classify(SIGTRAP, TRAP_PERF, RIP, &g, None, no_code).unwrap();
    assert_eq!((e.code, e.address, e.nparams, e.clear_tf), (0x8000_0004, RIP, 0, true));
}

/// Guest memory for divisors: below 4 GiB (for 0x67) and within 2 GiB of
/// `RIP` (for RIP-relative operands).
const DATA: u64 = 0xF000_0000;

/// Instruction bytes at `RIP`, and `data` at `DATA`.
fn code_and_data(bytes: &'static [u8], data: &'static [u8]) -> impl FnMut(u64) -> u8 {
    let mut code = code(bytes);
    move |at| match at.checked_sub(DATA) {
        Some(i) if i < data.len() as u64 => data[i as usize],
        _ => code(at),
    }
}

const DIVISOR: &[u8] = &[0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88];

#[test]
fn register_divisors_have_every_operand_size() {
    let mut g = regs();
    g[reg::RAX] = 0x1111_2222_3333_4455;
    g[reg::RCX] = 0x8877_6655_4433_2211;
    g[reg::RSP] = 0x0000_0000_0020_ab00;
    g[reg::RDI] = 0x0000_0000_0000_9966;
    g[reg::R8] = 0xFFFF_FFFF_FFFF_FF01;
    g[reg::R15] = 0x0123_4567_89AB_CDEF;
    for (bytes, want) in [
        // div cl, idiv cl, div ah (no REX), div spl, div dil, div r8b.
        (&[0xF6, 0xF1][..], 0x11),
        (&[0xF6, 0xF9], 0x11),
        (&[0xF6, 0xF4], 0x44),
        (&[0x40, 0xF6, 0xF4], 0x00),
        (&[0x40, 0xF6, 0xF7], 0x66),
        (&[0x41, 0xF6, 0xF0], 0x01),
        // div cx, div ecx, idiv rcx, idiv r15, div r8d.
        (&[0x66, 0xF7, 0xF1], 0x2211),
        (&[0xF7, 0xF1], 0x4433_2211),
        (&[0x48, 0xF7, 0xF9], 0x8877_6655_4433_2211),
        (&[0x49, 0xF7, 0xFF], 0x0123_4567_89AB_CDEF),
        (&[0x41, 0xF7, 0xF0], 0xFFFF_FF01),
        // REX.R does not change the opcode extension.
        (&[0x44, 0xF7, 0xF1], 0x4433_2211),
    ] {
        assert_eq!(divisor(&g, None, code(bytes)), Some(want), "{bytes:02X?}");
    }
}

/// `div cx` after `n` 0x66 prefixes.
fn div_cx_after(n: usize) -> &'static [u8] {
    let mut v = vec![0x66; n];
    v.extend([0xF7, 0xF1]);
    v.leak()
}

#[test]
fn prefixes_change_the_operand_size_only_by_the_rules() {
    let mut g = regs();
    g[reg::RCX] = 0x8877_6655_4433_2211;
    for (bytes, want) in [
        // REX.W wins over 0x66.
        (&[0x66, 0x48, 0xF7, 0xF1][..], Some(0x8877_6655_4433_2211)),
        // A REX prefix before another prefix is ignored.
        (&[0x48, 0x66, 0xF7, 0xF1], Some(0x2211)),
        (&[0x48, 0xF2, 0xF7, 0xF1], Some(0x4433_2211)),
        // Ignored prefixes: segment overrides on a register, LOCK, REP.
        (&[0x2E, 0x3E, 0xF3, 0xF7, 0xF1], Some(0x4433_2211)),
        (&[0x64, 0xF7, 0xF1], Some(0x4433_2211)),
        // 15 bytes at most.
        (div_cx_after(14), None),
        (&[0x66; 15], None),
        // Not a division: mul ecx, neg ecx, imul ecx, test ecx, nop.
        (&[0xF7, 0xE1], None),
        (&[0xF7, 0xD9], None),
        (&[0xF7, 0xE9], None),
        (&[0xF7, 0xC1, 0, 0, 0, 0], None),
        (&[0x90], None),
    ] {
        assert_eq!(divisor(&g, None, code(bytes)), want, "{bytes:02X?}");
    }
    // 13 prefixes still fit.
    assert_eq!(divisor(&g, None, code(div_cx_after(13))), Some(0x2211));
}

#[test]
fn memory_divisors_decode_every_addressing_form() {
    let mut g = regs();
    g[reg::RAX] = DATA - 0x100 - 8 * 3;
    g[reg::RCX] = 3;
    g[reg::RSP] = DATA;
    g[reg::RBP] = DATA - 0x10;
    g[reg::RDX] = DATA - 4;
    g[reg::RSI] = 0xFFFF_FFFF_0000_0000 | DATA;
    g[reg::R12] = DATA;
    g[reg::R13] = DATA + 0x10;
    // div dword [rip + rel32]: relative to the next instruction.
    let rel = DATA.wrapping_sub(RIP + 6) as u32;
    let rip_relative: &'static [u8] = Vec::leak([&[0xF7, 0x35][..], &rel.to_le_bytes()].concat());
    for (bytes, want) in [
        // div dword [rsp], [rsp + 0] (disp8), [rbp + 0x10], [rdx + 4]
        // (disp32).
        (&[0xF7, 0x34, 0x24][..], 0x8483_8281),
        (&[0xF7, 0x74, 0x24, 0x00], 0x8483_8281),
        (&[0xF7, 0x75, 0x10], 0x8483_8281),
        (&[0xF7, 0xB2, 0x04, 0, 0, 0], 0x8483_8281),
        // [rax + rcx*8 + 0x100], [rsp + rcx - 3] (a negative disp8).
        (&[0xF7, 0xB4, 0xC8, 0x00, 0x01, 0, 0], 0x8483_8281),
        (&[0xF7, 0x74, 0x0C, 0xFD], 0x8483_8281),
        // REX.B: [r12] (needs a SIB), [r13 - 0x10] (needs a displacement).
        (&[0x41, 0xF7, 0x34, 0x24], 0x8483_8281),
        (&[0x41, 0xF7, 0x75, 0xF0], 0x8483_8281),
        // REX.X: index field 4 is r12, not "no index": [r12 + disp32 0].
        (&[0x42, 0xF7, 0x34, 0x25, 0, 0, 0, 0], 0x8483_8281),
        // 0x67: [esi] drops the upper half.
        (&[0x67, 0xF7, 0x36], 0x8483_8281),
        // Operand sizes: byte, word and qword [rsp].
        (&[0xF6, 0x34, 0x24], 0x81),
        (&[0x66, 0xF7, 0x34, 0x24], 0x8281),
        (&[0x48, 0xF7, 0x3C, 0x24], 0x8887_8685_8483_8281),
        (rip_relative, 0x8483_8281),
    ] {
        assert_eq!(divisor(&g, None, code_and_data(bytes, DIVISOR)), Some(want), "{bytes:02X?}");
    }
}

#[test]
fn segment_overrides_use_the_gs_base() {
    let mut g = regs();
    g[reg::RCX] = 0x30;
    // idiv qword gs:[rcx], and gs:[0x30] (SIB without base or index):
    // the GS base, or nothing without one.
    for bytes in [&[0x65, 0x48, 0xF7, 0x39][..], &[0x65, 0x48, 0xF7, 0x3C, 0x25, 0x30, 0, 0, 0]] {
        let d = divisor(&g, Some(DATA - 0x30), code_and_data(bytes, DIVISOR));
        assert_eq!(d, Some(0x8887_8685_8483_8281), "{bytes:02X?}");
        assert_eq!(divisor(&g, None, code(bytes)), None, "{bytes:02X?}");
    }
    // FS is the host's.
    assert_eq!(divisor(&g, Some(DATA - 0x30), code(&[0x64, 0x48, 0xF7, 0x39])), None);
    // DS is ignored.
    g[reg::RCX] = DATA;
    assert_eq!(divisor(&g, Some(0x1000), code_and_data(&[0x3E, 0xF7, 0x31], DIVISOR)), Some(0x8483_8281));
}

#[test]
fn memory_divisors_outside_the_guest_range_are_not_read() {
    let mut g = regs();
    for at in [0, GUEST_START - 1, GUEST_END - 7, GUEST_END, u64::MAX - 3] {
        g[reg::RCX] = at;
        assert_eq!(divisor(&g, None, code(&[0x48, 0xF7, 0x31])), None, "{at:#x}");
    }
    // The last qword of the range is.
    g[reg::RCX] = GUEST_END - 8;
    assert_eq!(
        divisor(&g, None, |at| if at < RIP + 3 { [0x48, 0xF7, 0x31][(at - RIP) as usize] } else { 1 }),
        Some(0x0101_0101_0101_0101)
    );
}

#[test]
fn division_faults_tell_overflow_from_a_zero_divisor() {
    let mut g = regs();
    g[reg::RCX] = 0xFFFF_FFFF;
    // idiv ecx with ecx = -1: INT_MIN / -1.
    let e = classify(SIGFPE, FPE_INTDIV, 0, &g, None, code(&[0xF7, 0xF9])).unwrap();
    assert_eq!((e.code, e.address, e.nparams), (0xC000_0095, RIP, 0));
    // Only the operand size counts: cx is zero.
    g[reg::RCX] = 0xFFFF_0000;
    let e = classify(SIGFPE, FPE_INTDIV, 0, &g, None, code(&[0x66, 0xF7, 0xF9])).unwrap();
    assert_eq!(e.code, 0xC000_0094);
    // A zero divisor in memory.
    g[reg::RSP] = DATA;
    let e = classify(SIGFPE, FPE_INTDIV, 0, &g, None, code_and_data(&[0xF7, 0x34, 0x24], &[0; 4])).unwrap();
    assert_eq!(e.code, 0xC000_0094);
    // Anything that cannot be decoded stays a division by zero.
    let e = classify(SIGFPE, FPE_INTDIV, 0, &g, None, code(&[0x90])).unwrap();
    assert_eq!(e.code, 0xC000_0094);
}

fn get16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
}

fn get32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn get64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn frame_bytes(f: &ExceptionFrame) -> [u8; 0x5C0] {
    let mut b = [0xAAu8; 0x5C0];
    f.write_to(&mut b);
    b
}

#[test]
fn the_frame_has_windows_layout() {
    let mut g = regs();
    g[reg::EFL] = 0x246 | Context::EFLAGS_TF as u64;
    let e = Exception { code: 0x8000_0004, address: RIP, params: [7, 9, 0], nparams: 2, clear_tf: true };
    let mut fx = [0u8; FXSAVE_SIZE];
    for (i, b) in fx.iter_mut().enumerate() {
        *b = i as u8;
    }
    let f = frame_bytes(&build_frame(&e, &g, Some(&fx), [1, 2, 3, 4, 6, 7]));

    // The CONTEXT at 0, at winnt.h's offsets.
    assert_eq!(get32(&f, 0x30), 0x10_001F);
    assert_eq!(get16(&f, 0x38), 0x33);
    assert_eq!(get16(&f, 0x42), 0x2B);
    assert_eq!(get32(&f, 0x44), 0x246);
    assert_eq!(get64(&f, 0x78), 0x1000 + reg::RAX as u64);
    assert_eq!(get64(&f, 0x80), 0x1000 + reg::RCX as u64);
    assert_eq!(get64(&f, 0x98), 0x20_0000);
    assert_eq!(get64(&f, 0xB0), 0x1000 + reg::RDI as u64);
    assert_eq!(get64(&f, 0xB8), 0x1000 + reg::R8 as u64);
    assert_eq!(get64(&f, 0xF0), 0x1000 + reg::R15 as u64);
    assert_eq!(get64(&f, 0xF8), RIP);
    assert_eq!(get32(&f, 0x34), get32(&fx, 0x18));
    // FltSave at 0x100: the FXSAVE image up to the XMM registers' end
    // (0x1A0); its software area stays out of the guest's view.
    assert_eq!(&f[0x100..0x100 + 0x1A0], &fx[..0x1A0]);
    assert!(f[0x100 + 0x1A0..0x300].iter().all(|&b| b == 0));
    assert_eq!([0x48, 0x50, 0x58, 0x60, 0x68, 0x70].map(|at| get64(&f, at)), [1, 2, 3, 4, 6, 7], "the debug registers");
    assert!(f[0x4D0..0x4F0].iter().all(|&b| b == 0), "room for a CONTEXT_EX");

    // The EXCEPTION_RECORD at 0x4F0.
    let r = &f[0x4F0..0x4F0 + 0x98];
    assert_eq!(get32(r, 0), 0x8000_0004);
    assert_eq!(get32(r, 4), 0);
    assert_eq!(get64(r, 8), 0);
    assert_eq!(get64(r, 0x10), RIP);
    assert_eq!(get64(r, 0x18), 2, "NumberParameters and the hole after it");
    assert_eq!((get64(r, 0x20), get64(r, 0x28), get64(r, 0x30)), (7, 9, 0));
    assert!(f[0x588..0x590].iter().all(|&b| b == 0));

    // The machine frame at 0x590, then 8 bytes of padding.
    let m = &f[0x590..0x590 + 0x28];
    assert_eq!(
        [get64(m, 0), get64(m, 8), get64(m, 16), get64(m, 24), get64(m, 32)],
        [RIP, 0x33, 0x246, 0x20_0000, 0x2B]
    );
    assert_eq!(get64(&f, 0x5B8), 0);

    // Without an FXSAVE image, the defaults.
    let f = frame_bytes(&build_frame(&e, &g, None, [0; 6]));
    assert_eq!(get32(&f, 0x34), 0x1F80);
    assert_eq!(get16(&f, 0x100), 0x27F);
    assert_eq!(get32(&f, 0x100 + 0x18), 0x1F80);
}

#[test]
fn frames_stay_aligned_inside_the_guest_range() {
    assert_eq!(frame_address(0x20_0000), Some(0x20_0000 - 0x5C0));
    assert_eq!(frame_address(0x20_0008), Some(0x20_0000 - 0x5C0));
    assert_eq!(frame_address(0x20_0000).unwrap() % 16, 0);
    assert_eq!(frame_address(0x100), None);
    assert_eq!(frame_address(GUEST_START + 0x10), None);
    assert_eq!(frame_address(GUEST_END + 0x1000), None);
    assert_eq!(frame_address(GUEST_END), Some((GUEST_END - 0x5C0) & !15));
}

#[test]
fn arming_is_per_thread_and_undone_on_drop() {
    {
        let _a = arm(0x7000, 0x1000, 0x2000);
        assert_eq!(DISPATCHER.with(Cell::get), 0x7000);
        assert_eq!(GUARD.with(Cell::get), (0x1000, 0x2000));
        std::thread::spawn(|| assert_eq!(DISPATCHER.with(Cell::get), 0)).join().unwrap();
    }
    assert_eq!(DISPATCHER.with(Cell::get), 0);
    assert_eq!(GUARD.with(Cell::get), (0, 0));
}

// ------------------------------------------------------------ raw syscalls (D953)

mod raw_syscalls {
    use super::*;
    use crate::entry::{GuestReturn, enter_guest};
    use crate::mm::{Prot, map_fixed_noreplace, protect, unmap};

    /// The entry every test dispatches to (one process-wide entry): it
    /// returns `(RCX - CODE) << 32 | (EAX + R10D)` to the address in RCX,
    /// so a test sees where the thread was resumed from, the number and
    /// the first argument. It touches no memory, the stack included.
    const ENTRY: u64 = 0x2400_0000_0000;
    const ENTRY_CODE: [u8; 25] = [
        0x48, 0x89, 0xCA, // mov rdx, rcx
        0x49, 0xBB, 0, 0, 0, 0, 0x00, 0x24, 0, 0, // mov r11, CODE (0x2400_0010_0000)
        0x4C, 0x29, 0xDA, // sub rdx, r11
        0x48, 0xC1, 0xE2, 0x20, // shl rdx, 32
        0x44, 0x01, 0xD0, // add eax, r10d
        0x48, 0x09, // or rax, rdx (the ModRM follows)
    ];
    const CODE: u64 = 0x2400_0010_0000;
    const STACK: u64 = 0x2400_0020_0000;

    fn entry_code() -> Vec<u8> {
        let mut c = ENTRY_CODE.to_vec();
        c[5..13].copy_from_slice(&CODE.to_le_bytes());
        c.extend([0xD0, 0xFF, 0xE1]); // (or rax, rdx) jmp rcx
        c
    }

    /// `mov eax, nr; mov r10d, 0x77; syscall; ret`: the `syscall` ends at
    /// offset 13. With `bad_stack`, RSP is 0x10 at the `syscall` (kept in
    /// R9 and put back after it).
    fn caller(nr: u32, bad_stack: bool) -> Vec<u8> {
        let mut c = Vec::new();
        if bad_stack {
            c.extend([0x49, 0x89, 0xE1]); // mov r9, rsp
            c.extend([0x48, 0xC7, 0xC4, 0x10, 0, 0, 0]); // mov rsp, 0x10
        }
        c.push(0xB8); // mov eax, nr
        c.extend(nr.to_le_bytes());
        c.extend([0x41, 0xBA, 0x77, 0, 0, 0]); // mov r10d, 0x77
        c.extend([0x0F, 0x05]); // syscall
        if bad_stack {
            c.extend([0x4C, 0x89, 0xCC]); // mov rsp, r9
        }
        c.push(0xC3); // ret
        c
    }

    fn map(at: u64, code: &[u8]) {
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        crate::guest_copy::GuestAccess::new().unwrap().write(at, code).unwrap();
        protect(at, 0x1000, Prot::RX).unwrap();
    }

    /// Run `caller(nr, bad_stack)` on a fresh thread, with raw syscalls
    /// dispatched to [`ENTRY`] or not. The tests take turns: the pages are
    /// fixed.
    /// The tests take turns: the pages and the dispatch entry are fixed.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn run(nr: u32, bad_stack: bool, dispatch: bool) -> GuestReturn {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        crate::mm::tests::claim();
        let _alt = install_fault_handlers().unwrap();
        map(ENTRY, &entry_code());
        let at = CODE + if bad_stack { 0x1_0000 } else { 0 };
        map(at, &caller(nr, bad_stack));
        map_fixed_noreplace(STACK, 0x1_0000, Prot::RW).unwrap();
        let r = std::thread::spawn(move || {
            let _alt = install_fault_handlers().unwrap();
            let _raw = dispatch.then(|| dispatch_raw_syscalls(ENTRY).unwrap());
            // Host code's own system calls still reach Linux.
            assert_eq!(rustix::process::getpid().as_raw_nonzero().get() as u32, std::process::id());
            enter_guest(at, STACK + 0x1_0000, [0; 3]).unwrap()
        })
        .join()
        .unwrap();
        for a in [ENTRY, at] {
            unmap(a, 0x1000).unwrap();
        }
        unmap(STACK, 0x1_0000).unwrap();
        r
    }

    #[test]
    fn a_raw_syscall_resumes_at_the_entry_as_the_cpu_leaves_a_syscall() {
        // Resumed from offset 13, the instruction after the `syscall`, with
        // the number in EAX and R10 untouched.
        assert_eq!(run(0x52, false, true), GuestReturn::Returned(13 << 32 | (0x52 + 0x77)));
        // Any number: the entry decides what it means.
        assert_eq!(run(0x1234, false, true), GuestReturn::Returned(13 << 32 | (0x1234 + 0x77)));
    }

    #[test]
    fn a_bad_stack_pointer_reaches_the_entry_untouched() {
        // The handler reads and writes no guest memory: RSP 0x10 at the
        // `syscall` neither faults in the handler nor crashes the host.
        assert_eq!(run(0x0F, true, true), GuestReturn::Returned((0x1_0000 + 23) << 32 | (0x0F + 0x77)));
    }

    #[test]
    fn without_dispatch_a_raw_syscall_goes_to_linux() {
        // getpid (39) as Linux runs it: what minwine did before D953.
        assert_eq!(run(39, false, false), GuestReturn::Returned(u64::from(std::process::id())));
    }

    #[test]
    fn dispatch_needs_fault_handlers_and_a_guest_entry() {
        std::thread::spawn(|| {
            assert!(dispatch_raw_syscalls(ENTRY).is_err(), "no alternate stack on this thread");
            let _alt = install_fault_handlers().unwrap();
            assert!(dispatch_raw_syscalls(GUEST_END).is_err(), "an entry outside the guest range");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn the_probe_leaves_dispatch_off() {
        raw_syscall_dispatch_probe().unwrap();
        // This thread never had it on: a raw getpid still reaches Linux.
        assert_eq!(rustix::process::getpid().as_raw_nonzero().get() as u32, std::process::id());
    }

    #[test]
    fn a_sigsys_is_invalid_system_service() {
        assert_eq!(status_for(SIGSYS), (0xC000_001C, "SIGSYS"));
        // The host range covers every host mapping above the guest range.
        assert_eq!(HOST_SYSCALLS_START, GUEST_END);
        assert_eq!(HOST_SYSCALLS_START + HOST_SYSCALLS_LEN, 1 << 57);
    }

    // ------------------------------------------------------------ the trap flag (D982)

    /// The single-step tests' code: the caller at `STEP_CALLER`, the
    /// exception dispatcher at `STEP_DISPATCHER`, and a data page whose
    /// first word keeps the caller's RSP.
    const STEP_CALLER: u64 = CODE + 0x2_0000;
    const STEP_DISPATCHER: u64 = CODE + 0x3_0000;
    const STEP_DATA: u64 = CODE + 0x4_0000;

    /// The exception dispatcher (RSP is the frame, D76): it ends the guest
    /// call from the caller's saved RSP, returning `(ExceptionAddress -
    /// STEP_CALLER) << 32 | the CONTEXT's EAX`, or 0xBAD in the low half for
    /// an exception other than `STATUS_SINGLE_STEP`.
    const STEP_DISPATCHER_CODE: [u8; 0x42] = [
        0x48, 0x8B, 0x84, 0x24, 0x00, 0x05, 0x00, 0x00, // mov rax, [rsp + 0x500] (ExceptionAddress)
        0x49, 0xB8, 0x00, 0x00, 0x12, 0x00, 0x00, 0x24, 0x00, 0x00, // mov r8, STEP_CALLER
        0x4C, 0x29, 0xC0, // sub rax, r8
        0x48, 0xC1, 0xE0, 0x20, // shl rax, 32
        0x8B, 0x4C, 0x24, 0x78, // mov ecx, [rsp + 0x78] (Rax)
        0x48, 0x09, 0xC8, // or rax, rcx
        0x8B, 0x8C, 0x24, 0xF0, 0x04, 0x00, 0x00, // mov ecx, [rsp + 0x4F0] (ExceptionCode)
        0x81, 0xF9, 0x04, 0x00, 0x00, 0x80, // cmp ecx, 0x80000004
        0x74, 0x05, // je 1f
        0xB8, 0xAD, 0x0B, 0x00, 0x00, // mov eax, 0xBAD
        0x49, 0xB8, 0x00, 0x00, 0x14, 0x00, 0x00, 0x24, 0x00, 0x00, // 1: mov r8, STEP_DATA
        0x49, 0x8B, 0x20, // mov rsp, [r8]
        0xC3, // ret
    ];

    /// Keep the caller's RSP in `STEP_DATA`, then set TF with `popfq` right
    /// before the instruction at the end of `body`: that instruction is the
    /// first one stepped.
    fn stepping(body: &[u8], last: &[u8]) -> Vec<u8> {
        let mut c = vec![0x49, 0xB8, 0x00, 0x00, 0x14, 0x00, 0x00, 0x24, 0x00, 0x00]; // mov r8, STEP_DATA
        c.extend([0x49, 0x89, 0x20]); // mov [r8], rsp
        c.extend(body);
        c.extend([0x9C, 0x48, 0x81, 0x0C, 0x24, 0x00, 0x01, 0x00, 0x00, 0x9D]); // pushfq; or qword [rsp], 0x100; popfq
        c.extend(last);
        c
    }

    /// Run `caller` at `STEP_CALLER` on a fresh thread with the dispatcher
    /// above armed, a gate answering `0xC0000008`, and raw syscalls
    /// dispatched to `entry` (mapped at [`ENTRY`]).
    fn run_stepped(entry: &[u8], caller: &[u8]) -> GuestReturn {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        crate::mm::tests::claim();
        let _alt = install_fault_handlers().unwrap();
        map(ENTRY, entry);
        map(STEP_CALLER, caller);
        map(STEP_DISPATCHER, &STEP_DISPATCHER_CODE);
        map_fixed_noreplace(STEP_DATA, 0x1000, Prot::RW).unwrap();
        map_fixed_noreplace(STACK, 0x1_0000, Prot::RW).unwrap();
        let r = std::thread::spawn(move || {
            let _alt = install_fault_handlers().unwrap();
            let host = crate::mm::HostStack::new(256 * 1024).unwrap();
            let _gate =
                crate::gate::install(&host, std::rc::Rc::new(|_: u64| crate::gate::GateResult::Return(0xC000_0008)));
            let _armed = arm(STEP_DISPATCHER, 0, 0);
            let _raw = dispatch_raw_syscalls(ENTRY).unwrap();
            enter_guest(STEP_CALLER, STACK + 0x1_0000, [0; 3]).unwrap()
        })
        .join()
        .unwrap();
        for a in [ENTRY, STEP_CALLER, STEP_DISPATCHER, STEP_DATA] {
            unmap(a, 0x1000).unwrap();
        }
        unmap(STACK, 0x1_0000).unwrap();
        r
    }

    #[test]
    fn a_raw_syscall_with_the_trap_flag_enters_without_it() {
        // The entry returns `(R11 & TF) << 32 | (its own RFLAGS & TF)` to
        // RCX: the flags the `syscall` was issued with keep TF, the entry
        // runs without it, so no step is taken in it (it would end the run
        // in the dispatcher with an entry address).
        let entry = [
            0x9C, 0x58, // pushfq; pop rax
            0x25, 0x00, 0x01, 0x00, 0x00, // and eax, 0x100
            0x4C, 0x89, 0xDA, // mov rdx, r11
            0x81, 0xE2, 0x00, 0x01, 0x00, 0x00, // and edx, 0x100
            0x48, 0xC1, 0xE2, 0x20, // shl rdx, 32
            0x48, 0x09, 0xD0, // or rax, rdx
            0xFF, 0xE1, // jmp rcx
        ];
        let caller = stepping(&[0xB8, 0x52, 0, 0, 0], &[0x0F, 0x05, 0xC3]); // mov eax, 0x52 .. syscall; ret
        assert_eq!(run_stepped(&entry, &caller), GuestReturn::Returned(0x100 << 32));
    }

    #[test]
    fn a_gate_call_with_the_trap_flag_steps_as_one_instruction() {
        // `call rax` into the gate with TF set: the step lands after the
        // call, at the `nop`, with the gate's status in RAX, and never in
        // host code (which would end the process).
        let mut body = vec![0x48, 0xB8]; // mov rax, gate_entry
        body.extend(crate::gate::gate_entry_address().to_le_bytes());
        body.extend([0xB9, 0x34, 0x12, 0, 0]); // mov ecx, 0x1234
        let caller = stepping(&body, &[0xFF, 0xD0, 0x90, 0xC3]); // call rax; nop; ret
        let nop = caller.len() as u64 - 2;
        assert_eq!(run_stepped(&entry_code(), &caller), GuestReturn::Returned(nop << 32 | 0xC000_0008));
    }

    #[test]
    fn a_step_into_host_code_outside_the_gate_is_dropped() {
        // `ret` to the host's entry frame with TF set: the step would trap
        // in host code; the flag is cleared there and the call returns.
        let caller = stepping(&[0xB8, 0x77, 0, 0, 0], &[0xC3]); // mov eax, 0x77 .. ret
        assert_eq!(run_stepped(&entry_code(), &caller), GuestReturn::Returned(0x77));
    }
}

#[test]
fn the_x86_frame_has_windows_layout() {
    // D1131: the pointers, then EXCEPTION_RECORD (x86) and CONTEXT (x86) at
    // winnt.h's offsets.
    let mut g = regs();
    g[reg::EFL] = 0x246 | Context::EFLAGS_TF as u64;
    g[reg::RSP] = 0x0012_FF00;
    let e = Exception { code: 0xC000_0005, address: 0x0040_1000, params: [1, 0x10, 0], nparams: 2, clear_tf: true };
    let mut fx = [0u8; FXSAVE_SIZE];
    for (i, b) in fx.iter_mut().enumerate() {
        *b = i as u8;
    }
    let at = frame_address32(0x0012_FF00).expect("a frame below 4 GiB");
    assert_eq!(at % 16, 0);
    assert!(at + FRAME32_SIZE as u64 <= 0x0012_FF00);
    assert_eq!(frame_address32(0x1_0000_1000), None, "above 4 GiB");
    let mut f = [0u8; FRAME32_SIZE];
    build_frame32(&e, &g, Some(&fx), [1, 2, 3, 4, 6, 7], at as u32, &mut f);
    assert_eq!(get32(&f, 0), at as u32 + 8);
    assert_eq!(get32(&f, 4), at as u32 + 8 + 0x50);
    let r = &f[8..8 + 0x50];
    assert_eq!(
        [get32(r, 0), get32(r, 4), get32(r, 8), get32(r, 12), get32(r, 16)],
        [0xC000_0005, 0, 0, 0x0040_1000, 2]
    );
    assert_eq!([get32(r, 20), get32(r, 24)], [1, 0x10]);
    let c = &f[8 + 0x50..];
    assert_eq!(c.len(), 0x2CC);
    assert_eq!(get32(c, 0), 0x1_003F);
    assert_eq!([4, 8, 12, 16, 20, 24].map(|at| get32(c, at)), [1, 2, 3, 4, 6, 7], "the debug registers");
    assert_eq!(get32(c, 0x9C), 0x1000 + reg::RDI as u32);
    assert_eq!(get32(c, 0xB0), 0x1000 + reg::RAX as u32);
    assert_eq!(get32(c, 0xB4), 0x1000 + reg::RBP as u32);
    assert_eq!(
        [get32(c, 0xB8), get32(c, 0xBC), get32(c, 0xC0), get32(c, 0xC4), get32(c, 0xC8)],
        [0x0040_1000, 0x23, 0x246, 0x0012_FF00, 0x2B]
    );
    assert_eq!(get32(c, 0x90), 0x53);
    // FloatSave: control and status words, then ST0 from the image.
    assert_eq!(get32(c, 0x1C) & 0xFFFF, u32::from(u16::from_le_bytes([0, 1])));
    assert_eq!(&c[0x1C + 28..0x1C + 38], &fx[32..42]);
    // The tags are the registers' own (D1190): 5 is the abridged tag byte.
    assert_eq!(get32(c, 0x1C + 8), 0xFFCF | 0x20, "ST registers 0 and 2 are in use");
    // ExtendedRegisters: the FXSAVE image, XMM0 to XMM7.
    assert_eq!(&c[0xCC..0xCC + 288], &fx[..288]);
    assert!(c[0xCC + 288..].iter().all(|&b| b == 0), "no XMM8 to XMM15 in 32-bit code");
}
