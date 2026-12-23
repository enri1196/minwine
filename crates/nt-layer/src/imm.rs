//! Input contexts (M9 Task 27, D410, D417): each thread's default context,
//! the contexts a program creates, the windows' associations, the stored
//! state (forms, font, open and conversion status, status window) and the
//! composition strings. The runtime checks windows and copies to and from
//! guest memory; imm32 sends the messages.

use std::collections::{HashMap, VecDeque};
use std::mem::{offset_of, size_of};

use nt_types::abi::{CandidateForm, CompositionForm, InputContext, LogFontW, Point};
use nt_types::window::imm::{ImcSubBlock, LockedImc};

use crate::marks::Mark;

pub type Result<T> = std::result::Result<T, u32>;

pub const INVALID_HANDLE: u32 = 6;
pub const NOT_ENOUGH_MEMORY: u32 = 8;

/// The handle mark ("IM").
const MARK: Mark = Mark { wide: 0x494D, narrow: 4 };
const MAX_CONTEXTS: usize = 65535;

/// WM_IME_NOTIFY commands, as bits of a setter's answer (bit 0: done).
pub mod imn {
    pub const SETCONVERSIONMODE: u32 = 6;
    pub const SETSENTENCEMODE: u32 = 7;
    pub const SETOPENSTATUS: u32 = 8;
    pub const SETCANDIDATEPOS: u32 = 9;
    pub const SETCOMPOSITIONFONT: u32 = 0xA;
    pub const SETCOMPOSITIONWINDOW: u32 = 0xB;
    pub const SETSTATUSWINDOWPOS: u32 = 0xC;
}

/// GCS_* indexes of ImmGetCompositionString.
pub mod gcs {
    pub const COMPREADSTR: u32 = 0x1;
    pub const COMPREADATTR: u32 = 0x2;
    pub const COMPREADCLAUSE: u32 = 0x4;
    pub const COMPSTR: u32 = 0x8;
    pub const COMPATTR: u32 = 0x10;
    pub const COMPCLAUSE: u32 = 0x20;
    pub const CURSORPOS: u32 = 0x80;
    pub const DELTASTART: u32 = 0x100;
    pub const RESULTREADSTR: u32 = 0x200;
    pub const RESULTREADCLAUSE: u32 = 0x400;
    pub const RESULTSTR: u32 = 0x800;
    pub const RESULTCLAUSE: u32 = 0x1000;
}

/// `fdwInit` bits (D417: r3 `init=0xa`, then `0x5b`).
const INIT_STATUSWNDPOS: u32 = 0x1;
const INIT_CONVERSION: u32 = 0x2;
const INIT_LOGFONT: u32 = 0x8;
const INIT_COMPFORM: u32 = 0x10;
const INIT_CANDFORM: u32 = 0x40;

/// A string answer of ImmGetCompositionString.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Bytes to copy (UTF-16 units as little-endian pairs, attribute
    /// bytes, clause DWORDs).
    Bytes(Vec<u8>),
    /// A value (GCS_CURSORPOS, GCS_DELTASTART).
    Value(u32),
}

/// The composition and result strings (D410; filled by the composition
/// slice).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Composition {
    pub comp: Vec<u16>,
    pub attr: Vec<u8>,
    pub clause: Vec<u32>,
    pub cursor: u32,
    pub delta: u32,
    pub result: Vec<u16>,
    pub result_clause: Vec<u32>,
}

impl Composition {
    /// ImmGetCompositionStringW's answer for `index`; `None` for another
    /// index (IMM_ERROR_GENERAL).
    pub fn answer(&self, index: u32) -> Option<Answer> {
        let units = |v: &[u16]| Answer::Bytes(v.iter().flat_map(|u| u.to_le_bytes()).collect());
        let dwords = |v: &[u32]| Answer::Bytes(v.iter().flat_map(|u| u.to_le_bytes()).collect());
        Some(match index {
            gcs::COMPSTR => units(&self.comp),
            gcs::COMPATTR => Answer::Bytes(self.attr.clone()),
            gcs::COMPCLAUSE => dwords(&self.clause),
            gcs::CURSORPOS => Answer::Value(self.cursor),
            gcs::DELTASTART => Answer::Value(self.delta),
            gcs::RESULTSTR => units(&self.result),
            gcs::RESULTCLAUSE => dwords(&self.result_clause),
            // No reading strings: an input method through SDL gives none.
            gcs::COMPREADSTR | gcs::COMPREADATTR | gcs::COMPREADCLAUSE | gcs::RESULTREADSTR | gcs::RESULTREADCLAUSE => {
                Answer::Bytes(Vec::new())
            }
            _ => return None,
        })
    }
}

