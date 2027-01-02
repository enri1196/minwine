//! The clipboard (M9 Task 26, D368, D382) behind the private window
//! bridge. The state and its rules are nt-layer's (`Desktop::clipboard`);
//! the guest HGLOBALs stay the program's, user32 frees and converts them.
//! Other Wayland clients see the clipboard through the window backend: a change
//! is offered with the snapshot user32 made, the backend asks [`provider`] for
//! the bytes (SDL on the main thread, minwine's own windows on one of its own),
//! and another client's selection is read on request.

use crate::{Runtime, dispatch::lock, vm::Host};
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_layer::clipboard::{Data, Get};
use nt_layer::messages::Message;
use nt_layer::windows::Desktop;
use nt_types::window::{ClipboardPeek, ClipboardStep, clipboard as sel, private};
use platform::video::Command as Video;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const WM_CLIPBOARDUPDATE: u32 = 0x31D;
const WM_DESTROYCLIPBOARD: u32 = 0x307;
const WM_DRAWCLIPBOARD: u32 = 0x308;

/// The longest a peer's read of a delayed format waits for its owner's
/// render on the main thread (D368).
const RENDER_WAIT: Duration = Duration::from_millis(1000);

/// The one render wait the main thread may be in (D368): the owner thread
/// it waits for, and how it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Idle,
    Waiting(u32),
    Stored,
    Failed,
}

static RENDER: (Mutex<Wait>, Condvar) = (Mutex::new(Wait::Idle), Condvar::new());

fn finish_wait(tid: Option<u32>, end: Wait) {
    let mut w = RENDER.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Wait::Waiting(t) = *w
        && tid.is_none_or(|x| x == t)
    {
        *w = end;
        RENDER.1.notify_all();
    }
}

/// Thread `tid` submits platform work or ends: a render wait on it is
/// abandoned at once, so the main thread never waits for a thread that
/// waits for the main thread (D368).
pub(crate) fn abandon_render_wait(tid: u32) {
    finish_wait(Some(tid), Wait::Failed);
}

/// Bytes a thread read from another client's selection, until it copies
/// them.
static FETCHED: Mutex<Vec<(u32, Vec<u8>)>> = Mutex::new(Vec::new());

/// The provider SDL asks when a peer reads this process's selection, on
/// the main thread: rendered formats come from the snapshot; a delayed
/// format is rendered by its owner's thread, waited for once and at most
/// [`RENDER_WAIT`], never by calling guest code here (D368).
pub(crate) fn provider(
    windows: Arc<Mutex<Desktop>>,
    now: impl Fn() -> u64 + Send + Sync + 'static,
) -> platform::video::ClipboardProvider {
    Arc::new(move |mime: &str| {
        let (format, owner, tid) = {
            let ui = lock(&windows);
            let (f, bytes) = ui.clipboard.serve(mime)?;
            if bytes.is_some() {
                return bytes;
            }
            let owner = ui.clipboard.owner;
            (f, owner, ui.windows.get(owner).ok()?.owner.tid)
        };
        {
            let mut w = RENDER.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if *w != Wait::Idle {
                return None;
            }
            *w = Wait::Waiting(tid);
        }
        crate::geometry::queue_private(&mut lock(&windows), owner, private::CLIP_RENDER, u64::from(format), 0, now());
        let end = {
            let w = RENDER.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let (mut w, _) = RENDER
                .1
                .wait_timeout_while(w, RENDER_WAIT, |w| matches!(w, Wait::Waiting(_)))
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            std::mem::replace(&mut *w, Wait::Idle)
        };
        if end != Wait::Stored {
            eprintln!("minwine: clipboard render of format {format:#x} for another client gave no data ({end:?})");
            return None;
        }
        lock(&windows).clipboard.serve(mime).and_then(|(_, b)| b)
    })
}

/// The listeners are posted WM_CLIPBOARDUPDATE.
fn post_update(ui: &mut Desktop, now: u64) {
    let listeners = ui.clipboard.listeners.clone();
    for h in listeners {
        if let Ok(w) = ui.windows.get(h) {
            let t = w.owner.tid;
            let m = Message { hwnd: h, message: WM_CLIPBOARDUPDATE, time: now as u32, ..Message::default() };
            let _ = ui.queues.post(t, m, now);
        }
    }
}

