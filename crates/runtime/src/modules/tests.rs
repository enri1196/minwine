//! The module loader over the mock host, with fixture images served from
//! memory instead of the broker.

use std::collections::BTreeMap;

use nt_types::abi::UnicodeString;
use nt_types::layout::{GUEST_END, GUEST_START};

use super::*;
use crate::image::tests::{fixture, loader_file, page_aligned, u32_at};
use crate::testing::MockHost;
use crate::vm::{MemType, State};

type ReadFile = fn(&str) -> Result<Vec<u8>, NtStatus>;

struct Env {
    vm: Vm<MockHost>,
    /// By NT path.
    files: BTreeMap<String, Vec<u8>>,
    reads: Vec<String>,
    logs: Vec<String>,
    misses: Vec<String>,
    /// Give every file as an open file of the `--system32` overlay (D1064).
    overlay: bool,
    /// What a DLL's manifest and its assemblies are read from.
    manifests: Option<ReadFile>,
}

impl ModuleEnv for Env {
    type H = MockHost;
    fn open_image(&mut self, nt_path: &str) -> Result<ImageFile, NtStatus> {
        self.reads.push(nt_path.to_string());
        let bytes = self.files.get(nt_path).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
        Ok(if self.overlay { loader_file(bytes, true) } else { ImageFile::Bytes(bytes.clone()) })
    }
    fn vm<R>(&mut self, f: impl FnOnce(&mut Vm<MockHost>) -> R) -> R {
        f(&mut self.vm)
    }
    fn files(&self) -> Option<&dyn crate::actctx::Files> {
        self.manifests.as_ref().map(|f| f as &dyn crate::actctx::Files)
    }
    fn log(&mut self, msg: &str) {
        self.logs.push(msg.to_string());
    }
    fn lookup_miss(&mut self, what: &str) {
        self.misses.push(what.to_string());
    }
}

