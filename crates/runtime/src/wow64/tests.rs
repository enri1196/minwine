use nt_types::Handle;
use nt_types::layout::{GUEST_END, GUEST_START};

use super::*;
use crate::process::build;
use crate::testing::MockHost;

fn spec() -> ProcessSpec {
    ProcessSpec {
        image_path: r"C:\app\hello32.exe".into(),
        current_directory_path: r"C:\work\".into(),
        args: vec!["one".into()],
        env: vec![("EXTRA".into(), "1".into())],
        process_id: 100,
        thread_id: 104,
        number_of_processors: 4,
        std_handles: [Handle::STD_INPUT, Handle::STD_OUTPUT, Handle::STD_ERROR],
        current_directory: Handle(0x10),
        console: false,
        console_flags: 0,
        show_window: None,
        command_line: None,
        environment_block: None,
        runtime_data: None,
    }
}

fn exe() -> ExeInfo {
    ExeInfo {
        base: 0x40_0000,
        entry: 0x40_1000,
        stack_reserve: 0x10_0000,
        subsystem: 3,
        subsystem_version: (6, 0),
        wow64: true,
    }
}

fn rd32(vm: &Vm<MockHost>, at: u64) -> u32 {
    let mut b = [0u8; 4];
    vm.read(at, &mut b).unwrap();
    u32::from_le_bytes(b)
}

#[test]
fn the_32_bit_half_is_below_the_limit_and_linked_to_the_64_bit_one() {
    let mut vm = Vm::new(MockHost::default(), GUEST_START, GUEST_END);
    vm.set_limit32(0x7FFF_0000);
    let p = build(&mut vm, &spec(), &exe()).unwrap();
    let w = build32(&mut vm, &spec(), &exe(), &p, 0x7FFD_0040).unwrap();
    for a in [u64::from(w.peb), u64::from(w.teb), p.peb, p.teb, p.stack_base] {
        assert!(a < 0x7FFF_0000, "{a:#x}");
    }
    assert_eq!(u64::from(w.teb), p.teb + 0x2000);
    assert_eq!((w.entry, u64::from(w.stack_base)), (0x40_1000, p.stack_base));
    let teb = u64::from(w.teb);
    // fs:[0] the end of the SEH chain, fs:[0x18] Self, fs:[0x20] and
    // fs:[0x24] the client id, fs:[0x30] the PEB32 (D1128).
    assert_eq!(rd32(&vm, teb), 0xFFFF_FFFF);
    assert_eq!(rd32(&vm, teb + 0x18), w.teb);
    assert_eq!((rd32(&vm, teb + 0x20), rd32(&vm, teb + 0x24)), (100, 104));
    assert_eq!(rd32(&vm, teb + 0x30), w.peb);
    assert_eq!(rd32(&vm, teb + 0xC0), 0x7FFD_0040);
    // WowTebOffset: -0x2000 in the TEB32, +0x2000 in the TEB64.
    assert_eq!(rd32(&vm, teb + 0xFDC) as i32, -0x2000);
    assert_eq!(rd32(&vm, p.teb + 0x180C), 0x2000);
    // The TEB64 keeps its own Self.
    let mut b = [0u8; 8];
    vm.read(p.teb + 0x30, &mut b).unwrap();
    assert_eq!(u64::from_le_bytes(b), p.teb);
    // PEB32: ImageBaseAddress and ProcessParameters, whose std handles are
    // 32-bit at 0x18.
    let peb = u64::from(w.peb);
    assert_eq!(rd32(&vm, peb + 0x08), 0x40_0000);
    let pp = u64::from(rd32(&vm, peb + 0x10));
    assert!(pp != 0 && pp < 0x7FFF_0000);
    assert_eq!(rd32(&vm, pp + 0x1C), Handle::STD_OUTPUT.0 as u32);
    let env = u64::from(rd32(&vm, pp + 0x48));
    assert!(env != 0 && env < 0x7FFF_0000);
}

#[test]
fn a_64_bit_process_keeps_its_one_page_teb() {
    let mut vm = Vm::new(MockHost::default(), GUEST_START, GUEST_END);
    let p = build(&mut vm, &spec(), &ExeInfo { wow64: false, ..exe() }).unwrap();
    assert_eq!(vm.query(p.teb).map(|q| q.region_size), Ok(0x2000));
}

/// D1199: a readable page gets the host's execute permission too, a page
/// without access never does, and a host that refuses it (a file on a
/// `noexec` mount) is asked again for what the page's own protection says.
#[test]
fn data_pages_run_when_the_host_allows_it() {
    use crate::with_prot;
    use std::cell::RefCell;
    use sys::mm::Prot;
    let asked = |data_runs, p, refuse: bool| {
        let seen = RefCell::new(Vec::new());
        let r = with_prot(data_runs, p, |own| {
            seen.borrow_mut().push(own);
            if refuse && own.exec { Err(std::io::Error::from_raw_os_error(13)) } else { Ok(()) }
        });
        (seen.into_inner(), r.is_ok())
    };
    assert_eq!(asked(false, Protect::ReadWrite, false), (vec![Prot::RW], true));
    assert_eq!(asked(true, Protect::ReadWrite, false), (vec![Prot::RWX], true));
    assert_eq!(asked(true, Protect::ReadOnly, true), (vec![Prot::RX, Prot::R], true));
    assert_eq!(asked(true, Protect::NoAccess, false), (vec![Prot::NONE], true));
    assert_eq!(asked(true, Protect::ExecuteRead, true), (vec![Prot::RX], false));
}
