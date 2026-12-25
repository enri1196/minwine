//! Window hooks behind the private window bridge (M9 Task 46, D442):
//! operation 110's selectors over `nt_layer::hooks`, and the platform input
//! held for WH_KEYBOARD_LL and WH_MOUSE_LL. user32 calls every hook
//! procedure; this side keeps the chains, each thread's call frames, and
//! delivers low-level calls as sync sends to the installing thread.
use crate::inject::{Act, Event, Injected};
use crate::{Runtime, dispatch::lock, vm::Host};
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_layer::hooks::{self as model, LOW_LEVEL_TIMEOUT, LowLevel, Step, wh};
use nt_layer::keys::{LowKey, Press};
use nt_layer::messages::{Envelope, Message, SendKind};
use nt_layer::windows::Desktop;
use nt_types::abi::{KbdLlHookStruct, MsLlHookStruct, Plain, Point};
use nt_types::window::{self as op, HookStep, MessageRecord, hook as sel, private, record as rec};
use platform::video::WindowEvent;

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;

/// The record of a chain step (D694's hook arm).
fn step_record(s: Step) -> HookStep {
    let h = s.hook;
    HookStep {
        proc: h.proc,
        hook: h.handle,
        thread: u64::from(h.owner),
        sequence: h.seq,
        global: u64::from(h.global()),
        id: h.id as i64 as u64,
        pushed: u64::from(s.pushed),
        text: if h.ansi { sel::TEXT_ANSI } else { 0 } | if s.from_ansi { sel::TEXT_FROM_ANSI } else { 0 },
    }
}

/// The low-level events platform event `e` makes, when low-level hooks
/// must see it first (D442), or `Some` of nothing when it only waits
/// behind input already held; `None` to deliver it now.
pub(crate) fn hold_for(ui: &Desktop, e: &Event, now: u64) -> Option<Vec<LowLevel>> {
    let low = match e {
        Event::Window(e) => low_level_events(ui, e, now),
        Event::Injected(i) => injected_events(ui, i, now),
    };
    if !low.is_empty() || ui.hooks.holding() { Some(low) } else { None }
}

/// LLMHF_INJECTED: MSLLHOOKSTRUCT's flag of an injected event.
const LLMHF_INJECTED: u32 = 1;

/// The low-level event of key `k` with `extra` information: a
/// KBDLLHOOKSTRUCT (24 bytes) in its 32-byte buffer.
fn key_event(k: LowKey, time: u32, extra: u64) -> LowLevel {
    let mut data = [0u8; 32];
    KbdLlHookStruct { vk_code: u32::from(k.vk), scan_code: k.scan, flags: k.flags, time, extra_info: extra }
        .write_to(&mut data);
    LowLevel { id: wh::KEYBOARD_LL, message: k.message, data, len: 24 }
}

/// An MSLLHOOKSTRUCT of real input (flags 0).
fn msll(x: i32, y: i32, data: u32, time: u32, extra: u64) -> [u8; 32] {
    let mut b = [0u8; 32];
    MsLlHookStruct { pt: Point { x, y }, mouse_data: data, time, extra_info: extra, ..MsLlHookStruct::default() }
        .write_to(&mut b);
    b
}

/// The low-level events of an injected event (D1208): a real one's with the
/// injected flag, the event's own extra information and time stamp (Learn,
/// KBDLLHOOKSTRUCT and MSLLHOOKSTRUCT). A move's point is where it takes the
/// cursor.
fn injected_events(ui: &Desktop, i: &Injected, now: u64) -> Vec<LowLevel> {
    let time = i.stamp(now);
    let mouse = |(x, y): (i32, i32), message: u32, mouse_data: u32| {
        let mut data = [0u8; 32];
        MsLlHookStruct {
            pt: Point { x, y },
            mouse_data,
            flags: LLMHF_INJECTED,
            time,
            extra_info: i.extra,
            ..MsLlHookStruct::default()
        }
        .write_to(&mut data);
        vec![LowLevel { id: wh::MOUSE_LL, message, data, len: 32 }]
    };
    let at = (ui.mouse.x, ui.mouse.y);
    match i.act {
        Act::Key(k) if ui.hooks.any(wh::KEYBOARD_LL) => ui
            .keys
            .low_level_injected(&ui.input, &ui.windows, k)
            .into_iter()
            .map(|k| key_event(k, time, i.extra))
            .collect(),
        Act::Move(m) if ui.hooks.any(wh::MOUSE_LL) => {
            mouse(crate::inject::destination(ui, m), nt_layer::mouse::WM_MOUSEMOVE, 0)
        }
        Act::Button(b, down) if ui.hooks.any(wh::MOUSE_LL) => {
            let (_, _, d, u) = nt_layer::mouse::BUTTONS[usize::from(b.min(4))];
            mouse(at, if down { d } else { u }, if b >= 3 { u32::from(b - 2) << 16 } else { 0 })
        }
        Act::Wheel(horizontal, delta) if ui.hooks.any(wh::MOUSE_LL) => {
            use nt_layer::mouse::{WM_MOUSEHWHEEL, WM_MOUSEWHEEL};
            let message = if horizontal { WM_MOUSEHWHEEL } else { WM_MOUSEWHEEL };
            mouse(at, message, u32::from(delta as i16 as u16) << 16)
        }
        _ => Vec::new(),
    }
}

