//! M1 exit criterion (plan §5): the fixture exe and DLL (tests/fixtures,
//! built with llvm-mingw) loaded at non-preferred bases.
//!
//! - every `.reloc` site holds its file value plus (base - preferred base);
//! - every IAT slot holds the address of its export in the module table,
//!   which mixes the real fixture DLL with mock kernel32/kernelbase modules;
//! - forwarder chains and API set names reach the expected targets;
//! - the delay-load IAT is relocated but not bound.
//!
//! Expected values come from the files themselves through goblin and a
//! separate `.reloc` walk, not from the code under test.

use std::collections::BTreeMap;

use goblin::pe::PE;
use goblin::pe::export::Reexport;
use loader::{LoadError, Module, ModuleTable, bind_imports, bind_imports_with, map_at};
use pe::{ExportTarget, Exports, Forwarder, Symbol};

const DLL_BASE: u64 = 0x7FF7_1230_0000;
const EXE_BASE: u64 = 0x5_5550_0000;
const KERNEL32_BASE: u64 = 0x3FF8_0200_0000;
const KERNELBASE_BASE: u64 = 0x3FF8_0100_0000;
// Mock export RVAs.
const KB_SLEEP: u32 = 0x1000;
const KB_EXIT: u32 = 0x1010;
const K32_PID: u32 = 0x3000;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// File offset of an RVA, from goblin's section table.
fn file_offset(pe: &PE, rva: u32) -> usize {
    let s = pe
        .sections
        .iter()
        .find(|s| rva >= s.virtual_address && rva < s.virtual_address + s.size_of_raw_data.max(s.virtual_size))
        .unwrap_or_else(|| panic!("rva {rva:#x} in no section"));
    (rva - s.virtual_address + s.pointer_to_raw_data) as usize
}

fn file_u64(bytes: &[u8], pe: &PE, rva: u32) -> u64 {
    let o = file_offset(pe, rva);
    u64::from_le_bytes(bytes[o..o + 8].try_into().unwrap())
}

/// The DIR64 sites of the file's `.reloc`, walked without `pe`. Also
/// returns how many ABSOLUTE entries were skipped.
fn file_reloc_sites(bytes: &[u8], pe: &PE) -> (Vec<u32>, usize) {
    let dir = pe.header.optional_header.unwrap().data_directories.get_base_relocation_table().copied().unwrap();
    let (mut sites, mut absolute) = (Vec::new(), 0);
    let mut o = file_offset(pe, dir.virtual_address);
    let end = o + dir.size as usize;
    while o < end {
        let page = u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
        let size = u32::from_le_bytes(bytes[o + 4..o + 8].try_into().unwrap()) as usize;
        for e in bytes[o + 8..o + size].chunks(2) {
            let e = u16::from_le_bytes([e[0], e[1]]);
            match e >> 12 {
                0 => absolute += 1,
                10 => sites.push(page + (e & 0xFFF) as u32),
                t => panic!("fixture has relocation type {t}"),
            }
        }
        o += size;
    }
    (sites, absolute)
}

/// Load an image at `base` and check every relocation site against the
/// file. Returns the image, its relocated mapping and the sites.
fn load_and_check_relocs(bytes: &[u8], base: u64) -> (pe::Image, Vec<u8>, Vec<u32>) {
    let gob = PE::parse(bytes).unwrap();
    let (image, mapped) = map_at(bytes, base).unwrap();
    assert_ne!(base, image.preferred_base, "the test must move the image");
    let delta = base.wrapping_sub(image.preferred_base);
    let (sites, _) = file_reloc_sites(bytes, &gob);
    assert!(!sites.is_empty());
    assert_eq!(pe::reloc_sites(&mapped, &image).unwrap(), sites);
    for &rva in &sites {
        let got = u64::from_le_bytes(mapped[rva as usize..rva as usize + 8].try_into().unwrap());
        assert_eq!(got, file_u64(bytes, &gob, rva).wrapping_add(delta), "reloc site {rva:#x}");
    }
    // Nothing else moved: the relocated mapping differs from the plain one
    // only inside relocation sites.
    let plain = pe::map(bytes, &image);
    for (i, (a, b)) in plain.iter().zip(&mapped).enumerate() {
        if a != b {
            assert!(sites.iter().any(|&s| (s as usize..s as usize + 8).contains(&i)), "byte {i:#x} changed");
        }
    }
    (image, mapped, sites)
}

