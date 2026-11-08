//! Typed adapter between validated user32 calls, nt-layer state and SDL owner.
use crate::{
    Runtime,
    dispatch::{blocked, lock, status},
    vm::Host,
};
use guest_mem::GuestMemoryExt;
use nt_layer::{
    CallCtx,
    messages::Message,
    windows::{self as model, Phase},
};
use nt_types::{NtStatus, window as op};
use platform::{
    service::Command,
    video::{Command as Video, WindowEvent},
};
use std::time::Duration;
use sys::{
    entry::{GuestReturn, Win64CallFrame},
    gate::GateResult,
};
#[derive(Debug)]
enum Error {
    Win(u32),
    Terminal(GateResult),
}
impl From<u32> for Error {
    fn from(e: u32) -> Self {
        Self::Win(e)
    }
}
type Result<T> = std::result::Result<T, Error>;

impl<H: Host> Runtime<H> {
    pub(crate) fn shutdown_windows(&self) -> std::result::Result<(), GateResult> {
        let owned = lock(&self.windows).windows.owned_windows(self.window_ctx());
        for hwnd in owned {
            if let Err(Error::Terminal(g)) = self.destroy_window(hwnd) {
                return Err(g);
            }
        }
        Ok(())
    }
    fn window_ctx(&self) -> CallCtx {
        CallCtx { pid: self.ctx.pid, tid: self.tid() }
    }
    fn callback_at(&self, entry: u64) -> std::result::Result<crate::callbacks::CallbackContext, u32> {
        let module = {
            let modules = lock(&self.modules);
            modules
                .loaded()
                .iter()
                .find(|m| entry >= m.base && entry - m.base < m.size && !m.synthetic)
                .map(|m| m.base)
                .ok_or(87u32)?
        };
        self.register_callback(module, entry).map_err(|_| 87)
    }
    fn wndproc(&self, hwnd: u64, msg: u32, wp: u64, lp: u64) -> Result<u64> {
        let proc = {
            let ui = lock(&self.windows);
            ui.windows.get(hwnd)?.proc
        };
        let c = self.callback_at(proc)?;
        let frame = Win64CallFrame::new(&[hwnd, u64::from(msg), wp, lp]).map_err(|_| 87u32)?;
        match c.invoke(&frame) {
            Ok(GuestReturn::Returned(v)) => Ok(v),
            Ok(GuestReturn::Exited(c)) => Err(Error::Terminal(GateResult::Exit(c))),
            Ok(GuestReturn::ThreadExited(c)) => Err(Error::Terminal(GateResult::ExitThread(c))),
            Err(e) => {
                self.log(&format!("window callback: {e}"));
                Err(Error::Win(998))
            }
        }
    }
    fn native_window(&self, command: Video) -> Result<()> {
        let creating = matches!(command, Video::Create { .. });
        let c = self.platform.get().ok_or(50u32)?;
        let pending = c.submit(c.generation(), Command::Window(command)).map_err(|_| 8u32)?;
        let result = blocked(|| pending.wait(Duration::from_secs(30)));
        match result {
            Ok(completion) => {
                if creating {
                    if completion.payload != b"wayland" {
                        return Err(Error::Win(50));
                    }
                    self.log("SDL video driver: wayland");
                }
                Ok(())
            }
            Err(e) => {
                self.log(&format!("SDL window: {e:?}"));
                Err(Error::Win(50))
            }
        }
    }
    fn native_events(&self) {
        let Some(c) = self.platform.get() else { return };
        let events = c.drain_window_events();
        let mut ui = lock(&self.windows);
        for e in events {
            let (hwnd, message, lp) = match e {
                WindowEvent::Close(h) => (h, 0x10, 0),
                WindowEvent::Size(h, w, hgt) => (h, 5, ((w as u32 & 0xffff) | ((hgt as u32 & 0xffff) << 16)) as u64),
                WindowEvent::Error(h, e) => {
                    drop(ui);
                    self.log(&format!("SDL present {h:#x}: {e}"));
                    ui = lock(&self.windows);
                    continue;
                }
            };
            if let Ok(w) = ui.windows.get(hwnd) {
                let owner = w.owner;
                let _ = ui.queues.post(owner, Message { hwnd, message, lparam: lp, ..Message::default() });
            }
        }
    }
    fn rollback_window(&self, hwnd: u64) {
        let _ = self.native_window(Video::Destroy { id: hwnd });
        let mut ui = lock(&self.windows);
        let _ = ui.windows.release(hwnd);
        ui.queues.remove_window(hwnd);
    }
    fn create_window(&self, a: [u64; 12]) -> Result<u64> {
        // CREATESTRUCTW is guest stack storage belonging to user32 for this call.
        let b = model::bytes(&*self.mem, a[0], 80)?;
        let ctx = self.window_ctx();
        let title =
            if model::quad(&b, 56) == 0 { String::new() } else { model::wide(&*self.mem, model::quad(&b, 56))? };
        let instance = model::quad(&b, 8);
        let atom = {
            let ui = lock(&self.windows);
            ui.windows.find(&*self.mem, model::quad(&b, 64), instance, ctx.pid)?
        };
        let style = model::word(&b, 48);
        let ex_style = model::word(&b, 72);
        // Controls/child hierarchy require the Task 23/26 lifetime model.
        if model::quad(&b, 24) != 0 || style & 0x4000_0000 != 0 {
            return Err(Error::Win(50));
        }
        let width = model::word(&b, 36) as i32;
        let height = model::word(&b, 32) as i32;
        let width = if width == i32::MIN { 640 } else { width.max(1) };
        let height = if height == i32::MIN { 480 } else { height.max(1) };
        if width > 16384 || height > 16384 {
            return Err(Error::Win(87));
        }
        let hwnd = {
            let mut ui = lock(&self.windows);
            ui.queues.ensure(ctx);
            ui.windows.reserve(atom, ctx, style, ex_style, model::quad(&b, 16))?
        };
        let created = (|| {
            self.native_window(Video::Create { id: hwnd, title, width, height })?;
            if self.wndproc(hwnd, 0x81, 0, a[0])? == 0 {
                // WM_NCCREATE rejection still releases the nonclient lifetime.
                if lock(&self.windows).windows.get(hwnd).is_ok() {
                    let _ = self.wndproc(hwnd, 0x82, 0, 0)?;
                }
                return Err(Error::Win(0));
            }
            if lock(&self.windows).windows.get(hwnd).is_err() {
                return Err(Error::Win(1400));
            }
            if self.wndproc(hwnd, 1, 0, a[0])? as i64 == -1 {
                self.destroy_window(hwnd)?;
                return Err(Error::Win(0));
            }
            {
                let mut ui = lock(&self.windows);
                ui.windows.owned(hwnd, ctx)?.phase = Phase::Live;
            }
            if style & 0x1000_0000 != 0 {
                self.show_window(hwnd, 1)?;
            }
            Ok(hwnd)
        })();
        if created.is_err() {
            self.rollback_window(hwnd);
        }
        created
    }
    fn destroy_window(&self, hwnd: u64) -> Result<u64> {
        {
            let mut ui = lock(&self.windows);
            let w = ui.windows.owned(hwnd, self.window_ctx())?;
            if w.phase == Phase::Destroying {
                return Err(Error::Win(1400));
            }
            w.phase = Phase::Destroying;
        }
        let result = (|| {
            self.wndproc(hwnd, 2, 0, 0)?;
            self.wndproc(hwnd, 0x82, 0, 0)?;
            Ok(1)
        })();
        self.rollback_window(hwnd);
        result
    }
    fn show_window(&self, hwnd: u64, show: u64) -> Result<u64> {
        if !matches!(show, 0 | 1 | 4 | 5 | 8 | 9 | 10) {
            return Err(Error::Win(50));
        }
        let old = {
            let mut ui = lock(&self.windows);
            ui.windows.owned(hwnd, self.window_ctx())?.visible
        };
        self.native_window(Video::Show { id: hwnd, visible: show != 0 })?;
        {
            let mut ui = lock(&self.windows);
            let w = ui.windows.owned(hwnd, self.window_ctx())?;
            w.visible = show != 0;
            if show == 0 {
                w.style &= !0x1000_0000;
            } else {
                w.style |= 0x1000_0000;
            }
        }
        Ok(u64::from(old))
    }
    fn window_call(&self, operation: u32, a: [u64; 12]) -> Result<u64> {
        let ctx = self.window_ctx();
        match operation {
            op::REGISTER => {
                let mut class = model::Class::read(&*self.mem, a[0], ctx.pid)?;
                self.callback_at(class.proc)?;
                if class.instance == 0 {
                    class.instance = lock(&self.modules).loaded().first().map_or(0, |m| m.base);
                }
                Ok(u64::from(lock(&self.windows).windows.register(class)?))
            }
            op::UNREGISTER => {
                let mut ui = lock(&self.windows);
                let atom = ui.windows.find(&*self.mem, a[0], a[1], ctx.pid)?;
                ui.windows.unregister(atom, ctx.pid)?;
                Ok(1)
            }
            op::CREATE => self.create_window(a),
            op::DESTROY => self.destroy_window(a[0]),
            op::SHOW => self.show_window(a[0], a[1]),
            op::POST => {
                let mut ui = lock(&self.windows);
                let owner = if a[0] == 0 { ctx } else { ui.windows.get(a[0])?.owner };
                ui.queues.post(
                    owner,
                    Message { hwnd: a[0], message: a[1] as u32, wparam: a[2], lparam: a[3], ..Message::default() },
                )?;
                Ok(1)
            }
            op::QUIT => {
                lock(&self.windows).queues.quit(ctx, a[0] as u32);
                Ok(0)
            }
            op::PEEK | op::GET => {
                // Probe all output bytes before removing a message.
                let original = model::bytes(&*self.mem, a[0], 48)?;
                self.mem.write(a[0], &original).map_err(|_| 998u32)?;
                if a[4] & !3 != 0 {
                    return Err(Error::Win(87));
                }
                loop {
                    self.native_events();
                    let m = {
                        let mut ui = lock(&self.windows);
                        if a[1] != 0 && a[1] != u64::MAX {
                            let w = ui.windows.get(a[1])?;
                            if w.owner != ctx {
                                return Err(Error::Win(1400));
                            }
                        }
                        ui.queues.peek(ctx, a[1], a[2] as u32, a[3] as u32, operation == op::GET || a[4] & 1 != 0)
                    };
                    if let Some(m) = m {
                        self.mem.write(a[0], &m.bytes()).map_err(|_| 998u32)?;
                        return Ok(if operation == op::GET && m.message == 0x12 { 0 } else { 1 });
                    }
                    if operation == op::PEEK {
                        return Ok(0);
                    }
                    if self.platform.get().is_some_and(|p| p.phase() != platform::service::Phase::Running) {
                        return Err(Error::Win(6));
                    }
                    blocked(|| std::thread::sleep(Duration::from_millis(4)));
                }
            }
            op::DISPATCH => {
                let m = Message::read(&*self.mem, a[0])?;
                if m.hwnd == 0 {
                    return Ok(0);
                }
                {
                    let mut ui = lock(&self.windows);
                    ui.windows.owned(m.hwnd, ctx)?;
                }
                self.wndproc(m.hwnd, m.message, m.wparam, m.lparam)
            }
            op::DEFAULT => {
                {
                    let mut ui = lock(&self.windows);
                    ui.windows.owned(a[0], ctx)?;
                }
                match a[1] as u32 {
                    0x81 => Ok(1),
                    0x10 => {
                        self.destroy_window(a[0])?;
                        Ok(0)
                    }
                    _ => Ok(0),
                }
            }
            op::LONG | op::CLASS_LONG => {
                let index = a[1] as i32;
                let width = if a[4] == 4 { 4 } else { 8 };
                if a[2] != 0 {
                    if operation == op::CLASS_LONG {
                        return Err(Error::Win(50));
                    }
                    if index == -4 {
                        self.callback_at(a[3])?;
                    }
                    Ok(lock(&self.windows).windows.set_long(a[0], ctx, index, a[3], width)?)
                } else {
                    let ui = lock(&self.windows);
                    Ok(if operation == op::LONG {
                        ui.windows.long(a[0], index, width)?
                    } else {
                        ui.windows.class_long(a[0], index, width)?
                    })
                }
            }
            op::TRANSLATE => {
                let m = Message::read(&*self.mem, a[0])?;
                // No keyboard input is produced until Task 27; other messages do not translate.
                if matches!(m.message, 0x100..=0x109) {
                    return Err(Error::Win(50));
                }
                Ok(0)
            }
            _ => Err(Error::Win(50)),
        }
    }
    pub(crate) fn window_request(&self, r: nt_abi::window::Request) -> GateResult {
        // Guarded output validation precedes every operation and callback.
        let old = match self.mem.read_vec(r.output.addr(), 16) {
            Ok(v) => v,
            Err(e) => return status(e.into()),
        };
        if let Err(e) = self.mem.write(r.output.addr(), &old) {
            return status(e.into());
        }
        let (value, error) = match self.window_call(r.operation, r.args) {
            Ok(v) => (v, 0),
            Err(Error::Win(e)) => (if r.operation == op::GET { u64::MAX } else { 0 }, e),
            Err(Error::Terminal(g)) => return g,
        };
        let mut b = [0; 16];
        b[..8].copy_from_slice(&value.to_le_bytes());
        b[8..12].copy_from_slice(&error.to_le_bytes());
        match self.mem.write(r.output.addr(), &b) {
            Ok(()) => status(NtStatus::SUCCESS),
            Err(e) => status(e.into()),
        }
    }
}
