//! `CreatePseudoConsole`, `ResizePseudoConsole` and `ClosePseudoConsole`
//! over an owned host PTY (M9 Task 40 slice 6, D655 item 4; D650 item 2).
//!
//! - **Creation.** A new PTY pair, both sides raw (no line discipline
//!   between the caller's bytes and the console), of the size asked. A
//!   console record is made with the slave as its terminal; its creator
//!   holds it without being attached ([`super::Console::is_listed`]), and
//!   its titles wait for its first client. With flags 0 minwine writes
//!   D653's start sequence (`ESC [ 2 J ESC [ m ESC [ H`), so the shadow
//!   starts blank at 0,0; with `PSEUDOCONSOLE_INHERIT_CURSOR` the cursor is
//!   left to the first call that asks the terminal (`ESC [ 6 n`).
//! - **Relays.** Two host threads of the creating process copy the
//!   caller's input pipe to the master and the master to the caller's
//!   output pipe ([`sys::tty::relay`]), on duplicates of the pipe ends'
//!   descriptors: the caller may close its handles once the pseudoconsole
//!   exists.
//! - **Children** started with `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE` attach
//!   to the record over the slave ([`super::super::NtLayer::pseudoconsole_source`]).
//! - **Resize** sets the PTY's size, then brings the record up to it:
//!   every buffer that had the terminal's size takes the new one, and with
//!   `ENABLE_WINDOW_INPUT` a `WINDOW_BUFFER_SIZE_EVENT` is queued (D652
//!   item 4). The record is shared, so no signal is needed.
//! - **Close** raises `CTRL_CLOSE_EVENT` in the processes still attached
//!   (D654), waits at most [`CLOSE_DRAIN`] for them to leave and for the
//!   output the master holds to be relayed, then stops the relays and
//!   closes the master: the output pipe's reader then sees its end.
//! - **Release** (`ReleasePseudoConsole`, D1122) leaves the pseudoconsole
//!   open until every process that attached to it has left, then closes it
//!   as above. The `HPCON` stays the caller's to close.
//! - **The `HPCON`** is an opaque value of the creating process
//!   ([`HPCON_BASE`] plus 16 per pseudoconsole); its exit closes every
//!   pseudoconsole it holds, without waiting ([`close_all_at_exit`]).

use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::abi::Coord;
use nt_types::console::{self as con, ClosePseudoRequest, CreatePseudoRequest, ResizePseudoRequest, alloc_op};
use nt_types::{Handle, NtStatus};

use super::{Console, Done, TerminalWrite, arg};
use crate::NtLayer;
use crate::handles::{Access, Object};

/// The longest `ClosePseudoConsole` waits for the attached processes to
/// leave and the output to drain (D655 item 4).
pub const CLOSE_DRAIN: Duration = Duration::from_secs(5);
/// The first `HPCON` value. 32-bit code holds one in 32 bits (D1154).
pub const HPCON_BASE: u64 = 0x0C0F_0010;
/// How often a released pseudoconsole looks whether its processes left.
const RELEASE_POLL: Duration = Duration::from_millis(20);

static NEXT: AtomicU64 = AtomicU64::new(0);

/// The pseudoconsoles open in this process, for its exit.
static OPEN: Mutex<Vec<Weak<PseudoConsole>>> = Mutex::new(Vec::new());

/// One pseudoconsole.
pub struct PseudoConsole {
    /// The console record over the slave, held, not attached.
    console: Arc<Console>,
    master: Mutex<Option<OwnedFd>>,
    /// Signalled to stop both relays.
    stop: OwnedFd,
    relays: Mutex<Vec<std::thread::JoinHandle<()>>>,
    closed: AtomicBool,
    /// `ReleasePseudoConsole` was called.
    released: AtomicBool,
}

impl std::fmt::Debug for PseudoConsole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PseudoConsole").field("console", &self.console).finish_non_exhaustive()
    }
}

