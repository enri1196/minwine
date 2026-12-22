//! The host-extension table and call (D837), over `VecMemory`.

use std::sync::Mutex;

use gateway::InProcessGateway;
use guest_mem::VecMemory;
use nt_abi::Limits;
use nt_layer::{NtLayer, Roots, Streams, SystemInfo, Vfs};

use super::*;

/// An extension that sums its block's bytes plus the operation, reads a
/// `u64` at the address its first eight bytes name for operation 2, and
/// refuses operation 9.
#[derive(Default)]
struct Sum(Mutex<Vec<u64>>);

impl Extension for Sum {
    fn call(&self, c: &Call<'_>) -> Result<u64, NtStatus> {
        self.0.lock().unwrap().push(c.operation);
        match c.operation {
            9 => Err(NtStatus::INVALID_PARAMETER_2),
            2 => {
                let at = u64::from_le_bytes(c.block.get(..8).ok_or(NtStatus::INVALID_PARAMETER)?.try_into().unwrap());
                c.mem.read_u64(at).map_err(|_| NtStatus::ACCESS_VIOLATION)
            }
            op => Ok(c.block.iter().map(|&b| u64::from(b)).sum::<u64>() + op),
        }
    }
}

/// No in-process gateway: every conversion says so.
const NO_PATHS: VfsPaths<'static> = VfsPaths::new(None);

const RESULT: u64 = 0x1000;
const DATA: u64 = 0x2000;

fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map(RESULT, 0x100);
    m.map(DATA, 0x100);
    m
}

fn table() -> (Table, Arc<Sum>) {
    let sum = Arc::new(Sum::default());
    let mut t = Table::default();
    t.insert(7, sum.clone());
    (t, sum)
}

#[test]
fn a_registered_extension_gets_the_call_and_its_result_is_written() {
    let (t, sum) = table();
    let m = mem();
    let s = call(Some(&t), &|_| {}, &m, &NO_PATHS, (7, 3, &[1, 2, 3]), GuestPtr::new(RESULT));
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(m.read_u64(RESULT).unwrap(), 9);
    assert_eq!(*sum.0.lock().unwrap(), [3]);
    // It reads guest memory through the call.
    m.write_u64(DATA, 0x1234).unwrap();
    let s = call(Some(&t), &|_| {}, &m, &NO_PATHS, (7, 2, &DATA.to_le_bytes()), GuestPtr::new(RESULT));
    assert_eq!((s, m.read_u64(RESULT).unwrap()), (NtStatus::SUCCESS, 0x1234));
}

#[test]
fn an_unregistered_id_is_not_implemented() {
    let (t, sum) = table();
    let m = mem();
    m.write_u64(RESULT, 0xAA).unwrap();
    for (table, id) in [(Some(&t), 8), (None, 7), (Some(&Table::default()), 7)] {
        assert_eq!(call(table, &|_| {}, &m, &NO_PATHS, (id, 0, &[]), GuestPtr::new(RESULT)), NtStatus::NOT_IMPLEMENTED);
    }
    assert_eq!(m.read_u64(RESULT).unwrap(), 0xAA, "the slot stays unwritten");
    assert!(sum.0.lock().unwrap().is_empty());
}

#[test]
fn failures_leave_the_slot_unwritten_and_never_crash() {
    let (t, _) = table();
    let m = mem();
    m.write_u64(RESULT, 0xAA).unwrap();
    // The extension's own status.
    assert_eq!(
        call(Some(&t), &|_| {}, &m, &NO_PATHS, (7, 9, &[]), GuestPtr::new(RESULT)),
        NtStatus::INVALID_PARAMETER_2
    );
    // A bad pointer inside the block is the extension's to refuse.
    let s = call(Some(&t), &|_| {}, &m, &NO_PATHS, (7, 2, &0xdead_0000u64.to_le_bytes()), GuestPtr::new(RESULT));
    assert_eq!(s, NtStatus::ACCESS_VIOLATION);
    assert_eq!(m.read_u64(RESULT).unwrap(), 0xAA);
    // An unwritable result slot.
    assert_eq!(
        call(Some(&t), &|_| {}, &m, &NO_PATHS, (7, 0, &[]), GuestPtr::new(0xdead_0000)),
        NtStatus::ACCESS_VIOLATION
    );
}

