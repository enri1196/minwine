//! The core of user32 with the numbers it had before D1499, for the files whose turn to
//! get types is still to come: each function here changes numbers to types and back, and
//! does nothing else. It goes with the last of those files.

use nt_types::abi::CreateStructW;
use nt_types::window::send as sf;
use nt_types::{Ptr, SPtr};

use crate::handle::{HBrush, HDc, HMenu, HModule, HRgn, Hwnd};
use crate::message::{Charset, LParam, LResult, Message, WParam};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::send::How;
use crate::window::Window;

pub(crate) mod imports;

// The files still to come, and what is the same for both.
pub(crate) use crate::bridge::call_e;
pub(crate) use crate::longs::ptr_width;
pub(crate) use crate::queue::{GetMessageTime, PostQuitMessage};
pub(crate) use crate::{
    caption, clipboard, combo, controls, cursor, dde, ddeconv, ddeml, desktop, devnotify, dialog, dirlist, draw,
    drawstate, edit, focus, geometry, iconfile, keyboard, listbox, mask, mdi, menu, mouse, msgbox, pointer, ptr, rect,
    scroll, settings, shape, station, tabbed, text,
};

fn hwnd(h: u64) -> Hwnd {
    Hwnd::from_wide(h)
}

fn set_of(ansi: bool) -> Charset {
    Charset::of(ansi)
}

/// An answer as these files have it: on x86 without its sign.
fn number(l: LResult) -> u64 {
    nt_types::wide(nt_types::narrow(l.wide()))
}

fn message(h: u64, m: u32, wp: u64, lp: u64) -> Message {
    Message::new(hwnd(h), m, WParam::number(wp), LParam::number(lp))
}

/// One bridge call; an error becomes the thread's last error.
pub(crate) fn call(operation: u32, args: &[u64]) -> u64 {
    crate::bridge::ask_slots(operation, args).told()
}

pub(crate) fn style_of(h: u64, index: i32) -> u32 {
    hwnd(h).long(index)
}

/// Send a message: the value, or `None` with the last error set.
#[allow(clippy::too_many_arguments)]
pub(crate) fn send(
    h: u64,
    m: u32,
    wp: u64,
    lp: u64,
    kind: u64,
    smto: u32,
    timeout: u32,
    cb: u64,
    data: u64,
    ansi: bool,
) -> Option<u64> {
    let how = match kind {
        sf::SYNC => How::Sync,
        sf::TIMEOUT => How::Timeout { flags: smto, ms: timeout },
        sf::NOTIFY => How::Notify,
        _ => How::Callback { f: ptr::FnPtr::new(cb), data: WParam::number(data) },
    };
    crate::send::send(message(h, m, wp, lp), how, set_of(ansi)).map(number)
}

pub(crate) fn notify(h: u64, m: u32, wp: u64, lp: u64) -> Option<u64> {
    crate::send::notify(message(h, m, wp, lp)).map(number)
}

pub(crate) fn kernel_send(h: u64, m: u32, wp: u64, lp: u64) {
    crate::send::kernel_send(message(h, m, wp, lp));
}

/// The direct children or owned windows of `h` (a snapshot): the block they are in.
pub(crate) fn listed(h: u64, selector: u64) -> Option<(imports::HeapBlock, GuestSlice<u64>)> {
    let n = call_e(nt_types::window::RELATION, &[h, selector, 0, 0]).0;
    let b = proc::buf(8 * n.max(1))?;
    let m = call_e(nt_types::window::RELATION, &[h, selector, b.addr(), n]).0.min(n);
    let list = GuestSlice::new(GuestPtr::new(b.addr()), m as usize);
    Some((b, list))
}

// The exports, as these files call them.

pub(crate) fn SendMessageW(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    number(crate::send::SendMessageW(Hwnd::new(h), m, WParam::number(nt_types::wide(wp)), LParam::new(lp)))
}

pub(crate) fn SendMessageA(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    number(crate::send::SendMessageA(Hwnd::new(h), m, WParam::number(nt_types::wide(wp)), LParam::new(lp)))
}

