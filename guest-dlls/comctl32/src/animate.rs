//! `SysAnimate32` (D1196): ACM_OPEN, ACM_PLAY and ACM_STOP over
//! `controls::animate`'s clips, a resource of type AVI or a file. The
//! frames change on a timer; Windows without ACS_TIMER uses a thread, which
//! a program sees only as drawing between its own messages.

use crate::ctl::{self, *};
use crate::imports::{self as im, HeapBlock};
use controls::animate::{self as an, Clip};
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::{Ptr, SPtr};

/// "SysAnimate32".
const CLASS: [u16; 13] = [83, 121, 115, 65, 110, 105, 109, 97, 116, 101, 51, 50, 0];
/// "AVI", the resources' type.
const AVI: [u16; 4] = [65, 86, 73, 0];

const ACM_OPENA: u32 = 0x464;
const ACM_PLAY: u32 = 0x465;
const ACM_STOP: u32 = 0x466;
const ACM_OPENW: u32 = 0x467;
const ACM_ISPLAYING: u32 = 0x468;
const ACN_START: u64 = 1;
const ACN_STOP: u64 = 2;
const WM_CTLCOLORSTATIC: u32 = 0x138;
const GWLP_HINSTANCE: i32 = -6;
const SRCCOPY: u32 = 0x00CC_0020;
const TIMER: u64 = 1;
/// A file larger than this is no clip.
const MAX_FILE: u64 = 64 << 20;
/// `repeat` for no end.
const FOR_EVER: u32 = u32::MAX;

nt_types::abi_struct! {
    #[layout(size = 88, no_padding)]
    /// The control's block, as the progress bar's.
    #[repr(C)]
    struct Anim {
        common: ControlCommon = 0,
        /// The AVI file: a resource's bytes, or the heap block `file`.
        data: u64 = 32,
        size: u64 = 40,
        file: u64 = 48,
        /// The frame on show, a byte a pixel (`Clip::pixels`): a heap block.
        frame: u64 = 56,
        /// Which frame that is, and ACM_PLAY's range.
        current: u32 = 64,
        from: u32 = 68,
        to: u32 = 72,
        /// The times still to play, this one included; 0: stopped.
        repeat: u32 = 76,
        /// The transparent colour, the first frame's first pixel.
        key: u64 = 80,
    }
}

type Block = GuestPtr<Anim>;

/// The open clip and its file's bytes.
fn clip<'a>(b: Block) -> Option<(Clip, &'a [u8])> {
    let (data, size) = (field!(b, Anim.data).read(), field!(b, Anim.size).read());
    if data == 0 {
        return None;
    }
    let d = ptr::bytes(data, size as usize);
    Some((Clip::parse(d)?, d))
}

/// Draw frame `n` over the one on show.
fn draw(b: Block, n: u32) {
    let Some((c, d)) = clip(b) else { return };
    let frame = GuestPtr::<u8>::new(field!(b, Anim.frame).read());
    c.draw(d, n, |i, colour| frame.add(i).write(colour));
    field!(b, Anim.current).write(n);
}

/// Show frame `n`: every frame before it first when it is not the next.
fn show(b: Block, n: u32) {
    let now = field!(b, Anim.current).read();
    if n != now {
        for i in if n > now { now + 1 } else { 0 }..=n {
            draw(b, i);
        }
    }
}

fn close(h: u64, b: Block) {
    stop(h, b);
    drop(HeapBlock::from_raw(field!(b, Anim.file).read()));
    drop(HeapBlock::from_raw(field!(b, Anim.frame).read()));
    for f in [field!(b, Anim.data), field!(b, Anim.size), field!(b, Anim.file), field!(b, Anim.frame)] {
        f.write(0);
    }
}

