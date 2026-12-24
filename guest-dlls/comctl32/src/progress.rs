//! `msctls_progress32` (D1142): PBM_*'s range, position, step, marquee,
//! colours and state, and the classic look. The rules are
//! `controls::progress`'s.

use crate::ctl::{self, *};
use crate::imports as im;
use controls::progress::{self as pl, Progress};
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::GuestPtr;
use nt_types::abi::PbRange;
use nt_types::{Ptr, SPtr};

/// "msctls_progress32".
#[rustfmt::skip]
const CLASS: [u16; 18] = [109, 115, 99, 116, 108, 115, 95, 112, 114, 111, 103, 114, 101, 115, 115, 51, 50, 0];

const PBM_SETRANGE: u32 = 0x401;
const PBM_SETPOS: u32 = 0x402;
const PBM_DELTAPOS: u32 = 0x403;
const PBM_SETSTEP: u32 = 0x404;
const PBM_STEPIT: u32 = 0x405;
const PBM_SETRANGE32: u32 = 0x406;
const PBM_GETRANGE: u32 = 0x407;
const PBM_GETPOS: u32 = 0x408;
const PBM_SETBARCOLOR: u32 = 0x409;
const PBM_SETMARQUEE: u32 = 0x40A;
const PBM_GETSTEP: u32 = 0x40D;
const PBM_GETBKCOLOR: u32 = 0x40E;
const PBM_GETBARCOLOR: u32 = 0x40F;
const PBM_SETSTATE: u32 = 0x410;
const PBM_GETSTATE: u32 = 0x411;

const CLR_DEFAULT: u32 = 0xFF00_0000;
const PBST_NORMAL: u32 = 1;
const PBST_PAUSED: u32 = 3;
const TIMER: u64 = 1;
/// PBM_SETMARQUEE's interval when it is given as 0 (Learn).
const MARQUEE_MS: u32 = 30;
const WS_EX_STATICEDGE: u32 = 0x2_0000;

nt_types::abi_struct! {
    #[layout(size = 72, no_padding)]
    /// The progress bar's block: reached through the window's extra bytes
    /// and copied field by field, as the other controls' are.
    #[repr(C)]
    struct Bar {
        common: ControlCommon = 0,
        min: i32 = 32,
        max: i32 = 36,
        pos: i32 = 40,
        step: i32 = 44,
        bar: u32 = 48,
        back: u32 = 52,
        /// `PBST_*`.
        state: u32 = 56,
        /// The marquee's steps so far.
        tick: u32 = 60,
        /// 1 while the marquee moves.
        moving: u64 = 64,
    }
}

type Block = GuestPtr<Bar>;

fn load(b: Block) -> Progress {
    Progress {
        min: field!(b, Bar.min).read(),
        max: field!(b, Bar.max).read(),
        pos: field!(b, Bar.pos).read(),
        step: field!(b, Bar.step).read(),
    }
}

fn store(b: Block, p: Progress) {
    field!(b, Bar.min).write(p.min);
    field!(b, Bar.max).write(p.max);
    field!(b, Bar.pos).write(p.pos);
    field!(b, Bar.step).write(p.step);
}

/// Change the numbers and show them at once: a program that is working does
/// not get to its message loop.
fn change(h: u64, b: Block, f: impl FnOnce(&mut Progress) -> i32) -> u64 {
    let mut p = load(b);
    let was = p;
    let old = f(&mut p);
    store(b, p);
    if p != was {
        im::InvalidateRect(h, 0, 0);
        im::UpdateWindow(h);
    }
    u64::from(old as u32)
}

fn paint(h: u64, b: Block, hdc: u64) {
    let c = ctl::client(h);
    let style = ctl::style(h);
    let (bar, back) = (field!(b, Bar.bar).read(), field!(b, Bar.back).read());
    if back == CLR_DEFAULT {
        ctl::fill(hdc, c, COLOR_BTNFACE);
    } else {
        ctl::fill_rgb(hdc, c, back);
    }
    let r = Rect { l: c.l + 1, t: c.t + 1, r: c.r - 1, b: c.b - 1 };
    let part = |r: Rect| {
        if bar == CLR_DEFAULT {
            ctl::fill(hdc, r, COLOR_HIGHLIGHT);
        } else {
            ctl::fill_rgb(hdc, r, bar);
        }
    };
    let vertical = style & pl::PBS_VERTICAL != 0;
    if style & pl::PBS_MARQUEE != 0 {
        part(pl::marquee(r, vertical, field!(b, Bar.tick).read()));
        return;
    }
    let done = load(b).done(if vertical { r.height() } else { r.width() });
    pl::parts(r, style, done).for_each(part);
}