/// One input context's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    /// The thread whose default context this is.
    pub default_of: Option<u32>,
    /// INPUTCONTEXT.hWnd (D417).
    pub window: u64,
    pub open: bool,
    pub conversion: u32,
    pub sentence: u32,
    pub font: LogFontW,
    pub comp_form: Option<CompositionForm>,
    pub cand_forms: [Option<CandidateForm>; 4],
    pub status: Option<(i32, i32)>,
    pub init: u32,
    pub composition: Composition,
    /// The locked block's address and the lock count.
    pub block: u64,
    pub locks: u32,
}

impl Context {
    fn new(default_of: Option<u32>) -> Self {
        // r2 `imm-ictx`: font height 16, face "System".
        let mut font = LogFontW { height: 16, ..LogFontW::default() };
        for (u, c) in font.face_name.iter_mut().zip("System".encode_utf16()) {
            *u = c;
        }
        Self {
            default_of,
            window: 0,
            open: false,
            conversion: 0x1,
            sentence: 0x8,
            font,
            comp_form: None,
            cand_forms: [None; 4],
            status: None,
            init: INIT_CONVERSION | INIT_LOGFONT,
            composition: Composition::default(),
            block: 0,
            locks: 0,
        }
    }

    /// The INPUTCONTEXT of the [`LockedImc`] at `block` (D417, D696):
    /// every field not set here zero, a candidate form never set
    /// `dwIndex` 0xFFFFFFFF, `hCompStr` to `hPrivate` the sub-blocks'
    /// addresses.
    pub fn input_context(&self, block: u64) -> InputContext {
        let (x, y) = self.status.unwrap_or((0, 0));
        let sub = |i: usize| block + (offset_of!(LockedImc, sub_blocks) + i * size_of::<ImcSubBlock>()) as u64;
        InputContext {
            hwnd: self.window,
            open: u32::from(self.open),
            status_wnd_pos: Point { x, y },
            conversion: self.conversion,
            sentence: self.sentence,
            font: self.font,
            comp_form: self.comp_form.unwrap_or_default(),
            cand_form: self
                .cand_forms
                .map(|f| f.unwrap_or(CandidateForm { index: u32::MAX, ..CandidateForm::default() })),
            comp_str: sub(0),
            cand_info: sub(1),
            guide_line: sub(2),
            private: sub(3),
            init: self.init,
            ..InputContext::default()
        }
    }
}

/// A window's association.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assoc {
    /// No context (ImmAssociateContext(hwnd, NULL)).
    None,
    Context(u64),
}

#[derive(Debug, Default)]
struct Slot {
    generation: u32,
    value: Option<Context>,
}

/// The process's input contexts.
#[derive(Debug, Default)]
pub struct Imm {
    slots: Vec<Slot>,
    /// A WoW64 process's handles ([`Mark`]).
    wow64: bool,
    defaults: HashMap<u32, u64>,
    /// Windows whose association is not their thread's default context.
    assoc: HashMap<u64, Assoc>,
    /// The composition SDL is giving (D418).
    flow: Flow,
    /// Each thread's composition events, not yet taken.
    events: HashMap<u32, VecDeque<Event>>,
    /// What text input the runtime last sent (D418): the toplevel it is on
    /// for, and its area.
    pub text_sent: Option<(u64, Option<[i32; 4]>)>,
}

/// The composition in progress from SDL (D418).
#[derive(Debug, Default)]
struct Flow {
    window: u64,
    tid: u32,
    ctx: u64,
    composing: bool,
    /// An empty `Editing` waits for the batch's end: a commit or a cancel.
    cleared: bool,
    previous: Vec<u16>,
}

/// One queued composition message (D410, D418).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub hwnd: u64,
    pub ctx: u64,
    pub message: u32,
    pub wparam: u64,
    pub lparam: u64,
    /// The context's strings once this message is taken.
    pub strings: Option<Composition>,
}