fn mock_modules(t: &mut ModuleTable) {
    let mut kb = Exports::new("kernelbase.dll", 1);
    kb.push(Some("Sleep"), ExportTarget::Rva(KB_SLEEP));
    kb.push(Some("ExitProcess"), ExportTarget::Rva(KB_EXIT));
    t.insert(Module::mock("kernelbase.dll", KERNELBASE_BASE, kb)).unwrap();
    // kernel32 forwards ExitProcess through the API set: with kernel32 as
    // the importer, the schema's exception sends it to kernelbase.
    let mut k32 = Exports::new("kernel32.dll", 1);
    let fwd =
        Forwarder { dll: "api-ms-win-core-processthreads-l1-1-0".into(), symbol: Symbol::Name("ExitProcess".into()) };
    k32.push(Some("ExitProcess"), ExportTarget::Forward(fwd));
    k32.push(Some("GetCurrentProcessId"), ExportTarget::Rva(K32_PID));
    t.insert(Module::mock("kernel32.dll", KERNEL32_BASE, k32)).unwrap();
}

/// fixdll's own export RVAs, by name and ordinal, read by goblin.
fn dll_export_rvas(bytes: &[u8]) -> (BTreeMap<String, u32>, BTreeMap<u16, u32>) {
    let gob = PE::parse(bytes).unwrap();
    let names = gob
        .exports
        .iter()
        .filter(|e| e.reexport.is_none())
        .filter_map(|e| Some((e.name?.to_string(), e.rva as u32)))
        .collect();
    let ed = gob.export_data.unwrap();
    let base = ed.export_directory_table.ordinal_base as u16;
    let ords = ed
        .export_address_table
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            goblin::pe::export::ExportAddressTableEntry::ExportRVA(r) => Some((base + i as u16, *r)),
            _ => None,
        })
        .collect();
    (names, ords)
}

struct Loaded {
    table: ModuleTable,
    exe_image: pe::Image,
    exe: Vec<u8>,
    exe_sites: Vec<u32>,
}

fn load_all() -> Loaded {
    let (dll_image, dll, _) = load_and_check_relocs(&fixture("fixdll.dll"), DLL_BASE);
    let (exe_image, exe, exe_sites) = load_and_check_relocs(&fixture("fixexe.exe"), EXE_BASE);
    let mut table = ModuleTable::new();
    table.insert(Module::from_image("FixDll.dll", DLL_BASE, &dll, &dll_image).unwrap()).unwrap();
    mock_modules(&mut table);
    Loaded { table, exe_image, exe, exe_sites }
}

#[test]
fn relocations_at_non_preferred_bases() {
    let dll = fixture("fixdll.dll");
    let exe = fixture("fixexe.exe");
    load_and_check_relocs(&dll, DLL_BASE);
    load_and_check_relocs(&exe, EXE_BASE);
    // Below the preferred base too (negative delta), and the fixture really
    // has ABSOLUTE padding.
    load_and_check_relocs(&dll, 0x1_0000);
    load_and_check_relocs(&exe, 0x2_0000);
    assert!(file_reloc_sites(&exe, &PE::parse(&exe).unwrap()).1 > 0);
}

