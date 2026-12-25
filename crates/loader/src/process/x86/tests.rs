use super::*;
use nt_types::Handle;

fn rd32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn rd16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
}

fn params() -> ProcessParams {
    let mut p = ProcessParams::new(r"C:\app\hello32.exe".into(), "hello32.exe a".into(), 0, 0x40);
    p.std_handles = [Handle(4), Handle(8), Handle::CURRENT_PROCESS];
    p.current_directory_handle = Handle(0x1C);
    p
}

#[test]
fn parameters_use_the_x86_offsets_and_32_bit_pointers() {
    let p = params();
    let base = 0x0034_0000;
    let b = process_parameters(&p, base, 0x0033_0000).unwrap();
    assert_eq!(b.len(), process_parameters_len(&p).unwrap());
    assert!(b.len() > RtlUserProcessParameters::X86_SIZE);
    // Windows' x86 layout: the std handles at 0x18, 0x1C and 0x20, the
    // current directory at 0x24, the image path at 0x38, the command line
    // at 0x40, the environment at 0x48.
    assert_eq!(rd32(&b, 0x08), RtlUserProcessParameters::FLAG_NORMALIZED);
    assert_eq!((rd32(&b, 0x18), rd32(&b, 0x1C)), (4, 8));
    // A pseudo-handle keeps its sign: 0xFFFFFFFF in 32 bits.
    assert_eq!(rd32(&b, 0x20), 0xFFFF_FFFF);
    assert_eq!(rd32(&b, 0x24 + 8), 0x1C);
    assert_eq!(rd32(&b, 0x48), 0x0033_0000);
    let image = |at: usize| {
        let (len, buf) = (rd16(&b, at) as usize, rd32(&b, at + 4));
        assert!(rd16(&b, at + 2) as usize > len);
        let off = (buf - base) as usize;
        String::from_utf16(&b[off..off + len].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
            .unwrap()
    };
    assert_eq!(image(0x38), r"C:\app\hello32.exe");
    assert_eq!(image(0x40), "hello32.exe a");
    assert_eq!(image(0x24), r"C:\work\");
}

#[test]
fn the_peb32_carries_the_version_and_the_image() {
    let info = PebInfo {
        image_base: 0x40_0000,
        process_parameters: 0,
        number_of_processors: 6,
        subsystem: 3,
        subsystem_version: (6, 0),
    };
    let b = peb(&info, 0x40_0000, 0x34_0000);
    assert_eq!(b.len(), Peb::ALLOC_SIZE);
    // ImageBaseAddress 0x08, ProcessParameters 0x10, NumberOfProcessors
    // 0x64, OSMajorVersion 0xA4, OSBuildNumber 0xAC, ImageSubsystem 0xB4.
    assert_eq!((rd32(&b, 0x08), rd32(&b, 0x10)), (0x40_0000, 0x34_0000));
    assert_eq!(rd32(&b, 0x64), 6);
    assert_eq!((rd32(&b, 0xA4), rd32(&b, 0xA8)), (layout::OS_MAJOR, layout::OS_MINOR));
    assert_eq!(rd16(&b, 0xAC), layout::OS_BUILD as u16);
    assert_eq!((rd32(&b, 0xB4), rd32(&b, 0xB8), rd32(&b, 0xBC)), (3, 6, 0));
    // SessionId.
    assert_eq!(rd32(&b, 0x1D4), 1);
    // No heap, Ldr or debugger.
    assert_eq!((b[2], rd32(&b, 0x0C), rd32(&b, 0x18)), (0, 0, 0));
}

#[test]
fn the_teb32_has_the_fields_d942_observed() {
    let t = TebInfo32 {
        teb: 0x7EFD_2000,
        peb: 0x7EFD_E000,
        stack_base: 0x0030_0000,
        stack_limit: 0x0020_1000,
        deallocation_stack: 0x0020_0000,
        process_id: 0x24,
        thread_id: 0x28,
        transition: 0x7FFD_0040,
    };
    let b = teb(&t);
    assert_eq!(b.len(), Teb::ALLOC_SIZE);
    assert_eq!(rd32(&b, 0x00), EXCEPTION_CHAIN_END);
    assert_eq!((rd32(&b, 0x04), rd32(&b, 0x08)), (0x0030_0000, 0x0020_1000));
    assert_eq!(rd32(&b, 0x18), 0x7EFD_2000);
    assert_eq!((rd32(&b, 0x20), rd32(&b, 0x24)), (0x24, 0x28));
    assert_eq!(rd32(&b, 0x30), 0x7EFD_E000);
    assert_eq!(rd32(&b, 0xC0), 0x7FFD_0040);
    assert_eq!(rd32(&b, 0xE0C), 0x0020_0000);
    assert_eq!(rd32(&b, 0xFDC) as i32, -0x2000);
    assert_eq!(rd32(&b, 0xC4), Teb::DEFAULT_LOCALE);
}

fn block(vars: &[&str]) -> Vec<u8> {
    vars.iter().flat_map(|v| v.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn strings(block: &[u8]) -> Vec<String> {
    let units: Vec<u16> = block.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
    assert_eq!(units[units.len() - 2..], [0, 0]);
    units[..units.len() - 2].split(|&u| u == 0).map(String::from_utf16_lossy).collect()
}

#[test]
fn environment32_is_what_32_bit_code_sees() {
    let base = crate::process::environment(4, &[("ProgramFiles".into(), r"D:\X".into())]).unwrap();
    let base = crate::process::environment_block(&base).unwrap();
    let v = strings(&super::environment32(&base));
    let get = |k: &str| v.iter().find_map(|s| s.strip_prefix(k)?.strip_prefix('='));
    assert_eq!(get("PROCESSOR_ARCHITECTURE"), Some("x86"));
    assert_eq!(get("PROCESSOR_ARCHITEW6432"), Some("AMD64"));
    assert_eq!(get("ProgramFiles"), Some(r"C:\Program Files (x86)"));
    assert_eq!(get("ProgramW6432"), Some(r"C:\Program Files"));
    assert_eq!(get("CommonProgramFiles"), Some(r"C:\Program Files (x86)\Common Files"));
    assert_eq!(get("CommonProgramW6432"), Some(r"C:\Program Files\Common Files"));
    let mut sorted = v.clone();
    sorted.sort_by_key(|s| s.split('=').next().unwrap().to_ascii_uppercase());
    assert_eq!(v, sorted);
}

#[test]
fn a_child_of_the_other_width_sees_its_own_processor_and_folders() {
    let native = block(&[
        "=C:=C:\\work",
        r"CommonProgramFiles=C:\Program Files\Common Files",
        "GALLIUM_DRIVER=zink",
        "no equals sign",
        "PROCESSOR_ARCHITECTURE=AMD64",
        r"programfiles=C:\Program Files",
    ]);
    let wow = super::environment32(&native);
    assert_eq!(
        strings(&wow),
        [
            "=C:=C:\\work",
            r"CommonProgramFiles=C:\Program Files (x86)\Common Files",
            "GALLIUM_DRIVER=llvmpipe",
            "GALLIUM_DRIVERW6432=zink",
            "no equals sign",
            "PROCESSOR_ARCHITECTURE=x86",
            "PROCESSOR_ARCHITEW6432=AMD64",
            r"ProgramFiles=C:\Program Files (x86)",
        ]
    );
    // A 32-bit child of 32-bit code sees the same; a 64-bit one what the
    // first process had.
    assert_eq!(super::environment32(&wow), wow);
    let mut back = strings(&native);
    back[5] = r"ProgramFiles=C:\Program Files".into();
    assert_eq!(strings(&super::environment64(wow.clone())), back);
    // A 64-bit creator's block stays as it is, whatever it says.
    let own = block(&["PROCESSOR_ARCHITECTURE=mine", "ProgramFiles=D:"]);
    assert_eq!(super::environment64(own.clone()), own);
    // A driver the program chose stays, and a variable it took out stays out.
    let own = block(&["GALLIUM_DRIVER=softpipe", "GALLIUM_DRIVERW6432=zink", "PROCESSOR_ARCHITEW6432=AMD64"]);
    assert_eq!(strings(&super::environment64(own)), ["GALLIUM_DRIVER=softpipe"]);
    assert_eq!(super::environment64(block(&["PROCESSOR_ARCHITEW6432=AMD64"])), [0, 0]);
}