pub const WM_IME_STARTCOMPOSITION: u32 = 0x10D;
pub const WM_IME_ENDCOMPOSITION: u32 = 0x10E;
pub const WM_IME_COMPOSITION: u32 = 0x10F;
/// GCS_COMPSTR | GCS_COMPATTR | GCS_COMPCLAUSE | GCS_CURSORPOS |
/// GCS_DELTASTART (r2 `imm-compstr-trace`).
pub const COMPOSITION_FLAGS: u64 = 0x1B8;
/// GCS_RESULTSTR | GCS_RESULTCLAUSE | GCS_RESULTREADCLAUSE (r2
/// `imm-open-set-0-trace`).
pub const RESULT_FLAGS: u64 = 0x1C00;
const ATTR_TARGET_CONVERTED: u8 = 1;

/// What a lock answers: the block in use, and whether it is new (the
/// INPUTCONTEXT must be written).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locked {
    pub block: u64,
    pub fresh: bool,
}

impl Imm {
    /// The process runs 32-bit code: its handles fit 32 bits ([`Mark`]).
    pub fn set_wow64(&mut self) {
        self.wow64 = true;
    }

    fn add(&mut self, c: Context) -> Result<u64> {
        let i = self.slots.iter().position(|s| s.value.is_none()).unwrap_or(self.slots.len());
        if i == self.slots.len() {
            if i >= MAX_CONTEXTS {
                return Err(NOT_ENOUGH_MEMORY);
            }
            self.slots.push(Slot { generation: 1, value: None });
        }
        let s = &mut self.slots[i];
        s.value = Some(c);
        Ok(MARK.handle(self.wow64, i, s.generation))
    }

    fn index(&self, h: u64) -> Option<usize> {
        let i = MARK.slot(self.wow64, h)?;
        let s = self.slots.get(i)?;
        (s.value.is_some() && MARK.handle(self.wow64, i, s.generation) == h).then_some(i)
    }

    pub fn get(&self, h: u64) -> Result<&Context> {
        let i = self.index(h).ok_or(INVALID_HANDLE)?;
        Ok(self.slots[i].value.as_ref().expect("live"))
    }

    pub fn get_mut(&mut self, h: u64) -> Result<&mut Context> {
        let i = self.index(h).ok_or(INVALID_HANDLE)?;
        Ok(self.slots[i].value.as_mut().expect("live"))
    }

    /// Thread `tid`'s default context, made at its first need.
    pub fn default_of(&mut self, tid: u32) -> Result<u64> {
        if let Some(&h) = self.defaults.get(&tid)
            && self.index(h).is_some()
        {
            return Ok(h);
        }
        let h = self.add(Context::new(Some(tid)))?;
        self.defaults.insert(tid, h);
        Ok(h)
    }

    /// ImmGetContext of window `hwnd` of thread `tid`: 0 for no context.
    pub fn context_of(&mut self, hwnd: u64, tid: u32) -> Result<u64> {
        match self.assoc.get(&hwnd) {
            Some(Assoc::None) => Ok(0),
            Some(Assoc::Context(h)) if self.index(*h).is_some() => Ok(*h),
            _ => self.default_of(tid),
        }
    }

    /// The context `hwnd` uses without making one: `None` for no context,
    /// `Some(0)` for a default context not made yet.
    pub fn context_if_any(&self, hwnd: u64, tid: u32) -> Option<u64> {
        match self.assoc.get(&hwnd) {
            Some(Assoc::None) => None,
            Some(Assoc::Context(h)) if self.index(*h).is_some() => Some(*h),
            _ => Some(self.defaults.get(&tid).copied().filter(|h| self.index(*h).is_some()).unwrap_or(0)),
        }
    }

    /// ImmCreateContext.
    pub fn create(&mut self) -> Result<u64> {
        self.add(Context::new(None))
    }

