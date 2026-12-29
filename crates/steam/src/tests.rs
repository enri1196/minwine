use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use nt_types::NtStatus;

use super::*;
use steam_abi::{Field, client_call};

/// A client whose objects are numbers: `CreateInterface` and the
/// `GetISteam*` methods answer 0x1000 + a counter, each call is recorded.
#[derive(Default)]
struct FakeHost {
    fail: bool,
    opened: RefCell<Vec<Option<u32>>>,
    calls: RefCell<Vec<(u64, u16, Vec<u64>)>>,
    rax: RefCell<u64>,
    next: RefCell<u64>,
    /// Callbacks `get_callback` hands out, with their Linux bytes.
    callbacks: RefCell<Vec<(RawCallback, Vec<u8>)>>,
    /// D1054: the pipe of each callback, by its `param`, for a client with more
    /// than one: the client numbers the users of each pipe from 1, so the user
    /// says nothing. A callback that is not here is any pipe's.
    pipes: RefCell<HashMap<u64, i32>>,
    freed: RefCell<Vec<i32>>,
    /// What `get_api_call_result` writes into a host buffer, and the
    /// targets it was given (`None` for a host buffer).
    result: Vec<u8>,
    results: RefCell<Vec<Option<(u64, i32)>>>,
    /// D1041: which entry point each was asked at, with the call, the
    /// expected id and the failed pointer; and whether the client has no
    /// result to give.
    asked: RefCell<Vec<(ResultFrom, u64, i32, u64)>>,
    no_result: bool,
    /// The client's calls for the guest, and how many were dropped (D1044).
    queued: RefCell<Vec<QueuedCall>>,
    dropped: RefCell<Dropped>,
    /// Names `restore_environment` reports once, as if the client had
    /// changed them; and how often it was asked.
    changed_env: RefCell<Vec<String>>,
    env_checks: RefCell<u32>,
    /// Whether the Linux client runs, for CLIENT (D837).
    running: bool,
    /// D915: the response objects made (kind, guest object), the ones
    /// released, and whether no more can be made.
    responders: RefCell<Vec<(Responder, u64)>>,
    released: RefCell<Vec<u64>>,
    responders_full: bool,
    /// D1042: the calls by register class, and what they leave in `xmm0`.
    by_class: RefCell<Vec<ByClass>>,
    xmm0: RefCell<u64>,
    /// D1043: an object with a vtable of test functions; a call goes to it
    /// as the real host makes it, `CreateInterface` gives it.
    real: Option<u64>,
    /// D1052: the struct sizes of the networking callback functions given out,
    /// and whether there are no more.
    net_sizes: RefCell<Vec<u16>>,
    net_full: Cell<bool>,
    /// D1053: the message functions called, and the buffers' sizes.
    messages: RefCell<Vec<(u64, u64)>>,
    buffers: RefCell<Vec<usize>>,
    no_memory: Cell<bool>,
    /// D1057: what the host's function was told of the game's handlers.
    handled: RefCell<Vec<u64>>,
    /// D1180: the client's own memory, which the guest's does not reach.
    theirs: FakeMem,
    /// D1183: what another thread does while the next method runs.
    meanwhile: RefCell<Option<Box<dyn FnOnce()>>>,
}

impl FakeHost {
    /// The place of the first callback for `pipe`.
    fn first_of(&self, pipe: i32) -> Option<usize> {
        let pipes = self.pipes.borrow();
        self.callbacks.borrow().iter().position(|(raw, _)| pipes.get(&raw.param).is_none_or(|p| *p == pipe))
    }
}

/// One call by register class: the object, the slot, the integers, the
/// floats, the stack words, and where the result is ("memory" with its size).
type ByClass = (u64, u16, Vec<u64>, Vec<u64>, Vec<u64>, String);

impl Host for FakeHost {
    fn open(&self, app_id: Option<u32>) -> Result<(), String> {
        self.opened.borrow_mut().push(app_id);
        if self.fail { Err("no library".into()) } else { Ok(()) }
    }
    fn create_interface(&self, _version: &CString) -> u64 {
        *self.next.borrow_mut() += 1;
        self.real.unwrap_or(0x1000 + *self.next.borrow())
    }
    fn is_known_interface(&self, version: &CString) -> bool {
        version.as_bytes().starts_with(b"Steam")
    }
    fn release_thread_local_memory(&self, _thread_exit: bool) {}
    fn notify_missing_interface(&self, _pipe: i32, _version: &CString) {}
    fn call(&self, name: &'static str, object: u64, slot: u16, args: &[u64]) -> u64 {
        self.calls.borrow_mut().push((object, slot, args.to_vec()));
        if self.real == Some(object) {
            return crate::host::SysHost.call(name, object, slot, args);
        }
        let meanwhile = self.meanwhile.borrow_mut().take();
        if let Some(f) = meanwhile {
            f();
        }
        *self.rax.borrow()
    }
    fn call_wide(&self, name: &'static str, object: u64, slot: u16, args: &[u64]) -> u128 {
        if self.real == Some(object) {
            return crate::host::SysHost.call_wide(name, object, slot, args);
        }
        u128::from(self.call(name, object, slot, args))
    }
    fn call_sret(&self, name: &'static str, object: u64, slot: u16, out: &mut [u8], args: &[u64]) {
        if self.real == Some(object) {
            return crate::host::SysHost.call_sret(name, object, slot, out, args);
        }
        self.call(name, object, slot, args);
        out.fill(0);
    }
    fn string(&self, text: u64, max: usize) -> Vec<u8> {
        crate::host::SysHost.string(text, max)
    }
    fn call_by_class(
        &self,
        _name: &'static str,
        object: u64,
        slot: u16,
        args: SysvArgs<'_>,
        returns: Returns<'_>,
    ) -> u128 {
        let rax = u128::from(*self.rax.borrow());
        let (place, result) = match returns {
            Returns::Rax => ("rax".into(), rax),
            Returns::RaxRdx => ("rax:rdx".into(), rax | 0xD << 64),
            Returns::Xmm0 => ("xmm0".into(), u128::from(*self.xmm0.borrow())),
            Returns::Memory(out) => {
                out.fill(0x5A);
                (format!("memory {}", out.len()), 0)
            }
        };
        let (ints, floats, stack) = (args.ints.to_vec(), args.floats.to_vec(), args.stack.to_vec());
        self.by_class.borrow_mut().push((object, slot, ints, floats, stack, place));
        result
    }
    fn callback_registered_fn(&self) -> u64 {
        0xC0DE
    }
    fn set_handled(&self, bits: u64) {
        self.handled.borrow_mut().push(bits);
    }
    fn get_callback(&self, pipe: i32) -> Option<RawCallback> {
        self.first_of(pipe).map(|n| self.callbacks.borrow()[n].0)
    }
    fn payload(&self, param: u64, size: i32) -> Vec<u8> {
        let c = self.callbacks.borrow();
        let (raw, bytes) = c.iter().find(|(raw, _)| raw.param == param).expect("a callback is out");
        assert_eq!((raw.param, raw.size), (param, size));
        bytes.clone()
    }
    fn read_client(&self, from: u64, to: &mut [u8]) -> bool {
        self.theirs.read(from, to).is_ok()
    }
    fn write_client(&self, to: u64, from: &[u8]) -> bool {
        self.theirs.write(to, from).is_ok()
    }
    fn free_last_callback(&self, pipe: i32) -> bool {
        self.freed.borrow_mut().push(pipe);
        if let Some(n) = self.first_of(pipe) {
            self.callbacks.borrow_mut().remove(n);
        }
        true
    }
    fn get_api_call_result(&self, from: ResultFrom, call: u64, out: Out<'_>, expected: i32, failed: u64) -> bool {
        self.asked.borrow_mut().push((from, call, expected, failed));
        match out {
            Out::Guest { addr, size } => self.results.borrow_mut().push(Some((addr, size))),
            Out::Host(buf) => {
                assert_eq!(buf.as_ptr() as usize % 8, 0, "8-byte aligned");
                buf.copy_from_slice(&self.result);
                self.results.borrow_mut().push(None);
            }
        }
        !self.no_result
    }
    fn warning_hook_fn(&self, k: usize) -> Option<u64> {
        (k < 4).then_some(0x4000 + k as u64)
    }
    fn action_event_fn(&self) -> u64 {
        0x5000
    }
    fn net_debug_fn(&self) -> u64 {
        0x5100
    }
    fn net_callback_fn(&self, n: usize, size: u16) -> Option<u64> {
        assert_eq!(n, self.net_sizes.borrow().len(), "the next number");
        (!self.net_full.get()).then(|| {
            self.net_sizes.borrow_mut().push(size);
            0x6000 + n as u64
        })
    }
    fn message_function(&self, function: u64, message: u64) {
        self.messages.borrow_mut().push((function, message));
    }
    fn message_buffer(&self, size: usize) -> Option<(u64, u64)> {
        self.buffers.borrow_mut().push(size);
        (!self.no_memory.get()).then_some((0x7100, 0x7200))
    }
    fn next_call(&self, kinds: u64) -> (Option<QueuedCall>, Dropped) {
        let mut q = self.queued.borrow_mut();
        let i = q.iter().position(|c| kinds == 0 || kinds & client_call::of(c.kind) != 0);
        (i.map(|i| q.remove(i)), std::mem::take(&mut *self.dropped.borrow_mut()))
    }
    fn restore_environment(&self) -> Vec<String> {
        *self.env_checks.borrow_mut() += 1;
        std::mem::take(&mut *self.changed_env.borrow_mut())
    }
    fn client_running(&self) -> bool {
        self.running
    }
    fn new_responder(&self, kind: Responder, guest: u64) -> Option<(u64, u64)> {
        if self.responders_full {
            return None;
        }
        let mut r = self.responders.borrow_mut();
        r.push((kind, guest));
        let id = r.len() as u64;
        Some((id, 0xF000 + id))
    }
    fn release_responder(&self, id: u64) {
        self.released.borrow_mut().push(id);
    }
}

/// Guest memory: strings at fixed addresses; writes land beside them.
#[derive(Default)]
struct FakeMem(RefCell<HashMap<u64, u8>>);

impl FakeMem {
    fn put(&mut self, addr: u64, s: &[u8]) {
        for (i, &b) in s.iter().enumerate() {
            self.0.get_mut().insert(addr + i as u64, b);
        }
    }

    fn get(&self, addr: u64, n: usize) -> Vec<u8> {
        let mut v = vec![0; n];
        self.read(addr, &mut v).unwrap();
        v
    }
}

/// Writes below this address fault.
const WRITABLE: u64 = 0x10_0000;

impl Memory for FakeMem {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        let m = self.0.borrow();
        for (i, b) in buf.iter_mut().enumerate() {
            *b = *m.get(&(addr + i as u64)).ok_or(Fault)?;
        }
        Ok(())
    }
    fn write(&self, addr: u64, buf: &[u8]) -> Result<(), Fault> {
        if addr < WRITABLE {
            return Err(Fault);
        }
        let mut m = self.0.borrow_mut();
        for (i, &b) in buf.iter().enumerate() {
            m.insert(addr + i as u64, b);
        }
        Ok(())
    }
}

/// A `C:` at `/c` and a `Z:` at `/`; `/none` has no DOS name. It checks that
/// the engine holds no lock while a name is converted (D1043).
struct FakePaths<'a> {
    engine: &'a Engine,
    asked: &'a RefCell<Vec<String>>,
}

impl PathMap for FakePaths<'_> {
    fn host_path(&self, dos: &[u16]) -> Result<Vec<u8>, NtStatus> {
        assert!(self.engine.state.try_lock().is_ok(), "no engine lock");
        let dos = String::from_utf16_lossy(dos);
        self.asked.borrow_mut().push(dos.clone());
        let host = match dos.split_at_checked(3) {
            Some(("C:\\", rest)) => format!("/c/{rest}"),
            Some(("Z:\\", rest)) => format!("/{rest}"),
            _ => return Err(NtStatus::OBJECT_PATH_NOT_FOUND),
        };
        Ok(host.replace('\\', "/").into_bytes())
    }
    fn dos_path(&self, host: &[u8]) -> Result<Vec<u16>, NtStatus> {
        assert!(self.engine.state.try_lock().is_ok(), "no engine lock");
        let host = std::str::from_utf8(host).unwrap();
        self.asked.borrow_mut().push(host.to_string());
        let dos = match host.strip_prefix("/c/") {
            Some(rest) => format!("C:/{rest}"),
            None if host.starts_with("/none") => return Err(NtStatus::ACCESS_DENIED),
            None => format!("Z:{host}"),
        };
        Ok(dos.replace('/', "\\").encode_utf16().collect())
    }
}

const CLIENT: u64 = 0x100;
const USER: u64 = 0x200;
const UNKNOWN: u64 = 0x300;
const UNTERMINATED: u64 = 0x400;
const UTILS: u64 = 0x700;
const OUT: u64 = 0x20_0000;

fn mem() -> FakeMem {
    let mut m = FakeMem::default();
    m.put(CLIENT, b"SteamClient023\0");
    m.put(USER, b"SteamUser023\0");
    m.put(UNKNOWN, b"SteamFriends999\0");
    m.put(UNTERMINATED, &[b'x'; 80]);
    m.put(UTILS, b"SteamUtils010\0");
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
    /// The names converted, both ways (D1043).
    paths: RefCell<Vec<String>>,
}