/// The whole file `name`, on the heap, and its size.
fn read_file(name: u64) -> Option<(HeapBlock, u64)> {
    const GENERIC_READ: u32 = 0x8000_0000;
    let f = im::CreateFileW(name, GENERIC_READ, 1, 0, 3, 0, 0);
    if f == u64::MAX {
        return None;
    }
    let mut size = 0u64;
    let mut out = None;
    if im::GetFileSizeEx(f, ptr::addr_of(&mut size)) != 0
        && (1..=MAX_FILE).contains(&size)
        && let Some(block) = HeapBlock::new_zeroed(size)
    {
        let mut read = 0u32;
        if im::ReadFile(f, block.addr(), size as u32, ptr::addr_of(&mut read), 0) != 0 && u64::from(read) == size {
            out = Some((block, size));
        }
    }
    im::CloseHandle(f);
    out
}

/// ACM_OPEN: the clip `name` (a resource's name or number, else a file) of
/// `module`, the control's instance when 0; NULL only closes. TRUE when the
/// clip is open (0 for closing, as Learn says "returns FALSE otherwise").
fn open(h: u64, b: Block, module: u64, name: u64) -> bool {
    close(h, b);
    if name == 0 {
        ctl::redraw(h);
        return false;
    }
    let module = if module != 0 { module } else { im::GetWindowLongPtrW(h, GWLP_HINSTANCE) };
    let res = im::FindResourceW(module, name, AVI.as_ptr() as u64);
    let (data, size, file) = if res != 0 {
        (im::LockResource(im::LoadResource(module, res)), u64::from(im::SizeofResource(module, res)), 0)
    } else if name >> 16 != 0 {
        let Some((block, size)) = read_file(name) else { return false };
        let at = block.into_raw();
        (at, size, at)
    } else {
        return false;
    };
    field!(b, Anim.data).write(data);
    field!(b, Anim.size).write(size);
    field!(b, Anim.file).write(file);
    let Some((c, _)) = clip(b) else {
        crate::log(&[b"comctl32: an animation control was given a clip that is not silent 8-bit AVI (D1196)"]);
        close(h, b);
        return false;
    };
    let Some(frame) = HeapBlock::new_zeroed(c.pixels() as u64) else {
        close(h, b);
        return false;
    };
    field!(b, Anim.frame).write(frame.into_raw());
    draw(b, 0);
    field!(b, Anim.key).write(u64::from(ptr::read_u8(field!(b, Anim.frame).read())));
    let style = ctl::style(h);
    if style & an::ACS_CENTER == 0 {
        // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE
        im::SetWindowPos(h, 0, 0, 0, c.width as i32, c.height as i32, 0x16);
    }
    ctl::redraw(h);
    if style & an::ACS_AUTOPLAY != 0 {
        play(h, b, FOR_EVER, 0, u16::MAX);
    }
    true
}

fn tell(h: u64, b: Block, code: u64) {
    let parent = ctl::common(b.addr(), cc::parent);
    if parent != 0 {
        let id = u64::from(im::GetDlgCtrlID(h) as u16);
        im::SendMessageW(parent, WM_COMMAND, id | code << 16, h);
    }
}

fn play(h: u64, b: Block, repeat: u32, from: u16, to: u16) -> bool {
    let Some((c, _)) = clip(b) else { return false };
    let Some((from, to)) = an::range(c.frames, from, to) else { return false };
    show(b, from);
    im::InvalidateRect(h, 0, 0);
    // One frame, or no times, only shows it.
    if repeat == 0 || from == to {
        return true;
    }
    field!(b, Anim.from).write(from);
    field!(b, Anim.to).write(to);
    field!(b, Anim.repeat).write(repeat);
    im::SetTimer(h, TIMER, c.interval, 0);
    tell(h, b, ACN_START);
    true
}

fn stop(h: u64, b: Block) {
    if field!(b, Anim.repeat).read() != 0 {
        field!(b, Anim.repeat).write(0);
        im::KillTimer(h, TIMER);
        tell(h, b, ACN_STOP);
    }
}

fn step(h: u64, b: Block) {
    let left = field!(b, Anim.repeat).read();
    if left == 0 {
        return;
    }
    let now = field!(b, Anim.current).read();
    if now < field!(b, Anim.to).read() {
        show(b, now + 1);
    } else if left == 1 {
        return stop(h, b);
    } else {
        if left != FOR_EVER {
            field!(b, Anim.repeat).write(left - 1);
        }
        show(b, field!(b, Anim.from).read());
    }
    im::InvalidateRect(h, 0, 0);
}