    /// ImmDestroyContext: `Ok(None)` for a default context (refused with
    /// the last error left alone), else the locked block to free, if any.
    pub fn destroy(&mut self, h: u64) -> Result<Option<u64>> {
        let i = self.index(h).ok_or(INVALID_HANDLE)?;
        if self.slots[i].value.as_ref().expect("live").default_of.is_some() {
            return Ok(None);
        }
        let c = self.slots[i].value.take().expect("live");
        let s = &mut self.slots[i];
        s.generation = s.generation.checked_add(1).unwrap_or(1);
        // D417: its windows go back to their default context.
        self.assoc.retain(|_, a| *a != Assoc::Context(h));
        Ok(Some(c.block))
    }

    /// The association of `hwnd`: `ctx` 0 removes the context; `default`
    /// restores the thread's default. The previous context of the window
    /// (for ImmAssociateContext) is the caller's to read first.
    pub fn associate(&mut self, hwnd: u64, ctx: u64, default: bool) {
        if default {
            self.assoc.remove(&hwnd);
        } else if ctx == 0 {
            self.assoc.insert(hwnd, Assoc::None);
        } else {
            self.assoc.insert(hwnd, Assoc::Context(ctx));
        }
    }

    /// Whether `hwnd` has no context (IACE_IGNORENOCONTEXT).
    pub fn has_none(&self, hwnd: u64) -> bool {
        self.assoc.get(&hwnd) == Some(&Assoc::None)
    }

    /// The context's window, refreshed from the asking thread's focus
    /// window `focus` (of thread `focus_tid`) when that window's context
    /// is this one (D417).
    pub fn window(&mut self, h: u64, focus: u64, focus_tid: u32) -> Result<u64> {
        self.get(h)?;
        if focus != 0 && self.context_of(focus, focus_tid)? == h {
            self.get_mut(h)?.window = focus;
        }
        Ok(self.get(h)?.window)
    }

    /// ImmLockIMC: `offered` is a fresh block imm32 allocated; the answer
    /// is the block in use (the first lock's).
    pub fn lock(&mut self, h: u64, offered: u64) -> Result<Locked> {
        let c = self.get_mut(h)?;
        if c.locks > 0 {
            c.locks += 1;
            return Ok(Locked { block: c.block, fresh: false });
        }
        c.locks = 1;
        c.block = offered;
        Ok(Locked { block: offered, fresh: true })
    }

    /// ImmUnlockIMC: the block to free when the last lock ends.
    pub fn unlock(&mut self, h: u64) -> Result<Option<u64>> {
        let c = self.get_mut(h)?;
        if c.locks == 0 {
            return Err(INVALID_HANDLE);
        }
        c.locks -= 1;
        if c.locks > 0 {
            return Ok(None);
        }
        let b = c.block;
        c.block = 0;
        Ok(Some(b))
    }

    pub fn set_comp_form(&mut self, h: u64, f: CompositionForm) -> Result<u32> {
        let c = self.get_mut(h)?;
        c.comp_form = Some(f);
        c.init |= INIT_COMPFORM;
        Ok(1 | 1 << imn::SETCOMPOSITIONWINDOW)
    }

    /// ImmSetCandidateWindow: the index is the form's `dwIndex`; 4 or
    /// more is refused (`Ok(0)`, the last error left alone).
    pub fn set_cand_form(&mut self, h: u64, f: CandidateForm) -> Result<u32> {
        let c = self.get_mut(h)?;
        let i = f.index as usize;
        if i >= 4 {
            return Ok(0);
        }
        c.cand_forms[i] = Some(f);
        c.init |= INIT_CANDFORM;
        Ok(1 | 1 << imn::SETCANDIDATEPOS)
    }

    pub fn set_font(&mut self, h: u64, f: LogFontW) -> Result<u32> {
        self.get_mut(h)?.font = f;
        Ok(1 | 1 << imn::SETCOMPOSITIONFONT)
    }

    pub fn set_open(&mut self, h: u64, open: bool) -> Result<u32> {
        let c = self.get_mut(h)?;
        let changed = c.open != open;
        c.open = open;
        Ok(1 | u32::from(changed) << imn::SETOPENSTATUS)
    }

    pub fn set_conversion(&mut self, h: u64, conversion: u32, sentence: u32) -> Result<u32> {
        let c = self.get_mut(h)?;
        let mut r = 1;
        if c.conversion != conversion {
            r |= 1 << imn::SETCONVERSIONMODE;
        }
        if c.sentence != sentence {
            r |= 1 << imn::SETSENTENCEMODE;
        }
        c.conversion = conversion;
        c.sentence = sentence;
        Ok(r)
    }