impl PseudoConsole {
    /// A pseudoconsole of `size` (columns, rows) relaying `input` (read)
    /// to its master and its master to `output` (written).
    pub fn create(
        size: (u16, u16),
        input: OwnedFd,
        output: OwnedFd,
        flags: u32,
    ) -> std::io::Result<Arc<PseudoConsole>> {
        let pty = sys::tty::open_pty()?;
        let raw = sys::tty::tcgetattr(pty.slave.as_fd())?.raw_input().raw_output();
        sys::tty::tcsetattr(pty.slave.as_fd(), &raw)?;
        sys::tty::set_window_size(pty.master.as_fd(), sys::tty::WinSize { cols: size.0, rows: size.1 })?;
        let inherit_cursor = flags & con::PSEUDOCONSOLE_INHERIT_CURSOR != 0;
        let console = Arc::new(Console::new_console(
            Some(pty.slave),
            &[],
            0,
            super::defaults::OUTPUT_MODE,
            false,
            inherit_cursor,
        )?);
        let stop = sys::notify::wake_eventfd()?;
        let pc = Arc::new(PseudoConsole {
            console,
            master: Mutex::new(None),
            stop,
            relays: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
            released: AtomicBool::new(false),
        });
        let spawn = |name: &str, from: OwnedFd, to: OwnedFd, stop: OwnedFd| {
            std::thread::Builder::new().name(name.into()).spawn(move || {
                let _ = sys::tty::relay(from.as_fd(), to.as_fd(), Some(stop.as_fd()));
            })
        };
        let t_in = spawn("minwine-pty-in", input, pty.master.try_clone()?, pc.stop.try_clone()?)?;
        let t_out = spawn("minwine-pty-out", pty.master.try_clone()?, output, pc.stop.try_clone()?)?;
        pc.relays.lock().unwrap_or_else(|p| p.into_inner()).extend([t_in, t_out]);
        *pc.master.lock().unwrap_or_else(|p| p.into_inner()) = Some(pty.master);
        let mut open = OPEN.lock().unwrap_or_else(|p| p.into_inner());
        open.retain(|w| w.strong_count() > 0);
        open.push(Arc::downgrade(&pc));
        Ok(pc)
    }

    /// Its console record (held, not attached).
    pub fn console(&self) -> &Arc<Console> {
        &self.console
    }

    /// `ResizePseudoConsole` (D655 item 4).
    pub fn resize(&self, cols: u16, rows: u16) -> std::io::Result<()> {
        let master = self.master.lock().unwrap_or_else(|p| p.into_inner());
        let m = master.as_ref().ok_or_else(|| std::io::Error::other("closed"))?;
        sys::tty::set_window_size(m.as_fd(), sys::tty::WinSize { cols, rows })?;
        drop(master);
        let g = self.console.record.lock();
        self.console.refresh_size(&g);
        Ok(())
    }

    /// `ClosePseudoConsole` (D655 item 4): `CTRL_CLOSE_EVENT` to the
    /// processes attached; at most [`CLOSE_DRAIN`] for them to leave and the
    /// master's output to be relayed; then the relays stop and the master
    /// closes. Once.
    pub fn close(&self) {
        self.close_with(CLOSE_DRAIN);
    }

    /// `ReleasePseudoConsole` (D1122): from now on it closes by itself when
    /// the last process attached to it has left. A process that dies says
    /// nothing, so a host thread looks at the record every
    /// [`RELEASE_POLL`]. Before the first process attaches it stays open.
    fn release(self: &Arc<Self>) -> std::io::Result<()> {
        if self.released.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let weak = Arc::downgrade(self);
        let watch = move || loop {
            std::thread::sleep(RELEASE_POLL);
            let Some(pc) = weak.upgrade() else { return };
            if pc.closed.load(Ordering::Acquire) {
                return;
            }
            if pc.console.had_processes() && pc.console.processes().0 == 0 {
                return pc.close();
            }
        };
        std::thread::Builder::new().name("minwine-pty-end".into()).spawn(watch).map(|_| ())
    }

    fn close_with(&self, drain: Duration) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.console.raise(con::ctrl_event::CLOSE, 0);
        let deadline = Instant::now() + drain;
        loop {
            let attached = self.console.processes().0;
            let pending = {
                let m = self.master.lock().unwrap_or_else(|p| p.into_inner());
                m.as_ref().and_then(|m| sys::tty::pending_bytes(m.as_fd()).ok()).unwrap_or(0)
            };
            if (attached == 0 && pending == 0) || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = sys::notify::signal(&self.stop);
        for t in self.relays.lock().unwrap_or_else(|p| p.into_inner()).drain(..) {
            let _ = t.join();
        }
        self.master.lock().unwrap_or_else(|p| p.into_inner()).take();
        self.console.detach();
    }
}

impl Drop for PseudoConsole {
    fn drop(&mut self) {
        self.close_with(Duration::ZERO);
    }
}

/// Close every pseudoconsole this process still holds, without waiting:
/// its exit (D655 item 4). The attached processes get `CTRL_CLOSE_EVENT`.
pub fn close_all_at_exit() {
    let open: Vec<Arc<PseudoConsole>> =
        OPEN.lock().unwrap_or_else(|p| p.into_inner()).drain(..).filter_map(|w| w.upgrade()).collect();
    for pc in open {
        pc.close_with(Duration::ZERO);
    }
}

