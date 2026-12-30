//! A managed program's run, from `_CorExeMain` to the end of the process.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use guest_common::log::log;
use guest_common::ptr::{FnPtr, start_of};
use shell::argv::{self, Sink};

use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::mixed;
use crate::mono::{self, Domain, Object};
use crate::text::{NoMemory, Utf8, Wide, command_line};
use crate::{GuestPtr, Handle};

/// The runtime Mono has: the one of the .NET Framework 4.x, which runs the
/// programs made for the earlier ones too.
const VERSION: &[u8] = b"v4.0.30319\0";
/// `CLR_E_SHIM_RUNTIMELOAD`: no runtime could be loaded.
const RUNTIME_LOAD: u32 = 0x8013_1700;
/// The code of the exception a managed one is on Windows, and so the exit
/// code of a program that did not catch it.
pub const EXCEPTION_COMPLUS: u32 = 0xE043_4352;

/// Start the runtime for the program at `path`: its domain, with
/// `<program>.config` as its configuration. `None` without a runtime.
fn start(path: &Wide) -> Result<Option<GuestPtr<Domain>>, NoMemory> {
    if !mono::load()? {
        log(&[b"mscoree.dll: no .NET runtime: C:\\Windows\\mono is not in this installation of minwine"]);
        return Ok(None);
    }
    let (lib, etc) = (mono::path(r"\lib")?.utf8()?, mono::path(r"\etc")?.utf8()?);
    mono::set_dirs(lib.at(), etc.at());
    mono::config_parse(GuestPtr::null());
    let (folder, name) = path.split_path();
    let domain = mono::init(Utf8::of(name)?.at(), start_of(VERSION));
    if domain.is_null() {
        log(&[b"mscoree.dll: the .NET runtime did not start"]);
        return Ok(None);
    }
    let mut config = path.utf8()?;
    config.push(b".config")?;
    mono::set_config(domain, Utf8::of(folder)?.at(), config.at());
    mono::on_unhandled(FnPtr::of(unhandled as mono::OnUnhandled), GuestPtr::null());
    mixed::install();
    READY.store(true, Ordering::Release);
    Ok(Some(domain))
}

/// Did [`start`] start the runtime?
static READY: AtomicBool = AtomicBool::new(false);
/// Does the runtime run in this process?
pub fn running() -> bool {
    READY.load(Ordering::Acquire)
}

/// Held while a native process starts it.
static STARTING: RwLock<()> = RwLock::new(());

/// The runtime, for native code that calls a managed method: a native
/// process has none before its first such call. `false` if it does not start.
pub fn ready() -> Result<bool, NoMemory> {
    if READY.load(Ordering::Acquire) {
        return Ok(true);
    }
    let _one = STARTING.write();
    if READY.load(Ordering::Acquire) {
        return Ok(true);
    }
    Ok(start(&Wide::program()?)?.is_some())
}

/// An exception nothing caught, which Mono has written to the standard error:
/// the process ends with Windows' code, without running more of the program.
extern "C" fn unhandled(_exception: GuestPtr<Object>, _data: GuestPtr<u8>) {
    // Not TerminateProcess: the C runtime Mono prints with has yet to flush.
    exit(EXCEPTION_COMPLUS)
}

/// The command line's arguments in UTF-8.
struct Arguments {
    list: Vec<Utf8, ProcessHeap>,
    failed: bool,
    units: Vec<u16, ProcessHeap>,
}

impl Sink for Arguments {
    fn unit(&mut self, c: u16) {
        match self.units.try_reserve(1) {
            Ok(()) => self.units.push(c),
            Err(_) => self.failed = true,
        }
    }

    fn end(&mut self) {
        match (Utf8::of(&self.units), self.list.try_reserve(1)) {
            (Ok(t), Ok(())) => self.list.push(t),
            _ => self.failed = true,
        }
        self.units.clear();
    }
}

impl Arguments {
    /// The process's, the program's path first.
    fn read(path: &Wide) -> Result<Arguments, NoMemory> {
        let heap = ProcessHeap::new;
        let mut a = Arguments { list: Vec::new_in(heap()), failed: false, units: Vec::new_in(heap()) };
        let line = command_line();
        argv::split(|i| if i < line.len() { line.get(i) } else { 0 }, &mut a);
        if a.failed {
            return Err(NoMemory);
        }
        if let Some(first) = a.list.first_mut() {
            *first = path.utf8()?;
        }
        Ok(a)
    }

    /// `argv`, with a NULL at its end.
    fn pointers(&self) -> Result<Vec<GuestPtr<u8>, ProcessHeap>, NoMemory> {
        let mut v = Vec::new_in(ProcessHeap::new());
        v.try_reserve_exact(self.list.len() + 1).map_err(|_| NoMemory)?;
        v.extend(self.list.iter().map(Utf8::at));
        v.push(GuestPtr::null());
        Ok(v)
    }
}

/// Run the program the process was made for: its exit code.
fn run() -> Result<u32, NoMemory> {
    let path = Wide::program()?;
    let Some(domain) = start(&path)? else { return Ok(RUNTIME_LOAD) };
    let file = path.utf8()?;
    let program = match mixed::program()? {
        Some(loaded) => loaded,
        None => mono::assembly_open(domain, file.at()),
    };
    if program.is_null() {
        log(&[b"mscoree.dll: the .NET runtime cannot open ", file.get()]);
        return Ok(RUNTIME_LOAD);
    }
    let arguments = Arguments::read(&path)?;
    let argv = arguments.pointers()?;
    mono::exec(domain, program, arguments.list.len() as i32, start_of(&argv));
    // Main returned; the program goes on while one of its foreground threads
    // does. `Environment.ExitCode` holds what Main returned, or what the
    // program put there since.
    mono::wait_for_threads();
    let code = mono::exit_code();
    mono::quit();
    Ok(code)
}

/// `_CorExeMain`: it does not return.
pub fn main() -> ! {
    let code = run().unwrap_or_else(|NoMemory| {
        log(&[b"mscoree.dll: no memory to start the program"]);
        RUNTIME_LOAD
    });
    exit(code)
}

/// `ExitProcess`, which does not return.
pub fn exit(code: u32) -> ! {
    k::ExitProcess(code);
    k::TerminateProcess(Handle::CURRENT_PROCESS, code);
    guest_common::rt::fail_fast(nt_types::NtStatus::UNSUCCESSFUL)
}