    pub fn set_status(&mut self, h: u64, x: i32, y: i32) -> Result<u32> {
        let c = self.get_mut(h)?;
        c.status = Some((x, y));
        c.init |= INIT_STATUSWNDPOS;
        Ok(1 | 1 << imn::SETSTATUSWINDOWPOS)
    }

    /// The thread ends: its default context goes (D417). The locked block,
    /// if any, is left to the process's heap.
    pub fn end_thread(&mut self, tid: u32) {
        self.events.remove(&tid);
        if self.flow.tid == tid {
            self.flow = Flow::default();
        }
        if let Some(h) = self.defaults.remove(&tid)
            && let Some(i) = self.index(h)
        {
            let s = &mut self.slots[i];
            s.value = None;
            s.generation = s.generation.checked_add(1).unwrap_or(1);
            self.assoc.retain(|_, a| *a != Assoc::Context(h));
        }
    }

    /// The window is gone: its association goes with it.
    pub fn window_gone(&mut self, hwnd: u64) {
        self.assoc.remove(&hwnd);
        for q in self.events.values_mut() {
            q.retain(|e| e.hwnd != hwnd);
        }
        self.events.retain(|_, q| !q.is_empty());
        if self.flow.window == hwnd {
            self.flow = Flow::default();
        }
        for s in &mut self.slots {
            if let Some(c) = &mut s.value
                && c.window == hwnd
            {
                c.window = 0;
            }
        }
    }
}

impl Imm {
    fn push(&mut self, tid: u32, e: Event) {
        self.events.entry(tid).or_default().push_back(e);
    }

    fn event(&self, message: u32, wparam: u64, lparam: u64, strings: Option<Composition>) -> Event {
        Event { hwnd: self.flow.window, ctx: self.flow.ctx, message, wparam, lparam, strings }
    }

    /// The composition goes to `window` of thread `tid`: a composition
    /// running elsewhere is cancelled there first. `false` when the window
    /// has no context.
    fn aim(&mut self, window: u64, tid: u32) -> bool {
        let ctx = self.context_of(window, tid).unwrap_or(0);
        if self.flow.composing && (self.flow.window != window || self.flow.ctx != ctx) {
            self.cancel();
        }
        if ctx == 0 {
            return false;
        }
        if !self.flow.composing {
            self.flow = Flow { window, tid, ctx, ..Flow::default() };
        }
        true
    }

    fn cancel(&mut self) {
        let tid = self.flow.tid;
        let e = self.event(WM_IME_COMPOSITION, 0, 0, Some(Composition::default()));
        self.push(tid, e);
        let e = self.event(WM_IME_ENDCOMPOSITION, 0, 0, None);
        self.push(tid, e);
        self.flow.composing = false;
        self.flow.cleared = false;
        self.flow.previous.clear();
    }

    /// SDL's preedit (`Editing`) for `window` of thread `tid`: `start`
    /// and `length` in code points (D410, D418).
    pub fn editing(&mut self, window: u64, tid: u32, text: &str, start: i32, length: i32) {
        if !self.aim(window, tid) {
            return;
        }
        if text.is_empty() {
            if self.flow.composing {
                self.flow.cleared = true;
            }
            return;
        }
        if !self.flow.composing {
            let e = self.event(WM_IME_STARTCOMPOSITION, 0, 0, None);
            self.push(tid, e);
            self.flow.composing = true;
        }
        self.flow.cleared = false;
        let units: Vec<u16> = text.encode_utf16().collect();
        let unit_at = |cp: i32| -> u32 {
            let cp = usize::try_from(cp).unwrap_or(0);
            text.chars().take(cp).map(char::len_utf16).sum::<usize>() as u32
        };
        let cursor = if start < 0 { units.len() as u32 } else { unit_at(start) };
        let mut attr = vec![0u8; units.len()];
        if length > 0 && start >= 0 {
            let (a, b) = (unit_at(start) as usize, unit_at(start.saturating_add(length)) as usize);
            for x in attr.iter_mut().take(b.min(units.len())).skip(a) {
                *x = ATTR_TARGET_CONVERTED;
            }
        }
        let delta = units.iter().zip(&self.flow.previous).take_while(|(a, b)| a == b).count() as u32;
        let c = Composition {
            comp: units.clone(),
            attr,
            clause: vec![0, units.len() as u32],
            cursor,
            delta,
            ..Composition::default()
        };
        let last = u64::from(*units.last().expect("non-empty"));
        let e = self.event(WM_IME_COMPOSITION, last, COMPOSITION_FLAGS, Some(c));
        self.push(tid, e);
        self.flow.previous = units;
    }