/// The low-level events of `e` for the hook types installed: keys through
/// the key path's own rules (`Keyboard::low_level`), pointer events with
/// the point in the physical view ("per-monitor aware screen
/// coordinates", Learn's MSLLHOOKSTRUCT), flags 0 (real input, never
/// injected).
fn low_level_events(ui: &Desktop, e: &WindowEvent, now: u64) -> Vec<LowLevel> {
    let time = now as u32;
    match *e {
        WindowEvent::Key { reset: false, raw, mods, down, repeat, .. } if ui.hooks.any(wh::KEYBOARD_LL) => ui
            .keys
            .low_level(&ui.input, &ui.windows, Press { raw, mods, down, repeat })
            .into_iter()
            .map(|k| key_event(k, time, 0))
            .collect(),
        WindowEvent::PointerMotion { id, x, y, dx, dy, relative, source } if id != 0 && ui.hooks.any(wh::MOUSE_LL) => {
            // In relative mode the virtual cursor's next place (D432).
            let (px, py) = if relative {
                crate::mouse::virtual_point(ui, id, dx, dy)
            } else {
                crate::mouse::canonical(ui, id, x, y).unwrap_or((ui.mouse.x, ui.mouse.y))
            };
            let data = msll(px, py, 0, time, crate::mouse::extra_of(source));
            vec![LowLevel { id: wh::MOUSE_LL, message: nt_layer::mouse::WM_MOUSEMOVE, data, len: 32 }]
        }
        WindowEvent::PointerButton { id, button, down, x, y, source } if id != 0 && ui.hooks.any(wh::MOUSE_LL) => {
            let (px, py) = crate::mouse::press_point(ui, id, x, y);
            let (_, _, d, u) = nt_layer::mouse::BUTTONS[usize::from(button.min(4))];
            // An X button's number in mouseData's high word.
            let xb = if button >= 3 { u32::from(button - 2) << 16 } else { 0 };
            let data = msll(px, py, xb, time, crate::mouse::extra_of(source));
            vec![LowLevel { id: wh::MOUSE_LL, message: if down { d } else { u }, data, len: 32 }]
        }
        WindowEvent::PointerWheel { id, x, y, wheel_x, wheel_y } if id != 0 && ui.hooks.any(wh::MOUSE_LL) => {
            let (px, py) = crate::mouse::press_point(ui, id, x, y);
            let mut v = Vec::new();
            for (message, milli) in
                [(nt_layer::mouse::WM_MOUSEWHEEL, wheel_y), (nt_layer::mouse::WM_MOUSEHWHEEL, wheel_x)]
            {
                // WHEEL_DELTA units of this turn (the key path's residuals
                // are its own).
                let delta = milli * nt_layer::mouse::WHEEL_DELTA / 1000;
                if delta != 0 {
                    let data = msll(px, py, u32::from(delta as i16 as u16) << 16, time, 0);
                    v.push(LowLevel { id: wh::MOUSE_LL, message, data, len: 32 });
                }
            }
            v
        }
        _ => Vec::new(),
    }
}

