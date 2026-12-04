//! The `HDROP` functions and `DragAcceptFiles` (D435). An `HDROP` is a
//! global memory handle holding a `DROPFILES` block (`shell::drop`); the
//! names are read in place, bounded by the block's size.

use guest_common::field;
use guest_common::ptr::{GuestPtr, read_u8, read_u16, read_u32, write_u16};
use nt_types::abi::Point;
use shell::drop as df;

use crate::imports::{self as k, GlobalBlock, LocalBlock};

const CP_ACP: u32 = 0;
const GWL_EXSTYLE: i32 = -20;
const WS_EX_ACCEPTFILES: u64 = 0x10;
/// `DragQueryFileW`'s index for the count.
const COUNT: u32 = 0xFFFF_FFFF;

/// The locked block of `h`, its size, and where its names start with their
/// unit size and count of units; the handle is unlocked on drop.
struct Locked {
    h: u64,
    base: u64,
    names: u64,
    wide: bool,
    units: usize,
}

impl Locked {
    fn new(h: u64) -> Option<Locked> {
        let base = k::GlobalLock(h);
        if base == 0 {
            return None;
        }
        let size = k::GlobalSize(h) as usize;
        let off = read_u32(base + df::P_FILES as u64) as usize;
        let wide = read_u32(base + df::F_WIDE as u64) != 0;
        let unit = if wide { 2 } else { 1 };
        let units = size.saturating_sub(off) / unit;
        Some(Locked { h, base, names: base + off as u64, wide, units })
    }

    fn at(&self) -> impl Fn(usize) -> u16 + '_ {
        move |i| match (i < self.units, self.wide) {
            (false, _) => 0,
            (true, true) => read_u16(self.names + 2 * i as u64),
            (true, false) => u16::from(read_u8(self.names + i as u64)),
        }
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        k::GlobalUnlock(self.h);
    }
}

/// `UINT DragQueryFileW(HDROP hDrop, UINT iFile, LPWSTR lpszFile, UINT cch)`:
/// 0xFFFFFFFF counts the names; with a NULL buffer, a name's length in
/// characters; else the characters copied (at most `cch` - 1) before the
/// NUL. ANSI names (`fWide` 0) are converted through the ANSI code page.
/// An index past the list, or a handle that does not lock, gives 0.
#[unsafe(no_mangle)]
pub extern "system" fn DragQueryFileW(h: u64, index: u32, buf: u64, cch: u32) -> u32 {
    let Some(l) = Locked::new(h) else { return 0 };
    if index == COUNT {
        return df::count(l.at());
    }
    let Some((start, len)) = df::name(l.at(), index) else { return 0 };
    if l.wide {
        if buf == 0 {
            return len as u32;
        }
        let n = df::copied(len, cch);
        guest_common::ptr::copy(buf, l.names + 2 * start as u64, 2 * n as u64);
        if cch != 0 {
            write_u16(buf + 2 * n as u64, 0);
        }
        return n as u32;
    }
    let src = l.names + start as u64;
    let wlen = k::MultiByteToWideChar(CP_ACP, 0, src, len as i32, 0, 0).max(0) as usize;
    if buf == 0 {
        return wlen as u32;
    }
    let n = df::copied(wlen, cch);
    if cch == 0 {
        return 0;
    }
    if n != 0 {
        let Some(tmp) = LocalBlock::new(2 * wlen as u64) else { return 0 };
        k::MultiByteToWideChar(CP_ACP, 0, src, len as i32, tmp.addr(), wlen as i32);
        guest_common::ptr::copy(buf, tmp.addr(), 2 * n as u64);
    }
    write_u16(buf + 2 * n as u64, 0);
    n as u32
}

/// `BOOL DragQueryPoint(HDROP hDrop, POINT *ppt)`: the drop point, and
/// TRUE when it was in the client area (`fNC` 0).
#[unsafe(no_mangle)]
pub extern "system" fn DragQueryPoint(h: u64, pt: u64) -> u32 {
    let Some(l) = Locked::new(h) else { return 0 };
    let pt = GuestPtr::<Point>::new(pt);
    field!(pt, Point.x).write(read_u32(l.base + df::PT_X as u64) as i32);
    field!(pt, Point.y).write(read_u32(l.base + df::PT_Y as u64) as i32);
    u32::from(read_u32(l.base + df::F_NC as u64) == 0)
}

/// `void DragFinish(HDROP hDrop)`: frees the handle.
#[unsafe(no_mangle)]
pub extern "system" fn DragFinish(h: u64) {
    // The HDROP the window's WM_DROPFILES handed the program.
    drop(GlobalBlock::from_raw(h));
}

/// `void DragAcceptFiles(HWND hWnd, BOOL fAccept)`: sets or clears the
/// window's WS_EX_ACCEPTFILES; nothing for a window that does not exist.
#[unsafe(no_mangle)]
pub extern "system" fn DragAcceptFiles(hwnd: u64, accept: u32) {
    if k::IsWindow(hwnd) == 0 {
        return;
    }
    let ex = k::GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let new = if accept != 0 { ex | WS_EX_ACCEPTFILES } else { ex & !WS_EX_ACCEPTFILES };
    k::SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
}
