use std::string::String;
use std::vec::Vec;

use crate::{Arch, Bad, Key, Manifest, Name, part};

fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().collect()
}

fn shown(n: &Name, parts: u32) -> String {
    let mut out = Vec::new();
    n.write(parts, &mut |u| {
        out.push(u);
        Ok::<(), ()>(())
    })
    .unwrap();
    String::from_utf16(&out).unwrap()
}

fn folder(n: &Name) -> Option<String> {
    let mut out = Vec::new();
    let has = n
        .folder(&mut |u| {
            out.push(u);
            Ok::<(), ()>(())
        })
        .unwrap();
    has.then(|| String::from_utf16(&out).unwrap())
}

const FULL: &str =
    "System.Xml, Version=2.0.0.0, Culture=neutral, PublicKeyToken=b77a5c561934e089, processorArchitecture=MSIL";

#[test]
fn a_display_name_is_read_and_written() {
    let t = wide(FULL);
    let n = Name::parse(&t).unwrap();
    assert_eq!(n.simple, wide("System.Xml"));
    assert_eq!(n.version, [Some(2), Some(0), Some(0), Some(0)]);
    assert_eq!(n.culture, Some(&[][..]));
    assert_eq!(n.key, Some(Key::Token([0xB7, 0x7A, 0x5C, 0x56, 0x19, 0x34, 0xE0, 0x89])));
    assert_eq!(n.arch, Some(Arch::Msil));
    assert_eq!(shown(&n, part::ALL), FULL);
    assert_eq!(shown(&n, part::VERSION), "System.Xml, Version=2.0.0.0");
    assert_eq!(shown(&n, part::PUBLIC_KEY_TOKEN), "System.Xml, PublicKeyToken=b77a5c561934e089");
    let t = wide("a ,version = 10.65535,CULTURE=de-DE, publickeytoken=NULL, Retargetable=Yes");
    let n = Name::parse(&t).unwrap();
    assert_eq!(shown(&n, part::ALL), "a, Version=10.65535, Culture=de-DE, PublicKeyToken=null");
}

#[test]
fn a_text_that_is_no_name_is_refused() {
    for t in [
        "",
        " , Version=1.0",
        "a, Version",
        "a, Version=1.0.0.0.0",
        "a, Version=1..0",
        "a, Version=65536",
        "a, PublicKeyToken=b77a",
        "a, PublicKeyToken=g77a5c561934e089",
        "a, processorArchitecture=arm",
        r"a\, b",
        "\"a\"",
    ] {
        assert_eq!(Name::parse(&wide(t)), None, "{t}");
    }
}

#[test]
fn what_a_name_does_not_say_asks_for_nothing() {
    let full = wide(FULL);
    let full = Name::parse(&full).unwrap();
    for t in ["system.xml", "System.Xml, Version=2.0", "System.Xml, Culture=neutral, PublicKeyToken=B77A5C561934E089"] {
        assert!(Name::parse(&wide(t)).unwrap().asks_for(&full), "{t}");
    }
    for t in [
        "System",
        "System.Xml, Version=2.1",
        "System.Xml, Culture=de",
        "System.Xml, PublicKeyToken=null",
        "System.Xml, processorArchitecture=x86",
    ] {
        assert!(!Name::parse(&wide(t)).unwrap().asks_for(&full), "{t}");
    }
}

#[test]
fn a_folder_says_version_culture_and_token() {
    let t = wide(FULL);
    let n = Name::parse(&t).unwrap();
    assert_eq!(folder(&n).unwrap(), "2.0.0.0__b77a5c561934e089");
    let f = wide("2.0.0.0__b77a5c561934e089");
    assert_eq!(Name::of_folder(n.simple, &f, Some(Arch::Msil)), Some(n));
    let f = wide("1.0.2902.0_de_31bf3856ad364e35");
    let german = Name::of_folder(n.simple, &f, None).unwrap();
    assert_eq!(german.culture, Some(&wide("de")[..]));
    assert_eq!(folder(&german).unwrap(), "1.0.2902.0_de_31bf3856ad364e35");
    for f in [
        "2.0.0.0",
        "2.0__b77a5c561934e089",
        "2.0.0.0__null",
        "2.0.0.0__b77a5c561934e089_",
        "v4.0_2.0.0.0__b77a5c561934e089",
    ] {
        assert_eq!(Name::of_folder(n.simple, &wide(f), None), None, "{f}");
    }
    for t in
        ["a", "a, Version=1.0.0.0, Culture=neutral", "a, Version=1.0, Culture=neutral, PublicKeyToken=b77a5c561934e089"]
    {
        assert_eq!(folder(&Name::parse(&wide(t)).unwrap()), None, "{t}");
    }
}

/// ECMA's "standard public key", whose token every .NET reference to mscorlib
/// names.
#[test]
fn the_token_of_the_standard_public_key() {
    let mut key = [0u8; 16];
    key[8] = 4;
    assert_eq!(Key::of(&key), Key::Token([0xB7, 0x7A, 0x5C, 0x56, 0x19, 0x34, 0xE0, 0x89]));
    assert_eq!(Key::of(&[]), Key::None);
}