impl Run {
    fn new() -> Run {
        Run {
            e: Engine::new(),
            h: FakeHost::default(),
            m: mem(),
            lines: RefCell::new(Vec::new()),
            paths: RefCell::new(Vec::new()),
        }
    }
    fn call(&self, op: u64, args: &[u64]) -> Result<u64, CallError> {
        let log = |l: &str| self.lines.borrow_mut().push(l.to_string());
        let paths = FakePaths { engine: &self.e, asked: &self.paths };
        self.e.call(&self.h, &self.m, &paths, &log, op, &block(args))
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

/// D804: after every call, loading included, the engine has the host put
/// back the environment the client changed, and names each variable once,
/// the names of one call in one line (D851).
#[test]
fn the_clients_environment_changes_are_put_back_after_each_call() {
    let r = Run::new();
    *r.h.changed_env.borrow_mut() = vec!["STEAM_FOSSILIZE_DUMP_PATH".into(), "MESA_SHADER_CACHE_DIR".into()];
    assert_eq!(r.call(op::INIT, &[1, 480]), Ok(1));
    assert_eq!(*r.h.env_checks.borrow(), 1);
    assert_eq!(
        *r.lines.borrow(),
        ["steam: the client changed the host environment's STEAM_FOSSILIZE_DUMP_PATH, \
             MESA_SHADER_CACHE_DIR; put back (D804)"]
    );
    assert!(r.call(op::CREATE_INTERFACE, &[CLIENT]).unwrap() != 0);
    *r.h.changed_env.borrow_mut() = vec!["STEAM_FOSSILIZE_DUMP_PATH".into()];
    let _ = r.call(op::IS_KNOWN_INTERFACE, &[CLIENT]);
    assert_eq!(*r.h.env_checks.borrow(), 3);
    assert_eq!(r.lines.borrow().len(), 1, "a name is reported once");
    // Only the names not reported before are named.
    *r.h.changed_env.borrow_mut() = vec!["MESA_SHADER_CACHE_DIR".into(), "DXVK_STATE_CACHE_PATH".into()];
    let _ = r.call(op::IS_KNOWN_INTERFACE, &[CLIENT]);
    assert_eq!(
        r.lines.borrow()[1],
        "steam: the client changed the host environment's DXVK_STATE_CACHE_PATH; put back (D804)"
    );
    assert_eq!(r.lines.borrow().len(), 2);
}

/// D851: many names go in as few lines as fit the `MinwineLog` bound, each
/// whole, in order.
#[test]
fn environment_notices_fold_into_lines_within_the_log_bound() {
    assert!(env_notices(&[]).is_empty());
    let names: Vec<String> = (0..45).map(|i| format!("AMD_VK_PIPELINE_CACHE_VARIABLE_{i:02}")).collect();
    let lines = env_notices(&names);
    assert!(lines.len() > 1 && lines.len() < 6, "{}", lines.len());
    let mut back = Vec::new();
    for l in &lines {
        assert!(l.len() <= MAX_NOTICE, "{l}");
        let list = l
            .strip_prefix("steam: the client changed the host environment's ")
            .and_then(|l| l.strip_suffix("; put back (D804)"))
            .unwrap();
        back.extend(list.split(", ").map(String::from));
    }
    assert_eq!(back, names);
    // A name longer than a line gets a line of its own.
    let long = "X".repeat(600);
    let lines = env_notices(&["A".into(), long.clone(), "B".into()]);
    assert_eq!(lines.len(), 3);
    assert!(lines[1].contains(&long));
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
    assert!(r.lines.borrow()[0].contains("SteamFriends999 is not bridged"));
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
    let mut r = Run::new();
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
    // NULL is the client's "nothing is registered" (D1057).
    assert_eq!(r.call(op::METHOD, &[client, 30, 0]), Ok(0));
    assert_eq!(r.h.calls.borrow().last().unwrap(), &(0x1001, 30, vec![0]));
    // The warning hook gets a host function, never the guest's.
    assert_eq!(r.call(op::METHOD, &[client, 21, 0x1234]), Ok(0));
    assert_eq!(r.h.calls.borrow().last().unwrap(), &(0x1001, 21, vec![0x4000]));
    let calls = r.h.calls.borrow().len();
    // Unbridged, anonymous and out-of-range slots never reach the client.
    let user = r.call(op::CREATE_INTERFACE, &[USER]).unwrap();
    assert_eq!(r.call(op::METHOD, &[user, 33]), Err(CallError::NotBridged), "past its vtable");
    r.m.put(0xD40, b"SteamUtils011\0");
    let utils = r.call(op::CREATE_INTERFACE, &[0xD40]).unwrap();
    assert_eq!(r.call(op::METHOD, &[utils, 39]), Err(CallError::NotBridged), "IsRunningUnderProton");
    r.m.put(0xD00, b"SteamUser019\0");
    let older = r.call(op::CREATE_INTERFACE, &[0xD00]).unwrap();
    assert_eq!(r.call(op::METHOD, &[older, 29]), Err(CallError::NotBridged), "past its vtable's end");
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
fn a_command_lines_first_word_is_its_path() {
    assert_eq!(command_path(b"/s/steamrt64/steam\0-silent\0"), Some(PathBuf::from("/s/steamrt64/steam")));
    assert_eq!(command_path(b"steam\0-silent\0"), None, "not absolute");
    assert_eq!(command_path(b""), None);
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

/// An initialized run with the client and utils objects.
fn with_utils() -> (Run, u64, u64) {
    let r = Run::new();
    r.call(op::INIT, &[1, 480]).unwrap();
    let client = r.call(op::CREATE_INTERFACE, &[CLIENT]).unwrap();
    *r.h.rax.borrow_mut() = 0x8000;
    let utils = r.call(op::METHOD, &[client, 9, 1, UTILS]).unwrap();
    assert_ne!(utils, 0);
    (r, client, utils)
}

fn completed(call: u64, id: i32, size: u32) -> Vec<u8> {
    let mut v = call.to_le_bytes().to_vec();
    v.extend(id.to_le_bytes());
    v.extend(size.to_le_bytes());
    v
}

#[test]
fn callbacks_are_converted_by_id_and_kept_until_freed() {
    let (r, _, _) = with_utils();
    assert_eq!(r.call(op::BGET_CALLBACK, &[1, OUT]), Ok(0), "none waiting");
    // SteamAPICallCompleted_t for a CheckFileSignature call: its size field
    // becomes the Windows size of CheckFileSignature_t.
    let raw = RawCallback { user: 1, id: 703, param: 0xAAAA, size: 16 };
    r.h.callbacks.borrow_mut().push((raw, completed(0x55, 705, 99)));
    assert_eq!(r.call(op::BGET_CALLBACK, &[1, OUT]), Ok(1));
    let msg = CallbackMsg::read_from(&r.m.get(OUT, CallbackMsg::SIZE)).unwrap();
    assert_eq!((msg.user, msg.id, msg.size), (1, 703, 16));
    let addr = msg.param;
    {
        let st = r.e.lock();
        let (pipe, buf) = &st.pending[0];
        assert_eq!(*pipe, 1);
        let start = buf.as_ptr() as u64;
        assert_eq!(addr % 8, 0);
        let off = (addr - start) as usize;
        assert_eq!(&buf[off..off + 16], &completed(0x55, 705, 4)[..]);
    }
    assert!(r.lines.borrow().is_empty());
    assert_eq!(r.call(op::FREE_LAST_CALLBACK, &[1]), Ok(1));
    assert!(r.e.lock().pending.is_empty());
    // An id the description lacks passes as it is, reported once.
    let raw = RawCallback { user: 1, id: 1_040_044, param: 0xBBBB, size: 3 };
    r.h.callbacks.borrow_mut().push((raw, vec![7, 8, 9]));
    r.h.callbacks.borrow_mut().push((raw, vec![7, 8, 9]));
    assert_eq!(r.call(op::BGET_CALLBACK, &[1, OUT]), Ok(1));
    assert_eq!(CallbackMsg::read_from(&r.m.get(OUT, CallbackMsg::SIZE)).unwrap().size, 3);
    r.call(op::FREE_LAST_CALLBACK, &[1]).unwrap();
    assert_eq!(r.call(op::BGET_CALLBACK, &[1, OUT]), Ok(1));
    assert_eq!(r.lines.borrow().iter().filter(|l| l.contains("1040044 has no layout")).count(), 1);
    // The client's own in the size it has on Windows passes too, and the log says
    // that nothing is missing (D1211).
    r.call(op::FREE_LAST_CALLBACK, &[1]).unwrap();
    let raw = RawCallback { user: 1, id: 1_270_025, param: 0xCCCC, size: 4 };
    r.h.callbacks.borrow_mut().push((raw, vec![1, 2, 3, 4]));
    assert_eq!(r.call(op::BGET_CALLBACK, &[1, OUT]), Ok(1));
    let msg = CallbackMsg::read_from(&r.m.get(OUT, CallbackMsg::SIZE)).unwrap();
    assert_eq!((msg.id, msg.size), (1_270_025, 4));
    assert!(r.lines.borrow().iter().any(|l| l.contains("callback 1270025 is the Steam client's own")));
    // A message the guest cannot take is released at once.
    let freed = r.h.freed.borrow().len();
    assert_eq!(r.call(op::BGET_CALLBACK, &[2, 0x100]), Err(CallError::Fault));
    assert_eq!(r.h.freed.borrow().len(), freed + 1);
    assert_eq!(r.call(op::BGET_CALLBACK, &[2, 0]), Err(CallError::Fault));
}

#[test]
fn a_layout_with_different_offsets_is_converted() {
    static FIELDS: [Field; 3] = [
        Field { windows: 0, linux: 0, size: 4, role: Role::Plain },
        Field { windows: 8, linux: 4, size: 8, role: Role::Plain },
        Field { windows: 16, linux: 12, size: 1, role: Role::Plain },
    ];
    let layout = Layout { name: "Mixed_t", windows_size: 24, linux_size: 16, fields: &FIELDS };
    let cb = Callback { id: 1, layout };
    let linux = [1, 0, 0, 0, 2, 2, 2, 2, 2, 2, 2, 2, 3, 0xEE, 0xEE, 0xEE];
    let w = convert(&cb, &linux, &steam::callback);
    assert_eq!(w, [1, 0, 0, 0, 0, 0, 0, 0, 2, 2, 2, 2, 2, 2, 2, 2, 3, 0, 0, 0, 0, 0, 0, 0]);
    assert!(!cb.same_layout());
}

/// Every SteamUtils version and its GetAPICallResult slot (D1041).
const RESULT_SLOTS: [(&[u8], u16); 4] =
    [(b"SteamUtils007\0", 13), (b"SteamUtils009\0", 13), (b"SteamUtils010\0", 13), (b"SteamUtils011\0", 12)];

/// A call's result `[call, buffer, size, expected, failed]` at each entry
/// point (D1041): Steam_GetAPICallResult of pipe 1, then GetAPICallResult of
/// every SteamUtils version. All must answer the same, write the same bytes
/// at OUT and hand the client the same kind of buffer, each at the entry
/// point the game used.
fn call_result(r: &mut Run, args: [u64; 5]) -> Result<u64, CallError> {
    const SPACE: usize = 64;
    let mut first = None;
    for entry in 0..=RESULT_SLOTS.len() {
        let (op, head, from) = match entry.checked_sub(1).map(|n| RESULT_SLOTS[n]) {
            None => (op::GET_API_CALL_RESULT, vec![1], ResultFrom::Export { pipe: 1 }),
            Some((version, slot)) => {
                r.m.put(0xF00, version);
                let utils = r.call(op::CREATE_INTERFACE, &[0xF00]).unwrap();
                let object = 0x1000 + *r.h.next.borrow();
                let from = ResultFrom::Method { name: "GetAPICallResult", object, linux_slot: slot };
                (op::METHOD, vec![utils, u64::from(slot)], from)
            }
        };
        r.m.put(OUT, &[0xEE; SPACE]);
        let (calls, asked) = (r.h.calls.borrow().len(), r.h.asked.borrow().len());
        // The two ints as MSVC may leave them: junk in the upper halves.
        let junk = 0xDEAD_BEEF_0000_0000;
        let passed = [args[0], args[1], args[2] | junk, args[3] | junk, args[4]];
        let answer = r.call(op, &[&head[..], &passed].concat());
        assert_eq!(r.h.calls.borrow().len(), calls, "no other call");
        assert_eq!(r.h.asked.borrow()[asked..], [(from, args[0], args[3] as i32, args[4])]);
        let got = (answer, r.m.get(OUT, SPACE), *r.h.results.borrow().last().unwrap());
        assert_eq!(first.get_or_insert_with(|| got.clone()), &got, "{from:?}");
    }
    first.unwrap().0
}

#[test]
fn call_results_use_the_guest_buffer_when_the_layouts_agree() {
    let (mut r, _, _) = with_utils();
    // CheckFileSignature_t: the same on both sides.
    assert_eq!(call_result(&mut r, [0x55, OUT, 4, 705, OUT + 8]), Ok(1));
    assert_eq!(r.h.results.borrow().last().unwrap(), &Some((OUT, 4)));
    assert!(r.lines.borrow().is_empty());
    // Another size is the client's to cut or grow; an unknown id goes as it
    // is, reported once for all entry points.
    assert_eq!(call_result(&mut r, [0x55, OUT, 8, 705, 0]), Ok(1));
    assert_eq!(r.h.results.borrow().last().unwrap(), &Some((OUT, 8)));
    assert!(r.lines.borrow().is_empty());
    assert_eq!(call_result(&mut r, [0x55, OUT, 12, 9999, 0]), Ok(1));
    assert_eq!(r.lines.borrow().len(), 1);
    // A struct the converter rewrites goes through a host buffer.
    let mut r = Run { h: FakeHost { result: completed(0x66, 705, 99), ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 480]).unwrap();
    assert_eq!(call_result(&mut r, [0x66, OUT, 16, 703, 0]), Ok(1));
    assert_eq!(r.h.results.borrow().last().unwrap(), &None);
    assert_eq!(r.m.get(OUT, 16), completed(0x66, 705, 4));
    // Its buffer the guest cannot write, or NULL: a fault.
    for bad in [0x100, 0] {
        assert_eq!(call_result(&mut r, [0x66, bad, 16, 703, 0]), Err(CallError::Fault));
    }
    assert!(r.lines.borrow().is_empty());
}

/// D1049: a game built with another SDK asks for a result with another size, and
/// gets what Windows' client gives: the first bytes of the Windows struct, or
/// the struct and zeros, at most 1024 bytes in all.
#[test]
fn a_call_result_is_cut_or_grown_to_the_size_asked_for() {
    // HTTPRequestCompleted_t: 24 bytes on Linux, 32 on Windows.
    let linux: Vec<u8> = (1..=24).collect();
    let windows = [&linux[..4], &[0; 4], &linux[4..13], &[0; 3], &linux[16..24], &[0; 4]].concat();
    let mut r = Run { h: FakeHost { result: linux, ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 480]).unwrap();
    r.m.put(OUT, &[0xEE; 1100]);
    for size in [1, 12, 24, 31, 32] {
        assert_eq!(call_result(&mut r, [0x55, OUT, size, 2101, 0]), Ok(1));
        let n = size as usize;
        assert_eq!(r.m.get(OUT, 40), [&windows[..n], &vec![0xEE; 40 - n]].concat(), "{size}");
    }
    for (size, end) in [(33, 33), (1023, 1023), (1024, 1024), (1025, 1024), (0x7FFF_FFFF, 1024)] {
        assert_eq!(call_result(&mut r, [0x55, OUT, size, 2101, 0]), Ok(1));
        let want = [&windows[..], &vec![0; end - 32], &vec![0xEE; 1100 - end]].concat();
        assert_eq!(r.m.get(OUT, 1100), want, "{size}");
        r.m.put(OUT, &[0xEE; 1100]);
    }
    // No room asked for: the result is taken, nothing is written, not even at NULL.
    assert_eq!(call_result(&mut r, [0x55, 0, 0, 2101, 0]), Ok(1));
    assert_eq!(r.m.get(OUT, 32), [0xEE; 32]);
    // A negative size is a fault before the client is asked, so that the result
    // is still there.
    let asked = r.h.asked.borrow().len();
    assert_eq!(r.call(op::GET_API_CALL_RESULT, &[1, 0x55, OUT, 0xFFFF_FFFF, 2101, 0]), Err(CallError::Fault));
    assert_eq!(r.h.asked.borrow().len(), asked);
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1041: a call that has no result yet is false at both entry points, with
/// nothing written; before INIT and on another object neither runs.
#[test]
fn a_missing_call_result_writes_nothing() {
    let h = FakeHost { result: completed(0x66, 705, 99), no_result: true, ..FakeHost::default() };
    let mut r = Run { h, ..Run::new() };
    assert_eq!(r.call(op::GET_API_CALL_RESULT, &[1, 0x66, OUT, 16, 703, 0]), Err(CallError::NotLoaded));
    let utils = object::encode(steam::interface_index(b"SteamUtils010").unwrap(), 0);
    assert_eq!(r.call(op::METHOD, &[utils, 13, 0x66, OUT, 16, 703, 0]), Err(CallError::UnknownObject));
    assert!(r.h.asked.borrow().is_empty());
    r.call(op::INIT, &[1, 480]).unwrap();
    assert_eq!(call_result(&mut r, [0x66, OUT, 16, 703, OUT + 32]), Ok(0));
    assert_eq!(r.m.get(OUT, 16), [0xEE; 16]);
    assert_eq!(call_result(&mut r, [0x66, 0, 16, 703, 0]), Ok(0), "no result, so no write to fail");
}

/// D1041: the host asks the object's own method for the result: the Linux
/// slot of its vtable, the arguments in the public order, only al of the
/// answer.
#[test]
fn the_method_is_called_through_the_objects_vtable() {
    static GOT: Mutex<Vec<[u64; 6]>> = Mutex::new(Vec::new());
    extern "C" fn result(this: u64, call: u64, out: u64, size: u64, expected: u64, failed: u64) -> u64 {
        GOT.lock().unwrap().push([this, call, out, size, expected, failed]);
        // True for the first call, false with junk above al for the second.
        if call == 1 { 0xFF01 } else { 0xFF00 }
    }
    extern "C" fn other() -> u64 {
        panic!("another slot was called");
    }
    let slots = [other as *const () as usize, result as *const () as usize].map(std::hint::black_box);
    let object = [slots.as_ptr() as u64];
    let object = object.as_ptr() as u64;
    let from = ResultFrom::Method { name: "GetAPICallResult", object, linux_slot: 1 };
    let h = crate::host::SysHost;
    assert!(h.get_api_call_result(from, 1, Out::Guest { addr: 0x2000, size: -1 }, 705, 0x3000));
    let mut buf = [0u8; 36];
    let addr = buf.as_ptr() as u64;
    assert!(!h.get_api_call_result(from, 2, Out::Host(&mut buf), 1023, 0));
    assert_eq!(*GOT.lock().unwrap(), [[object, 1, 0x2000, 0xFFFF_FFFF, 705, 0x3000], [object, 2, addr, 36, 1023, 0]]);
}

/// The client calls warning hook `k`.
fn warning(k: usize, arg: i32, text: &[u8]) -> QueuedCall {
    QueuedCall { kind: client_call::WARNING_HOOK, callee: Callee::Function(k), arg, data: text.to_vec() }
}

/// The client calls the method `slot` of a guest's response object.
fn response(kind: Responder, guest: u64, slot: i32, data: Vec<u8>) -> QueuedCall {
    let callee = Callee::Object { guest, kind, id: 1 };
    QueuedCall { kind: client_call::RESPONSE, callee, arg: slot, data }
}

/// An action event of `n`s.
fn event(n: u8) -> QueuedCall {
    let data = vec![n; client_call::ACTION_EVENT_SIZE];
    QueuedCall { kind: client_call::ACTION_EVENT, callee: Callee::Function(0), arg: 0, data }
}

/// A pump's first question, with a buffer of 1048 bytes at `addr`, and the
/// ones that follow; for every kind of call.
fn begin(r: &Run, addr: u64) -> Result<u64, CallError> {
    r.call(op::NEXT_CLIENT_CALL, &[addr, 1048, client_call::EVERY, 1])
}
fn go_on(r: &Run, addr: u64) -> Result<u64, CallError> {
    r.call(op::NEXT_CLIENT_CALL, &[addr, 1048, client_call::EVERY, 0])
}

#[test]
fn warning_hooks_are_queued_for_a_guest_thread() {
    let (r, client, utils) = with_utils();
    assert_eq!(r.call(op::METHOD, &[client, 21, 0x1_4000_1000]), Ok(0));
    assert_eq!(r.call(op::METHOD, &[utils, 16, 0x1_4000_2000]), Ok(0));
    assert_eq!(r.h.calls.borrow().last().unwrap(), &(0x8000, 16, vec![0x4001]));
    let next = |size| r.call(op::NEXT_CLIENT_CALL, &[OUT, size, client_call::EVERY, 1]);
    assert_eq!(next(64), Ok(0), "nothing queued");
    r.h.queued.borrow_mut().push(warning(1, 1, b"warning text"));
    *r.h.dropped.borrow_mut() = [0, 2, 3, 4, 0, 0];
    assert_eq!(next(64), Ok(1));
    let rec = r.m.get(OUT, client_call::HEADER + 13);
    let header = ClientCall::read_from(&rec).unwrap();
    assert_eq!(header, ClientCall { kind: 1, arg: 1, function: 0x1_4000_2000, len: 12, object: 0 });
    assert_eq!(&rec[client_call::HEADER..], b"warning text\0");
    for want in ["2 warning-hook messages", "3 server-browser responses", "4 Steam Input action events"] {
        assert!(r.lines.borrow().iter().any(|l| l.contains(&format!(" {want} were dropped"))), "{want}");
    }
    // A long text is cut to the buffer; a cleared hook's message is skipped.
    r.h.queued.borrow_mut().push(warning(0, 0, &[b'a'; 100]));
    assert_eq!(next(34), Ok(1));
    assert_eq!(ClientCall::read_from(&r.m.get(OUT, client_call::HEADER)).unwrap().len, 9);
    assert_eq!(r.call(op::METHOD, &[client, 21, 0]), Ok(0));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![0], "NULL clears the client's hook");
    r.h.queued.borrow_mut().push(warning(0, 0, b"x"));
    assert_eq!(next(64), Ok(0));
    assert_eq!(next(client_call::HEADER as u64), Err(CallError::Fault));
}

/// The guest's `name` as its thunk gives it: NUL-terminated UTF-16.
fn wide(name: &str) -> Vec<u8> {
    name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// D1043: every version of the methods with file names reaches the client,
/// with the name converted on the way there or back.
#[test]
fn the_interfaces_of_d1043_are_bridged() {
    let mut r = Run::new();
    r.m.put(0x3000, &wide(r"C:\Games\a.vdf"));
    r.call(op::INIT, &[1, 480]).unwrap();
    let mut open = |version: &str| {
        r.m.put(0x1_0000, format!("{version}\0").as_bytes());
        r.call(op::CREATE_INTERFACE, &[0x1_0000]).unwrap()
    };
    let input = ["SteamInput005", "SteamInput006", "SteamInput007"].map(&mut open);
    let (c6, c8) = (open("SteamController006"), open("SteamController008"));
    let user = ["SteamUser017", "SteamUser019", "SteamUser021", "SteamUser023"].map(&mut open);
    let apps = ["006", "008", "009"].map(|v| open(&format!("STEAMAPPS_INTERFACE_VERSION{v}")));
    let storage = ["014", "016"].map(|v| open(&format!("STEAMREMOTESTORAGE_INTERFACE_VERSION{v}")));
    let utils = ["007", "009", "010", "011"].map(|v| open(&format!("SteamUtils{v}")));
    let last = || r.h.calls.borrow().last().unwrap().clone();

    // A name to the client: another pointer than the guest's, the method's
    // other arguments as they are.
    *r.h.rax.borrow_mut() = 0x77;
    let mut to: Vec<_> = input.iter().map(|&o| (o, 2, vec![0x3000], 0)).collect();
    to.extend(utils.iter().enumerate().map(|(n, &o)| (o, if n == 3 { 18 } else { 19 }, vec![0x3000], 0)));
    to.extend(apps[1..].iter().map(|&o| (o, 25, vec![0x3000], 0)));
    to.extend(storage.iter().map(|&o| (o, 54, vec![0x7_0000_0001, 0x3000, 5], 1)));
    assert_eq!(to.len(), 11);
    for (object, slot, args, at) in to {
        let bridged = if slot == 2 { 1 } else { 0x77 };
        assert_eq!(r.call(op::METHOD, &[&[object, slot], &args[..]].concat()), Ok(bridged));
        let (_, linux, mut got) = last();
        assert_ne!(std::mem::replace(&mut got[at], args[at]), args[at]);
        assert_eq!((u64::from(linux), got), (slot, args));
        assert_eq!(r.paths.borrow_mut().pop().as_deref(), Some(r"C:\Games\a.vdf"));
    }

    // A string from the client.
    let text = c"/c/icons/a.png".as_ptr() as u64;
    *r.h.rax.borrow_mut() = text;
    let mut from: Vec<(u64, u64, Vec<u64>)> = Vec::new();
    for o in input {
        from.extend([(o, 23, vec![1, 0, 0]), (o, 24, vec![1, 0]), (o, 25, vec![1]), (o, 41, vec![1])]);
    }
    from.extend([(c6, 29, vec![1]), (c8, 17, vec![1]), (c8, 30, vec![1])]);
    for (object, slot, args) in from {
        let dos = r.call(op::METHOD, &[&[object, slot], &args[..]].concat()).unwrap();
        assert_eq!(r.h.string(dos, 100), br"C:\icons\a.png");
        assert_eq!((u64::from(last().1), last().2), (slot, args));
    }
    assert_eq!(r.paths.borrow().len(), 1, "converted once");

    // A buffer the client fills: never the guest's. This client writes
    // nothing, so the guest gets an empty string and its length.
    for o in user {
        *r.h.rax.borrow_mut() = 0xFF01;
        r.m.put(OUT, &[0xEE; 2]);
        assert_eq!(r.call(op::METHOD, &[o, 6, OUT, 260]), Ok(1));
        assert_eq!((last().1, last().2[1], r.m.get(OUT, 2)), (6, 4096, vec![0, 0xEE]));
        assert_ne!(last().2[0], OUT);
    }
    for o in apps {
        *r.h.rax.borrow_mut() = 0xDEAD_0000_0001;
        assert_eq!(r.call(op::METHOD, &[o, 18, 480, OUT, 260]), Ok(1));
        assert_eq!((last().1, last().2[0], last().2[2]), (18, 480, 4096));
    }
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

thread_local! {
    /// The names the test object's method got; `None` for NULL.
    static NAMES: RefCell<Vec<Option<Vec<u8>>>> = const { RefCell::new(Vec::new()) };
}

/// A client method that takes a file name.
extern "C" fn takes_name(_this: u64, name: u64) -> u64 {
    NAMES.with_borrow_mut(|n| n.push((name != 0).then(|| steam_sys::c_string(name, 1 << 20))));
    7
}

/// A run whose client object has `methods` in its vtable, by slot, and that
/// object as the interface `version`.
fn with_real(version: &[u8], methods: &[(usize, usize)]) -> (Run, u64) {
    extern "C" fn other() {
        panic!("another slot was called");
    }
    let mut slots = [other as *const () as usize; 100];
    for &(slot, f) in methods {
        slots[slot] = f;
    }
    // The object and its vtable live as long as the test's process, as the
    // client's do.
    let vtable: &'static [usize] = Box::leak(Box::new(std::hint::black_box(slots)));
    let object: &'static [u64; 1] = Box::leak(Box::new([vtable.as_ptr() as u64]));
    let h = FakeHost { real: Some(object.as_ptr() as u64), ..FakeHost::default() };
    let mut r = Run { h, ..Run::new() };
    r.m.put(0x1_0000, version);
    r.call(op::INIT, &[1, 480]).unwrap();
    let o = r.call(op::CREATE_INTERFACE, &[0x1_0000]).unwrap();
    (r, o)
}

/// D1043: the client gets the host path of the guest's name, NUL-terminated;
/// NULL as NULL and an empty name empty. A name with no host path never
/// reaches it.
#[test]
fn a_file_name_reaches_the_client_as_its_host_path() {
    let (mut r, utils) = with_real(b"SteamUtils010\0", &[(19, takes_name as *const () as usize)]);
    let mut ask = |bytes: &[u8]| {
        r.m = mem();
        r.m.put(0x3000, bytes);
        r.call(op::METHOD, &[utils, 19, 0x3000])
    };
    let names = || NAMES.take();
    assert_eq!(ask(&wide(r"C:\Games\a.vdf")), Ok(7));
    assert_eq!(ask(&wide("Z:\\lib\\Caf\u{e9} \u{1F600}.vdf")), Ok(7));
    assert_eq!(ask(&wide("")), Ok(7));
    let want: [&[u8]; 3] = [b"/c/Games/a.vdf", "/lib/Caf\u{e9} \u{1F600}.vdf".as_bytes(), b""];
    assert_eq!(names(), want.map(|n| Some(n.to_vec())));
    // The longest name there is, and one past it.
    let long = format!("C:\\{}", "a".repeat(steam::MAX_PATH_UNITS - 3));
    assert_eq!(ask(&wide(&long)), Ok(7));
    assert_eq!(names(), [Some(format!("/c/{}", &long[3..]).into_bytes())]);
    assert_eq!(ask(&wide(&(long + "a"))), Err(CallError::Fault));
    // A name that runs into an unmapped page; a bad pointer.
    assert_eq!(ask(&wide("C:\\a")[..8]), Err(CallError::Fault));
    assert_eq!(ask(&wide("C:\\a")[..7]), Err(CallError::Fault), "half a unit");
    assert_eq!(r.call(op::METHOD, &[utils, 19, 0xdead_0000]), Err(CallError::Fault));
    // No host path: logged once, without the name.
    for _ in 0..2 {
        r.m.put(0x3000, &wide(r"Q:\secret.vdf"));
        assert_eq!(r.call(op::METHOD, &[utils, 19, 0x3000]), Ok(0));
    }
    assert!(names().is_empty());
    assert_eq!(r.lines.borrow().len(), 1);
    let line = r.lines.borrow()[0].clone();
    assert!(line.contains("SteamUtils010::CheckFileSignature got a name with no host path"), "{line}");
    assert!(!line.contains("secret"));
    assert_eq!(r.call(op::METHOD, &[utils, 19, 0]), Ok(7));
    assert_eq!(names(), [None]);
}

/// D1611: a host path as the guest names it, without a client library; what has
/// no DOS name gives 0, and a bad address or a short buffer nothing.
#[test]
fn a_host_path_gets_its_dos_name() {
    let mut r = Run::new();
    r.m.put(0x3000, "/c/Caf\u{e9}/a b\0".as_bytes());
    r.m.put(0x4000, b"/home/x\0");
    r.m.put(0x5000, b"/none/x\0");
    let want = |s: &str| wide(s);
    for (at, dos) in [(0x3000, "C:\\Caf\u{e9}\\a b"), (0x4000, "Z:\\home\\x")] {
        let units = dos.encode_utf16().count() as u64 + 1;
        assert_eq!(r.call(op::DOS_PATH, &[at, OUT, units]), Ok(units));
        assert_eq!(r.m.get(OUT, 2 * units as usize), want(dos));
        assert_eq!(r.call(op::DOS_PATH, &[at, OUT, units - 1]), Err(CallError::Fault), "no room for the NUL");
        assert_eq!(r.call(op::DOS_PATH, &[at, 0, units]), Err(CallError::Fault));
        assert_eq!(r.call(op::DOS_PATH, &[at, 0x3000, units]), Err(CallError::Fault), "a buffer that faults");
    }
    for _ in 0..2 {
        assert_eq!(r.call(op::DOS_PATH, &[0x5000, OUT, 100]), Ok(0));
    }
    let lines = r.lines.borrow().clone();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("has no DOS name") && !lines[0].contains("/none"), "{lines:?}");
    assert_eq!(r.call(op::DOS_PATH, &[0, OUT, 100]), Err(CallError::Fault));
    assert_eq!(r.call(op::DOS_PATH, &[0xDEAD_0000, OUT, 100]), Err(CallError::Fault));
    // The longest path, and one without its NUL in that room.
    let mut long = vec![b'a'; steam::MAX_HOST_PATH];
    long[0] = b'/';
    r.m.put(0x6000, &long);
    r.m.put(0x6000 + long.len() as u64, b"\0");
    assert_eq!(r.call(op::DOS_PATH, &[0x6000, OUT, 5000]), Err(CallError::Fault));
    r.m.put(0x6000 + long.len() as u64 - 1, b"\0");
    assert_eq!(r.call(op::DOS_PATH, &[0x6000, OUT, 5000]), Ok(long.len() as u64 + 2));
}

/// What the test object's methods below write.
static DIR: Mutex<&str> = Mutex::new("");

/// As the Linux client's GetAppInstallDir and GetUserDataFolder write a path
/// (observed, D1043): cut and terminated in a short buffer.
fn write_dir(out: &mut [u8; 4096], size: u64) -> u64 {
    let dir = *DIR.lock().unwrap();
    let n = dir.len().min((size as u32 as usize).saturating_sub(1));
    if size as u32 != 0 {
        out[..n].copy_from_slice(&dir.as_bytes()[..n]);
        out[n] = 0;
    }
    dir.len() as u64
}

extern "C" fn install_dir(_this: u64, app: u64, out: &mut [u8; 4096], size: u64) -> u64 {
    // Junk above the uint32; 0 for an app it does not know.
    0xDEAD_BEEF_0000_0000 | if app == 480 { write_dir(out, size) + 1 } else { 0 }
}

extern "C" fn data_folder(_this: u64, out: &mut [u8; 4096], size: u64) -> u64 {
    write_dir(out, size);
    0xFF00 | u64::from(size as u32 != 0)
}

/// D1043: a path the client writes reaches the guest's buffer in DOS form;
/// the count is the DOS path's, NUL included, whatever fitted; a bool stays
/// the client's.
#[test]
fn a_path_the_client_writes_is_given_in_dos_form() {
    let (r, apps) = with_real(b"STEAMAPPS_INTERFACE_VERSION008\0", &[(18, install_dir as *const () as usize)]);
    let (u, user) = with_real(b"SteamUser021\0", &[(6, data_folder as *const () as usize)]);
    let set = |d| *DIR.lock().unwrap() = d;
    // The guest's bytes after the call, 0xEE where nothing was written.
    let after = |r: &Run| -> String {
        let got = r.m.get(OUT, 40);
        String::from_utf8(got.into_iter().take_while(|&b| b != 0xEE).collect()).unwrap()
    };
    let install = |app: u64, at: u64, size: u64| {
        r.m.write(OUT, &[0xEE; 40]).unwrap();
        let n = r.call(op::METHOD, &[apps, 18, app, at, size]);
        (n, after(&r))
    };
    let folder = |at: u64, size: u64| {
        u.m.write(OUT, &[0xEE; 40]).unwrap();
        let b = u.call(op::METHOD, &[user, 6, at, size]);
        (b, after(&u))
    };
    set("/c/Games/My Game");
    assert_eq!(install(480, OUT, 1024), (Ok(17), "C:\\Games\\My Game\0".into()));
    // Longer than the client's own count: Z: stands before the whole path.
    set("/library/Game");
    assert_eq!(install(480, OUT, 1024), (Ok(16), "Z:\\library\\Game\0".into()));
    assert_eq!(install(480, OUT, 0xFFFF_FFFF), (Ok(16), "Z:\\library\\Game\0".into()));
    // It just fits, or is one byte short: cut, terminated, the count whole.
    assert_eq!(install(480, OUT, 16), (Ok(16), "Z:\\library\\Game\0".into()));
    assert_eq!(install(480, OUT, 15), (Ok(16), "Z:\\library\\Gam\0".into()));
    assert_eq!(install(480, OUT, 1), (Ok(16), "\0".into()));
    // No room or no buffer: the count, nothing written.
    assert_eq!(install(480, OUT, 0), (Ok(16), "".into()));
    assert_eq!(install(480, 0, 1024), (Ok(16), "".into()));
    // An app the client does not know: 0, the buffer as it was.
    assert_eq!(install(481, OUT, 1024), (Ok(0), "".into()));
    assert_eq!(install(480, 0x100, 1024).0, Err(CallError::Fault), "an unwritable buffer");

    assert_eq!(folder(OUT, 1024), (Ok(1), "Z:\\library\\Game\0".into()));
    assert_eq!(folder(OUT, 5), (Ok(1), "Z:\\l\0".into()));
    assert_eq!(folder(OUT, 0), (Ok(0), "".into()));
    assert_eq!(folder(0, 1024), (Ok(0), "".into()));
    assert_eq!(folder(OUT, 0xFFFF_FFFF), (Ok(0), "".into()), "a negative int");
    // Beyond ASCII the count is UTF-8's.
    set("/c/Caf\u{e9}");
    assert_eq!(install(480, OUT, 1024), (Ok(9), "C:\\Caf\u{e9}\0".into()));
    // What is no path stays; an empty answer is empty.
    set("relative");
    assert_eq!(install(480, OUT, 1024), (Ok(9), "relative\0".into()));
    set("");
    assert_eq!(install(480, OUT, 1024), (Ok(1), "\0".into()));
    assert!(r.lines.borrow().is_empty() && u.lines.borrow().is_empty());
    // A path without a DOS name: 0, nothing written, logged once.
    set("/none/secret");
    for _ in 0..2 {
        assert_eq!(install(480, OUT, 1024), (Ok(0), "".into()));
        assert_eq!(folder(OUT, 1024), (Ok(0), "".into()));
    }
    for (lines, name) in [(&r.lines, "GetAppInstallDir"), (&u.lines, "GetUserDataFolder")] {
        assert_eq!(lines.borrow().len(), 1);
        assert!(lines.borrow()[0].contains(name) && !lines.borrow()[0].contains("secret"));
    }
}

/// D1043: a string the client owns becomes one the engine keeps: the same
/// pointer for the same path, never moved, at most MAX_NAMES of them.
#[test]
fn the_clients_strings_are_kept_once_in_dos_form() {
    let mut r = Run::new();
    r.m.put(0xD00, b"SteamInput007\0");
    r.call(op::INIT, &[1, 480]).unwrap();
    let input = r.call(op::CREATE_INTERFACE, &[0xD00]).unwrap();
    let glyph = |text: &std::ffi::CStr| {
        *r.h.rax.borrow_mut() = text.as_ptr() as u64;
        r.call(op::METHOD, &[input, 25, 1]).unwrap()
    };
    let first = glyph(c"/lib/icons/a.png");
    assert_eq!(r.h.string(first, 100), br"Z:\lib\icons\a.png");
    // The same text at another address is the same path.
    assert_eq!(glyph(&CString::new("/lib/icons/a.png").unwrap()), first);
    assert_eq!(r.paths.borrow().len(), 1);
    let other = glyph(c"/lib/icons/\xC3\xA9.png");
    assert_ne!(other, first);
    assert_eq!(r.h.string(other, 100), "Z:\\lib\\icons\\\u{e9}.png".as_bytes());
    // NULL, an empty string and what is no path stay the client's.
    *r.h.rax.borrow_mut() = 0;
    assert_eq!(r.call(op::METHOD, &[input, 25, 1]), Ok(0));
    for text in [c"", c"glyph.png"] {
        assert_eq!(glyph(text), text.as_ptr() as u64);
    }
    assert!(r.lines.borrow().is_empty());
    // No DOS name, and a path longer than any: NULL, once in the log each.
    assert_eq!(glyph(c"/none/a.png"), 0);
    assert_eq!(glyph(&CString::new(format!("/{}", "a".repeat(5000))).unwrap()), 0);
    assert_eq!(r.lines.borrow().len(), 2);
    // Full: what is kept is still given, nothing new is.
    for n in 2..paths::MAX_NAMES {
        assert_ne!(glyph(&CString::new(format!("/g/{n}")).unwrap()), 0);
    }
    assert_eq!((glyph(c"/one/more"), glyph(c"/and/more")), (0, 0));
    assert_eq!(glyph(c"/lib/icons/a.png"), first);
    assert_eq!(r.h.string(first, 100), br"Z:\lib\icons\a.png", "not moved");
    assert_eq!(r.lines.borrow().len(), 3);
    assert!(r.lines.borrow()[2].contains("more than 4096 different file names"));
}

/// D817: a struct return is written at the guest's pointer after the
/// arguments, by its size class, and the pointer is the result.
#[test]
fn struct_returns_are_written_at_the_guests_pointer() {
    let mut r = Run::new();
    r.m.put(0x800, b"SteamController008\0");
    r.call(op::INIT, &[1, 480]).unwrap();
    let ctrl = r.call(op::CREATE_INTERFACE, &[0x800]).unwrap();
    assert_ne!(ctrl, 0);
    // GetDigitalActionData (2 bytes, rax on Linux).
    *r.h.rax.borrow_mut() = 0xAAAA_0101;
    assert_eq!(r.call(op::METHOD, &[ctrl, 12, 7, 9, OUT]), Ok(OUT));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![7, 9], "the pointer is not an argument");
    assert_eq!(r.m.get(OUT, 2), [1, 1]);
    // GetAnalogActionData (13 bytes, rax:rdx; the fake's rdx is 0).
    *r.h.rax.borrow_mut() = 0x3F80_0000_0000_0001;
    r.m.put(OUT, &[0xEE; 16]);
    assert_eq!(r.call(op::METHOD, &[ctrl, 15, 7, 9, OUT]), Ok(OUT));
    assert_eq!(r.m.get(OUT, 16), [1, 0, 0, 0, 0, 0, 0x80, 0x3F, 0, 0, 0, 0, 0, 0xEE, 0xEE, 0xEE]);
    // GetMotionData (40 bytes, through the host's buffer).
    r.m.put(OUT, &[0xEE; 40]);
    assert_eq!(r.call(op::METHOD, &[ctrl, 20, 7, OUT]), Ok(OUT));
    assert_eq!(r.m.get(OUT, 40), [0; 40]);
    // No pointer, or one the guest cannot write: a fault, nothing written.
    assert_eq!(r.call(op::METHOD, &[ctrl, 12, 7, 9, 0]), Err(CallError::Fault));
    assert_eq!(r.call(op::METHOD, &[ctrl, 12, 7, 9, 0x10]), Err(CallError::Fault));
}

/// The three structs of Steam Input as the Linux client returns them (D1045):
/// the first two packed to one byte.
#[repr(C, packed)]
struct Digital([u8; 2]);
#[repr(C, packed)]
struct Analog(i32, f32, f32, u8);
#[repr(C)]
struct Motion([f32; 10]);

extern "C" fn digital(_this: u64, _controller: u64, _action: u64) -> Digital {
    Digital([1, 2])
}
extern "C" fn analog(_this: u64, controller: u64, action: u64) -> Analog {
    Analog(controller as i32, 0.5, action as f32, 1)
}
extern "C" fn motion(_this: u64, _controller: u64) -> Motion {
    Motion(std::array::from_fn(|n| n as f32))
}

/// D1045: each struct return of every Steam Input and Steam Controller version
/// from a method that returns it as the client's does: all of its bytes reach
/// the guest, from both registers, and none behind it is touched.
#[test]
fn the_action_data_is_as_long_as_the_struct() {
    let versions: [(&[u8], [usize; 3]); 5] = [
        (b"SteamInput005\0", [17, 21, 29]),
        (b"SteamInput006\0", [17, 21, 29]),
        (b"SteamInput007\0", [17, 21, 29]),
        (b"SteamController006\0", [13, 16, 25]),
        (b"SteamController008\0", [12, 15, 20]),
    ];
    for (version, [d, a, m]) in versions {
        let methods =
            [(d, digital as *const () as usize), (a, analog as *const () as usize), (m, motion as *const () as usize)];
        let (mut r, input) = with_real(version, &methods);
        let mut read = |slot: usize| {
            r.m.put(OUT, &[0xEE; 48]);
            assert_eq!(r.call(op::METHOD, &[input, slot as u64, 7, 3, OUT]), Ok(OUT));
            r.m.get(OUT, 48)
        };
        assert_eq!(read(d), [&[1, 2][..], &[0xEE; 46]].concat());
        let want = [&7i32.to_le_bytes()[..], &0.5f32.to_le_bytes(), &3f32.to_le_bytes(), &[1], &[0xEE; 35]].concat();
        assert_eq!(read(a), want);
        // Past the registers: through the host's buffer, by the hidden pointer.
        r.m.put(OUT, &[0xEE; 48]);
        assert_eq!(r.call(op::METHOD, &[input, m as u64, 7, OUT]), Ok(OUT));
        let ten: Vec<u8> = (0..10).flat_map(|n| (n as f32).to_le_bytes()).collect();
        assert_eq!(r.m.get(OUT, 48), [&ten[..], &[0xEE; 8]].concat());
        // At a guest pointer that is NULL or cannot be written: a fault.
        for bad in [0, 0x10] {
            assert_eq!(r.call(op::METHOD, &[input, a as u64, 7, 3, bad]), Err(CallError::Fault));
        }
    }
}

/// D837: the helper's CLIENT question needs no INIT; it answers 0 without a
/// running client, else the client DLL's Windows path in the guest's
/// buffer, which must hold it and its NUL.
#[test]
fn the_helper_learns_whether_the_client_runs_and_its_dll_path() {
    let mut r = Run::new();
    assert_eq!(r.call(op::CLIENT, &[OUT, 64]), Ok(0));
    assert!(r.m.0.borrow().get(&OUT).is_none(), "nothing written");
    r.h.running = true;
    let want = r"C:\Program Files (x86)\Steam\steamclient64.dll";
    assert_eq!(client_dll_path(), want);
    let n = want.len() as u64 + 1;
    assert_eq!(r.call(op::CLIENT, &[OUT, n]), Ok(1));
    let units: Vec<u16> = r.m.get(OUT, 2 * n as usize).chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(String::from_utf16(&units[..units.len() - 1]).unwrap(), want);
    assert_eq!(units.last(), Some(&0));
    assert_eq!(r.call(op::CLIENT, &[OUT, n - 1]), Err(CallError::Fault), "no room for the NUL");
    assert_eq!(r.call(op::CLIENT, &[0, n]), Err(CallError::Fault));
    assert_eq!(r.call(op::CLIENT, &[0x10, n]), Err(CallError::Fault), "an unwritable buffer");
    assert_eq!(r.call(op::COUNT, &[]), Err(CallError::NotBridged));
    assert!(r.h.opened.borrow().is_empty(), "the library is never loaded for it");
}

/// D837: the extension's statuses (moved from the runtime) and its block.
#[test]
fn the_extension_maps_failures_to_distinct_statuses_and_wants_a_whole_block() {
    use crate::extension::{block_of, provide, serve, status_of};
    let all = [CallError::Fault, CallError::NotLoaded, CallError::UnknownObject, CallError::NotBridged];
    let mut s: Vec<u32> = all.iter().map(|e| status_of(e).to_raw()).collect();
    s.sort();
    s.dedup();
    assert_eq!(s.len(), 4);
    assert_eq!(status_of(&CallError::NotLoaded), nt_types::NtStatus::DLL_NOT_FOUND);
    let bytes: Vec<u8> = (1..=16u64).flat_map(u64::to_le_bytes).collect();
    assert_eq!(block_of(&bytes), Ok(core::array::from_fn(|i| i as u64 + 1)));
    for n in [0, 8, steam_abi::BLOCK_SIZE - 1, steam_abi::BLOCK_SIZE + 8] {
        assert_eq!(block_of(&vec![0; n]), Err(nt_types::NtStatus::INVALID_PARAMETER), "{n}");
    }
    let r = Run::new();
    let log = |_: &str| {};
    let p = FakePaths { engine: &r.e, asked: &r.paths };
    // Before INIT a method is "not loaded"; an unknown operation is not
    // implemented; a short block is refused before the engine runs.
    let b: Vec<u8> = block(&[CLIENT]).iter().flat_map(|v| v.to_le_bytes()).collect();
    assert_eq!(serve(&r.e, &r.h, &r.m, &p, &log, op::IS_KNOWN_INTERFACE, &b), Err(nt_types::NtStatus::DLL_NOT_FOUND));
    assert_eq!(serve(&r.e, &r.h, &r.m, &p, &log, op::COUNT, &b), Err(nt_types::NtStatus::NOT_IMPLEMENTED));
    assert_eq!(serve(&r.e, &r.h, &r.m, &p, &log, op::INIT, &b[..8]), Err(nt_types::NtStatus::INVALID_PARAMETER));
    assert!(r.h.opened.borrow().is_empty());
    // The provider knows only the Steam id.
    assert!(provide(steam_abi::EXTENSION_ID).is_some());
    assert!(provide(steam_abi::EXTENSION_ID + 1).is_none());
}

/// The four interface versions of D915, each at its own address in `mem`.
const STORAGE: u64 = 0x900;
const MATCHMAKING: u64 = 0xA00;
const SERVERS: u64 = 0xB00;
const NETWORKING: u64 = 0xC00;

/// An initialized run with the D915 versions' strings in memory.
fn with_d915() -> Run {
    let mut r = Run::new();
    r.m.put(STORAGE, b"STEAMREMOTESTORAGE_INTERFACE_VERSION016\0");
    r.m.put(MATCHMAKING, b"SteamMatchMaking009\0");
    r.m.put(SERVERS, b"SteamMatchMakingServers002\0");
    r.m.put(NETWORKING, b"SteamNetworking006\0");
    r.call(op::INIT, &[1, 480]).unwrap();
    r
}

/// D915: the four versions Clair Obscur asks for are bridged, through
/// CreateInterface and SteamClient020's accessors alike.
#[test]
fn the_four_interfaces_of_d915_are_bridged() {
    let mut r = with_d915();
    r.m.put(0xD00, b"SteamClient020\0");
    let client = r.call(op::CREATE_INTERFACE, &[0xD00]).unwrap();
    for (version, slot) in [(STORAGE, 17), (MATCHMAKING, 10), (SERVERS, 11), (NETWORKING, 16)] {
        assert_ne!(r.call(op::CREATE_INTERFACE, &[version]).unwrap(), 0);
        *r.h.rax.borrow_mut() = 0x5000 + slot;
        let o = r.call(op::METHOD, &[client, slot, 1, 1, version]).unwrap();
        assert_ne!(o, 0, "slot {slot}");
    }
    assert!(r.lines.borrow().iter().all(|l| !l.contains("not bridged")), "{:?}", r.lines.borrow());
}

/// D915: a bool, uint8 and uint16 argument reach System V zero-extended,
/// whatever MSVC left in the upper bits.
#[test]
fn narrow_arguments_are_zero_extended() {
    let r = with_d915();
    let mm = r.call(op::CREATE_INTERFACE, &[MATCHMAKING]).unwrap();
    // SetLobbyJoinable(CSteamID, bool).
    *r.h.rax.borrow_mut() = 1;
    assert_eq!(r.call(op::METHOD, &[mm, 34, 0x0186_0000_0000_0001, 0xFFFF_FF01]), Ok(1));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![0x0186_0000_0000_0001, 1]);
    assert_eq!(r.call(op::METHOD, &[mm, 34, 7, 0xFFFF_FF00]), Ok(1));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![7, 0]);
    // AddFavoriteGame(AppId_t, uint32 ip, uint16, uint16, uint32, uint32).
    assert_eq!(r.call(op::METHOD, &[mm, 2, 480, 0x7F00_0001, 0xDEAD_6987, 0xBEEF_6988, 1, 2]), Ok(1));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![480, 0x7F00_0001, 0x6987, 0x6988, 1, 2]);
    // GetLobbyByIndex returns a CSteamID through the guest's pointer.
    *r.h.rax.borrow_mut() = 0x0186_0000_0000_0042;
    assert_eq!(r.call(op::METHOD, &[mm, 12, 0]), Ok(0x0186_0000_0000_0042));
}

/// D915: SteamIPAddress_t by value: the guest's 20 bytes go on the System V
/// stack after the registers, padded to five; an unreadable copy is a
/// fault and nothing is called.
#[test]
fn a_struct_by_value_goes_on_the_stack() {
    let mut r = with_d915();
    let net = r.call(op::CREATE_INTERFACE, &[NETWORKING]).unwrap();
    let ip: Vec<u8> = (1..=16).chain([1, 0, 0, 0]).collect();
    r.m.put(0x1000, &ip);
    *r.h.rax.borrow_mut() = 0xFFFF_FFFF_0000_0009;
    // CreateListenSocket(int nVirtualP2PPort, SteamIPAddress_t, uint16, bool).
    assert_eq!(r.call(op::METHOD, &[net, 8, 3, 0x1000, 0x1_6987, 0x101]), Ok(9));
    let words = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
    let want = vec![3, 0x6987, 1, 0, 0, words(&ip[0..8]), words(&ip[8..16]), 1];
    assert_eq!(r.h.calls.borrow().last().unwrap(), &(0x1001, 8, want));
    // CreateConnectionSocket(SteamIPAddress_t, uint16, int).
    r.call(op::METHOD, &[net, 10, 0x1000, 27015, 5]).unwrap();
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![27015, 5, 0, 0, 0, words(&ip[0..8]), words(&ip[8..16]), 1]);
    let calls = r.h.calls.borrow().len();
    assert_eq!(r.call(op::METHOD, &[net, 10, 0xdead_0000, 1, 1]), Err(CallError::Fault));
    assert_eq!(r.call(op::METHOD, &[net, 10, 0, 1, 1]), Err(CallError::Fault));
    assert_eq!(r.h.calls.borrow().len(), calls);
}

