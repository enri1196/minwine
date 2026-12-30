//! The custom action server (D1151): a DLL custom action whose DLL is of
//! the other width than the installing process runs in the `msiexec.exe` of
//! its own width, as Windows runs DLL actions in a custom action server.
//!
//! The installing process starts that msiexec with two anonymous pipes. The
//! server loads the DLL and calls its entry point with a session handle of
//! its own; what the DLL asks of the session goes back over the pipes, so
//! the install's state stays where it is. The database handles and records
//! the DLL makes are the server's: it opens the package by itself, for
//! reading as the installing process does.
//!
//! Every message is a [`Frame`]. The installing process sends the package's
//! path, then the DLL's path with its entry point; the server then sends
//! questions, each answered by one frame, and last what the entry returned
//! or the error that kept it from running.

use nt_types::abi::{Plain, ProcessInformation, SecurityAttributes, StartupInfoW};

use crate::handle::{Handle, Owned};
use crate::host::{self, Bytes, Package};
use crate::imports::{self as k, RwLock};
use crate::install::{as_str, last_error, load_and_call, wz};
use crate::ptr::{GuestPtr, start_of_mut};
use crate::session::{self, Answer, Ask, Install};
use crate::text;
use crate::{ERROR_FUNCTION_FAILED, ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, ERROR_SUCCESS, code};

/// `HANDLE_FLAG_INHERIT`.
const HANDLE_FLAG_INHERIT: u32 = 1;
const INFINITE: u32 = 0xFFFF_FFFF;
/// A longer frame is no answer of ours.
const MAX_TEXT: usize = 64 << 20;

/// What a frame is.
mod kind {
    /// To the server: the package's path.
    pub const PACKAGE: u32 = 1;
    /// To the server: the DLL's path and its entry point.
    pub const RUN: u32 = 2;
    /// From the server: the entry point returned `code`.
    pub const RETURNED: u32 = 3;
    /// From the server: Windows error `code` kept it from running.
    pub const FAILED: u32 = 4;
    /// An answer: `code` and a text.
    pub const ANSWER: u32 = 5;
    // Questions.
    pub const IN_SCRIPT: u32 = 16;
    pub const GET: u32 = 17;
    pub const SET: u32 = 18;
    pub const MODE: u32 = 19;
    pub const LANGUAGE: u32 = 20;
    pub const FORMAT: u32 = 21;
    pub const CONDITION: u32 = 22;
    pub const LOG: u32 = 23;
    pub const FEATURE: u32 = 24;
    pub const COMPONENT: u32 = 25;
    pub const TARGET_PATH: u32 = 26;
    pub const SET_TARGET_PATH: u32 = 27;
    pub const SET_FEATURE: u32 = 28;
    pub const VALID_STATES: u32 = 29;
    pub const FEATURE_COST: u32 = 30;
    pub const COMPONENT_COST: u32 = 31;
}

/// The two pipe ends that one process holds, closed when dropped.
struct Link {
    read: Owned,
    write: Owned,
}

/// One message: four `u32`s (kind, code, the texts' lengths), then the
/// texts, in UTF-8.
struct Frame {
    kind: u32,
    code: u32,
    one: Bytes,
    two: Bytes,
}