pub(crate) fn PostMessageW(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u32 {
    crate::queue::PostMessageW(Hwnd::new(h), m, WParam::number(nt_types::wide(wp)), LParam::new(lp))
}

pub(crate) fn PostMessageA(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u32 {
    crate::queue::PostMessageA(Hwnd::new(h), m, WParam::number(nt_types::wide(wp)), LParam::new(lp))
}

pub(crate) fn SendNotifyMessageW(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u32 {
    crate::send::SendNotifyMessageW(Hwnd::new(h), m, WParam::number(nt_types::wide(wp)), LParam::new(lp))
}

pub(crate) fn SendNotifyMessageA(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u32 {
    crate::send::SendNotifyMessageA(Hwnd::new(h), m, WParam::number(nt_types::wide(wp)), LParam::new(lp))
}

pub(crate) fn SendMessageTimeoutW(h: SPtr, m: u32, wp: Ptr, lp: SPtr, flags: u32, ms: u32, result: Ptr) -> u64 {
    let (wp, lp, result) = (WParam::number(nt_types::wide(wp)), LParam::new(lp), GuestPtr::new(nt_types::wide(result)));
    number(crate::send::SendMessageTimeoutW(Hwnd::new(h), m, wp, lp, flags, ms, result))
}

pub(crate) fn SendMessageTimeoutA(h: SPtr, m: u32, wp: Ptr, lp: SPtr, flags: u32, ms: u32, result: Ptr) -> u64 {
    let (wp, lp, result) = (WParam::number(nt_types::wide(wp)), LParam::new(lp), GuestPtr::new(nt_types::wide(result)));
    number(crate::send::SendMessageTimeoutA(Hwnd::new(h), m, wp, lp, flags, ms, result))
}

pub(crate) fn InSendMessage() -> u32 {
    crate::send::InSendMessage()
}

pub(crate) fn PeekMessageW(msg: Ptr, h: SPtr, min: u32, max: u32, flags: u32) -> u32 {
    crate::queue::PeekMessageW(GuestPtr::new(nt_types::wide(msg)), Hwnd::new(h), min, max, flags)
}

pub(crate) fn GetMessageW(msg: Ptr, h: SPtr, min: u32, max: u32) -> i32 {
    crate::queue::GetMessageW(GuestPtr::new(nt_types::wide(msg)), Hwnd::new(h), min, max)
}

pub(crate) fn TranslateMessage(msg: Ptr) -> u32 {
    crate::queue::TranslateMessage(GuestPtr::new(nt_types::wide(msg)))
}

pub(crate) fn DispatchMessageW(msg: Ptr) -> u64 {
    number(crate::queue::DispatchMessageW(GuestPtr::new(nt_types::wide(msg))))
}

pub(crate) fn MsgWaitForMultipleObjectsEx(count: u32, handles: Ptr, ms: u32, mask: u32, flags: u32) -> u32 {
    crate::queue::MsgWaitForMultipleObjectsEx(count, GuestPtr::new(nt_types::wide(handles)), ms, mask, flags)
}

pub(crate) fn MsgWaitForMultipleObjects(count: u32, handles: Ptr, all: u32, ms: u32, mask: u32) -> u32 {
    crate::queue::MsgWaitForMultipleObjects(count, GuestPtr::new(nt_types::wide(handles)), all, ms, mask)
}

pub(crate) fn DefWindowProcW(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    number(crate::default::DefWindowProcW(Hwnd::new(h), m, WParam::number(nt_types::wide(wp)), LParam::new(lp)))
}

pub(crate) fn DefWindowProcA(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    number(crate::default::DefWindowProcA(Hwnd::new(h), m, WParam::number(nt_types::wide(wp)), LParam::new(lp)))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn CreateWindowExW(
    ex_style: u32,
    class: Ptr,
    title: Ptr,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: SPtr,
    menu: SPtr,
    instance: Ptr,
    param: Ptr,
) -> u64 {
    crate::create::CreateWindowExW(
        ex_style,
        GuestPtr::new(nt_types::wide(class)),
        GuestPtr::new(nt_types::wide(title)),
        style,
        x,
        y,
        width,
        height,
        Hwnd::new(parent),
        HMenu::from_wide(nt_types::wide_s(menu)),
        HModule::from_wide(nt_types::wide(instance)),
        GuestPtr::new(nt_types::wide(param)),
    )
    .wide()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn create_struct(
    ex_style: u32,
    class: u64,
    title: u64,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: u64,
    menu: u64,
    instance: u64,
    param: u64,
) -> CreateStructW {
    CreateStructW {
        create_params: nt_types::narrow(param),
        instance: nt_types::narrow(instance),
        menu: nt_types::narrow(menu),
        hwnd_parent: nt_types::narrow(parent),
        cy: height,
        cx: width,
        y,
        x,
        style: style as i32,
        name: nt_types::narrow(title),
        class: nt_types::narrow(class),
        ex_style,
        ..CreateStructW::default()
    }
}

pub(crate) fn create(cs: u64) -> u64 {
    crate::create::create(GuestPtr::<CreateStructW>::new(cs).read()).wide()
}

pub(crate) fn default_proc(h: u64, m: u32, wp: u64, lp: u64, ansi: bool) -> u64 {
    number(crate::default::default_proc(message(h, m, wp, lp), set_of(ansi)))
}

pub(crate) fn erase_now(h: u64) {
    crate::paint::erase_now(hwnd(h));
}

pub(crate) fn DestroyWindow(h: SPtr) -> u32 {
    crate::create::DestroyWindow(Hwnd::new(h))
}

pub(crate) fn ShowWindow(h: SPtr, command: i32) -> u32 {
    crate::default::ShowWindow(Hwnd::new(h), command)
}

pub(crate) fn GetDC(h: SPtr) -> u64 {
    nt_types::wide_s(crate::paint::GetDC(Hwnd::new(h)).raw())
}

pub(crate) fn GetWindowDC(h: SPtr) -> u64 {
    nt_types::wide_s(crate::paint::GetWindowDC(Hwnd::new(h)).raw())
}

pub(crate) fn ReleaseDC(h: SPtr, hdc: SPtr) -> i32 {
    crate::paint::ReleaseDC(Hwnd::new(h), HDc::from_wide(nt_types::wide_s(hdc)))
}

pub(crate) fn BeginPaint(h: SPtr, ps: Ptr) -> u64 {
    nt_types::wide_s(crate::paint::BeginPaint(Hwnd::new(h), GuestPtr::new(nt_types::wide(ps))).raw())
}

pub(crate) fn EndPaint(h: SPtr, ps: Ptr) -> u32 {
    crate::paint::EndPaint(Hwnd::new(h), GuestPtr::new(nt_types::wide(ps)))
}

pub(crate) fn GetClientRect(h: SPtr, rect: Ptr) -> u32 {
    crate::paint::GetClientRect(Hwnd::new(h), GuestPtr::new(nt_types::wide(rect)))
}

pub(crate) fn InvalidateRect(h: SPtr, rect: Ptr, erase: u32) -> u32 {
    crate::paint::InvalidateRect(Hwnd::new(h), GuestPtr::new(nt_types::wide(rect)), erase)
}

pub(crate) fn UpdateWindow(h: SPtr) -> u32 {
    crate::paint::UpdateWindow(Hwnd::new(h))
}

pub(crate) fn RedrawWindow(h: SPtr, rect: Ptr, region: SPtr, flags: u32) -> u32 {
    let region = HRgn::from_wide(nt_types::wide_s(region));
    crate::paint::RedrawWindow(Hwnd::new(h), GuestPtr::new(nt_types::wide(rect)), region, flags)
}

pub(crate) fn GetUpdateRect(h: SPtr, rect: Ptr, erase: u32) -> u32 {
    crate::paint::GetUpdateRect(Hwnd::new(h), GuestPtr::new(nt_types::wide(rect)), erase)
}

pub(crate) fn FillRect(hdc: SPtr, rect: Ptr, brush: SPtr) -> i32 {
    let brush = HBrush::from_wide(nt_types::wide_s(brush));
    crate::paint::FillRect(HDc::from_wide(nt_types::wide_s(hdc)), GuestPtr::new(nt_types::wide(rect)), brush)
}

pub(crate) fn GetWindowLongW(h: SPtr, index: i32) -> u32 {
    crate::longs::GetWindowLongW(Hwnd::new(h), index)
}

pub(crate) fn SetWindowLongW(h: SPtr, index: i32, value: u32) -> u32 {
    crate::longs::SetWindowLongW(Hwnd::new(h), index, value)
}

pub(crate) fn GetWindowLongPtrW(h: u64, index: i32) -> u64 {
    long(h, index, false, 0, ptr_width(index), false)
}

pub(crate) fn SetWindowLongPtrW(h: u64, index: i32, value: u64) -> u64 {
    long(h, index, true, value, ptr_width(index), false)
}

pub(crate) fn GetClassLongPtrW(h: u64, index: i32) -> u64 {
    class_long(h, index, ptr_width(index), false)
}

pub(crate) fn IsWindowUnicode(h: SPtr) -> u32 {
    crate::state::IsWindowUnicode(Hwnd::new(h))
}

/// A window's value at `index`; with `set`, `value` takes its place.
pub(crate) fn long(h: u64, index: i32, set: bool, value: u64, width: u32, ansi: bool) -> u64 {
    if set {
        let value = crate::longs::LongPtr::new(value);
        crate::longs::set_window_long(hwnd(h), index, value, width, set_of(ansi)).wide()
    } else {
        crate::longs::window_long(hwnd(h), index, width, set_of(ansi)).wide()
    }
}

pub(crate) fn class_long(h: u64, index: i32, width: u32, ansi: bool) -> u64 {
    crate::longs::class_long(hwnd(h), index, width, set_of(ansi)).wide()
}

pub(crate) fn SetTimer(h: SPtr, id: Ptr, ms: u32, f: Ptr) -> u64 {
    crate::queue::SetTimer(Hwnd::new(h), WParam::number(nt_types::wide(id)), ms, ptr::FnPtr::new(nt_types::wide(f)))
        .wide()
}

pub(crate) fn KillTimer(h: SPtr, id: Ptr) -> u32 {
    crate::queue::KillTimer(Hwnd::new(h), WParam::number(nt_types::wide(id)))
}

pub(crate) mod proc {
    use super::*;
    use crate::imports::HeapBlock;
    use crate::strings::Text;

    pub(crate) use crate::proc::Guard;
    pub(crate) use crate::strings::{byte_to_w, w_to_byte};

    /// `size` bytes at least, all zero.
    pub(crate) fn buf(size: u64) -> Option<HeapBlock> {
        HeapBlock::new_zeroed(size.max(2))
    }

    /// The ANSI string at `p` in UTF-16.
    pub(crate) fn a_to_w(p: u64) -> Option<HeapBlock> {
        Text::<u16>::from_other(GuestPtr::new(p)).map(Text::into_block)
    }

    /// The UTF-16 string at `p` in ANSI.
    pub(crate) fn w_to_a(p: u64) -> Option<HeapBlock> {
        Text::<u8>::from_other(GuestPtr::new(p)).map(Text::into_block)
    }

    /// A copy of the UTF-16 string at `p`.
    pub(crate) fn w_copy(p: u64) -> Option<HeapBlock> {
        Text::<u16>::of(crate::ptr::wide_str(GuestPtr::new(p))).map(Text::into_block)
    }

    pub(crate) fn char_a_to_w(wp: u64) -> u64 {
        crate::proc::char_a_to_w(WParam::number(wp)).wide()
    }

    pub(crate) fn call4(guard: Guard, f: u64, a: u64, b: u64, c: u64, d: u64) -> u64 {
        if guard == Guard::None {
            return ptr::call4(f, a, b, c, d);
        }
        let args = [a, b, c, d].map(nt_types::narrow);
        nt_types::wide(ptr::guarded_call4(guard == Guard::Fatal, f, args).unwrap_or(0))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn call_proc(
        guard: Guard,
        f: u64,
        unicode: bool,
        h: u64,
        m: u32,
        wp: u64,
        lp: u64,
        from_ansi: bool,
    ) -> u64 {
        let target = crate::proc::Target { procedure: ptr::FnPtr::new(f), charset: set_of(!unicode) };
        number(target.call(guard, message(h, m, wp, lp), set_of(from_ansi)))
    }
}

pub(crate) mod state {
    use super::*;

    pub(crate) fn module() -> u64 {
        crate::state::module().wide()
    }

    pub(crate) fn foreign(h: u64) -> bool {
        hwnd(h).is_foreign()
    }

    pub(crate) fn default_gettext(h: u64, count: u64, buf: u64, ansi: bool) -> u64 {
        crate::state::default_gettext(message(h, 0, count, buf), set_of(ansi)) as u64
    }

    pub(crate) fn default_gettextlength(h: u64, ansi: bool) -> u64 {
        crate::state::default_gettextlength(hwnd(h), set_of(ansi)) as u64
    }

    pub(crate) fn default_settext(h: u64, text: u64, ansi: bool) -> u64 {
        crate::state::default_settext(message(h, 0, 0, text), set_of(ansi)).into()
    }

    pub(crate) fn GetClassNameW(h: SPtr, buf: Ptr, count: i32) -> i32 {
        crate::class::GetClassNameW(Hwnd::new(h), GuestPtr::new(nt_types::wide(buf)), count)
    }

    pub(crate) fn GetWindowTextW(h: SPtr, buf: Ptr, count: i32) -> i32 {
        crate::state::GetWindowTextW(Hwnd::new(h), GuestPtr::new(nt_types::wide(buf)), count)
    }

    pub(crate) fn GetWindowTextA(h: SPtr, buf: Ptr, count: i32) -> i32 {
        crate::state::GetWindowTextA(Hwnd::new(h), GuestPtr::new(nt_types::wide(buf)), count)
    }

    pub(crate) fn SetWindowTextW(h: SPtr, text: Ptr) -> u32 {
        crate::state::SetWindowTextW(Hwnd::new(h), GuestPtr::new(nt_types::wide(text)))
    }

    pub(crate) fn SetWindowTextA(h: SPtr, text: Ptr) -> u32 {
        crate::state::SetWindowTextA(Hwnd::new(h), GuestPtr::new(nt_types::wide(text)))
    }

    pub(crate) fn IsWindow(h: SPtr) -> u32 {
        crate::state::IsWindow(Hwnd::new(h))
    }

    pub(crate) fn IsWindowVisible(h: SPtr) -> u32 {
        crate::state::IsWindowVisible(Hwnd::new(h))
    }

    pub(crate) fn IsWindowEnabled(h: SPtr) -> u32 {
        crate::state::IsWindowEnabled(Hwnd::new(h))
    }

    pub(crate) fn EnableWindow(h: SPtr, enable: u32) -> u32 {
        crate::state::EnableWindow(Hwnd::new(h), enable)
    }

    pub(crate) fn GetWindowThreadProcessId(h: SPtr, process: Ptr) -> u32 {
        crate::state::GetWindowThreadProcessId(Hwnd::new(h), GuestPtr::new(nt_types::wide(process)))
    }

    pub(crate) fn GetParent(h: SPtr) -> u64 {
        crate::state::GetParent(Hwnd::new(h)).wide()
    }

    pub(crate) fn GetDlgItem(h: SPtr, id: i32) -> u64 {
        crate::state::GetDlgItem(Hwnd::new(h), id).wide()
    }
}

pub(crate) mod hooks {
    use super::*;

    pub(crate) use crate::hooks::*;

    pub(crate) fn cbt(code: i32, wp: u64, lp: u64) -> bool {
        crate::hooks::cbt(code, WParam::number(wp), LParam::number(lp))
    }

    pub(crate) fn msg_filter(msg: u64, code: i32) -> bool {
        crate::hooks::msg_filter(GuestPtr::new(msg), code, Charset::Unicode)
    }
}

pub(crate) mod winevents {
    use super::*;

    pub(crate) fn raise(event: u32, h: u64, object: i32) {
        crate::winevents::raise(event, hwnd(h), object);
    }

    pub(crate) fn raise_child(event: u32, h: u64, object: i32, child: i32) {
        crate::winevents::raise_child(event, hwnd(h), object, child);
    }

    pub(crate) fn window(event: u32, h: u64, code: u32) {
        crate::winevents::window(event, hwnd(h), code);
    }

    pub(crate) fn focus_sent(h: u64, m: u32, wp: u64) {
        crate::winevents::focus_sent(hwnd(h), m, WParam::number(wp));
    }

    pub(crate) fn moved(h: u64, flags: u32) {
        crate::winevents::moved(hwnd(h), flags);
    }
}

pub(crate) mod query {
    use super::*;

    pub(crate) use crate::query::Control;

    pub(crate) const ERROR_INVALID_WINDOW_HANDLE: u32 = crate::bridge::error::INVALID_WINDOW_HANDLE.0;

    pub(crate) fn fail(error: u32) -> u32 {
        crate::bridge::fail(crate::bridge::Win32(error))
    }

    pub(crate) fn note(h: u64, which: u64, mask: u32, value: u32) -> (u32, u32) {
        crate::query::note(hwnd(h), which, mask, value).map_or_else(|e| (0, e.0), |v| (v, 0))
    }

    pub(crate) fn told(h: u64, m: u32, control: Control) {
        crate::query::told(hwnd(h), m, control);
    }
}

pub(crate) mod meta {
    use crate::handle::Handle;
    use crate::meta::Metafile;

    pub(crate) use crate::meta::{CF_ENHMETAFILE, CF_METAFILEPICT, is_meta};

    pub(crate) fn free(format: u32, h: u64) {
        Metafile::of(format, Handle::from_wide(h)).free();
    }

    pub(crate) fn converted(to: u32, source: u64) -> Option<u64> {
        let from = if to == CF_ENHMETAFILE { CF_METAFILEPICT } else { CF_ENHMETAFILE };
        Metafile::of(from, Handle::from_wide(source)).converted().map(Handle::wide)
    }
}
