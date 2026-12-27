//! Serial ports (D1305): a host terminal opened as a file is one
//! ([`sys::serial::open`] says which terminals). Its codes are
//! `ntddser.h`'s, its behaviour what Learn says of the communication
//! functions and what Microsoft's serial driver sample does where Learn is
//! silent.
//!
//! - **Requests.** Reads, writes, waits for an event and flushes wait in
//!   [`SerialEnd`], in order: only the first read takes input, only the first
//!   write sends. [`step`] moves one as far as it goes without waiting. The
//!   reactor steps a request when it gets it, when the device is ready
//!   ([`State::arm`]), when its time is up, and when something else about the
//!   port changed ([`Executor::recheck`]): a purge, a new event mask, a
//!   request before it that ended.
//! - **Locks.** The port's state has a lock of its own, a leaf but for the
//!   executor's queue: never taken by one who waits.
//! - **What the device has not** (modem lines, a break, error counts) is an
//!   error, not a value.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nt_abi::NtRequest;
use nt_types::NtStatus;
use nt_types::abi::Plain;
use nt_types::serial::{
    CommProp, SerialChars, SerialHandflow, SerialLineControl, SerialQueueSize, SerialStatus, SerialTimeouts, error,
    event, handflow, hold, ioctl, line, prop, purge,
};
use sys::serial::{Drive, Errors, Flow, Line, Lines, Parity, Saved};

use crate::files::{HandOff, IoWait, Prepared};
use crate::handles::{Access, FileObject, Object};
use crate::pending::{self, Executor, IoResult, Operation, RequestId};
use crate::registry::Registry;
use crate::vfs::{NtPath, Root};
use crate::{CallCtx, NtLayer};

/// The input queue at first, and the most `SetupComm` gives.
const QUEUE: usize = 4096;
const MAX_QUEUE: usize = 1 << 20;
/// How often what the host does not announce is looked at: modem lines, error
/// counts, the end of sending.
const LOOK: Duration = Duration::from_millis(20);
const MODEM_EVENTS: u32 = event::CTS | event::DSR | event::RLSD | event::RING;
const ERROR_EVENTS: u32 = event::ERR | event::BREAK;

/// What a [`step`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// The request ended, and is no longer the port's: its result, and a
    /// read's data.
    Done(IoResult, Vec<u8>),
    /// It waits: step it again after this long at most, or when
    /// [`Executor::recheck`] says so.
    Wait(Option<Duration>),
}

#[derive(Debug)]
enum Kind {
    Read {
        length: usize,
        data: Vec<u8>,
        last: Option<Instant>,
    },
    Write {
        data: Vec<u8>,
        done: usize,
    },
    /// `WaitCommEvent`.
    Event,
    Flush,
}

#[derive(Debug)]
struct Op {
    id: RequestId,
    kind: Kind,
    /// When it became the first of its kind, and the timeouts then.
    started: Option<(Instant, SerialTimeouts)>,
    /// Something else ended it, with this.
    ended: Option<NtStatus>,
}

/// A file object that is a serial port.
#[derive(Debug)]
pub struct SerialEnd {
    state: Mutex<State>,
    executor: Option<Arc<dyn Executor>>,
    /// Last: the device gets its settings back when the rest is gone.
    _saved: Saved,
}

struct State {
    /// The port again, for the executor's polls: they do not keep the file
    /// object.
    fd: Arc<OwnedFd>,
    /// Received and not read.
    input: VecDeque<u8>,
    queue: usize,
    chars: SerialChars,
    handflow: SerialHandflow,
    timeouts: SerialTimeouts,
    /// `SetCommMask`'s events, and those that came since a wait took them.
    mask: u32,
    history: u32,
    ops: Vec<Op>,
    /// The modem lines when last looked at; `None` for a device without.
    lines: Option<Lines>,
    counts: Option<Errors>,
    /// `SERIAL_ERROR_*` since `ClearCommError`.
    errors: u32,
    /// Something was written since `EV_TXEMPTY`.
    unsent: bool,
    breaking: bool,
    held: bool,
    /// The device is gone: unplugged, or the other end of a pseudoterminal
    /// closed.
    gone: bool,
    /// The executor's polls, for input and for output.
    armed: [Option<u64>; 2],
    /// The other requests of the port may have something to do.
    changed: bool,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State").field("mask", &self.mask).field("ops", &self.ops).finish_non_exhaustive()
    }
}

impl Drop for SerialEnd {
    fn drop(&mut self) {
        let armed = self.state.get_mut().unwrap_or_else(PoisonError::into_inner).armed;
        if let Some(e) = &self.executor {
            armed.into_iter().flatten().for_each(|key| e.remove_poll(key));
        }
    }
}

/// The status of a failed call on the device.
fn status(e: &io::Error) -> NtStatus {
    const EIO: i32 = 5;
    const ENODEV: i32 = 19;
    const ENXIO: i32 = 6;
    match (e.kind(), e.raw_os_error()) {
        // The speed, the characters or the flow control it does not have.
        (io::ErrorKind::InvalidInput, None) => NtStatus::INVALID_PARAMETER,
        // Unplugged (inferred: Learn names no code).
        (_, Some(EIO | ENODEV | ENXIO)) => NtStatus::DEVICE_NOT_CONNECTED,
        // A request the device does not know.
        _ => NtStatus::INVALID_DEVICE_REQUEST,
    }
}