/// D915: a server-browser request hands the client a host object for the
/// guest's response object, kept until ReleaseRequest; a query's until
/// CancelServerQuery; a failed request's freed at once. NULL stays NULL.
#[test]
fn response_objects_live_as_long_as_their_request() {
    let r = with_d915();
    let servers = r.call(op::CREATE_INTERFACE, &[SERVERS]).unwrap();
    // RequestLANServerList(AppId_t, ISteamMatchmakingServerListResponse *).
    *r.h.rax.borrow_mut() = 0x7_0000_BEEF;
    assert_eq!(r.call(op::METHOD, &[servers, 1, 480, 0x1_4000_5000]), Ok(0x7_0000_BEEF));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![480, 0xF001], "the host's object, not the guest's");
    assert_eq!(*r.h.responders.borrow(), vec![(Responder::List, 0x1_4000_5000)]);
    assert_eq!(r.e.lock().requests, vec![(0x7_0000_BEEF, 1)]);
    // RequestInternetServerList(app, filters, count, response): failed.
    *r.h.rax.borrow_mut() = 0;
    assert_eq!(r.call(op::METHOD, &[servers, 0, 480, 0x2000, 2, 0x1_4000_6000]), Ok(0));
    assert_eq!(*r.h.released.borrow(), vec![2]);
    // ReleaseRequest frees the first.
    assert_eq!(r.call(op::METHOD, &[servers, 6, 0x7_0000_BEEF]), Ok(0));
    assert_eq!(r.h.calls.borrow().last().unwrap(), &(0x1001, 6, vec![0x7_0000_BEEF]));
    assert_eq!(*r.h.released.borrow(), vec![2, 1]);
    assert!(r.e.lock().requests.is_empty());
    // PingServer(ip, port, response): HSERVERQUERY_INVALID frees at once.
    *r.h.rax.borrow_mut() = 0xFFFF_FFFF;
    assert_eq!(r.call(op::METHOD, &[servers, 13, 0x7F00_0001, 0x1_6987, 0x1_4000_7000]), Ok(0xFFFF_FFFF));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![0x7F00_0001, 0x6987, 0xF003]);
    assert_eq!(r.h.released.borrow().last(), Some(&3));
    // ServerRules: query 7, kept until CancelServerQuery(7).
    *r.h.rax.borrow_mut() = 7;
    assert_eq!(r.call(op::METHOD, &[servers, 15, 1, 2, 0x1_4000_8000]), Ok(7));
    assert_eq!(r.h.responders.borrow().last(), Some(&(Responder::Rules, 0x1_4000_8000)));
    assert_eq!(r.e.lock().queries, vec![(7, 4)]);
    r.call(op::METHOD, &[servers, 16, 7]).unwrap();
    assert_eq!(r.h.released.borrow().last(), Some(&4));
    assert!(r.e.lock().queries.is_empty());
    // Releasing what is not kept releases nothing.
    let released = r.h.released.borrow().len();
    r.call(op::METHOD, &[servers, 6, 0x1234]).unwrap();
    r.call(op::METHOD, &[servers, 16, 99]).unwrap();
    assert_eq!(r.h.released.borrow().len(), released);
    // A NULL response object is passed as NULL, without a host object.
    *r.h.rax.borrow_mut() = 0x99;
    r.call(op::METHOD, &[servers, 1, 480, 0]).unwrap();
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![480, 0]);
    assert_eq!(r.h.responders.borrow().len(), 4);
    // No more host objects: the method returns 0 uncalled, logged once.
    let r = Run { h: FakeHost { responders_full: true, ..FakeHost::default() }, ..with_d915() };
    let servers = r.call(op::CREATE_INTERFACE, &[SERVERS]).unwrap();
    assert_eq!(r.call(op::METHOD, &[servers, 1, 480, 0x1_4000_5000]), Ok(0));
    assert!(r.h.calls.borrow().is_empty());
    assert!(r.lines.borrow().iter().any(|l| l.contains("no more host response objects")));
}

/// D1036: the v165 versions reach the client at their Linux slots, with
/// their arguments converted as their older versions' are.
#[test]
fn the_interfaces_of_d1036_are_bridged() {
    const APPS: u64 = 0xD00;
    const FRIENDS: u64 = 0xD40;
    const STATS: u64 = 0xD80;
    const SERVERS3: u64 = 0xDC0;
    const UTILS7: u64 = 0xE00;
    let mut r = Run::new();
    r.m.put(APPS, b"STEAMAPPS_INTERFACE_VERSION009\0");
    r.m.put(FRIENDS, b"SteamFriends018\0");
    r.m.put(STATS, b"STEAMUSERSTATS_INTERFACE_VERSION013\0");
    r.m.put(SERVERS3, b"SteamMatchMakingServers003\0");
    r.m.put(UTILS7, b"SteamUtils007\0");
    r.call(op::INIT, &[1, 292030]).unwrap();
    let object = |v| {
        let o = r.call(op::CREATE_INTERFACE, &[v]).unwrap();
        assert_ne!(o, 0);
        o
    };
    let last = || r.h.calls.borrow().last().unwrap().clone();

    // GetInstalledDepots(appid, depots, max), forwarded as 008's.
    let apps = object(APPS);
    r.call(op::METHOD, &[apps, 17, 292030, 0x2000, 8]).unwrap();
    assert_eq!(last(), (0x1001, 17, vec![292030, 0x2000, 8]));
    // SetGameRenderResolution(width, height), forwarded since D1040.
    assert_eq!(r.call(op::METHOD, &[apps, 34, 1920, 1080]), Ok(0), "void");
    assert_eq!(last(), (0x1001, 34, vec![1920, 1080]));

    // SetInGameVoiceSpeaking(steamid, bool): only the bool's low byte.
    let friends = object(FRIENDS);
    r.call(op::METHOD, &[friends, 26, 0x0110_0001_0000_0042, 0xFFFF_FF01]).unwrap();
    assert_eq!(last(), (0x1002, 26, vec![0x0110_0001_0000_0042, 1]));
    // SetRichPresence(key, value).
    r.call(op::METHOD, &[friends, 41, 0x3000, 0x3100]).unwrap();
    assert_eq!(last(), (0x1002, 41, vec![0x3000, 0x3100]));

    // GetStatInt32 is MSVC's slot 1 and the Linux client's 0.
    let stats = object(STATS);
    r.call(op::METHOD, &[stats, 1, 0x3000, 0x2000]).unwrap();
    assert_eq!(last(), (0x1003, 0, vec![0x3000, 0x2000]));

    // ServerRules keeps its response object until CancelServerQuery, now 17.
    let servers = object(SERVERS3);
    *r.h.rax.borrow_mut() = 9;
    assert_eq!(r.call(op::METHOD, &[servers, 15, 1, 2, 0x1_4000_8000]), Ok(9));
    assert_eq!(r.h.responders.borrow().last(), Some(&(Responder::Rules, 0x1_4000_8000)));
    r.call(op::METHOD, &[servers, 17, 9]).unwrap();
    assert_eq!(last(), (0x1004, 17, vec![9]));
    assert_eq!(*r.h.released.borrow(), vec![1]);
    assert!(r.e.lock().queries.is_empty());

    // GetIPCountry: the client's own string, its address as it gives it.
    let utils = object(UTILS7);
    *r.h.rax.borrow_mut() = 0x7F00_1234_5678;
    assert_eq!(r.call(op::METHOD, &[utils, 4]), Ok(0x7F00_1234_5678));
    assert_eq!(last(), (0x1005, 4, vec![]));
}

/// D1039: SteamInput007 reaches the client at its slots, and nowhere else.
#[test]
fn the_interfaces_of_d1039_are_bridged() {
    const INPUT: u64 = 0xE40;
    let mut r = Run::new();
    r.m.put(INPUT, b"SteamInput007\0");
    assert_eq!(r.call(op::CREATE_INTERFACE, &[INPUT]), Err(CallError::NotLoaded));
    r.call(op::INIT, &[1, 292030]).unwrap();
    let input = r.call(op::CREATE_INTERFACE, &[INPUT]).unwrap();
    assert_ne!(input, 0);
    let last = || r.h.calls.borrow().last().unwrap().clone();

    // Init(bExplicitlyCallRunFrame): a bool, only al of the answer.
    *r.h.rax.borrow_mut() = 0xAAAA_AA01;
    assert_eq!(r.call(op::METHOD, &[input, 0, 1]), Ok(1));
    assert_eq!(last(), (0x1001, 0, vec![1]));
    // SetDualSenseTriggerEffect(handle, param): the pointer as it is, NULL too.
    assert_eq!(r.call(op::METHOD, &[input, 47, 7, 0x3000]), Ok(0), "void");
    assert_eq!(last(), (0x1001, 47, vec![7, 0x3000]));
    r.call(op::METHOD, &[input, 47, 7, 0]).unwrap();
    assert_eq!(last(), (0x1001, 47, vec![7, 0]));
    // GetDigitalActionData: two bytes at the guest's pointer; none at a bad one.
    *r.h.rax.borrow_mut() = 0x0101;
    assert_eq!(r.call(op::METHOD, &[input, 17, 7, 9, OUT]), Ok(OUT));
    assert_eq!(last(), (0x1001, 17, vec![7, 9]));
    assert_eq!(r.m.get(OUT, 2), [1, 1]);
    for bad in [0, 0x10] {
        assert_eq!(r.call(op::METHOD, &[input, 17, 7, 9, bad]), Err(CallError::Fault));
    }
    let made = r.h.calls.borrow().len();
    for slot in [48, 0x1_0000] {
        assert_eq!(r.call(op::METHOD, &[input, slot, 7]), Err(CallError::NotBridged), "slot {slot}");
    }
    assert_eq!(r.h.calls.borrow().len(), made, "nothing reached the client");
}

