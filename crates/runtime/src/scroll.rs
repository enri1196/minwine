//! Scroll bars (M9 Task 26, D395) behind the private window bridge: a
//! window's two bars and a scroll bar control's own, kept with the window
//! in the NT layer, by `controls::scroll`'s rules. user32 draws them and
//! recalculates a frame whose bars were shown or hidden.

use crate::{Runtime, dispatch::lock, vm::Host};
use controls::scroll::{self as sb, Bar, Bars, Shown};
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_layer::windows::Window;
use nt_types::window::{ScrollState, scroll as sel};

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const INVALID_WINDOW: u32 = 1400;
const NO_SCROLLBARS: u32 = 1447;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_HSCROLL: u32 = 0x0010_0000;
const SB_CTL: usize = 2;
const SB_BOTH: u64 = 3;

/// The style bit of bar `b` (SB_HORZ 0, SB_VERT 1).
fn bit(b: usize) -> u32 {
    if b == 0 { WS_HSCROLL } else { WS_VSCROLL }
}

/// A window's bars as they stand: kept ones, or a window's defaults when
/// its style shows a bar (run r3 ctl-win-hscroll-absent: both bars are 0
/// to 100 once one is shown); none otherwise.
fn current(w: &Window) -> Option<[Bar; 3]> {
    match w.scroll {
        Some(b) if b.window => Some(b.bar),
        _ if w.style & (WS_VSCROLL | WS_HSCROLL) != 0 => {
            let mut b = w.scroll.unwrap_or_default();
            b.make_window();
            Some(b.bar)
        }
        _ => None,
    }
}

/// A window's bars, made for bar `i` (the window's two, or the control's).
fn made(w: &mut Window, i: usize) -> &mut [Bar; 3] {
    let b = w.scroll.get_or_insert_with(Bars::default);
    if i != SB_CTL {
        b.make_window();
    }
    &mut b.bar
}

/// The bars SB_HORZ, SB_VERT, SB_CTL or SB_BOTH name.
fn which(v: u64) -> std::result::Result<&'static [usize], u32> {
    match v {
        0 => Ok(&[0]),
        1 => Ok(&[1]),
        2 => Ok(&[2]),
        SB_BOTH => Ok(&[0, 1]),
        _ => Err(INVALID_PARAMETER),
    }
}

impl<H: Host> Runtime<H> {
    pub(crate) fn scroll_op(&self, a: [u64; 12]) -> R {
        let hwnd = a[1];
        match a[0] {
            sel::INFO => {
                let b = which(a[2])?;
                let (bar, shown) = {
                    let ui = lock(&self.windows);
                    let w = ui.windows.get(hwnd).map_err(|_| INVALID_WINDOW)?;
                    let i = *b.first().ok_or(INVALID_PARAMETER)?;
                    let bars =
                        if i == SB_CTL { w.scroll.unwrap_or_default().bar } else { current(w).ok_or(NO_SCROLLBARS)? };
                    let shown = if i == SB_CTL { w.visible } else { w.style & bit(i) != 0 };
                    (bars[i], shown)
                };
                let state = ScrollState {
                    min: bar.min,
                    max: bar.max,
                    page: bar.page,
                    pos: bar.pos,
                    track: bar.track,
                    disabled: bar.disabled,
                    shown: u32::from(shown),
                };
                self.mem.write_pod(GuestPtr::new(a[3]), &state).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::SET => {
                let b = which(a[2])?;
                let i = *b.first().ok_or(INVALID_PARAMETER)?;
                if b.len() != 1 {
                    return Err(INVALID_PARAMETER);
                }
                let (mask, min, max, page, pos) = (a[3] as u32, a[4] as i32, a[5] as i32, a[6] as u32, a[7] as i32);
                let (pos, changed) = {
                    let mut ui = lock(&self.windows);
                    let w = ui.windows.get_mut(hwnd).map_err(|_| INVALID_WINDOW)?;
                    let visible = i != SB_CTL && w.style & bit(i) != 0;
                    let bars = made(w, i);
                    let pos = bars[i].set(mask, min, max, page, pos);
                    let mut changed = false;
                    // Only a new range or page shows or hides a bar.
                    if i != SB_CTL && mask & (sb::SIF_RANGE | sb::SIF_PAGE) != 0 {
                        match sb::after_set(&mut bars[i], mask, visible) {
                            Shown::Show => {
                                w.style |= bit(i);
                                changed = true;
                            }
                            Shown::Hide => {
                                w.style &= !bit(i);
                                changed = true;
                            }
                            Shown::Keep => {}
                        }
                    }
                    (pos, changed)
                };
                if a[8] != 0 {
                    self.mem.write_u32(a[8], u32::from(changed)).map_err(|_| BAD_POINTER)?;
                }
                Ok(pos as u32 as u64)
            }
            sel::SHOW => {
                let b = which(a[2])?;
                let mut ui = lock(&self.windows);
                let w = ui.windows.get_mut(hwnd).map_err(|_| INVALID_WINDOW)?;
                let mut bits = 0;
                for &i in b {
                    if i == SB_CTL {
                        return Err(INVALID_PARAMETER);
                    }
                    bits |= bit(i);
                }
                let style = if a[3] != 0 { w.style | bits } else { w.style & !bits };
                if a[3] != 0 {
                    made(w, 0);
                }
                let changed = style != w.style;
                w.style = style;
                Ok(u64::from(changed))
            }
            sel::ENABLE => {
                let b = which(a[2])?;
                let mut ui = lock(&self.windows);
                let w = ui.windows.get_mut(hwnd).map_err(|_| INVALID_WINDOW)?;
                if b.iter().any(|&i| i != SB_CTL) && current(w).is_none() {
                    return Err(NO_SCROLLBARS);
                }
                let bars = made(w, b[0]);
                let mut changed = false;
                for &i in b {
                    let d = a[3] as u32 & sb::DISABLE_BOTH;
                    changed |= bars[i].disabled != d;
                    bars[i].disabled = d;
                }
                Ok(u64::from(changed))
            }
            sel::TRACK => {
                let b = which(a[2])?;
                let i = *b.first().ok_or(INVALID_PARAMETER)?;
                let mut ui = lock(&self.windows);
                let w = ui.windows.get_mut(hwnd).map_err(|_| INVALID_WINDOW)?;
                made(w, i)[i].track = a[3] as i32;
                Ok(1)
            }
            sel::REGION => {
                let n = (a[3] as usize).min(16);
                let mut region = gdi::region::Region::new();
                for k in 0..n {
                    let b = self.mem.read_vec(a[2] + 16 * k as u64, 16).map_err(|_| BAD_POINTER)?;
                    let r = gdi::rect::Rect::from_bytes(b.as_slice().try_into().expect("16"));
                    region = region.union_rect(r)?;
                }
                let kind = region.kind();
                if !lock(&self.gdi).set_region(a[1], region) {
                    return Err(6);
                }
                Ok(kind as u64)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }
}
