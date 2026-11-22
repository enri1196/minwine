//! Input contexts behind the private window bridge (M9 Task 27, D410,
//! D417): operation 106. The state is `nt_layer::imm`; imm32 sends the
//! messages its answers ask for.

use crate::{Runtime, dispatch::lock, geometry::DESKTOP_HWND, vm::Host};
use guest_mem::GuestMemoryExt;
use nt_layer::imm::{self, Answer, CANDFORM_SIZE, COMPFORM_SIZE, LOGFONT_SIZE, SUB_BLOCK};
use nt_layer::windows::Desktop;
use nt_types::window::imm as sel;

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
                self.mem.write(a[2], &f).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET_COMP_FORM => {
                let f = self.read_array::<COMPFORM_SIZE>(a[2])?;
                self.change(a[1], |m, h| m.set_comp_form(h, f))
            }
            sel::GET_CAND_FORM => {
                let ui = lock(&self.windows);
                let c = ui.imm.get(a[1])?;
                let Some(slot) = c.cand_forms.get(a[2] as usize) else { return Ok(1) };
                let Some(f) = slot else { return Ok(0) };
                self.mem.write(a[3], f).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET_CAND_FORM => {
                let f = self.read_array::<CANDFORM_SIZE>(a[2])?;
                self.change(a[1], |m, h| m.set_cand_form(h, f))
            }
            sel::GET_FONT => {
                let f = lock(&self.windows).imm.get(a[1])?.font;
                self.mem.write(a[2], &f).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET_FONT => {
                let f = self.read_array::<LOGFONT_SIZE>(a[2])?;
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
                let b: Vec<u8> = x.to_le_bytes().into_iter().chain(y.to_le_bytes()).collect();
                self.mem.write(a[2], &b).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET_STATUS => {
                let b = self.read_array::<8>(a[2])?;
                let x = i32::from_le_bytes(b[..4].try_into().expect("4"));
                let y = i32::from_le_bytes(b[4..].try_into().expect("4"));
                self.change(a[1], |m, h| m.set_status(h, x, y))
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
            _ => Err(INVALID_PARAMETER),
        }
    }

    fn read_array<const N: usize>(&self, at: u64) -> std::result::Result<[u8; N], u32> {
        let v = self.mem.read_vec(at, N).map_err(|_| BAD_POINTER)?;
        Ok(v.try_into().expect("N bytes"))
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
    /// also the sub-blocks' sizes.
    fn write_block(&self, ui: &Desktop, h: u64, fresh: bool) -> std::result::Result<(), u32> {
        let c = ui.imm.get(h)?;
        let block = c.block;
        self.mem.write(block, &c.input_context(block)).map_err(|_| BAD_POINTER)?;
        if fresh {
            for i in 0..4 {
                let at = block + (imm::INPUT_CONTEXT_SIZE + i * SUB_BLOCK) as u64;
                let mut sub = [0u8; SUB_BLOCK];
                sub[..4].copy_from_slice(&(SUB_BLOCK as u32).to_le_bytes());
                self.mem.write(at, &sub).map_err(|_| BAD_POINTER)?;
            }
        }
        Ok(())
    }
}
