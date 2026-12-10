use std::cell::RefCell;
use std::collections::HashMap;

use super::*;

/// A client whose objects are numbers: `CreateInterface` and the
/// `GetISteam*` methods answer 0x1000 + a counter, each call is recorded.
#[derive(Default)]
struct FakeHost {
    fail: bool,
    opened: RefCell<Vec<Option<u32>>>,
    calls: RefCell<Vec<(u64, u16, Vec<u64>)>>,
    rax: RefCell<u64>,
    next: RefCell<u64>,
}

impl Host for FakeHost {
    fn open(&self, app_id: Option<u32>) -> Result<(), String> {
        self.opened.borrow_mut().push(app_id);
        if self.fail { Err("no library".into()) } else { Ok(()) }
    }
    fn create_interface(&self, _version: &CString) -> u64 {
        *self.next.borrow_mut() += 1;
        0x1000 + *self.next.borrow()
    }
    fn is_known_interface(&self, version: &CString) -> bool {
        version.as_bytes().starts_with(b"Steam")
    }
    fn release_thread_local_memory(&self, _thread_exit: bool) {}
    fn notify_missing_interface(&self, _pipe: i32, _version: &CString) {}
    fn call(&self, _name: &'static str, object: u64, slot: u16, args: &[u64]) -> u64 {
        self.calls.borrow_mut().push((object, slot, args.to_vec()));
        *self.rax.borrow()
    }
    fn callback_registered_fn(&self) -> u64 {
        0xC0DE
    }
}

/// Guest memory: strings at fixed addresses.
#[derive(Default)]
struct FakeMem(HashMap<u64, u8>);

impl FakeMem {
    fn put(&mut self, addr: u64, s: &[u8]) {
        for (i, &b) in s.iter().enumerate() {
            self.0.insert(addr + i as u64, b);
        }
    }
}

impl Memory for FakeMem {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = *self.0.get(&(addr + i as u64)).ok_or(Fault)?;
        }
        Ok(())
    }
}

const CLIENT: u64 = 0x100;
const USER: u64 = 0x200;
const UNKNOWN: u64 = 0x300;
const UNTERMINATED: u64 = 0x400;

fn mem() -> FakeMem {
    let mut m = FakeMem::default();
    m.put(CLIENT, b"SteamClient023\0");
    m.put(USER, b"SteamUser023\0");
    m.put(UNKNOWN, b"SteamFriends017\0");
    m.put(UNTERMINATED, &[b'x'; 80]);
    m
}

fn block(args: &[u64]) -> [u64; BLOCK_SLOTS] {
    let mut b = [0; BLOCK_SLOTS];
    b[..args.len()].copy_from_slice(args);
    b
}

struct Run {
    e: Engine,
    h: FakeHost,
    m: FakeMem,
    lines: RefCell<Vec<String>>,
}

impl Run {
    fn new() -> Run {
        Run { e: Engine::new(), h: FakeHost::default(), m: mem(), lines: RefCell::new(Vec::new()) }
    }
    fn call(&self, op: u64, args: &[u64]) -> Result<u64, CallError> {
        let log = |l: &str| self.lines.borrow_mut().push(l.to_string());
        self.e.call(&self.h, &self.m, &log, op, &block(args))
    }
}

#[test]
fn nothing_runs_before_init() {
    let r = Run::new();
    assert_eq!(r.call(op::CREATE_INTERFACE, &[CLIENT]), Err(CallError::NotLoaded));
    assert_eq!(r.call(op::IS_KNOWN_INTERFACE, &[CLIENT]), Err(CallError::NotLoaded));
    assert_eq!(r.call(op::RELEASE_THREAD_LOCAL_MEMORY, &[1]), Ok(0), "nothing to release");
    assert_eq!(r.call(op::METHOD, &[object::encode(1, 0), 0]), Err(CallError::UnknownObject));
}