/// The descriptor of the pipe or file handle `h`, needing `need` access
/// (D655 item 4: "pipe or file objects whose descriptors the runtime can
/// read or write"); anything else is `STATUS_INVALID_PARAMETER`
/// (`E_INVALIDARG`).
fn descriptor_of(b: &NtLayer, h: Handle, need: Access) -> Result<OwnedFd, NtStatus> {
    let e = b.handles.get(h).map_err(|_| NtStatus::INVALID_PARAMETER)?;
    let Object::File(f) = &e.object else { return Err(NtStatus::INVALID_PARAMETER) };
    if !e.access.intersects(need) || f.is_dir {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    f.file.as_fd().try_clone_to_owned().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)
}

/// A `COORD` that is a size: both positive.
fn size_arg(c: Coord) -> Result<(u16, u16), NtStatus> {
    if c.x <= 0 || c.y <= 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok((c.x as u16, c.y as u16))
}

/// The pseudoconsole operations of `MinwineConsole` (D655 item 4).
pub(crate) fn request(
    b: &mut NtLayer,
    operation: u32,
    input: &[u8],
    output: GuestPtr<u8>,
    output_length: u32,
) -> Result<Done, NtStatus> {
    match operation {
        alloc_op::CREATE_PSEUDO => {
            let CreatePseudoRequest { size, flags, input, output: out } = arg(input)?;
            if output_length < 8 {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            let size = size_arg(size)?;
            if flags & !con::PSEUDOCONSOLE_INHERIT_CURSOR != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let (h_in, h_out) = (Handle(input), Handle(out));
            let fd_in = descriptor_of(b, h_in, Access::READ)?;
            let fd_out = descriptor_of(b, h_out, Access::WRITE)?;
            let pc = PseudoConsole::create(size, fd_in, fd_out, flags).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
            let hpc = HPCON_BASE + 16 * NEXT.fetch_add(1, Ordering::Relaxed);
            b.pseudoconsoles.insert(hpc, pc);
            Ok(Done::Reply(NtReply::Out {
                status: NtStatus::SUCCESS,
                outputs: vec![Output::new(output.addr(), hpc.to_le_bytes().to_vec())],
            }))
        }
        alloc_op::RESIZE_PSEUDO => {
            let ResizePseudoRequest { hpcon, size } = arg(input)?;
            let pc = b.pseudoconsoles.get(&hpcon).cloned().ok_or(NtStatus::INVALID_PARAMETER)?;
            let (cols, rows) = size_arg(size)?;
            pc.resize(cols, rows).map_err(|_| NtStatus::INVALID_PARAMETER)?;
            Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS)))
        }
        alloc_op::CLOSE_PSEUDO => {
            let ClosePseudoRequest { hpcon } = arg(input)?;
            let pc = b.pseudoconsoles.remove(&hpcon).ok_or(NtStatus::INVALID_PARAMETER)?;
            // The drain waits without the NT-layer lock.
            Ok(Done::Write(TerminalWrite::job(move || {
                pc.close();
                NtReply::Status(NtStatus::SUCCESS)
            })))
        }
        alloc_op::RELEASE_PSEUDO => {
            let ClosePseudoRequest { hpcon } = arg(input)?;
            let pc = b.pseudoconsoles.get(&hpcon).cloned().ok_or(NtStatus::INVALID_PARAMETER)?;
            pc.release().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
            Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS)))
        }
        _ => Err(NtStatus::INVALID_PARAMETER),
    }
}

impl NtLayer {
    /// The console record and terminal a child started with
    /// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE` attaches to (D655 item 4);
    /// `STATUS_INVALID_PARAMETER` for an `HPCON` this process does not hold.
    pub fn pseudoconsole_source(&self, hpc: u64) -> Result<(OwnedFd, OwnedFd), NtStatus> {
        let pc = self.pseudoconsoles.get(&hpc).ok_or(NtStatus::INVALID_PARAMETER)?;
        let dup =
            |fd: std::os::fd::BorrowedFd<'_>| fd.try_clone_to_owned().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES);
        let tty = pc.console.tty().ok_or(NtStatus::INVALID_PARAMETER)?;
        Ok((dup(pc.console.record_fd())?, dup(tty)?))
    }

    /// A pseudoconsole this process holds, by `HPCON` (tests).
    pub fn pseudoconsole(&self, hpc: u64) -> Option<Arc<PseudoConsole>> {
        self.pseudoconsoles.get(&hpc).cloned()
    }
}