/// The parent's WM_CTLCOLORSTATIC brush under the clip, the clip over it:
/// all of it, or with ACS_TRANSPARENT all but the key colour.
fn paint(h: u64, b: Block, hdc: u64) {
    let r = ctl::client(h);
    let parent = ctl::common(b.addr(), cc::parent);
    let brush = match if parent != 0 { im::SendMessageW(parent, WM_CTLCOLORSTATIC, hdc, h) } else { 0 } {
        0 => im::GetSysColorBrush(COLOR_BTNFACE),
        brush => brush,
    };
    let fill = |hdc: u64, r: Rect| {
        let mut a = ctl::arr(r);
        im::FillRect(hdc, ptr::addr_of(&mut a), brush);
    };
    let Some((c, d)) = clip(b) else { return fill(hdc, r) };
    let (w, height) = (c.width as i32, c.height as i32);
    let style = ctl::style(h);
    let (x, y) = if style & an::ACS_CENTER != 0 { ((r.r - w) / 2, (r.b - height) / 2) } else { (0, 0) };
    // Around the clip.
    for part in [
        Rect { b: y, ..r },
        Rect { t: y + height, ..r },
        Rect { t: y, b: y + height, r: x, ..r },
        Rect { t: y, b: y + height, l: x + w, ..r },
    ] {
        if part.l < part.r && part.t < part.b {
            fill(hdc, part);
        }
    }
    // BITMAPINFOHEADER: 32 bits a pixel, the top row first.
    let mut info = [40u32, c.width, (-height) as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0, 0];
    let mut bits = 0u64;
    let bitmap = im::CreateDIBSection(hdc, ptr::addr_of(&mut info), 0, ptr::addr_of(&mut bits), 0, 0);
    let mem = im::CreateCompatibleDC(hdc);
    if bitmap != 0 && mem != 0 {
        let old = im::SelectObject(mem, bitmap);
        let transparent = style & an::ACS_TRANSPARENT != 0;
        if transparent {
            fill(mem, Rect { l: 0, t: 0, r: w, b: height });
        }
        let key = field!(b, Anim.key).read() as u8;
        let to = GuestPtr::<u32>::new(bits);
        for (i, &p) in ptr::bytes(field!(b, Anim.frame).read(), c.pixels()).iter().enumerate() {
            if !transparent || p != key {
                to.add(i).write(c.colour(d, p));
            }
        }
        im::BitBlt(hdc, x, y, w, height, mem, 0, 0, SRCCOPY);
        im::SelectObject(mem, old);
    }
    im::DeleteDC(mem);
    im::DeleteObject(bitmap);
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
        if !ctl::create_block(h, lp, (size_of::<Anim>() / 8) as u64) {
            return 0;
        }
        return im::DefWindowProcW(h, m, wp, lp);
    }
    let b = Block::new(ctl::block(h));
    if b.is_null() {
        return im::DefWindowProcW(h, m, wp, lp);
    }
    // A name comes zero-extended.
    let name = nt_types::wide(nt_types::narrow(lp));
    match m {
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        // Painting covers the whole client area.
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => u64::MAX,
        WM_TIMER if wp == TIMER => {
            step(h, b);
            0
        }
        ACM_OPENW => u64::from(open(h, b, wp, name)),
        ACM_OPENA if name >> 16 == 0 => u64::from(open(h, b, wp, name)),
        ACM_OPENA => {
            let wide = ctl::dup(name, true);
            let ok = wide != 0 && open(h, b, wp, wide);
            ctl::free_text(wide);
            u64::from(ok)
        }
        ACM_PLAY => u64::from(play(h, b, wp as u32, lp as u16, (lp >> 16) as u16)),
        ACM_STOP => {
            stop(h, b);
            1
        }
        ACM_ISPLAYING => u64::from(field!(b, Anim.repeat).read() != 0),
        WM_DESTROY => {
            close(h, b);
            0
        }
        _ => ctl::default(h, m, wp, lp),
    }
}
