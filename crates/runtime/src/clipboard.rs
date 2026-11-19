//! The clipboard (M9 Task 26, D368) behind the private window bridge. The
//! state and its rules are nt-layer's (`Desktop::clipboard`); the guest
//! HGLOBALs stay the program's, user32 frees and converts them.

use crate::{Runtime, dispatch::lock, vm::Host};
use nt_layer::clipboard::Get;
use nt_layer::messages::Message;
use nt_types::window::clipboard as sel;

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const WM_CLIPBOARDUPDATE: u32 = 0x31D;

impl<H: Host> Runtime<H> {
    fn write_u64s(&self, at: u64, v: &[u64]) -> std::result::Result<(), u32> {
        let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.mem.write(at, &b).map_err(|_| BAD_POINTER)
    }

    pub(crate) fn clipboard_op(&self, a: [u64; 12]) -> R {
        let tid = self.tid();
        let now = self.time().interrupt_time() / 10_000;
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
                // gets WM_DRAWCLIPBOARD from user32.
                let listeners = ui.clipboard.listeners.clone();
                for h in listeners {
                    if let Ok(w) = ui.windows.get(h) {
                        let t = w.owner.tid;
                        let m =
                            Message { hwnd: h, message: WM_CLIPBOARDUPDATE, time: now as u32, ..Message::default() };
                        let _ = ui.queues.post(t, m, now);
                    }
                }
                Ok(ui.clipboard.viewer)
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
                let v = match step {
                    Get::Handle(h) => [1, h, 0],
                    Get::Render { owner, format } => [2, owner, u64::from(format)],
                    Get::Convert { from, source } => [3, u64::from(from), source],
                };
                self.write_u64s(record, &v)?;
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
            _ => Err(INVALID_PARAMETER),
        }
    }
}