pub(crate) fn register() -> bool {
    let p: extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64 = proc;
    ctl::register_class(&CLASS, 0x3, p as usize as u64, 32512, 0)
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    if m == WM_NCCREATE {
        if !ctl::create_block(h, lp, (size_of::<Bar>() / 8) as u64) {
            return 0;
        }
        let b = Block::new(ctl::block(h));
        store(b, Progress::default());
        field!(b, Bar.bar).write(CLR_DEFAULT);
        field!(b, Bar.back).write(CLR_DEFAULT);
        field!(b, Bar.state).write(PBST_NORMAL);
        // The thin sunken edge progress bars have on Windows (memory).
        let ex = im::GetWindowLongW(h, GWL_EXSTYLE);
        im::SetWindowLongPtrW(h, GWL_EXSTYLE, u64::from(ex | WS_EX_STATICEDGE));
        return im::DefWindowProcW(h, m, wp, lp);
    }
    let b = Block::new(ctl::block(h));
    if b.is_null() {
        return im::DefWindowProcW(h, m, wp, lp);
    }
    let colour = |f: GuestPtr<u32>| {
        let old = f.read();
        f.write(lp as u32);
        ctl::redraw(h);
        u64::from(old)
    };
    match m {
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        // Painting covers the whole client area.
        WM_ERASEBKGND => 1,
        WM_TIMER if wp == TIMER => {
            let t = field!(b, Bar.tick);
            t.write(t.read().wrapping_add(1));
            im::InvalidateRect(h, 0, 0);
            0
        }
        PBM_SETRANGE | PBM_SETRANGE32 => {
            let (min, max) = if m == PBM_SETRANGE {
                (i32::from(lp as u16), i32::from((lp >> 16) as u16))
            } else {
                (wp as u32 as i32, lp as u32 as i32)
            };
            let old = load(b);
            change(h, b, |p| {
                p.set_range(min, max);
                0
            });
            ctl::pack(old.min, old.max)
        }
        PBM_GETRANGE => {
            let p = load(b);
            if lp != 0 {
                GuestPtr::<PbRange>::new(lp).write(PbRange { low: p.min, high: p.max });
            }
            u64::from(if wp & 0xFFFF_FFFF != 0 { p.min } else { p.max } as u32)
        }
        PBM_SETPOS => change(h, b, |p| p.set(wp as u32 as i32)),
        PBM_DELTAPOS => change(h, b, |p| p.advance(wp as u32 as i32)),
        PBM_STEPIT => change(h, b, Progress::step),
        PBM_GETPOS => u64::from(field!(b, Bar.pos).read() as u32),
        PBM_SETSTEP => change(h, b, |p| core::mem::replace(&mut p.step, wp as u32 as i32)),
        PBM_GETSTEP => u64::from(field!(b, Bar.step).read() as u32),
        PBM_SETBARCOLOR => colour(field!(b, Bar.bar)),
        CCM_SETBKCOLOR => colour(field!(b, Bar.back)),
        PBM_GETBARCOLOR => u64::from(field!(b, Bar.bar).read()),
        PBM_GETBKCOLOR => u64::from(field!(b, Bar.back).read()),
        PBM_SETMARQUEE => {
            let on = wp & 0xFFFF_FFFF != 0;
            field!(b, Bar.moving).write(u64::from(on));
            if on {
                im::SetTimer(h, TIMER, if lp as u32 == 0 { MARQUEE_MS } else { lp as u32 }, 0);
            } else {
                im::KillTimer(h, TIMER);
            }
            1
        }
        // The classic look has one colour for every state.
        PBM_SETSTATE => {
            let old = field!(b, Bar.state).read();
            if (PBST_NORMAL..=PBST_PAUSED).contains(&(wp as u32)) {
                field!(b, Bar.state).write(wp as u32);
            }
            u64::from(old)
        }
        PBM_GETSTATE => u64::from(field!(b, Bar.state).read()),
        _ => ctl::default(h, m, wp, lp),
    }
}
