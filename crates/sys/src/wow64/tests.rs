use std::rc::Rc;
use std::sync::OnceLock;

use super::*;
use crate::gate::{GateResult, install};
use crate::mm::{HostStack, Prot, map_fixed_noreplace, protect, unmap};

// Below 4 GiB, clear of the other tests' addresses.
const CODE: u32 = 0x6100_0000;
pub(super) const PAGE: u32 = 0x6101_0000;
const STACK: u32 = 0x6102_0000;
const TEB64: u32 = 0x6103_0000;
const TEB32: u32 = TEB64 + 0x2000;

/// Write guest memory from any thread.
pub(super) fn put(at: u32, bytes: &[u8]) {
    let write = || crate::guest_copy::GuestAccess::new().unwrap().write(u64::from(at), bytes).unwrap();
    match crate::signals::install_fault_handlers() {
        Ok(_alt) => write(),
        // The thread has them.
        Err(_) => write(),
    }
}

/// The transition page all tests of the process share: it stays. `None` on
/// a host that cannot run 32-bit code.
pub(super) fn page() -> Option<u32> {
    static ONCE: OnceLock<Option<u32>> = OnceLock::new();
    *ONCE.get_or_init(|| {
        if !host_supports_wow64() {
            eprintln!("skipped: no FSGSBASE for user code");
            return None;
        }
        if let Err(e) = LdtEntry::new(0x1_0000, 0x1000) {
            eprintln!("skipped: modify_ldt: {e}");
            return None;
        }
        crate::mm::tests::claim();
        map_fixed_noreplace(PAGE.into(), 0x1000, Prot::RW).unwrap();
        put(PAGE, &transition_page(PAGE));
        protect(PAGE.into(), 0x1000, Prot::RX).unwrap();
        activate(PAGE);
        Some(PAGE)
    })
}

fn get_u32(at: u32) -> u32 {
    let mut b = [0u8; 4];
    crate::guest_copy::GuestAccess::new().unwrap().read(u64::from(at), &mut b).unwrap();
    u32::from_le_bytes(b)
}

/// The four 32-bit routines the test runs, at 0, 0x40, 0xC0 and 0x100.
fn code() -> Vec<u8> {
    let mut c = vec![0xCC; 0x100];
    // 0x00: return the TEB32 (fs:[0x18]) plus the first argument.
    //   mov eax, fs:[0x18]; add eax, [esp+4]; ret
    c[..11].copy_from_slice(&[0x64, 0xA1, 0x18, 0, 0, 0, 0x03, 0x44, 0x24, 0x04, 0xC3]);
    // 0x40: a gate call with the first argument as the RawCall's address,
    // with EBX, ESI, EDI and EBP loaded; returns the status, or 0xBAD if one
    // of them or FS changed.
    let mut g = vec![
        0x53, 0x56, 0x57, 0x55, // push ebx, esi, edi, ebp
        0xBB, 0x11, 0x11, 0x11, 0x11, // mov ebx, 0x11111111
        0xBE, 0x22, 0x22, 0x22, 0x22, // mov esi, 0x22222222
        0xBF, 0x33, 0x33, 0x33, 0x33, // mov edi, 0x33333333
        0xBD, 0x44, 0x44, 0x44, 0x44, // mov ebp, 0x44444444
        0x8B, 0x4C, 0x24, 0x14, // mov ecx, [esp+20]
        0xA1, // mov eax, [PAGE]
    ];
    g.extend(PAGE.to_le_bytes());
    g.extend([
        0xFF, 0xD0, // call eax
        0x81, 0xFB, 0x11, 0x11, 0x11, 0x11, 0x75, 0x26, // cmp ebx; jne bad
        0x81, 0xFE, 0x22, 0x22, 0x22, 0x22, 0x75, 0x1E, // cmp esi; jne bad
        0x81, 0xFF, 0x33, 0x33, 0x33, 0x33, 0x75, 0x16, // cmp edi; jne bad
        0x81, 0xFD, 0x44, 0x44, 0x44, 0x44, 0x75, 0x0E, // cmp ebp; jne bad
        0x64, 0x8B, 0x15, 0x18, 0, 0, 0, // mov edx, fs:[0x18]
        0x81, 0xFA, // cmp edx, TEB32
    ]);
    g.extend(TEB32.to_le_bytes());
    g.extend([
        0x74, 0x05, // je done
        0xB8, 0xAD, 0x0B, 0, 0, // bad: mov eax, 0xBAD
        0x5D, 0x5F, 0x5E, 0x5B, // done: pop ebp, edi, esi, ebx
        0xC3, // ret
    ]);
    c[0x40..0x40 + g.len()].copy_from_slice(&g);
    // 0xC0: a Vulkan call (D1169): the slots' address and the command are the
    // arguments, the third says what to return (0: EAX, 1: EDX, 2: ECX, else
    // whether FS is still the TEB32).
    let mut v = vec![
        0x8B, 0x4C, 0x24, 0x04, // mov ecx, [esp+4]
        0x8B, 0x54, 0x24, 0x08, // mov edx, [esp+8]
        0xA1, // mov eax, [PAGE+4]
    ];
    v.extend((PAGE + 4).to_le_bytes());
    v.extend([
        0xFF, 0xD0, // call eax
        0x83, 0x7C, 0x24, 0x0C, 0x01, // cmp dword [esp+12], 1
        0x72, 0x0E, // jb done
        0x74, 0x0A, // je edx
        0x83, 0x7C, 0x24, 0x0C, 0x02, // cmp dword [esp+12], 2
        0x77, 0x06, // ja fs
        0x89, 0xC8, 0xC3, // mov eax, ecx; ret
        0x89, 0xD0, // edx: mov eax, edx
        0xC3, // done: ret
        0x64, 0xA1, 0x18, 0, 0, 0, 0xC3, // fs: mov eax, fs:[0x18]; ret
    ]);
    c[0xC0..0xC0 + v.len()].copy_from_slice(&v);
    // 0x100: the flags of the argument, a gate call with it as the RawCall's
    // address, and the flags then: `mov ecx, [esp+4]; pushfd; or [esp], ecx;
    // popfd; mov eax, [PAGE]; call eax; pushfd; pop eax; ret`.
    c.extend([0x8B, 0x4C, 0x24, 0x04, 0x9C, 0x09, 0x0C, 0x24, 0x9D, 0xA1]);
    c.extend(PAGE.to_le_bytes());
    c.extend([0xFF, 0xD0, 0x9C, 0x58, 0xC3]);
    c
}

