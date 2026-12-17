//! The `HDROP` functions and `DragAcceptFiles` (D435). An `HDROP` is a
//! global memory handle holding a `DROPFILES` block (`DropFiles`, the names
//! as `shell::drop` lists them); the names are read in place, bounded by
//! the block's size.

use guest_common::field;
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::abi::{DropFiles, Point};
use shell::drop as df;

use crate::imports::{self as k, GlobalBlock, LocalBlock};
use nt_types::{Ptr, SPtr};

const CP_ACP: u32 = 0;
const GWL_EXSTYLE: i32 = -20;
const WS_EX_ACCEPTFILES: u64 = 0x10;
/// `DragQueryFileW`'s index for the count.
const COUNT: u32 = 0xFFFF_FFFF;

/// The locked block of `h`, its size, and where its names start with their
/// unit size and count of units; the handle is unlocked on drop.
struct Locked {
    h: u64,
    header: GuestPtr<DropFiles>,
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
        let header = GuestPtr::<DropFiles>::new(base);
        let off = field!(header, DropFiles.files).read() as usize;
        let wide = field!(header, DropFiles.wide).read() != 0;
        let unit = if wide { 2 } else { 1 };
        let units = size.saturating_sub(off) / unit;
        Some(Locked { h, header, names: base + off as u64, wide, units })
    }

    fn at(&self) -> impl Fn(usize) -> u16 + '_ {
        let wide = GuestSlice::<u16>::new(GuestPtr::new(self.names), self.units);
        let ansi = GuestSlice::<u8>::new(GuestPtr::new(self.names), self.units);
        move |i| match (i < self.units, self.wide) {
            (false, _) => 0,
            (true, true) => wide.get(i),
            (true, false) => u16::from(ansi.get(i)),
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
pub extern "system" fn DragQueryFileW(h: SPtr, index: u32, buf: Ptr, cch: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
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
            GuestPtr::<u16>::new(buf).add(n).write(0);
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
    GuestPtr::<u16>::new(buf).add(n).write(0);
    n as u32
}

/// `BOOL DragQueryPoint(HDROP hDrop, POINT *ppt)`: the drop point, and
/// TRUE when it was in the client area (`fNC` 0).
#[unsafe(no_mangle)]
pub extern "system" fn DragQueryPoint(h: SPtr, pt: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let pt = nt_types::wide(pt);
    let Some(l) = Locked::new(h) else { return 0 };
    let pt = GuestPtr::<Point>::new(pt);
    let from = field!(l.header, DropFiles.pt);
    field!(pt, Point.x).write(field!(from, Point.x).read());
    field!(pt, Point.y).write(field!(from, Point.y).read());
    u32::from(field!(l.header, DropFiles.nc).read() == 0)
}

/// `void DragFinish(HDROP hDrop)`: frees the handle.
#[unsafe(no_mangle)]
pub extern "system" fn DragFinish(h: SPtr) {
    let h = nt_types::wide_s(h);
    // The HDROP the window's WM_DROPFILES handed the program.
    drop(GlobalBlock::from_raw(h));
}

/// `void DragAcceptFiles(HWND hWnd, BOOL fAccept)`: sets or clears the
/// window's WS_EX_ACCEPTFILES; nothing for a window that does not exist.
#[unsafe(no_mangle)]
pub extern "system" fn DragAcceptFiles(hwnd: SPtr, accept: u32) {
    let hwnd = nt_types::wide_s(hwnd);
    if k::IsWindow(hwnd) == 0 {
        return;
    }
    let ex = k::GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let new = if accept != 0 { ex | WS_EX_ACCEPTFILES } else { ex & !WS_EX_ACCEPTFILES };
    k::SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
}
