use nt_types::layout::{GUEST_END, GUEST_START, kuser_shared_data as kusd, peb, process_parameters as pp, teb};

use nt_types::Handle;

use super::*;
use crate::testing::MockHost;
use crate::vm::State;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn spec() -> ProcessSpec {
    ProcessSpec {
        image_path: r"C:\app\min.exe".into(),
        current_directory_path: r"C:\work\".into(),
        args: vec!["one".into(), "two words".into()],
        env: vec![("EXTRA".into(), "1".into())],
        process_id: 100,
        thread_id: 104,
        number_of_processors: 4,
        std_handles: [Handle::STD_INPUT, Handle::STD_OUTPUT, Handle::STD_ERROR],
        current_directory: Handle(0x10),
        console: false,
        console_flags: 0,
        command_line: None,
        environment_block: None,
        runtime_data: None,
    }
}

const GATE_ENTRY: u64 = 0x5555_1234_5678;

/// What `runtime::run` does for an exe with no imports: check it, map the
/// fixed pages, map it, build the process around it.
fn build_exe(vm: &mut Vm<MockHost>, exe: &[u8]) -> Result<Process, RunError> {
    let image = pe::parse(exe).map_err(LoadError::Pe)?;
    lp::check_image(&image, "min.exe", false)?;
    map_fixed_pages(vm, GATE_ENTRY)?;
    let base = map_image(vm, &image, pe::map(exe, &image))?;
    build(vm, &spec(), &ExeInfo::new(&image, base))
}

fn new_vm() -> Vm<MockHost> {
    Vm::new(MockHost::default(), GUEST_START, GUEST_END)
}

/// Offset of the PE optional header in `bytes`.
fn opt_header(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes[0x3C..0x40].try_into().unwrap()) as usize + 24
}

fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

