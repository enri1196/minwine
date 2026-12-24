//! Input contexts behind the private window bridge (M9 Task 27, D410,
//! D417): operation 106. The state is `nt_layer::imm`; imm32 sends the
//! messages its answers ask for.

use crate::{Runtime, dispatch::lock, geometry::DESKTOP_HWND, vm::Host};
use guest_mem::{GuestMemoryExt, GuestPtr, field};
use nt_layer::imm::{self, Answer};
use nt_layer::windows::Desktop;
use nt_types::abi::{CandidateForm, CompositionForm, InputContext, LogFontW, Plain, Point, Rect, Wow64Struct};
use nt_types::window::ImeEvent;
use nt_types::window::imm::{self as sel, ImcSubBlock, LockedImc};
use platform::video::Command as Video;

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const INVALID_WINDOW: u32 = 1400;
const IMM_ERROR_GENERAL: i64 = -2;
/// ASSOCIATE's mode bits.
const DEFAULT: u64 = 1;
const CHILDREN: u64 = 2;
const SKIP_NONE: u64 = 4;

impl<H: Host> Runtime<H> {
    /// Operation 106 (D410, D417).
    pub(crate) fn imm_op(&self, a: [u64; 12]) -> R {
        let tid = self.tid();
        match a[0] {
            sel::GET_CONTEXT => {
                let hwnd = a[1];
                if hwnd == 0 || hwnd == DESKTOP_HWND {
                    return Ok(0);
                }
                let mut ui = lock(&self.windows);
                let owner = ui.windows.get(hwnd).map_err(|_| INVALID_WINDOW)?.owner.tid;
                ui.imm.context_of(hwnd, owner)
            }
            sel::CREATE => lock(&self.windows).imm.create(),
            sel::DESTROY => match lock(&self.windows).imm.destroy(a[1])? {
                None => Ok(0),
                Some(0) => Ok(1),
                Some(block) => Ok(block),
            },
            sel::ASSOCIATE => {
                let (hwnd, ctx, mode) = (a[1], a[2], a[3]);
                let mut ui = lock(&self.windows);
                let owner = ui.windows.get(hwnd).map_err(|_| INVALID_WINDOW)?.owner.tid;
                if ctx != 0 && mode & DEFAULT == 0 {
                    ui.imm.get(ctx)?;
                }
                let previous = ui.imm.context_of(hwnd, owner)?;
                let targets = if mode & CHILDREN != 0 { ui.windows.subtree(hwnd) } else { vec![hwnd] };
                for h in targets {
                    if mode & SKIP_NONE != 0 && ui.imm.has_none(h) {
                        continue;
                    }
                    ui.imm.associate(h, ctx, mode & DEFAULT != 0);
                }
                Ok(previous)
            }
            sel::WINDOW => {
                let mut ui = lock(&self.windows);
                let focus = ui.input.state(tid).focus;
                let focus_tid = ui.windows.get(focus).map_or(tid, |w| w.owner.tid);
                ui.imm.window(a[1], focus, focus_tid)
            }
            sel::LOCK => {
                let mut ui = lock(&self.windows);
                let focus = ui.input.state(tid).focus;
                let focus_tid = ui.windows.get(focus).map_or(tid, |w| w.owner.tid);
                ui.imm.window(a[1], focus, focus_tid)?;
                let l = ui.imm.lock(a[1], a[2])?;
                if l.fresh {
                    let r = self.write_block(&ui, a[1], true);
                    if r.is_err() {
                        let _ = ui.imm.unlock(a[1]);
                    }
                    r?;
                }
                Ok(l.block)
            }
            sel::UNLOCK => {
                let mut ui = lock(&self.windows);
                match ui.imm.unlock(a[1]) {
                    Ok(None) => Ok(1),
                    Ok(Some(block)) => Ok(block),
                    // A live context that is not locked: 0, no error.
                    Err(_) if ui.imm.get(a[1]).is_ok() => Ok(0),
                    Err(e) => Err(e),
                }
            }
            sel::LOCK_COUNT => Ok(u64::from(lock(&self.windows).imm.get(a[1])?.locks)),
            sel::GET_COMP_FORM => {
                let f = lock(&self.windows).imm.get(a[1])?.comp_form;
                let Some(f) = f else { return Ok(0) };
                self.mem.write_pod(GuestPtr::new(a[2]), &f).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET_COMP_FORM => {
                let f = self.read_in::<CompositionForm>(a[2])?;
                self.change(a[1], |m, h| m.set_comp_form(h, f))
            }
            sel::GET_CAND_FORM => {
                let ui = lock(&self.windows);
                let c = ui.imm.get(a[1])?;
                let Some(slot) = c.cand_forms.get(a[2] as usize) else { return Ok(1) };
                let Some(f) = slot else { return Ok(0) };
                self.mem.write_pod(GuestPtr::new(a[3]), f).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET_CAND_FORM => {
                let f = self.read_in::<CandidateForm>(a[2])?;
                self.change(a[1], |m, h| m.set_cand_form(h, f))
            }
            sel::GET_FONT => {
                let f = lock(&self.windows).imm.get(a[1])?.font;
                self.mem.write_pod(GuestPtr::new(a[2]), &f).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET_FONT => {
                let f = self.read_in::<LogFontW>(a[2])?;
                self.change(a[1], |m, h| m.set_font(h, f))
            }
            sel::GET_OPEN => Ok(u64::from(lock(&self.windows).imm.get(a[1])?.open)),
            sel::SET_OPEN => self.change(a[1], |m, h| m.set_open(h, a[2] != 0)),
            sel::GET_CONVERSION => {
                let (c, s) = {
                    let ui = lock(&self.windows);
                    let c = ui.imm.get(a[1])?;
                    (c.conversion, c.sentence)
                };
                if a[2] != 0 {
                    self.mem.write(a[2], &c.to_le_bytes()).map_err(|_| BAD_POINTER)?;
                }
                if a[3] != 0 {
                    self.mem.write(a[3], &s.to_le_bytes()).map_err(|_| BAD_POINTER)?;
                }
                Ok(1)
            }
            sel::SET_CONVERSION => self.change(a[1], |m, h| m.set_conversion(h, a[2] as u32, a[3] as u32)),
            sel::GET_STATUS => {
                let s = lock(&self.windows).imm.get(a[1])?.status;
                let Some((x, y)) = s else { return Ok(0) };
                self.mem.write_pod(GuestPtr::new(a[2]), &Point { x, y }).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET_STATUS => {
                let p = self.read_in::<Point>(a[2])?;
                self.change(a[1], |m, h| m.set_status(h, p.x, p.y))
            }
            sel::GET_STRING => {
                let answer = lock(&self.windows).imm.get(a[1])?.composition.answer(a[2] as u32);
                let (buffer, length) = (a[3], a[4] as u32 as usize);
                match answer {
                    None => Ok(IMM_ERROR_GENERAL as u64),
                    Some(Answer::Value(v)) => Ok(u64::from(v)),
                    Some(Answer::Bytes(b)) => {
                        if buffer == 0 || length == 0 {
                            return Ok(b.len() as u64);
                        }
                        let n = b.len().min(length);
                        self.mem.write(buffer, &b[..n]).map_err(|_| BAD_POINTER)?;
                        Ok(n as u64)
                    }
                }
            }
            sel::IS_IME => Ok(u64::from(lock(&self.windows).keys.list().contains(&a[1]))),
            sel::TAKE => {
                let e = lock(&self.windows).imm.take(tid);
                let Some(e) = e else { return Ok(0) };
                let event = ImeEvent {
                    _reserved: 0,
                    hwnd: e.hwnd,
                    message: u64::from(e.message),
                    wparam: e.wparam,
                    lparam: e.lparam,
                };
                self.mem.write_pod(GuestPtr::new(a[1]), &event).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::END => {
                let (r, root) = {
                    let mut ui = lock(&self.windows);
                    let window = ui.imm.composing_window();
                    let root = ui.windows.root(window).unwrap_or(0);
                    (ui.imm.end_composition(a[1], a[2] != 0)?, root)
                };
                let Some(first) = r else { return Ok(0) };
                // SDL's composition goes too (D418).
                if root != 0 && !self.video(Video::ClearComposition { id: root }) {
                    self.log("restriction ime-clear protocol: SDL could not clear the input method's composition");
                }
                Ok(first + 1)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// The program's `T` at `at`, read whole.
    fn read_in<T: Plain>(&self, at: u64) -> std::result::Result<T, u32> {
        self.mem.read_pod(GuestPtr::new(at)).map_err(|_| BAD_POINTER)
    }

    /// A setter: the change, then the locked block rewritten (D417).
    fn change(&self, h: u64, f: impl FnOnce(&mut imm::Imm, u64) -> imm::Result<u32>) -> R {
        let mut ui = lock(&self.windows);
        let r = f(&mut ui.imm, h)?;
        if ui.imm.get(h)?.locks > 0 {
            let _ = self.write_block(&ui, h, false);
        }
        Ok(u64::from(r))
    }

    /// The INPUTCONTEXT into the context's locked block; at the first lock
    /// also the sub-blocks, one after the other (D417, D696).
    fn write_block(&self, ui: &Desktop, h: u64, fresh: bool) -> std::result::Result<(), u32> {
        let c = ui.imm.get(h)?;
        let block = GuestPtr::<LockedImc>::new(c.block);
        let ic = c.input_context(block.addr());
        if self.is_wow64() {
            // The 32-bit program's structure is the shorter one (D1143).
            let mut x86 = [0; InputContext::X86_SIZE];
            InputContext::convert(false, &guest_mem::to_bytes(&ic), &mut x86, &mut |p| p);
            self.mem.write(block.addr(), &x86).map_err(|_| BAD_POINTER)?;
        } else {
            self.mem.write_pod(field!(block, LockedImc.input_context), &ic).map_err(|_| BAD_POINTER)?;
        }
        if fresh {
            let subs = field!(block, LockedImc.sub_blocks).cast::<ImcSubBlock>();
            for i in 0..4 {
                self.mem.write_pod(subs.add(i), &ImcSubBlock::FRESH).map_err(|_| BAD_POINTER)?;
            }
        }
        Ok(())
    }

    /// Text input on for the foreground state's focus window when it has a
    /// context, with its area: sent when it differs from what was sent last
    /// (D410, D418), as [`text_input_plan`] found it.
    pub(crate) fn send_text_input(&self, (want, sent): (TextWant, TextWant)) {
        let old = sent.map(|(r, _)| r);
        let new = want.map(|(r, _)| r);
        if let Some(o) = old
            && old != new
        {
            self.video(Video::TextInput { id: o, on: false });
        }
        if let Some((root, area)) = want {
            if old != new {
                self.video(Video::TextInput { id: root, on: true });
            }
            if let Some([x, y, width, height]) = area
                && sent.and_then(|(_, a)| a) != area
            {
                self.video(Video::TextArea { id: root, x, y, width, height, cursor: 0 });
            }
        }
    }
}

const CFS_RECT: u32 = 0x1;
const CFS_POINT: u32 = 0x2;
const CFS_FORCE_POSITION: u32 = 0x20;
const CFS_CANDIDATEPOS: u32 = 0x40;
const CFS_EXCLUDE: u32 = 0x80;

/// The toplevel text input should be on for and its area (D418).
pub(crate) type TextWant = Option<(u64, Option<[i32; 4]>)>;

/// The text input wanted now and what was sent last, when they differ;
/// what is wanted counts as sent from here (D410, D418).
pub(crate) fn text_input_plan(ui: &mut Desktop) -> Option<(TextWant, TextWant)> {
    let want = wanted_text_input(ui);
    let sent = ui.imm.text_sent;
    if want == sent {
        return None;
    }
    ui.imm.text_sent = want;
    Some((want, sent))
}

/// The toplevel text input should be on for, and its area in the
/// toplevel's logical units (D418).
fn wanted_text_input(ui: &Desktop) -> Option<(u64, Option<[i32; 4]>)> {
    if !ui.input.keyboard {
        return None;
    }
    let f = ui.input.foreground_focus();
    let w = ui.windows.get(f).ok()?;
    let tid = w.owner.tid;
    // An unknown layout's characters need SDL's text, context or not (D419).
    let ctx = match ui.imm.context_if_any(f, tid) {
        Some(c) => c,
        None if ui.keys.unknown_for(tid) => 0,
        None => return None,
    };
    let root = ui.windows.root(f).ok()?;
    Some((root, area(ui, f, tid, ctx, root)))
}

/// D410's area: the first candidate form, else the composition form, else
/// the caret, in `f`'s client coordinates, then in the toplevel's logical
/// units as TrackPopupMenu's popups convert (D386, D418).
fn area(ui: &Desktop, f: u64, tid: u32, ctx: u64, root: u64) -> Option<[i32; 4]> {
    let c = ui.imm.get(ctx).ok();
    let caret = ui.input.caret(tid).filter(|k| k.hwnd == f);
    let point_height = caret.map(|k| k.height).filter(|h| *h > 0).or_else(|| {
        let h = c.map_or(0, |c| c.font.height.saturating_abs());
        (h > 0).then_some(h)
    });
    let point = |p: Point| [p.x, p.y, 1, point_height.unwrap_or(16)];
    let rect = |r: Rect| [r.left, r.top, r.right - r.left, r.bottom - r.top];
    let from_cand = c.and_then(|c| c.cand_forms[0]).and_then(|f| {
        if f.style & CFS_EXCLUDE != 0 {
            Some(rect(f.area))
        } else if f.style & CFS_CANDIDATEPOS != 0 {
            Some(point(f.current_pos))
        } else {
            None
        }
    });
    let from_comp = || {
        c.and_then(|c| c.comp_form).and_then(|f| {
            if f.style & CFS_RECT != 0 {
                Some(rect(f.area))
            } else if f.style & (CFS_POINT | CFS_FORCE_POSITION) != 0 {
                Some(point(f.current_pos))
            } else {
                None
            }
        })
    };
    let from_caret = || caret.map(|k| [k.x, k.y, k.width.max(1), k.height.max(1)]);
    let [x, y, cx, cy] = from_cand.or_else(from_comp).or_else(from_caret)?;
    let client = ui.windows.screen_client(f).ok()?;
    let p = ui.windows.get(root).ok()?;
    let n = p.geo.native_rect();
    let (dx, dy) = (client.left + x - (p.geo.rect.left + n.left), client.top + y - (p.geo.rect.top + n.top));
    let (nw, nh) = p.geo.native_size();
    let (lw, lh) = p.geo.asked;
    let scale = |v: i32, l: i32, n: i32| if n > 0 && l > 0 { v * l / n } else { v };
    Some([scale(dx, lw, nw), scale(dy, lh, nh), scale(cx, lw, nw).max(1), scale(cy, lh, nh).max(1)])
}