#[test]
fn a_table_is_built_from_ids_by_the_provider() {
    let provider = |id: u32| (id == 7).then(|| Arc::new(Sum::default()) as Arc<dyn Extension>);
    let lines = Mutex::new(Vec::new());
    let t = Table::from_ids(&[7, 5], &provider, &|l| lines.lock().unwrap().push(l.to_string()));
    assert_eq!(t.ids(), [7]);
    assert!(t.get(5).is_none() && t.get(7).is_some());
    assert_eq!(*lines.lock().unwrap(), ["host extension 5 is not provided by this embedder; its calls fail (D837)"]);
    assert_eq!(format!("{t:?}"), "Table { ids: [7] }");
    // A second insert under one id replaces the first.
    let mut t = t;
    t.insert(7, Arc::new(Sum::default()));
    assert_eq!(t.ids(), [7]);
}

/// A prefix and a library folder beside it, with a gateway over them.
fn with_drive(name: &str) -> (std::path::PathBuf, InProcessGateway) {
    let dir = std::env::temp_dir().join(format!("minwine-extension-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("c/Games/My Game")).unwrap();
    std::fs::create_dir_all(dir.join("library/common/Game")).unwrap();
    std::fs::write(dir.join("c/Games/My Game/Data.vdf"), b"x").unwrap();
    let dir = dir.canonicalize().unwrap();
    let vfs = Vfs::new(&Roots { drive_c: &dir.join("c"), system32: None, work: None }).unwrap();
    let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
    let nt = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
    (dir, InProcessGateway::new(nt, Arc::new(VecMemory::new()), Limits::default()))
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// D1043: an absolute DOS name becomes the host path it names, in the case
/// the host has; what is not there yet keeps its name.
#[test]
fn a_dos_name_becomes_the_host_path_it_names() {
    let (dir, gateway) = with_drive("in");
    let paths = VfsPaths::new(Some(&gateway));
    let host = |dos: &str| paths.host_path(&w(dos)).map(|p| String::from_utf8(p).unwrap());
    let c = dir.join("c").to_str().unwrap().to_string();
    let data = format!("{c}/Games/My Game/Data.vdf");
    for dos in [
        r"C:\Games\My Game\Data.vdf",
        r"c:\GAMES\my game\DATA.VDF",
        "C:/Games/My Game/Data.vdf",
        r"\\?\C:\Games\My Game\Data.vdf",
        r"\\.\C:\Games\My Game\Data.vdf",
        r"C:\Games\.\Other\..\My Game\Data.vdf",
    ] {
        assert_eq!(host(dos).as_ref(), Ok(&data), "{dos}");
    }
    // Through Z:, the host's root, wherever the file is.
    let z = format!("Z:{}", data.replace('/', "\\"));
    assert_eq!(host(&z).as_ref(), Ok(&data));
    // A download's target: the directory as the host has it, the new names
    // as given.
    assert_eq!(host(r"C:\games\my game\New.TMP"), Ok(format!("{c}/Games/My Game/New.TMP")));
    assert_eq!(host(r"C:\None\Sub\a"), Ok(format!("{c}/None/Sub/a")));
    assert_eq!(host("C:\\Games\\Caff\u{e8}"), Ok(format!("{c}/Games/Caff\u{e8}")));
    assert_eq!(host("C:\\"), Ok(c.clone()));
    assert_eq!(host("C:\\Games\\"), Ok(format!("{c}/Games")), "no separator at the end");
    // Not absolute, though the guest made it so.
    for bad in ["", "a.vdf", r"C:a.vdf", r"\a.vdf", "/a.vdf"] {
        assert_eq!(host(bad), Err(NtStatus::OBJECT_PATH_SYNTAX_BAD), "{bad}");
    }
    // Nothing behind the drive, or no drive.
    for bad in [r"Q:\a.vdf", r"\\server\share\a.vdf", r"\\?\UNC\server\share\a"] {
        assert_eq!(host(bad), Err(NtStatus::OBJECT_PATH_NOT_FOUND), "{bad}");
    }
    for device in [r"\\.\NUL", r"\\.\CON", r"\\?\NUL"] {
        assert_eq!(host(device), Err(NtStatus::OBJECT_TYPE_MISMATCH), "{device}");
    }
    assert_eq!(host(r"\\.\COM1"), Err(NtStatus::OBJECT_NAME_NOT_FOUND));
    // Names no Windows file has.
    for bad in [r"C:\a?.vdf", r"C:\a.vdf:stream", r"\\?\C:\a\..\b"] {
        assert_eq!(host(bad), Err(NtStatus::OBJECT_NAME_INVALID), "{bad}");
    }
    assert_eq!(paths.host_path(&[0x43, 0x3A, 0x5C, 0xD800]), Err(NtStatus::OBJECT_NAME_INVALID), "half a pair");
    assert_eq!(host(&format!("C:\\{}", "a\\".repeat(20_000))), Err(NtStatus::NAME_TOO_LONG));
    std::fs::remove_dir_all(dir).unwrap();
}

/// D1043: a host path becomes the DOS name the process's own modules have:
/// links resolved, `C:` inside the prefix and `Z:` outside, no separator at
/// the end.
#[test]
fn a_host_path_becomes_the_name_the_process_has_for_it() {
    let (dir, gateway) = with_drive("out");
    let paths = VfsPaths::new(Some(&gateway));
    let dos = |p: &std::path::Path| {
        String::from_utf16(&paths.dos_path(std::os::unix::ffi::OsStrExt::as_bytes(p.as_os_str())).unwrap()).unwrap()
    };
    let z = |p: &std::path::Path| format!("Z:{}", p.to_str().unwrap().replace('/', "\\"));
    let c = dir.join("c");
    let game = dir.join("library/common/Game");
    assert_eq!(dos(&c.join("Games/My Game/Data.vdf")), r"C:\Games\My Game\Data.vdf");
    assert_eq!(dos(&c), "C:\\");
    assert_eq!(dos(&game), z(&game), "a library outside the prefix");
    assert_eq!(dos(std::path::Path::new("/")), "Z:\\");
    assert_eq!(dos(&game.join("")), z(&game), "a separator at the end goes");
    // A link in the way, and `..` behind it: the folder it leads to, not the
    // text without its last name.
    std::os::unix::fs::symlink(&game, dir.join("link")).unwrap();
    std::os::unix::fs::symlink(&game, c.join("link")).unwrap();
    assert_eq!(dos(&dir.join("link")), z(&game));
    assert_eq!(dos(&c.join("link")), z(&game), "a library linked into the prefix");
    assert_eq!(dos(&dir.join("link/../Game")), z(&game));
    // What is not there keeps its name below what is.
    assert_eq!(dos(&dir.join("link/../Other/x.png")), z(&dir.join("library/common/Other/x.png")));
    assert_eq!(dos(&dir.join("none/a/../b")), z(&dir.join("none/b")));
    assert_eq!(dos(&c.join("Games/none")), r"C:\Games\none");
    // And back.
    assert_eq!(paths.host_path(&w(&dos(&game))), Ok(game.to_str().unwrap().as_bytes().to_vec()));
    for bad in [&b""[..], b"a/b", b"C:\\a"] {
        assert_eq!(paths.dos_path(bad), Err(NtStatus::OBJECT_PATH_SYNTAX_BAD));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// D1043: an extension that asks for a name does not leave the NT layer
/// locked, and without a gateway it is told so.
#[test]
fn an_extension_converts_names_with_no_lock_held_after() {
    struct Names<'a>(&'a InProcessGateway);
    impl Extension for Names<'_> {
        fn call(&self, c: &Call<'_>) -> Result<u64, NtStatus> {
            let host = c.paths.host_path(&w(r"C:\Games"))?;
            // Another thread reaches the NT layer while this call goes on.
            std::thread::scope(|s| s.spawn(|| self.0.with_nt_layer(|_| ())).join()).unwrap();
            Ok(host.len() as u64)
        }
    }
    let (dir, gateway) = with_drive("lock");
    let m = mem();
    let e = Names(&gateway);
    let run = |paths: &dyn PathMap| e.call(&Call { operation: 0, block: &[], mem: &m, paths, log: &|_| {} });
    assert_eq!(run(&VfsPaths::new(Some(&gateway))), Ok(dir.join("c/Games").as_os_str().len() as u64));
    assert_eq!(run(&NO_PATHS), Err(NtStatus::NOT_SUPPORTED));
    assert_eq!(NO_PATHS.dos_path(b"/"), Err(NtStatus::NOT_SUPPORTED));
    std::fs::remove_dir_all(dir).unwrap();
}