#[test]
fn dll_exports_match_the_file() {
    let bytes = fixture("fixdll.dll");
    let (image, mapped) = map_at(&bytes, DLL_BASE).unwrap();
    let ours = pe::exports(&mapped, &image).unwrap().unwrap();
    let gob = PE::parse(&bytes).unwrap();
    assert_eq!(ours.dll_name, "fixdll.dll");
    let mut named = 0;
    for e in &gob.exports {
        let Some(name) = e.name else { continue };
        named += 1;
        let expected = match &e.reexport {
            None => ExportTarget::Rva(e.rva as u32),
            Some(Reexport::DLLName { export, lib }) => {
                ExportTarget::Forward(Forwarder { dll: lib.to_string(), symbol: Symbol::Name(export.to_string()) })
            }
            Some(Reexport::DLLOrdinal { ordinal, lib }) => {
                ExportTarget::Forward(Forwarder { dll: lib.to_string(), symbol: Symbol::Ordinal(*ordinal as u16) })
            }
        };
        assert_eq!(ours.by_name(name), Some(&expected), "{name}");
    }
    assert_eq!(ours.names.len(), named);
    // The ordinal-only export and the pinned ordinals.
    let (by_name, by_ord) = dll_export_rvas(&bytes);
    assert!(!ours.names.values().any(|&i| i == 3 - ours.ordinal_base), "#3 has no name");
    assert_eq!(ours.by_ordinal(3), Some(&ExportTarget::Rva(by_ord[&3])));
    assert_eq!(ours.by_ordinal(1), Some(&ExportTarget::Rva(by_name["fix_add"])));
    assert_eq!(ours.by_ordinal(4), Some(&ExportTarget::Rva(by_name["fix_data"])));
}

#[test]
fn every_iat_slot_holds_its_export_address() {
    let mut l = load_all();
    let (by_name, by_ord) = dll_export_rvas(&fixture("fixdll.dll"));
    let dll = |rva: u32| DLL_BASE + rva as u64;
    let kb_exit = KERNELBASE_BASE + KB_EXIT as u64;
    let ps = "api-ms-win-core-processthreads-l1-1-0.dll";
    // (dll as imported, symbol) -> (provider, address).
    let expected: BTreeMap<(&str, String), (&str, u64)> = [
        (("fixdll.dll", "fix_add"), ("fixdll.dll", dll(by_name["fix_add"]))),
        (("fixdll.dll", "fix_data"), ("fixdll.dll", dll(by_name["fix_data"]))),
        (("fixdll.dll", "#2"), ("fixdll.dll", dll(by_name["fix_mul"]))),
        (("fixdll.dll", "#3"), ("fixdll.dll", dll(by_ord[&3]))),
        // Forwarders: to itself by name, by #ordinal, and a two-hop chain.
        (("fixdll.dll", "fix_fwd_self"), ("fixdll.dll", dll(by_name["fix_add"]))),
        (("fixdll.dll", "fix_fwd_ord"), ("fixdll.dll", dll(by_ord[&3]))),
        (("fixdll.dll", "fix_fwd_chain"), ("fixdll.dll", dll(by_name["fix_add"]))),
        // fixdll -> kernel32.ExitProcess -> API set (importer kernel32) -> kernelbase.
        (("fixdll.dll", "fix_fwd_k32"), ("kernelbase.dll", kb_exit)),
        // fixdll -> API set (importer fixdll: default host) -> kernel32.
        (("fixdll.dll", "fix_fwd_apiset"), ("kernel32.dll", KERNEL32_BASE + K32_PID as u64)),
        // The exe's own API set imports.
        ((ps, "ExitProcess"), ("kernelbase.dll", kb_exit)),
        ((ps, "GetCurrentProcessId"), ("kernel32.dll", KERNEL32_BASE + K32_PID as u64)),
        (("api-ms-win-core-synch-l1-2-0.dll", "Sleep"), ("kernelbase.dll", KERNELBASE_BASE + KB_SLEEP as u64)),
    ]
    .into_iter()
    .map(|((d, s), v)| ((d, s.to_string()), v))
    .collect();

    let bindings = bind_imports(&mut l.exe, &l.exe_image, "fixexe.exe", &l.table).unwrap();
    assert_eq!(bindings.len(), expected.len());
    for b in &bindings {
        let (provider, address) = expected[&(b.dll.as_str(), b.symbol.to_string())];
        assert_eq!((b.provider.as_str(), b.address), (provider, address), "{}!{}", b.dll, b.symbol);
    }

    // Every IAT slot goblin finds now holds the expected address.
    let exe_file = fixture("fixexe.exe");
    let gob = PE::parse(&exe_file).unwrap();
    assert_eq!(gob.imports.len(), expected.len());
    for imp in &gob.imports {
        let sym = match imp.name.strip_prefix("ORDINAL ") {
            Some(o) => format!("#{o}"),
            None => imp.name.to_string(),
        };
        let slot = imp.offset;
        let got = u64::from_le_bytes(l.exe[slot..slot + 8].try_into().unwrap());
        assert_eq!(got, expected[&(imp.dll, sym.clone())].1, "IAT slot {slot:#x} ({}!{sym})", imp.dll);
    }
}