/// The prefix key that says which of the host's serial ports programs may open
/// (D1412): each value's name is the port's (`COM1`), its text the host's path.
const PORTS: [&str; 3] = ["SOFTWARE", "minwine", "SerialPorts"];

/// The ports the user gave the prefix: name and host path.
fn configured(r: &mut Registry) -> impl Iterator<Item = (String, PathBuf)> {
    const REG_SZ: u32 = 1;
    r.machine_values(&PORTS).into_iter().filter(|v| v.1 == REG_SZ).filter_map(|(name, _, data)| {
        let units = data.as_chunks::<2>().0.iter().map(|&u| u16::from_le_bytes(u)).take_while(|&u| u != 0);
        let path: String = char::decode_utf16(units).collect::<Result<_, _>>().ok()?;
        path.starts_with('/').then(|| (name, path.into()))
    })
}

/// May a program have the character device with this `st_rdev` opened? A
/// pseudoterminal, which is another program's end, or a port the user gave the
/// prefix. Opening any other can already change it: a serial port raises its
/// lines, which resets what hangs on some.
pub(crate) fn may_open(r: &mut Registry, rdev: u64) -> bool {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let is = |p: &PathBuf| std::fs::metadata(p).is_ok_and(|m| m.file_type().is_char_device() && m.rdev() == rdev);
    sys::serial::is_pseudoterminal(rdev) || configured(r).any(|(_, p)| is(&p))
}

/// The host file the absolute name `name` (`\??\COM1`) stands for, if the user
/// gave the prefix a port of that name.
pub(crate) fn named(r: &mut Registry, name: &[u16]) -> Option<NtPath> {
    let name = String::from_utf16(name).ok()?;
    let at = [r"\??\", r"\DosDevices\", r"\GLOBAL??\"].iter().find_map(|p| {
        let (head, port) = name.split_at_checked(p.len())?;
        head.eq_ignore_ascii_case(p).then_some(port)
    })?;
    let com = at.get(..3).is_some_and(|c| c.eq_ignore_ascii_case("COM"));
    let (_, path) = configured(r).find(|(n, _)| com && n.eq_ignore_ascii_case(at))?;
    let components = path.to_str()?.split('/').filter(|c| !c.is_empty()).map(str::to_string).collect::<Vec<_>>();
    // Names of one directory each, as every other path has.
    if components.is_empty() || components.iter().any(|c| c == "." || c == "..") {
        return None;
    }
    Some(NtPath::File { root: Root::Z, components, trailing_separator: false })
}

/// The port the character device `probe` is, opened for a program, and its
/// end. Every device that is no port, and one somebody has, is
/// `STATUS_ACCESS_DENIED`.
pub(crate) fn open(b: &NtLayer, probe: &File, write: bool) -> Result<(File, SerialEnd), NtStatus> {
    let fd = sys::serial::open(probe.as_fd(), write).map_err(|_| NtStatus::ACCESS_DENIED)?;
    let end = SerialEnd::new(fd.as_fd(), b.executor.clone()).map_err(|_| NtStatus::ACCESS_DENIED)?;
    Ok((fd.into(), end))
}