/// Callback `id`, `linux` bytes from the client, reaches the game as
/// `windows`, without a line in the log.
fn deliver(id: i32, linux: Vec<u8>, windows: Vec<u8>) {
    let r = Run::new();
    r.call(op::INIT, &[1, 292030]).unwrap();
    let raw = RawCallback { user: 1, id, param: 0xCCCC, size: linux.len() as i32 };
    r.h.callbacks.borrow_mut().push((raw, linux));
    assert_eq!(r.call(op::BGET_CALLBACK, &[1, OUT]), Ok(1));
    let msg = CallbackMsg::read_from(&r.m.get(OUT, CallbackMsg::SIZE)).unwrap();
    assert_eq!((msg.id, msg.size), (id, windows.len() as i32));
    let st = r.e.lock();
    let buf = &st.pending[0].1;
    let off = (msg.param - buf.as_ptr() as u64) as usize;
    assert_eq!(&buf[off..off + windows.len()], &windows[..], "callback {id}");
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1039: Steam Input's two callbacks whose packings differ reach the game
/// in the Windows layout.
#[test]
fn the_steam_input_callbacks_are_converted() {
    let (app, device, creator) =
        (292030u32.to_le_bytes(), 0x1122_3344_5566_7788u64.to_le_bytes(), 0x99AA_BBCC_DDEE_FF00u64.to_le_bytes());
    let int = |v: i32| v.to_le_bytes();

    // SteamInputConfigurationLoaded_t: the handle at 4 on Linux, at 8 on
    // Windows; two bools, then padding.
    let rest = [&creator[..], &int(3), &int(4), &[1, 0]].concat();
    deliver(
        2803,
        [&app[..], &device, &rest, &[0xEE; 2]].concat(),
        [&app[..], &[0; 4], &device, &rest, &[0; 6]].concat(),
    );
    // SteamInputGamepadSlotChange_t.
    let rest = [int(5), int(-1), int(0)].concat();
    deliver(2804, [&app[..], &device, &rest].concat(), [&app[..], &[0; 4], &device, &rest, &[0; 4]].concat());
    // SteamInputDeviceConnected_t is a handle, as it came.
    deliver(2801, device.to_vec(), device.to_vec());
}

/// D1040: User, Utils, Apps, Friends and Client methods reach the client at
/// their slots with each argument's own width; pointers go as they are; the
/// refused ones never do.
#[test]
fn the_interfaces_of_d1040_are_bridged() {
    let versions: [&[u8]; 9] = [
        b"SteamUser017\0",
        b"SteamUser023\0",
        b"SteamUtils009\0",
        b"SteamUtils011\0",
        b"STEAMAPPS_INTERFACE_VERSION006\0",
        b"STEAMAPPS_INTERFACE_VERSION009\0",
        b"SteamFriends017\0",
        b"SteamClient014\0",
        b"SteamClient023\0",
    ];
    let mut r = Run::new();
    for (n, v) in versions.iter().enumerate() {
        r.m.put(0x1_0000 + n as u64 * 64, v);
    }
    r.call(op::INIT, &[1, 292030]).unwrap();
    let [user17, user23, utils9, utils11, apps6, apps9, friends, client14, client23] =
        std::array::from_fn(|n| r.call(op::CREATE_INTERFACE, &[0x1_0000 + n as u64 * 64]).unwrap());
    // What a method returns when the client leaves `rax`, and what it got.
    let run = |object: u64, slot: u64, args: &[u64], rax: u64| {
        *r.h.rax.borrow_mut() = rax;
        let result = r.call(op::METHOD, &[&[object, slot], args].concat()).unwrap();
        let (_, linux, got) = r.h.calls.borrow().last().unwrap().clone();
        assert_eq!(u64::from(linux), slot, "no overloads");
        (result, got)
    };
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    const ID: u64 = 0x0110_0001_0000_0042;

    // The Witcher 3's two: RequestEncryptedAppTicket(data, size) and
    // GetSecondsSinceAppActive.
    assert_eq!(run(user23, 21, &[0, 0], 0x1234_5678_9ABC_DEF0), (0x1234_5678_9ABC_DEF0, vec![0, 0]));
    assert_eq!(run(utils11, 0, &[], JUNK | 7), (7, vec![]));
    // GetAuthSessionTicket: 023 takes an identity, 017 does not.
    assert_eq!(run(user23, 13, &[OUT, 1024, OUT + 8, 0], JUNK | 5), (5, vec![OUT, 1024, OUT + 8, 0]));
    assert_eq!(run(user17, 13, &[OUT, 1024, OUT + 8], JUNK | 5), (5, vec![OUT, 1024, OUT + 8]));
    // GetGameBadgeLevel(int, bool): one byte of the bool's register.
    assert_eq!(run(user23, 23, &[1, 0xFFFF_FF00], JUNK | 2), (2, vec![1, 0]));
    assert_eq!(run(user17, 22, &[1, 0xFFFF_FF05], JUNK | 2), (2, vec![1, 1]));
    // DecompressVoice's six arguments: the sixth past the five registers.
    let six = [OUT, 64, OUT + 64, 4096, OUT + 8, 24000];
    assert_eq!(run(user23, 11, &six, JUNK | 1), (1, six.to_vec()));
    // GetEncryptedAppTicket is a bool: al, whatever is above it.
    assert_eq!(run(user23, 22, &[OUT, 1024, OUT + 8], JUNK | 0xFF00).0, 0);

    // GetCurrentBatteryPower is a uint8.
    assert_eq!(run(utils11, 7, &[], JUNK | 0x1_00FF), (255, vec![]));
    assert_eq!(run(utils9, 8, &[], JUNK | 0xAA64), (100, vec![]));
    // SetGameLauncherMode(bool), IsRunningOnSteamHardware (32 bits, no bool).
    assert_eq!(run(utils11, 34, &[0xAB00], 1), (0, vec![0]));
    assert_eq!(run(utils11, 37, &[], JUNK | 0x100), (0x100, vec![]));
    assert_eq!(run(utils11, 38, &[], JUNK | 5), (5, vec![]));
    // FilterText: 011's five arguments, 009's four with a bool.
    assert_eq!(run(utils11, 31, &[4, ID, 0x3000, OUT, 64], 0).1, [4, ID, 0x3000, OUT, 64]);
    assert_eq!(run(utils9, 32, &[OUT, 64, 0x3000, 0xFF01], 0).1, [OUT, 64, 0x3000, 1]);
    // GetImageRGBA: the client writes the guest's buffer; NULL is the
    // client's to refuse.
    assert_eq!(run(utils11, 6, &[3, OUT, 4096], 0xFF01), (1, vec![3, OUT, 4096]));
    assert_eq!(run(utils11, 6, &[3, 0, 4096], 0), (0, vec![3, 0, 4096]));

    // GetInstalledDepots in 006; GetBetaInfo's eighth argument in 009.
    assert_eq!(run(apps6, 17, &[480, OUT, 8], JUNK | 1), (1, vec![480, OUT, 8]));
    let beta = [0, OUT, OUT + 4, OUT + 8, 64, OUT + 72, 64, OUT + 136];
    assert_eq!(run(apps9, 31, &beta, 1), (1, beta.to_vec()));

    // A FriendsGroupID_t is an int16, both ways; RequestUserInformation's
    // bool; the profile items of slots 76 to 79.
    assert_eq!(run(friends, 13, &[0], JUNK | 0xFFFF), (0xFFFF_FFFF, vec![0]));
    assert_eq!(run(friends, 13, &[0], JUNK | 0x1_0007), (7, vec![0]));
    assert_eq!(run(friends, 15, &[JUNK | 0x5555_FFFF], 0).1, [0xFFFF_FFFF]);
    assert_eq!(run(friends, 37, &[ID, 0xCC00], 0).1, [ID, 0]);
    assert_eq!(run(friends, 76, &[ID], JUNK), (JUNK, vec![ID]));
    assert_eq!(run(friends, 79, &[ID, 1, 5], JUNK | 9), (9, vec![ID, 1, 5]));

    // SetLocalIPBinding: an address by value in 014, by reference in 023;
    // the port is 16 bits.
    assert_eq!(run(client14, 7, &[0x7F00_0001, 0xABCD_6987], 0), (0, vec![0x7F00_0001, 0x6987]));
    assert_eq!(run(client23, 7, &[OUT, 0xABCD_6987], 0), (0, vec![OUT, 0x6987]));
    assert_eq!(run(client23, 19, &[], 0), (0, vec![]), "RunFrame");

    // Refused: nothing reaches the client, each logged once.
    let calls = r.h.calls.borrow().len();
    for _ in 0..2 {
        for (object, slot, args) in [
            (client23, 37, &[][..]),
            (client23, 28, &[0x1_4000_1000]),
            (client23, 29, &[0x1_4000_1000]),
            (user23, 5, &[OUT, 1, 0x3000]),
        ] {
            assert_eq!(r.call(op::METHOD, &[&[object, slot], args].concat()), Ok(0));
        }
    }
    assert_eq!(r.h.calls.borrow().len(), calls);
    let refused =
        |name: &str| r.lines.borrow().iter().filter(|l| l.contains(name) && l.contains("not forwarded")).count();
    assert_eq!(refused("SteamClient023::DestroyAllInterfaces"), 1);
    assert_eq!(refused("SteamUser023::TrackAppUsageEvent"), 1);
    assert_eq!(r.lines.borrow().len(), 4);
    // IsRunningUnderProton gives the Windows client's answer uncalled.
    assert_eq!(r.call(op::METHOD, &[utils11, 39]), Err(CallError::NotBridged));
    assert_eq!(r.h.calls.borrow().len(), calls);
}

/// D1046, D1051: the voice, chat, invite, account and overlay methods reach the
/// client with each argument at its place, and a method that reaches other
/// people is logged once by name.
#[test]
fn the_interfaces_of_d1046_are_bridged() {
    let versions: [&[u8]; 18] = [
        b"SteamUser017\0",
        b"SteamUser019\0",
        b"SteamUser021\0",
        b"SteamUser023\0",
        b"SteamFriends015\0",
        b"SteamFriends017\0",
        b"SteamFriends018\0",
        b"STEAMUSERSTATS_INTERFACE_VERSION011\0",
        b"STEAMUSERSTATS_INTERFACE_VERSION012\0",
        b"STEAMUSERSTATS_INTERFACE_VERSION013\0",
        b"STEAMAPPS_INTERFACE_VERSION006\0",
        b"STEAMAPPS_INTERFACE_VERSION008\0",
        b"STEAMAPPS_INTERFACE_VERSION009\0",
        b"SteamUtils007\0",
        b"SteamUtils010\0",
        b"SteamUtils011\0",
        b"SteamInput005\0",
        b"SteamController006\0",
    ];
    let mut r = Run::new();
    for (n, v) in versions.iter().enumerate() {
        r.m.put(0x1_0000 + n as u64 * 64, v);
    }
    r.call(op::INIT, &[1, 480]).unwrap();
    let o: [u64; 18] = std::array::from_fn(|n| r.call(op::CREATE_INTERFACE, &[0x1_0000 + n as u64 * 64]).unwrap());
    let (users, friends, stats, apps, utils) = (&o[..4], &o[4..7], &o[7..10], &o[10..13], &o[13..16]);
    let run = |object: u64, slot: u64, args: &[u64], rax: u64| {
        *r.h.rax.borrow_mut() = rax;
        let before = r.h.calls.borrow().len();
        let result = r.call(op::METHOD, &[&[object, slot], args].concat()).unwrap();
        assert_eq!(r.h.calls.borrow().len(), before + 1, "one call");
        let (_, linux, got) = r.h.calls.borrow().last().unwrap().clone();
        assert_eq!(u64::from(linux), slot, "no overload here");
        (result, got)
    };
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    const ID: u64 = 0x0110_0001_0000_0042;
    const TEXT: u64 = 0x3000;

    for (n, &user) in users.iter().enumerate() {
        // GetVoice: five registers, then the pointer, the size, the pointer
        // and the rate on the stack; both bools by their low byte.
        let voice = [0xFFFF_FF01, OUT, 8192, OUT + 8, 0xEE00, 0, 0, 0, 0];
        let want = [1, OUT, 8192, OUT + 8, 0, 0, 0, 0, 0];
        assert_eq!(run(user, 10, &voice, JUNK | 3), (3, want.to_vec()));
        let voice = [0xAB00, 0, 0, 0, 0x1_0002, OUT + 16, 4096, OUT + 24, 11025];
        assert_eq!(run(user, 10, &voice, 0).1, [0, 0, 0, 0, 1, OUT + 16, 4096, OUT + 24, 11025]);
        assert_eq!(run(user, 9, &[OUT, 0, 0], JUNK | 2), (2, vec![OUT, 0, 0]), "GetAvailableVoice");
        assert_eq!((run(user, 7, &[], 9), run(user, 8, &[], 9)), ((0, vec![]), (0, vec![])), "void");
        // InitiateGameConnection: the port's 16 bits, the bool on the stack.
        let connect = [OUT, 2048, ID, 0x7F00_0001, 0xABCD_6987, 0xFFFF_FF00];
        assert_eq!(run(user, 3, &connect, JUNK | 234), (234, vec![OUT, 2048, ID, 0x7F00_0001, 0x6987, 0]));
        assert_eq!(run(user, 4, &[0x7F00_0001, 0xABCD_6987], 5), (0, vec![0x7F00_0001, 0x6987]));
        let advertise = if n == 3 { 20 } else { 19 };
        assert_eq!(run(user, advertise, &[ID, 0x7F00_0001, 0xF_0050], 5), (0, vec![ID, 0x7F00_0001, 0x50]));
    }

    for (n, &f) in friends.iter().enumerate() {
        // 018 has no SetPersonaName, and past 41 no GetUserRestrictions.
        let (one, two) = if n == 2 { (1, 2) } else { (0, 0) };
        if n < 2 {
            assert_eq!(run(f, 1, &[TEXT], JUNK | 9), (JUNK | 9, vec![TEXT]), "SetPersonaName: a call handle");
        }
        assert_eq!(run(f, 49 - two, &[ID, TEXT], JUNK | 0xFF01), (1, vec![ID, TEXT]), "InviteUserToGame");
        assert_eq!(run(f, 54 - two, &[ID], ID + 1), (ID + 1, vec![ID]), "JoinClanChatRoom");
        assert_eq!(run(f, 58 - two, &[ID, TEXT], JUNK | 0xFF00), (0, vec![ID, TEXT]), "SendClanChatMessage");
        // GetClanChatMessage's CSteamID pointer is the sixth argument.
        let message = [ID, 3, OUT, 256, OUT + 256, OUT + 264];
        assert_eq!(run(f, 59 - two, &message, JUNK | 12), (12, message.to_vec()));
        assert_eq!(run(f, 64 - two, &[0xFF00], 1), (1, vec![0]), "SetListenForFriendsMessages");
        assert_eq!(run(f, 65 - two, &[ID, TEXT], 1), (1, vec![ID, TEXT]), "ReplyToFriendMessage");
        let message = [ID, 3, OUT, 256, OUT + 256];
        assert_eq!(run(f, 66 - two, &message, JUNK | 12), (12, message.to_vec()));
        assert_eq!(run(f, 43 - two, &[TEXT, TEXT + 8], 1), (1, vec![TEXT, TEXT + 8]), "SetRichPresence");
        // 015 passes the page alone, whatever the next register holds.
        let page = run(f, 30 - one, &[TEXT, 1], 1);
        assert_eq!(page, (0, if n == 0 { vec![TEXT] } else { vec![TEXT, 1] }));
    }

    for (n, &s) in stats.iter().enumerate() {
        let down = u64::from(n == 2);
        assert_eq!(run(s, 22 - down, &[TEXT, 2, 1], ID), (ID, vec![TEXT, 2, 1]), "FindOrCreateLeaderboard");
        // UploadLeaderboardScore(board, method, score, details, count).
        let score = [7, 1, 0xFFFF_FFFF, OUT, 4];
        assert_eq!(run(s, 31 - down, &score, ID), (ID, score.to_vec()));
        assert_eq!(run(s, 32 - down, &[7, ID], ID), (ID, vec![7, ID]), "AttachLeaderboardUGC");
        assert_eq!(run(s, 8 - down, &[TEXT], JUNK | 0xFF01), (1, vec![TEXT]), "ClearAchievement");
        assert_eq!(run(s, 21 - down, &[JUNK | 0xAB01], JUNK | 0xFF00), (0, vec![1]), "ResetAllStats");
        assert_eq!(run(s, 21 - down, &[0xFFFF_FF00], 1), (1, vec![0]), "ResetAllStats");
    }
    for (n, &a) in apps.iter().enumerate() {
        for slot in [12, 13, 14] {
            assert_eq!(run(a, slot, &[480], 9), (0, vec![480]), "a DLC, or its key");
        }
        assert_eq!(run(a, 16, &[JUNK | 0xAB01], JUNK | 0xFF01), (1, vec![1]), "MarkContentCorrupt");
        assert_eq!(run(a, 16, &[0xFFFF_FF00], JUNK | 0xFF00), (0, vec![0]), "MarkContentCorrupt");
        if n > 0 {
            assert_eq!(run(a, 24, &[], 9), (0, vec![]), "RequestAllProofOfPurchaseKeys");
            assert_eq!(run(a, 32, &[TEXT], JUNK | 0xFF01), (1, vec![TEXT]), "SetActiveBeta");
            assert_eq!(run(a, 32, &[0], 0xFF00), (0, vec![0]), "SetActiveBeta");
        }
    }
    for (n, &u) in utils.iter().enumerate() {
        let down = u64::from(n == 2);
        // IsOverlayEnabled and BOverlayNeedsPresent: the client's bool.
        for slot in [17, 18] {
            assert_eq!(run(u, slot - down, &[], JUNK | 0xFF00), (0, vec![]));
            assert_eq!(run(u, slot - down, &[], JUNK | 0xFF01), (1, vec![]));
        }
        let input = [0, 1, TEXT, 32, 0];
        assert_eq!(run(u, 20 - down, &input, 1), (1, input.to_vec()), "ShowGamepadTextInput");
        assert_eq!(run(u, 21 - down, &[], JUNK | 6), (6, vec![]), "a uint32");
        assert_eq!(run(u, 22 - down, &[OUT, 6], 0xFF01), (1, vec![OUT, 6]));
    }
    for (object, slot) in [(o[16], 36), (o[17], 4)] {
        assert_eq!(run(object, slot, &[ID], 1), (1, vec![ID]), "ShowBindingPanel");
    }

    // Each method that reaches other people once by its name, with nothing it
    // was called with; no other line.
    let social: Vec<String> = r.lines.borrow_mut().drain(..).collect();
    assert_eq!(social.len(), 4 * 3 + 3 * 5 + 2 + 3 * 3, "{social:?}");
    assert_eq!(
        social.iter().filter(|l| l.contains("SteamUser021::AdvertiseGame reaches other people")).count(),
        1,
        "{social:?}"
    );
    for l in &social {
        assert!(l.ends_with(" reaches other people; it is forwarded (D1046)"), "{l}");
        assert!(!l.contains("Voice") && !l.contains("::Get"), "{l}");
    }
}

/// D1046: a call that does not reach the client is not reported as one that
/// reached other people, and a lobby's method, forwarded since D915, is.
#[test]
fn only_a_call_that_is_made_is_reported() {
    let r = with_d915();
    let net = r.call(op::CREATE_INTERFACE, &[NETWORKING]).unwrap();
    // CreateConnectionSocket(address by value, port, timeout), a NULL copy.
    let slot = steam::interface(steam::interface_index(b"SteamNetworking006").unwrap())
        .and_then(|i| i.methods.iter().find(|m| m.name == "CreateConnectionSocket"))
        .unwrap()
        .slot;
    assert_eq!(r.call(op::METHOD, &[net, u64::from(slot), 0, 27015, 5]), Err(CallError::Fault));
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
    let lobbies = r.call(op::CREATE_INTERFACE, &[MATCHMAKING]).unwrap();
    for _ in 0..2 {
        r.call(op::METHOD, &[lobbies, 14, 0x3000]).unwrap();
    }
    assert_eq!(
        *r.lines.borrow(),
        ["steam: SteamMatchMaking009::JoinLobby reaches other people; it is forwarded (D1046)"]
    );
}

/// D1046: the clan chat and friend message callbacks reach the game as they
/// came, and JoinClanChatRoom's result goes into the guest's own buffer.
#[test]
fn the_callbacks_of_d1046_are_converted() {
    for (id, size) in [(335, 16), (338, 20), (339, 16), (340, 18), (341, 1), (343, 12)] {
        let bytes: Vec<u8> = (1..=size).collect();
        deliver(id, bytes.clone(), bytes);
    }
    let mut r = Run::new();
    r.call(op::INIT, &[1, 480]).unwrap();
    assert_eq!(call_result(&mut r, [0x55, OUT, 12, 342, 0]), Ok(1));
    assert_eq!(r.h.results.borrow().last().unwrap(), &Some((OUT, 12)));
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1047: the small interfaces' methods reach the client with each argument at
/// its place: a bool by its low byte, a float in a float register, two file
/// names converted at once; a float comes back; none is reported as reaching
/// other people.
#[test]
fn the_interfaces_of_d1047_are_bridged() {
    let versions = [
        "STEAMSCREENSHOTS_INTERFACE_VERSION003",
        "STEAMAPPLIST_INTERFACE_VERSION001",
        "STEAMMUSIC_INTERFACE_VERSION001",
        "STEAMMUSICREMOTE_INTERFACE_VERSION001",
        "STEAMPARENTALSETTINGS_INTERFACE_VERSION001",
        "STEAMVIDEO_INTERFACE_V002",
        "STEAMVIDEO_INTERFACE_V007",
        "STEAMTIMELINE_INTERFACE_V001",
        "STEAMTIMELINE_INTERFACE_V004",
    ];
    let mut r = Run::new();
    for (n, v) in versions.iter().enumerate() {
        r.m.put(0x1_0000 + n as u64 * 64, format!("{v}\0").as_bytes());
    }
    r.m.put(0x3000, &wide(r"C:\shots\a.png"));
    r.m.put(0x3100, &wide(""));
    r.call(op::INIT, &[1, 480]).unwrap();
    let [shots, list, music, remote, parental, video2, video7, line1, line4] =
        std::array::from_fn(|n| r.call(op::CREATE_INTERFACE, &[0x1_0000 + n as u64 * 64]).unwrap());
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    const TEXT: u64 = 0x4000;
    const EVENT: u64 = 0x7_0000_0001;
    // A method without floats: its result, and what the client got.
    let run = |object: u64, slot: u64, args: &[u64], rax: u64| {
        *r.h.rax.borrow_mut() = rax;
        let before = r.h.calls.borrow().len();
        let result = r.call(op::METHOD, &[&[object, slot], args].concat()).unwrap();
        assert_eq!(r.h.calls.borrow().len(), before + 1, "one call");
        let (_, linux, got) = r.h.calls.borrow().last().unwrap().clone();
        assert_eq!(u64::from(linux), slot);
        (result, got)
    };
    // One with floats: its result, the integers and the floats.
    let float = |object: u64, slot: u64, args: &[u64], rax: u64| {
        *r.h.rax.borrow_mut() = rax;
        let result = r.call(op::METHOD, &[&[object, slot], args].concat()).unwrap();
        let (_, linux, ints, floats, stack, place) = r.h.by_class.borrow().last().unwrap().clone();
        assert_eq!((u64::from(linux), stack), (slot, vec![]));
        (result, ints, floats, place)
    };
    let b32 = |v: f32| u64::from(v.to_bits());
    let rax = || "rax".to_string();

    // Screenshots: the picture and the thumbnail each by a pointer of the
    // host's; an empty thumbnail stays a string, NULL stays NULL.
    let (handle, got) = run(shots, 1, &[0x3000, 0x3000, 1920, 1080], JUNK | 7);
    assert_eq!((handle, &got[2..]), (7, &[1920, 1080][..]));
    assert!(got[0] != 0x3000 && got[1] != 0x3000 && got[0] != got[1]);
    assert_eq!(r.paths.borrow_mut().drain(..).collect::<Vec<_>>(), [r"C:\shots\a.png"; 2]);
    assert_eq!(run(shots, 1, &[0x3000, 0, 1, 1], 7).1[1], 0);
    assert!(![0, 0x3100].contains(&run(shots, 1, &[0x3000, 0x3100, 1, 1], 7).1[1]));
    let (_, got) = run(shots, 8, &[2, 0x3000, 0x3000], 8);
    assert!(got[0] == 2 && got[1] != 0x3000 && got[2] != 0x3000);
    assert_eq!(r.paths.borrow_mut().drain(..).count(), 4);
    assert_eq!(run(shots, 0, &[OUT, 12, 2, 2], JUNK | 9), (9, vec![OUT, 12, 2, 2]));
    assert_eq!(run(shots, 3, &[0xFF00], 1), (0, vec![0]), "HookScreenshots");
    assert_eq!(run(shots, 5, &[7, 0x0110_0001_0000_0042], 1), (1, vec![7, 0x0110_0001_0000_0042]));
    assert_eq!(run(shots, 7, &[], JUNK | 0xFF00), (0, vec![]));

    // Music: a float each way; NaN's bits as they are.
    assert_eq!(float(music, 7, &[JUNK | b32(0.25)], 1), (0, vec![], vec![b32(0.25)], rax()));
    for bits in [b32(0.5), 0x7FC0_1234] {
        *r.h.xmm0.borrow_mut() = JUNK | bits;
        assert_eq!(float(music, 8, &[], 1), (bits, vec![], vec![], "xmm0".into()));
    }
    assert_eq!(run(music, 2, &[], JUNK | 3), (3, vec![]), "GetPlaybackStatus");
    assert_eq!(float(remote, 15, &[b32(1.0)], 0xFF00), (0, vec![], vec![b32(1.0)], rax()));
    assert_eq!(run(remote, 24, &[JUNK | 1, 2, TEXT], 1), (1, vec![JUNK | 1, 2, TEXT]), "SetQueueEntry");
    for slot in [3, 6, 7, 8, 9, 10, 11, 13, 14, 17] {
        assert_eq!(run(remote, slot, &[0xFF00], 1), (1, vec![0]), "slot {slot}'s bool");
    }

    for slot in 2..6 {
        assert_eq!(run(parental, slot, &[480], 0xFF01), (1, vec![480]));
    }
    for video in [video2, video7] {
        assert_eq!(run(video, 0, &[480], 5), (0, vec![480]));
        assert_eq!(run(video, 1, &[OUT], JUNK | 0xFF00), (0, vec![OUT]));
        assert_eq!(run(video, 3, &[480, 0, OUT], 0xFF01), (1, vec![480, 0, OUT]));
    }

    // Timeline: the floats by class, the clip priority after them.
    assert_eq!(float(line1, 0, &[TEXT, b32(-2.0)], 1), (0, vec![TEXT], vec![b32(-2.0)], rax()));
    let event = [TEXT, TEXT + 8, TEXT + 16, 5, b32(-1.0), b32(0.0), 2];
    let ints = vec![TEXT, TEXT + 8, TEXT + 16, 5, 2];
    assert_eq!(float(line1, 2, &event, EVENT), (0, ints.clone(), vec![b32(-1.0), b32(0.0)], rax()));
    assert_eq!(float(line4, 4, &event, EVENT), (EVENT, ints.clone(), vec![b32(-1.0), b32(0.0)], rax()));
    let event = [TEXT, TEXT + 8, TEXT + 16, 5, b32(-1.0), 2];
    for slot in [3, 5] {
        assert_eq!(float(line4, slot, &event, EVENT), (EVENT, ints.clone(), vec![b32(-1.0)], rax()));
    }
    assert_eq!(float(line4, 7, &[EVENT, b32(1.5)], 1), (0, vec![EVENT], vec![b32(1.5)], rax()));
    // UpdateRangeTimelineEvent's clip priority is the first stack word.
    let update = [EVENT, TEXT, TEXT + 8, TEXT + 16, 5, 2];
    assert_eq!(run(line4, 6, &update, 1), (0, update.to_vec()));
    assert_eq!(run(line4, 13, &[TEXT], EVENT), (EVENT, vec![TEXT]), "a call handle");

    assert_eq!(run(list, 1, &[OUT, 16], JUNK), (0, vec![OUT, 16]));
    assert_eq!(run(list, 2, &[480, OUT, 64], !0), (0xFFFF_FFFF, vec![480, OUT, 64]));
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// The client's ISteamAppList::GetAppInstallDir (observed, D1047): a NUL at
/// the buffer and -1; for app 480 a folder, as a client that knew one would
/// answer.
extern "C" fn list_install_dir(_this: u64, app: u64, out: &mut [u8; 4096], _size: u64) -> u64 {
    if app == 480 {
        out[..11].copy_from_slice(b"/lib/Game \0");
        return 0xDEAD_BEEF_0000_000B;
    }
    out[0] = 0;
    0xDEAD_BEEF_FFFF_FFFF
}

/// D1047: an `i32` count is the DOS path's as a `u32` one is; a negative one is
/// the client's and stays, with the string it left.
#[test]
fn a_negative_length_is_the_clients_answer() {
    let (r, list) = with_real(b"STEAMAPPLIST_INTERFACE_VERSION001\0", &[(3, list_install_dir as *const () as usize)]);
    let app = |app: u64, at: u64, size: u64| {
        r.m.write(OUT, &[0xEE; 16]).unwrap();
        (r.call(op::METHOD, &[list, 3, app, at, size]), r.m.get(OUT, 14))
    };
    assert_eq!(app(480, OUT, 1024), (Ok(13), b"Z:\\lib\\Game \0\xEE".to_vec()));
    assert_eq!(app(480, OUT, 3), (Ok(13), [&b"Z:\0"[..], &[0xEE; 11]].concat()), "the whole path's length");
    assert_eq!(app(480, OUT, 0xFFFF_FFFF), (Ok(13), vec![0xEE; 14]), "a negative size is no room");
    let ask = |at: u64, size: u64| {
        let (result, bytes) = app(481, at, size);
        (result, bytes[..2].to_vec())
    };
    const NONE: u64 = 0xFFFF_FFFF;
    assert_eq!(ask(OUT, 1024), (Ok(NONE), vec![0, 0xEE]));
    assert_eq!(ask(OUT, 1), (Ok(NONE), vec![0, 0xEE]));
    for (at, size) in [(OUT, 0), (0, 1024), (OUT, 0xFFFF_FFFF)] {
        assert_eq!(ask(at, size), (Ok(NONE), vec![0xEE, 0xEE]), "no room");
    }
    assert_eq!(ask(0x100, 1024).0, Err(CallError::Fault), "an unwritable buffer");
    assert!(r.lines.borrow().is_empty());
}

/// D1047: the callbacks of the small interfaces reach the game as they came, and
/// the timeline's call results in the Windows layout: the event's bool moved
/// to 8 of 16 bytes.
#[test]
fn the_callbacks_of_d1047_are_converted() {
    for (id, size) in [(2301, 8), (2302, 1), (4001, 1), (4002, 4), (4604, 1), (4605, 4), (4624, 8), (5001, 1)] {
        let bytes: Vec<u8> = (1..=size).collect();
        deliver(id, bytes.clone(), bytes);
    }
    let url: Vec<u8> = (0..264).map(|n| n as u8).collect();
    deliver(4611, url.clone(), url);

    let event = 0x7_0000_0001u64.to_le_bytes();
    let linux = [&event[..], &[1, 0xEE, 0xEE, 0xEE]].concat();
    let mut r = Run { h: FakeHost { result: linux, ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 480]).unwrap();
    assert_eq!(call_result(&mut r, [0x55, OUT, 16, 6002, 0]), Ok(1));
    assert_eq!(r.m.get(OUT, 17), [&event[..], &[1, 0, 0, 0, 0, 0, 0, 0, 0xEE]].concat());
    // The phase's result is the same on both sides: the guest's own buffer.
    assert_eq!(call_result(&mut r, [0x55, OUT, 88, 6001, 0]), Ok(1));
    assert_eq!(r.h.results.borrow().last().unwrap(), &Some((OUT, 88)));
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1048: every ISteamHTTP method, in both versions, reaches the client with its
/// arguments at their places and the guest's own pointers, NULL too; a bool
/// is its low byte, a handle 32 bits; nothing is logged, not even once.
#[test]
fn the_interfaces_of_d1048_are_bridged() {
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    const REQUEST: u64 = JUNK | 7; // As MSVC may leave a uint32's upper half.
    const CONTEXT: u64 = 0x1122_3344_5566_7788;
    const TEXT: u64 = 0x4000;
    // The arguments of each slot. 17's bool and 22's have junk above the low
    // byte, which the client does not get.
    let slots: [&[u64]; 25] = [
        &[1, TEXT],
        &[REQUEST, CONTEXT],
        &[REQUEST, 10],
        &[REQUEST, TEXT, TEXT + 8],
        &[REQUEST, TEXT, TEXT + 8],
        &[REQUEST, OUT],
        &[REQUEST, OUT],
        &[REQUEST],
        &[REQUEST],
        &[REQUEST, TEXT, OUT],
        &[REQUEST, TEXT, OUT, 64],
        &[REQUEST, OUT],
        &[REQUEST, OUT, 64],
        &[REQUEST, 128, OUT, 64],
        &[REQUEST],
        &[REQUEST, OUT],
        &[REQUEST, TEXT, OUT, 64],
        &[0xFF01],
        &[REQUEST],
        &[REQUEST, TEXT, TEXT + 8, TEXT + 16],
        &[REQUEST, 9],
        &[REQUEST, TEXT],
        &[REQUEST, 0xFF00],
        &[REQUEST, 15_000],
        &[REQUEST, OUT],
    ];
    let mut r = Run::new();
    r.m.put(0x3000, b"STEAMHTTP_INTERFACE_VERSION002\0");
    r.m.put(0x3100, b"STEAMHTTP_INTERFACE_VERSION003\0");
    r.call(op::INIT, &[1, 480]).unwrap();
    for version in [0x3000, 0x3100] {
        let http = r.call(op::CREATE_INTERFACE, &[version]).unwrap();
        let run = |slot: usize, args: &[u64], rax: u64| {
            *r.h.rax.borrow_mut() = rax;
            let result = r.call(op::METHOD, &[&[http, slot as u64], args].concat()).unwrap();
            let (_, linux, got) = r.h.calls.borrow().last().unwrap().clone();
            assert_eq!(usize::from(linux), slot);
            (result, got)
        };
        for (slot, args) in slots.iter().enumerate() {
            let mut want = args.to_vec();
            match slot {
                17 => want[0] = 1,
                22 => want[1] = 0,
                _ => {}
            }
            let handle = matches!(slot, 0 | 17);
            let (result, got) = run(slot, args, JUNK | 0x1FF01);
            assert_eq!((result, got), (if handle { 0x1FF01 } else { 1 }, want), "slot {slot}");
            assert_eq!(run(slot, args, JUNK | 0xFF00).0, if handle { 0xFF00 } else { 0 }, "slot {slot}");
        }
        // What the reference allows to be NULL, and what it answers false to,
        // is the client's to see.
        assert_eq!(run(21, &[7, 0], 1), (1, vec![7, 0]), "no user agent info");
        assert_eq!(run(5, &[7, 0], 0), (0, vec![7, 0]), "no place for the call");
        assert_eq!(run(16, &[7, TEXT, 0, 0], 0), (0, vec![7, TEXT, 0, 0]), "no body");
        // 25 is past the last slot.
        assert_eq!(r.call(op::METHOD, &[http, 25, 7]), Err(CallError::NotBridged));
    }
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1048: ISteamHTTP's callbacks in the Windows layout: the context value moves
/// from 4 to 8, what follows with it, and the bytes between are zero.
#[test]
fn the_callbacks_of_d1048_are_converted() {
    let (request, context) = (7u32.to_le_bytes(), 0x1122_3344_5566_7788u64.to_le_bytes());
    let head = [&request[..], &[0; 4], &context].concat();
    let numbers = [&128u32.to_le_bytes()[..], &64u32.to_le_bytes()].concat();
    deliver(2102, [&request[..], &context].concat(), head.clone());
    deliver(2103, [&request[..], &context, &numbers].concat(), [&head[..], &numbers].concat());

    // The result of a call is announced with the size the game gives for it.
    let call = 0x55u64.to_le_bytes();
    let done = |size: u32| [&call[..], &2101i32.to_le_bytes(), &size.to_le_bytes()].concat();
    deliver(703, done(24), done(32));

    let answer = [&200u32.to_le_bytes()[..], &81u32.to_le_bytes()].concat();
    let linux = [&request[..], &context, &[1, 0xEE, 0xEE, 0xEE], &answer].concat();
    let mut r = Run { h: FakeHost { result: linux, ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 480]).unwrap();
    assert_eq!(call_result(&mut r, [0x55, OUT, 32, 2101, 0]), Ok(1));
    assert_eq!(r.m.get(OUT, 33), [&head[..], &[1, 0, 0, 0], &answer, &[0, 0, 0, 0, 0xEE]].concat());
    assert_eq!(call_result(&mut r, [0x55, 0x10, 32, 2101, 0]), Err(CallError::Fault), "a bad pointer");
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1049, D1051: every method of the five ISteamUGC versions reaches the client
/// at its Linux slot with each argument at its place, a bool by its low byte;
/// what others can see on the workshop is logged once by name.
#[test]
fn the_interfaces_of_d1049_are_bridged() {
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    const QUERY: u64 = 0x1122_3344_5566_7788;
    const ITEM: u64 = 0x99AA_BBCC;
    const TEXT: u64 = 0x4000;
    const FALSE: u64 = 0xFFFF_FF00;
    const TRUE: u64 = 0xAB01;
    // What the method answers when the client leaves 0x1FF01 under junk.
    const BOOL: u64 = 1;
    const INT: u64 = 0x1_FF01;
    const LONG: u64 = JUNK | INT;
    let query = |last: u64| vec![QUERY, 3, last];
    // Name, answer, arguments. A bool's junk is what the client does not get.
    let rows: Vec<(&str, u64, Vec<u64>)> = vec![
        ("CreateQueryUserUGCRequest", LONG, vec![42, 0, 1, 2, 480, 481, 1]),
        ("CreateQueryAllUGCRequest", LONG, vec![0, 1, 480, 481, 1]),
        ("CreateQueryAllUGCRequestPage", LONG, vec![0, 1, 480, 481, 1]),
        ("CreateQueryAllUGCRequestCursor", LONG, vec![0, 1, 480, 481, TEXT]),
        ("CreateQueryUGCDetailsRequest", LONG, vec![OUT, 2]),
        ("SendQueryUGCRequest", LONG, vec![QUERY]),
        ("GetQueryUGCNumTags", INT, vec![QUERY, 3]),
        ("GetQueryUGCTag", BOOL, vec![QUERY, 3, 1, OUT, 64]),
        ("GetQueryUGCTagDisplayName", BOOL, vec![QUERY, 3, 1, OUT, 64]),
        ("GetQueryUGCPreviewURL", BOOL, vec![QUERY, 3, OUT, 64]),
        ("GetQueryUGCMetadata", BOOL, vec![QUERY, 3, OUT, 64]),
        ("GetQueryUGCChildren", BOOL, vec![QUERY, 3, OUT, 64]),
        ("GetQueryUGCStatistic", BOOL, vec![QUERY, 3, 1, OUT]),
        ("GetQueryUGCNumAdditionalPreviews", INT, vec![QUERY, 3]),
        ("GetQueryUGCAdditionalPreview", BOOL, vec![QUERY, 3, 1, OUT, 64, OUT + 64, 32, OUT + 96]),
        ("GetQueryUGCNumKeyValueTags", INT, vec![QUERY, 3]),
        ("GetQueryFirstUGCKeyValueTag", BOOL, vec![QUERY, 3, TEXT, OUT, 64]),
        ("GetQueryUGCKeyValueTag", BOOL, vec![QUERY, 3, 1, OUT, 64, OUT + 64, 32]),
        ("GetNumSupportedGameVersions", INT, vec![QUERY, 3]),
        ("GetSupportedGameVersionData", BOOL, vec![QUERY, 3, 1, OUT, OUT + 64, 64]),
        ("GetQueryUGCContentDescriptors", INT, vec![QUERY, 3, OUT, 8]),
        ("ReleaseQueryUGCRequest", BOOL, vec![QUERY]),
        ("AddRequiredTag", BOOL, vec![QUERY, TEXT]),
        ("AddRequiredTagGroup", BOOL, vec![QUERY, OUT]),
        ("AddExcludedTag", BOOL, vec![QUERY, TEXT]),
        ("SetReturnOnlyIDs", BOOL, vec![QUERY, FALSE]),
        ("SetReturnKeyValueTags", BOOL, vec![QUERY, TRUE]),
        ("SetReturnLongDescription", BOOL, vec![QUERY, FALSE]),
        ("SetReturnMetadata", BOOL, vec![QUERY, TRUE]),
        ("SetReturnChildren", BOOL, vec![QUERY, FALSE]),
        ("SetReturnAdditionalPreviews", BOOL, vec![QUERY, TRUE]),
        ("SetReturnTotalOnly", BOOL, vec![QUERY, FALSE]),
        ("SetReturnPlaytimeStats", BOOL, vec![QUERY, 7]),
        ("SetLanguage", BOOL, vec![QUERY, TEXT]),
        ("SetAllowCachedResponse", BOOL, vec![QUERY, 60]),
        ("SetAdminQuery", BOOL, vec![QUERY, FALSE]),
        ("SetCloudFileNameFilter", BOOL, vec![QUERY, TEXT]),
        ("SetMatchAnyTag", BOOL, vec![QUERY, TRUE]),
        ("SetSearchText", BOOL, vec![QUERY, TEXT]),
        ("SetRankedByTrendDays", BOOL, vec![QUERY, 7]),
        ("SetTimeCreatedDateRange", BOOL, query(4)),
        ("SetTimeUpdatedDateRange", BOOL, query(5)),
        ("AddRequiredKeyValueTag", BOOL, vec![QUERY, TEXT, TEXT + 8]),
        ("RequestUGCDetails", LONG, vec![ITEM, 60]),
        ("GetItemUpdateProgress", INT, vec![QUERY, OUT, OUT + 8]),
        ("GetUserItemVote", LONG, vec![ITEM]),
        ("SubscribeItem", LONG, vec![ITEM]),
        ("UnsubscribeItem", LONG, vec![ITEM]),
        ("GetItemState", INT, vec![ITEM]),
        ("GetItemDownloadInfo", BOOL, vec![ITEM, OUT, OUT + 8]),
        ("DownloadItem", BOOL, vec![ITEM, FALSE]),
        ("SuspendDownloads", 0, vec![TRUE]),
        ("StartPlaytimeTracking", LONG, vec![OUT, 2]),
        ("StopPlaytimeTracking", LONG, vec![OUT, 2]),
        ("StopPlaytimeTrackingForAllItems", LONG, vec![]),
        ("GetAppDependencies", LONG, vec![ITEM]),
        ("ShowWorkshopEULA", BOOL, vec![]),
        ("GetWorkshopEULAStatus", LONG, vec![]),
        ("GetUserContentDescriptorPreferences", INT, vec![OUT, 8]),
        ("SetItemsDisabledLocally", BOOL, vec![OUT, 2, FALSE]),
        ("SetSubscriptionsLoadOrder", BOOL, vec![OUT, 2]),
        ("MarkDownloadedItemAsUnused", BOOL, vec![ITEM]),
        ("GetNumDownloadedItems", INT, vec![]),
        ("GetDownloadedItems", INT, vec![OUT, 8]),
        ("CreateItem", LONG, vec![JUNK | 480, JUNK | 2]),
        ("StartItemUpdate", LONG, vec![JUNK | 480, ITEM]),
        ("SetItemTitle", BOOL, vec![QUERY, TEXT]),
        ("SetItemDescription", BOOL, vec![QUERY, TEXT]),
        ("SetItemUpdateLanguage", BOOL, vec![QUERY, TEXT]),
        ("SetItemMetadata", BOOL, vec![QUERY, 0]),
        ("SetItemVisibility", BOOL, vec![QUERY, JUNK | 2]),
        ("SetAllowLegacyUpload", BOOL, vec![QUERY, FALSE]),
        ("RemoveAllItemKeyValueTags", BOOL, vec![QUERY]),
        ("RemoveItemKeyValueTags", BOOL, vec![QUERY, TEXT]),
        ("AddItemKeyValueTag", BOOL, vec![QUERY, TEXT, TEXT + 8]),
        ("AddItemPreviewVideo", BOOL, vec![QUERY, TEXT]),
        ("UpdateItemPreviewVideo", BOOL, vec![QUERY, JUNK | 3, TEXT]),
        ("RemoveItemPreview", BOOL, vec![QUERY, JUNK | 3]),
        ("AddContentDescriptor", BOOL, vec![QUERY, JUNK | 1]),
        ("RemoveContentDescriptor", BOOL, vec![QUERY, JUNK | 1]),
        ("SetRequiredGameVersions", BOOL, vec![QUERY, TEXT, TEXT + 8]),
        ("SubmitItemUpdate", LONG, vec![QUERY, TEXT]),
        ("SetUserItemVote", LONG, vec![ITEM, FALSE]),
        ("AddItemToFavorites", LONG, vec![JUNK | 480, ITEM]),
        ("RemoveItemFromFavorites", LONG, vec![JUNK | 480, ITEM]),
        ("AddDependency", LONG, vec![ITEM, ITEM + 1]),
        ("RemoveDependency", LONG, vec![ITEM, ITEM + 1]),
        ("AddAppDependency", LONG, vec![ITEM, JUNK | 480]),
        ("RemoveAppDependency", LONG, vec![ITEM, JUNK | 480]),
        ("DeleteItem", LONG, vec![ITEM]),
    ];
    // Those with a test of their own.
    let other = [
        "GetQueryUGCResult",
        "GetItemInstallInfo",
        "BInitWorkshopForGameServer",
        "SetItemContent",
        "SetItemPreview",
        "AddItemPreviewFile",
        "UpdateItemPreviewFile",
    ];
    for (n, slots) in [(10, 74), (15, 84), (16, 86), (20, 94), (21, 99)] {
        let version = format!("STEAMUGC_INTERFACE_VERSION{n:03}\0");
        let mut r = Run::new();
        r.m.put(0x1_0000, version.as_bytes());
        r.m.put(0x3000, &wide(r"C:\Workshop\48"));
        r.m.put(0x3100, &wide(r"Q:\nowhere"));
        r.call(op::INIT, &[1, 480]).unwrap();
        let ugc = r.call(op::CREATE_INTERFACE, &[0x1_0000]).unwrap();
        let (i, _) = object::decode(ugc).unwrap();
        *r.h.rax.borrow_mut() = LONG;
        let run = |slot: u16, args: &[u64]| {
            let before = r.h.calls.borrow().len();
            let result = r.call(op::METHOD, &[&[ugc, u64::from(slot)], args].concat());
            (result, r.h.calls.borrow()[before..].to_vec())
        };
        for slot in 0..slots {
            let m = steam::method(i, slot).unwrap();
            // The pairs MSVC lays out the other way round.
            let linux = match (n, slot) {
                (10, _) => slot,
                (_, 1 | 16) => slot + 1,
                (_, 2 | 17) => slot - 1,
                _ => slot,
            };
            assert_eq!(m.linux, linux, "{n} {}", m.name);
            let (answer, args) = match m.name {
                "GetNumSubscribedItems" if n == 21 => (INT, vec![TRUE]),
                "GetNumSubscribedItems" => (INT, vec![]),
                "GetSubscribedItems" if n == 21 => (INT, vec![OUT, 8, FALSE]),
                "GetSubscribedItems" => (INT, vec![OUT, 8]),
                "SetItemTags" if n >= 20 => (BOOL, vec![QUERY, OUT, TRUE]),
                "SetItemTags" => (BOOL, vec![QUERY, OUT]),
                name if other.contains(&name) => continue,
                name => {
                    let row = rows.iter().find(|r| r.0 == name).unwrap_or_else(|| panic!("{n} {name}"));
                    (row.1, row.2.clone())
                }
            };
            let want = args
                .iter()
                .map(|&a| {
                    if a == FALSE {
                        0
                    } else if a == TRUE {
                        1
                    } else {
                        a
                    }
                })
                .collect();
            let object = 0x1000 + *r.h.next.borrow();
            assert_eq!(run(slot, &args), (Ok(answer), vec![(object, linux, want)]), "{n} {}", m.name);
        }
        // An item made, submitted and deleted, a vote, two for the favourites,
        // four for the dependencies: a line each, and no other line.
        let social: Vec<String> = r.lines.borrow_mut().drain(..).collect();
        assert_eq!(social.len(), 10, "{social:?}");
        assert!(social.iter().all(|l| l.contains("STEAMUGC") && l.contains(" reaches other people")), "{social:?}");

        // The game server's workshop folder: its host path, NULL as NULL, a
        // name without one uncalled.
        let named = |name| (0..slots).find(|&s| steam::method(i, s).unwrap().name == name).unwrap();
        let init = named("BInitWorkshopForGameServer");
        let (answer, calls) = run(init, &[480, 0x3000]);
        assert_eq!((answer, calls.len(), calls[0].2[0]), (Ok(1), 1, 480));
        assert!(![0, 0x3000].contains(&calls[0].2[1]), "the host's own name");
        assert_eq!(*r.paths.borrow(), [r"C:\Workshop\48"]);
        assert_eq!(run(init, &[480, 0]).1[0].2, [480, 0]);
        assert_eq!(run(init, &[480, 0x3100]), (Ok(0), vec![]));
        assert_eq!(run(init, &[480, 0xDEAD_0000]), (Err(CallError::Fault), vec![]));
        assert_eq!(r.lines.borrow().len(), 1, "the name without a host path");
        assert_eq!(r.call(op::METHOD, &[ugc, u64::from(slots)]), Err(CallError::NotBridged), "past the last slot");
    }
}

const UPDATE: u64 = 0x99AA_BBCC_DDEE_FF00;

/// SetItemContent and SetItemPreview, AddItemPreviewFile, UpdateItemPreviewFile
/// as the client has them: a name for [`takes_name`], behind the update.
extern "C" fn takes_item_name(this: u64, update: u64, name: u64) -> u64 {
    assert_eq!(update, UPDATE);
    takes_name(this, name);
    0xFF01
}

extern "C" fn takes_preview_name(this: u64, update: u64, name: u64, kind: u32) -> u64 {
    assert_eq!(kind, 3);
    takes_item_name(this, update, name)
}

extern "C" fn takes_later_preview_name(this: u64, update: u64, index: u32, name: u64) -> u64 {
    takes_preview_name(this, update, name, index)
}

/// D1051: in every ISteamUGC version the four file names of an item's update
/// reach the client as host paths, a folder like a file; NULL and "" stay, and
/// a name without a host path or a bad pointer never reaches it.
#[test]
fn the_interfaces_of_d1051_are_bridged() {
    let names = || NAMES.take();
    for (n, content, preview, add, update) in
        [(10, 40, 41, 44, 46), (15, 46, 47, 52, 54), (16, 48, 49, 54, 56), (20, 52, 53, 58, 60), (21, 52, 53, 58, 60)]
    {
        let version = format!("STEAMUGC_INTERFACE_VERSION{n:03}\0");
        let methods = [
            (content, takes_item_name as *const () as usize),
            (preview, takes_item_name as *const () as usize),
            (add, takes_preview_name as *const () as usize),
            (update, takes_later_preview_name as *const () as usize),
        ];
        let (mut r, ugc) = with_real(version.as_bytes(), &methods);
        r.m.put(0x3000, &wide("C:\\Mods\\Caf\u{e9} \u{1F600}"));
        r.m.put(0x3100, &wide(""));
        r.m.put(0x3200, &wide(r"Q:\secret"));
        for (slot, _) in methods {
            let ask = |name: u64| {
                let args = match slot {
                    s if s == add => vec![UPDATE, name, 0xDEAD_BEEF_0000_0003],
                    s if s == update => vec![UPDATE, 0xDEAD_BEEF_0000_0003, name],
                    _ => vec![UPDATE, name],
                };
                r.call(op::METHOD, &[&[ugc, slot as u64], &args[..]].concat())
            };
            assert_eq!((ask(0x3000), ask(0x3100), ask(0)), (Ok(1), Ok(1), Ok(1)), "{n} {slot}");
            assert_eq!(names(), [Some("/c/Mods/Caf\u{e9} \u{1F600}".into()), Some(vec![]), None], "{n} {slot}");
            assert_eq!((ask(0x3200), ask(0x3200)), (Ok(0), Ok(0)), "{n} {slot}: no such drive");
            assert_eq!(ask(0xDEAD_0000), Err(CallError::Fault), "{n} {slot}");
            assert!(names().is_empty(), "{n} {slot}");
        }
        // The unmapped drive once for each method, without the name.
        let lines = r.lines.borrow();
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(
            lines.iter().all(|l| l.contains(" got a name with no host path") && !l.contains("secret")),
            "{lines:?}"
        );
    }

    // SetPersonaName's result: the same on both sides, in the game's own buffer.
    let result = vec![1, 1, 0, 0, 1, 0, 0, 0];
    deliver(347, result.clone(), result);
    let mut r = Run::new();
    r.call(op::INIT, &[1, 480]).unwrap();
    assert_eq!(call_result(&mut r, [0x55, OUT, 8, 347, 0]), Ok(1));
    assert_eq!(r.h.results.borrow().last().unwrap(), &Some((OUT, 8)));
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// The offsets of SteamUGCDetails_t's members on Windows and on Linux, and their
/// sizes, neighbours without a gap in one row; the last is not in the versions
/// up to 016. From the clients' code (D1049), not from the generated table.
const DETAILS: [(usize, usize, usize); 10] = [
    (0, 0, 8 + 4 * 4 + 129 + 8000),
    (0x1FE0, 0x1FDC, 8),
    (0x1FE8, 0x1FE4, 4 * 4),
    (0x1FF8, 0x1FF4, 3 + 1025),
    (0x2400, 0x23F8, 2 * 8),
    (0x2410, 0x2408, 260),
    (0x2514, 0x250C, 2 * 4),
    (0x251C, 0x2514, 256),
    (0x261C, 0x2614, 4 * 4),
    (0x2630, 0x2624, 8),
];

/// Every byte of the client's struct, its padding too.
fn details_bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 + i / 256 + 1) as u8).collect()
}

/// GetQueryUGCResult as the client's adapter of the versions up to 016 answers
/// (observed, D1049): the struct is written whatever it returns, all zeros
/// when it is false. Item 0 exists.
extern "C" fn old_details(_this: u64, _query: u64, index: u64, out: Option<&mut [u8; 0x2624]>) -> u64 {
    let Some(out) = out else { return 0xFF00 };
    out.fill(0);
    if index == 0 {
        out.copy_from_slice(&details_bytes(0x2624));
    }
    0xFF00 | u64::from(index == 0)
}

/// The same from 020 on: written only when it is true.
extern "C" fn new_details(_this: u64, _query: u64, index: u64, out: Option<&mut [u8; 0x262C]>) -> u64 {
    let Some(out) = out else { return 0xFF00 };
    if index == 0 {
        out.copy_from_slice(&details_bytes(0x262C));
    }
    0xFF00 | u64::from(index == 0)
}

/// D1049: GetQueryUGCResult in every version writes that version's struct in the
/// Windows layout and not a byte more, and what the client wrote with an answer
/// of false reaches the game as well.
#[test]
fn the_details_are_as_long_as_the_versions_struct() {
    const QUERY: u64 = 0x1122_3344_5566_7788;
    const AFTER: usize = 64;
    for (n, slot) in [(10, 4), (15, 5), (16, 5), (20, 5), (21, 5)] {
        let old = n < 20;
        let (size, client, members) = if old {
            (0x2630, old_details as *const () as usize, &DETAILS[..9])
        } else {
            (0x2638, new_details as *const () as usize, &DETAILS[..])
        };
        let version = format!("STEAMUGC_INTERFACE_VERSION{n:03}\0");
        let (mut r, ugc) = with_real(version.as_bytes(), &[(slot as usize, client)]);
        let guest = vec![0xEE; size + AFTER];
        let mut get = |index: u64, at: u64| {
            r.m.put(OUT, &guest);
            let answer = r.call(op::METHOD, &[ugc, slot, QUERY, index, at]);
            (answer, r.m.get(OUT, size + AFTER))
        };
        // The padding and what is behind the struct stay the game's.
        let from = |linux: Vec<u8>| {
            let mut want = guest.clone();
            for &(w, l, len) in members {
                want[w..w + len].copy_from_slice(&linux[l..l + len]);
            }
            want
        };
        let (answer, got) = get(0, OUT);
        assert_eq!(answer, Ok(1));
        assert!(got == from(details_bytes(0x262C)), "{n}");
        assert_eq!(got[size..], [0xEE; AFTER], "{n}: past the struct");
        let (answer, got) = get(1, OUT);
        assert_eq!(answer, Ok(0));
        assert!(got == if old { from(vec![0; 0x262C]) } else { guest.clone() }, "{n}: false");
        // NULL is the client's to answer; a struct the game cannot read whole is
        // a fault before the call, one it cannot write after it.
        assert_eq!(get(0, 0), (Ok(0), guest.clone()));
        let end = OUT + (size + AFTER) as u64;
        for bad in [0xDEAD_0000, end - size as u64 + 1, u64::MAX - 8] {
            assert!(get(0, bad) == (Err(CallError::Fault), guest.clone()), "{n} {bad:#x}");
        }
        r.m.put(0x3000, &guest);
        assert_eq!(r.call(op::METHOD, &[ugc, slot, QUERY, 0, 0x3000]), Err(CallError::Fault));
        assert!(r.m.get(0x3000, size) == guest[..size]);
        assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
    }
}

/// GetItemInstallInfo of an item that is there, 7, and of any other.
extern "C" fn install_info(
    _this: u64,
    item: u64,
    size: &mut u64,
    out: &mut [u8; 4096],
    room: u64,
    time: &mut u32,
) -> u64 {
    if item != 7 {
        return 0xFF00;
    }
    (*size, *time) = (0x1_0000_0002, 1_700_000_000);
    let folder = b"/c/workshop/content/480/7\0";
    let n = folder.len().min(room as usize);
    out[..n].copy_from_slice(&folder[..n]);
    out[n - 1] = 0;
    0xFF01
}

/// D1049: GetItemInstallInfo's folder comes in DOS form, its size and time go to
/// the game's own memory; false leaves them.
#[test]
fn an_items_folder_is_given_in_dos_form() {
    for (n, slot) in [(10, 60), (15, 68), (16, 70), (20, 77), (21, 77)] {
        let version = format!("STEAMUGC_INTERFACE_VERSION{n:03}\0");
        let (r, ugc) = with_real(version.as_bytes(), &[(slot as usize, install_info as *const () as usize)]);
        let info = |item: u64, room: u64| {
            r.m.write(OUT, &[0xEE; 40]).unwrap();
            let (size, time) = (Cell::new(5u64), Cell::new(6u32));
            let (at, when) = (size.as_ptr() as u64, time.as_ptr() as u64);
            let answer = r.call(op::METHOD, &[ugc, slot, item, at, OUT, room, when]);
            let folder: Vec<u8> = r.m.get(OUT, 40).into_iter().take_while(|&b| b != 0xEE).collect();
            (answer, String::from_utf8(folder).unwrap(), size.get(), time.get())
        };
        let whole = "C:\\workshop\\content\\480\\7\0".to_string();
        assert_eq!(info(7, 1024), (Ok(1), whole, 0x1_0000_0002, 1_700_000_000), "{n}");
        assert_eq!(info(7, 5).1, "C:\\w\0");
        assert_eq!(info(8, 1024), (Ok(0), String::new(), 5, 6), "{n}: not installed");
        assert!(r.lines.borrow().is_empty());
    }
}

/// D1049: ISteamUGC's callbacks reach the game in the Windows layout, and a call
/// result as long as the game's SDK has it.
#[test]
fn the_callbacks_of_d1049_are_converted() {
    let (app, item) = (480u32.to_le_bytes(), 0x1122_3344_5566_7788u64.to_le_bytes());
    let zeros = [0u8; 4];
    // ItemInstalled_t with its two later members, and DownloadItemResult_t.
    let later: Vec<u8> = (1..=16).collect();
    deliver(3405, [&app[..], &item, &later].concat(), [&app[..], &zeros, &item, &later].concat());
    deliver(3406, [&app[..], &item, &[9, 0, 0, 0]].concat(), [&app[..], &zeros, &item, &[9, 0, 0, 0], &zeros].concat());
    deliver(3418, app.to_vec(), app.to_vec());

    // SteamUGCQueryCompleted_t is the same on both sides, short as the older
    // SDKs have it too: the client writes the game's own buffer.
    let mut r = Run::new();
    r.call(op::INIT, &[1, 480]).unwrap();
    for size in [280, 24] {
        assert_eq!(call_result(&mut r, [0x55, OUT, size, 3401, 0]), Ok(1));
        assert_eq!(r.h.results.borrow().last().unwrap(), &Some((OUT, size as i32)));
    }
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());

    // SteamUGCRequestUGCDetailsResult_t: the details and a bool. An older game's
    // struct ends sooner, and what is behind it stays.
    let linux = [&details_bytes(0x262C)[..], &[1, 0xEE, 0xEE, 0xEE]].concat();
    let mut windows = vec![0; 9792];
    for &(w, l, len) in &DETAILS {
        windows[w..w + len].copy_from_slice(&linux[l..l + len]);
    }
    windows[0x2638] = 1;
    let mut r = Run { h: FakeHost { result: linux, ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 480]).unwrap();
    for size in [9792usize, 9784, 9776, 9768, 10_000] {
        r.m.put(OUT, &[0xEE; 10_100]);
        assert_eq!(call_result(&mut r, [0x55, OUT, size as u64, 3402, 0]), Ok(1));
        let n = size.min(9792);
        assert!(r.m.get(OUT, 10_100) == [&windows[..n], &vec![0xEE; 10_100 - n]].concat(), "{size}");
    }
    assert_eq!(call_result(&mut r, [0x55, 0x10, 9792, 3402, 0]), Err(CallError::Fault), "a bad pointer");
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());

    // GetAppDependenciesResult_t: 32 apps between the item and the two counts.
    let rest: Vec<u8> = (0..136).collect();
    let linux = [&[1, 0, 0, 0], &item[..], &rest].concat();
    let mut r = Run { h: FakeHost { result: linux, ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 480]).unwrap();
    r.m.put(OUT, &[0xEE; 160]);
    assert_eq!(call_result(&mut r, [0x55, OUT, 152, 3416, 0]), Ok(1));
    assert_eq!(r.m.get(OUT, 153), [&[1, 0, 0, 0], &zeros[..], &item, &rest, &[0xEE]].concat());
}

/// D1050: every ISteamInventory method, in both versions, reaches the client at its
/// Linux slot with each argument at its place: 64-bit ids and prices whole, the
/// guest's own pointers, NULL too, a bool by its low byte, a float in a float
/// register. Only the trade is reported, once for each version.
#[test]
fn the_interfaces_of_d1050_are_bridged() {
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    const RESULT: u64 = JUNK | 7; // As MSVC may leave an int32's upper half.
    const NONE: u64 = 0xFFFF_FFFF; // k_SteamInventoryResultInvalid.
    const ITEM: u64 = 0x1122_3344_5566_7788;
    const UPDATE: u64 = 0x99AA_BBCC_DDEE_FF00;
    const PLAYER: u64 = 0x0110_0001_0000_0001; // Not a real account.
    const DEF: u64 = JUNK | 100;
    const COUNT: u64 = JUNK | 2;
    const A: u64 = 0x4000;
    const B: u64 = 0x4100;
    const C: u64 = 0x4200;
    const D: u64 = 0x4300;
    const NAME: u64 = 0x4400;
    const FALSE: u64 = 0xFFFF_FF00;
    const TRUE: u64 = 0xAB01;
    // What the method answers when the client leaves 0x1FF01 under junk.
    const BOOL: u64 = 1;
    const INT: u64 = 0x1_FF01;
    const LONG: u64 = JUNK | INT;
    // Answer and arguments, by slot; 32, the float, is apart.
    let slots = |newer: bool| -> Vec<(u64, Vec<u64>)> {
        let mut rows = vec![
            (INT, vec![RESULT]),
            (BOOL, vec![RESULT, A, B]),
            (BOOL, vec![RESULT, 3, NAME, A, B]),
            (INT, vec![RESULT]),
            (BOOL, vec![RESULT, PLAYER]),
            (0, vec![RESULT]),
            (BOOL, vec![OUT]),
            (BOOL, vec![OUT, A, COUNT]),
            (BOOL, vec![RESULT, A, B]),
            (BOOL, vec![OUT, A, COUNT, TRUE]),
            (BOOL, vec![OUT, A, B, COUNT]),
            (BOOL, vec![OUT]),
            (BOOL, vec![OUT, DEF]),
            (BOOL, vec![OUT, A, COUNT]),
            (BOOL, vec![OUT, ITEM, COUNT]),
            (BOOL, vec![OUT, A, B, COUNT, C, D, COUNT]),
            (BOOL, vec![OUT, ITEM, COUNT, !ITEM]),
            (0, vec![]),
            (BOOL, vec![OUT, DEF]),
            (BOOL, vec![OUT, PLAYER, A, B, COUNT, C, D, COUNT]),
            (BOOL, vec![]),
            (BOOL, vec![A, B]),
            (BOOL, vec![DEF, NAME, A, B]),
            (LONG, vec![PLAYER]),
            (BOOL, vec![PLAYER, A, B]),
            (LONG, vec![A, B, COUNT]),
            (LONG, vec![]),
            (INT, vec![]),
            (BOOL, if newer { vec![A, B, C, COUNT] } else { vec![A, B, COUNT] }),
            (BOOL, if newer { vec![DEF, A, B] } else { vec![DEF, A] }),
            (LONG, vec![]),
            (BOOL, vec![UPDATE, ITEM, NAME]),
            (BOOL, vec![UPDATE, ITEM, NAME, 0]),
            (BOOL, vec![UPDATE, ITEM, NAME, i64::MIN as u64 | 5]),
            (BOOL, vec![UPDATE, ITEM, NAME, FALSE]),
            (BOOL, vec![UPDATE, ITEM, NAME, A]),
            (BOOL, vec![UPDATE, OUT]),
        ];
        if newer {
            rows.push((BOOL, vec![OUT, NAME]));
        }
        rows
    };
    let mut r = Run::new();
    r.m.put(0x3000, b"STEAMINVENTORY_INTERFACE_V002\0");
    r.m.put(0x3100, b"STEAMINVENTORY_INTERFACE_V003\0");
    r.call(op::INIT, &[1, 480]).unwrap();
    for (version, newer) in [(0x3000, false), (0x3100, true)] {
        r.lines.borrow_mut().clear();
        let object = r.call(op::CREATE_INTERFACE, &[version]).unwrap();
        let run = |slot: usize, args: &[u64], rax: u64| {
            *r.h.rax.borrow_mut() = rax;
            let made = r.h.calls.borrow().len();
            let result = r.call(op::METHOD, &[&[object, slot as u64], args].concat()).unwrap();
            assert_eq!(r.h.calls.borrow().len(), made + 1, "slot {slot} is one call");
            let (_, linux, got) = r.h.calls.borrow().last().unwrap().clone();
            (result, linux, got)
        };
        let rows = slots(newer);
        assert_eq!(rows.len(), if newer { 38 } else { 37 });
        for (slot, (answer, args)) in rows.iter().enumerate().filter(|&(slot, _)| slot != 32) {
            let mut want = args.clone();
            match slot {
                9 => want[3] = 1,
                34 => want[3] = 0,
                _ => {}
            }
            let linux = if matches!(slot, 33..=35) { 67 - slot } else { slot } as u16;
            let (result, at, got) = run(slot, args, LONG);
            assert_eq!((result, at, got), (*answer, linux, want), "slot {slot}");
            let no = run(slot, args, JUNK | 0xFF00).0;
            let want = match *answer {
                BOOL | 0 => 0,
                INT => 0xFF00,
                _ => JUNK | 0xFF00,
            };
            assert_eq!(no, want, "slot {slot}");
        }

        // SetProperty's float, slot 32 here and 35 there.
        r.h.by_class.borrow_mut().clear();
        *r.h.rax.borrow_mut() = LONG;
        let bits = u64::from((-1.5f32).to_bits());
        assert_eq!(r.call(op::METHOD, &[object, 32, UPDATE, ITEM, NAME, JUNK | bits]), Ok(1));
        let (_, linux, ints, floats, stack, place) = r.h.by_class.borrow().last().unwrap().clone();
        assert_eq!((linux, ints, floats, stack), (35, vec![UPDATE, ITEM, NAME], vec![bits], vec![]));
        assert_eq!(place, "rax");

        // Reads whose pointers may be NULL, and an invalid handle: the client's
        // to answer.
        assert_eq!(run(1, &[7, 0, B], 1).2, [7, 0, B], "only the count");
        assert_eq!(run(2, &[7, 0, 0, A, B], 1).2, [7, 0, 0, A, B], "the property names");
        assert_eq!(run(8, &[7, 0, B], 1).2, [7, 0, B], "only the size");
        assert_eq!(run(21, &[0, B], 1).2, [0, B], "only the count");
        assert_eq!(run(22, &[100, 0, A, B], 1).2, [100, 0, A, B], "the property names");
        assert_eq!(run(6, &[0], 0), (0, 6, vec![0]), "no place for the handle");
        assert_eq!(run(0, &[NONE], 8), (8, 0, vec![NONE]));

        // Past the last slot.
        let made = r.h.calls.borrow().len();
        for slot in [rows.len() as u64, 0x1_0000] {
            assert_eq!(r.call(op::METHOD, &[object, slot, OUT, NAME]), Err(CallError::NotBridged));
        }
        assert_eq!(r.h.calls.borrow().len(), made, "nothing reached the client");
        let name = if newer { "V003" } else { "V002" };
        assert_eq!(
            *r.lines.borrow(),
            [format!(
                "steam: STEAMINVENTORY_INTERFACE_{name}::TradeItems reaches other people; it is forwarded (D1046)"
            )]
        );
    }
}

/// D1050: ISteamInventory's callbacks: a purchase's two numbers move from 4 to 8
/// in the Windows layout, and the rest are the same on both sides.
#[test]
fn the_callbacks_of_d1050_are_converted() {
    for (id, size) in [(4700, 8), (4701, 4), (4702, 1), (4703, 20), (4705, 8)] {
        let bytes: Vec<u8> = (1..=size).collect();
        deliver(id, bytes.clone(), bytes);
    }
    let (ok, order, transaction) =
        (1i32.to_le_bytes(), 0x1122_3344_5566_7788u64.to_le_bytes(), 0x99AA_BBCC_DDEE_FF00u64.to_le_bytes());
    let linux = [&ok[..], &order, &transaction].concat();
    let windows = [&ok[..], &[0; 4], &order, &transaction].concat();
    let call = 0x55u64.to_le_bytes();
    let done = |size: u32| [&call[..], &4704i32.to_le_bytes(), &size.to_le_bytes()].concat();
    deliver(703, done(20), done(24));
    let mut r = Run { h: FakeHost { result: linux, ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 480]).unwrap();
    r.m.put(OUT, &[0xEE; 32]);
    assert_eq!(call_result(&mut r, [0x55, OUT, 24, 4704, 0]), Ok(1));
    assert_eq!(r.m.get(OUT, 25), [&windows[..], &[0xEE]].concat());
    assert_eq!(call_result(&mut r, [0x55, 0x10, 24, 4704, 0]), Err(CallError::Fault), "a bad pointer");
    // The two whose layouts agree go into the guest's own buffer.
    for (id, size) in [(4703, 20), (4705, 8)] {
        assert_eq!(call_result(&mut r, [0x55, OUT, size, id, 0]), Ok(1));
        assert_eq!(r.h.results.borrow().last().unwrap(), &Some((OUT, size as i32)));
    }
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1042: the methods with floats reach the client at their Linux slots, each
/// float's bits in the float registers and the rest in the integer ones.
#[test]
fn the_interfaces_of_d1042_are_bridged() {
    let versions: [&[u8]; 4] = [
        b"STEAMUSERSTATS_INTERFACE_VERSION011\0",
        b"STEAMUSERSTATS_INTERFACE_VERSION012\0",
        b"STEAMUSERSTATS_INTERFACE_VERSION013\0",
        b"SteamController006\0",
    ];
    let mut r = Run::new();
    for (n, v) in versions.iter().enumerate() {
        r.m.put(0x1_0000 + n as u64 * 64, v);
    }
    r.call(op::INIT, &[1, 480]).unwrap();
    let [s11, s12, s13, controller] =
        std::array::from_fn(|n| r.call(op::CREATE_INTERFACE, &[0x1_0000 + n as u64 * 64]).unwrap());
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    let run = |object: u64, slot: u64, args: &[u64], rax: u64| {
        *r.h.rax.borrow_mut() = rax;
        let result = r.call(op::METHOD, &[&[object, slot], args].concat()).unwrap();
        let (_, linux, ints, floats, stack, place) = r.h.by_class.borrow().last().unwrap().clone();
        assert_eq!((stack, place.as_str()), (vec![], "rax"));
        (result, linux, ints, floats)
    };
    let b32 = |v: f32| u64::from(v.to_bits());
    // SetStatFloat(name, value) and UpdateAvgRateStat(name, count, seconds):
    // the float overload is the Linux client's second, one slot on.
    let seconds = 0.1f64.to_bits();
    for (object, set, rate) in [(s11, 3, 5), (s12, 3, 5), (s13, 2, 4)] {
        let got = run(object, set, &[0x3000, JUNK | b32(-1.5)], JUNK | 0xFF01);
        assert_eq!(got, (1, set as u16 + 1, vec![0x3000], vec![b32(-1.5)]), "a bool, and only the float's half");
        let got = run(object, rate, &[0x3000, b32(12.25), seconds], JUNK | 0xFF00);
        assert_eq!(got, (0, rate as u16, vec![0x3000], vec![b32(12.25), seconds]));
    }
    // A NaN goes as it is: quiet, signalling, negative, with its payload.
    for bits in [0x7FC0_0000, 0x7F80_0001, 0xFFC1_2345] {
        assert_eq!(run(s13, 2, &[0x3000, bits], 1).3, [bits]);
    }
    let nan = 0xFFF0_0000_0000_0001;
    assert_eq!(run(s13, 4, &[0x3000, 0, nan], 1).3, [0, nan]);
    // Show*ActionOrigins(controller, action, scale, x, y).
    for slot in [26, 27] {
        let args = [0x7_0000_0001, 0x9_0000_0002, b32(1.0), b32(0.25), b32(0.75)];
        let got = run(controller, slot, &args, 1);
        assert_eq!(got, (1, slot as u16, args[..2].to_vec(), args[2..].to_vec()));
    }
    // A NULL name is the client's to refuse.
    assert_eq!(run(s13, 2, &[0, b32(1.0)], 0).2, [0]);
    // The methods without floats keep the integer caller.
    assert!(r.h.calls.borrow().is_empty());
    let calls = r.h.by_class.borrow().len();
    r.call(op::METHOD, &[s13, 3, 0x3000, 5]).unwrap();
    r.call(op::METHOD, &[s13, 0, 0x3000, OUT]).unwrap();
    let got: Vec<_> = r.h.calls.borrow().iter().map(|(_, slot, args)| (*slot, args.clone())).collect();
    assert_eq!(got, [(2, vec![0x3000, 5]), (1, vec![0x3000, OUT])], "SetStatInt32, GetStatFloat");
    assert_eq!(r.h.by_class.borrow().len(), calls);
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1042: which words a method's arguments become, and which caller takes
/// them, for the shapes no bridged method has yet.
#[test]
fn arguments_go_by_register_class_with_floats() {
    let mut m = mem();
    let ip: Vec<u8> = (1..=20).collect();
    m.put(0x1000, &ip);
    let ip = [0x0807_0605_0403_0201, 0x100F_0E0D_0C0B_0A09, 0x1413_1211];
    let method = |ret, args| Method { slot: 0, linux: 0, name: "X", conv: Conv::Forward, ret, args };
    use Arg::{Bool, F32, F64, Int, Mem, U16};
    let words = |ret, kinds, args: &[u64]| linux_args(&m, &method(ret, kinds), args, 0);
    let class = |ints: &[u64], floats: &[u64], stack: &[u64]| {
        Ok(LinuxArgs::ByClass { ints: ints.to_vec(), floats: floats.to_vec(), stack: stack.to_vec() })
    };

    // Only the registers in use are given, and nothing is padded.
    let got = words(Ret::Void, &[F32, U16, Bool, F64], &[!0, 0x1_6987, 0xFF00, 5]);
    assert_eq!(got, class(&[0x6987, 0], &[0xFFFF_FFFF, 5], &[]));
    // A struct and a sixth integer go on the stack, in argument order.
    let got = words(Ret::U64, &[Int, F32, Mem(20), Int, Int, Int, Int, Int], &[1, 2, 0x1000, 3, 4, 5, 6, 7]);
    assert_eq!(got, class(&[1, 3, 4, 5, 6], &[2], &[ip[0], ip[1], ip[2], 7]));
    // The ninth float is a stack word like any other.
    let got = words(Ret::Void, &[F32, F32, F32, F32, F32, F32, F32, F32, F64, Int], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(got, class(&[10], &[1, 2, 3, 4, 5, 6, 7, 8], &[9]));
    // The hidden pointer of a struct past 16 bytes takes a register.
    let five: &'static [Arg] = &[Int, Int, Int, Int, Int, F32];
    assert_eq!(words(Ret::Sret(16), five, &[1, 2, 3, 4, 5, 6]), class(&[1, 2, 3, 4, 5], &[6], &[]));
    assert_eq!(words(Ret::Sret(17), five, &[1, 2, 3, 4, 5, 6]), class(&[1, 2, 3, 4], &[6], &[5]));
    // So does it before a struct by value, floats or none.
    let got = words(Ret::Sret(40), &[Int, Mem(20)], &[1, 0x1000]);
    assert_eq!(got, class(&[1], &[], &ip));
    // A float return has no other caller; integers alone keep theirs.
    assert_eq!(words(Ret::F32, &[Int], &[1]), class(&[1], &[], &[]));
    assert_eq!(words(Ret::Sret(40), &[Int], &[1]), Ok(LinuxArgs::Ints(vec![1])));
    let got = words(Ret::U32, &[Int, Mem(20)], &[1, 0x1000]);
    assert_eq!(got, Ok(LinuxArgs::Ints(vec![1, 0, 0, 0, 0, ip[0], ip[1], ip[2]])));
    // A bad copy is a fault; more stack words than the callers have, refused.
    assert_eq!(words(Ret::Void, &[F32, Mem(20)], &[1, 0]), Err(CallError::Fault));
    assert_eq!(words(Ret::Void, &[F32, Mem(24)], &[1, 0x1000]), Err(CallError::Fault), "past the mapping");
    let many: &'static [Arg] = &[Mem(20), Mem(20), Mem(20), F32, Int, Int, Int, Int, Int, Int];
    assert_eq!(words(Ret::Void, &many[..9], &[0x1000; 9]).map(|_| ()), Ok(()), "nine");
    assert_eq!(words(Ret::Void, many, &[0x1000; 10]), Err(CallError::NotBridged));

    // Each return kind by class: its place, and what the guest gets.
    let h = FakeHost::default();
    *h.rax.borrow_mut() = 0xEEEE_EEEE_0000_0101;
    *h.xmm0.borrow_mut() = 0xEEEE_EEEE_7F80_0001;
    let run = |ret, returns: Returns<'_>| {
        let m = method(ret, &[F32]);
        let v = linux_args(&FakeMem::default(), &m, &[7], 0).unwrap().call(&h, &m, 0x9000, returns);
        (v, h.by_class.borrow().last().unwrap().5.clone())
    };
    let (v, place) = run(Ret::F32, Returns::Xmm0);
    assert_eq!((masked(Ret::F32, v as u64), place.as_str()), (0x7F80_0001, "xmm0"));
    assert_eq!(run(Ret::Sret(16), Returns::RaxRdx), (0xEEEE_EEEE_0000_0101 | 0xD << 64, "rax:rdx".into()));
    let mut out = [0u8; 20];
    assert_eq!(run(Ret::Sret(20), Returns::Memory(&mut out)).1, "memory 20");
    assert_eq!(out, [0x5A; 20]);
    assert!(h.calls.borrow().is_empty());
}

/// D1040: a small signed argument keeps its sign in 32 bits, as the System V
/// callee expects it; a uint16 result loses the register's upper bits.
#[test]
fn signed_and_short_kinds_of_steam_input() {
    let mut r = Run::new();
    r.m.put(0xD00, b"SteamInput007\0");
    r.call(op::INIT, &[1, 292030]).unwrap();
    let input = r.call(op::CREATE_INTERFACE, &[0xD00]).unwrap();
    let last = || r.h.calls.borrow().last().unwrap().2.clone();
    // TriggerSimpleHapticEvent(handle, location, uint8, char, uint8, char).
    r.call(op::METHOD, &[input, 32, 7, 1, 0xEE80, 0xEEFE, 0xEEFF, 0xEE05]).unwrap();
    assert_eq!(last(), [7, 1, 0x80, 0xFFFF_FFFE, 0xFF, 5]);
    // TriggerVibrationExtended: four uint16.
    r.call(op::METHOD, &[input, 31, 7, 0xE_FFFF, 0xE_0001, 0xE_8000, 0xE_0000]).unwrap();
    assert_eq!(last(), [7, 0xFFFF, 1, 0x8000, 0]);
    // BWaitForData(bool, uint32); SetLEDColor(handle, r, g, b, flags).
    r.call(op::METHOD, &[input, 4, 0xEE00, 100]).unwrap();
    assert_eq!(last(), [0, 100]);
    r.call(op::METHOD, &[input, 33, 7, 0x101, 0x1FF, 0x100, 1]).unwrap();
    assert_eq!(last(), [7, 1, 0xFF, 0, 1]);
    // GetSessionInputConfigurationSettings.
    *r.h.rax.borrow_mut() = 0xDEAD_BEEF;
    assert_eq!(r.call(op::METHOD, &[input, 46]), Ok(0xBEEF));
}

/// D1040: the callbacks of User, Utils, Apps and Friends reach the game in
/// the Windows layout without a log line: MicroTxnAuthorizationResponse_t and
/// FileDetailsResult_t moved, the others as they came.
#[test]
fn the_callbacks_of_d1040_are_converted() {
    let (app, order) = (292030u32.to_le_bytes(), 0x1122_3344_5566_7788u64.to_le_bytes());
    deliver(
        152,
        [&app[..], &order, &[1, 0xEE, 0xEE, 0xEE]].concat(),
        [&app[..], &[0; 4], &order, &[1, 0, 0, 0, 0, 0, 0, 0]].concat(),
    );
    // GetTicketForWebApiResponse_t, whole; SteamServersConnected_t, empty.
    let ticket: Vec<u8> = (0..2572).map(|i| i as u8).collect();
    deliver(168, ticket.clone(), ticket);
    deliver(101, vec![0], vec![0]);

    // GetFileDetails' result, asked with Windows' 40 bytes.
    let sha: Vec<u8> = (1..=20).collect();
    let linux = [&1u32.to_le_bytes()[..], &order, &sha, &4u32.to_le_bytes()].concat();
    let mut r = Run { h: FakeHost { result: linux, ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 292030]).unwrap();
    assert_eq!(call_result(&mut r, [0x55, OUT, 40, 1023, 0]), Ok(1));
    let want = [&1u32.to_le_bytes()[..], &[0; 4], &order, &sha, &4u32.to_le_bytes()].concat();
    assert_eq!(r.m.get(OUT, 40), want);
    // The guest's bad pointer is a fault.
    assert_eq!(call_result(&mut r, [0x55, 0x10, 40, 1023, 0]), Err(CallError::Fault));
    // EncryptedAppTicketResponse_t is the same on both sides: the client
    // writes the guest's own buffer.
    assert_eq!(call_result(&mut r, [0x55, OUT, 4, 154, 0]), Ok(1));
    assert_eq!(r.h.results.borrow().last().unwrap(), &Some((OUT, 4)));
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// What the test client's GetDownloadedLeaderboardEntry was given: the index,
/// the entry's bytes before it wrote, the details pointer and their count.
type Asked = (u64, Option<[u8; 28]>, u64, u64);

thread_local! {
    static ASKED: RefCell<Vec<Asked>> = const { RefCell::new(Vec::new()) };
}

/// The Linux client's GetDownloadedLeaderboardEntry: entry 0 exists; index 1
/// writes and answers false all the same, 2 leaves the entry and answers true,
/// 3 writes its rank alone.
extern "C" fn leaderboard_entry(
    _this: u64,
    entries: u64,
    index: u64,
    out: Option<&mut [u8; 28]>,
    details: u64,
    max: u64,
) -> u64 {
    assert_eq!(entries, 0x7_0000_0055);
    ASKED.with_borrow_mut(|a| a.push((index, out.as_deref().copied(), details, max)));
    let whole = [&0x0110_0001_0000_0042u64.to_le_bytes()[..], &[7, 0, 0, 0], &[8, 0, 0, 0], &[9, 0, 0, 0], &[0xAB; 8]];
    match (index, out) {
        (0 | 1, Some(o)) => o.copy_from_slice(&whole.concat()),
        (3, Some(o)) => o[8..12].copy_from_slice(&[5, 0, 0, 0]),
        _ => {}
    }
    // Junk above al.
    0xFF00 | u64::from(index != 1)
}

/// D1045: GetDownloadedLeaderboardEntry in every UserStats version: the entry
/// in the Windows layout, the details as they are; the client not called about
/// memory the guest cannot read. D1049: what the client writes comes back with
/// an answer of false too, and memory it did not touch is not written.
#[test]
fn the_interfaces_of_d1045_are_bridged() {
    const ENTRIES: u64 = 0x7_0000_0055;
    const DETAILS: u64 = 0x1234_5678_9ABC;
    let guest: Vec<u8> = (1..=40).collect();
    let before: [u8; 28] = [&guest[..20], &guest[24..32]].concat().try_into().unwrap();
    let versions: [(&[u8], u64); 3] = [
        (b"STEAMUSERSTATS_INTERFACE_VERSION011\0", 30),
        (b"STEAMUSERSTATS_INTERFACE_VERSION012\0", 30),
        (b"STEAMUSERSTATS_INTERFACE_VERSION013\0", 29),
    ];
    for (version, slot) in versions {
        let (mut r, stats) = with_real(version, &[(slot as usize, leaderboard_entry as *const () as usize)]);
        let mut get = |index: u64, entry: u64, details: u64, max: u64| {
            r.m.put(OUT, &guest);
            let answer = r.call(op::METHOD, &[stats, slot, ENTRIES, index, entry, details, max]);
            (answer, r.m.get(OUT, 40))
        };
        // The entry, its padding and what follows it as the guest had them.
        let (answer, got) = get(0, OUT, DETAILS, 64);
        assert_eq!(answer, Ok(1));
        assert_eq!(got[..8], 0x0110_0001_0000_0042u64.to_le_bytes());
        assert_eq!(got[8..20], [7, 0, 0, 0, 8, 0, 0, 0, 9, 0, 0, 0]);
        assert_eq!((&got[20..24], &got[24..32], &got[32..]), (&guest[20..24], &[0xAB; 8][..], &guest[32..]));
        assert_eq!(ASKED.take(), [(0, Some(before), DETAILS, 64)], "the guest's own values, and its details pointer");
        // False, and what the client wrote all the same.
        let (answer, wrote) = get(1, OUT, 0, 0);
        assert_eq!((answer, wrote), (Ok(0), got));
        // What the client leaves is the guest's own.
        assert_eq!(get(2, OUT, 0, 0), (Ok(1), guest.clone()));
        let (answer, got) = get(3, OUT, 0, 0);
        assert_eq!((answer, &got[8..12], &got[..8], &got[12..]), (Ok(1), &[5, 0, 0, 0][..], &guest[..8], &guest[12..]));
        // NULL is the client's to answer.
        assert_eq!(get(0, 0, DETAILS, 64), (Ok(1), guest.clone()));
        assert_eq!(ASKED.take().last(), Some(&(0, None, DETAILS, 64)));
        // Memory the guest cannot read, whole or in part: no call.
        for bad in [0xDEAD_0000, OUT + 40 - 31, u64::MAX - 40] {
            assert_eq!(get(0, bad, 0, 0), (Err(CallError::Fault), guest.clone()), "{bad:#x}");
        }
        assert!(ASKED.take().is_empty());
        // Memory it can read and not write: a fault after the call.
        r.m.put(0x3000, &guest);
        assert_eq!(r.call(op::METHOD, &[stats, slot, ENTRIES, 0, 0x3000, 0, 0]), Err(CallError::Fault));
        assert_eq!(r.m.get(0x3000, 40), guest);
        // Nothing to write, no fault.
        assert_eq!(r.call(op::METHOD, &[stats, slot, ENTRIES, 2, 0x3000, 0, 0]), Ok(1));
        assert_eq!(ASKED.take().len(), 2);
        assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
    }
}

/// D1045: arrays of structs and structs the client only reads, which no
/// bridged method has yet, on LeaderboardEntry_t's layout.
#[test]
fn struct_arrays_go_through_a_host_copy() {
    use crate::structs::ClientStructs;
    const COUNTED: Arg = Arg::Struct { layout: 0, count: Some(1), out: true };
    let method = |args| Method { slot: 0, linux: 0, name: "X", conv: Conv::Forward, ret: Ret::I32, args };
    let list = method(&[COUNTED, Arg::Int]);
    let guest: Vec<u8> = (0..3 * 32).collect();
    let mut m = mem();
    m.put(OUT, &guest);
    let read =
        |m: &FakeMem, at: u64, count: u64| ClientStructs::read(m, &list, &[at, count]).map(|s| s.map(|s| s.args));

    // Only the count's low 32 bits are the argument.
    let s = ClientStructs::read(&m, &list, &[OUT, 0xDEAD_0000_0000_0003]).unwrap().unwrap();
    assert_ne!(s.args[0], OUT);
    assert_eq!((s.args[0] % 8, s.args[1]), (0, 0xDEAD_0000_0000_0003));
    // The host's three, 28 bytes each, are the guest's three.
    let host = steam_sys::payload(s.args[0], 3 * 28);
    for n in 0..3 {
        let (l, w) = (&host[n * 28..][..28], &guest[n * 32..][..32]);
        assert_eq!((&l[..20], &l[20..]), (&w[..20], &w[24..]), "{n}");
    }
    // Unchanged, they are not written (D1049).
    m.put(OUT, &[0; 96]);
    s.write(&m).unwrap();
    assert_eq!(m.get(OUT, 96), [0; 96]);
    m.put(OUT, &guest);
    // Changed, each goes back to its place, with the guest's own padding.
    extern "C" fn invert(_this: u64, list: &mut [u8; 3 * 28], _count: u64) -> u64 {
        list.iter_mut().for_each(|b| *b = !*b);
        0
    }
    let slots = [invert as *const () as usize].map(std::hint::black_box);
    let object = [slots.as_ptr() as u64];
    let s = ClientStructs::read(&m, &list, &[OUT, 3]).unwrap().unwrap();
    crate::host::SysHost.call("X", object.as_ptr() as u64, 0, &s.args);
    s.write(&m).unwrap();
    let padding = |at: usize| (20..24).contains(&(at % 32));
    let want: Vec<u8> = guest.iter().enumerate().map(|(at, &b)| if padding(at) { b } else { !b }).collect();
    assert_eq!(m.get(OUT, 96), want);
    m.put(OUT, &guest);

    // No struct, no pointer: the guest's own pointer.
    assert_eq!(read(&m, OUT, 0), Ok(None));
    assert_eq!(read(&m, 0, 3), Ok(None));
    // One past the memory; more than the bound, or a negative int.
    assert_eq!(read(&m, OUT, 4), Err(CallError::Fault));
    for count in [4097, 0xFFFF_FFFF] {
        assert_eq!(read(&m, OUT, count), Err(CallError::Fault), "{count}");
    }
    m.put(OUT, &vec![0; 4096 * 32]);
    assert!(read(&m, OUT, 4096).unwrap().is_some());

    // A struct the client reads is never written back, its address read-only.
    let set = method(&[Arg::Int, Arg::Struct { layout: 0, count: None, out: false }]);
    m.put(0x3000, &guest);
    let s = ClientStructs::read(&m, &set, &[9, 0x3000]).unwrap().unwrap();
    assert_eq!((s.args[0], steam_sys::payload(s.args[1], 28)), (9, [&guest[..20], &guest[24..32]].concat()));
    assert_eq!(s.write(&m), Ok(()));
    // A method without one has no copy at all.
    assert!(ClientStructs::read(&m, &method(&[Arg::Ptr]), &[0xDEAD_0000]).unwrap().is_none());
}

/// D1045: the UserStats callbacks reach the game in the Windows layout without
/// a log line, and its Windows size gets a call result converted.
#[test]
fn the_callbacks_of_d1045_are_converted() {
    let (game, board) = (480u64.to_le_bytes(), 0x1122_3344_5566_7788u64.to_le_bytes());
    let int = |v: i32| v.to_le_bytes();
    let name: Vec<u8> = (0..128).collect();
    // A game ID or a handle and one 32-bit member: only the size differs.
    for (id, last) in [(1102, int(1)), (1104, [1, 0xEE, 0xEE, 0xEE]), (1110, int(2)), (1112, int(8))] {
        let first = [&game[..], &last].concat();
        let mut windows = [&first[..], &[0; 4]].concat();
        if id == 1104 {
            windows[9..12].fill(0);
        }
        deliver(id, first, windows);
    }
    let stored = [&game[..], &[1], &name, &[0; 3], &int(3), &int(4)].concat();
    deliver(1103, stored.clone(), [&stored[..], &[0; 4]].concat());
    let entries = [&board[..], &[5; 8], &int(3)].concat();
    deliver(1105, entries.clone(), [&entries[..], &[0; 4]].concat());
    // The handle at 4 on Linux, at 8 on Windows.
    let rest = [&board[..], &int(-7), &[1, 0, 0, 0], &int(1), &int(2)].concat();
    deliver(1106, [&[1, 0, 0, 0], &rest[..]].concat(), [&[1, 0, 0, 0, 0, 0, 0, 0], &rest[..]].concat());
    let set = [&int(1)[..], &board].concat();
    deliver(1111, set.clone(), [&int(1)[..], &[0; 4], &board].concat());
    // The same on both sides.
    deliver(1107, vec![1, 0, 0, 0, 5, 0, 0, 0], vec![1, 0, 0, 0, 5, 0, 0, 0]);
    deliver(1108, game.to_vec(), game.to_vec());
    let icon = [&game[..], &name, &[1, 0, 0, 0], &int(6)].concat();
    deliver(1109, icon.clone(), icon);

    // DownloadLeaderboardEntries' result, asked with Windows' 24 bytes.
    let mut r = Run { h: FakeHost { result: entries.clone(), ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 480]).unwrap();
    assert_eq!(call_result(&mut r, [0x55, OUT, 24, 1105, 0]), Ok(1));
    assert_eq!(r.m.get(OUT, 24), [&entries[..], &[0; 4]].concat());
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D915: a queued response call reaches the guest's buffer: the object, the
/// slot, the kind and the arguments.
#[test]
fn response_calls_are_written_for_a_guest_thread() {
    let r = with_d915();
    let mut payload = 0x7_0000_BEEFu64.to_le_bytes().to_vec();
    payload.extend(3i32.to_le_bytes());
    payload.extend([0; 4]);
    // A hook with no guest function is skipped; the response follows.
    let queued = [warning(0, 0, b"x"), response(Responder::List, 0x1_4000_5000, 0, payload.clone())];
    r.h.queued.borrow_mut().extend(queued);
    assert_eq!(begin(&r, OUT), Ok(1));
    let header = ClientCall::read_from(&r.m.get(OUT, client_call::HEADER)).unwrap();
    assert_eq!(header, ClientCall { kind: client_call::RESPONSE, arg: 0, function: 0x1_4000_5000, len: 16, object: 1 });
    assert_eq!(r.m.get(OUT + client_call::HEADER as u64, 16), payload);
    assert_eq!(go_on(&r, OUT), Ok(0));
    // A ping answer's server item does not fit a short buffer: a fault.
    let item = vec![0; client_call::SERVER_ITEM];
    r.h.queued.borrow_mut().push(response(Responder::Ping, 0x1_4000_7000, 0, item));
    assert_eq!(r.call(op::NEXT_CLIENT_CALL, &[OUT, 64, 0, 1]), Err(CallError::Fault));
}

/// A run with SteamInput006 and SteamInput007 objects.
fn with_input() -> (Run, u64, u64) {
    let mut r = Run::new();
    r.m.put(0xE80, b"SteamInput006\0");
    r.m.put(0xEC0, b"SteamInput007\0");
    r.call(op::INIT, &[1, 292030]).unwrap();
    let object = |v| r.call(op::CREATE_INTERFACE, &[v]).unwrap();
    let (six, seven) = (object(0xE80), object(0xEC0));
    (r, six, seven)
}

/// D1044: EnableActionEventCallbacks gives the client the host's function and
/// keeps the guest's, one for the process: a second call replaces it, from
/// another object and version too, and NULL clears it.
#[test]
fn the_interfaces_of_d1044_are_bridged() {
    let (r, six, seven) = with_input();
    let last = || r.h.calls.borrow().last().unwrap().clone();
    let function = || ClientCall::read_from(&r.m.get(OUT, client_call::HEADER)).unwrap().function;
    r.h.queued.borrow_mut().push(event(1));
    assert_eq!(begin(&r, OUT), Ok(0), "no function yet: skipped");
    assert_eq!(r.call(op::METHOD, &[seven, 8, 0x1_4000_1000]), Ok(0), "void");
    assert_eq!(last(), (0x1002, 8, vec![0x5000]));
    // The event whole, after its header.
    r.h.queued.borrow_mut().push(event(2));
    assert_eq!(begin(&r, OUT), Ok(1));
    let rec = r.m.get(OUT, client_call::HEADER + 33);
    let want = ClientCall { kind: client_call::ACTION_EVENT, arg: 0, function: 0x1_4000_1000, len: 33, object: 0 };
    assert_eq!(ClientCall::read_from(&rec), Some(want));
    assert_eq!(rec[client_call::HEADER..], [2; 33]);
    // Replaced through the other version: what waits goes to the new one.
    r.h.queued.borrow_mut().push(event(3));
    r.call(op::METHOD, &[six, 8, 0x1_4000_2000]).unwrap();
    assert_eq!(last(), (0x1001, 8, vec![0x5000]));
    assert_eq!((begin(&r, OUT), function()), (Ok(1), 0x1_4000_2000));
    // Cleared: what waits is skipped, and the client has no function.
    r.h.queued.borrow_mut().push(event(4));
    r.call(op::METHOD, &[seven, 8, 0]).unwrap();
    assert_eq!(last(), (0x1002, 8, vec![0]));
    assert_eq!(begin(&r, OUT), Ok(0));
    assert!(r.h.queued.borrow().is_empty() && r.lines.borrow().is_empty());
    // An event is never cut.
    r.call(op::METHOD, &[seven, 8, 0x1_4000_1000]).unwrap();
    r.h.queued.borrow_mut().push(event(5));
    assert_eq!(r.call(op::NEXT_CLIENT_CALL, &[OUT, 24 + 33, 0, 1]), Err(CallError::Fault));
}

/// D1044: the kinds come out in the order the client called; a pump for one
/// kind takes only that one and leaves the rest as they were.
#[test]
fn a_pump_takes_the_kinds_it_asks_for_in_order() {
    let (r, _, seven) = with_input();
    r.m.0.borrow_mut().extend(b"SteamClient023\0".iter().enumerate().map(|(i, &b)| (0xF00 + i as u64, b)));
    let client = r.call(op::CREATE_INTERFACE, &[0xF00]).unwrap();
    r.call(op::METHOD, &[client, 21, 0x1_4000_1000]).unwrap();
    r.call(op::METHOD, &[seven, 8, 0x1_4000_2000]).unwrap();
    let list = |n| response(Responder::List, 0x1_4000_3000, n, vec![0; 16]);
    r.h.queued.borrow_mut().extend([warning(0, 0, b"a"), event(1), list(1), event(2), warning(0, 3, b"b")]);
    let kind = || ClientCall::read_from(&r.m.get(OUT, client_call::HEADER)).map(|c| (c.kind, c.arg)).unwrap();
    let events = client_call::of(client_call::ACTION_EVENT);
    assert_eq!(r.call(op::NEXT_CLIENT_CALL, &[OUT, 1048, events, 1]), Ok(1));
    assert_eq!((kind(), r.m.get(OUT + 24, 1)), ((client_call::ACTION_EVENT, 0), vec![1]));
    let mut got = Vec::new();
    let mut more = begin(&r, OUT);
    while more == Ok(1) {
        got.push(kind());
        more = go_on(&r, OUT);
    }
    let (hook, response, event) = (client_call::WARNING_HOOK, client_call::RESPONSE, client_call::ACTION_EVENT);
    assert_eq!((got, more), (vec![(hook, 0), (response, 1), (event, 0), (hook, 3)], Ok(0)));
}

/// D1044: a guest function that pumps again gets the next calls in order, down
/// to four pumps inside each other; what the last may not take stays queued
/// for the ones around it.
#[test]
fn pumps_inside_a_callback_nest_to_a_depth() {
    /// Runs the queued events as the guest does, each event's callback pumping
    /// again at a lower stack address.
    fn pump(r: &Run, addr: u64, depth: usize, ran: &mut Vec<(u8, usize)>) {
        let mut more = begin(r, addr);
        while more == Ok(1) {
            assert!(r.e.state.try_lock().is_ok(), "no lock while the guest runs");
            ran.push((r.m.get(addr + 24, 1)[0], depth));
            pump(r, addr - 0x800, depth + 1, ran);
            more = go_on(r, addr);
        }
        assert_eq!(more, Ok(0));
    }
    let (r, _, seven) = with_input();
    r.call(op::METHOD, &[seven, 8, 0x1_4000_1000]).unwrap();
    r.h.queued.borrow_mut().extend((0..7).map(event));
    let mut ran = Vec::new();
    pump(&r, OUT, 1, &mut ran);
    assert_eq!(ran, [(0, 1), (1, 2), (2, 3), (3, 4), (4, 4), (5, 4), (6, 4)]);
}

/// D1044: a guest function whose call makes the client call again: the pump
/// stops after 256, and the next goes on.
#[test]
fn a_pump_ends_when_every_call_brings_another() {
    let (r, _, seven) = with_input();
    r.call(op::METHOD, &[seven, 8, 0x1_4000_1000]).unwrap();
    let refill = || r.h.queued.borrow_mut().push(event(1));
    let run = |addr| {
        refill();
        let (mut n, mut more) = (0, begin(&r, addr));
        while more == Ok(1) {
            n += 1;
            refill();
            more = go_on(&r, addr);
        }
        n
    };
    assert_eq!(run(OUT), 256);
    // Inside another pump a callback that waits for one still gets some, and
    // the pump around it is then at its limit.
    assert_eq!(begin(&r, OUT), Ok(1));
    assert_eq!(run(OUT - 0x800), 256);
    assert_eq!(go_on(&r, OUT), Ok(0));
    assert_eq!(begin(&r, OUT), Ok(1), "a new pump");
}

/// D1044: pumps an exception left are forgotten once the thread pumps from
/// where they were or above; another thread's do not count.
#[test]
fn pumps_an_exception_left_do_not_stay() {
    let (r, _, seven) = with_input();
    r.call(op::METHOD, &[seven, 8, 0x1_4000_1000]).unwrap();
    r.h.queued.borrow_mut().extend((0..9).map(event));
    let nested = |n: u64| OUT + 0x4000 - n * 0x800;
    for _ in 0..2 {
        // Four nested pumps; the fifth gets nothing.
        for n in 0..4 {
            assert_eq!(begin(&r, nested(n)), Ok(1));
        }
        assert_eq!(begin(&r, nested(4)), Ok(0));
        // The exception unwinds all four: the thread pumps again from the top.
    }
    assert_eq!(begin(&r, nested(0)), Ok(1));
    assert_eq!(r.h.queued.borrow().len(), 0);
    assert!(std::thread::spawn(move || super::pumps::enter(OUT, true)).join().unwrap());
}

/// What the client's SetConfigValue below got: the value, the scope, its object,
/// the data type, and the eight bytes at the data's address.
type ConfigSet = (u32, u32, u64, u32, Option<u64>);

thread_local! {
    static CONFIG: RefCell<Vec<ConfigSet>> = const { RefCell::new(Vec::new()) };
}

/// SetConfigValue as the client has it; true, with junk above the bool.
extern "C" fn set_config(_this: u64, value: u32, scope: u32, object: u64, kind: u32, data: Option<&u64>) -> u64 {
    CONFIG.with_borrow_mut(|c| c.push((value, scope, object, kind, data.copied())));
    0xFF01
}

/// D1052: every method of SteamNetworkingUtils004 that is forwarded reaches the
/// client at its slot with its arguments as they are, a bool by its low byte, a
/// float in a float register; and the old workshop writes are reported as
/// ISteamUGC's are.
#[test]
fn the_interfaces_of_d1052_are_bridged() {
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    let mut r = Run::new();
    r.m.put(0xE00, b"SteamNetworkingUtils004\0");
    r.call(op::INIT, &[1, 480]).unwrap();
    let utils = r.call(op::CREATE_INTERFACE, &[0xE00]).unwrap();
    let object = 0x1000 + *r.h.next.borrow();
    let i = steam::interface_index(b"SteamNetworkingUtils004").unwrap();
    *r.h.rax.borrow_mut() = JUNK | 0x1_FF01;
    *r.h.xmm0.borrow_mut() = JUNK | u64::from(1.5f32.to_bits());
    let mut forwarded = 0;
    for m in steam::interface(i).unwrap().methods.iter().filter(|m| m.conv == Conv::Forward) {
        let given: Vec<u64> = (0..m.args.len() as u64).map(|n| JUNK | (0x4001 + n * 0x100)).collect();
        let want: Vec<u64> = given.iter().zip(m.args).map(|(&v, a)| if *a == Arg::Bool { 1 } else { v }).collect();
        let answer = r.call(op::METHOD, &[&[utils, u64::from(m.slot)], &given[..]].concat());
        let (answered, floats) = match m.ret {
            Ret::Void => (0, false),
            Ret::Bool => (1, false),
            Ret::F32 => (u64::from(1.5f32.to_bits()), true),
            Ret::U64 => (JUNK | 0x1_FF01, false),
            Ret::I32 => (0x1_FF01, false),
            other => panic!("{}: {other:?}", m.name),
        };
        assert_eq!(answer, Ok(answered), "{}", m.name);
        if floats || m.args.contains(&Arg::F32) {
            let (ints, xmm) = if floats { (want, vec![]) } else { (vec![], vec![0x4001]) };
            let place = if floats { "xmm0" } else { "rax" };
            let want = (object, m.slot, ints, xmm, vec![], place.to_string());
            assert_eq!(r.h.by_class.borrow_mut().pop(), Some(want), "{}", m.name);
        } else {
            assert_eq!(r.h.calls.borrow_mut().pop(), Some((object, m.slot, want)), "{}", m.name);
        }
        forwarded += 1;
    }
    assert_eq!(forwarded, 22);
    assert!(r.h.calls.borrow().is_empty() && r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
    assert_eq!(r.call(op::METHOD, &[utils, 26, 0, 0]), Err(CallError::NotBridged));
    assert_eq!(r.call(op::METHOD, &[utils, 25, 0, 0]), Ok(0), "the destructor is refused (D1180)");
    assert!(r.h.calls.borrow().is_empty() && r.lines.borrow_mut().drain(..).count() == 1);

    for version in ["014", "016"] {
        r.m.put(0xE40, format!("STEAMREMOTESTORAGE_INTERFACE_VERSION{version}\0").as_bytes());
        let storage = r.call(op::CREATE_INTERFACE, &[0xE40]).unwrap();
        for slot in [30, 38, 40, 47, 50, 51, 30] {
            r.call(op::METHOD, &[storage, slot, 1]).unwrap();
        }
        let lines: Vec<String> = r.lines.borrow_mut().drain(..).collect();
        assert_eq!(lines.len(), 6, "{lines:?}");
        assert!(lines.iter().all(|l| l.contains(version) && l.contains("reaches other people")), "{lines:?}");
    }
}

/// An object of `SteamNetworkingUtils004` with the client's SetConfigValue above.
fn with_config() -> (Run, u64) {
    CONFIG.take();
    let (r, utils) = with_real(b"SteamNetworkingUtils004\0", &[(16, set_config as *const () as usize)]);
    r.m.write(OUT, &[0; 0x100]).unwrap();
    (r, utils)
}

/// SetConfigValue of a function: the guest's pointer at `OUT`.
fn set_function(r: &Run, utils: u64, value: u64, scope: [u64; 2], guest: u64) -> Result<u64, CallError> {
    r.m.write(OUT, &guest.to_le_bytes()).unwrap();
    r.call(op::METHOD, &[utils, 16, value, scope[0], scope[1], 5, OUT])
}

/// D1052: a function in a config value is a host one for the client, the same
/// for the same guest function and value whatever the scope; anything else goes
/// as it is, and what cannot be a host function is not set.
#[test]
fn networking_config_functions_are_swapped() {
    let (r, utils) = with_config();
    let set = |value, scope, guest| (set_function(&r, utils, value, scope, guest), CONFIG.take());
    let (a, b) = (0x1_4000_1000, 0x1_4000_2000);
    let (global, connection, other) = ([1, 0], [4, 77], [4, 78]);
    assert_eq!(set(201, global, a), (Ok(1), vec![(201, 1, 0, 5, Some(0x6000))]));
    assert_eq!(set(201, connection, b), (Ok(1), vec![(201, 4, 77, 5, Some(0x6001))]));
    for _ in 0..2 {
        assert_eq!(set(201, other, a).1, [(201, 4, 78, 5, Some(0x6000))], "the same function");
    }
    assert_eq!(set(204, global, a).1, [(204, 1, 0, 5, Some(0x6002))], "another struct");
    // As long as each struct is on Linux.
    assert_eq!(*r.h.net_sizes.borrow(), [704, 704, 136]);
    assert_eq!(set(201, connection, 0).1, [(201, 4, 77, 5, Some(0))], "a set value of NULL");
    // No data: the client's way to clear a scope.
    assert_eq!(r.call(op::METHOD, &[utils, 16, 201, 4, 77, 5, 0]), Ok(1));
    assert_eq!(CONFIG.take(), [(201, 4, 77, 5, None)]);
    // Unreadable data never reaches the client; a number does, by its own address.
    assert_eq!(r.call(op::METHOD, &[utils, 16, 201, 1, 0, 5, 0xDEAD_0000]), Err(CallError::Fault));
    assert!(CONFIG.take().is_empty() && r.lines.borrow().is_empty());
    let number = Box::new(12_345u64);
    let at = &raw const *number as u64;
    assert_eq!(r.call(op::METHOD, &[utils, 16, 24, 1, 0, 1, at]), Ok(1));
    assert_eq!(CONFIG.take(), [(24, 1, 0, 1, Some(12_345))]);

    // One whose result the client waits for, a value with no function, a sockets
    // interface as the scope: false, not called, one line each.
    for _ in 0..2 {
        assert_eq!(set(206, global, a), (Ok(0), vec![]));
        assert_eq!(set(24, global, a), (Ok(0), vec![]));
        assert_eq!(set(201, [2, 0x1234], a), (Ok(0), vec![]));
    }
    assert_eq!(r.lines.borrow_mut().drain(..).count(), 3);
    // No more host functions: a known one still works.
    r.h.net_full.set(true);
    for _ in 0..2 {
        assert_eq!(set(202, global, a), (Ok(0), vec![]));
    }
    assert_eq!(set(201, global, b).1, [(201, 1, 0, 5, Some(0x6001))]);
    let lines = r.lines.borrow();
    assert!(lines.len() == 1 && lines[0].contains("no host function"), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("14000")), "no guest address");
}

/// D1052: GetConfigValue gives the game its own function back, set at the scope
/// or inherited, and never a host address.
#[test]
fn a_networking_config_function_is_read_back_as_the_guests() {
    let (mut r, utils) = with_config();
    set_function(&r, utils, 201, [1, 0], 0x1_4000_1000).unwrap();
    // The client that only answers: what it "wrote" is put there first.
    r.h.real = None;
    let mut get = |value: u64, scope: u64, answer: i32, holds: u64| {
        r.m.put(OUT, &holds.to_le_bytes());
        *r.h.rax.borrow_mut() = 0xDEAD_BEEF_0000_0000 | u64::from(answer as u32);
        let result = r.call(op::METHOD, &[utils, 17, value, scope, 9, OUT + 0x40, OUT, OUT + 0x48]);
        (result.map(|v| v as i32), u64::from_le_bytes(r.m.get(OUT, 8).try_into().unwrap()))
    };
    assert_eq!(get(201, 1, 1, 0x6000), (Ok(1), 0x1_4000_1000));
    assert_eq!(get(201, 4, 2, 0x6000), (Ok(2), 0x1_4000_1000), "inherited");
    assert_eq!(get(201, 1, 1, 0), (Ok(1), 0), "none is set");
    assert_eq!(get(201, 1, -3, 0x6000), (Ok(-3), 0x6000), "a small buffer: nothing written");
    assert_eq!(get(24, 1, 1, 0x6000), (Ok(1), 0x6000), "a number that looks like one");
    assert_eq!(get(201, 1, 1, 0x7F00_1234_5678), (Ok(1), 0), "a function of the client's own");
    assert_eq!(get(206, 1, 1, 0x7F00_1234_5678), (Ok(1), 0));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, [206, 1, 9, OUT + 0x40, OUT, OUT + 0x48]);
    assert_eq!(r.lines.borrow_mut().drain(..).count(), 2);
    // A sockets interface as the scope is a bad scope object, uncalled.
    let calls = r.h.calls.borrow().len();
    assert_eq!(r.call(op::METHOD, &[utils, 17, 201, 2, 9, 0, OUT, 0]), Ok(0xFFFF_FFFE));
    assert_eq!((r.h.calls.borrow().len(), r.lines.borrow().len()), (calls, 1));
    // No place for the data, and one that is gone.
    *r.h.rax.borrow_mut() = 1;
    assert_eq!(r.call(op::METHOD, &[utils, 17, 201, 1, 0, 0, 0, 0]), Ok(1));
    assert_eq!(r.call(op::METHOD, &[utils, 17, 201, 1, 0, 0, 0xDEAD_0000, 0]), Err(CallError::Fault));
    r.m.put(0x3000, &0x6000u64.to_le_bytes());
    assert_eq!(r.call(op::METHOD, &[utils, 17, 201, 1, 0, 0, 0x3000, 0]), Err(CallError::Fault), "read-only");
}

/// SteamNetConnectionStatusChangedCallback_t from 704 bytes on Linux to 712.
fn status_changed(linux: &[u8]) -> Vec<u8> {
    [&linux[..4], &[0; 4], &linux[4..700], &linux[700..704], &[0; 4]].concat()
}

/// D1052: what the client calls on a host function reaches the guest function it
/// stands for, with the struct in the Windows layout; the debug function's text
/// is cut, the last one set gets what waits, and NULL clears it.
#[test]
fn networking_functions_run_on_a_guest_thread() {
    let (r, utils) = with_config();
    let (a, b) = (0x1_4000_1000u64, 0x1_4000_2000u64);
    set_function(&r, utils, 201, [1, 0], a).unwrap();
    set_function(&r, utils, 201, [4, 77], b).unwrap();
    set_function(&r, utils, 204, [1, 0], a).unwrap();
    let call = |n, data: &[u8]| QueuedCall {
        kind: client_call::NET_CALLBACK,
        callee: Callee::Function(n),
        arg: 0,
        data: data.to_vec(),
    };
    let next = || {
        assert_eq!(begin(&r, OUT + 0x1000), Ok(1));
        let c = ClientCall::read_from(&r.m.get(OUT + 0x1000, client_call::HEADER)).unwrap();
        (c, r.m.get(OUT + 0x1000 + client_call::HEADER as u64, c.len as usize))
    };
    let status: Vec<u8> = (0..704).map(|i| (i % 251) as u8 + 1).collect();
    r.h.queued.borrow_mut().extend([call(1, &status), call(0, &status), call(2, &status[..136]), call(9, &status)]);
    let header = |function, len| ClientCall { kind: client_call::NET_CALLBACK, arg: 0, function, len, object: 0 };
    assert!(next() == (header(b, 712), status_changed(&status)), "the connection's");
    assert!(next() == (header(a, 712), status_changed(&status)), "the process's");
    assert_eq!(next(), (header(a, 136), status[..136].to_vec()));
    assert_eq!(begin(&r, OUT + 0x1000), Ok(0), "a function never given out");
    // Cleared since: the client had called the old one, so the game gets it.
    r.h.queued.borrow_mut().push(call(1, &status));
    set_function(&r, utils, 201, [4, 77], 0).unwrap();
    assert_eq!(next().0.function, b);

    // The debug function, on a client that takes any slot.
    let mut r = r;
    r.h.real = None;
    let debug = |k, text: &[u8]| QueuedCall {
        kind: client_call::NET_DEBUG,
        callee: Callee::Function(0),
        arg: k,
        data: text.to_vec(),
    };
    let set = |f: u64| {
        assert_eq!(r.call(op::METHOD, &[utils, 13, 5, f]), Ok(0));
        r.h.calls.borrow().last().map(|c| (c.1, c.2.clone())).unwrap()
    };
    r.h.queued.borrow_mut().push(debug(5, b"early"));
    assert_eq!(begin(&r, OUT), Ok(0), "no function yet");
    assert_eq!(set(a), (13, vec![5, 0x5100]));
    r.h.queued.borrow_mut().push(debug(5, b"relay"));
    assert_eq!(set(b), (13, vec![5, 0x5100]));
    assert_eq!(r.call(op::NEXT_CLIENT_CALL, &[OUT, 24 + 4, client_call::EVERY, 1]), Ok(1));
    let want = ClientCall { kind: client_call::NET_DEBUG, arg: 5, function: b, len: 3, object: 0 };
    assert_eq!(ClientCall::read_from(&r.m.get(OUT, 24)), Some(want));
    assert_eq!(r.m.get(OUT + 24, 4), b"rel\0");
    r.h.queued.borrow_mut().push(debug(5, b"late"));
    assert_eq!(set(0), (13, vec![5, 0]));
    assert_eq!(begin(&r, OUT), Ok(0), "cleared");
    r.h.dropped.borrow_mut()[client_call::NET_DEBUG as usize] = 2;
    r.h.dropped.borrow_mut()[client_call::NET_CALLBACK as usize] = 3;
    assert_eq!(begin(&r, OUT), Ok(0));
    let lines = r.lines.borrow();
    assert!(lines.len() == 2 && lines[0].contains("2 networking debug messages"), "{lines:?}");
    assert!(lines[1].contains("3 networking callbacks"), "{lines:?}");
}

/// D1052: the same callbacks from the client's own queue.
#[test]
fn the_callbacks_of_d1052_are_converted() {
    let bytes: Vec<u8> = (0..704).map(|i| (i % 251) as u8 + 1).collect();
    deliver(1221, bytes.clone(), status_changed(&bytes));
    for (id, n) in [(1222, 260), (1223, 160), (1251, 136), (1252, 696), (1281, 272)] {
        deliver(id, bytes[..n].to_vec(), bytes[..n].to_vec());
    }
}

/// D1053: every method of the networking interfaces that is forwarded reaches the
/// client at its slot with its arguments as they are, and the two whose answer
/// the client waits for on its own thread do not.
#[test]
fn the_interfaces_of_d1053_are_bridged() {
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    let versions = [
        ("SteamNetworkingSockets011", 44, 9),
        ("SteamNetworkingSockets012", 45, 9),
        ("SteamNetworkingSockets013", 45, 9),
        ("SteamNetworkingMessages002", 6, 4),
        ("SteamNetworkingFakeUDPPort001", 3, 1),
    ];
    for (version, want, social) in versions {
        let mut r = Run::new();
        r.m.put(0xE00, format!("{version}\0").as_bytes());
        r.m.put(0xE80, b"text\0");
        r.call(op::INIT, &[1, 480]).unwrap();
        let sockets = r.call(op::CREATE_INTERFACE, &[0xE00]).unwrap();
        let object = 0x1000 + *r.h.next.borrow();
        let i = steam::interface_index(version.as_bytes()).unwrap();
        *r.h.rax.borrow_mut() = JUNK | 0x1_FF01;
        let mut forwarded = 0;
        for m in steam::interface(i).unwrap().methods {
            let given: Vec<u64> = (0u64..)
                .zip(m.args)
                .map(|(n, a)| match a {
                    Arg::Str => 0xE80,
                    Arg::NetOptions(_) => 0,
                    _ => JUNK | (0x4001 + n * 0x100),
                })
                .collect();
            let want: Vec<u64> = given.iter().zip(m.args).map(|(&v, a)| if *a == Arg::Bool { 1 } else { v }).collect();
            if m.conv == Conv::Destroy {
                continue;
            }
            let answer = r.call(op::METHOD, &[&[sockets, u64::from(m.slot)], &given[..]].concat());
            if m.conv == Conv::Refuse {
                assert!(m.name.contains("P2PCustomSignal"), "{}", m.name);
                assert_eq!(answer, Ok(0), "{}", m.name);
                assert!(r.h.calls.borrow().is_empty(), "{}", m.name);
                continue;
            }
            let answered = match m.ret {
                Ret::Void => 0,
                Ret::Bool => 1,
                Ret::U16 => 0xFF01,
                Ret::U64 => JUNK | 0x1_FF01,
                Ret::I32 | Ret::U32 => 0x1_FF01,
                Ret::Object(o) => object::encode(o, 1),
                other => panic!("{}: {other:?}", m.name),
            };
            assert_eq!(answer, Ok(answered), "{}", m.name);
            assert_eq!(r.h.calls.borrow_mut().pop(), Some((object, m.slot, want)), "{}", m.name);
            forwarded += 1;
        }
        assert_eq!(forwarded, want, "{version}");
        let lines = r.lines.borrow();
        let reaching = lines.iter().filter(|l| l.contains("reaches other people")).count();
        assert_eq!(reaching, social, "{version}: {lines:?}");
        assert_eq!(lines.len() - reaching, if version.contains("Sockets") { 2 } else { 0 }, "{lines:?}");
    }
}

/// An option as the client reads it: the value, its type, the data.
type Option16 = (i32, i32, u64);

thread_local! {
    /// The connections made: the options each was given, and where they were.
    static CONNECTED: RefCell<Vec<(i32, Vec<Option16>, u64)>> = const { RefCell::new(Vec::new()) };
}

/// ConnectByIPAddress as the client has it.
extern "C" fn connect(_this: u64, _address: u64, n: i32, options: Option<&[[u64; 2]; 2]>) -> u32 {
    let read = options.map_or(vec![], |o| {
        o.iter().take(n.max(0) as usize).map(|o| (o[0] as i32, (o[0] >> 32) as i32, o[1])).collect()
    });
    let at = options.map_or(0, |o| o as *const _ as u64);
    CONNECTED.with_borrow_mut(|c| c.push((n, read, at)));
    7
}

/// Two options as they lie in memory.
fn two_options(options: [Option16; 2]) -> Vec<u8> {
    options
        .iter()
        .flat_map(|&(value, kind, data)| {
            [&value.to_le_bytes()[..], &kind.to_le_bytes()[..], &data.to_le_bytes()[..]].concat()
        })
        .collect()
}

/// D1053: a function among the options of a connection is a host one for the
/// client, in a copy of the array; the guest's stays as it is. Without a function
/// the client gets the guest's array itself.
#[test]
fn a_function_among_a_connections_options_is_swapped() {
    CONNECTED.take();
    let (r, sockets) = with_real(b"SteamNetworkingSockets012\0", &[(1, connect as *const () as usize)]);
    let connect =
        |count: u64, options: u64| (r.call(op::METHOD, &[sockets, 1, OUT + 0x800, count, options]), CONNECTED.take());
    let (a, b) = (0x1_4000_1000u64, 0x1_4000_2000u64);
    let given = two_options([(23, 1, 2), (201, 5, a)]);
    r.m.write(OUT, &given).unwrap();
    let (answer, calls) = connect(2, OUT);
    assert_eq!(answer, Ok(7));
    assert_eq!(calls[0].1, [(23, 1, 2), (201, 5, 0x6000)]);
    assert_ne!(calls[0].2, OUT, "a copy");
    assert_eq!(r.m.get(OUT, 32), given, "the guest's array is not changed");
    // The same functions as SetConfigValue gives (D1052), NULL as NULL.
    r.m.write(OUT, &two_options([(201, 5, b), (204, 5, 0)])).unwrap();
    assert_eq!(connect(2, OUT).1[0].1, [(201, 5, 0x6001), (204, 5, 0)]);
    assert_eq!(connect(1, OUT).1[0].1, [(201, 5, 0x6001)], "as many as the count");
    assert_eq!(*r.h.net_sizes.borrow(), [704, 704]);

    // The guest's own array when there is no function in it: this one is the
    // test's, for the client reads it there.
    let plain: Box<[[u64; 2]; 2]> = Box::new([[23 | 1 << 32, 2], [9 | 1 << 32, 512 << 10]]);
    let at = &raw const *plain as u64;
    let mut r = r;
    r.m.put(at, &two_options([(23, 1, 2), (9, 1, 512 << 10)]));
    let connect =
        |count: u64, options: u64| (r.call(op::METHOD, &[sockets, 1, OUT + 0x800, count, options]), CONNECTED.take());
    assert_eq!(connect(2, at).1, [(2, vec![(23, 1, 2), (9, 1, 512 << 10)], at)]);
    // No array, and no options, are the client's to answer.
    assert_eq!(connect(2, 0), (Ok(7), vec![(2, vec![], 0)]));
    assert_eq!(connect(0, at), (Ok(7), vec![(0, vec![], at)]));
    assert_eq!(connect(0xFFFF_FFFF, at), (Ok(7), vec![(-1, vec![], at)]));
    // More than any game sets, and an array that is not all there.
    assert_eq!(connect(1025, OUT), (Err(CallError::Fault), vec![]));
    assert_eq!(connect(2, 0xDEAD_0000), (Err(CallError::Fault), vec![]));
    assert_eq!(connect(3, OUT + 0x400), (Err(CallError::Fault), vec![]));
    assert!(r.lines.borrow().iter().all(|l| l.contains("reaches other people")));
    r.lines.borrow_mut().clear();
    // The signaling function's answer the client waits for: no connection.
    r.m.write(OUT, &two_options([(201, 5, a), (206, 5, b)])).unwrap();
    assert_eq!(connect(2, OUT), (Ok(0), vec![]));
    let lines = r.lines.borrow();
    assert!(lines.len() == 1 && lines[0].contains("value 206 takes no function here"), "{lines:?}");
}

/// D1053: an object the game destroys is gone for the engine before the client
/// is asked, and its number is used again.
#[test]
fn a_destroyed_objects_number_is_used_again() {
    let mut r = Run::new();
    r.m.put(0xE00, b"SteamNetworkingSockets013\0");
    r.call(op::INIT, &[1, 480]).unwrap();
    let sockets = r.call(op::CREATE_INTERFACE, &[0xE00]).unwrap();
    let port = |address: u64| {
        *r.h.rax.borrow_mut() = address;
        r.call(op::METHOD, &[sockets, 46, 0]).unwrap()
    };
    let i = steam::interface_index(b"SteamNetworkingFakeUDPPort001").unwrap();
    let (a, b) = (port(0x7000), port(0x7008));
    assert_eq!((a, b), (object::encode(i, 1), object::encode(i, 2)));
    assert_eq!(port(0), 0, "no port");
    r.h.calls.borrow_mut().clear();
    assert_eq!(r.call(op::METHOD, &[a, 0]), Ok(0));
    assert_eq!(*r.h.calls.borrow(), [(0x7000, 0, vec![])]);
    for slot in [0, 2, 3] {
        assert_eq!(r.call(op::METHOD, &[a, slot, 0, 0]), Err(CallError::UnknownObject), "{slot}");
    }
    assert_eq!(r.h.calls.borrow().len(), 1, "the client destroys it once");
    assert_eq!(r.call(op::METHOD, &[b, 3, 0]), Ok(0), "the other lives");
    assert_eq!(port(0x7010), a, "the number again");
    for n in 0..1000 {
        let p = port(0x8000 + n);
        assert_eq!(r.call(op::METHOD, &[p, 0]), Ok(0));
        assert_ne!(p, 0);
    }
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1054: the game-server interfaces reach the client at their Linux slots with
/// each argument's own width, a secure start, a token, a clan and a stats write
/// included; pointers go as they are, NULL too; what other people see is named
/// once.
#[test]
fn the_interfaces_of_d1054_are_bridged() {
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    let versions = [
        ("SteamGameServer012", 44, 5),
        ("SteamGameServer014", 44, 5),
        ("SteamGameServer015", 44, 5),
        ("SteamGameServerStats001", 10, 1),
    ];
    for (version, methods, social) in versions {
        let mut r = Run::new();
        r.m.put(0xE00, format!("{version}\0").as_bytes());
        r.m.put(0xE80, b"text\0");
        r.call(op::INIT, &[1, 480]).unwrap();
        let server = r.call(op::CREATE_INTERFACE, &[0xE00]).unwrap();
        let object = 0x1000 + *r.h.next.borrow();
        let i = steam::interface_index(version.as_bytes()).unwrap();
        *r.h.rax.borrow_mut() = JUNK | 0x1_FF01;
        let table = steam::interface(i).unwrap().methods;
        assert_eq!(table.len(), methods);
        // With values, then with every pointer NULL.
        for null in [false, true] {
            for m in table {
                let struct_return = matches!(m.ret, Ret::Sret(_));
                let given: Vec<u64> = (0u64..)
                    .zip(m.args)
                    .map(|(n, a)| match a {
                        Arg::Ptr | Arg::Str if null => 0,
                        Arg::Str => 0xE80,
                        _ => JUNK | (0x4001 + n * 0x100),
                    })
                    .collect();
                let floats = m.args.iter().any(|a| matches!(a, Arg::F32 | Arg::F64));
                let out: &[u64] = if struct_return { &[OUT] } else { &[] };
                let answer = r.call(op::METHOD, &[&[server, u64::from(m.slot)], &given[..], out].concat());
                let want: Vec<u64> = given
                    .iter()
                    .zip(m.args)
                    .map(|(&v, a)| match a {
                        Arg::Bool => 1,
                        Arg::U16 => v & 0xFFFF,
                        Arg::F32 => v & 0xFFFF_FFFF,
                        _ => v,
                    })
                    .collect();
                if floats {
                    let c = r.h.by_class.borrow_mut().pop().unwrap();
                    let class = |float: bool| {
                        let of = want.iter().zip(m.args);
                        of.filter(|(_, a)| matches!(a, Arg::F32 | Arg::F64) == float)
                            .map(|(v, _)| *v)
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(c, (object, m.linux, class(false), class(true), vec![], "rax".into()), "{}", m.name);
                    assert_eq!(answer, Ok(1), "{}", m.name);
                    continue;
                }
                let answered = match m.ret {
                    Ret::Void => 0,
                    Ret::Bool => 1,
                    Ret::I32 | Ret::U32 => 0x1_FF01,
                    // The guest thunk writes a CSteamID where the game wants it.
                    Ret::U64 | Ret::SretU64 => JUNK | 0x1_FF01,
                    Ret::Sret(_) => OUT,
                    other => panic!("{}: {other:?}", m.name),
                };
                assert_eq!(answer, Ok(answered), "{version} {}", m.name);
                assert_eq!(r.h.calls.borrow_mut().pop(), Some((object, m.linux, want)), "{}", m.name);
            }
        }
        let lines = r.lines.borrow();
        assert_eq!(lines.len(), social, "{version}: once each: {lines:?}");
        assert!(lines.iter().all(|l| l.contains("reaches other people") && !l.contains("text")), "{lines:?}");
    }
}

/// D1054: the callbacks of a server; the two whose packings differ arrive in the
/// Windows layout.
#[test]
fn the_callbacks_of_d1054_are_converted() {
    let (player, group) = (0x0110_0001_1122_3344u64.to_le_bytes(), 0x0170_0000_5566_7788u64.to_le_bytes());
    let int = |v: i32| v.to_le_bytes();
    let same = |id, bytes: Vec<u8>| deliver(id, bytes.clone(), bytes);
    let text = [b'a'; 128];
    same(115, vec![1]);
    same(201, [player, player].concat());
    same(202, [&player[..], &int(2), &text].concat());
    same(203, [&player[..], &int(5)].concat());
    deliver(206, [&player[..], &text, &[1, 0xEE, 0xEE, 0xEE]].concat(), [&player[..], &text, &[1], &[0; 7]].concat());
    same(207, [int(1), int(2), int(3), int(4)].concat());
    same(208, [&player[..], &group, &[1, 0]].concat());
    // GSReputation_t: the game's ID at 20 on Linux, at 24 on Windows.
    let (before, game) = ([&int(1)[..], &int(99), &[1]].concat(), 480u64.to_le_bytes());
    deliver(
        209,
        [&before[..], &[0xEE; 3], &int(7), &[0x87, 0x69, 0xEE, 0xEE], &game, &int(60)].concat(),
        [&before[..], &[0; 3], &int(7), &[0x87, 0x69], &[0; 6], &game, &int(60), &[0; 4]].concat(),
    );
    same(210, int(1).to_vec());
    same(211, [&int(1)[..], &int(2), &int(3), &int(4), &player].concat());
    same(1800, [&int(1)[..], &player].concat());
    same(1801, [&int(1)[..], &player].concat());
}

/// D1054: a game with a server has two pipes. Each has its own objects, current
/// callback and call results; the release of the server's leaves the client's
/// as they are, and the server's numbers are used again.
#[test]
fn a_server_pipe_and_the_clients_are_apart() {
    const SERVER: u64 = 0xE00;
    let (client_pipe, server_pipe) = (1u64, 2u64);
    let mut r = Run::new();
    r.m.put(SERVER, b"SteamGameServer015\0");
    r.call(op::INIT, &[1, 480]).unwrap();
    let client = r.call(op::CREATE_INTERFACE, &[CLIENT]).unwrap();
    r.h.pipes.replace([(0xAA, 2), (0xBB, 1), (0xCC, 2)].into());
    // GetISteamGenericInterface(user, pipe, version), GetISteamUtils(pipe, version).
    // The first user of either pipe is 1.
    let generic = |address: u64, pipe: u64, version: u64| {
        *r.h.rax.borrow_mut() = address;
        r.call(op::METHOD, &[client, 12, 1, pipe, version]).unwrap()
    };
    let utils = |address: u64, pipe: u64| {
        *r.h.rax.borrow_mut() = address;
        r.call(op::METHOD, &[client, 9, pipe, UTILS]).unwrap()
    };
    let mine = [generic(0x7000, client_pipe, USER), utils(0x7008, client_pipe)];
    let its = [generic(0x7100, server_pipe, SERVER), utils(0x7108, server_pipe)];
    assert_eq!(generic(0x7000, client_pipe, USER), mine[0], "the same object again");
    let mut all = [mine, its].concat();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 4, "no object is both pipes'");
    // Each reaches its own object of the client's.
    let reached = |object: u64, slot: u64| {
        r.h.calls.borrow_mut().clear();
        r.call(op::METHOD, &[object, slot]).map(|_| r.h.calls.borrow()[0].0)
    };
    assert_eq!((reached(mine[1], 9), reached(its[1], 9)), (Ok(0x7008), Ok(0x7108)));

    // A callback out on each pipe at once, both with bytes the engine keeps.
    let one = |param: u64, score: u8| {
        let raw = RawCallback { user: 1, id: 209, param, size: 32 };
        (raw, vec![score; 32])
    };
    r.h.callbacks.replace(vec![one(0xAA, 2), one(0xBB, 1)]);
    let next = |pipe: u64, out: u64| r.call(op::BGET_CALLBACK, &[pipe, out]);
    let msg = |out: u64| CallbackMsg::read_from(&r.m.get(out, CallbackMsg::SIZE)).unwrap();
    assert_eq!((next(client_pipe, OUT), next(server_pipe, OUT + 0x40)), (Ok(1), Ok(1)));
    let kept = |pipe: i32| {
        let st = r.e.lock();
        st.pending.iter().filter(|(p, _)| *p == pipe).map(|(_, b)| b.contains(&(pipe as u8))).collect::<Vec<_>>()
    };
    assert_eq!((kept(1), kept(2)), (vec![true], vec![true]));
    // Freeing the server's leaves the client's out.
    assert_eq!(r.call(op::FREE_LAST_CALLBACK, &[server_pipe]), Ok(1));
    assert_eq!((kept(1), kept(2)), (vec![true], vec![]));
    assert_eq!(next(server_pipe, OUT + 0x40), Ok(0), "nothing of the client's");
    r.h.callbacks.borrow_mut().push(one(0xCC, 2));
    assert_eq!(next(server_pipe, OUT + 0x40), Ok(1));

    // BReleaseSteamPipe(server): the server's objects and bytes are gone, and
    // what the client answers is the game's.
    let release = |pipe: u64| {
        *r.h.rax.borrow_mut() = 0xAA01;
        r.call(op::METHOD, &[client, 1, pipe])
    };
    r.h.calls.borrow_mut().clear();
    assert_eq!(release(server_pipe), Ok(1));
    assert_eq!(*r.h.calls.borrow(), [(0x1001, 1, vec![server_pipe])], "the client releases it");
    assert_eq!((kept(1), kept(2)), (vec![true], vec![]));
    for object in its {
        assert_eq!(reached(object, 9), Err(CallError::UnknownObject));
    }
    assert_eq!((reached(mine[1], 9), reached(mine[0], 1)), (Ok(0x7008), Ok(0x7000)), "the client's work on");
    {
        let st = r.e.lock();
        let at = st.pending[0].1.as_ptr_range();
        assert!((at.start as u64..at.end as u64).contains(&msg(OUT).param), "its callback is where it was");
    }
    assert_eq!(r.call(op::FREE_LAST_CALLBACK, &[client_pipe]), Ok(1));

    // Pipe 0 is none: ISteamClient itself, asked for on no pipe, stays.
    assert_eq!(release(0), Ok(1));
    assert_eq!(release(0xFFFF_FFFF), Ok(1));
    assert_eq!(reached(client, 1), Ok(0x1001));

    // A server that starts and stops for as long as the game runs.
    for n in 0..5000 {
        let server = generic(0x9000 + n * 8, server_pipe, SERVER);
        assert_ne!(server, 0, "{n}");
        assert_eq!(release(server_pipe), Ok(1));
    }
    assert_eq!(r.e.lock().objects.len(), 5);
    assert_eq!(reached(mine[1], 9), Ok(0x7008));
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1054: a call's result is asked for on the pipe the game names, and by the
/// Utils object of the pipe.
#[test]
fn a_call_result_is_asked_for_on_its_own_pipe() {
    let mut r = Run { h: FakeHost { result: vec![1; 12], ..FakeHost::default() }, ..Run::new() };
    r.m.put(0xF00, &[0; 16]);
    r.call(op::INIT, &[1, 480]).unwrap();
    let client = r.call(op::CREATE_INTERFACE, &[CLIENT]).unwrap();
    let [mine, its] = [(1u64, 0x7000u64), (2, 0x7100)].map(|(pipe, address)| {
        *r.h.rax.borrow_mut() = address;
        r.call(op::METHOD, &[client, 9, pipe, UTILS]).unwrap()
    });
    let slot = {
        let i = steam::interface_index(b"SteamUtils010").unwrap();
        steam::interface(i).unwrap().methods.iter().find(|m| m.name == "GetAPICallResult").unwrap().slot
    };
    for utils in [mine, its] {
        r.call(op::METHOD, &[utils, u64::from(slot), 0x55, OUT, 12, 1800, OUT + 0x100]).unwrap();
    }
    let asked: Vec<u64> =
        r.h.asked
            .borrow()
            .iter()
            .map(|a| match a.0 {
                ResultFrom::Method { object, .. } => object,
                ResultFrom::Export { pipe } => pipe as u64,
            })
            .collect();
    assert_eq!(asked, [0x7000, 0x7100]);
}

/// D1057: ISteamHTMLSurface 004 and 005 reach the client one slot further, with
/// each argument's own width, a float by class and a key as its keysym; a text goes
/// as it is, NULL or a bad address too; the destructor never does.
#[test]
fn the_interfaces_of_d1057_are_bridged() {
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    for (version, methods) in
        [("STEAMHTMLSURFACE_INTERFACE_VERSION_004", 37), ("STEAMHTMLSURFACE_INTERFACE_VERSION_005", 38)]
    {
        let mut r = Run::new();
        r.m.put(0xE00, format!("{version}\0").as_bytes());
        r.m.put(0xE80, b"text\0");
        r.call(op::INIT, &[1, 480]).unwrap();
        let html = r.call(op::CREATE_INTERFACE, &[0xE00]).unwrap();
        let object = 0x1000 + *r.h.next.borrow();
        *r.h.rax.borrow_mut() = JUNK | 0x1_FF01;
        let i = steam::interface_index(version.as_bytes()).unwrap();
        let table = steam::interface(i).unwrap().methods;
        assert_eq!(table.len(), methods);
        // A text, NULL, and an address nothing is at: the client's to read.
        for text in [0xE80, 0, 0xDEAD_0000] {
            for m in &table[1..] {
                let given: Vec<u64> = (0u64..)
                    .zip(m.args)
                    .map(|(n, a)| match a {
                        Arg::Str => text,
                        Arg::PathInArray => 0,
                        Arg::Key => JUNK | 0x41,
                        // 0.5
                        Arg::F32 => JUNK | 0x3F00_0000,
                        _ => JUNK | (0x4001 + n * 0x100),
                    })
                    .collect();
                let answer = r.call(op::METHOD, &[&[html, u64::from(m.slot)], &given[..]].concat());
                let want: Vec<u64> = given
                    .iter()
                    .zip(m.args)
                    .map(|(&v, a)| match a {
                        Arg::Bool => 1,
                        Arg::Key => 0x61,
                        _ => v,
                    })
                    .collect();
                let answered = match m.ret {
                    Ret::Void => 0,
                    Ret::Bool => 1,
                    Ret::U64 => JUNK | 0x1_FF01,
                    other => panic!("{}: {other:?}", m.name),
                };
                assert_eq!(answer, Ok(answered), "{version} {}", m.name);
                if let Some(at) = m.args.iter().position(|a| *a == Arg::F32) {
                    let mut ints = want;
                    ints.remove(at);
                    let call = r.h.by_class.borrow_mut().pop();
                    assert_eq!(call, Some((object, m.slot + 1, ints, vec![0x3F00_0000], vec![], "rax".into())));
                    continue;
                }
                // SetCookie's seven words: two on the stack, behind the registers.
                assert_eq!(r.h.calls.borrow_mut().pop(), Some((object, m.slot + 1, want)), "{}", m.name);
            }
        }
        assert!(r.h.calls.borrow().is_empty() && r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
        // The destructor, twice, with the flag MSVC's caller gives.
        assert_eq!([(); 2].map(|_| r.call(op::METHOD, &[html, 0, 1])), [Ok(0), Ok(0)]);
        assert!(r.h.calls.borrow().is_empty());
        let lines = r.lines.borrow();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("DestructISteamHTMLSurface is not forwarded"), "{lines:?}");
    }
}

/// A client method that takes a NULL-terminated array of file names after a
/// browser's handle.
extern "C" fn takes_names(_this: u64, _browser: u32, names: *const *const std::ffi::c_char) {
    if names.is_null() {
        NAMES.with_borrow_mut(|n| n.push(None));
        return;
    }
    // Each entry as the client reads it, up to the NULL.
    let entry = |n: usize| {
        let bytes = steam_sys::payload(names as u64 + 8 * n as u64, 8);
        u64::from_le_bytes(bytes.try_into().unwrap())
    };
    for name in (0..).map(entry).take_while(|&name| name != 0) {
        takes_name(0, name);
    }
    NAMES.with_borrow_mut(|n| n.push(Some(b"end".to_vec())));
}

/// D1057: a list of file names reaches the client as a list of host paths; NULL as
/// NULL, no names as no names. A bad entry, too many or one name without a host path
/// and nothing reaches it.
#[test]
fn a_list_of_file_names_reaches_the_client_as_host_paths() {
    for (version, slot) in
        [(&b"STEAMHTMLSURFACE_INTERFACE_VERSION_004\0"[..], 36), (b"STEAMHTMLSURFACE_INTERFACE_VERSION_005\0", 37)]
    {
        const LIST: u64 = 0x5000;
        let (mut r, html) = with_real(version, &[(slot + 1, takes_names as *const () as usize)]);
        let names = || NAMES.take();
        let name = |s: &str| Some(s.as_bytes().to_vec());
        r.m.put(0x3000, &wide(r"C:\Games\a.png"));
        r.m.put(0x3100, &wide("Z:\\home\\Caf\u{e9} \u{1F600}.png"));
        r.m.put(0x3200, &wide(""));
        r.m.put(0x3300, &wide(r"Q:\secret.png"));
        let mut ask = |entries: &[u64]| {
            let bytes: Vec<u8> = entries.iter().flat_map(|e| e.to_le_bytes()).collect();
            // Nothing of the last list stays behind this one.
            r.m.0.get_mut().retain(|&at, _| !(LIST..LIST + 0x4000).contains(&at));
            r.m.put(LIST, &bytes);
            r.call(op::METHOD, &[html, slot as u64, 7, LIST])
        };
        assert_eq!(ask(&[0x3000, 0x3100, 0x3200, 0]), Ok(0));
        let host = [name("/c/Games/a.png"), name("/home/Caf\u{e9} \u{1F600}.png"), name(""), name("end")];
        assert_eq!(names(), host);
        assert_eq!(ask(&[0]), Ok(0));
        assert_eq!(names(), [name("end")], "no names");
        // As many as there may be, and one more.
        let most = |n: usize| [vec![0x3000; n], vec![0]].concat();
        assert_eq!(ask(&most(steam::MAX_PATH_NAMES)), Ok(0));
        assert_eq!(names().len(), steam::MAX_PATH_NAMES + 1);
        assert_eq!(ask(&most(steam::MAX_PATH_NAMES + 1)), Ok(0));
        // A name without a host path, first or last.
        assert_eq!((ask(&[0x3300, 0x3000, 0]), ask(&[0x3000, 0x3300, 0])), (Ok(0), Ok(0)));
        // An array without an end, half an entry, and an entry that is no name.
        assert_eq!(ask(&[0x3000]), Err(CallError::Fault));
        assert_eq!(ask(&[0x3000, 0xDEAD_0000, 0]), Err(CallError::Fault));
        r.m.0.get_mut().remove(&(LIST + 20));
        assert_eq!(r.call(op::METHOD, &[html, slot as u64, 7, LIST]), Err(CallError::Fault));
        assert_eq!(r.call(op::METHOD, &[html, slot as u64, 7, 0xDEAD_0000]), Err(CallError::Fault));
        assert!(names().is_empty(), "the client was not called");
        assert_eq!(r.call(op::METHOD, &[html, slot as u64, 7, 0]), Ok(0));
        assert_eq!(names(), [None]);
        let lines = r.lines.borrow();
        assert_eq!(lines.len(), 2, "once each: {lines:?}");
        assert!(lines[0].contains("FileLoadDialogResponse got more than 1024 file names"), "{lines:?}");
        assert!(lines[1].contains("FileLoadDialogResponse got a name with no host path"), "{lines:?}");
        assert!(lines.iter().all(|l| !l.contains("secret")), "{lines:?}");
    }
}

/// D1057: what the game's own function says of its handlers goes to the host's,
/// before the client is loaded too.
#[test]
fn the_games_handlers_reach_the_hosts_function() {
    let r = Run::new();
    assert_eq!(r.call(op::CALLBACKS_HANDLED, &[0b10110]), Ok(0));
    r.call(op::INIT, &[1, 480]).unwrap();
    assert_eq!(r.call(op::CALLBACKS_HANDLED, &[0]), Ok(0));
    assert_eq!(*r.h.handled.borrow(), [0b10110, 0]);
    assert!(r.h.calls.borrow().is_empty() && r.lines.borrow().is_empty());
}

/// D1057: ISteamHTMLSurface's callbacks: a pointer on Windows is 8 bytes further
/// than the member before it needs, on Linux 4. The pointers are the client's own.
#[test]
fn the_callbacks_of_d1057_are_converted() {
    const PAD: [u8; 4] = [0; 4];
    const JUNK: [u8; 3] = [0xEE; 3];
    let int = |v: u32| v.to_le_bytes();
    let p = |n: u64| (0x7F11_2233_4400_0000 | n).to_le_bytes();
    let (browser, scale) = (int(0x0102_0304), 1.5f32.to_le_bytes());
    let same = |id, bytes: Vec<u8>| deliver(id, bytes.clone(), bytes);

    same(4501, browser.to_vec());
    // The pixels, then ten words: the total and the update's place, the scroll,
    // the scale and the page.
    let rest = [&(1..=8).flat_map(int).collect::<Vec<u8>>()[..], &scale, &int(9)].concat();
    deliver(4502, [&browser[..], &p(1), &rest].concat(), [&browser[..], &PAD, &p(1), &rest].concat());
    // Two bools behind the pointers, one of them set by the client.
    deliver(
        4503,
        [&browser[..], &p(1), &p(2), &p(3), &[1], &JUNK].concat(),
        [&browser[..], &PAD, &p(1), &p(2), &p(3), &[1], &[0; 7]].concat(),
    );
    same(4504, browser.to_vec());
    deliver(
        4505,
        [&browser[..], &p(1), &p(2), &[1], &JUNK, &p(3), &[1], &JUNK].concat(),
        [&browser[..], &PAD, &p(1), &p(2), &[1], &[0; 7], &p(3), &[1], &[0; 7]].concat(),
    );
    for id in [4506, 4516] {
        deliver(id, [&browser[..], &p(1), &p(2)].concat(), [&browser[..], &PAD, &p(1), &p(2)].concat());
    }
    for id in [4507, 4508, 4514, 4515, 4523, 4524, 4525] {
        deliver(id, [&browser[..], &p(1)].concat(), [&browser[..], &PAD, &p(1)].concat());
    }
    same(4509, [browser, int(5), int(2)].concat());
    same(4510, [&browser[..], &[1, 0, 0, 0]].concat());
    for id in [4511, 4512] {
        same(id, [browser, int(900), int(30), scale, [1, 0, 0, 0], int(600)].concat());
    }
    deliver(
        4513,
        [&browser[..], &int(3), &int(4), &p(1), &[1, 1, 0xEE, 0xEE]].concat(),
        [&browser[..], &int(3), &int(4), &PAD, &p(1), &[1, 1], &[0; 6]].concat(),
    );
    let window = [int(1), int(2), int(3), int(4), int(5)].concat();
    deliver(4521, [&browser[..], &p(1), &window].concat(), [&browser[..], &PAD, &p(1), &window, &PAD].concat());
    same(4522, [browser, int(7)].concat());
    same(4526, browser.to_vec());
    same(4527, [browser, int(8)].concat());

    // CreateBrowser's result goes into the game's own four bytes.
    let mut r = Run::new();
    r.call(op::INIT, &[1, 480]).unwrap();
    assert_eq!(call_result(&mut r, [0x55, OUT, 4, 4501, 0]), Ok(1));
    assert_eq!(r.h.results.borrow().last().unwrap(), &Some((OUT, 4)));
}

/// D1058: ISteamParties, ISteamRemotePlay and ISteamGameSearch: every method
/// reaches the client at its own slot with each argument's own width, and with
/// every pointer NULL; the beacon's place in the client's layout; what other
/// people see is named once.
#[test]
fn the_interfaces_of_d1058_are_bridged() {
    const JUNK: u64 = 0xDEAD_BEEF_0000_0000;
    const PLACE: u64 = 0x5000;
    // A place on Windows: the type, four bytes of padding, the ID.
    let place = [&2u32.to_le_bytes()[..], &[0xEE; 4], &0x1122_3344_5566_7788u64.to_le_bytes()].concat();
    let linux = [&place[..4], &place[8..]].concat();
    for (version, methods, social) in [
        ("SteamParties002", 12, 6),
        ("STEAMREMOTEPLAY_INTERFACE_VERSION001", 7, 1),
        ("STEAMREMOTEPLAY_INTERFACE_VERSION002", 8, 1),
        ("STEAMREMOTEPLAY_INTERFACE_VERSION003", 15, 1),
        ("STEAMREMOTEPLAY_INTERFACE_VERSION004", 20, 1),
        ("SteamMatchGameSearch001", 14, 11),
    ] {
        let mut r = Run::new();
        r.m.put(0xE00, format!("{version}\0").as_bytes());
        r.m.put(0xE80, b"text\0");
        r.m.put(PLACE, &place);
        r.call(op::INIT, &[1, 480]).unwrap();
        let object = r.call(op::CREATE_INTERFACE, &[0xE00]).unwrap();
        let client = 0x1000 + *r.h.next.borrow();
        *r.h.rax.borrow_mut() = JUNK | 0x1_FF01;
        let i = steam::interface_index(version.as_bytes()).unwrap();
        let table = steam::interface(i).unwrap().methods;
        assert_eq!(table.len(), methods);
        for null in [false, true] {
            for m in table {
                let given: Vec<u64> = (0u64..)
                    .zip(m.args)
                    .map(|(n, a)| match a {
                        Arg::MemStruct(_) => PLACE,
                        Arg::Ptr | Arg::Str | Arg::Struct { .. } if null => 0,
                        Arg::Str => 0xE80,
                        Arg::Struct { .. } => PLACE,
                        // One place, where an int counts them.
                        Arg::Int if matches!(m.args[0], Arg::Struct { count: Some(1), .. }) => JUNK | 1,
                        _ => JUNK | (0x4001 + n * 0x100),
                    })
                    .collect();
                let answer = r.call(op::METHOD, &[&[object, u64::from(m.slot)], &given[..]].concat());
                let answered = match m.ret {
                    Ret::Void => 0,
                    Ret::Bool => 1,
                    Ret::I32 | Ret::U32 => 0x1_FF01,
                    Ret::U64 | Ret::SretU64 => JUNK | 0x1_FF01,
                    other => panic!("{}: {other:?}", m.name),
                };
                assert_eq!(answer, Ok(answered), "{version} {}", m.name);
                if m.args.contains(&Arg::F32) {
                    // SetMousePosition(session, x, y).
                    let low = |v: u64| v & 0xFFFF_FFFF;
                    let want = (client, m.slot, given[..1].to_vec(), vec![low(given[1]), low(given[2])], vec![]);
                    let (o, slot, ints, floats, stack, _) = r.h.by_class.borrow_mut().pop().unwrap();
                    assert_eq!((o, slot, ints, floats, stack), want, "{}", m.name);
                    continue;
                }
                let (o, slot, mut got) = r.h.calls.borrow_mut().pop().unwrap();
                assert_eq!((o, slot), (client, m.slot), "{}", m.name);
                if m.args.first().is_some_and(|a| matches!(a, Arg::MemStruct(_))) {
                    // Behind the five registers, twelve bytes in two words.
                    let word = |b: &[u8]| u64::from_le_bytes([b, &[0; 4]].concat()[..8].try_into().unwrap());
                    let want = [&given[1..], &[0, 0, word(&linux[..8]), word(&linux[8..])]].concat();
                    assert_eq!(got, want, "{}", m.name);
                    continue;
                }
                // CreateMouseCursor's sixth goes on the stack, behind the registers.
                for ((g, want), a) in got.iter_mut().zip(&given).zip(m.args) {
                    let want = match a {
                        // The client's own copy, gone by now.
                        Arg::Struct { .. } if *want != 0 => {
                            assert_ne!(*g, *want, "{}", m.name);
                            continue;
                        }
                        Arg::Bool => 1,
                        _ => *want,
                    };
                    assert_eq!(*g, want, "{}", m.name);
                }
                assert_eq!(got.len(), given.len(), "{}", m.name);
            }
        }
        let lines = r.lines.borrow();
        assert_eq!(lines.len(), social, "{version}: once each: {lines:?}");
        assert!(lines.iter().all(|l| l.contains("reaches other people") && !l.contains("text")), "{lines:?}");
    }
}

/// `SteamPartyBeaconLocation_t` as the Linux client has it: 12 bytes.
#[repr(C, packed(4))]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    kind: i32,
    id: u64,
}

/// A place and the three other arguments of the methods below.
type Placed = (Option<Place>, u64, u64, u64);

thread_local! {
    static PLACED: RefCell<Vec<Placed>> = const { RefCell::new(Vec::new()) };
}

/// The client's GetBeaconLocationData, GetBeaconDetails, CreateBeacon and
/// GetAvailableBeaconLocations: the compiler decides where each finds its
/// arguments. The last writes every place there is room for, as the client does.
extern "C" fn location_data(_this: u64, place: Place, data: u32, buffer: u64, size: u32) -> u64 {
    PLACED.with_borrow_mut(|p| p.push((Some(place), data.into(), buffer, size.into())));
    0xFF01
}
extern "C" fn beacon_details(_this: u64, _beacon: u64, _owner: u64, place: Option<&mut Place>) -> u64 {
    PLACED.with_borrow_mut(|p| p.push((place.as_deref().copied(), 0, 0, 0)));
    if let Some(place) = place {
        *place = Place { kind: 7, id: 0x0102_0304_0506_0708 };
    }
    0xFF00
}
extern "C" fn create_beacon(_this: u64, slots: u32, place: Option<&Place>, connect: u64, metadata: u64) -> u64 {
    PLACED.with_borrow_mut(|p| p.push((place.copied(), slots.into(), connect, metadata)));
    0x7_0000_0055
}
extern "C" fn available_places(_this: u64, places: Option<&mut [Place; 3]>, max: u32) -> u64 {
    PLACED.with_borrow_mut(|p| p.push((None, u64::from(places.is_some()), max.into(), 0)));
    for (n, place) in places.into_iter().flatten().enumerate().take(max as usize) {
        *place = Place { kind: n as i32 + 1, id: 0x1_0000_0000 * (n as u64 + 1) };
    }
    1
}

/// D1058: a beacon's place in the client's 12 bytes, by value, by address both
/// ways and in an array; memory the guest cannot read or write is a fault.
#[test]
fn a_beacons_place_in_both_layouts() {
    let methods = [
        (2, beacon_details as *const () as usize),
        (5, available_places as *const () as usize),
        (6, create_beacon as *const () as usize),
        (11, location_data as *const () as usize),
    ];
    let (mut r, parties) = with_real(b"SteamParties002\0", &methods);
    let windows = |kind: i32, id: u64, pad: u8| [&kind.to_le_bytes()[..], &[pad; 4], &id.to_le_bytes()].concat();
    let took = || PLACED.take();
    r.m.put(0x3000, &windows(2, 0x1122_3344_5566_7788, 0xEE));
    let place = Place { kind: 2, id: 0x1122_3344_5566_7788 };

    // By value.
    let data = |r: &Run, at: u64| r.call(op::METHOD, &[parties, 11, at, 1, 0x9000, 256]);
    assert_eq!(data(&r, 0x3000), Ok(1));
    assert_eq!(took(), [(Some(place), 1, 0x9000, 256)]);
    // A read-only copy will do; none, or one that is not all there, will not.
    for bad in [0, 0xDEAD_0000, 0x3001] {
        assert_eq!(data(&r, bad), Err(CallError::Fault), "{bad:#x}");
    }

    // A place the client reads.
    let create = |at: u64| r.call(op::METHOD, &[parties, 6, 4, at, 0x9000, 0x9100]);
    assert_eq!((create(0x3000), create(0)), (Ok(0x7_0000_0055), Ok(0x7_0000_0055)));
    assert_eq!(took(), [(Some(place), 4, 0x9000, 0x9100), (None, 4, 0x9000, 0x9100)]);
    assert_eq!(create(0x3001), Err(CallError::Fault));

    // One it writes, with the guest's own padding and what follows kept, though
    // this client answers false (D1049).
    let details = |r: &Run, at: u64| r.call(op::METHOD, &[parties, 2, 5, 0x9000, at, 0x9100, 64]);
    r.m.put(OUT, &[windows(2, 0x1122_3344_5566_7788, 0xEE), vec![0xEE; 4]].concat());
    assert_eq!(details(&r, OUT), Ok(0));
    assert_eq!(r.m.get(OUT, 20), [windows(7, 0x0102_0304_0506_0708, 0xEE), vec![0xEE; 4]].concat());
    assert_eq!(details(&r, 0), Ok(0), "NULL is the client's to answer");
    assert_eq!(took(), [(Some(place), 0, 0, 0), (None, 0, 0, 0)]);
    assert_eq!(details(&r, 0xDEAD_0000), Err(CallError::Fault));
    assert!(took().is_empty(), "nothing with a bad place reached the client");
    assert_eq!(details(&r, 0x3000), Err(CallError::Fault), "cannot be written");
    took();

    // An array: as many as the game has room for, each at its 16 bytes.
    let list = |r: &Run, at: u64, max: u64| r.call(op::METHOD, &[parties, 5, at, max]);
    r.m.put(OUT, &[0xEE; 64]);
    assert_eq!(list(&r, OUT, 0xDEAD_BEEF_0000_0002), Ok(1));
    let written = |n: u64| windows(n as i32, n << 32, 0xEE);
    assert_eq!(r.m.get(OUT, 64), [written(1), written(2), vec![0xEE; 32]].concat());
    assert_eq!(list(&r, OUT, 3), Ok(1));
    assert_eq!(r.m.get(OUT, 64), [written(1), written(2), written(3), vec![0xEE; 16]].concat());
    // No room, and no array.
    assert_eq!((list(&r, OUT, 0), list(&r, 0, 2)), (Ok(1), Ok(1)));
    assert_eq!(took().iter().map(|p| (p.1, p.2)).collect::<Vec<_>>(), [(1, 2), (1, 3), (1, 0), (0, 2)]);
    // Room that is not there; more than the bound, or a negative int.
    r.m.put(OUT, &vec![0; 4097 * 16]);
    for (at, max) in [(0xDEAD_0000, 1), (OUT + 4096 * 16, 2), (OUT, 4097), (OUT, 0xFFFF_FFFF)] {
        assert_eq!(list(&r, at, max), Err(CallError::Fault), "{at:#x} {max}");
    }
    assert!(took().is_empty());
}

/// D1058: the query for a server's friends takes the same way as the other three
/// queries: a host object of its own kind until CancelServerQuery, freed at once
/// when there is no query.
#[test]
fn a_friends_query_keeps_its_response_object() {
    let mut r = Run::new();
    r.m.put(0xE00, b"SteamMatchMakingServers003\0");
    r.call(op::INIT, &[1, 480]).unwrap();
    let servers = r.call(op::CREATE_INTERFACE, &[0xE00]).unwrap();
    let query = |answer: u64, response: u64| {
        *r.h.rax.borrow_mut() = answer;
        r.call(op::METHOD, &[servers, 16, 0xEEEE_EEEE_7F00_0001, 0x1_6987, response])
    };
    assert_eq!(query(0xEEEE_EEEE_0000_0007, 0x1_4000_9000), Ok(7));
    let last = || r.h.calls.borrow().last().unwrap().clone();
    assert_eq!(last(), (0x1001, 16, vec![0xEEEE_EEEE_7F00_0001, 0x6987, 0xF001]), "the host's object");
    assert_eq!(*r.h.responders.borrow(), [(Responder::Friends, 0x1_4000_9000)]);
    // No query: freed at once. A NULL object is NULL, and the client's to refuse.
    assert_eq!(query(0xFFFF_FFFF, 0x1_4000_A000), Ok(0xFFFF_FFFF));
    assert_eq!(*r.h.released.borrow(), [2]);
    assert_eq!(query(0xFFFF_FFFF, 0), Ok(0xFFFF_FFFF));
    assert_eq!((last().2[2], r.h.responders.borrow().len()), (0, 2));
    // Another query's cancel leaves it, its own frees it.
    r.call(op::METHOD, &[servers, 17, 8]).unwrap();
    assert_eq!(*r.h.released.borrow(), [2]);
    r.call(op::METHOD, &[servers, 17, 7]).unwrap();
    assert_eq!((last(), r.h.released.borrow().clone()), ((0x1001, 17, vec![7]), vec![2, 1]));
    assert!(r.e.lock().queries.is_empty() && r.lines.borrow().is_empty());
}

/// D1058, D1054: the friends found, in the client's order, for RunFrame's pump
/// alone: Steam_BGetCallback leaves them where they are.
#[test]
fn a_friends_answer_waits_for_a_run_frame() {
    let r = with_d915();
    let found = |id: u64, name: &[u8]| [&id.to_le_bytes()[..], &1i32.to_le_bytes(), name, &[0]].concat();
    let object = 0x1_4000_9000;
    let friends = [found(0x0110_0001_0000_0042, b"Alyx"), found(0x0110_0001_0000_0043, b"")];
    let call = |slot, data| response(Responder::Friends, object, slot, data);
    r.h.queued.borrow_mut().extend([call(0, friends[0].clone()), call(0, friends[1].clone()), call(2, vec![])]);
    let next = |kinds, first| r.call(op::NEXT_CLIENT_CALL, &[OUT, 1048, kinds, first]);
    assert_eq!(next(client_call::WITH_A_CALLBACK, 1), Ok(0));
    for (first, slot, data) in [(1, 0, &friends[0][..]), (0, 0, &friends[1]), (0, 2, &[])] {
        assert_eq!(next(client_call::EVERY, first), Ok(1));
        let header = ClientCall::read_from(&r.m.get(OUT, client_call::HEADER)).unwrap();
        let want =
            ClientCall { kind: client_call::RESPONSE, arg: slot, function: object, len: data.len() as u32, object: 5 };
        assert_eq!(header, want);
        assert_eq!(r.m.get(OUT + client_call::HEADER as u64, data.len()), data);
    }
    assert_eq!(next(client_call::EVERY, 0), Ok(0));
}

/// D1058: the callbacks of parties and Remote Play: the two with a beacon's ID
/// behind a result arrive in the Windows layout, the others as they came.
#[test]
fn the_callbacks_of_d1058_are_converted() {
    let int = |v: i32| v.to_le_bytes();
    let (beacon, owner) = (0x1122_3344_5566_7788u64.to_le_bytes(), 0x0110_0001_0000_0042u64.to_le_bytes());
    let same = |id, bytes: Vec<u8>| deliver(id, bytes.clone(), bytes);
    let text = [b'a'; 256];
    let join = [&int(1)[..], &beacon, &owner, &text].concat();
    let joined = [&int(1)[..], &[0; 4], &beacon, &owner, &text].concat();
    deliver(5301, join.clone(), joined.clone());
    deliver(5302, [&int(1)[..], &beacon].concat(), [&int(1)[..], &[0; 4], &beacon].concat());
    same(5303, [beacon, owner].concat());
    same(5304, int(1).to_vec());
    same(5305, vec![0]);
    same(5306, vec![0]);
    same(5701, int(7).to_vec());
    same(5702, int(7).to_vec());
    same(5703, (0..1024).map(|i| i as u8).collect());
    same(5704, [int(7), int(3), int(64), int(64)].concat());

    // JoinParty's result, asked for with Windows' 280 bytes.
    let mut r = Run { h: FakeHost { result: join, ..FakeHost::default() }, ..Run::new() };
    r.call(op::INIT, &[1, 480]).unwrap();
    r.m.put(OUT, &[0xEE; 288]);
    assert_eq!(call_result(&mut r, [0x55, OUT, 280, 5301, 0]), Ok(1));
    assert_eq!(r.m.get(OUT, 64), joined[..64]);
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
}

/// D1053: a message's function is called with nothing around it; its buffer has
/// a size the client could send, and the guest gets the function that frees it.
#[test]
fn a_messages_function_and_its_buffer() {
    let r = Run::new();
    assert_eq!(r.call(op::MESSAGE_FUNCTION, &[0x5550, 0x9000]), Ok(0));
    assert_eq!(*r.h.messages.borrow(), [(0x5550, 0x9000)]);
    assert_eq!(*r.h.env_checks.borrow(), 0, "not a call of the client's API");
    assert_eq!(r.call(op::MESSAGE_FUNCTION, &[0, 0x9000]), Err(CallError::Fault));
    assert_eq!(r.call(op::MESSAGE_FUNCTION, &[0x5550, 0]), Err(CallError::Fault));
    assert_eq!(r.h.messages.borrow().len(), 1);

    let free = || u64::from_le_bytes(r.m.get(OUT, 8).try_into().unwrap());
    assert_eq!(r.call(op::MESSAGE_BUFFER, &[1, OUT]), Ok(0x7100));
    assert_eq!(free(), 0x7200);
    assert_eq!(r.call(op::MESSAGE_BUFFER, &[net_message::MAX_SEND, OUT]), Ok(0x7100));
    assert_eq!(*r.h.buffers.borrow(), [1, 512 << 10]);
    for (size, at) in [(0, OUT), (net_message::MAX_SEND + 1, OUT), (u64::MAX, OUT), (1, 0), (1, 0x100)] {
        assert_eq!(r.call(op::MESSAGE_BUFFER, &[size, at]), Err(CallError::Fault), "{size:#x} {at:#x}");
    }
    assert_eq!(r.h.buffers.borrow().len(), 2, "nothing is allocated for a bad call");
    r.h.no_memory.set(true);
    assert_eq!(r.call(op::MESSAGE_BUFFER, &[1, OUT]), Ok(0));
    assert_eq!(free(), 0);
}

/// D915: GetLocalFileChange answers a name of the absolute path type (a host
/// path) by its DOS name (D1043), and the client's name otherwise.
#[test]
fn a_local_file_change_names_a_host_path_in_dos_form() {
    let mut r = with_d915();
    let storage = r.call(op::CREATE_INTERFACE, &[STORAGE]).unwrap();
    let host_path = c"/c/saves/slot1.sav".as_ptr() as u64;
    *r.h.rax.borrow_mut() = host_path;
    r.m.put(WRITABLE + 0x100, &1u32.to_le_bytes());
    let dos = r.call(op::METHOD, &[storage, 56, 0, WRITABLE, WRITABLE + 0x100]).unwrap();
    assert_eq!(r.h.string(dos, 100), br"C:\saves\slot1.sav");
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![0, WRITABLE, WRITABLE + 0x100]);
    // The API's own name, whatever it looks like; and with no type pointer
    // nothing says it is a path.
    r.m.put(WRITABLE + 0x100, &2u32.to_le_bytes());
    assert_eq!(r.call(op::METHOD, &[storage, 56, 0, WRITABLE, WRITABLE + 0x100]), Ok(host_path));
    assert_eq!(r.call(op::METHOD, &[storage, 56, 0, WRITABLE, 0]), Ok(host_path), "no type pointer");
    // No change at that index.
    *r.h.rax.borrow_mut() = 0;
    r.m.put(WRITABLE + 0x100, &1u32.to_le_bytes());
    assert_eq!(r.call(op::METHOD, &[storage, 56, 9, WRITABLE, WRITABLE + 0x100]), Ok(0));
    assert!(r.lines.borrow().is_empty());
    // Cloud file names pass as they are, separators and all.
    r.m.put(0x1000, b"saves/slot1.sav\0");
    *r.h.rax.borrow_mut() = 1;
    assert_eq!(r.call(op::METHOD, &[storage, 0, 0x1000, 0x2000, 64]), Ok(1));
    assert_eq!(r.h.calls.borrow().last().unwrap().2, vec![0x1000, 0x2000, 64]);
}

/// D915: LobbyEnter_t (504) comes from the client in 20 bytes and reaches
/// the guest in Windows' 24; RemoteStorageFileReadAsyncComplete_t (1332)
/// as a call result likewise.
#[test]
fn the_new_callbacks_are_converted() {
    let r = with_d915();
    let mut linux = 0x0186_0000_0000_0042u64.to_le_bytes().to_vec();
    linux.extend(5u32.to_le_bytes());
    linux.extend([1, 0xEE, 0xEE, 0xEE]);
    linux.extend(1u32.to_le_bytes());
    let raw = RawCallback { user: 1, id: 504, param: 0xCCCC, size: 20 };
    r.h.callbacks.borrow_mut().push((raw, linux));
    assert_eq!(r.call(op::BGET_CALLBACK, &[1, OUT]), Ok(1));
    let msg = CallbackMsg::read_from(&r.m.get(OUT, CallbackMsg::SIZE)).unwrap();
    assert_eq!(msg.size, 24);
    {
        let st = r.e.lock();
        let buf = &st.pending[0].1;
        let off = (msg.param - buf.as_ptr() as u64) as usize;
        let mut want = 0x0186_0000_0000_0042u64.to_le_bytes().to_vec();
        want.extend(5u32.to_le_bytes());
        want.extend([1, 0, 0, 0]);
        want.extend(1u32.to_le_bytes());
        want.extend([0; 4]);
        assert_eq!(&buf[off..off + 24], &want[..]);
    }
    assert!(r.lines.borrow().is_empty(), "{:?}", r.lines.borrow());
    let mut result = 0x55u64.to_le_bytes().to_vec();
    result.extend(1u32.to_le_bytes());
    result.extend(0u32.to_le_bytes());
    result.extend(64u32.to_le_bytes());
    let mut r = Run { h: FakeHost { result, ..FakeHost::default() }, ..with_d915() };
    assert_eq!(call_result(&mut r, [0x55, OUT, 24, 1332, 0]), Ok(1));
    assert_eq!(r.h.results.borrow().last().unwrap(), &None, "through a host buffer");
    let w = r.m.get(OUT, 24);
    assert_eq!(&w[..8], &0x55u64.to_le_bytes());
    assert_eq!(&w[8..20], &[1, 0, 0, 0, 0, 0, 0, 0, 64, 0, 0, 0]);
}

/// D1183: the client may give the address of a request it releases to another
/// thread's before ReleaseRequest is back: that one keeps its response object. The
/// same with the number of a query.
#[test]
fn a_released_request_is_forgotten_before_the_client_is_asked() {
    let r: &'static Run = Box::leak(Box::new(with_d915()));
    let servers = r.call(op::CREATE_INTERFACE, &[SERVERS]).unwrap();
    // RequestLANServerList and ReleaseRequest; ServerRules and CancelServerQuery.
    for (ask, release, answer) in [([1, 480, 0x5000, 0], 6, 0x7_0000_BEEF), ([15, 1, 2, 0x5000], 16, 7)] {
        *r.h.rax.borrow_mut() = answer;
        let request = move || r.call(op::METHOD, &[&[servers][..], &ask].concat());
        assert_eq!(request(), Ok(answer));
        let old = r.h.responders.borrow().len() as u64;
        *r.h.meanwhile.borrow_mut() = Some(Box::new(move || {
            assert_ne!(r.h.released.borrow().last(), Some(&old), "the client still has the object");
            assert_eq!(request(), Ok(answer));
        }));
        assert_eq!(r.call(op::METHOD, &[servers, release, answer]), Ok(0));
        assert_eq!(r.h.released.borrow().last(), Some(&old));
        assert_eq!(r.call(op::METHOD, &[servers, release, answer]), Ok(0));
        assert_eq!(r.h.released.borrow().last(), Some(&(old + 1)), "the new one is still known");
    }
}

/// D1180: a 32-bit game's DLL copies what the client answers with pointers to.
#[test]
fn a_32_bit_game_gets_copies_of_the_clients_memory() {
    const THEIRS: u64 = 0x7F00_0000_1000;
    let mut r = Run::new();
    let bitmap: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    r.h.theirs.put(THEIRS, &bitmap);
    assert_eq!(r.call(op::CLIENT_READ, &[THEIRS, OUT, bitmap.len() as u64]), Ok(1));
    assert_eq!(r.m.get(OUT, bitmap.len()), bitmap);
    assert_eq!(r.call(op::CLIENT_READ, &[THEIRS, OUT, 0]), Ok(1));
    for (from, to, len) in
        [(0, OUT, 1), (THEIRS + 199_999, OUT, 2), (THEIRS, WRITABLE - 1, 1), (u64::MAX - 70_000, OUT, 1 << 20)]
    {
        assert_eq!(r.call(op::CLIENT_READ, &[from, to, len]), Err(CallError::Fault), "{from:#x}");
    }

    assert_eq!(r.call(op::CLIENT_WRITE, &[THEIRS + 5, CLIENT, 6]), Ok(1));
    assert_eq!(r.h.theirs.get(THEIRS + 4, 8), b"\x04SteamC\x0b");
    for (theirs, game) in [(THEIRS, 0xDEAD_0000), (WRITABLE - 1, CLIENT)] {
        assert_eq!(r.call(op::CLIENT_WRITE, &[theirs, game, 6]), Err(CallError::Fault), "{theirs:#x}");
    }

    // A text ends where the client's memory may end: at a page's end, here in the
    // second page it reaches.
    let text = THEIRS + 0x5_0000 - 8;
    r.h.theirs.put(text, b"persona\0");
    r.m.put(OUT, &[0x55; 16]);
    assert_eq!(r.call(op::CLIENT_TEXT, &[text, OUT, 7]), Ok(8), "its length, and nothing written");
    assert_eq!(r.m.get(OUT, 1), [0x55]);
    assert_eq!(r.call(op::CLIENT_TEXT, &[text, OUT, 8]), Ok(8));
    assert_eq!(r.m.get(OUT, 9), b"persona\0\x55");
    assert_eq!(r.call(op::CLIENT_TEXT, &[text, 0, 0]), Ok(8));
    assert_eq!(r.call(op::CLIENT_TEXT, &[0, OUT, 16]), Err(CallError::Fault));
    assert_eq!(r.call(op::CLIENT_TEXT, &[text, 0, 8]), Err(CallError::Fault));
    let long: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8 + 1).chain([0]).collect();
    let at = text + 8 - long.len() as u64;
    r.h.theirs.put(at, &long);
    assert_eq!(r.call(op::CLIENT_TEXT, &[at, OUT, 20_000]), Ok(10_001));
    assert_eq!(r.m.get(OUT, long.len()), long);
    // D1183: an address that is not there, and a text without an end, are errors.
    r.h.theirs.put(text, b"no end..");
    for gone in [text + 8, text, at, u64::MAX - 8] {
        assert_eq!(r.call(op::CLIENT_TEXT, &[gone, OUT, 20_000]), Err(CallError::Fault), "{gone:#x}");
    }
}