/// Another client took the selection (SDL's clipboard update, D368): the
/// previous owner gets WM_DESTROYCLIPBOARD, the listeners and the viewer
/// head are told, and the handles it released wait for user32 to free them.
///
/// An update with no types is what a client sees when it loses the
/// keyboard focus (Wayland shows the selection to the focused client only):
/// the clipboard keeps the last offer it saw (D368), and the restriction is
/// reported once (D376). The report, if any, for the caller to log.
impl<H: Host> Runtime<H> {
    /// An offer that waited for the keyboard focus, made now that the
    /// process has it (D403).
    pub(crate) fn deferred_offer(&self) {
        if !self.clipboard_deferred.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        let offer = {
            let mut ui = lock(&self.windows);
            if !ui.input.keyboard || ui.clipboard.deferred.is_none() {
                return;
            }
            ui.clipboard.deferred.take()
        };
        if let Some(mimes) = offer
            && !self.video(Video::ClipboardOffer { mimes })
        {
            self.log("clipboard: the selection could not be offered to other clients");
        }
    }
}

pub(crate) fn foreign_selection(ui: &mut Desktop, mimes: &[String], now: u64) -> Option<String> {
    if mimes.is_empty() {
        return ui.input.note_restriction("clipboard-unfocused").then(|| {
            "restriction clipboard-unfocused absent (protocol): the selection is shown to the focused client \
             only; the clipboard keeps the last offer seen"
                .to_string()
        });
    }
    // A newer selection of another client: an offer still waiting for the
    // focus would override it, so it goes (D403).
    ui.clipboard.deferred = None;
    let (prev, free) = ui.clipboard.take_foreign(mimes);
    ui.clipboard.orphans.extend(free);
    if prev != 0 {
        crate::geometry::queue_private(ui, prev, WM_DESTROYCLIPBOARD, 0, 0, now);
    }
    post_update(ui, now);
    let viewer = ui.clipboard.viewer;
    if viewer != 0 {
        crate::geometry::queue_private(ui, viewer, WM_DRAWCLIPBOARD, 0, 0, now);
    }
    None
}

impl<H: Host> Runtime<H> {
    fn write_u64s(&self, at: u64, v: &[u64]) -> std::result::Result<(), u32> {
        let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.mem.write(at, &b).map_err(|_| BAD_POINTER)
    }