impl SerialEnd {
    fn new(fd: std::os::fd::BorrowedFd<'_>, executor: Option<Arc<dyn Executor>>) -> io::Result<SerialEnd> {
        let saved = Saved::take(fd)?;
        let state = State {
            fd: Arc::new(fd.try_clone_to_owned()?),
            input: VecDeque::new(),
            queue: QUEUE,
            chars: SerialChars { xon: 0x11, xoff: 0x13, ..SerialChars::default() },
            // Both lines raised, as the host's open leaves them; the limits
            // are the sample's.
            handflow: SerialHandflow {
                control: handflow::DTR_CONTROL,
                replace: handflow::RTS_CONTROL,
                xon_limit: (QUEUE / 2) as i32,
                xoff_limit: (QUEUE / 8) as i32,
            },
            timeouts: SerialTimeouts::default(),
            mask: 0,
            history: 0,
            ops: Vec::new(),
            lines: sys::serial::lines(fd).ok(),
            counts: sys::serial::errors(fd).ok(),
            errors: 0,
            unsent: false,
            breaking: false,
            held: false,
            gone: false,
            armed: [None; 2],
            changed: false,
        };
        Ok(SerialEnd { state: Mutex::new(state), executor, _saved: saved })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The end of a file object that is a port.
fn end_of(f: &FileObject) -> &SerialEnd {
    f.serial.as_ref().expect("a serial port")
}

/// The time `multiplier` and `constant` give `length` bytes; `None` for no
/// limit.
fn total(multiplier: u32, constant: u32, length: usize) -> Option<Duration> {
    (multiplier != 0 || constant != 0).then(|| {
        Duration::from_millis(u64::from(multiplier).saturating_mul(length as u64).saturating_add(u64::from(constant)))
    })
}

impl State {
    /// Note events that happened, of those the program asked for.
    fn note(&mut self, events: u32) {
        let new = events & self.mask & !self.history;
        self.history |= new;
        self.changed |= new != 0;
    }

    /// Take what the device received, as far as the queue has room, and no more
    /// than a queue of it at once: NULs that are stripped fill none, and the
    /// executor has other requests.
    fn pump(&mut self, mut device: &File) {
        let mut buf = [0u8; 4096];
        let mut gone = false;
        let mut taken = 0;
        while !self.gone && !gone && self.input.len() < self.queue && taken < self.queue {
            let room = (self.queue - self.input.len()).min(buf.len());
            let n = match device.read(&mut buf[..room]) {
                Ok(0) => {
                    gone = true;
                    continue;
                }
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    gone = true;
                    continue;
                }
            };
            taken += n;
            let strip = self.handflow.replace & handflow::NULL_STRIPPING != 0;
            let mark = self.queue - self.queue / 5;
            let below = self.input.len() < mark;
            let mut events = 0;
            for &c in buf[..n].iter().filter(|&&c| !strip || c != 0) {
                self.input.push_back(c);
                events |= event::RXCHAR | if c == self.chars.event { event::RXFLAG } else { 0 };
            }
            if below && self.input.len() >= mark {
                events |= event::RX80FULL;
            }
            self.changed |= events != 0;
            self.note(events);
        }
        self.gone |= gone;
        self.changed |= gone;
    }

    /// Look at what the host does not announce.
    fn look(&mut self, device: &File) {
        let fd = device.as_fd();
        if let (Some(old), Ok(new)) = (self.lines, sys::serial::lines(fd)) {
            self.lines = Some(new);
            let mut events = 0;
            for (changed, bit) in [
                (old.cts != new.cts, event::CTS),
                (old.dsr != new.dsr, event::DSR),
                (old.carrier != new.carrier, event::RLSD),
                // The end of a ring, as the UART reports it.
                (old.ring && !new.ring, event::RING),
            ] {
                events |= if changed { bit } else { 0 };
            }
            self.note(events);
        }
        if let (Some(old), Ok(new)) = (self.counts, sys::serial::errors(fd)) {
            self.counts = Some(new);
            let mut errors = 0;
            for (changed, bit) in [
                (old.breaks != new.breaks, error::BREAK),
                (old.framing != new.framing, error::FRAMING),
                (old.overrun != new.overrun, error::OVERRUN),
                (old.queue_overrun != new.queue_overrun, error::QUEUE_OVERRUN),
                (old.parity != new.parity, error::PARITY),
            ] {
                errors |= if changed { bit } else { 0 };
            }
            self.errors |= errors;
            self.note(if errors & error::BREAK != 0 { event::BREAK } else { 0 });
            self.note(if errors & !error::BREAK != 0 { event::ERR } else { 0 });
        }
        if self.unsent && !self.writing() && sys::serial::unsent(fd).is_ok_and(|n| n == 0) {
            self.unsent = false;
            self.note(event::TXEMPTY);
        }
    }

    fn writing(&self) -> bool {
        self.ops.iter().any(|o| matches!(o.kind, Kind::Write { .. }))
    }

    /// Have the executor recheck the port when the device has input, or room
    /// for output. False if it cannot, and the caller looks again by time.
    fn arm(&mut self, f: &Arc<FileObject>, output: bool) -> bool {
        let slot = &mut self.armed[usize::from(output)];
        if slot.is_some() {
            return true;
        }
        let Some(executor) = &end_of(f).executor else { return false };
        let (file, again) = (Arc::downgrade(f), executor.clone());
        let sink = Box::new(move |_| {
            if let Some(f) = file.upgrade() {
                end_of(&f).lock().armed[usize::from(output)] = None;
                again.recheck(&f);
            }
        });
        let events = if output { sys::serial::POLLOUT } else { sys::serial::POLLIN };
        *slot = executor.poll_once(self.fd.clone(), events, sink).ok();
        slot.is_some()
    }

    /// Request `i` ends.
    fn done(&mut self, i: usize, status: NtStatus) -> Step {
        let op = self.ops.remove(i);
        self.changed = true;
        let (n, staging) = match op.kind {
            Kind::Read { data, .. } => (data.len(), data),
            Kind::Write { done, data } => (done, data),
            Kind::Event | Kind::Flush => (0, Vec::new()),
        };
        // Success and a timeout are results even of nothing; a failure is one
        // only if something moved.
        let result = if n > 0 || status.to_raw() >> 30 == 0 { Ok((status, n as u64)) } else { Err(status) };
        Step::Done(result, staging)
    }

    /// The events a wait takes: 0 when the mask changed under it.
    fn event(&mut self, i: usize, events: u32) -> Step {
        self.ops.remove(i);
        Step::Done(Ok((NtStatus::SUCCESS, 4)), events.to_le_bytes().to_vec())
    }

    fn step(&mut self, f: &Arc<FileObject>, id: RequestId, arm: bool) -> Step {
        let now = Instant::now();
        let Some(i) = self.ops.iter().position(|o| o.id == id) else {
            return Step::Done(Err(NtStatus::CANCELLED), Vec::new());
        };
        if let Some(status) = self.ops[i].ended {
            return match self.ops[i].kind {
                Kind::Event if status == NtStatus::SUCCESS => self.event(i, 0),
                _ => self.done(i, status),
            };
        }
        let first = |ops: &[Op]| {
            !ops[..i].iter().any(|o| std::mem::discriminant(&o.kind) == std::mem::discriminant(&ops[i].kind))
        };
        let (poll, until) = match self.ops[i].kind {
            // Nothing to move: not even its turn is waited for.
            Kind::Read { length: 0, .. } => return self.done(i, NtStatus::SUCCESS),
            Kind::Write { ref data, .. } if data.is_empty() => return self.done(i, NtStatus::SUCCESS),
            Kind::Read { .. } | Kind::Write { .. } if !first(&self.ops) => return Step::Wait(None),
            Kind::Read { .. } => match self.read(&f.file, i, now) {
                Ok(until) => (Some(false), until),
                Err(status) => return self.done(i, status),
            },
            Kind::Write { .. } => match self.write(&f.file, i, now) {
                Ok(until) => ((!self.breaking).then_some(true), until),
                Err(status) => return self.done(i, status),
            },
            Kind::Event => {
                self.pump(&f.file);
                self.look(&f.file);
                if self.history != 0 {
                    let events = std::mem::take(&mut self.history);
                    return self.event(i, events);
                }
                if self.gone {
                    return self.done(i, NtStatus::DEVICE_NOT_CONNECTED);
                }
                let timed = self.mask & MODEM_EVENTS != 0 && self.lines.is_some()
                    || self.mask & ERROR_EVENTS != 0 && self.counts.is_some()
                    || self.mask & event::TXEMPTY != 0 && self.unsent && !self.writing();
                // Whatever the events: only the input says the device is gone.
                let input = self.input.len() < self.queue;
                (input.then_some(false), timed.then_some(LOOK))
            }
            Kind::Flush => {
                let before = self.ops[..i].iter().any(|o| matches!(o.kind, Kind::Write { .. }));
                if before {
                    return Step::Wait(None);
                }
                match sys::serial::unsent(f.file.as_fd()) {
                    Ok(0) => return self.done(i, NtStatus::SUCCESS),
                    Ok(_) => (None, Some(LOOK)),
                    Err(e) => return self.done(i, status(&e)),
                }
            }
        };
        match poll {
            Some(output) if arm && !self.arm(f, output) => Step::Wait(Some(until.map_or(LOOK, |u| u.min(LOOK)))),
            _ => Step::Wait(until),
        }
    }

    /// Read `i`, the first: what is there. `Err` with its status when it is
    /// over, else how long it may still wait (Learn's `COMMTIMEOUTS`; the
    /// combinations with an interval of `MAXDWORD` that it does not name are
    /// the sample's).
    fn read(&mut self, device: &File, i: usize, now: Instant) -> Result<Option<Duration>, NtStatus> {
        const MAX: u32 = u32::MAX;
        let (since, t) = *self.ops[i].started.get_or_insert((now, self.timeouts));
        let (left, whole, count, came) = loop {
            self.pump(device);
            let Kind::Read { length, data, last } = &mut self.ops[i].kind else { unreachable!("a read") };
            let n = (*length - data.len()).min(self.input.len());
            data.extend(self.input.drain(..n));
            if n > 0 {
                *last = Some(now);
            }
            let left = *length - data.len();
            if n == 0 || left == 0 {
                break (left, *length, data.len(), *last);
            }
        };
        if left == 0 {
            return Err(NtStatus::SUCCESS);
        }
        if self.gone {
            return Err(if count > 0 { NtStatus::SUCCESS } else { NtStatus::DEVICE_NOT_CONNECTED });
        }
        let limit = if t.read_interval == MAX {
            let nothing = t.read_multiplier == 0 && t.read_constant == 0;
            if nothing || count > 0 && t.read_constant != MAX {
                return Err(NtStatus::SUCCESS);
            }
            match (t.read_multiplier, t.read_constant) {
                (_, MAX) => None,
                (MAX, constant) => Some(Duration::from_millis(constant.into())),
                (multiplier, constant) => total(multiplier, constant, whole),
            }
        } else {
            total(t.read_multiplier, t.read_constant, whole)
        };
        let interval = (t.read_interval != 0 && t.read_interval != MAX)
            .then_some(came)
            .flatten()
            .map(|at| at + Duration::from_millis(t.read_interval.into()));
        Self::left(now, [limit.map(|d| since + d), interval])
    }

    /// Write `i`, the first: what the device takes. As [`State::read`].
    fn write(&mut self, mut device: &File, i: usize, now: Instant) -> Result<Option<Duration>, NtStatus> {
        let (since, t) = *self.ops[i].started.get_or_insert((now, self.timeouts));
        let breaking = self.breaking;
        let Kind::Write { data, done } = &mut self.ops[i].kind else { unreachable!("a write") };
        let whole = data.len();
        while !breaking && *done < whole {
            match device.write(&data[*done..]) {
                Ok(n) => {
                    *done += n;
                    self.unsent = true;
                    if n == 0 {
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(status(&e)),
            }
        }
        if *done == whole {
            return Err(NtStatus::SUCCESS);
        }
        if self.gone {
            return Err(NtStatus::DEVICE_NOT_CONNECTED);
        }
        Self::left(now, [total(t.write_multiplier, t.write_constant, whole).map(|d| since + d), None])
    }

    /// The time to the first of the deadlines; `Err` if it is over.
    fn left(now: Instant, deadlines: [Option<Instant>; 2]) -> Result<Option<Duration>, NtStatus> {
        match deadlines.into_iter().flatten().min() {
            Some(at) if at <= now => Err(NtStatus::TIMEOUT),
            at => Ok(at.map(|at| at - now)),
        }
    }

    /// End the reads or writes there are, as a purge does.
    fn abort(&mut self, reads: bool) {
        for o in &mut self.ops {
            if matches!((&o.kind, reads), (Kind::Read { .. }, true) | (Kind::Write { .. }, false)) {
                o.ended.get_or_insert(NtStatus::CANCELLED);
                self.changed = true;
            }
        }
    }
}

/// Is the file object a serial port?
pub fn is_port(f: &FileObject) -> bool {
    f.serial.is_some()
}

/// Request `job` is the port's now, in its turn; a write's data goes with it.
pub(crate) fn begin(f: &FileObject, job: &mut pending::Job) {
    let kind = match &mut job.operation {
        Operation::Read { length, .. } => Kind::Read { length: *length, data: Vec::new(), last: None },
        Operation::Write { data, .. } => Kind::Write { data: std::mem::take(data), done: 0 },
        Operation::Control { code: ioctl::WAIT_ON_MASK, .. } => Kind::Event,
        Operation::Flush => Kind::Flush,
        _ => unreachable!("no waiting request of a serial port"),
    };
    end_of(f).lock().ops.push(Op { id: job.id, kind, started: None, ended: None });
}

/// Move request `id` as far as it goes; `arm`: with the executor to say when
/// to go on. Only an executor's thread, or a caller that waits, calls this.
pub fn step(f: &Arc<FileObject>, id: RequestId, arm: bool) -> Step {
    end_of(f).lock().step(f, id, arm)
}

/// End request `id` cancelled, with what it moved; `None` if it is over.
pub fn cancel(f: &FileObject, id: RequestId) -> Option<(IoResult, Vec<u8>)> {
    let mut s = end_of(f).lock();
    let i = s.ops.iter().position(|o| o.id == id)?;
    match s.done(i, NtStatus::CANCELLED) {
        Step::Done(result, staging) => Some((result, staging)),
        Step::Wait(_) => None,
    }
}

/// The port's requests, in order, if something changed since the last call
/// that may let them go on.
pub fn take_changed(f: &FileObject) -> bool {
    let mut s = end_of(f).lock();
    std::mem::take(&mut s.changed) && !s.ops.is_empty()
}

/// The port's requests, in order.
pub fn requests(f: &FileObject) -> Vec<RequestId> {
    end_of(f).lock().ops.iter().map(|o| o.id).collect()
}

/// Something changed outside the executor's thread: have it look.
fn tell(f: &Arc<FileObject>) {
    if take_changed(f)
        && let Some(e) = &end_of(f).executor
    {
        e.recheck(f);
    }
}

/// A synchronous request on its calling thread (D361): tried, then the
/// executor's.
pub(crate) fn wait(
    job: pending::Job,
    f: Arc<FileObject>,
    executor: Arc<dyn Executor>,
    hand_off: &mut dyn FnMut(HandOff) -> IoWait,
) -> pending::Completion {
    let _io = f.io.lock().unwrap_or_else(PoisonError::into_inner);
    let id = job.id;
    if let Step::Done(result, staging) = step(&f, id, false) {
        tell(&f);
        return pending::Completion { id, result, staging };
    }
    let c = hand_off(HandOff { job, file: f.clone(), executor, asynchronous: false }).run();
    // Cancelled before the executor had it: what the try moved counts.
    match cancel(&f, id) {
        Some((result, staging)) if c.result == Err(NtStatus::CANCELLED) => pending::Completion { id, result, staging },
        _ => c,
    }
}

/// Run a request on the calling thread: a code that does not wait, or without
/// an executor any other.
pub(crate) fn execute(f: &Arc<FileObject>, mut job: pending::Job) -> pending::Completion {
    let id = job.id;
    if let Operation::Control { code, input, length, .. } = &job.operation
        && *code != ioctl::WAIT_ON_MASK
    {
        let r = control(f, *code, input, *length);
        tell(f);
        let (result, staging) = match r {
            Ok(out) => (Ok((NtStatus::SUCCESS, out.len() as u64)), out),
            Err(s) => (Err(s), Vec::new()),
        };
        return pending::Completion { id, result, staging };
    }
    let poll = match job.operation {
        Operation::Read { .. } => sys::serial::POLLIN,
        Operation::Write { .. } => sys::serial::POLLOUT,
        _ => 0,
    };
    begin(f, &mut job);
    loop {
        match step(f, id, false) {
            Step::Done(result, staging) => return pending::Completion { id, result, staging },
            Step::Wait(until) => sys::serial::wait(f.file.as_fd(), poll, Some(until.map_or(LOOK, |u| u.min(LOOK)))),
        }
    }
}

/// `NtFlushBuffersFile` without an executor.
pub(crate) fn flush(f: &FileObject) -> Result<(), NtStatus> {
    loop {
        match sys::serial::unsent(f.file.as_fd()) {
            Ok(0) => return Ok(()),
            Ok(_) => sys::serial::wait(f.file.as_fd(), 0, Some(LOOK)),
            Err(e) => return Err(status(&e)),
        }
    }
}

fn input<T: Plain>(bytes: &[u8]) -> Result<T, NtStatus> {
    T::read_from(bytes).ok_or(NtStatus::BUFFER_TOO_SMALL)
}

fn output<T: Plain>(v: &T, length: usize) -> Result<Vec<u8>, NtStatus> {
    if length < T::SIZE {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let mut out = vec![0; T::SIZE];
    v.write_to(&mut out);
    Ok(out)
}

/// The modem lines, or the refusal of a device without any.
fn lines(device: &File) -> Result<u32, NtStatus> {
    let l = sys::serial::lines(device.as_fd()).map_err(|e| status(&e))?;
    let bits = [
        (l.dtr, line::DTR),
        (l.rts, line::RTS),
        (l.cts, line::CTS),
        (l.dsr, line::DSR),
        (l.ring, line::RING),
        (l.carrier, line::DCD),
    ];
    Ok(bits.into_iter().filter(|b| b.0).fold(0, |all, b| all | b.1))
}

fn set_line(device: &File, l: SerialLineControl) -> Result<(), NtStatus> {
    let parity = match l.parity {
        0 => Parity::None,
        1 => Parity::Odd,
        2 => Parity::Even,
        3 => Parity::Mark,
        4 => Parity::Space,
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    // Learn's `DCB`: not two stop bits with 5 data bits, and one and a half
    // with nothing else.
    let two_stops = match (l.stop_bits, l.word_length) {
        (0, 5..=8) => false,
        (1, 5) | (2, 6..=8) => true,
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let mut s = sys::serial::settings(device.as_fd()).map_err(|e| status(&e))?;
    s.set_line(Line { data: l.word_length, parity, two_stops });
    sys::serial::apply(device.as_fd(), &s).map_err(|e| status(&e))
}

fn get_line(device: &File) -> Result<SerialLineControl, NtStatus> {
    let l = sys::serial::settings(device.as_fd()).map_err(|e| status(&e))?.line();
    Ok(SerialLineControl {
        stop_bits: match (l.two_stops, l.data) {
            (false, _) => 0,
            (true, 5) => 1,
            (true, _) => 2,
        },
        parity: match l.parity {
            Parity::None => 0,
            Parity::Odd => 1,
            Parity::Even => 2,
            Parity::Mark => 3,
            Parity::Space => 4,
        },
        word_length: l.data,
    })
}

impl State {
    /// The characters and the flow control, which the host has together.
    fn set_flow(&mut self, device: &File, chars: SerialChars, h: SerialHandflow) -> Result<(), NtStatus> {
        let (dtr, rts) = (h.control & handflow::DTR_MASK, h.replace & handflow::RTS_MASK);
        let limits = [h.xon_limit, h.xoff_limit].iter().any(|&l| usize::try_from(l).map_or(true, |l| l > self.queue));
        if h.control & handflow::CONTROL_INVALID != 0
            || h.replace & handflow::REPLACE_INVALID != 0
            || dtr == handflow::DTR_MASK
            || limits
            || chars.xon == chars.xoff
        {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        // What the host has not: DSR, DTR or the carrier as flow control, RTS
        // without CTS, a character for a bad one or a break, and an error that
        // stops the port.
        let cts = h.control & handflow::CTS_HANDSHAKE != 0;
        let refused = handflow::DSR_HANDSHAKE
            | handflow::DCD_HANDSHAKE
            | handflow::DSR_SENSITIVITY
            | handflow::ERROR_ABORT
            | handflow::DTR_HANDSHAKE;
        if h.control & refused != 0
            || h.replace & (handflow::ERROR_CHAR | handflow::BREAK_CHAR) != 0
            || rts == handflow::TRANSMIT_TOGGLE
            || rts == handflow::RTS_HANDSHAKE && !cts
        {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        let (sends, receives) = (h.replace & handflow::AUTO_TRANSMIT != 0, h.replace & handflow::AUTO_RECEIVE != 0);
        // A 0 means no character to the host.
        if (sends || receives) && (chars.xon == 0 || chars.xoff == 0) {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        let fd = device.as_fd();
        let mut s = sys::serial::settings(fd).map_err(|e| status(&e))?;
        s.set_flow(Flow { lines: cts, output: sends, input: receives, xon: chars.xon, xoff: chars.xoff });
        sys::serial::apply(fd, &s).map_err(|e| status(&e))?;
        if self.lines.is_some() {
            sys::serial::drive(fd, Drive::Dtr, dtr == handflow::DTR_CONTROL).map_err(|e| status(&e))?;
            // The host drives RTS while it does the handshake.
            if !cts {
                sys::serial::drive(fd, Drive::Rts, rts == handflow::RTS_CONTROL).map_err(|e| status(&e))?;
            }
        }
        (self.chars, self.handflow) = (chars, h);
        Ok(())
    }

    fn drive(&mut self, device: &File, which: Drive, on: bool) -> Result<(), NtStatus> {
        // A line the flow control drives is not the program's (Learn).
        if which == Drive::Rts && self.handflow.control & handflow::CTS_HANDSHAKE != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        sys::serial::drive(device.as_fd(), which, on).map_err(|e| status(&e))?;
        let (word, mask, bit) = match which {
            Drive::Dtr => (&mut self.handflow.control, handflow::DTR_MASK, handflow::DTR_CONTROL),
            Drive::Rts => (&mut self.handflow.replace, handflow::RTS_MASK, handflow::RTS_CONTROL),
        };
        *word = *word & !mask | if on { bit } else { 0 };
        Ok(())
    }

    fn properties(&self) -> CommProp {
        let modem = if self.lines.is_some() { prop::DTRDSR | prop::RTSCTS | prop::CD } else { 0 };
        CommProp {
            packet_length: CommProp::SIZE as u16,
            packet_version: 2,
            service_mask: prop::SERIALCOMM,
            max_rx_queue: MAX_QUEUE as u32,
            max_baud: prop::BAUD_USER,
            subtype: prop::RS232,
            capabilities: prop::PARITY_CHECK
                | prop::XONXOFF
                | prop::SETXCHAR
                | prop::TOTALTIMEOUTS
                | prop::INTTIMEOUTS
                | modem,
            settable_params: prop::SETTABLE,
            settable_baud: prop::BAUD_ALL,
            settable_data: prop::DATA_ALL,
            settable_stop_parity: prop::STOP_PARITY_ALL,
            rx_queue: self.queue as u32,
            ..CommProp::default()
        }
    }

    fn status(&mut self, device: &File) -> SerialStatus {
        self.pump(device);
        self.look(device);
        let queued: usize = self
            .ops
            .iter()
            .map(|o| match &o.kind {
                Kind::Write { data, done } => data.len() - done,
                _ => 0,
            })
            .sum();
        SerialStatus {
            errors: std::mem::take(&mut self.errors),
            hold_reasons: if self.held { hold::TX_XON } else { 0 } | if self.breaking { hold::TX_BREAK } else { 0 },
            in_queue: self.input.len() as u32,
            out_queue: queued as u32 + sys::serial::unsent(device.as_fd()).unwrap_or(0),
            ..SerialStatus::default()
        }
    }
}

/// The codes that do not wait.
fn control(f: &FileObject, code: u32, data: &[u8], length: usize) -> Result<Vec<u8>, NtStatus> {
    let device = &f.file;
    let fd = device.as_fd();
    let mut s = end_of(f).lock();
    let device_status = |r: io::Result<()>| r.map_err(|e| status(&e));
    match code {
        ioctl::GET_BAUD_RATE => {
            return output(&sys::serial::settings(fd).map_err(|e| status(&e))?.baud(), length);
        }
        ioctl::GET_LINE_CONTROL => return output(&get_line(device)?, length),
        ioctl::GET_TIMEOUTS => return output(&s.timeouts, length),
        ioctl::GET_CHARS => return output(&s.chars, length),
        ioctl::GET_HANDFLOW => return output(&s.handflow, length),
        ioctl::GET_WAIT_MASK => return output(&s.mask, length),
        ioctl::GET_PROPERTIES => return output(&s.properties(), length),
        ioctl::GET_MODEMSTATUS => return output(&(lines(device)? & !(line::DTR | line::RTS)), length),
        ioctl::GET_DTRRTS => return output(&(lines(device)? & (line::DTR | line::RTS)), length),
        ioctl::GET_COMMSTATUS => {
            // The errors are cleared by an answer that is given.
            if length < SerialStatus::SIZE {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            return output(&s.status(device), length);
        }
        ioctl::SET_BAUD_RATE => {
            let baud: u32 = input(data)?;
            // 0 hangs up on the host.
            if baud == 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let mut new = sys::serial::settings(fd).map_err(|e| status(&e))?;
            device_status(new.set_baud(baud))?;
            device_status(sys::serial::apply(fd, &new))?;
        }
        ioctl::SET_LINE_CONTROL => set_line(device, input(data)?)?,
        ioctl::SET_TIMEOUTS => {
            let t: SerialTimeouts = input(data)?;
            if [t.read_interval, t.read_multiplier, t.read_constant] == [u32::MAX; 3] {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            s.timeouts = t;
        }
        ioctl::SET_CHARS => {
            let (chars, h) = (input(data)?, s.handflow);
            s.set_flow(device, chars, h)?;
        }
        ioctl::SET_HANDFLOW => {
            let (chars, h) = (s.chars, input(data)?);
            s.set_flow(device, chars, h)?;
        }
        ioctl::SET_QUEUE_SIZE => {
            // What is not possible is refused; a smaller queue than there is
            // keeps the one there is (`ntddser.h`: "the driver reserves the
            // right to allocate a larger buffer").
            let q: SerialQueueSize = input(data)?;
            let size = usize::try_from(q.input).unwrap_or(usize::MAX);
            if size > MAX_QUEUE {
                return Err(NtStatus::INSUFFICIENT_RESOURCES);
            }
            s.queue = s.queue.max(size);
            s.changed = true;
        }
        ioctl::SET_WAIT_MASK => {
            let mask: u32 = input(data)?;
            if mask & !event::VALID != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            // What came until now is not news for the new mask.
            s.pump(device);
            s.look(device);
            s.mask = mask;
            s.history &= mask;
            for o in s.ops.iter_mut().filter(|o| matches!(o.kind, Kind::Event)) {
                o.ended.get_or_insert(NtStatus::SUCCESS);
            }
            s.changed = true;
        }
        ioctl::PURGE => {
            let what: u32 = input(data)?;
            let all = purge::TXABORT | purge::RXABORT | purge::TXCLEAR | purge::RXCLEAR;
            if what == 0 || what & !all != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if what & purge::TXABORT != 0 {
                s.abort(false);
            }
            if what & purge::RXABORT != 0 {
                s.abort(true);
            }
            let received = what & purge::RXCLEAR != 0;
            device_status(sys::serial::flush(fd, received, what & purge::TXCLEAR != 0))?;
            if received {
                s.input.clear();
                s.changed = true;
            }
        }
        ioctl::SET_DTR => s.drive(device, Drive::Dtr, true)?,
        ioctl::CLR_DTR => s.drive(device, Drive::Dtr, false)?,
        ioctl::SET_RTS => s.drive(device, Drive::Rts, true)?,
        ioctl::CLR_RTS => s.drive(device, Drive::Rts, false)?,
        ioctl::SET_BREAK_ON | ioctl::SET_BREAK_OFF => {
            let on = code == ioctl::SET_BREAK_ON;
            device_status(sys::serial::set_break(fd, on))?;
            s.breaking = on;
            s.changed = true;
        }
        ioctl::SET_XOFF | ioctl::SET_XON => {
            s.held = code == ioctl::SET_XOFF;
            device_status(sys::serial::hold_output(fd, s.held))?;
        }
        ioctl::IMMEDIATE_CHAR => {
            let c: u8 = input(data)?;
            // Before what waits to be sent; one the device has no room for is
            // the one Learn says cannot be sent now.
            match (&*device).write(&[c]) {
                Ok(1) => s.unsent = true,
                Err(e) if status(&e) == NtStatus::DEVICE_NOT_CONNECTED => return Err(NtStatus::DEVICE_NOT_CONNECTED),
                _ => return Err(NtStatus::INVALID_PARAMETER),
            }
        }
        _ => return Err(NtStatus::INVALID_DEVICE_REQUEST),
    }
    Ok(Vec::new())
}

/// The parts of a call that a request takes over.
pub(crate) struct Call {
    pub notify: nt_abi::IoNotify,
    pub event: Option<crate::sync::SyncObject>,
    pub io_status: u64,
    pub buffer: u64,
    pub access: Access,
}

/// A request that may wait, under the NT-layer lock: the executor's at once on
/// an asynchronous file object, tried on the calling thread on another one.
pub(crate) fn prepare(
    b: &mut NtLayer,
    ctx: &CallCtx,
    f: &Arc<FileObject>,
    call: Call,
    operation: Operation,
) -> Result<Prepared, NtStatus> {
    let object = Object::File(f.clone());
    let mode = crate::files::mode_of(&object);
    let (apc, port) = crate::files::apc_and_port(&object, call.notify, mode)?;
    let asynchronous = mode == pending::Mode::Asynchronous;
    let executor = if asynchronous {
        // As every asynchronous request: no executor, no request (D257).
        let e = b.executor.clone().ok_or(NtStatus::NOT_SUPPORTED)?;
        e.ready()?;
        Some(e)
    } else {
        crate::files::wait_executor(b)
    };
    let p = pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access: call.access,
        mode,
        operation,
        io_status: call.io_status,
        buffer: call.buffer,
        event: call.event,
        apc,
        port,
        cancellable: executor.is_some(),
    };
    let executor = match executor {
        Some(e) if asynchronous => e,
        Some(e) => {
            let waited = pending::Waited { close_cancels: true, file_event: true };
            return Ok(Prepared::Block(crate::files::waited_op(b, p, waited, f.clone(), e)?));
        }
        None => {
            let id = b.pending.prepare(p)?;
            let job = b.submit_request(id);
            return Ok(Prepared::Block(crate::files::job_op(b, object, call.access, job)));
        }
    };
    let id = b.pending.prepare(p)?;
    let mut job = b.submit_request(id);
    begin(f, &mut job);
    match pending::submit_job(&executor, pending::AsyncJob { job, file: f.clone() }) {
        Ok(()) => {
            b.pending.pend(id).expect("a submitted request of an asynchronous file object");
            Ok(Prepared::Pending)
        }
        Err((_, status)) => {
            // It never began (D255).
            let staging = cancel(f, id).map_or_else(Vec::new, |c| c.1);
            let c = pending::Completion { id, result: Err(status), staging };
            let _ = b.complete_request(c, &mut pending::Recorder::default());
            Err(status)
        }
    }
}

/// Is `req` an `NtDeviceIoControlFile` of a port?
pub(crate) fn serves(b: &NtLayer, req: &NtRequest) -> bool {
    let NtRequest::DeviceIoControlFile { file, .. } = req else { return false };
    !file.is_pseudo() && b.handles.get(*file).is_ok_and(|e| matches!(&e.object, Object::File(f) if f.serial.is_some()))
}

/// `NtDeviceIoControlFile` of a port.
pub(crate) fn prepare_control(b: &mut NtLayer, ctx: &CallCtx, req: NtRequest) -> Result<Prepared, NtStatus> {
    let NtRequest::DeviceIoControlFile { file, notify, io_status, code, input, output, output_length, .. } = req else {
        unreachable!("only NtDeviceIoControlFile")
    };
    let e = b.handles.get(file)?;
    let access = e.access;
    let Object::File(f) = &e.object else { unreachable!("a serial port") };
    let f = f.clone();
    if output.addr() == 0 && output_length != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let event = crate::files::event_of(b, notify)?;
    let call = Call { notify, event, io_status: io_status.addr(), buffer: output.addr(), access };
    if code == ioctl::WAIT_ON_MASK {
        if output_length < 4 {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        // One wait at a time, and one for something (Learn).
        let s = end_of(&f).lock();
        if s.mask == 0 || s.ops.iter().any(|o| matches!(o.kind, Kind::Event) && o.ended.is_none()) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        drop(s);
        let operation = Operation::Control { code, input: Vec::new(), length: 4, source: None };
        return prepare(b, ctx, &f, call, operation);
    }
    // No answer is longer than a page: a longer buffer needs no staging.
    let length = (output_length as usize).min(4096);
    let object = Object::File(f);
    let mode = crate::files::mode_of(&object);
    let (apc, port) = crate::files::apc_and_port(&object, notify, mode)?;
    let id = b.pending.prepare(pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode,
        operation: Operation::Control { code, input, length, source: None },
        io_status: call.io_status,
        buffer: call.buffer,
        event: call.event,
        apc,
        port,
        cancellable: false,
    })?;
    let job = b.submit_request(id);
    Ok(Prepared::Block(crate::files::job_op(b, object, access, job)))
}