#[test]
fn delay_load_iat_is_left_alone() {
    let mut l = load_all();
    let exe_file = fixture("fixexe.exe");
    let gob = PE::parse(&exe_file).unwrap();
    let dd = gob.header.optional_header.unwrap().data_directories.get_delay_import_descriptor().copied().unwrap();
    // IMAGE_DELAYLOAD_DESCRIPTOR: ModuleHandleRVA at 8, ImportAddressTableRVA at 12.
    let d = file_offset(&gob, dd.virtual_address);
    let field = |o: usize| u32::from_le_bytes(exe_file[d + o..d + o + 4].try_into().unwrap());
    let (handle_rva, iat_rva) = (field(8), field(12));
    let before = l.exe.clone();
    bind_imports(&mut l.exe, &l.exe_image, "fixexe.exe", &l.table).unwrap();
    let at = |m: &[u8], rva: u32| u64::from_le_bytes(m[rva as usize..rva as usize + 8].try_into().unwrap());
    // The delay IAT slot keeps its relocated initial value (the image's own
    // thunk), and the module handle stays 0.
    assert!(l.exe_sites.contains(&iat_rva), "the delay IAT slot is a relocation site");
    assert_eq!(at(&l.exe, iat_rva), at(&before, iat_rva));
    assert_eq!(at(&l.exe, iat_rva), file_u64(&exe_file, &gob, iat_rva).wrapping_add(EXE_BASE - 0x1_4000_0000));
    assert_eq!(at(&l.exe, handle_rva), 0);
    // Binding changed nothing outside the static IAT slots.
    let slots: Vec<usize> = gob.imports.iter().map(|i| i.offset).collect();
    for (i, (a, b)) in before.iter().zip(&l.exe).enumerate() {
        if a != b {
            assert!(slots.iter().any(|&s| (s..s + 8).contains(&i)), "byte {i:#x} changed by binding");
        }
    }
}

#[test]
fn binding_is_all_or_nothing() {
    let l = load_all();
    // Without kernelbase, fix_fwd_k32 and the API set imports cannot resolve.
    let mut table = ModuleTable::new();
    table.insert(l.table.get("fixdll.dll").unwrap().clone()).unwrap();
    table.insert(l.table.get("kernel32.dll").unwrap().clone()).unwrap();
    let mut exe = l.exe.clone();
    let err = bind_imports(&mut exe, &l.exe_image, "fixexe.exe", &table).unwrap_err();
    assert_eq!(err, LoadError::DllNotFound("kernelbase.dll".into()));
    assert_eq!(exe, l.exe, "nothing written on failure");
}

