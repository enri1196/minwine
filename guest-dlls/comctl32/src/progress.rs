//! `msctls_progress32` (D1142): PBM_*'s range, position, step, marquee,
//! colours and state, and the classic look. The rules are
//! `controls::progress`'s.

use crate::ctl::*;
use controls::progress::{self as pl, Progress};
use controls::theme::Rect;
use guest_common::field;
use guest_common::ptr::GuestPtr;
use nt_types::abi::{CreateStructW, PbRange};

/// "msctls_progress32".
#[rustfmt::skip]
const CLASS: &[u16] = & [109, 115, 99, 116, 108, 115, 95, 112, 114, 111, 103, 114, 101, 115, 115, 51, 50, 0];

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
const TIMER: u32 = 1;
/// PBM_SETMARQUEE's interval when it is given as 0 (Learn).
const MARQUEE_MS: u32 = 30;
const WS_EX_STATICEDGE: u32 = 0x2_0000;

nt_types::abi_struct! {
    #[layout(size = 72, no_padding)]
    /// The progress bar's block: reached through the window's extra bytes
    /// and copied field by field, as the other controls' are.
    #[repr(C)]
    pub(crate) struct Bar {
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
        /// The marquee moves.
        moving: Slot<bool> = 64,
    }
}

impl Ctl<Bar> {
    fn load(self) -> Progress {
        Progress {
            min: get!(self, Bar.min),
            max: get!(self, Bar.max),
            pos: get!(self, Bar.pos),
            step: get!(self, Bar.step),
        }
    }

    fn store(self, p: Progress) {
        set!(self, Bar.min, p.min);
        set!(self, Bar.max, p.max);
        set!(self, Bar.pos, p.pos);
        set!(self, Bar.step, p.step);
    }

    /// Change the numbers and show them at once: a program that is working does
    /// not get to its message loop.
    fn change(self, f: impl FnOnce(&mut Progress) -> i32) -> LResult {
        let mut p = self.load();
        let was = p;
        let old = f(&mut p);
        self.store(p);
        if p != was {
            self.redraw_over();
            self.update();
        }
        LResult::from(old as u32)
    }

    fn paint(self, dc: HDc) {
        let c = self.client();
        let style = self.style();
        let fill = |r: Rect, rgb: u32, default: i32| {
            if rgb == CLR_DEFAULT { dc.fill(r, default) } else { dc.fill_rgb(r, rgb) }
        };
        fill(c, get!(self, Bar.back), COLOR_BTNFACE);
        let r = Rect { l: c.l + 1, t: c.t + 1, r: c.r - 1, b: c.b - 1 };
        let bar = get!(self, Bar.bar);
        let part = |r: Rect| fill(r, bar, COLOR_HIGHLIGHT);
        let vertical = style & pl::PBS_VERTICAL != 0;
        if style & pl::PBS_MARQUEE != 0 {
            part(pl::marquee(r, vertical, get!(self, Bar.tick)));
            return;
        }
        let done = self.load().done(if vertical { r.height() } else { r.width() });
        pl::parts(r, style, done).for_each(part);
    }

    /// Set the colour at `place`; the one before.
    fn colour(self, place: GuestPtr<u32>, rgb: u32) -> LResult {
        let old = place.swap(rgb);
        self.redraw();
        LResult::from(old)
    }
}

impl Control for Bar {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0x3;

    fn begin(c: Ctl<Bar>, _made: GuestPtr<CreateStructW>) {
        c.store(Progress::default());
        set!(c, Bar.bar, CLR_DEFAULT);
        set!(c, Bar.back, CLR_DEFAULT);
        set!(c, Bar.state, PBST_NORMAL);
        // The thin sunken edge progress bars have on Windows (memory).
        c.set_ex_style(c.ex_style() | WS_EX_STATICEDGE);
    }

    fn message(c: Ctl<Bar>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        Ok(match m.id {
            WM_PAINT | WM_PRINTCLIENT => {
                return c.painted(wp, |dc| {
                    c.paint(dc);
                    Ok(())
                });
            }
            // Painting covers the whole client area.
            WM_ERASEBKGND => LResult::TRUE,
            WM_TIMER if wp == WParam::number(TIMER.into()) => {
                set!(c, Bar.tick, get!(c, Bar.tick).wrapping_add(1));
                c.redraw_over();
                LResult::ZERO
            }
            PBM_SETRANGE | PBM_SETRANGE32 => {
                let (min, max) = if m.id == PBM_SETRANGE {
                    (i32::from(lp.low()), i32::from(lp.high()))
                } else {
                    (wp.int(), lp.int())
                };
                let old = c.load();
                c.change(|p| {
                    p.set_range(min, max);
                    0
                });
                LResult::pair(old.min, old.max)
            }
            PBM_GETRANGE => {
                let p = c.load();
                if !lp.is_zero() {
                    lp.ptr().write(PbRange { low: p.min, high: p.max });
                }
                LResult::from(if wp.is_true() { p.min } else { p.max } as u32)
            }
            PBM_SETPOS => c.change(|p| p.set(wp.int())),
            PBM_DELTAPOS => c.change(|p| p.advance(wp.int())),
            PBM_STEPIT => c.change(Progress::step),
            PBM_GETPOS => LResult::from(get!(c, Bar.pos) as u32),
            PBM_SETSTEP => c.change(|p| core::mem::replace(&mut p.step, wp.int())),
            PBM_GETSTEP => LResult::from(get!(c, Bar.step) as u32),
            PBM_SETBARCOLOR => c.colour(field!(c.block, Bar.bar), lp.uint()),
            CCM_SETBKCOLOR => c.colour(field!(c.block, Bar.back), lp.uint()),
            PBM_GETBARCOLOR => LResult::from(get!(c, Bar.bar)),
            PBM_GETBKCOLOR => LResult::from(get!(c, Bar.back)),
            PBM_SETMARQUEE => {
                let on = wp.is_true();
                set!(c, Bar.moving, on);
                if on {
                    c.set_timer(TIMER, if lp.is_true() { lp.uint() } else { MARQUEE_MS });
                } else {
                    c.kill_timer(TIMER);
                }
                LResult::TRUE
            }
            // The classic look has one colour for every state.
            PBM_SETSTATE => {
                let old = get!(c, Bar.state);
                if (PBST_NORMAL..=PBST_PAUSED).contains(&wp.uint()) {
                    set!(c, Bar.state, wp.uint());
                }
                LResult::from(old)
            }
            PBM_GETSTATE => LResult::from(get!(c, Bar.state)),
            _ => c.default(m),
        })
    }
}