#[test]
fn transition_page_jumps_to_the_host_stubs() {
    let p = transition_page(0x7FFD_0000);
    assert_eq!(p[..4], 0x7FFD_0040u32.to_le_bytes());
    assert_eq!(p[0x40], 0xEA);
    assert_eq!(p[0x41..0x45], 0x7FFD_0050u32.to_le_bytes());
    assert_eq!(p[0x45..0x47], [0x33, 0]);
    assert_eq!(p[0x50..0x52], [0x49, 0xBB]);
    assert_eq!(p[0x52..0x5A], (minwine_wow64_gate as *const () as usize as u64).to_le_bytes());
    assert_eq!(p[0x5A..0x5D], [0x41, 0xFF, 0xE3]);
    // D1169: the second word and its stub.
    assert_eq!(u64::from(VULKAN32_OFFSET) + 0x7FFD_0000, 0x7FFD_00C0);
    assert_eq!(p[4..8], 0x7FFD_00C0u32.to_le_bytes());
    assert_eq!(p[0xC1..0xC5], 0x7FFD_00D0u32.to_le_bytes());
    assert_eq!(p[0xD2..0xDA], (minwine_wow64_vulkan as *const () as usize as u64).to_le_bytes());
    assert_eq!(p[0x81..0x85], 0x7FFD_0090u32.to_le_bytes());
    assert_eq!(p[0x92..0x9A], (minwine_wow64_return as *const () as usize as u64).to_le_bytes());
}