    pub(crate) fn clipboard_op(&self, a: [u64; 12]) -> R {
        let tid = self.tid();
        let now = self.now_ms();
        match a[0] {
            sel::OPEN => {
                let hwnd = a[1];
                let mut ui = lock(&self.windows);
                if hwnd != 0 {
                    ui.windows.get(hwnd)?;
                }
                ui.clipboard.open(tid, hwnd)?;
                Ok(1)
            }
            sel::CLOSE => {
                let mut ui = lock(&self.windows);
                if !ui.clipboard.close(tid)? {
                    return Ok(0);
                }
                // A change: the listeners are posted WM_CLIPBOARDUPDATE
                // (r3 cb-listener-change-trace W.cbupdate); the viewer head
                // gets WM_DRAWCLIPBOARD from user32; other clients are
                // offered the snapshot user32 made (D368).
                post_update(&mut ui, now);
                let viewer = ui.clipboard.viewer;
                let offer = ui.clipboard.offer();
                // Without the keyboard focus the compositor ignores the
                // offer (no serial of the focused client), and SDL would
                // keep it as its selection and stop reading others': it
                // waits for the focus (D403).
                let focused = ui.input.keyboard;
                if !offer.is_empty() && !focused {
                    self.clipboard_deferred.store(true, std::sync::atomic::Ordering::Release);
                    ui.clipboard.deferred = Some(offer);
                    drop(ui);
                    self.restriction(
                        "clipboard-unfocused-set",
                        "protocol",
                        "the selection is offered when the process next has the keyboard focus",
                    );
                    return Ok(viewer);
                }
                ui.clipboard.deferred = None;
                drop(ui);
                if !offer.is_empty() {
                    abandon_render_wait(tid);
                    if !self.video(Video::ClipboardOffer { mimes: offer }) {
                        self.log("clipboard: the selection could not be offered to other clients");
                    }
                }
                Ok(viewer)
            }
            sel::EMPTY => {
                let (buf, cap) = (a[1], a[2] as usize);
                let free = lock(&self.windows).clipboard.empty(tid)?.1;
                let n = free.len().min(cap);
                if n > 0 {
                    self.write_u64s(buf, &free[..n])?;
                }
                Ok(n as u64)
            }
            sel::SET => {
                let (format, handle, old_at) = (a[1] as u32, a[2], a[3]);
                let mut ui = lock(&self.windows);
                let owner = ui.clipboard.owner;
                let owner_tid = ui.windows.get(owner).ok().map(|w| w.owner.tid);
                let (h, old) = ui.clipboard.set(tid, owner_tid, format, handle)?;
                drop(ui);
                if old_at != 0 {
                    self.write_u64s(old_at, &[old])?;
                }
                Ok(h)
            }
            sel::GET => {
                let (format, rendered, record) = (a[1] as u32, a[2] != 0, a[3]);
                let step = lock(&self.windows).clipboard.get(tid, format, rendered)?;
                let (kind, first, second) = match step {
                    Get::Handle(h) => (1, h, 0),
                    Get::Render { owner, format } => (2, owner, u64::from(format)),
                    Get::Convert { from, source } => (3, u64::from(from), source),
                    Get::Fetch { format } => (4, u64::from(format), 0),
                };
                let step = ClipboardStep { kind, first, second };
                self.mem.write_pod(GuestPtr::new(record), &step).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::RENDER_BEGIN => {
                lock(&self.windows).clipboard.render_begin(a[1] as u32);
                Ok(1)
            }
            sel::RENDER_DONE => {
                lock(&self.windows).clipboard.render_done();
                Ok(1)
            }
            sel::STORE_SYNTH => {
                lock(&self.windows).clipboard.store_synth(a[1] as u32, a[2]);
                Ok(1)
            }
            sel::AVAILABLE => Ok(u64::from(lock(&self.windows).clipboard.available(a[1] as u32))),
            sel::COUNT => Ok(lock(&self.windows).clipboard.count(tid)? as u64),
            sel::ENUM => Ok(u64::from(lock(&self.windows).clipboard.next_format(tid, a[1] as u32)?)),
            sel::FORMATS => {
                let all = lock(&self.windows).clipboard.all_formats();
                let n = all.len().min(a[2] as usize);
                let b: Vec<u8> = all[..n].iter().flat_map(|f| f.to_le_bytes()).collect();
                if !b.is_empty() {
                    self.mem.write(a[1], &b).map_err(|_| BAD_POINTER)?;
                }
                Ok(all.len() as u64)
            }
            sel::OWNER => Ok(lock(&self.windows).clipboard.owner),
            sel::OPEN_WINDOW => Ok(lock(&self.windows).clipboard.open_window()),
            sel::SEQUENCE => Ok(u64::from(lock(&self.windows).clipboard.seq)),
            sel::REGISTER => {
                if a[1] == 0 {
                    return Err(INVALID_PARAMETER);
                }
                let name = nt_layer::windows::wide_units(&*self.mem, a[1])?;
                Ok(u64::from(lock(&self.windows).clipboard.register(&name)?))
            }
            sel::FORMAT_NAME => {
                let (format, buf, count) = (a[1] as u32, a[2], a[3] as usize);
                let name = lock(&self.windows).clipboard.format_name(format)?.to_vec();
                if count == 0 {
                    return Err(nt_layer::clipboard::INSUFFICIENT_BUFFER);
                }
                let n = name.len().min(count - 1);
                let mut b: Vec<u8> = name[..n].iter().flat_map(|u| u.to_le_bytes()).collect();
                b.extend_from_slice(&[0, 0]);
                self.mem.write(buf, &b).map_err(|_| BAD_POINTER)?;
                Ok(n as u64)
            }
            sel::LISTENER => {
                let mut ui = lock(&self.windows);
                ui.windows.get(a[1])?;
                if a[2] != 0 {
                    ui.clipboard.add_listener(a[1])?
                } else {
                    ui.clipboard.remove_listener(a[1])?
                }
                Ok(1)
            }
            sel::SET_VIEWER => {
                let mut ui = lock(&self.windows);
                if a[1] != 0 {
                    ui.windows.get(a[1])?;
                }
                Ok(ui.clipboard.set_viewer(a[1]))
            }
            sel::CHANGE_CHAIN => Ok(lock(&self.windows).clipboard.change_chain(a[1], a[2]).unwrap_or(0)),
            sel::OWNER_DESTROYING => Ok(u64::from(lock(&self.windows).clipboard.owner_destroying(a[1]))),
            sel::OWNER_GONE => {
                lock(&self.windows).clipboard.owner_gone(a[1]);
                Ok(1)
            }
            sel::VIEWER => Ok(lock(&self.windows).clipboard.viewer),
            sel::CHANGED => Ok(u64::from(lock(&self.windows).clipboard.changed(tid))),
            sel::PEEK => {
                let d = lock(&self.windows).clipboard.peek(a[1] as u32);
                let (kind, handle) = match d {
                    Some(Data::Handle(h)) => (1, h),
                    Some(Data::Delayed) => (2, 0),
                    Some(Data::Synth(Some(h))) => (3, h),
                    _ => (0, 0),
                };
                self.mem.write_pod(GuestPtr::new(a[2]), &ClipboardPeek { kind, handle }).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SNAPSHOT_RESET => {
                lock(&self.windows).clipboard.snapshot.clear();
                Ok(1)
            }
            sel::SNAPSHOT_ADD => {
                let (format, at, len, delayed) = (a[1] as u32, a[2], a[3] as usize, a[4] != 0);
                let bytes = if delayed {
                    None
                } else {
                    Some(self.mem.read_vec(at, len.min(64 << 20)).map_err(|_| BAD_POINTER)?)
                };
                let mut ui = lock(&self.windows);
                let snap = &mut ui.clipboard.snapshot;
                match snap.iter_mut().find(|(f, _)| *f == format) {
                    Some(e) => e.1 = bytes,
                    None => snap.push((format, bytes)),
                }
                Ok(1)
            }
            sel::NATIVE_RENDERED => {
                finish_wait(Some(tid), if a[2] != 0 { Wait::Stored } else { Wait::Failed });
                Ok(1)
            }
            sel::FETCH => self.fetch(tid, a[1] as u32),
            sel::FETCH_COPY => {
                let data = {
                    let mut f = FETCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let i = f.iter().position(|(t, _)| *t == tid).ok_or(INVALID_PARAMETER)?;
                    f.remove(i).1
                };
                self.mem.write(a[1], &data).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::STORE_FETCHED => {
                lock(&self.windows).clipboard.store_fetched(a[1] as u32, a[2]);
                Ok(1)
            }
            sel::ORPHANS => {
                let (buf, cap) = (a[1], a[2] as usize);
                let v: Vec<u64> = {
                    let mut ui = lock(&self.windows);
                    let n = ui.clipboard.orphans.len().min(cap);
                    ui.clipboard.orphans.drain(..n).collect()
                };
                if !v.is_empty() {
                    self.write_u64s(buf, &v)?;
                }
                Ok(v.len() as u64)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// Read a format of another client's selection (D368): the platform
    /// owner asks the peer, whose pipe is read; this thread waits. Text
    /// arrives as UTF-8 and is kept as UTF-16 with a NUL. The size: 0, and so
    /// no data, when the peer does not answer.
    fn fetch(&self, tid: u32, format: u32) -> R {
        let mime = lock(&self.windows).clipboard.mime_of_foreign(format).ok_or(nt_layer::clipboard::NOT_FOUND)?;
        abandon_render_wait(tid);
        let c = self.platform.get().ok_or(nt_layer::clipboard::NOT_FOUND)?;
        let cmd = platform::service::Command::Window(Video::ClipboardGet { mime: mime.clone() });
        let pending = c.submit(c.generation(), cmd).map_err(|_| 8u32)?;
        let bytes = match crate::dispatch::blocked(|| pending.wait(Duration::from_secs(10))) {
            Ok(done) => Some(done.payload),
            Err(e) => {
                self.log(&format!("clipboard: reading {mime} from another client: {e:?}"));
                None
            }
        };
        let data = match bytes {
            Some(b) if format == nt_layer::clipboard::CF_UNICODETEXT => {
                String::from_utf8_lossy(&b).encode_utf16().chain([0]).flat_map(|u| u.to_le_bytes()).collect()
            }
            b => b.unwrap_or_default(),
        };
        let n = data.len();
        let mut f = FETCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f.retain(|(t, _)| *t != tid);
        f.push((tid, data));
        Ok(n as u64)
    }
}
