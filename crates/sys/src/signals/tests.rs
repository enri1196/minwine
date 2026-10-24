use super::*;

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
    assert_eq!(fault_line_text(SIGSEGV, 0xC000_00FD, 1, 2, b"stack overflow"), {
        "minwine: unhandled SIGSEGV at rip=0x1, fault address 0x2 (stack overflow); exiting with 0xC00000FD\n"
    });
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
        let e = classify(SIGSEGV, 1, 0x1234, &g, no_code).unwrap();
        assert_eq!((e.code, e.address, e.nparams, e.params), (0xC000_0005, RIP, 2, [kind, 0x1234]), "err {err:#x}");
    }
    // Not a page fault: the error code means nothing.
    g[reg::TRAPNO] = 17;
    g[reg::ERR] = 0x6;
    let e = classify(SIGBUS, 1, 0x99, &g, no_code).unwrap();
    assert_eq!(e.params, [0, 0x99]);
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
        let e = classify(SIGSEGV, SI_KERNEL, 0, &g, code(bytes)).unwrap();
        assert_eq!((e.code, e.nparams), (priv_, 0), "{bytes:02X?}");
    }
    // Anything else is an access violation at an unknown address.
    for bytes in [&[0x8B, 0x00][..], &[0x0F, 0x0B], &[0xCD, 0x2E], &[0x48, 0x0F, 0x05]] {
        let e = classify(SIGSEGV, SI_KERNEL, 0, &g, code(bytes)).unwrap();
        assert_eq!((e.code, e.nparams, e.params), (0xC000_0005, 2, [0, u64::MAX]), "{bytes:02X?}");
    }
    // More prefixes than an instruction can hold stop the decoder.
    let e = classify(SIGSEGV, SI_KERNEL, 0, &g, code(&[0x66; 15])).unwrap();
    assert_eq!(e.code, 0xC000_0005);
}

#[test]
fn fast_fail_is_not_an_exception() {
    assert_eq!(classify(SIGSEGV, SI_KERNEL, 0, &regs(), code(&[0xCD, 0x29])), None);
}

#[test]
fn other_signals_map_by_code() {
    let g = regs();
    assert_eq!(classify(SIGILL, 2, 0, &g, no_code).unwrap().code, 0xC000_001D);
    for (c, want) in [
        (1, 0xC000_0094),
        (2, 0xC000_0095),
        (3, 0xC000_008E),
        (4, 0xC000_0091),
        (5, 0xC000_0093),
        (6, 0xC000_008F),
        (7, 0xC000_0090),
        (8, 0xC000_008C),
    ] {
        let e = classify(SIGFPE, c, 0, &g, no_code).unwrap();
        assert_eq!((e.code, e.address, e.nparams), (want, RIP, 0), "si_code {c}");
    }
    let e = classify(SIGTRAP, SI_KERNEL, 0, &g, no_code).unwrap();
    assert_eq!((e.code, e.address, e.nparams, e.params, e.clear_tf), (0x8000_0003, RIP - 1, 1, [0, 0], false));
    let e = classify(SIGTRAP, TRAP_TRACE, 0, &g, no_code).unwrap();
    assert_eq!((e.code, e.address, e.nparams, e.clear_tf), (0x8000_0004, RIP, 0, true));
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

#[test]
fn the_frame_has_windows_layout() {
    let mut g = regs();
    g[reg::EFL] = 0x246 | cx::EFLAGS_TF as u64;
    let e = Exception { code: 0x8000_0004, address: RIP, params: [7, 9], nparams: 2, clear_tf: true };
    let mut fx = [0u8; xsa::SIZE];
    for (i, b) in fx.iter_mut().enumerate() {
        *b = i as u8;
    }
    let f = build_frame(&e, &g, Some(&fx));
    assert_eq!(f.len(), 0x5C0);

    let c = &f[..cx::SIZE];
    assert_eq!(get32(c, cx::CONTEXT_FLAGS), 0x10_001F);
    assert_eq!(get16(c, cx::SEG_CS), 0x33);
    assert_eq!(get16(c, cx::SEG_SS), 0x2B);
    assert_eq!(get32(c, cx::EFLAGS), 0x246);
    assert_eq!(get64(c, cx::RAX), 0x1000 + reg::RAX as u64);
    assert_eq!(get64(c, cx::RCX), 0x1000 + reg::RCX as u64);
    assert_eq!(get64(c, cx::RSP), 0x20_0000);
    assert_eq!(get64(c, cx::RDI), 0x1000 + reg::RDI as u64);
    assert_eq!(get64(c, cx::R8), 0x1000 + reg::R8 as u64);
    assert_eq!(get64(c, cx::R15), 0x1000 + reg::R15 as u64);
    assert_eq!(get64(c, cx::RIP), RIP);
    assert_eq!(get32(c, cx::MX_CSR), get32(&fx, xsa::MX_CSR));
    assert_eq!(&c[cx::FLT_SAVE..cx::FLT_SAVE + FLT_SAVE_USED], &fx[..FLT_SAVE_USED]);
    // The FXSAVE image's software area stays out of the guest's view.
    assert!(c[cx::FLT_SAVE + FLT_SAVE_USED..cx::FLT_SAVE + xsa::SIZE].iter().all(|&b| b == 0));
    assert!(c[cx::DR0..cx::RAX].iter().all(|&b| b == 0));

    let r = &f[0x4F0..0x4F0 + er::SIZE];
    assert_eq!(get32(r, er::CODE), 0x8000_0004);
    assert_eq!(get32(r, er::FLAGS), 0);
    assert_eq!(get64(r, er::RECORD), 0);
    assert_eq!(get64(r, er::ADDRESS), RIP);
    assert_eq!(get32(r, er::NUMBER_PARAMETERS), 2);
    assert_eq!((get64(r, er::INFORMATION), get64(r, er::INFORMATION + 8)), (7, 9));

    let m = &f[0x590..0x590 + mf::SIZE];
    assert_eq!(
        [get64(m, 0), get64(m, 8), get64(m, 16), get64(m, 24), get64(m, 32)],
        [RIP, 0x33, 0x246, 0x20_0000, 0x2B]
    );

    // Without an FXSAVE image, the defaults.
    let f = build_frame(&e, &g, None);
    assert_eq!(get32(&f, cx::MX_CSR), 0x1F80);
    assert_eq!(get16(&f, cx::FLT_SAVE + xsa::CONTROL_WORD), 0x27F);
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