    /// SDL's commit (`Text` that no key made) for `window` of `tid`.
    pub fn commit(&mut self, window: u64, tid: u32, text: &str) {
        if text.is_empty() || !self.aim(window, tid) {
            return;
        }
        if !self.flow.composing {
            let e = self.event(WM_IME_STARTCOMPOSITION, 0, 0, None);
            self.push(tid, e);
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let first = u64::from(units[0]);
        let c = Composition { result_clause: vec![0, units.len() as u32], result: units, ..Composition::default() };
        let e = self.event(WM_IME_COMPOSITION, first, RESULT_FLAGS, Some(c));
        self.push(tid, e);
        let e = self.event(WM_IME_ENDCOMPOSITION, 0, 0, None);
        self.push(tid, e);
        self.flow.composing = false;
        self.flow.cleared = false;
        self.flow.previous.clear();
    }

    /// The end of a batch of SDL events: an empty preedit no commit
    /// followed is a cancel (D418).
    pub fn batch_end(&mut self) {
        if self.flow.composing && self.flow.cleared {
            self.cancel();
        }
    }

    /// The threads with events waiting and a window to post to: (thread,
    /// window) for each.
    pub fn waiting(&self) -> Vec<(u32, u64)> {
        self.events.iter().filter_map(|(t, q)| q.front().map(|e| (*t, e.hwnd))).collect()
    }

    /// TAKE: thread `tid`'s next event, its strings put into its context.
    pub fn take(&mut self, tid: u32) -> Option<Event> {
        let q = self.events.get_mut(&tid)?;
        let e = q.pop_front()?;
        if q.is_empty() {
            self.events.remove(&tid);
        }
        if let Some(c) = &e.strings
            && let Ok(ctx) = self.get_mut(e.ctx)
        {
            ctx.composition = c.clone();
        }
        Some(e)
    }

    /// ImmNotifyIME's end (D418): `Some(first unit of the result)` when a
    /// composition ran in `ctx` (0 for a cancel or an empty result).
    pub fn end_composition(&mut self, h: u64, complete: bool) -> Result<Option<u64>> {
        self.get(h)?;
        if !(self.flow.composing && self.flow.ctx == h) {
            return Ok(None);
        }
        // Events not yet taken describe the composition being ended.
        if let Some(q) = self.events.get_mut(&self.flow.tid) {
            q.retain(|e| e.ctx != h);
        }
        let comp = std::mem::take(&mut self.flow.previous);
        self.flow.composing = false;
        self.flow.cleared = false;
        let c = self.get_mut(h)?;
        let mut strings = Composition::default();
        let first = if complete && !comp.is_empty() {
            let first = u64::from(comp[0]);
            strings.result_clause = vec![0, comp.len() as u32];
            strings.result = comp;
            first
        } else {
            0
        };
        c.composition = strings;
        Ok(Some(first))
    }

    /// The window the composition runs in, for SDL's clear.
    pub fn composing_window(&self) -> u64 {
        if self.flow.composing { self.flow.window } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_threads_default_context_serves_its_windows() {
        let mut m = Imm::default();
        let a = m.context_of(0x10, 1).unwrap();
        assert_eq!(m.context_of(0x20, 1), Ok(a), "r2 imm-getcontext-b same");
        assert_ne!(m.context_of(0x30, 2).unwrap(), a, "another thread's");
        let n = m.create().unwrap();
        m.associate(0x10, n, false);
        assert_eq!(m.context_of(0x10, 1), Ok(n));
        m.associate(0x10, 0, false);
        assert_eq!(m.context_of(0x10, 1), Ok(0), "r2 imm-associate-null-get zero");
        m.associate(0x10, 0, true);
        assert_eq!(m.context_of(0x10, 1), Ok(a), "IACE_DEFAULT");
        m.associate(0x10, n, false);
        assert_eq!(m.destroy(n), Ok(Some(0)));
        assert_eq!(m.context_of(0x10, 1), Ok(a), "D417: back to the default");
        assert_eq!(m.destroy(n), Err(INVALID_HANDLE), "r2 imm-destroy-again");
        assert_eq!(m.destroy(a), Ok(None), "r2 imm-destroy-default");
        assert_eq!(m.destroy(0), Err(INVALID_HANDLE));
    }

    #[test]
    fn the_initial_input_context_is_r2s() {
        let mut m = Imm::default();
        let a = m.context_of(0x10, 1).unwrap();
        assert_eq!(m.window(a, 0x10, 1), Ok(0x10));
        let ic = m.get(a).unwrap().input_context(0x1000);
        let mut b = [0u8; 352];
        nt_types::abi::Plain::write_to(&ic, &mut b);
        let d = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        assert_eq!(u64::from_le_bytes(b[..8].try_into().unwrap()), 0x10, "hwnd=A");
        assert_eq!((d(8), d(28), d(32), d(36)), (0, 1, 8, 16), "open, conv, sent, font height");
        assert_eq!(&b[64..76], &[b'S', 0, b'y', 0, b's', 0, b't', 0, b'e', 0, b'm', 0]);
        assert_eq!((d(128), d(156), d(336)), (0, u32::MAX, 0xA), "comp, cand0 index, init");
        assert_eq!(u64::from_le_bytes(b[288..296].try_into().unwrap()), 0x1000 + 352);
        assert_eq!(d(320), 0, "no messages");
    }

    #[test]
    fn setters_notify_and_mark_init() {
        let mut m = Imm::default();
        let a = m.context_of(0x10, 1).unwrap();
        assert_eq!(m.set_open(a, true), Ok(1 | 1 << 8));
        assert_eq!(m.set_open(a, true), Ok(1));
        assert_eq!(m.set_conversion(a, 9, 8), Ok(1 | 1 << 6), "r2 imm-conv-set-trace");
        assert_eq!(m.set_status(a, 7, 8), Ok(1 | 1 << 0xC));
        let mut f = CandidateForm { style: 0x40, ..CandidateForm::default() };
        assert_eq!(m.set_cand_form(a, f), Ok(1 | 1 << 9));
        f.index = 4;
        assert_eq!(m.set_cand_form(a, f), Ok(0), "r2 imm-candwin-set-4");
        assert_eq!(m.set_comp_form(a, CompositionForm::default()), Ok(1 | 1 << 0xB));
        assert_eq!(m.get(a).unwrap().init, 0x5B, "r2 imm-ictx-after init=0x5b");
        // D696: the INPUTCONTEXT's bytes at immdev.h's offsets.
        let ic = m.get(a).unwrap().input_context(0x1000);
        let mut b = [0u8; 352];
        nt_types::abi::Plain::write_to(&ic, &mut b);
        let d = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        assert_eq!((d(8), d(12), d(16), d(28), d(32)), (1, 7, 8, 9, 8), "open, status, conversion, sentence");
        assert_eq!((d(156), d(160), d(188), d(284), d(336)), (0, 0x40, u32::MAX, 0, 0x5B), "cand forms, init");
        assert_eq!(u64::from_le_bytes(b[312..320].try_into().unwrap()), 0x1000 + 352 + 3 * 64, "hPrivate");
    }

    #[test]
    fn locks_share_one_block() {
        let mut m = Imm::default();
        let a = m.context_of(0x10, 1).unwrap();
        assert_eq!(m.lock(a, 0x1000), Ok(Locked { block: 0x1000, fresh: true }));
        assert_eq!(m.lock(a, 0x2000), Ok(Locked { block: 0x1000, fresh: false }));
        assert_eq!(m.get(a).unwrap().locks, 2);
        assert_eq!(m.unlock(a), Ok(None));
        assert_eq!(m.unlock(a), Ok(Some(0x1000)));
        assert_eq!(m.unlock(a), Err(INVALID_HANDLE));
    }

    #[test]
    fn composition_answers() {
        let c = Composition { comp: vec![0x3042], attr: vec![0], clause: vec![0, 1], cursor: 1, ..Default::default() };
        assert_eq!(c.answer(gcs::COMPSTR), Some(Answer::Bytes(vec![0x42, 0x30])));
        assert_eq!(c.answer(gcs::CURSORPOS), Some(Answer::Value(1)));
        assert_eq!(c.answer(gcs::COMPCLAUSE), Some(Answer::Bytes(vec![0, 0, 0, 0, 1, 0, 0, 0])));
        assert_eq!(c.answer(gcs::RESULTSTR), Some(Answer::Bytes(vec![])));
        assert_eq!(c.answer(0x12345), None, "r2 imm-compstr-bad-index -2");
    }

    #[test]
    fn a_preedit_then_a_commit_is_d410s_messages() {
        let mut m = Imm::default();
        m.editing(0x10, 1, "ni", 2, 0);
        m.editing(0x10, 1, "你", 0, 1);
        m.editing(0x10, 1, "", 0, 0);
        m.commit(0x10, 1, "你");
        m.batch_end();
        let mut got = Vec::new();
        while let Some(e) = m.take(1) {
            got.push((e.message, e.wparam, e.lparam));
        }
        assert_eq!(
            got,
            vec![
                (WM_IME_STARTCOMPOSITION, 0, 0),
                (WM_IME_COMPOSITION, u64::from(b'i'), COMPOSITION_FLAGS),
                (WM_IME_COMPOSITION, 0x4F60, COMPOSITION_FLAGS),
                (WM_IME_COMPOSITION, 0x4F60, RESULT_FLAGS),
                (WM_IME_ENDCOMPOSITION, 0, 0),
            ]
        );
        let ctx = m.context_of(0x10, 1).unwrap();
        assert_eq!(m.get(ctx).unwrap().composition.result, vec![0x4F60]);
    }

    #[test]
    fn strings_are_installed_when_taken() {
        let mut m = Imm::default();
        m.editing(0x10, 1, "a😀b", 1, 1);
        let ctx = m.context_of(0x10, 1).unwrap();
        assert!(m.get(ctx).unwrap().composition.comp.is_empty(), "nothing before TAKE");
        m.take(1);
        m.take(1);
        let c = &m.get(ctx).unwrap().composition;
        assert_eq!(c.comp.len(), 4, "a, a surrogate pair, b");
        assert_eq!((c.cursor, c.attr.clone()), (1, vec![0, 1, 1, 0]), "code points to units");
        assert_eq!(c.clause, vec![0, 4]);
    }

    #[test]
    fn an_empty_preedit_with_no_commit_cancels() {
        let mut m = Imm::default();
        m.editing(0x10, 1, "x", 1, 0);
        m.batch_end();
        m.editing(0x10, 1, "", 0, 0);
        m.batch_end();
        let got: Vec<_> = std::iter::from_fn(|| m.take(1)).map(|e| (e.message, e.wparam, e.lparam)).collect();
        assert_eq!(got[2..], [(WM_IME_COMPOSITION, 0, 0), (WM_IME_ENDCOMPOSITION, 0, 0)]);
    }

    #[test]
    fn a_commit_alone_starts_and_ends() {
        let mut m = Imm::default();
        m.commit(0x10, 1, "é");
        let got: Vec<_> = std::iter::from_fn(|| m.take(1)).map(|e| e.message).collect();
        assert_eq!(got, vec![WM_IME_STARTCOMPOSITION, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION]);
        m.associate(0x20, 0, false);
        m.commit(0x20, 1, "x");
        assert!(m.take(1).is_none(), "no context: no composition");
    }

    #[test]
    fn notify_ime_completes_the_running_composition() {
        let mut m = Imm::default();
        m.editing(0x10, 1, "ab", 2, 0);
        while m.take(1).is_some() {}
        let ctx = m.context_of(0x10, 1).unwrap();
        assert_eq!(m.end_composition(ctx, true), Ok(Some(u64::from(b'a'))));
        assert_eq!(m.get(ctx).unwrap().composition.result, vec![u16::from(b'a'), u16::from(b'b')]);
        assert_eq!(m.end_composition(ctx, true), Ok(None), "nothing runs any more");
        assert_eq!(m.end_composition(0, true), Err(INVALID_HANDLE));
    }
}
