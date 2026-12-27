//! `SysAnimate32` (D1196): ACM_OPEN, ACM_PLAY and ACM_STOP over
//! `controls::animate`'s clips, a resource of type AVI or a file. The
//! frames change on a timer; Windows without ACS_TIMER uses a thread, which
//! a program sees only as drawing between its own messages.

use controls::animate::{self as an, Clip};
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, start_of};
use nt_types::abi::BitmapInfoHeader;

use crate::block::taken;
use crate::ctl::*;
use crate::data::{Bytes, File};
use crate::imports::{self as im, HeapBlock};

/// "SysAnimate32".
const CLASS: &[u16] = &[83, 121, 115, 65, 110, 105, 109, 97, 116, 101, 51, 50, 0];
/// "AVI", the resources' type.
const AVI: [u16; 4] = [65, 86, 73, 0];

const ACM_OPENA: u32 = 0x464;
const ACM_PLAY: u32 = 0x465;
const ACM_STOP: u32 = 0x466;
const ACM_OPENW: u32 = 0x467;
const ACM_ISPLAYING: u32 = 0x468;
const ACN_START: u16 = 1;
const ACN_STOP: u16 = 2;
const WM_CTLCOLORSTATIC: u32 = 0x138;
const GWLP_HINSTANCE: i32 = -6;
const SRCCOPY: u32 = 0x00CC_0020;
const TIMER: u32 = 1;
/// A file larger than this is no clip.
const MAX_FILE: u64 = 64 << 20;
/// `repeat` for no end.
const FOR_EVER: u32 = u32::MAX;

nt_types::abi_struct! {
    #[layout(size = 88, no_padding)]
    /// The control's block, as the progress bar's.
    #[repr(C)]
    pub(crate) struct Animation {
        common: ControlCommon = 0,
        /// The AVI file: a resource's bytes, or the heap block `file`.
        data: Slot<GuestPtr<u8>> = 32,
        size: Slot<usize> = 40,
        file: Slot<GuestPtr<u8>> = 48,
        /// The frame on show, a byte a pixel (`Clip::pixels`): a heap block.
        frame: Slot<GuestPtr<u8>> = 56,
        /// Which frame that is, and ACM_PLAY's range.
        current: u32 = 64,
        from: u32 = 68,
        to: u32 = 72,
        /// The times still to play, this one included; 0: stopped.
        repeat: u32 = 76,
        /// The transparent colour, the first frame's first pixel.
        key: Slot<u8> = 80,
    }
}