#[test]
fn init_loads_once_with_the_first_app_id() {
    let r = Run::new();
    assert_eq!(r.call(op::INIT, &[1, 480]), Ok(1));
    assert_eq!(r.call(op::INIT, &[1, 480]), Ok(1));
    assert_eq!(r.call(op::INIT, &[0, 0]), Ok(1));
    assert_eq!(*r.h.opened.borrow(), vec![Some(480)]);
    assert_eq!(r.lines.borrow().len(), 1, "the ignored second ID is reported once");
    let f = Run { h: FakeHost { fail: true, ..FakeHost::default() }, ..Run::new() };
    assert_eq!(f.call(op::INIT, &[0, 0]), Err(CallError::NotLoaded));
    assert_eq!(f.call(op::INIT, &[0, 0]), Err(CallError::NotLoaded), "not retried");
    assert_eq!(f.h.opened.borrow().len(), 1);
    assert!(f.lines.borrow()[0].contains("no library"));
}

#[test]
fn interfaces_are_kept_by_number_and_version() {
    let r = Run::new();
    r.call(op::INIT, &[1, 480]).unwrap();
    let client = r.call(op::CREATE_INTERFACE, &[CLIENT]).unwrap();
    let ci = steam::interface_index(b"SteamClient023").unwrap();
    assert_eq!(object::decode(client), Some((ci, 0)));
    // A version the description lacks: NULL without asking the client.
    assert_eq!(r.call(op::CREATE_INTERFACE, &[UNKNOWN]), Ok(0));
    assert_eq!(*r.h.next.borrow(), 1);
    assert!(r.lines.borrow()[0].contains("SteamFriends017 is not bridged"));
    assert_eq!(r.call(op::CREATE_INTERFACE, &[UNTERMINATED]), Err(CallError::Fault));
    assert_eq!(r.call(op::CREATE_INTERFACE, &[0xdead]), Err(CallError::Fault));
    // GetISteamUser(user, pipe, "SteamUser023"): forwarded, then wrapped.
    *r.h.rax.borrow_mut() = 0x7000;
    let user = r.call(op::METHOD, &[client, 5, 1, 2, USER]).unwrap();
    let ui = steam::interface_index(b"SteamUser023").unwrap();
    assert_eq!(object::decode(user), Some((ui, 1)));
    assert_eq!(r.h.calls.borrow().last().unwrap(), &(0x1001, 5, vec![1, 2, USER]));
    // The same pointer again is the same object.
    assert_eq!(r.call(op::METHOD, &[client, 12, 1, 2, USER]), Ok(user));
    // An unbridged version is not asked for.
    let calls = r.h.calls.borrow().len();
    assert_eq!(r.call(op::METHOD, &[client, 8, 1, 2, UNKNOWN]), Ok(0));
    assert_eq!(r.h.calls.borrow().len(), calls);
    // NULL from the client is NULL.
    *r.h.rax.borrow_mut() = 0;
    assert_eq!(r.call(op::METHOD, &[client, 5, 1, 2, USER]), Ok(0));
}

#[test]
fn methods_follow_the_table() {
    let r = Run::new();
    r.call(op::INIT, &[1, 480]).unwrap();
    let client = r.call(op::CREATE_INTERFACE, &[CLIENT]).unwrap();
    // CreateSteamPipe returns an int: the high half of rax is dropped.
    *r.h.rax.borrow_mut() = 0xFFFF_FFFF_0000_0001;
    assert_eq!(r.call(op::METHOD, &[client, 0]), Ok(1));
    // BReleaseSteamPipe returns a bool: al only.
    *r.h.rax.borrow_mut() = 0x1234_5600;
    assert_eq!(r.call(op::METHOD, &[client, 1, 1]), Ok(0));
    *r.h.rax.borrow_mut() = 0x0000_0101;
    assert_eq!(r.call(op::METHOD, &[client, 1, 1]), Ok(1));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![1], "one argument after this");
    // ReleaseUser is void.
    assert_eq!(r.call(op::METHOD, &[client, 4, 1, 2]), Ok(0));
    // The callback check passes the host's function, never the guest's.
    assert_eq!(r.call(op::METHOD, &[client, 30, 0x1_4000_3c40]), Ok(0));
    assert_eq!(r.h.calls.borrow().last().unwrap(), &(0x1001, 30, vec![0xC0DE]));
    // The warning hook is refused, once reported.
    let calls = r.h.calls.borrow().len();
    assert_eq!(r.call(op::METHOD, &[client, 21, 0x1234]), Ok(0));
    assert_eq!(r.call(op::METHOD, &[client, 21, 0x1234]), Ok(0));
    assert_eq!(r.h.calls.borrow().len(), calls);
    assert_eq!(r.lines.borrow().iter().filter(|l| l.contains("SetWarningMessageHook")).count(), 1);
    // Anonymous, unbridged and out-of-range slots never reach the client.
    assert_eq!(r.call(op::METHOD, &[client, 19]), Err(CallError::NotBridged));
    assert_eq!(r.call(op::METHOD, &[client, 7, 0, 0]), Err(CallError::NotBridged));
    assert_eq!(r.call(op::METHOD, &[client, 99]), Err(CallError::NotBridged));
    assert_eq!(r.call(op::METHOD, &[client, 1 << 20]), Err(CallError::NotBridged));
    assert_eq!(r.h.calls.borrow().len(), calls);
}