/// A file of one section with an `Assembly` row after one row of `Module` and
/// `MethodDef`. `pe64`, the CLR flags and the runtime are the caller's.
fn image(pe64: bool, flags: u32, runtime: &str, with_assembly: bool) -> Vec<u8> {
    let mut tables: Vec<u8> = [0, 0, 0, 0, 2, 0, 0, 1].into();
    let present: u64 = 1 | 1 << 6 | u64::from(with_assembly) << 0x20;
    tables.extend(present.to_le_bytes());
    tables.extend([0; 8]);
    for _ in 0..present.count_ones() {
        tables.extend(1u32.to_le_bytes());
    }
    tables.extend([0; 10]); // Module
    tables.extend([0; 14]); // MethodDef
    if with_assembly {
        tables.extend(0x8004u32.to_le_bytes());
        for n in [1u16, 0, 2902, 7] {
            tables.extend(n.to_le_bytes());
        }
        tables.extend(1u32.to_le_bytes());
        for index in [1u16, 1, 6] {
            tables.extend(index.to_le_bytes());
        }
    }
    let strings = b"\0Name\0de\0\0\0\0";
    let mut blobs: Vec<u8> = [0, 16].into();
    blobs.extend([0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let mut version: Vec<u8> = runtime.bytes().collect();
    version.resize(12, 0);
    let mut meta: Vec<u8> = b"BSJB\x01\0\x01\0\0\0\0\0\x0C\0\0\0".to_vec();
    meta.extend(&version);
    meta.extend([0, 0, 3, 0]);
    let mut at = meta.len() + (8 + 4) + (8 + 12) + (8 + 8);
    let mut data: Vec<u8> = Vec::new();
    for (name, stream) in [(&b"#~\0\0"[..], &tables[..]), (b"#Strings\0\0\0\0", strings), (b"#Blob\0\0\0", &blobs)] {
        meta.extend((at as u32).to_le_bytes());
        meta.extend((stream.len() as u32).to_le_bytes());
        meta.extend(name);
        data.extend(stream);
        at += stream.len();
    }
    meta.extend(data);

    const RVA: u32 = 0x2000;
    const RAW: usize = 0x200;
    let opt = if pe64 { 240 } else { 224 };
    let mut f = std::vec![0u8; RAW];
    f[..2].copy_from_slice(b"MZ");
    f[0x3C] = 0x40;
    f[0x40..0x44].copy_from_slice(b"PE\0\0");
    f[0x46] = 1;
    f[0x54] = opt as u8;
    let o = 0x58;
    f[o..o + 2].copy_from_slice(&if pe64 { 0x20Bu16 } else { 0x10B }.to_le_bytes());
    let dirs = o + opt - 128;
    f[dirs - 4] = 16;
    f[dirs + 14 * 8..][..8].copy_from_slice(&[0, 0x20, 0, 0, 72, 0, 0, 0]);
    let s = o + opt;
    for (i, v) in [0x1000, RVA, 72 + meta.len() as u32, RAW as u32].into_iter().enumerate() {
        f[s + 8 + 4 * i..][..4].copy_from_slice(&v.to_le_bytes());
    }
    let mut header = [0u8; 72];
    header[8..12].copy_from_slice(&(RVA + 72).to_le_bytes());
    header[12..16].copy_from_slice(&(meta.len() as u32).to_le_bytes());
    header[16..20].copy_from_slice(&flags.to_le_bytes());
    f.extend(header);
    f.extend(meta);
    f
}

#[test]
fn a_manifest_says_the_name() {
    let f = image(false, 9, "v2.0.50727", true);
    let m = Manifest::read(&f).unwrap();
    assert_eq!((m.name, m.culture, m.runtime), ("Name", "de", "v2.0.50727"));
    assert_eq!(m.version, [1, 0, 2902, 7]);
    assert_eq!(m.key, Key::Token([0xB7, 0x7A, 0x5C, 0x56, 0x19, 0x34, 0xE0, 0x89]));
    assert_eq!(m.arch, Some(Arch::Msil));
    let arch = |pe64, flags, runtime| Manifest::read(&image(pe64, flags, runtime, true)).unwrap().arch;
    assert_eq!(arch(false, 0, "v2.0.50727"), Some(Arch::X86));
    assert_eq!(arch(false, 3, "v4.0.30319"), Some(Arch::X86));
    assert_eq!(arch(true, 1, "v2.0.50727"), Some(Arch::Amd64));
    assert_eq!(arch(false, 0, "v1.1.4322"), None);
}

#[test]
fn a_file_without_a_manifest_is_no_assembly() {
    assert_eq!(Manifest::read(b""), Err(Bad::NoAssembly));
    assert_eq!(Manifest::read(b"MZ"), Err(Bad::NoAssembly));
    assert_eq!(Manifest::read(&image(false, 1, "v2.0.50727", false)), Err(Bad::NoAssembly));
    let good = image(false, 1, "v2.0.50727", true);
    let mut native = good.clone();
    native[0x58 + 224 - 128 + 14 * 8..][..8].fill(0);
    assert_eq!(Manifest::read(&native), Err(Bad::NoAssembly));
    for cut in 0..good.len() {
        assert!(Manifest::read(&good[..cut]).is_err(), "{cut}");
    }
    // Any damaged byte is an answer and no panic.
    for at in 0..good.len() {
        for value in [0, 0x7F, 0xFF] {
            let mut f = good.clone();
            f[at] = value;
            let _ = Manifest::read(&f);
        }
    }
}

/// Real assemblies: `MINWINE_ASSEMBLIES` names files, parted by `:`.
#[test]
fn the_files_named_are_assemblies() {
    let Ok(files) = std::env::var("MINWINE_ASSEMBLIES") else { return };
    for path in files.split(':') {
        let f = std::fs::read(path).unwrap();
        std::println!("{path}: {:?}", Manifest::read(&f).unwrap());
    }
}