impl Ctl<Animation> {
    /// The open clip and its file's bytes.
    fn clip<'a>(self) -> Option<(Clip, &'a [u8])> {
        let data = get!(self, Animation.data);
        if data.is_null() {
            return None;
        }
        let d = ptr::bytes(data.addr(), get!(self, Animation.size));
        Some((Clip::parse(d)?, d))
    }

    /// Draw frame `n` over the one on show.
    fn draw(self, n: u32) {
        let Some((c, d)) = self.clip() else { return };
        let frame = get!(self, Animation.frame);
        c.draw(d, n, |i, colour| frame.add(i).write(colour));
        set!(self, Animation.current, n);
    }

    /// Show frame `n`: every frame before it first when it is not the next.
    fn show(self, n: u32) {
        let now = get!(self, Animation.current);
        if n != now {
            (if n > now { now + 1 } else { 0 }..=n).for_each(|i| self.draw(i));
        }
    }

    fn close(self) -> Alive {
        self.stop()?;
        drop(taken(field!(self.block, Animation.file)));
        drop(taken(field!(self.block, Animation.frame)));
        set!(self, Animation.data, GuestPtr::null());
        set!(self, Animation.size, 0);
        Ok(())
    }

    /// ACM_OPEN: the clip `name` (a resource's name or number, else a file) of
    /// `module`, the control's instance when NULL; NULL only closes. TRUE when
    /// the clip is open (0 for closing, as Learn says "returns FALSE
    /// otherwise").
    fn open(self, module: HModule, name: GuestPtr<u16>) -> Alive<bool> {
        self.close()?;
        if name.is_null() {
            self.redraw();
            return Ok(false);
        }
        let module = if module.is_null() {
            HModule::from_wide(im::GetWindowLongPtrW(self.window, GWLP_HINSTANCE))
        } else {
            module
        };
        let bytes = if let Some(res) = Bytes::resource(module, name, start_of(&AVI)) {
            res
        } else {
            let file = if name.addr() >> 16 != 0 { File::read(name, 1..=MAX_FILE).ok() } else { None };
            let Some(file) = file else { return Ok(false) };
            let bytes = file.bytes();
            // The block's until `close`.
            set!(self, Animation.file, GuestPtr::new(file.into_block().into_raw()));
            bytes
        };
        set!(self, Animation.data, bytes.at);
        set!(self, Animation.size, bytes.len as usize);
        let Some((c, _)) = self.clip() else {
            crate::log(&[b"comctl32: an animation control was given a clip that is not silent 8-bit AVI (D1196)"]);
            self.close()?;
            return Ok(false);
        };
        let Some(frame) = HeapBlock::new_zeroed(c.pixels() as u64) else {
            self.close()?;
            return Ok(false);
        };
        let frame = GuestPtr::<u8>::new(frame.into_raw());
        set!(self, Animation.frame, frame);
        self.draw(0);
        set!(self, Animation.key, frame.read());
        let style = self.style();
        if style & an::ACS_CENTER == 0 {
            // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE
            self.place(Hwnd::NULL, Rect { l: 0, t: 0, r: c.width as i32, b: c.height as i32 }, 0x16);
            self.alive()?;
        }
        self.redraw();
        if style & an::ACS_AUTOPLAY != 0 {
            self.play(FOR_EVER, 0, u16::MAX)?;
        }
        Ok(true)
    }

    /// WM_COMMAND with `code` to the parent.
    fn tell(self, code: u16) -> Alive {
        self.command(code)?;
        self.alive()
    }

    fn play(self, repeat: u32, from: u16, to: u16) -> Alive<bool> {
        let Some((c, _)) = self.clip() else { return Ok(false) };
        let Some((from, to)) = an::range(c.frames, from, to) else { return Ok(false) };
        self.show(from);
        self.redraw_over();
        // One frame, or no times, only shows it.
        if repeat == 0 || from == to {
            return Ok(true);
        }
        set!(self, Animation.from, from);
        set!(self, Animation.to, to);
        set!(self, Animation.repeat, repeat);
        self.set_timer(TIMER, c.interval);
        self.tell(ACN_START)?;
        Ok(true)
    }

    fn stop(self) -> Alive {
        if field!(self.block, Animation.repeat).swap(0) != 0 {
            self.kill_timer(TIMER);
            self.tell(ACN_STOP)?;
        }
        Ok(())
    }

    /// The timer: the next frame.
    fn step(self) -> Alive {
        let left = get!(self, Animation.repeat);
        if left == 0 {
            return Ok(());
        }
        let now = get!(self, Animation.current);
        if now < get!(self, Animation.to) {
            self.show(now + 1);
        } else if left == 1 {
            return self.stop();
        } else {
            if left != FOR_EVER {
                set!(self, Animation.repeat, left - 1);
            }
            self.show(get!(self, Animation.from));
        }
        self.redraw_over();
        Ok(())
    }

    /// The parent's WM_CTLCOLORSTATIC brush under the clip, the clip over it:
    /// all of it, or with ACS_TRANSPARENT all but the key colour.
    fn paint(self, dc: HDc) -> Alive {
        let r = self.client();
        let brush =
            self.forward(Message::new(WM_CTLCOLORSTATIC, WParam::number(dc.wide()), LParam::window(self.window)))?;
        self.alive()?;
        let brush = match HBrush::from_wide(brush.wide()) {
            HBrush::NULL => im::GetSysColorBrush(COLOR_BTNFACE),
            brush => brush,
        };
        let Some((c, d)) = self.clip() else {
            dc.fill_with(r, brush);
            return Ok(());
        };
        let (w, height) = (c.width as i32, c.height as i32);
        let style = self.style();
        let (x, y) = if style & an::ACS_CENTER != 0 { ((r.r - w) / 2, (r.b - height) / 2) } else { (0, 0) };
        // Around the clip.
        for part in [
            Rect { b: y, ..r },
            Rect { t: y + height, ..r },
            Rect { t: y, b: y + height, r: x, ..r },
            Rect { t: y, b: y + height, l: x + w, ..r },
        ] {
            if part.l < part.r && part.t < part.b {
                dc.fill_with(part, brush);
            }
        }
        // 32 bits a pixel, the top row first.
        let mut info = BitmapInfoHeader {
            size: size_of::<BitmapInfoHeader>() as u32,
            width: w,
            height: -height,
            planes: 1,
            bit_count: 32,
            ..BitmapInfoHeader::default()
        };
        let mut bits = GuestPtr::<u8>::null();
        let info = GuestPtr::of(&mut info).cast();
        let bitmap = Own::new(im::CreateDIBSection(dc, info, 0, GuestPtr::of(&mut bits), Handle::NULL, 0));
        let Some(memory) = MemoryDc::like(dc).checked().filter(|_| !bitmap.get().is_null()) else { return Ok(()) };
        let _bitmap = memory.select(bitmap.get());
        let transparent = style & an::ACS_TRANSPARENT != 0;
        if transparent {
            memory.fill_with(Rect { l: 0, t: 0, r: w, b: height }, brush);
        }
        let key = get!(self, Animation.key);
        let to = bits.cast::<u32>();
        for (i, &p) in ptr::bytes(get!(self, Animation.frame).addr(), c.pixels()).iter().enumerate() {
            if !transparent || p != key {
                to.add(i).write(c.colour(d, p));
            }
        }
        im::BitBlt(dc, x, y, w, height, *memory, 0, 0, SRCCOPY);
        Ok(())
    }
}

impl Control for Animation {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0x3;

    fn message(c: Ctl<Animation>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        let name = lp.ptr::<u16>();
        Ok(match m.id {
            WM_PAINT | WM_PRINTCLIENT => return c.painted(wp, |dc| c.paint(dc)),
            // Painting covers the whole client area.
            WM_ERASEBKGND => LResult::TRUE,
            WM_NCHITTEST => LResult::signed(-1),
            WM_TIMER if wp == WParam::number(TIMER.into()) => {
                c.step()?;
                LResult::ZERO
            }
            ACM_OPENA if name.addr() >> 16 != 0 => {
                let wide = Text::given(name, true);
                (!wide.chars().is_null() && c.open(HModule::from_wide(wp.wide()), wide.chars().ptr())?).into()
            }
            ACM_OPENA | ACM_OPENW => c.open(HModule::from_wide(wp.wide()), name)?.into(),
            ACM_PLAY => c.play(wp.uint(), lp.low(), lp.high())?.into(),
            ACM_STOP => {
                c.stop()?;
                LResult::TRUE
            }
            ACM_ISPLAYING => (get!(c, Animation.repeat) != 0).into(),
            WM_DESTROY => {
                c.close()?;
                LResult::ZERO
            }
            _ => c.default(m),
        })
    }
}