fn wide(b: &[u8]) -> String {
    String::from_utf16(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
}

/// The text of the `UNICODE_STRING` at `addr`.
fn unicode(h: &MockHost, addr: u64) -> String {
    let len = u16::from_le_bytes(h.peek(addr, 2).try_into().unwrap()) as usize;
    wide(&h.peek(h.peek_u64(addr + 8), len))
}

#[test]
fn builds_a_freestanding_exe() {
    let mut vm = new_vm();
    let p = build_exe(&mut vm, &fixture("min.exe")).unwrap();
    let h = vm.host();

    // KUSER_SHARED_DATA and the gate page: read-only, at their addresses.
    assert_eq!(h.prot(KUSER_SHARED_DATA), Some(Some(Protect::ReadOnly)));
    assert_eq!(h.peek(KUSER_SHARED_DATA + kusd::NT_MAJOR_VERSION as u64, 4), 10u32.to_le_bytes());
    assert_eq!(h.peek(KUSER_SHARED_DATA + kusd::NT_BUILD_NUMBER as u64, 4), 26100u32.to_le_bytes());
    assert_eq!(h.prot(GATE_PAGE), Some(Some(Protect::ReadOnly)));
    assert_eq!(h.peek_u64(GATE_PAGE), GATE_ENTRY, "the gate entry (D32)");

    // The image at its preferred base, per-section protections.
    assert_eq!(p.image_base, 0x1_4000_0000);
    assert_eq!(p.entry, 0x1_4000_1000);
    assert_eq!(h.prot(p.image_base), Some(Some(Protect::ReadOnly)), "headers");
    assert_eq!(h.prot(p.image_base + 0x1000), Some(Some(Protect::ExecuteRead)), ".text");
    assert_eq!(h.prot(p.image_base + 0x2000), Some(Some(Protect::ReadOnly)), ".rdata");
    assert_eq!(h.prot(p.image_base + 0x3000), Some(Some(Protect::WriteCopy)), ".data");
    assert_eq!(h.peek(p.image_base, 2), b"MZ");
    assert_eq!(vm.query(p.image_base).unwrap().kind, Some(MemType::Image));

    // The stack: SizeOfStackReserve (1 MiB), a reserved guard page at the
    // bottom, everything above it committed.
    assert_eq!(p.stack_base - p.deallocation_stack, 0x10_0000);
    assert_eq!(p.stack_limit, p.deallocation_stack + PAGE_SIZE);
    assert_eq!(p.stack_base % 16, 0);
    assert_eq!(vm.query(p.deallocation_stack).unwrap().state, State::Reserved);
    assert_eq!(h.prot(p.deallocation_stack), Some(None), "guard page is PROT_NONE");
    let q = vm.query(p.stack_limit).unwrap();
    assert_eq!((q.state, q.region_size), (State::Committed(Protect::ReadWrite), p.stack_base - p.stack_limit));

    // The TEB, consistent with the stack and the PEB.
    let t = |off: usize| h.peek_u64(p.teb + off as u64);
    assert_eq!(t(teb::SELF), p.teb);
    assert_eq!(t(teb::PEB), p.peb);
    assert_eq!(t(teb::STACK_BASE), p.stack_base);
    assert_eq!(t(teb::STACK_LIMIT), p.stack_limit);
    assert_eq!(t(teb::DEALLOCATION_STACK), p.deallocation_stack);
    assert_eq!(t(teb::THREAD_LOCAL_STORAGE_POINTER), 0);
    assert_eq!((t(teb::CLIENT_ID_PROCESS), t(teb::CLIENT_ID_THREAD)), (100, 104));
    assert_eq!(vm.query(p.teb).unwrap().state, State::Committed(Protect::ReadWrite));

    // The PEB and the process parameters.
    assert_eq!(h.peek_u64(p.peb + peb::IMAGE_BASE_ADDRESS as u64), p.image_base);
    let params = h.peek_u64(p.peb + peb::PROCESS_PARAMETERS as u64);
    assert_eq!(unicode(h, params + pp::IMAGE_PATH_NAME as u64), r"C:\app\min.exe");
    assert_eq!(unicode(h, params + pp::COMMAND_LINE as u64), r#"C:\app\min.exe one "two words""#);
    assert_eq!(unicode(h, params + pp::CURRENT_DIRECTORY_DOS_PATH as u64), r"C:\work\");
    assert_eq!(h.peek_u64(params + pp::STANDARD_OUTPUT as u64), 8);
    assert_eq!(h.peek_u64(params + pp::CURRENT_DIRECTORY_HANDLE as u64), 0x10);
    let env = h.peek_u64(params + pp::ENVIRONMENT as u64);
    let env_size = h.peek_u64(params + pp::ENVIRONMENT_SIZE as u64) as usize;
    let env = wide(&h.peek(env, env_size));
    assert!(env.starts_with("ALLUSERSPROFILE=C:\\ProgramData\0"), "sorted by name: {env:?}");
    assert!(env.contains("\0COMPUTERNAME=MINWINE\0EXTRA=1\0HOMEDRIVE=C:\0"), "{env:?}");
    assert!(env.contains("\0NUMBER_OF_PROCESSORS=4\0"), "{env:?}");
    assert_eq!(h.peek(p.peb + peb::NUMBER_OF_PROCESSORS as u64, 4), 4u32.to_le_bytes(), "same count as the env");
    assert!(env.ends_with("\0\0"));

    assert!(h.protects.iter().all(|(_, _, p)| !(p.writable() && p.executable())), "never W+X");
}

#[test]
fn a_child_gets_its_runtime_data() {
    // D674 item 7: the creator's lpReserved2 bytes reach RuntimeData; without
    // them it is empty.
    let exe = fixture("min.exe");
    let image = pe::parse(&exe).unwrap();
    let data: Vec<u8> = (0..580u32).map(|i| (i * 7) as u8).collect();
    for runtime_data in [None, Some(data.clone())] {
        let mut vm = new_vm();
        map_fixed_pages(&mut vm, GATE_ENTRY).unwrap();
        let base = map_image(&mut vm, &image, pe::map(&exe, &image)).unwrap();
        let mut s = spec();
        s.runtime_data = runtime_data.clone();
        let p = build(&mut vm, &s, &ExeInfo::new(&image, base)).unwrap();
        let h = vm.host();
        let params = h.peek_u64(p.peb + peb::PROCESS_PARAMETERS as u64);
        let f = params + pp::RUNTIME_DATA as u64;
        let len = u16::from_le_bytes(h.peek(f, 2).try_into().unwrap()) as usize;
        let buffer = h.peek_u64(f + 8);
        match &runtime_data {
            Some(d) => {
                assert_eq!(len, d.len());
                assert_eq!(&h.peek(buffer, len), d);
            }
            None => assert_eq!((len, buffer), (0, 0)),
        }
    }
}

#[test]
fn relocates_when_the_preferred_base_is_taken() {
    let mut vm = new_vm();
    vm.host_mut_for_tests().occupied.push(0x1_4000_0000..0x1_4001_0000);
    let p = build_exe(&mut vm, &fixture("min.exe")).unwrap();
    assert_ne!(p.image_base, 0x1_4000_0000);
    assert_eq!(p.entry, p.image_base + 0x1000);

    // An image with relocations: the mapped bytes equal pe::relocate's.
    let bytes = fixture("fixexe.exe");
    let image = pe::parse(&bytes).unwrap();
    assert!(image.dirs.base_reloc.is_some());
    let mut vm = new_vm();
    let pref = image.preferred_base;
    vm.host_mut_for_tests().occupied.push(pref..pref + 0x1_0000);
    let base = map_image(&mut vm, &image, pe::map(&bytes, &image)).unwrap();
    assert_ne!(base, pref);
    let (_, expected) = loader::map_at(&bytes, base).unwrap();
    assert_eq!(vm.host().peek(base, expected.len()), expected);
}

#[test]
fn relocs_stripped_image_cannot_move() {
    let mut exe = fixture("min.exe");
    let coff_chars = opt_header(&exe) - 2;
    exe[coff_chars] |= 0x01; // IMAGE_FILE_RELOCS_STRIPPED
    let mut vm = new_vm();
    vm.host_mut_for_tests().occupied.push(0x1_4000_0000..0x1_4001_0000);
    let e = build_exe(&mut vm, &exe).unwrap_err();
    assert!(matches!(e, RunError::Load(LoadError::Pe(PeError::RelocsStripped))), "{e}");
}

#[test]
fn accepts_an_exe_with_a_tls_directory() {
    // Static TLS is laid out by the module loader from M4 (D29 is
    // superseded; crate::modules tests it).
    let mut exe = fixture("min.exe");
    let tls_dir = opt_header(&exe) + 112 + 9 * 8;
    put32(&mut exe, tls_dir, 0x2000);
    put32(&mut exe, tls_dir + 4, 40);
    let mut vm = new_vm();
    assert!(build_exe(&mut vm, &exe).is_ok());
}

#[test]
fn refuses_huge_stacks() {
    let mut vm = new_vm();
    let mut exe = fixture("min.exe");
    let reserve = opt_header(&exe) + 72;
    exe[reserve..reserve + 8].copy_from_slice(&(MAX_STACK_RESERVE + 1).to_le_bytes());
    assert!(matches!(build_exe(&mut vm, &exe), Err(RunError::StackTooLarge(_))));
}

#[test]
fn client_ids_are_windows_style() {
    assert!(valid_client_id(8) && valid_client_id(12), "the broker's first ids (D37)");
    for bad in [0, 4, 6, 9, 1 << 32] {
        assert!(!valid_client_id(bad), "{bad}");
    }
}

#[test]
fn stack_reserve_rounding_and_bound() {
    assert_eq!(stack_reserve(0).unwrap(), 0x1_0000);
    assert_eq!(stack_reserve(0x1000).unwrap(), 0x1_0000);
    assert_eq!(stack_reserve(0x10_0001).unwrap(), 0x11_0000);
    assert_eq!(stack_reserve(MAX_STACK_RESERVE).unwrap(), MAX_STACK_RESERVE);
    assert!(stack_reserve(MAX_STACK_RESERVE + 1).is_err());
    assert!(stack_reserve(u64::MAX).is_err());
}

#[test]
fn section_characteristics_map_to_image_protections() {
    let p =
        |read, write, execute| Protect::from_win32(pe::section_protection(pe::Prot { read, write, execute })).unwrap();
    assert_eq!(p(true, true, true), Protect::ExecuteWriteCopy, "W+X sections map as Windows reports them");
    assert_eq!(p(false, true, true), Protect::ExecuteWriteCopy);
    assert_eq!(p(true, true, false), Protect::WriteCopy);
    assert_eq!(p(true, false, true), Protect::ExecuteRead);
    assert_eq!(p(false, false, true), Protect::Execute);
    assert_eq!(p(true, false, false), Protect::ReadOnly);
    assert_eq!(p(false, false, false), Protect::NoAccess);
    let host = crate::host_prot(Protect::ExecuteWriteCopy);
    assert!(host.read && host.write && host.exec, "host-mapped read-write-execute");
}

#[test]
fn page_protections_cover_gaps_and_sections() {
    let image = pe::parse(&fixture("min.exe")).unwrap();
    assert_eq!(
        image_page_protections(&image),
        vec![Protect::ReadOnly, Protect::ExecuteRead, Protect::ReadOnly, Protect::WriteCopy]
    );
}
