//! The module loader over the mock host, with fixture images served from
//! memory instead of the broker.

use std::collections::BTreeMap;

use nt_types::layout::{GUEST_END, GUEST_START};

use super::*;
use crate::testing::MockHost;
use crate::vm::MemType;

struct Env {
    vm: Vm<MockHost>,
    files: BTreeMap<String, Vec<u8>>,
    reads: Vec<String>,
}

impl ModuleEnv for Env {
    type H = MockHost;
    fn read_system32(&mut self, name: &str) -> Result<Vec<u8>, NtStatus> {
        self.reads.push(name.to_string());
        self.files.get(name).cloned().ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)
    }
    fn vm<R>(&mut self, f: impl FnOnce(&mut Vm<MockHost>) -> R) -> R {
        f(&mut self.vm)
    }
}

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn u32_at(b: &[u8], o: usize) -> usize {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize
}

/// fixdll.dll without its TLS directory (static TLS arrives in M4).
fn fixdll() -> Vec<u8> {
    let mut b = fixture("fixdll.dll");
    let tls = u32_at(&b, 0x3C) + 24 + 112 + 9 * 8;
    b[tls..tls + 8].fill(0);
    b
}

/// min.exe with IMAGE_FILE_DLL set: a DLL with no imports or exports.
fn plain_dll() -> Vec<u8> {
    let mut b = fixture("min.exe");
    let chars = u32_at(&b, 0x3C) + 4 + 18;
    b[chars + 1] |= 0x20;
    b
}

fn env() -> Env {
    let mut files = BTreeMap::new();
    files.insert("fixdll.dll".to_string(), fixdll());
    files.insert("ntdll.dll".to_string(), plain_dll());
    Env { vm: Vm::new(MockHost::default(), GUEST_START, GUEST_END), files, reads: Vec::new() }
}

#[test]
fn loads_a_dll_once_and_answers_ldr_queries() {
    let (mut e, mut m) = (env(), Modules::new());
    let base = m.load_dll(&mut e, "FixDll", "").unwrap();
    assert_eq!(m.load_dll(&mut e, "fixdll.dll", "").unwrap(), base, "already loaded");
    assert_eq!(e.reads, ["fixdll.dll"]);
    assert_eq!(m.dll_handle("FIXDLL.DLL"), Ok(base));
    assert_eq!(m.dll_handle("kernel32.dll"), Err(NtStatus::DLL_NOT_FOUND));
    assert_eq!(e.vm.query(base).unwrap().kind, Some(MemType::Image));

    let add = m.procedure(&mut e, base, &Symbol::Name("fix_add".into())).unwrap();
    assert_eq!(m.procedure(&mut e, base, &Symbol::Ordinal(1)), Ok(add));
    assert_eq!(m.procedure(&mut e, base, &Symbol::Name("fix_fwd_self".into())), Ok(add), "forwarder to itself");
    assert_eq!(m.procedure(&mut e, base, &Symbol::Name("fix_fwd_chain".into())), Ok(add), "two hops");
    let hidden = m.procedure(&mut e, base, &Symbol::Ordinal(3)).unwrap();
    assert_eq!(m.procedure(&mut e, base, &Symbol::Name("fix_fwd_ord".into())), Ok(hidden));
    assert_eq!(m.procedure(&mut e, base, &Symbol::Name("fix_ADD".into())), Err(NtStatus::PROCEDURE_NOT_FOUND));
    assert_eq!(m.procedure(&mut e, base, &Symbol::Ordinal(99)), Err(NtStatus::ORDINAL_NOT_FOUND));
    assert_eq!(m.procedure(&mut e, base + 0x1000, &Symbol::Ordinal(1)), Err(NtStatus::DLL_NOT_FOUND));
    // A forwarder to a DLL that is not there tries to load it.
    assert_eq!(m.procedure(&mut e, base, &Symbol::Name("fix_fwd_k32".into())), Err(NtStatus::DLL_NOT_FOUND));
    assert!(e.reads.contains(&"kernel32.dll".to_string()));
}

#[test]
fn a_failed_load_leaves_nothing_behind() {
    let (mut e, mut m) = (env(), Modules::new());
    // fixexe imports fixdll and two API sets whose hosts are missing.
    let err = m.load_exe(&mut e, "fixexe.exe", &fixture("fixexe.exe")).unwrap_err();
    assert!(matches!(err, RunError::Load(LoadError::DllNotFound(_))), "{err}");
    assert_eq!(status_of(&err), NtStatus::DLL_NOT_FOUND);
    assert!(m.loaded().is_empty());
    assert!(e.vm.regions().next().is_none(), "every image released");
    assert_eq!(m.dll_handle("fixdll.dll"), Err(NtStatus::DLL_NOT_FOUND));
}

#[test]
fn loads_an_exe_without_imports_and_refuses_the_wrong_kinds() {
    let (mut e, mut m) = (env(), Modules::new());
    let (image, base) = m.load_exe(&mut e, "min.exe", &fixture("min.exe")).unwrap();
    assert_eq!(base, image.preferred_base);
    assert_eq!(m.dll_handle("min.exe"), Ok(base), "the exe is a module too");
    assert!(matches!(m.load_exe(&mut e, "x.exe", &plain_dll()), Err(RunError::Load(LoadError::NotAnExecutable))));
    e.files.insert("notdll.dll".into(), fixture("min.exe"));
    let err = m.load_dll(&mut e, "notdll.dll", "").unwrap_err();
    assert_eq!(status_of(&err), NtStatus::INVALID_IMAGE_FORMAT);
    e.files.insert("tls.dll".into(), fixture("fixdll.dll"));
    let err = m.load_dll(&mut e, "tls.dll", "").unwrap_err();
    assert_eq!(status_of(&err), NtStatus::NOT_SUPPORTED, "static TLS arrives in M4");
    e.files.insert("junk.dll".into(), b"MZ junk".to_vec());
    assert_eq!(status_of(&m.load_dll(&mut e, "junk.dll", "").unwrap_err()), NtStatus::INVALID_IMAGE_FORMAT);
}

#[test]
fn system32_names() {
    assert_eq!(system32_name("kernel32.dll").unwrap(), "kernel32.dll");
    assert_eq!(system32_name(r"C:\Windows\System32\Kernel32.dll").unwrap(), "Kernel32.dll");
    assert_eq!(system32_name(r"\??\c:\windows\system32\ntdll.dll").unwrap(), "ntdll.dll");
    for bad in [r"C:\app\foo.dll", r"..\foo.dll", r"C:\Windows\System32\..\x.dll", "", "a:b.dll", r"C:\work\"] {
        assert!(system32_name(bad).is_err(), "{bad}");
    }
}

#[test]
fn modules_are_bounded() {
    let (mut e, mut m) = (env(), Modules::new());
    for i in 0..MAX_MODULES {
        let name = format!("d{i}.dll");
        e.files.insert(name.clone(), plain_dll());
        m.load_dll(&mut e, &name, "").unwrap();
    }
    e.files.insert("one-more.dll".into(), plain_dll());
    let err = m.load_dll(&mut e, "one-more.dll", "").unwrap_err();
    assert_eq!(status_of(&err), NtStatus::INSUFFICIENT_RESOURCES);
}