impl Link {
    fn send(&self, kind: u32, code: u32, one: &[u8], two: &[u8]) -> Result<(), u32> {
        let mut out = host::bytes();
        if one.len() > MAX_TEXT || two.len() > MAX_TEXT || out.try_reserve_exact(16 + one.len() + two.len()).is_err() {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        for v in [kind, code, one.len() as u32, two.len() as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(one);
        out.extend_from_slice(two);
        crate::install::write_all(&self.write, &out)
    }

    fn read_exact(&self, n: usize) -> Result<Bytes, u32> {
        let mut out = host::bytes();
        if n > MAX_TEXT || out.try_reserve_exact(n).is_err() {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        out.resize(n, 0);
        let mut at = 0;
        while at < n {
            let mut got = 0u32;
            let rest = &mut out[at..];
            let len = rest.len() as u32;
            if k::ReadFile(self.read.handle(), start_of_mut(rest), len, GuestPtr::of(&mut got), 0) == 0 {
                return Err(last_error());
            }
            if got == 0 {
                return Err(ERROR_FUNCTION_FAILED);
            }
            at += got as usize;
        }
        Ok(out)
    }

    fn receive(&self) -> Result<Frame, u32> {
        let head = self.read_exact(16)?;
        let word = |i: usize| head[4 * i..4 * i + 4].iter().rev().fold(0u32, |a, &b| a << 8 | u32::from(b));
        let one = self.read_exact(word(2) as usize)?;
        let two = self.read_exact(word(3) as usize)?;
        Ok(Frame { kind: word(0), code: word(1), one, two })
    }
}

// --------------------------------------------------- the installing process

/// Two pipes: this process's ends, and the server's, which it inherits.
fn pipes() -> Result<(Link, Link), u32> {
    let pipe = || {
        let mut sa = SecurityAttributes {
            length: SecurityAttributes::SIZE as u32,
            inherit_handle: 1,
            ..SecurityAttributes::default()
        };
        let (mut read, mut write) = (Handle::NULL, Handle::NULL);
        match k::CreatePipe(GuestPtr::of(&mut read), GuestPtr::of(&mut write), GuestPtr::of(&mut sa), 0) {
            0 => Err(last_error()),
            _ => Ok((Owned::new(read), Owned::new(write))),
        }
    };
    let (their_read, our_write) = pipe()?;
    let (our_read, their_write) = pipe()?;
    // The server must not hold our ends, or neither side sees the other go.
    k::SetHandleInformation(our_read.handle(), HANDLE_FLAG_INHERIT, 0);
    k::SetHandleInformation(our_write.handle(), HANDLE_FLAG_INHERIT, 0);
    Ok((Link { read: our_read, write: our_write }, Link { read: their_read, write: their_write }))
}

fn push_number(out: &mut Bytes, mut n: u64) {
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    loop {
        i -= 1;
        digits[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[i..]);
}

/// Start the msiexec.exe of the other width as the server of `theirs`: its
/// process.
fn start(theirs: &Link) -> Result<Owned, u32> {
    // The install's thread sees both system directories under their own
    // names (its redirection is off).
    let mut windows = [0u16; 260];
    let n = k::GetWindowsDirectoryW(start_of_mut(&mut windows), windows.len() as u32) as usize;
    let windows = windows.get(..n).filter(|w| !w.is_empty()).and_then(text::utf8_of).ok_or(ERROR_FUNCTION_FAILED)?;
    let mut line = host::bytes();
    if line.try_reserve(windows.len() + 90).is_err() {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    line.push(b'"');
    line.extend_from_slice(as_str(&windows).trim_end_matches('\\').as_bytes());
    line.extend_from_slice(if crate::install::WOW64 { b"\\System32" } else { b"\\SysWOW64" });
    line.extend_from_slice(b"\\msiexec.exe\" /MinwineCustomAction ");
    push_number(&mut line, theirs.read.handle().wide());
    line.push(b' ');
    push_number(&mut line, theirs.write.handle().wide());
    let mut line = wz(as_str(&line)).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut startup = StartupInfoW { cb: StartupInfoW::SIZE as u32, ..StartupInfoW::default() };
    let mut info = ProcessInformation::default();
    let ok = k::CreateProcessW(
        GuestPtr::null(),
        start_of_mut(&mut line),
        GuestPtr::null(),
        GuestPtr::null(),
        1,
        0,
        GuestPtr::null(),
        GuestPtr::null(),
        GuestPtr::of(&mut startup),
        GuestPtr::of(&mut info),
    );
    if ok == 0 {
        return Err(last_error());
    }
    Ok(crate::install::started(&info))
}

/// Run `entry` of DLL `path` in the msiexec.exe of the other width, over
/// `state`: what it returned, or the error that kept it from running. An
/// action that ends its process is the pipe's error.
pub(crate) fn run(path: &str, entry: &str, state: &mut Install) -> Result<u32, u32> {
    let (ours, theirs) = pipes()?;
    let process = start(&theirs);
    drop(theirs);
    let process = process?;
    let result = serve(&ours, path, entry, state);
    // Our ends go first, so a server still waiting for an answer ends.
    drop(ours);
    k::WaitForSingleObject(process.handle(), INFINITE);
    result
}

/// Send the action and answer its questions until it is done.
fn serve(link: &Link, path: &str, entry: &str, state: &mut Install) -> Result<u32, u32> {
    link.send(kind::PACKAGE, 0, state.get("OriginalDatabase").as_bytes(), &[])?;
    link.send(kind::RUN, 0, path.as_bytes(), entry.as_bytes())?;
    loop {
        let f = link.receive()?;
        let (one, two) = (as_str(&f.one), as_str(&f.two));
        let ask = match f.kind {
            kind::RETURNED => return Ok(f.code),
            kind::FAILED => return Err(f.code),
            kind::IN_SCRIPT => Ask::InScript,
            kind::GET => Ask::Get(one),
            kind::SET => Ask::Set(one, two),
            kind::MODE => Ask::Mode(f.code),
            kind::LANGUAGE => Ask::Language,
            kind::FORMAT => Ask::Format(one),
            kind::CONDITION => Ask::Condition(one),
            kind::FEATURE => Ask::Feature(one),
            kind::COMPONENT => Ask::Component(one),
            kind::TARGET_PATH => Ask::TargetPath(one),
            kind::SET_TARGET_PATH => Ask::SetTargetPath(one, two),
            kind::SET_FEATURE => Ask::SetFeature(one, f.code),
            kind::VALID_STATES => Ask::ValidStates(one),
            kind::FEATURE_COST => Ask::FeatureCost(one, f.code),
            kind::COMPONENT_COST => Ask::ComponentCost(one, f.code),
            kind::LOG => {
                crate::install::log_line(one);
                link.send(kind::ANSWER, ERROR_SUCCESS, &[], &[])?;
                continue;
            }
            _ => return Err(ERROR_FUNCTION_FAILED),
        };
        let answer = session::answer(state, ask);
        link.send(kind::ANSWER, answer.code, &answer.text, &[])?;
    }
}

// --------------------------------------------------------------- the server

/// The link to the installing process, while the action runs. An action's
/// threads share it: the one that asks has it until the answer is there, and
/// the others wait. So a question, its answer and the action's return never
/// mix in the pipes.
static LINK: RwLock<Option<Link>> = RwLock::new(None);

/// Ask the installing process; `None` when it is gone.
pub(crate) fn ask(ask: Ask<'_>) -> Option<Answer> {
    let (kind, code, one, two) = match ask {
        Ask::InScript => (kind::IN_SCRIPT, 0, "", ""),
        Ask::Get(name) => (kind::GET, 0, name, ""),
        Ask::Set(name, value) => (kind::SET, 0, name, value),
        Ask::Mode(mode) => (kind::MODE, mode, "", ""),
        Ask::Language => (kind::LANGUAGE, 0, "", ""),
        Ask::Format(template) => (kind::FORMAT, 0, template, ""),
        Ask::Condition(statement) => (kind::CONDITION, 0, statement, ""),
        Ask::Feature(name) => (kind::FEATURE, 0, name, ""),
        Ask::Component(name) => (kind::COMPONENT, 0, name, ""),
        Ask::TargetPath(name) => (kind::TARGET_PATH, 0, name, ""),
        Ask::SetTargetPath(name, path) => (kind::SET_TARGET_PATH, 0, name, path),
        Ask::SetFeature(name, state) => (kind::SET_FEATURE, state, name, ""),
        Ask::ValidStates(name) => (kind::VALID_STATES, 0, name, ""),
        Ask::FeatureCost(name, how) => (kind::FEATURE_COST, how, name, ""),
        Ask::ComponentCost(name, state) => (kind::COMPONENT_COST, state, name, ""),
    };
    question(kind, code, one, two)
}

/// Write `line` to the install's log; `None` when the installing process is
/// gone.
pub(crate) fn log(line: &str) -> Option<()> {
    question(kind::LOG, 0, line, "").map(|_| ())
}

fn question(kind: u32, code: u32, one: &str, two: &str) -> Option<Answer> {
    let link = LINK.write();
    let link = link.as_ref()?;
    link.send(kind, code, one.as_bytes(), two.as_bytes()).ok()?;
    let f = link.receive().ok()?;
    (f.kind == kind::ANSWER).then_some(Answer { code: f.code, text: f.one })
}

/// `UINT minwine_custom_action(HANDLE read, HANDLE write)`, minwine's own:
/// the server's side, which msiexec.exe runs for `/MinwineCustomAction`.
/// Its exit code: 0 once the action ran or failed to start.
pub extern "system" fn minwine_custom_action(read: Handle, write: Handle) -> u32 {
    code(action(Link { read: Owned::new(read), write: Owned::new(write) }))
}

fn action(link: Link) -> Result<(), u32> {
    let package = link.receive()?;
    let run = link.receive()?;
    if package.kind != kind::PACKAGE || run.kind != kind::RUN {
        return Err(ERROR_INVALID_PARAMETER);
    }
    // A package that does not open here leaves MsiGetActiveDatabase
    // without a database; the action runs.
    let package = text::wide_of_utf8(&package.one).and_then(|p| Package::open(&p).ok());
    let Ok(h) = session::open_remote(package) else {
        return link.send(kind::FAILED, ERROR_NOT_ENOUGH_MEMORY, &[], &[]);
    };
    *LINK.write() = Some(link);
    let result = load_and_call(as_str(&run.one), as_str(&run.two), || Ok(h));
    // The session ends with the action. A thread that it left behind has its
    // answer first, and asks nothing more.
    session::finish(h);
    let link = LINK.write().take().ok_or(ERROR_FUNCTION_FAILED)?;
    match result {
        Ok(code) => link.send(kind::RETURNED, code, &[], &[]),
        Err(e) => link.send(kind::FAILED, e, &[], &[]),
    }
}
