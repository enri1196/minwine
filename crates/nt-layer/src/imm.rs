//! Input contexts (M9 Task 27, D410, D417): each thread's default context,
//! the contexts a program creates, the windows' associations, the stored
//! state (forms, font, open and conversion status, status window) and the
//! composition strings. The runtime checks windows and copies to and from
//! guest memory; imm32 sends the messages.

use std::collections::HashMap;

pub type Result<T> = std::result::Result<T, u32>;

pub const INVALID_HANDLE: u32 = 6;
pub const NOT_ENOUGH_MEMORY: u32 = 8;

/// The handle mark ("IM"): `MARK << 48 | generation << 16 | index + 1`.
const MARK: u64 = 0x494D;
const MAX_CONTEXTS: usize = 65535;

/// INPUTCONTEXT's size on x64 and the locked block's (D417).
pub const INPUT_CONTEXT_SIZE: usize = 352;
pub const SUB_BLOCK: usize = 64;
pub const BLOCK_SIZE: usize = INPUT_CONTEXT_SIZE + 4 * SUB_BLOCK;
/// LOGFONTW, COMPOSITIONFORM and CANDIDATEFORM.
pub const LOGFONT_SIZE: usize = 92;
pub const COMPFORM_SIZE: usize = 28;
pub const CANDFORM_SIZE: usize = 32;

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
    pub font: [u8; LOGFONT_SIZE],
    pub comp_form: Option<[u8; COMPFORM_SIZE]>,
    pub cand_forms: [Option<[u8; CANDFORM_SIZE]>; 4],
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
        let mut font = [0u8; LOGFONT_SIZE];
        font[..4].copy_from_slice(&16i32.to_le_bytes());
        for (i, c) in "System".encode_utf16().enumerate() {
            font[28 + 2 * i..30 + 2 * i].copy_from_slice(&c.to_le_bytes());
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

    /// The INPUTCONTEXT at `block` (x64 layout; D417's sub-blocks after it).
    pub fn input_context(&self, block: u64) -> [u8; INPUT_CONTEXT_SIZE] {
        let mut b = [0u8; INPUT_CONTEXT_SIZE];
        let put = |b: &mut [u8; INPUT_CONTEXT_SIZE], at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        put(&mut b, 0, &self.window.to_le_bytes());
        put(&mut b, 8, &u32::from(self.open).to_le_bytes());
        let (sx, sy) = self.status.unwrap_or((0, 0));
        put(&mut b, 12, &sx.to_le_bytes());
        put(&mut b, 16, &sy.to_le_bytes());
        put(&mut b, 28, &self.conversion.to_le_bytes());
        put(&mut b, 32, &self.sentence.to_le_bytes());
        put(&mut b, 36, &self.font);
        if let Some(f) = &self.comp_form {
            put(&mut b, 128, f);
        }
        for (i, f) in self.cand_forms.iter().enumerate() {
            let at = 156 + i * CANDFORM_SIZE;
            match f {
                Some(f) => put(&mut b, at, f),
                None => put(&mut b, at, &u32::MAX.to_le_bytes()),
            }
        }
        for i in 0..4 {
            let sub = block + (INPUT_CONTEXT_SIZE + i * SUB_BLOCK) as u64;
            put(&mut b, 288 + 8 * i, &sub.to_le_bytes());
        }
        put(&mut b, 336, &self.init.to_le_bytes());
        b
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
    defaults: HashMap<u32, u64>,
    /// Windows whose association is not their thread's default context.
    assoc: HashMap<u64, Assoc>,
}

/// What a lock answers: the block in use, and whether it is new (the
/// INPUTCONTEXT must be written).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locked {
    pub block: u64,
    pub fresh: bool,
}

impl Imm {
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
        Ok((MARK << 48) | (u64::from(s.generation) << 16) | (i + 1) as u64)
    }

    fn index(&self, h: u64) -> Option<usize> {
        if h >> 48 != MARK || h & 0xFFFF == 0 {
            return None;
        }
        let i = (h & 0xFFFF) as usize - 1;
        let s = self.slots.get(i)?;
        (s.value.is_some() && u64::from(s.generation) == (h >> 16) & 0xFFFF_FFFF).then_some(i)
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

    pub fn set_comp_form(&mut self, h: u64, f: [u8; COMPFORM_SIZE]) -> Result<u32> {
        let c = self.get_mut(h)?;
        c.comp_form = Some(f);
        c.init |= INIT_COMPFORM;
        Ok(1 | 1 << imn::SETCOMPOSITIONWINDOW)
    }

    /// ImmSetCandidateWindow: the index is the form's first DWORD; 4 or
    /// more is refused (`Ok(0)`, the last error left alone).
    pub fn set_cand_form(&mut self, h: u64, f: [u8; CANDFORM_SIZE]) -> Result<u32> {
        let c = self.get_mut(h)?;
        let i = u32::from_le_bytes(f[..4].try_into().expect("4")) as usize;
        if i >= 4 {
            return Ok(0);
        }
        c.cand_forms[i] = Some(f);
        c.init |= INIT_CANDFORM;
        Ok(1 | 1 << imn::SETCANDIDATEPOS)
    }

    pub fn set_font(&mut self, h: u64, f: [u8; LOGFONT_SIZE]) -> Result<u32> {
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
        for s in &mut self.slots {
            if let Some(c) = &mut s.value
                && c.window == hwnd
            {
                c.window = 0;
            }
        }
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
        let b = m.get(a).unwrap().input_context(0x1000);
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
        let mut f = [0u8; CANDFORM_SIZE];
        f[4] = 0x40;
        assert_eq!(m.set_cand_form(a, f), Ok(1 | 1 << 9));
        f[0] = 4;
        assert_eq!(m.set_cand_form(a, f), Ok(0), "r2 imm-candwin-set-4");
        assert_eq!(m.set_comp_form(a, [0; COMPFORM_SIZE]), Ok(1 | 1 << 0xB));
        assert_eq!(m.get(a).unwrap().init, 0x5B, "r2 imm-ictx-after init=0x5b");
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
}