#[test]
fn a_missing_export_binds_to_the_fallback() {
    // kernel32 without GetCurrentProcessId: the fallback (M4's fail-closed
    // thunk) gets that import, everything else binds as usual.
    let l = load_all();
    let mut table = ModuleTable::new();
    table.insert(l.table.get("fixdll.dll").unwrap().clone()).unwrap();
    table.insert(l.table.get("kernelbase.dll").unwrap().clone()).unwrap();
    let mut k32 = Exports::new("kernel32.dll", 1);
    let fwd =
        Forwarder { dll: "api-ms-win-core-processthreads-l1-1-0".into(), symbol: Symbol::Name("ExitProcess".into()) };
    k32.push(Some("ExitProcess"), ExportTarget::Forward(fwd));
    table.insert(Module::mock("kernel32.dll", KERNEL32_BASE, k32)).unwrap();
    let mut exe = l.exe.clone();
    assert!(matches!(
        bind_imports(&mut exe.clone(), &l.exe_image, "fixexe.exe", &table),
        Err(LoadError::ExportNotFound { .. })
    ));
    let mut asked = Vec::new();
    let b = bind_imports_with(&mut exe, &l.exe_image, "fixexe.exe", &table, |e| match e {
        LoadError::ExportNotFound { dll, symbol } => {
            asked.push(format!("{dll}!{symbol}"));
            Ok(0xDEAD_0000)
        }
        e => Err(e),
    })
    .unwrap();
    // The fixture imports it twice (by name and through a forwarder).
    assert!(!asked.is_empty() && asked.iter().all(|a| a == "kernel32.dll!GetCurrentProcessId"), "{asked:?}");
    // The bindings keep the imported names; the forwarders' targets are
    // what was missing.
    let thunks: Vec<_> = b.iter().filter(|b| b.address == 0xDEAD_0000).collect();
    assert_eq!(thunks.len(), asked.len());
    assert!(thunks.iter().all(|b| b.provider.is_empty()));
    assert!(b.iter().filter(|b| b.address != 0xDEAD_0000).all(|b| !b.provider.is_empty()));
}

#[test]
fn tls_directory_of_the_fixture() {
    let bytes = fixture("fixdll.dll");
    let gob = PE::parse(&bytes).unwrap();
    let file_tls = gob.tls_data.unwrap();
    let dir = file_tls.image_tls_directory;
    let preferred = gob.image_base;
    let (image, mapped) = map_at(&bytes, DLL_BASE).unwrap();
    // The directory was relocated, so it is read through the load base.
    let t = pe::tls(&mapped, &image, DLL_BASE).unwrap().unwrap();
    assert_eq!(t.template_rva as u64, dir.start_address_of_raw_data - preferred);
    assert_eq!(t.template_size as u64, dir.end_address_of_raw_data - dir.start_address_of_raw_data);
    assert_eq!(t.index_rva as u64, dir.address_of_index - preferred);
    assert_eq!(t.zero_fill, 16);
    let callbacks: Vec<u64> = file_tls.callbacks.iter().map(|va| va - preferred).collect();
    assert_eq!(t.callbacks_rva.map(u64::from), Some(dir.address_of_callbacks - preferred));
    // The array, read as the loader reads it when it calls them (D968).
    let array = t.callbacks_rva.unwrap() as usize;
    let entries: Vec<u64> = (0..)
        .map(|i| u64::from_le_bytes(mapped[array + 8 * i..array + 8 * i + 8].try_into().unwrap()))
        .take_while(|&va| va != 0)
        .map(|va| va - DLL_BASE)
        .collect();
    assert_eq!(entries, callbacks);
    assert_eq!(entries.len(), 2);
    // The template holds fix_tls_value's initial value.
    let tpl = &mapped[t.template_rva as usize..(t.template_rva + t.template_size) as usize];
    assert!(tpl.windows(4).any(|w| w == 0x1234u32.to_le_bytes()), "{tpl:02x?}");
    // Read before relocation through the preferred base: the same result.
    let plain = pe::map(&bytes, &image);
    assert_eq!(pe::tls(&plain, &image, preferred).unwrap().unwrap(), t);
}