#[test]
fn objects_must_be_the_engines() {
    let r = Run::new();
    r.call(op::INIT, &[1, 480]).unwrap();
    let client = r.call(op::CREATE_INTERFACE, &[CLIENT]).unwrap();
    let (i, n) = object::decode(client).unwrap();
    assert_eq!(r.call(op::METHOD, &[object::encode(i, n + 1), 0]), Err(CallError::UnknownObject));
    assert_eq!(r.call(op::METHOD, &[object::encode(i + 1, n), 0]), Err(CallError::UnknownObject));
    assert_eq!(r.call(op::METHOD, &[0, 0]), Err(CallError::UnknownObject));
    assert_eq!(r.call(op::COUNT, &[]), Err(CallError::NotBridged));
}

#[test]
fn the_steam_id_and_app_id_pass_through() {
    let r = Run::new();
    r.call(op::INIT, &[1, 480]).unwrap();
    let client = r.call(op::CREATE_INTERFACE, &[CLIENT]).unwrap();
    *r.h.rax.borrow_mut() = 0x9000;
    let user = r.call(op::METHOD, &[client, 5, 1, 1, USER]).unwrap();
    // GetSteamID: Linux returns the class in rax; the guest writes it.
    *r.h.rax.borrow_mut() = 0x0110_0001_0000_0042;
    assert_eq!(r.call(op::METHOD, &[user, 2]), Ok(0x0110_0001_0000_0042));
    assert_eq!(r.h.calls.borrow().last().unwrap(), &(0x9000, 2, vec![]));
    assert_eq!(r.call(op::IS_KNOWN_INTERFACE, &[UNKNOWN]), Ok(1), "the client's answer, not the table's");
}

#[test]
fn pid_files_and_library_paths() {
    assert_eq!(parse_pid("1462489\n"), Some(1_462_489));
    assert_eq!(parse_pid(" 12 "), Some(12));
    assert_eq!(parse_pid("0"), None);
    assert_eq!(parse_pid("-5"), None);
    assert_eq!(parse_pid("x"), None);
    let home = Path::new("/home/u");
    assert_eq!(
        library_candidates(Some(Path::new("/s")), Some(home)),
        vec![PathBuf::from("/s/linux64/steamclient.so"), PathBuf::from("/home/u/.steam/sdk64/steamclient.so")]
    );
    assert_eq!(library_candidates(Some(Path::new("rel")), None), Vec::<PathBuf>::new());
}

#[test]
fn discovery_needs_the_steam_root() {
    let base = std::env::temp_dir().join(format!("minwine-steam-discover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join(".steam/root")).unwrap();
    assert_eq!(discover(&base), None, "no pid file");
    // This test process is live, but its executable is not under the root.
    std::fs::write(base.join(".steam/steam.pid"), std::process::id().to_string()).unwrap();
    assert_eq!(discover(&base), None);
    // With the root at the test executable's directory, it is found.
    let exe = std::fs::read_link("/proc/self/exe").unwrap();
    std::fs::remove_dir(base.join(".steam/root")).unwrap();
    std::os::unix::fs::symlink(exe.parent().unwrap(), base.join(".steam/root")).unwrap();
    assert_eq!(discover(&base), Some(std::process::id() as i32));
    std::fs::remove_dir_all(base).unwrap();
}