/// Move the held input on (D442): the events whose low-level calls went
/// through, ready to deliver, and one line per hook removed for not
/// answering in time.
pub(crate) fn advance_held(ui: &mut Desktop, now: u64) -> (Vec<Event>, Vec<String>) {
    let Desktop { hooks, queues, .. } = ui;
    let r = hooks.advance(queues, now, LOW_LEVEL_TIMEOUT);
    let lines = r
        .timed_out
        .iter()
        .map(|h| {
            format!(
                "low-level hook {:#x} of thread {} did not answer within {LOW_LEVEL_TIMEOUT} ms: removed (D442)",
                h.handle, h.owner
            )
        })
        .collect();
    let ready = r.ready.into_iter().filter_map(|e| e.downcast::<Event>().ok().map(|b| *b)).collect();
    (ready, lines)
}

impl<H: Host> Runtime<H> {
    /// The hook operation; `None` for another operation.
    pub(crate) fn hook_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        (operation == op::HOOK).then(|| self.hook_op(a))
    }

    fn write_step(&self, at: u64, s: Option<Step>) -> R {
        let Some(s) = s else { return Ok(0) };
        self.mem.write_pod(GuestPtr::new(at), &step_record(s)).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }

    fn hook_op(&self, a: [u64; 12]) -> R {
        let tid = self.tid();
        match a[0] {
            sel::INSTALL => {
                let (id, proc, module, thread) = (a[1] as u32 as i32, a[2], a[3], a[4] as u32);
                let thread_ok = thread == tid || self.threads.get(thread).is_some();
                let handle = {
                    let hooks = &mut lock(&self.windows).hooks;
                    let handle = hooks.install(id, proc, module, tid, thread, thread_ok)?;
                    if a[5] != 0 {
                        hooks.set_ansi(handle);
                    }
                    handle
                };
                if model::low_level(id) {
                    // Learn: low-level hooks see input to every thread of
                    // the desktop; a Wayland client sees its own (D376).
                    self.restriction(
                        "low-level-hooks-local",
                        "absent (protocol)",
                        "WH_KEYBOARD_LL and WH_MOUSE_LL see input to the process's own surfaces only; input to \
                         other clients is not visible",
                    );
                }
                Ok(handle)
            }
            sel::REMOVE => {
                let h = lock(&self.windows).hooks.remove(a[1])?;
                self.release_held();
                Ok((u64::from(h.id as u32) << 32) | 1)
            }
            sel::BEGIN => {
                let s = lock(&self.windows).hooks.begin(tid, a[1] as u32 as i32);
                self.write_step(a[2], s)
            }
            sel::BEGIN_AT => {
                let s = lock(&self.windows).hooks.begin_at(tid, a[1] as u32 as i32, a[2], a[3] != 0);
                self.write_step(a[4], s)
            }
            sel::NEXT => {
                let s = lock(&self.windows).hooks.next(tid);
                self.write_step(a[1], s)
            }
            sel::END => {
                lock(&self.windows).hooks.end(tid);
                Ok(0)
            }
            sel::LL_EVENT => {
                let Some(l) = lock(&self.windows).hooks.low_level_event(a[1]) else { return Ok(0) };
                self.mem.write(a[2], &l.data[..l.len]).map_err(|_| BAD_POINTER)?;
                Ok((u64::from(l.id as u32) << 32) | u64::from(l.message))
            }
            sel::SKIP => {
                let m = Message::read(&*self.mem, a[1]).map_err(|_| BAD_POINTER)?;
                Ok(u64::from(lock(&self.windows).queues.remove_input(tid, &m)))
            }
            sel::FORWARD => {
                let (to, block, out) = (a[1] as u32, a[2], a[3]);
                let now = self.now_ms();
                let e = Envelope::new(0, private::HOOK_FORWARD, block, 0, false, SendKind::Sync);
                let id = lock(&self.windows).queues.send(tid, to, e, now).map_err(|_| 1444u32)?;
                let deadline = now.saturating_add(LOW_LEVEL_TIMEOUT);
                let r = MessageRecord {
                    kind: rec::PENDING,
                    message: u64::from(private::HOOK_FORWARD),
                    lparam: deadline,
                    extra: id,
                    ..MessageRecord::default()
                };
                self.mem.write_pod(GuestPtr::new(out), &r).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            _ => Err(87),
        }
    }

    /// Deliver the held input whose low-level calls went through (D442).
    pub(crate) fn release_held(&self) {
        let now = self.now_ms();
        let mut ui = lock(&self.windows);
        if !ui.hooks.holding() {
            return;
        }
        let errors = crate::windows::release_held(&mut ui, now);
        drop(ui);
        for e in errors {
            self.log(&e);
        }
    }
}