#[test]
fn runs_32_bit_code_and_its_gate_calls() {
    if page().is_none() {
        return;
    }
    let _alt = crate::signals::install_fault_handlers().unwrap();
    for (at, len) in [(CODE, 0x1000), (STACK, 0x1_0000), (TEB64, 0x4000)] {
        map_fixed_noreplace(u64::from(at), len, Prot::RW).unwrap();
    }
    put(CODE, &code());
    put(TEB32 + 0x18, &TEB32.to_le_bytes());
    protect(u64::from(CODE), 0x1000, Prot::RX).unwrap();
    let ldt = LdtEntry::new(TEB32, 0x2000).unwrap();
    assert_eq!(ldt.selector() & 7, 7);
    let sel = ldt.selector();
    std::thread::spawn(move || {
        let _alt = crate::signals::install_fault_handlers().unwrap();
        // The thread's host FS base, where the mode switch finds it.
        let host = host_fs_base().unwrap();
        put(TEB64 + 0x1938, &host.to_le_bytes());
        SELECTOR.with(|s| s.set(sel));
        let top = STACK + 0x1_0000;

        // A plain call: the TEB32 through FS, an argument on the stack.
        assert_eq!(enter_guest32(CODE, top, &[5]), Ok(GuestReturn::Returned(u64::from(TEB32 + 5))));
        assert_eq!(host_fs_base().unwrap(), host, "the host's FS base is back");

        // A gate call: the dispatcher runs with the host's TLS, the 32-bit
        // registers survive, FS is the TEB32 again.
        let stack = HostStack::new(256 * 1024).unwrap();
        let _gate = install(&stack, Rc::new(|call| GateResult::Return(call as u32 ^ 0x5A5A)));
        assert_eq!(enter_guest32(CODE + 0x40, top, &[0x1234]), Ok(GuestReturn::Returned(0x1234 ^ 0x5A5A)));
        drop(_gate);

        // AC and NT stay out of host code, and the program keeps them
        // (D1219).
        let _gate = install(&stack, Rc::new(crate::gate::tests::sees_no_foreign_flags));
        for set in [0, 0x4000, 0x4_0000, 0x4_4000] {
            let Ok(GuestReturn::Returned(v)) = enter_guest32(CODE + 0x100, top, &[set]) else { panic!() };
            assert_eq!(v as u32 & 0x4_4000, set);
            assert_eq!(crate::gate::tests::flags() & 0x4_4000, 0);
        }
        drop(_gate);

        // The exit path leaves the 32-bit frames behind.
        let _gate = install(&stack, Rc::new(|_| GateResult::Exit(7)));
        assert_eq!(enter_guest32(CODE + 0x40, top, &[0]), Ok(GuestReturn::Exited(7)));
        assert_eq!(host_fs_base().unwrap(), host);
        drop(_gate);

        // A nested call from inside the dispatcher.
        let _gate = install(
            &stack,
            Rc::new(|_| match crate::gate::call_nested32(CODE, &[1]) {
                Ok(GuestReturn::Returned(v)) => GateResult::Return(v as u32),
                other => panic!("{other:?}"),
            }),
        );
        assert_eq!(enter_guest32(CODE + 0x40, top, &[0]), Ok(GuestReturn::Returned(u64::from(TEB32 + 1))));
        drop(_gate);

        // A Vulkan call runs the driver's function without the gate (D1169).
        crate::vulkan::x86::tests::publish();
        crate::vulkan::x86::tests::TEB.set(TEB64.into());
        let value = u64::from(crate::vulkan::x86::tests::VALUE);
        // The far end of the stack.
        let slots = STACK + 0x800;
        put(slots, &[value, 0x1234, 0x5678, 0].map(u64::to_le_bytes).concat());
        let vk = |command: &str, want: u32| {
            let command = nt_types::vulkan::command_index(command).unwrap().into();
            enter_guest32(CODE + 0xC0, top, &[slots, command, want])
        };
        let answer = |v: u32| Ok(GuestReturn::Returned(v.into()));
        assert_eq!(vk("vkCmdDispatch", 2), answer(0), "a thread without a gate stack has no host code to run on");
        let _gate = install(&stack, Rc::new(|_| panic!("a gate call")));
        assert_eq!(vk("vkCmdDispatch", 0), answer(0x5678));
        assert_eq!(vk("vkCmdDispatch", 1), answer(0x1234));
        assert_eq!(vk("vkCmdDispatch", 2), answer(nt_types::layout::VULKAN32_DONE));
        assert_eq!(vk("vkCmdDispatch", 3), answer(TEB32));
        assert_eq!(vk("vkCmdDraw", 2), answer(0), "not published");
        assert_eq!(host_fs_base().unwrap(), host);
    })
    .join()
    .unwrap();
    assert_eq!(get_u32(TEB32 + 0x18), TEB32);
    drop(ldt);
    for (at, len) in [(CODE, 0x1000), (STACK, 0x1_0000), (TEB64, 0x4000)] {
        unmap(u64::from(at), len).unwrap();
    }
}

#[test]
fn entries_outside_the_guest_range_are_refused() {
    crate::mm::tests::claim();
    assert_eq!(enter_guest32(0x100, 0x6200_0000, &[]), Err(EntryError::EntryOutsideGuest(0x100)));
    assert_eq!(enter_guest32(CODE, 0x6200_0008, &[]), Err(EntryError::BadStack(0x6200_0008)));
    assert_eq!(enter_guest32(CODE, 0x6200_0000, &[0; 17]), Err(EntryError::TooManyArguments(17)));
}