impl Env {
    fn sys(&mut self, name: &str, bytes: Vec<u8>) {
        self.files.insert(format!("{SYSTEM32}{name}"), bytes);
    }
    fn app(&mut self, name: &str, bytes: Vec<u8>) {
        self.files.insert(format!("{APP}{name}"), bytes);
    }
    fn u64(&self, at: u64) -> u64 {
        self.vm.host().peek_u64(at)
    }
    fn u32(&self, at: u64) -> u32 {
        u32::from_le_bytes(self.vm.host().peek(at, 4).try_into().unwrap())
    }
    /// The `T` at `at`.
    fn read<T: Plain>(&self, at: u64) -> T {
        T::read_from(&self.vm.host().peek(at, T::SIZE)).unwrap()
    }
    /// The text of `s`, as a Rust string.
    fn unicode(&self, s: UnicodeString) -> String {
        let b = self.vm.host().peek(s.buffer.addr(), s.length as usize);
        String::from_utf16(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
    }
    /// Walk a PEB_LDR_DATA list (its head at offset `head`, its links at
    /// `links` of each entry): the base names, in order.
    fn walk(&self, ldr: u64, head: usize, links: usize) -> Vec<String> {
        let head = ldr + head as u64;
        let mut out = Vec::new();
        let mut p = self.read::<ListEntry>(head).flink;
        while p != head && out.len() < 300 {
            let entry: Le = self.read(p - links as u64);
            out.push(self.unicode(entry.base_dll_name));
            let next = self.read::<ListEntry>(p).flink;
            assert_eq!(self.read::<ListEntry>(next).blink, p, "Blink of the next entry");
            p = next;
        }
        out
    }
}

/// min.exe with IMAGE_FILE_DLL set: a DLL with no imports or exports.
fn plain_dll() -> Vec<u8> {
    let mut b = fixture("min.exe");
    let chars = u32_at(&b, 0x3C) + 4 + 18;
    b[chars + 1] |= 0x20;
    b
}

/// fixexe.exe with its imports from `fixdll.dll` renamed to `user32.dll`
/// (same length), a known DLL we do not ship.
fn exe_importing_user32() -> Vec<u8> {
    let mut b = fixture("fixexe.exe");
    let mut n = 0;
    while let Some(i) = b.windows(10).position(|w| w.eq_ignore_ascii_case(b"fixdll.dll")) {
        b[i..i + 10].copy_from_slice(b"user32.dll");
        n += 1;
    }
    assert!(n > 0);
    b
}

fn modules() -> Modules {
    let mut m = Modules::new();
    m.set_application_path(r"C:\app\main.exe").unwrap();
    m
}

fn env() -> Env {
    let mut e = Env {
        vm: Vm::new(MockHost::default(), GUEST_START, GUEST_END),
        files: BTreeMap::new(),
        reads: Vec::new(),
        logs: Vec::new(),
        misses: Vec::new(),
        overlay: false,
        manifests: None,
    };
    e.sys("fixdll.dll", fixture("fixdll.dll"));
    e.sys("ntdll.dll", plain_dll());
    e
}

/// The PE32+ `image` with one more section, which the data directory `index`
/// names whole: `data` makes its bytes from its RVA.
fn with_directory(mut image: Vec<u8>, index: usize, data: impl Fn(u32) -> Vec<u8>) -> Vec<u8> {
    let nt = u32_at(&image, 0x3C);
    let opt = nt + 24;
    let count = image[nt + 6] as usize;
    let header = opt + u16::from_le_bytes([image[nt + 20], image[nt + 21]]) as usize + 40 * count;
    let rva = (u32_at(&image, opt + 56) as u32).next_multiple_of(0x1000);
    let mut bytes = data(rva);
    let len = bytes.len() as u32;
    bytes.resize(bytes.len().next_multiple_of(0x200), 0);
    image.resize(image.len().next_multiple_of(0x200), 0);
    let (raw, size) = (image.len() as u32, bytes.len() as u32);
    image.extend(bytes);
    let mut put = |at: usize, v: u32| image[at..at + 4].copy_from_slice(&v.to_le_bytes());
    // The name stays zero: VirtualSize, VirtualAddress, SizeOfRawData,
    // PointerToRawData, and initialized data that is read.
    for (i, v) in [len, rva, size, raw].into_iter().enumerate() {
        put(header + 8 + 4 * i, v);
    }
    put(header + 36, 0x4000_0040);
    put(opt + 56, rva + 0x1000);
    put(opt + 112 + 8 * index, rva);
    put(opt + 116 + 8 * index, len);
    image[nt + 6] = count as u8 + 1;
    image
}

fn dwords(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// `image` with `manifest` as its RT_MANIFEST resource ID 2.
fn with_manifest(image: Vec<u8>, manifest: &str) -> Vec<u8> {
    with_directory(image, 2, |rva| {
        const ONE_ID: u32 = 1 << 16;
        let below = 0x8000_0000;
        let level = |id: u32, at: u32| [0, 0, 0, ONE_ID, id, at];
        let mut b = dwords(&[level(24, below | 24), level(2, below | 48), level(1033, 72)].concat());
        b.extend(dwords(&[rva + 88, manifest.len() as u32, 0, 0]));
        b.extend(manifest.as_bytes());
        b
    })
}

/// A committed read-write page to stand in for the TEB.
fn teb(e: &mut Env) -> u64 {
    let t = e.vm.reserve(None, 0x2000, MemType::Private, Protect::ReadWrite).unwrap();
    e.vm.commit(t, 0x2000, Protect::ReadWrite).unwrap();
    t
}

#[test]
fn loads_a_dll_once_and_answers_ldr_queries() {
    let (mut e, mut m) = (env(), modules());
    let base = m.load_dll(&mut e, "FixDll", "").unwrap();
    assert_eq!(m.load_dll(&mut e, "fixdll.dll", "").unwrap(), base, "already loaded");
    assert_eq!(e.reads, [format!("{APP}fixdll.dll"), format!("{SYSTEM32}fixdll.dll")], "C:\\app first");
    assert_eq!(m.get("fixdll").unwrap().path, r"C:\Windows\System32\fixdll.dll");
    assert_eq!(m.dll_handle("FIXDLL.DLL"), Ok(base));
    assert_eq!(m.dll_handle(r"C:\somewhere\fixdll.dll"), Ok(base), "by file name");
    assert_eq!(m.dll_handle("kernel32.dll"), Err(NtStatus::DLL_NOT_FOUND));
    assert_eq!(e.vm.query(base).unwrap().kind, Some(MemType::Image));

    let p = |m: &mut Modules, e: &mut Env, s: Symbol| m.procedure(e, base, &s).map(|(a, _)| a);
    let add = p(&mut m, &mut e, Symbol::Name("fix_add".into())).unwrap();
    assert_eq!(p(&mut m, &mut e, Symbol::Ordinal(1)), Ok(add));
    assert_eq!(p(&mut m, &mut e, Symbol::Name("fix_fwd_self".into())), Ok(add), "forwarder to itself");
    assert_eq!(p(&mut m, &mut e, Symbol::Name("fix_fwd_chain".into())), Ok(add), "two hops");
    let hidden = p(&mut m, &mut e, Symbol::Ordinal(3)).unwrap();
    assert_eq!(p(&mut m, &mut e, Symbol::Name("fix_fwd_ord".into())), Ok(hidden));
    assert_eq!(p(&mut m, &mut e, Symbol::Name("fix_ADD".into())), Err(NtStatus::ENTRYPOINT_NOT_FOUND));
    assert_eq!(p(&mut m, &mut e, Symbol::Ordinal(99)), Err(NtStatus::ORDINAL_NOT_FOUND));
    assert_eq!(m.procedure(&mut e, base + 0x1000, &Symbol::Ordinal(1)).map(|r| r.0), Err(NtStatus::DLL_NOT_FOUND));
    // A forwarder to a DLL that is not there tries to load it, and never
    // synthesizes it.
    assert_eq!(p(&mut m, &mut e, Symbol::Name("fix_fwd_k32".into())), Err(NtStatus::DLL_NOT_FOUND));
    assert!(e.reads.contains(&format!("{SYSTEM32}kernel32.dll")));
}

const NEEDS_LIB: &str = "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency>\
    <dependentAssembly><assemblyIdentity type=\"win32\" name=\"Vendor.Lib\" version=\"1.2.0.0\"/></dependentAssembly>\
    </dependency></assembly>";

/// D1625: the imports of a DLL with a manifest of its own come from the
/// assemblies that it names, and its entry point runs in that context.
#[test]
fn a_dlls_own_manifest_says_where_its_imports_are() {
    let outer = || {
        let mut b = fixture("fixexe.exe");
        let chars = u32_at(&b, 0x3C) + 4 + 18;
        b[chars + 1] |= 0x20;
        with_manifest(b, NEEDS_LIB)
    };
    let set = |e: &mut Env| {
        e.sys("kernel32.dll", plain_dll());
        e.sys("kernelbase.dll", plain_dll());
        e.app("outer.dll", outer());
        e.app(r"Vendor.Lib\fixdll.dll", fixture("fixdll.dll"));
    };
    let (mut e, mut m) = (env(), modules());
    set(&mut e);
    e.manifests = Some(|p| match p {
        r"\??\C:\app\Vendor.Lib\Vendor.Lib.manifest" => Ok(b"<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" \
            manifestVersion=\"1.0\"><assemblyIdentity type=\"win32\" name=\"Vendor.Lib\" version=\"1.2.0.0\"/>\
            <file name=\"fixdll.dll\"/></assembly>"
            .to_vec()),
        _ => Err(NtStatus::OBJECT_NAME_NOT_FOUND),
    });
    let base = m.load_dll(&mut e, "outer.dll", "").unwrap();
    assert_eq!(m.get("fixdll.dll").unwrap().path, r"C:\app\Vendor.Lib\fixdll.dll", "{:?}", e.logs);
    assert!(m.entry_context(base).is_some());
    // What it imports has its context, for want of one of its own; another
    // DLL does not.
    assert_eq!(m.entry_context(m.get("fixdll.dll").unwrap().base), m.entry_context(base));
    e.app("other.dll", plain_dll());
    let other = m.load_dll(&mut e, "other.dll", "").unwrap();
    assert_eq!(m.entry_context(other), None);

    // Without the assembly the DLL is loaded as one that has no manifest,
    // and the log says so.
    let (mut e, mut m) = (env(), modules());
    set(&mut e);
    e.manifests = Some(|_| Err(NtStatus::OBJECT_NAME_NOT_FOUND));
    let base = m.load_dll(&mut e, "outer.dll", "").unwrap();
    assert_eq!(m.get("fixdll.dll").unwrap().path, r"C:\Windows\System32\fixdll.dll");
    assert_eq!(m.entry_context(base), None);
    assert!(e.logs.iter().any(|l| l.contains("side-by-side configuration does not hold")), "{:?}", e.logs);
}

/// D1621: a managed program starts in mscoree.dll, and does not without it.
#[test]
fn a_managed_program_starts_in_mscoree() {
    // An IL-only COR20 header of version 2.5.
    let exe = with_directory(fixture("min.exe"), 14, |_| {
        let mut header = [0; 18];
        (header[0], header[1], header[4]) = (72, 2 | 5 << 16, 1);
        dwords(&header)
    });
    // An export directory with one name.
    let mscoree = with_directory(plain_dll(), 0, |rva| {
        let mut b = dwords(&[0, 0, 0, rva + 52, 1, 1, 1, rva + 40, rva + 44, rva + 48, 0x1000, rva + 64, 0]);
        b.extend(b"mscoree.dll\0_CorExeMain\0");
        b
    });
    let (mut e, mut m) = (env(), modules());
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    let err = m.load_exe(&mut e, r"C:\app\main.exe", &exe).unwrap_err();
    assert!(err.to_string().contains("mscoree.dll"), "{err}");

    let (mut e, mut m) = (env(), modules());
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    e.sys("mscoree.dll", mscoree);
    m.load_exe(&mut e, r"C:\app\main.exe", &exe).unwrap();
    assert_eq!(m.exe_entry(), Some(m.get("mscoree.dll").unwrap().base + 0x1000));

    // A native program does not load it.
    let (mut e, mut m) = (env(), modules());
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    m.load_exe(&mut e, r"C:\app\main.exe", &fixture("min.exe")).unwrap();
    assert!(!e.reads.iter().any(|r| r.contains("mscoree")), "{:?}", e.reads);
}

/// D769: a Windows KnownDLL named without a path never comes from the
/// application directory: System32's copy, or no DLL at all.
#[test]
fn known_dlls_never_come_from_the_app_directory() {
    let (mut e, mut m) = (env(), modules());
    e.app("wldap32.dll", plain_dll());
    let err = m.load_dll(&mut e, "WLDAP32.dll", "").unwrap_err();
    assert_eq!(status_of(&err), NtStatus::DLL_NOT_FOUND);
    assert!(!e.reads.contains(&format!("{APP}wldap32.dll")), "{:?}", e.reads);
    e.sys("wldap32.dll", plain_dll());
    m.load_dll(&mut e, "wldap32", "").unwrap();
    assert_eq!(m.get("wldap32.dll").unwrap().path, r"C:\Windows\System32\wldap32.dll");
    // Present in both: System32's.
    e.app("normaliz.dll", plain_dll());
    e.sys("normaliz.dll", plain_dll());
    m.load_dll(&mut e, "normaliz.dll", "").unwrap();
    assert_eq!(m.get("normaliz.dll").unwrap().path, r"C:\Windows\System32\normaliz.dll");
    // A DLL without the flag still comes from C:\app first.
    e.app("dbghelp.dll", plain_dll());
    e.sys("dbghelp.dll", plain_dll());
    m.load_dll(&mut e, "dbghelp.dll", "").unwrap();
    assert_eq!(m.get("dbghelp.dll").unwrap().path, r"C:\app\dbghelp.dll");
}

#[test]
fn the_app_directory_comes_first_and_api_sets_come_from_system32() {
    let (mut e, mut m) = (env(), modules());
    e.app("mine.dll", plain_dll());
    e.sys("mine.dll", plain_dll());
    m.load_dll(&mut e, "mine.dll", "").unwrap();
    assert_eq!(m.get("mine.dll").unwrap().path, r"C:\app\mine.dll");
    // An API set host is never taken from C:\app.
    e.app("kernel32.dll", plain_dll());
    let err = m.load_dll(&mut e, "api-ms-win-core-processthreads-l1-1-0.dll", "").unwrap_err();
    assert_eq!(status_of(&err), NtStatus::DLL_NOT_FOUND);
    assert!(!e.reads.contains(&format!("{APP}kernel32.dll")));
    e.sys("kernel32.dll", plain_dll());
    let k32 = m.load_dll(&mut e, "api-ms-win-core-processthreads-l1-1-0.dll", "").unwrap();
    assert_eq!(m.get("kernel32.dll").unwrap().base, k32);
    assert_eq!(m.get("kernel32.dll").unwrap().path, r"C:\Windows\System32\kernel32.dll");
}

#[test]
fn ldr_requests_and_search_flags() {
    assert_eq!(parse_request("kernel32"), Ok(Request::Name("kernel32".into())));
    assert_eq!(
        parse_request(r"C:\app\Lua54.dll"),
        Ok(Request::Path { nt: r"\??\C:\app\Lua54.dll".into(), dos: r"C:\app\Lua54.dll".into() })
    );
    assert_eq!(parse_request(r"\\?\C:\work/x.dll").unwrap().key(), "x.dll");
    assert_eq!(parse_request(r"\??\c:\work\x.dll").unwrap(), parse_request(r"c:\work\x.dll").unwrap());
    for bad in
        [r"..\foo.dll", r"sub\foo.dll", r"C:\a\..\x.dll", r"C:foo.dll", "", "a:b.dll", r"C:\work\", r"\\srv\s\x.dll"]
    {
        assert!(parse_request(bad).is_err(), "{bad}");
    }
    assert_eq!(Search::from_flags(0), Search::DEFAULT);
    assert_eq!(Search::from_flags(0x800), Search::SYSTEM32);
    assert_eq!(Search::from_flags(0x200), Search { dll_dir: false, app: true, system32: false });
    assert_eq!(Search::from_flags(0x1000 | 0x800), Search::DEFAULT);
    assert_eq!(Search::from_flags(0x400), Search::DEFAULT, "user directories are kernelbase's (D179)");
    assert_eq!(Search::from_flags(0x100), Search { dll_dir: true, app: false, system32: false });
    assert_eq!(Search::from_flags(0x100 | 0x1000), Search { dll_dir: true, app: true, system32: true });
}

/// fixexe.exe marked as a DLL: it imports fixdll.dll and two API sets.
fn dll_importing_fixdll() -> Vec<u8> {
    let mut b = fixture("fixexe.exe");
    let chars = u32_at(&b, 0x3C) + 4 + 18;
    b[chars + 1] |= 0x20;
    b
}

#[test]
fn the_dll_load_dir_is_searched_for_dependencies() {
    let plug = r"\??\C:\work\plug\";
    let setup = || {
        let (mut e, mut m) = (env(), modules());
        m.end_process_start();
        e.sys("kernel32.dll", plain_dll());
        e.sys("kernelbase.dll", plain_dll());
        let fixdll = e.files.remove(&format!("{SYSTEM32}fixdll.dll")).unwrap();
        e.files.insert(format!("{plug}fixdll.dll"), fixdll);
        e.files.insert(format!("{plug}p.dll"), dll_importing_fixdll());
        (e, m)
    };
    let req = parse_request(r"C:\work\plug\p.dll").unwrap();
    // The standard order does not look in the DLL's directory.
    let (mut e, mut m) = setup();
    let r = m.load_dynamic(&mut e, &req, Search::DEFAULT);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    // The search flags apply to the dependencies: System32 alone misses it.
    let r = m.load_dynamic(&mut e, &req, Search::from_flags(0x800));
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    // LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS.
    let l = m.load_dynamic(&mut e, &req, Search::from_flags(0x100 | 0x1000)).unwrap();
    assert_eq!(m.get("fixdll.dll").unwrap().path, r"C:\work\plug\fixdll.dll");
    assert_eq!(m.get("p.dll").unwrap().base, l.base);
    assert!(e.reads.iter().any(|r| r == &format!("{plug}fixdll.dll")));
    // Alone, it is enough here: the API sets' host comes from System32.
    let (mut e, mut m) = setup();
    m.load_dynamic(&mut e, &req, Search::from_flags(0x100)).unwrap();
    assert_eq!(m.get("fixdll.dll").unwrap().path, r"C:\work\plug\fixdll.dll");
    // "The lpFileName parameter must specify a fully qualified path."
    let r = m.load_dynamic(&mut e, &Request::Name("p.dll".into()), Search::from_flags(0x100));
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::INVALID_PARAMETER);
}

/// D908, D912: a search path string names drive-absolute directories, the
/// rest is left out; those after the first empty entry go after System32.
#[test]
fn search_path_strings_name_absolute_directories() {
    let p = DllPath::parse(r"C:\game\bin");
    assert_eq!(p.before_system, [r"C:\game\bin\"]);
    assert!(p.after_system.is_empty());
    let p = DllPath::parse(r"C:\a\;\\?\D:\b/c;rel\x;C:rel;C:;\\srv\s;C:\a;C:\x\..\y");
    assert_eq!(p.before_system, [r"C:\a\", r"D:\b\c\"]);
    let p = DllPath::parse(r";C:\work\cwd\");
    assert!(p.before_system.is_empty());
    assert_eq!(p.after_system, [r"C:\work\cwd\"]);
    let p = DllPath::parse(r"C:\dd;;C:\;\??\e:\f\\;C:\dd");
    assert_eq!(p.before_system, [r"C:\dd\"]);
    assert_eq!(p.after_system, [r"C:\", r"e:\f\"]);
    assert!(DllPath::parse("").is_empty());
}

/// D908: the DLL directory sits after the application directory and
/// before System32, for the DLL and its static imports, and only for the
/// load that passes it.
#[test]
fn the_dll_directory_follows_the_app_directory_and_precedes_system32() {
    let dd = r"\??\C:\work\dd\";
    let dirs = DllPath::parse(r"C:\work\dd");
    let setup = || {
        let (mut e, mut m) = (env(), modules());
        m.end_process_start();
        e.sys("kernel32.dll", plain_dll());
        e.sys("kernelbase.dll", plain_dll());
        e.files.insert(format!("{dd}only-dd.dll"), plain_dll());
        e.app("both.dll", plain_dll());
        e.files.insert(format!("{dd}both.dll"), plain_dll());
        e.sys("sysdd.dll", plain_dll());
        e.files.insert(format!("{dd}sysdd.dll"), plain_dll());
        (e, m)
    };
    let name = |n: &str| Request::Name(n.into());
    let (mut e, mut m) = setup();
    let r = m.load_dynamic(&mut e, &name("only-dd.dll"), Search::DEFAULT);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND, "not without the directory");
    m.load_dynamic_in(&mut e, &name("only-dd.dll"), Search::DEFAULT, &dirs).unwrap();
    assert_eq!(m.get("only-dd.dll").unwrap().path, r"C:\work\dd\only-dd.dll");
    m.load_dynamic_in(&mut e, &name("both.dll"), Search::DEFAULT, &dirs).unwrap();
    assert_eq!(m.get("both.dll").unwrap().path, r"C:\app\both.dll", "the application directory first");
    m.load_dynamic_in(&mut e, &name("sysdd.dll"), Search::DEFAULT, &dirs).unwrap();
    assert_eq!(m.get("sysdd.dll").unwrap().path, r"C:\work\dd\sysdd.dll", "before System32");
    // The directories last only for the load that passes them.
    e.files.insert(format!("{dd}later.dll"), plain_dll());
    let r = m.load_dynamic(&mut e, &name("later.dll"), Search::DEFAULT);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    // A search restricted by flags does not use them.
    let r = m.load_dynamic_in(&mut e, &name("later.dll"), Search::from_flags(0x800), &dirs);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);

    // A static import of the DLL loaded is searched there too.
    let (mut e, mut m) = setup();
    let fixdll = e.files.remove(&format!("{SYSTEM32}fixdll.dll")).unwrap();
    e.files.insert(format!("{dd}fixdll.dll"), fixdll);
    e.app("p.dll", dll_importing_fixdll());
    let r = m.load_dynamic(&mut e, &name("p.dll"), Search::DEFAULT);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    m.load_dynamic_in(&mut e, &name("p.dll"), Search::DEFAULT, &dirs).unwrap();
    assert_eq!(m.get("fixdll.dll").unwrap().path, r"C:\work\dd\fixdll.dll");
}

/// D912: the current directory, passed after an empty entry, is searched
/// after System32 and the application directory, in the standard order
/// only, never for API set hosts or known DLLs.
#[test]
fn the_current_directory_comes_after_system32() {
    let cwd = r"\??\C:\work\cwd\";
    let dirs = DllPath::parse(r";C:\work\cwd");
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    let name = |n: &str| Request::Name(n.into());
    e.files.insert(format!("{cwd}only-cwd.dll"), plain_dll());
    e.app("app-cwd.dll", plain_dll());
    e.files.insert(format!("{cwd}app-cwd.dll"), plain_dll());
    e.sys("sys-cwd.dll", plain_dll());
    e.files.insert(format!("{cwd}sys-cwd.dll"), plain_dll());
    e.files.insert(format!("{cwd}wldap32.dll"), plain_dll());
    let r = m.load_dynamic(&mut e, &name("only-cwd.dll"), Search::DEFAULT);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    m.load_dynamic_in(&mut e, &name("only-cwd.dll"), Search::DEFAULT, &dirs).unwrap();
    assert_eq!(m.get("only-cwd.dll").unwrap().path, r"C:\work\cwd\only-cwd.dll");
    m.load_dynamic_in(&mut e, &name("app-cwd.dll"), Search::DEFAULT, &dirs).unwrap();
    assert_eq!(m.get("app-cwd.dll").unwrap().path, r"C:\app\app-cwd.dll");
    m.load_dynamic_in(&mut e, &name("sys-cwd.dll"), Search::DEFAULT, &dirs).unwrap();
    assert_eq!(m.get("sys-cwd.dll").unwrap().path, r"C:\Windows\System32\sys-cwd.dll");
    // Not in a search restricted by flags (a DllPath string never comes
    // with flags: bit 0 tells them apart), and never for a known DLL.
    e.files.insert(format!("{cwd}flags.dll"), plain_dll());
    let r = m.load_dynamic_in(&mut e, &name("flags.dll"), Search::from_flags(0x800), &dirs);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    let r = m.load_dynamic_in(&mut e, &name("WLDAP32.dll"), Search::DEFAULT, &dirs);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    assert!(!e.reads.contains(&format!("{cwd}wldap32.dll")), "{:?}", e.reads);
    // A current directory that is the application directory is read once.
    e.reads.clear();
    let r = m.load_dynamic_in(&mut e, &name("nowhere.dll"), Search::DEFAULT, &DllPath::parse(r";C:\app"));
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    assert_eq!(e.reads.iter().filter(|r| r.as_str() == r"\??\C:\app\nowhere.dll").count(), 1, "{:?}", e.reads);
}

#[test]
fn loads_by_path_and_with_search_flags() {
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    e.files.insert(r"\??\C:\work\sub\x.dll".into(), plain_dll());
    let req = parse_request(r"C:\work\sub\x.dll").unwrap();
    let l = m.load_dynamic(&mut e, &req, Search::DEFAULT).unwrap();
    assert_eq!(m.get("x.dll").unwrap().path, r"C:\work\sub\x.dll");
    assert_eq!(m.get("x.dll").unwrap().base, l.base);
    // System32 only: the copy in C:\app is not seen.
    e.app("only-app.dll", plain_dll());
    let r = m.load_dynamic(&mut e, &Request::Name("only-app.dll".into()), Search::SYSTEM32);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    // LoadLibrary never synthesizes a known DLL.
    let r = m.load_dynamic(&mut e, &Request::Name("comctl32.dll".into()), Search::DEFAULT);
    assert_eq!(status_of(&r.unwrap_err()), NtStatus::DLL_NOT_FOUND);
    assert!(m.get("comctl32.dll").is_none());
}

/// D1198: a static import that an assembly of the exe's manifest has comes
/// from the assembly, before the application directory.
#[test]
fn a_side_by_side_assembly_comes_before_every_directory() {
    const LIB: &str = "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\
        <assemblyIdentity type=\"win32\" name=\"Vendor.Lib\" version=\"1.2.0.0\"/><file name=\"fixdll.dll\"/></assembly>";
    let files = |p: &str| match p {
        r"\??\C:\app\fixexe.exe.manifest" => Ok(b"<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" \
            manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" \
            name=\"Vendor.Lib\" version=\"1.2.0.0\"/></dependentAssembly></dependency></assembly>"
            .to_vec()),
        r"\??\C:\app\Vendor.Lib\Vendor.Lib.manifest" => Ok(LIB.as_bytes().to_vec()),
        _ => Err(NtStatus::OBJECT_NAME_NOT_FOUND),
    };
    let context = crate::actctx::process_context(&files, r"C:\app\fixexe.exe", b"no resource", false).unwrap();
    assert!(context.is_some());
    let (mut e, mut m) = (env(), modules());
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    e.app("fixdll.dll", fixture("fixdll.dll"));
    e.app(r"Vendor.Lib\fixdll.dll", fixture("fixdll.dll"));
    m.set_activation_context(context);
    m.load_exe(&mut e, r"C:\app\fixexe.exe", &fixture("fixexe.exe")).unwrap();
    assert_eq!(m.get("fixdll.dll").unwrap().path, r"C:\app\Vendor.Lib\fixdll.dll");
    assert!(!e.reads.contains(&format!("{APP}fixdll.dll")), "{:?}", e.reads);
}

#[test]
fn a_failed_load_leaves_nothing_behind() {
    let (mut e, mut m) = (env(), modules());
    // fixexe imports fixdll and two API sets whose host (kernel32) is not
    // there, and not a known DLL either.
    let err = m.load_exe(&mut e, r"C:\app\fixexe.exe", &fixture("fixexe.exe")).unwrap_err();
    assert!(matches!(err, RunError::Load(LoadError::DllNotFound(_))), "{err}");
    assert_eq!(status_of(&err), NtStatus::DLL_NOT_FOUND);
    assert!(m.loaded().is_empty());
    // Only the (now empty) loader data region is left.
    let regions: Vec<_> = e.vm.regions().collect();
    assert_eq!(regions.len(), 1, "every image released: {regions:x?}");
    assert_eq!(m.dll_handle("fixdll.dll"), Err(NtStatus::DLL_NOT_FOUND));
    let ldr = m.ldr_data().unwrap();
    assert!(
        e.walk(ldr, offset_of!(PebLdrData, in_load_order_module_list), offset_of!(Le, in_load_order_links)).is_empty()
    );
}

#[test]
fn loads_an_exe_without_imports_and_refuses_the_wrong_kinds() {
    let (mut e, mut m) = (env(), modules());
    let (image, base) = m.load_exe(&mut e, r"C:\app\min.exe", &fixture("min.exe")).unwrap();
    assert_eq!(base, image.preferred_base);
    assert_eq!(m.dll_handle("min.exe"), Ok(base), "the exe is a module too");
    assert!(matches!(
        m.load_exe(&mut e, r"C:\app\x.exe", &plain_dll()),
        Err(RunError::Load(LoadError::NotAnExecutable))
    ));
    e.sys("notdll.dll", fixture("min.exe"));
    let err = m.load_dll(&mut e, "notdll.dll", "").unwrap_err();
    assert_eq!(status_of(&err), NtStatus::INVALID_IMAGE_FORMAT);
    e.sys("junk.dll", b"MZ junk".to_vec());
    assert_eq!(status_of(&m.load_dll(&mut e, "junk.dll", "").unwrap_err()), NtStatus::INVALID_IMAGE_FORMAT);
}

/// D831, D840: past `pe::MAX_IMAGE_SIZE` an image is
/// `STATUS_INVALID_IMAGE_FORMAT`, before anything is reserved; the sizes
/// native run 48995863837 refused (0x7FFFF000 and up) are.
#[test]
fn a_dll_loaded_first_leaves_the_exe_its_range() {
    let (mut e, mut m) = (env(), modules());
    let exe = fixture("min.exe");
    let want = pe::parse(&exe).unwrap().preferred_base;
    // A DLL that asks for the same place, loaded before the exe.
    let mut dll = plain_dll();
    let at = u32::from_le_bytes(dll[60..64].try_into().unwrap()) as usize + 24 + 24;
    dll[at..at + 8].copy_from_slice(&want.to_le_bytes());
    e.sys("early.dll", dll);
    m.hold_exe_range(&mut e, &exe).unwrap();
    let moved = m.load_dll(&mut e, "early.dll", "").unwrap();
    assert_ne!(moved, want);
    assert_eq!(m.load_exe(&mut e, r"C:\app\min.exe", &exe).unwrap().1, want);
}

#[test]
fn an_image_past_the_size_limit_is_an_invalid_image() {
    for size in [pe::MAX_IMAGE_SIZE + 1, 0x7FFF_F000, 0x8000_0000, 0x8000_1000, 0xF000_0000] {
        let (mut e, mut m) = (env(), modules());
        let mut b = plain_dll();
        let size_of_image = u32_at(&b, 0x3C) + 24 + 56;
        b[size_of_image..size_of_image + 4].copy_from_slice(&size.to_le_bytes());
        e.sys("huge.dll", b);
        let err = m.load_dll(&mut e, "huge.dll", "").unwrap_err();
        assert!(matches!(err, RunError::Load(LoadError::Pe(pe::PeError::BadSizeOfImage(_)))), "{size:#x}: {err:?}");
        assert_eq!(status_of(&err), NtStatus::INVALID_IMAGE_FORMAT);
        assert!(m.get("huge.dll").is_none());
    }
}

#[test]
fn the_ldr_lists_follow_load_and_initialization_order() {
    let (mut e, mut m) = (env(), modules());
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    m.load_dll(&mut e, "ntdll.dll", "").unwrap();
    m.load_exe(&mut e, r"C:\app\fixexe.exe", &fixture("fixexe.exe")).unwrap();
    let ldr = m.ldr_data().unwrap();
    let data: PebLdrData = e.read(ldr);
    assert_eq!(data.length, PebLdrData::SIZE as u32);
    let load = e.walk(ldr, offset_of!(PebLdrData, in_load_order_module_list), offset_of!(Le, in_load_order_links));
    // The program first, then the rest in the order they loaded (D771).
    assert_eq!(load, ["fixexe.exe", "ntdll.dll", "fixdll.dll", "kernel32.dll", "kernelbase.dll"]);
    assert_eq!(
        e.walk(ldr, offset_of!(PebLdrData, in_memory_order_module_list), offset_of!(Le, in_memory_order_links)),
        load
    );
    assert!(
        e.walk(
            ldr,
            offset_of!(PebLdrData, in_initialization_order_module_list),
            offset_of!(Le, in_initialization_order_links)
        )
        .is_empty()
    );

    // Dependencies first; the exe last, with no DllMain.
    let steps = m.init_steps("fixexe.exe");
    let names: Vec<_> = steps.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["fixdll.dll", "kernel32.dll", "kernelbase.dll", "fixexe.exe"]);
    assert_eq!(steps[0].entry, m.get("fixdll.dll").unwrap().entry);
    let array = steps[0].callbacks.expect("fixdll's TLS callback array");
    let entries = [e.u64(array), e.u64(array + 8), e.u64(array + 16)];
    assert!(entries[0] != 0 && entries[1] != 0 && entries[2] == 0, "fixdll's two TLS callbacks: {entries:x?}");
    assert_eq!(steps[3].entry, None);
    for s in ["ntdll.dll", "fixdll.dll", "kernel32.dll", "kernelbase.dll", "fixexe.exe"] {
        m.begin_init(&mut e, s);
        m.end_init(&mut e, s);
    }
    let init = e.walk(
        ldr,
        offset_of!(PebLdrData, in_initialization_order_module_list),
        offset_of!(Le, in_initialization_order_links),
    );
    assert_eq!(init, ["ntdll.dll", "fixdll.dll", "kernel32.dll", "kernelbase.dll"], "the exe is not in it");
    assert!(m.init_steps("fixexe.exe").is_empty(), "all initialized");

    // Entries: DllBase, FullDllName, flags (ntdll's, after the program's).
    let first = e.read::<PebLdrData>(ldr).in_load_order_module_list.flink;
    let exe: Le = e.read(first - offset_of!(Le, in_load_order_links) as u64);
    assert_eq!(exe.dll_base, m.get("fixexe.exe").unwrap().base);
    let second = exe.in_load_order_links.flink;
    let entry: Le = e.read(second - offset_of!(Le, in_load_order_links) as u64);
    assert_eq!(entry.dll_base, m.get("ntdll.dll").unwrap().base);
    assert_eq!(e.unicode(entry.full_dll_name), r"C:\Windows\System32\ntdll.dll");
    let flags = entry.flags;
    assert_eq!(flags & (Le::IMAGE_DLL | Le::PROCESS_ATTACH_CALLED), Le::IMAGE_DLL | Le::PROCESS_ATTACH_CALLED);

    // Shutdown: the DLLs in reverse, never ntdll, then the exe's TLS
    // callbacks (none here); only once.
    assert_eq!(e.read::<PebLdrData>(ldr).shutdown_in_progress, 0);
    let names: Vec<_> = m.shutdown_steps(&mut e).into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["kernelbase.dll", "kernel32.dll", "fixdll.dll"]);
    assert!(m.shutdown_steps(&mut e).is_empty());
    assert_eq!(e.read::<PebLdrData>(ldr).shutdown_in_progress, 1);
    assert!(m.shutting_down());
    assert!(m.load_dynamic(&mut e, &Request::Name("x.dll".into()), Search::DEFAULT).is_err());
}

#[test]
fn static_tls_gets_an_index_a_block_and_callbacks() {
    let (mut e, mut m) = (env(), modules());
    let base = m.load_dll(&mut e, "fixdll.dll", "").unwrap();
    let bytes = fixture("fixdll.dll");
    let image = pe::parse(&bytes).unwrap();
    let mapped = pe::map(&bytes, &image);
    let t = pe::tls(&mapped, &image, image.preferred_base).unwrap().unwrap();
    let info = m.get("fixdll.dll").unwrap().tls.clone().unwrap();
    assert_eq!(info.index, 0);
    assert_eq!(e.u32(base + t.index_rva as u64), 0, "the index is written to _tls_index");
    let cbs = m.get("fixdll.dll").unwrap().tls_callbacks;
    assert_eq!(cbs, t.callbacks_rva.map(|r| base + r as u64), "the array, read as the callbacks are called (D968)");
    let teb_addr = teb(&mut e);
    assert_eq!(m.tls_block(teb_addr, "fixdll.dll"), None, "no TEB yet");

    m.set_main_teb(&mut e, teb_addr).unwrap();
    let array = e.u64(teb_addr + offset_of!(Teb, thread_local_storage_pointer) as u64);
    assert_ne!(array, 0);
    let block = e.u64(array);
    assert_eq!(Some(block), m.tls_block(teb_addr, "fixdll.dll"));
    let template = &mapped[t.template_rva as usize..(t.template_rva + t.template_size) as usize];
    assert_eq!(e.vm.host().peek(block, template.len()), template, "the template is copied");
    assert_eq!(e.vm.query(block).unwrap().region_size, ((template.len() + 16) as u64).next_multiple_of(PAGE_SIZE));

    // A second TLS module loaded later gets index 1 and its block at once.
    m.end_process_start();
    e.sys("tls2.dll", fixture("fixdll.dll"));
    let l = m.load_dynamic(&mut e, &Request::Name("tls2.dll".into()), Search::DEFAULT).unwrap();
    assert_eq!(m.get("tls2.dll").unwrap().tls.as_ref().unwrap().index, 1);
    let b2 = e.u64(array + 8);
    assert_ne!(b2, 0);
    // Unloading frees the block and the index.
    let (_, names) = m.release(l.base).unwrap();
    assert_eq!(names, ["tls2.dll"]);
    m.finish_unload(&mut e, &names);
    assert_eq!(e.u64(array + 8), 0);
    assert_eq!(e.vm.query(b2).unwrap().state, State::Free);
    e.sys("tls3.dll", fixture("fixdll.dll"));
    m.load_dynamic(&mut e, &Request::Name("tls3.dll".into()), Search::DEFAULT).unwrap();
    assert_eq!(m.get("tls3.dll").unwrap().tls.as_ref().unwrap().index, 1, "index reused");

    // Another thread gets its own array and blocks, for every TLS module,
    // and a module loaded later gets a block in both threads.
    let teb2 = teb(&mut e);
    m.add_thread(&mut e, teb2).unwrap();
    let array2 = e.u64(teb2 + offset_of!(Teb, thread_local_storage_pointer) as u64);
    assert!(array2 != 0 && array2 != array);
    let (b0, b1) = (e.u64(array2), e.u64(array2 + 8));
    assert!(b0 != 0 && b1 != 0 && b0 != block, "its own copies");
    assert_eq!(e.vm.host().peek(b0, template.len()), template);
    e.sys("tls4.dll", fixture("fixdll.dll"));
    m.load_dynamic(&mut e, &Request::Name("tls4.dll".into()), Search::DEFAULT).unwrap();
    assert!(e.u64(array + 16) != 0 && e.u64(array2 + 16) != 0, "a later module gets a block in every thread");
    // Ending the thread frees what it had.
    m.remove_thread(&mut e, teb2);
    assert_eq!(e.u64(teb2 + offset_of!(Teb, thread_local_storage_pointer) as u64), 0);
    assert_eq!(e.vm.query(b0).unwrap().state, State::Free);
    assert_eq!(e.vm.query(array2).unwrap().state, State::Free);
    assert_ne!(e.u64(array), 0, "the main thread keeps its blocks");
}

#[test]
fn missing_exports_bind_to_fail_closed_thunks() {
    let (mut e, mut m) = (env(), modules());
    // kernel32 and kernelbase exist but export nothing: every import from
    // them, and fixdll's forwarders into kernel32, become thunks.
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    let (_, base) = m.load_exe(&mut e, r"C:\app\fixexe.exe", &fixture("fixexe.exe")).unwrap();
    let names: Vec<_> = (0..).map_while(|i| m.thunk_name(i)).collect();
    assert!(names.contains(&"kernel32.dll!ExitProcess"), "{names:?}");
    assert!(names.contains(&"kernel32.dll!GetCurrentProcessId"), "{names:?}");
    assert!(names.contains(&"kernelbase.dll!Sleep"), "{names:?}");
    // The IAT slots point at executable, non-writable thunk memory.
    let bytes = fixture("fixexe.exe");
    let image = pe::parse(&bytes).unwrap();
    let imports = pe::imports(&pe::map(&bytes, &image), &image).unwrap();
    let synch = imports.iter().find(|i| i.dll.starts_with("api-ms-win-core-synch")).unwrap();
    let slot = e.u64(base + synch.entries[0].slot_rva as u64);
    let q = e.vm.query(slot).unwrap();
    assert_eq!(q.state, State::Committed(Protect::ExecuteRead));
    let code = e.vm.host().peek(slot, 10);
    assert_eq!(code[0], 0xB9, "mov ecx, id");
    let id = u32::from_le_bytes(code[1..5].try_into().unwrap());
    assert_eq!(m.thunk_name(id), Some("kernelbase.dll!Sleep"));
    assert!(e.vm.host().protects.iter().all(|p| !(p.2.writable() && p.2.executable())), "never W+X");
    // GetProcAddress never returns a thunk.
    let k32 = m.get("kernel32.dll").unwrap().base;
    assert_eq!(
        m.procedure(&mut e, k32, &Symbol::Name("Sleep".into())).map(|r| r.0),
        Err(NtStatus::ENTRYPOINT_NOT_FOUND)
    );
}

#[test]
fn a_missing_known_dll_is_synthesized_for_static_imports() {
    let (mut e, mut m) = (env(), modules());
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    m.load_exe(&mut e, r"C:\app\app.exe", &exe_importing_user32()).unwrap();
    let u = m.get("user32.dll").unwrap().clone();
    assert!(u.synthetic);
    assert_eq!(u.path, r"C:\Windows\System32\user32.dll");
    assert_eq!(&e.vm.host().peek(u.base, 2), b"MZ");
    assert_eq!(m.dll_handle("USER32"), Ok(u.base));
    let names: Vec<_> = (0..).map_while(|i| m.thunk_name(i)).collect();
    assert!(names.contains(&"user32.dll!fix_add"), "{names:?}");
    assert!(names.contains(&"user32.dll!#2"), "by ordinal: {names:?}");
    assert_eq!(
        m.procedure(&mut e, u.base, &Symbol::Name("fix_add".into())).map(|r| r.0),
        Err(NtStatus::ENTRYPOINT_NOT_FOUND)
    );
    // It is in the lists and initializes as a no-op.
    let steps = m.init_steps("app.exe");
    let s = steps.iter().find(|s| s.name == "user32.dll").unwrap();
    assert_eq!((s.entry, s.callbacks), (None, None));
}

/// D1172: a 32-bit process gets a PE32 one, for a static import only: a
/// program that asks for Direct3D 12 finds none.
#[test]
fn a_32_bit_process_synthesizes_a_32_bit_module() {
    let (mut e, mut m) = (env(), modules());
    e.vm = Vm::new(MockHost::default(), GUEST_START, 0x7FFF_0000);
    m.set_wow64();
    let req = Request::Name("d3d12.dll".into());
    let mut added = Vec::new();
    let missing = m.load_dll_inner(&mut e, &req, "", Search::DEFAULT, 0, false, &mut added).unwrap_err();
    assert_eq!(status_of(&missing), NtStatus::DLL_NOT_FOUND);
    let base = m.load_dll_inner(&mut e, &req, "nvapi.dll", Search::DEFAULT, 1, true, &mut added).unwrap();
    assert!(m.get("d3d12.dll").unwrap().synthetic);
    assert_eq!(e.vm.host().peek(base + 0x44, 2), 0x14Cu16.to_le_bytes(), "i386");
    assert_eq!(e.u32(base + 0x44 + 20 + 28), base as u32, "ImageBase of a PE32");
    assert!(e.logs.iter().any(|l| l == "d3d12.dll is not available; its functions fail closed"), "{:?}", e.logs);
    let create = m.procedure(&mut e, base, &Symbol::Name("D3D12CreateDevice".into())).map(|r| r.0);
    assert_eq!(create, Err(NtStatus::ENTRYPOINT_NOT_FOUND));
}

/// D735: an absent DLL is a file with no exports. A static import of it
/// binds to named thunks (by name and by ordinal) and the module is an
/// ordinary one; LoadLibrary of another absent DLL succeeds; a lookup in
/// one fails as for any missing export and is named in the lookup-miss
/// log (D745), as a miss in any other DLL is.
#[test]
fn an_absent_dll_loads_and_its_imports_fail_closed() {
    let (mut e, mut m) = (env(), modules());
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    for n in ["normaliz.dll", "wldap32.dll"] {
        e.sys(n, pe::absent_dll_image(n));
    }
    let mut exe = fixture("fixexe.exe");
    // `normaliz` with no extension (the loader adds `.dll`), in the 10
    // bytes of `fixdll.dll`.
    while let Some(i) = exe.windows(10).position(|w| w.eq_ignore_ascii_case(b"fixdll.dll")) {
        exe[i..i + 10].copy_from_slice(b"normaliz\0\0");
    }
    m.load_exe(&mut e, r"C:\app\app.exe", &exe).unwrap();
    let w = m.get("normaliz.dll").unwrap().clone();
    assert!(!w.synthetic);
    assert_eq!(w.path, r"C:\Windows\System32\normaliz.dll");
    let names: Vec<_> = (0..).map_while(|i| m.thunk_name(i)).collect();
    assert!(names.contains(&"normaliz.dll!fix_add"), "{names:?}");
    assert!(names.contains(&"normaliz.dll!#2"), "by ordinal: {names:?}");
    assert!(!e.logs.iter().any(|l| l.contains("not available")), "not synthesized: {:?}", e.logs);
    let d = m.load_dynamic(&mut e, &Request::Name("wldap32.dll".into()), Search::DEFAULT).unwrap();
    assert_eq!(m.by_base(d.base).unwrap().path, r"C:\Windows\System32\wldap32.dll");
    assert_eq!(
        m.procedure(&mut e, d.base, &Symbol::Name("ldap_initW".into())).map(|r| r.0),
        Err(NtStatus::ENTRYPOINT_NOT_FOUND)
    );
    assert_eq!(m.procedure(&mut e, w.base, &Symbol::Ordinal(3)).map(|r| r.0), Err(NtStatus::ORDINAL_NOT_FOUND));
    assert_eq!(e.misses, ["wldap32.dll!ldap_initW (absent DLL, D735)", "normaliz.dll!#3 (absent DLL, D735)"]);
    // A miss in a DLL that is not absent is named too, without the marker;
    // nothing reaches the broker's log (stderr).
    let n = e.logs.len();
    let k32 = m.get("kernel32.dll").unwrap().base;
    assert_eq!(
        m.procedure(&mut e, k32, &Symbol::Name("Nope".into())).map(|r| r.0),
        Err(NtStatus::ENTRYPOINT_NOT_FOUND)
    );
    assert_eq!(m.procedure(&mut e, k32, &Symbol::Ordinal(9)).map(|r| r.0), Err(NtStatus::ORDINAL_NOT_FOUND));
    assert_eq!(e.misses[2..], ["kernel32.dll!Nope", "kernel32.dll!#9"]);
    assert_eq!(e.logs.len(), n);
    // A real DLL that a program installed under a listed name is no absent
    // one (D1215).
    let (mut e2, mut m2) = (env(), modules());
    e2.sys("mf.dll", fixture("fixdll.dll"));
    let d = m2.load_dynamic(&mut e2, &Request::Name("mf.dll".into()), Search::DEFAULT).unwrap();
    assert!(m2.procedure(&mut e2, d.base, &Symbol::Name("fix_add".into())).is_ok());
    assert!(m2.procedure(&mut e2, d.base, &Symbol::Name("Nope".into())).is_err());
    assert_eq!(e2.misses, ["mf.dll!Nope"]);
    // A lookup in no module names nothing.
    assert_eq!(m.procedure(&mut e, 0x1234_0000, &Symbol::Name("X".into())).map(|r| r.0), Err(NtStatus::DLL_NOT_FOUND));
    assert_eq!(e.misses.len(), 4);
}

#[test]
fn references_unload_dynamic_modules_and_their_dependencies() {
    let (mut e, mut m) = (env(), modules());
    m.load_dll(&mut e, "ntdll.dll", "").unwrap();
    m.end_process_start();
    e.sys("kernel32.dll", plain_dll());
    // Two loads count two references; the second unload frees it.
    let a = m.load_dynamic(&mut e, &Request::Name("fixdll.dll".into()), Search::DEFAULT).unwrap();
    assert_eq!(a.steps.len(), 1);
    assert_eq!(m.load_dynamic(&mut e, &Request::Name("FIXDLL".into()), Search::DEFAULT).unwrap().base, a.base);
    assert_eq!(m.get("fixdll.dll").unwrap().refs, 2);
    let (steps, names) = m.release(a.base).unwrap();
    assert!(steps.is_empty() && names.is_empty(), "one reference left");
    m.begin_init(&mut e, "fixdll.dll");
    m.end_init(&mut e, "fixdll.dll");
    let (steps, names) = m.release(a.base).unwrap();
    assert_eq!(names, ["fixdll.dll"]);
    assert_eq!(steps.len(), 1, "its detach");
    m.finish_unload(&mut e, &names);
    assert!(m.get("fixdll.dll").is_none());
    assert_eq!(e.vm.query(a.base).unwrap().state, State::Free);
    // Pinned and unknown modules.
    let ntdll = m.get("ntdll.dll").unwrap().base;
    assert_eq!(m.release(ntdll), Ok((Vec::new(), Vec::new())));
    assert_eq!(m.release(0x1234).unwrap_err(), NtStatus::DLL_NOT_FOUND);
    assert_eq!(m.add_ref(0, 0x1234), Err(NtStatus::DLL_NOT_FOUND));
    assert_eq!(m.add_ref(2, ntdll), Err(NtStatus::INVALID_PARAMETER));
    // Pinning keeps a dynamic module.
    let b = m.load_dynamic(&mut e, &Request::Name("fixdll.dll".into()), Search::DEFAULT).unwrap();
    m.add_ref(1, b.base).unwrap();
    assert_eq!(m.release(b.base).unwrap().1, Vec::<String>::new());
    assert_eq!(m.disable_thread_calls(&mut e, b.base), Ok(()));
    assert!(!m.get("fixdll.dll").unwrap().thread_calls);
}

/// D1077: a release during process shutdown succeeds and gives nothing up,
/// whatever the reference count.
#[test]
fn a_release_during_shutdown_unloads_nothing() {
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    let a = m.load_dynamic(&mut e, &Request::Name("fixdll.dll".into()), Search::DEFAULT).unwrap();
    m.begin_init(&mut e, "fixdll.dll");
    m.end_init(&mut e, "fixdll.dll");
    assert_eq!(m.shutdown_steps(&mut e).len(), 1, "its one detach");
    for _ in 0..2 {
        let (steps, names) = m.release(a.base).unwrap();
        assert!(steps.is_empty() && names.is_empty(), "the last reference: no second detach, no unload");
        m.finish_unload(&mut e, &names);
    }
    assert_eq!(m.get("fixdll.dll").unwrap().refs, 1);
    assert_ne!(e.vm.query(a.base).unwrap().state, State::Free, "still mapped");
    assert_eq!(m.release(0x1234).unwrap_err(), NtStatus::DLL_NOT_FOUND);
}

/// D1078: a module being unloaded is not given up again by a reference taken
/// and dropped in its detach.
#[test]
fn a_module_being_unloaded_is_given_up_once() {
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    let a = m.load_dynamic(&mut e, &Request::Name("fixdll.dll".into()), Search::DEFAULT).unwrap();
    m.begin_init(&mut e, "fixdll.dll");
    m.end_init(&mut e, "fixdll.dll");
    let (steps, names) = m.release(a.base).unwrap();
    assert_eq!((steps.len(), names.len()), (1, 1));
    m.add_ref(0, a.base).unwrap();
    assert_eq!(m.release(a.base), Ok((Vec::new(), Vec::new())));
    m.finish_unload(&mut e, &names);
    assert!(m.get("fixdll.dll").is_none());
    // Loaded again, it starts afresh.
    let b = m.load_dynamic(&mut e, &Request::Name("fixdll.dll".into()), Search::DEFAULT).unwrap();
    assert_eq!(b.steps.len(), 1);
    assert_eq!(m.release(b.base).unwrap().1, ["fixdll.dll"]);
}

/// D1643: from then on the lists' heads are in ntdll's data, and the region
/// has only the entries. Without the export nothing moves.
#[test]
fn the_ldr_data_moves_into_ntdll() {
    let (mut e, mut m) = (env(), modules());
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    m.load_dll(&mut e, "ntdll.dll", "").unwrap();
    let before = m.ldr_data().unwrap();
    m.move_ldr_data(&mut e).unwrap();
    assert_eq!(m.ldr_data(), Some(before));
    // Stand in for ntdll's data export with a read-write region.
    let ntdll = m.get("ntdll.dll").unwrap().base;
    let at = e.vm.reserve(Some(ntdll + 0x10_0000), 0x1_0000, MemType::Private, Protect::ReadWrite).unwrap();
    e.vm.commit(at, 0x1_0000, Protect::ReadWrite).unwrap();
    let mut exports = pe::Exports::default();
    exports.push(Some("minwine_ldr_data"), pe::ExportTarget::Rva((at - ntdll) as u32));
    m.table.remove("ntdll.dll");
    m.table.insert(Module::mock("ntdll.dll", ntdll, exports)).unwrap();
    m.move_ldr_data(&mut e).unwrap();
    assert_eq!(m.ldr_data(), Some(at));
    let load =
        |e: &Env| e.walk(at, offset_of!(PebLdrData, in_load_order_module_list), offset_of!(Le, in_load_order_links));
    assert_eq!(load(&e), ["ntdll.dll"]);
    m.load_exe(&mut e, r"C:\app\fixexe.exe", &fixture("fixexe.exe")).unwrap();
    assert_eq!(load(&e), ["fixexe.exe", "ntdll.dll", "fixdll.dll", "kernel32.dll", "kernelbase.dll"]);
    let data: PebLdrData = e.read(at);
    assert_eq!((data.length, data.initialized), (PebLdrData::SIZE as u32, 1));
    m.shutdown_steps(&mut e);
    assert_eq!(e.read::<PebLdrData>(at).shutdown_in_progress, 1);
}

#[test]
fn the_inverted_function_table_follows_loads_and_unloads() {
    use nt_types::abi::{InvertedFunctionTable as T, InvertedFunctionTableEntry};
    let (mut e, mut m) = (env(), modules());
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    m.load_dll(&mut e, "ntdll.dll", "").unwrap();
    // Stand in for ntdll's data export with a read-write region.
    let ntdll = m.get("ntdll.dll").unwrap().base;
    let table = e.vm.reserve(Some(ntdll + 0x10_0000), 0x1_0000, MemType::Private, Protect::ReadWrite).unwrap();
    e.vm.commit(table, 0x1_0000, Protect::ReadWrite).unwrap();
    let mut exports = pe::Exports::default();
    exports.push(Some("KiUserInvertedFunctionTable"), pe::ExportTarget::Rva((table - ntdll) as u32));
    m.table.remove("ntdll.dll");
    m.table.insert(Module::mock("ntdll.dll", ntdll, exports)).unwrap();
    let entry = |e: &Env, i: u64| {
        let at = table + offset_of!(T, table_entry) as u64 + i * size_of::<InvertedFunctionTableEntry>() as u64;
        let t: InvertedFunctionTableEntry = e.read(at);
        (t.function_table, t.image_base, t.size_of_image, t.size_of_table)
    };

    let size = |e: &Env| e.u32(table + offset_of!(T, current_size) as u64);
    let epoch = |e: &Env| e.u32(table + offset_of!(T, epoch) as u64);
    m.load_exe(&mut e, r"C:\app\fixexe.exe", &fixture("fixexe.exe")).unwrap();
    m.end_process_start();
    assert_eq!((size(&e), epoch(&e)), (5, 2), "ntdll, the exe and its three DLLs; even once written");
    assert_eq!(e.u32(table + offset_of!(T, maximum_size) as u64), T::MAX_ENTRIES as u32);
    let exe = m.get("fixexe.exe").unwrap().clone();
    assert_ne!(exe.exception.1, 0, "fixexe has .pdata");
    let want = (exe.base + exe.exception.0 as u64, exe.base, exe.size as u32, exe.exception.1);
    assert!((0..5).any(|i| entry(&e, i) == want));
    assert!((0..4).all(|i| entry(&e, i).1 < entry(&e, i + 1).1), "sorted by base");

    e.sys("extra.dll", plain_dll());
    let a = m.load_dynamic(&mut e, &Request::Name("extra.dll".into()), Search::DEFAULT).unwrap();
    assert_eq!((size(&e), epoch(&e)), (6, 4));
    assert!((0..6).any(|i| entry(&e, i) == (0, a.base, m.get("extra.dll").unwrap().size as u32, 0)), "no .pdata");
    // A load that adds nothing and a release that frees nothing leave it
    // alone.
    let again = m.load_dynamic(&mut e, &Request::Name("extra.dll".into()), Search::DEFAULT).unwrap();
    assert_eq!(again.base, a.base);
    assert_eq!((size(&e), epoch(&e)), (6, 4), "nothing added: not rewritten");
    let (_, names) = m.release(a.base).unwrap();
    assert!(names.is_empty(), "one reference left");
    m.finish_unload(&mut e, &names);
    assert_eq!((size(&e), epoch(&e)), (6, 4), "nothing freed: not rewritten");
    let (_, names) = m.release(a.base).unwrap();
    m.finish_unload(&mut e, &names);
    assert_eq!((size(&e), epoch(&e)), (5, 6));
    assert!((0..5).all(|i| entry(&e, i).1 != a.base));
    // A failed load leaves the table as it was.
    e.app("broken.dll", vec![0x4D, 0x5A, 0, 0]);
    assert!(m.load_dynamic(&mut e, &Request::Name("broken.dll".into()), Search::DEFAULT).is_err());
    assert_eq!((size(&e), epoch(&e)), (5, 8), "rewritten, unchanged");
}

#[test]
fn modules_are_bounded() {
    let (mut e, mut m) = (env(), modules());
    for i in 0..MAX_MODULES {
        let name = format!("d{i}.dll");
        e.sys(&name, plain_dll());
        m.load_dll(&mut e, &name, "").unwrap();
    }
    e.sys("one-more.dll", plain_dll());
    let err = m.load_dll(&mut e, "one-more.dll", "").unwrap_err();
    assert_eq!(status_of(&err), NtStatus::INSUFFICIENT_RESOURCES);
}

#[test]
fn module_names_too_long_for_ldr_are_rejected_without_truncation() {
    let (mut e, mut m) = (env(), modules());
    let path = format!(r"Z:\{}\{}.dll", "a".repeat(200), "b".repeat(200));
    assert!(m.set_application_path(&path).is_err());
    let request = parse_request(&path).unwrap();
    let err = m.load_dynamic(&mut e, &request, Search::DEFAULT).unwrap_err();
    assert_eq!(status_of(&err), NtStatus::NAME_TOO_LONG);
    assert!(e.reads.is_empty());
    assert!(m.loaded().is_empty());
}

/// ntdll_min.dll (one export, `DllEntry`, at the start of `.text`, which
/// is also its entry point) with `.text`'s `VirtualSize` raised from 6 to
/// 0x20, so a whole export jump fits in its code.
fn signed_client_like() -> Vec<u8> {
    let mut b = fixture("ntdll_min.dll");
    let pe = u32_at(&b, 0x3C);
    let optional = u16::from_le_bytes([b[pe + 20], b[pe + 21]]) as usize;
    let text = pe + 24 + optional;
    assert_eq!(&b[text..text + 5], b".text");
    b[text + 8..text + 12].copy_from_slice(&0x20u32.to_le_bytes());
    b
}

#[test]
fn export_jumps_must_fit_in_code_and_not_overlap() {
    let bytes = signed_client_like();
    let image = pe::parse(&bytes).unwrap();
    assert_eq!(
        export_jump(0x1122_3344_5566_7788),
        [0xff, 0x25, 0, 0, 0, 0, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11]
    );
    assert_eq!(
        export_jump_sites(&image, vec![(0x1000, 7), (0x1000, 7)]),
        Ok(vec![(0x1000, 7)]),
        "one site named twice"
    );
    assert!(export_jump_sites(&image, vec![(0x1000, 7), (0x1000, 8)]).is_err(), "one RVA, two targets");
    assert!(export_jump_sites(&image, vec![(0x1000, 7), (0x100d, 8)]).is_err(), "13 bytes apart");
    assert_eq!(export_jump_sites(&image, vec![(0x100e, 8), (0x1000, 7)]), Ok(vec![(0x1000, 7), (0x100e, 8)]));
    assert!(export_jump_sites(&image, vec![(0x1013, 7)]).is_err(), "runs past .text's 0x20 bytes");
    assert!(export_jump_sites(&image, vec![(0x2000, 7)]).is_err(), ".rdata is not code");
}

/// D1181: an i386 image's exports get `jmp rel32`, five bytes, which reaches
/// everything a 32-bit process has.
#[test]
fn export_jumps_of_an_i386_image_are_relative() {
    let mut image = pe::parse(&signed_client_like()).unwrap();
    image.pe32plus = false;
    assert_eq!(export_jump_x86(0x1000_0000, 0x1000_0105), [0xe9, 0, 1, 0, 0]);
    assert_eq!(export_jump_x86(0x7000_0000, 0x1000_0005), [0xe9, 0, 0, 0, 0xa0], "backwards");
    assert_eq!(export_jump_x86(0x1000_0000, 0xf000_0005), [0xe9, 0, 0, 0, 0xe0], "over 2 GiB: wraps");
    assert_eq!(export_jump_sites(&image, vec![(0x1005, 8), (0x1000, 7)]), Ok(vec![(0x1000, 7), (0x1005, 8)]));
    assert!(export_jump_sites(&image, vec![(0x1000, 7), (0x1004, 8)]).is_err(), "4 bytes apart");
    assert_eq!(export_jump_sites(&image, vec![(0x101b, 7)]), Ok(vec![(0x101b, 7)]));
    assert!(export_jump_sites(&image, vec![(0x101c, 7)]).is_err(), "runs past .text's 0x20 bytes");
}

fn redirect(module: &str, target: &str) -> ExportRedirect {
    ExportRedirect { module: module.into(), target: target.into() }
}

#[test]
fn a_redirected_dll_is_mapped_without_running_it_and_jumps_to_its_target() {
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    e.app("sc.dll", signed_client_like());
    e.app("bridge.dll", signed_client_like());
    m.set_export_redirects(vec![redirect(r"C:\app\sc.dll", r"C:\app\bridge.dll")]);
    let l = m.load_dynamic(&mut e, &Request::Name("sc.dll".into()), Search::DEFAULT).unwrap();
    let bridge = m.get("bridge.dll").expect("the bridge loads under its own name").base;
    let client = m.get("sc.dll").unwrap();
    assert_eq!(client.base, l.base);
    assert!(client.tls.is_none() && client.tls_callbacks.is_none(), "no TLS");
    let steps: Vec<_> = l.steps.iter().map(|s| (s.name.as_str(), s.entry.is_some())).collect();
    assert_eq!(steps, [("bridge.dll", true), ("sc.dll", false)], "the bridge's DllMain runs, the client's never");
    let jump = e.vm.host().peek(l.base + 0x1000, EXPORT_JUMP_SIZE);
    assert_eq!(jump, export_jump(bridge + 0x1000), "DllEntry leads to the bridge's DllEntry");
    assert!(e.logs.iter().any(|s| s.contains("1 exports lead to bridge.dll (D790, D837)")), "{:?}", e.logs);

    // Without the redirect, the same image loads as any DLL.
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    e.app("sc.dll", signed_client_like());
    let l = m.load_dynamic(&mut e, &Request::Name("sc.dll".into()), Search::DEFAULT).unwrap();
    assert_eq!(l.steps.last().map(|s| s.entry), Some(Some(l.base + 0x1000)));
    assert_eq!(e.vm.host().peek(l.base + 0x1000, 6), signed_client_like()[0x400..0x406]);
}

#[test]
fn a_redirected_export_the_target_lacks_fails_closed() {
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    e.app("sc.dll", signed_client_like());
    e.app("bridge.dll", plain_dll());
    m.set_export_redirects(vec![redirect(r"C:\app\sc.dll", r"C:\app\bridge.dll")]);
    let l = m.load_dynamic(&mut e, &Request::Name("sc.dll".into()), Search::DEFAULT).unwrap();
    let jump = e.vm.host().peek(l.base + 0x1000, EXPORT_JUMP_SIZE);
    assert_eq!(jump[..6], [0xff, 0x25, 0, 0, 0, 0]);
    let to = u64::from_le_bytes(jump[6..].try_into().unwrap());
    let inside = |m: &LoadedModule| (m.base..m.base + 0x10000).contains(&to);
    assert!(!inside(m.get("sc.dll").unwrap()) && !inside(m.get("bridge.dll").unwrap()), "a thunk, not either image");
}

#[test]
fn a_redirected_dll_with_a_forwarded_export_is_refused() {
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    e.app("sc.dll", fixture("fixdll.dll"));
    e.app("bridge.dll", plain_dll());
    m.set_export_redirects(vec![redirect(r"C:\app\sc.dll", r"C:\app\bridge.dll")]);
    let err = m.load_dynamic(&mut e, &Request::Name("sc.dll".into()), Search::DEFAULT).unwrap_err();
    assert_eq!(status_of(&err), NtStatus::INVALID_IMAGE_FORMAT);
    assert!(m.get("sc.dll").is_none() && m.get("bridge.dll").is_none(), "the load is rolled back");
}

fn added(module: &str, name: &str, target: &str, export: &str) -> AddedExport {
    AddedExport { module: module.into(), name: name.into(), target: target.into(), export: export.into() }
}

/// D1610: a name lookup that misses answers with the added export's target,
/// which loads for it, once, and is to be initialized.
#[test]
fn an_added_export_answers_a_lookup_that_misses() {
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    e.app("bridge.dll", signed_client_like());
    m.set_added_exports(vec![
        added("FixDll.dll", "extra", r"C:\app\bridge.dll", "DllEntry"),
        added("fixdll.dll", "fix_add", r"C:\app\bridge.dll", "DllEntry"),
    ]);
    let load = |m: &mut Modules, e: &mut _, n: &str| m.load_dynamic(e, &Request::Name(n.into()), Search::DEFAULT);
    let fix = load(&mut m, &mut e, "fixdll.dll").unwrap().base;
    let name = |n: &str| Symbol::Name(n.into());

    // The module's own exports come first, and what is not in the table misses.
    let (own, _) = m.procedure(&mut e, fix, &name("fix_add")).unwrap();
    assert!((fix..fix + 0x10_0000).contains(&own));
    for other in ["Extra", "extra2", ""] {
        assert_eq!(m.procedure(&mut e, fix, &name(other)).unwrap_err(), NtStatus::ENTRYPOINT_NOT_FOUND, "{other:?}");
    }
    assert_eq!(m.procedure(&mut e, fix, &Symbol::Ordinal(0x7FFF)).unwrap_err(), NtStatus::ORDINAL_NOT_FOUND);
    assert!(m.get("bridge.dll").is_none(), "nothing loaded it yet");

    let (at, steps) = m.procedure(&mut e, fix, &name("extra")).unwrap();
    let bridge = m.get("bridge.dll").expect("loaded for the lookup").base;
    assert_eq!(at, bridge + 0x1000);
    assert_eq!(steps.iter().map(|s| (s.name.as_str(), s.entry)).collect::<Vec<_>>(), [("bridge.dll", Some(at))]);
    assert!(m.get("bridge.dll").unwrap().pinned);
    // Another module of the process does not have it.
    assert_eq!(m.procedure(&mut e, bridge, &name("extra")).unwrap_err(), NtStatus::ENTRYPOINT_NOT_FOUND);
    // Again: the same address, from the module that is there.
    assert_eq!(m.procedure(&mut e, fix, &name("extra")).unwrap().0, at);
}

/// D1610: a target that is not there or lacks the export leaves a plain,
/// logged miss, and what was loaded for it goes again.
#[test]
fn an_added_export_without_its_target_is_a_miss() {
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    e.app("bridge.dll", signed_client_like());
    m.set_added_exports(vec![
        added("fixdll.dll", "gone", r"C:\app\absent.dll", "DllEntry"),
        added("fixdll.dll", "other", r"C:\app\bridge.dll", "NoSuchExport"),
    ]);
    let fix = m.load_dynamic(&mut e, &Request::Name("fixdll.dll".into()), Search::DEFAULT).unwrap().base;
    for name in ["gone", "other"] {
        let r = m.procedure(&mut e, fix, &Symbol::Name(name.into()));
        assert_eq!(r.unwrap_err(), NtStatus::ENTRYPOINT_NOT_FOUND, "{name}");
        assert!(m.get("bridge.dll").is_none() && m.get("absent.dll").is_none());
        let told = e.logs.iter().filter(|l| l.contains(&format!("fixdll.dll!{name}: "))).count();
        assert_eq!(told, 1, "{:?}", e.logs);
    }
}

/// D957: `LOAD_WITH_ALTERED_SEARCH_PATH` (0x8, which kernelbase passes for
/// a path) searches the DLL's directory for its dependencies, in the
/// application directory's place, then System32; a search flag beside it
/// is that flag's order.
#[test]
fn the_altered_search_path_finds_dependencies_in_the_dlls_directory() {
    assert_eq!(Search::from_flags(0x8), Search::ALTERED);
    assert_eq!(Search::from_flags(0x8 | 0x800), Search::from_flags(0x800));
    let plug = r"\??\C:\work\plug\";
    let (mut e, mut m) = (env(), modules());
    m.end_process_start();
    e.sys("kernel32.dll", plain_dll());
    e.sys("kernelbase.dll", plain_dll());
    let fixdll = e.files.remove(&format!("{SYSTEM32}fixdll.dll")).unwrap();
    e.files.insert(format!("{plug}fixdll.dll"), fixdll);
    e.files.insert(format!("{plug}p.dll"), dll_importing_fixdll());
    let req = parse_request(r"C:\work\plug\p.dll").unwrap();
    let l = m.load_dynamic(&mut e, &req, Search::from_flags(0x8)).unwrap();
    assert_eq!(m.get("fixdll.dll").unwrap().path, r"C:\work\plug\fixdll.dll");
    assert_eq!(m.get("p.dll").unwrap().base, l.base);
}

/// D1064: a DLL mapped from its file is, byte for byte and page for page,
/// the one laid out in a buffer: headers, code, bound imports, relocated or
/// not.
#[test]
fn a_mapped_dll_is_the_copied_one() {
    // `taken`: something lies at the importing DLL's preferred base.
    let load = |overlay: bool, taken: bool| {
        let (mut e, mut m) = (env(), modules());
        e.overlay = overlay;
        e.sys("fixdll.dll", page_aligned(&fixture("fixdll.dll")));
        e.sys("kernel32.dll", page_aligned(&plain_dll()));
        e.sys("kernelbase.dll", page_aligned(&plain_dll()));
        let importer = page_aligned(&dll_importing_fixdll());
        let preferred = pe::parse(&importer).unwrap().preferred_base;
        if taken {
            e.vm.reserve(Some(preferred), 0x1000, MemType::Private, Protect::ReadWrite).unwrap();
        }
        e.app("p.dll", importer);
        let base = m.load_dll(&mut e, "p.dll", "").unwrap();
        assert_eq!(base != preferred, taken);
        let mut out = Vec::new();
        for name in ["p.dll", "fixdll.dll", "kernelbase.dll"] {
            let Some(l) = m.get(name) else { continue };
            let (base, end) = (l.base, l.base + l.size);
            let mut at = base;
            while at < end {
                let q = e.vm.query(at).unwrap();
                out.push((name, q, e.vm.host().prot(at), e.vm.host().peek(at, q.region_size as usize)));
                at += q.region_size;
            }
        }
        (out, e.vm.host().views.len())
    };
    for taken in [false, true] {
        let (copied, none) = load(false, taken);
        let (mapped, views) = load(true, taken);
        assert_eq!(none, 0);
        assert!(views > 4, "mapped from the files");
        assert_eq!(copied.len(), mapped.len());
        for (c, m) in copied.iter().zip(&mapped) {
            assert!(c == m, "{} at {:#x}", c.0, c.1.base);
        }
    }
}
