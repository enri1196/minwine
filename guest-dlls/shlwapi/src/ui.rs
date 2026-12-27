//! shlwapi's functions of windows, dialogs and dates for the reader, and its
//! small ones of COM and of the system (M11, D1324). user32 loads at the first
//! call that needs it.

use alloc::vec::Vec;

use com::guid;
use com::hr;
use guest_common::ptr::{self, GuestFn, GuestPtr};
use guest_common::{exports, exports_aw, field};
use nt_types::abi::{DllVersionInfo, DllVersionInfo2, MenuItemInfoW, OsVersionInfoExW};
use nt_types::{Ptr, SPtr, narrow, wide};
use shell::dates;

use crate::base::{self, Wide, addr_of, g, push};
use crate::imports::{self as k, LocalBlock, ProcessHeap};
use crate::late;
use crate::paths::{at, terminated};

const FAILED: i32 = -1;

/// `IConnectionPointContainer` and `IConnectionPoint`.
const IID_CONTAINER: [u8; 16] = guid::of(0xb196_b284, 0xbab4, 0x101a, [0xb6, 0x9c, 0x00, 0xaa, 0x00, 0x34, 0x1d, 0x07]);

/// The method at `index` of a COM object's vtable.
fn method(object: u64, index: usize) -> u64 {
    let vtable = ptr::read_ptr(object);
    wide(GuestPtr::<Ptr>::new(vtable).add(index).read())
}

fn release(object: u64) {
    GuestFn::<extern "system" fn(Ptr) -> u32>::new(method(object, 2)).call((narrow(object),));
}

/// `method(object, a, out)` for the methods that hand out an interface.
fn interface(object: u64, index: usize, a: u64, out: &mut Ptr) -> u32 {
    let f = GuestFn::<extern "system" fn(Ptr, Ptr, Ptr) -> u32>::new(method(object, index));
    f.call((narrow(object), narrow(a), narrow(addr_of(out))))
}

/// The connection point `iid` of an object.
fn connection_point(target: u64, iid: u64) -> Result<u64, u32> {
    let check = |r: u32, p: Ptr| match r {
        r if r & 0x8000_0000 != 0 => Err(r),
        _ if p == 0 => Err(hr::E_UNEXPECTED),
        _ => Ok(wide(p)),
    };
    let mut id = IID_CONTAINER;
    let mut container: Ptr = 0;
    let r = interface(target, 0, addr_of(&mut id), &mut container);
    let container = check(r, container)?;
    let mut point: Ptr = 0;
    // IConnectionPointContainer::FindConnectionPoint.
    let r = interface(container, 4, iid, &mut point);
    release(container);
    check(r, point)
}

fn guid_from_string(text: u64, out: u64, wide: bool) -> u32 {
    if text == 0 || out == 0 {
        return 0;
    }
    let s = g(text, wide);
    let mut id = [0u8; 16];
    let r = guid::iid_from_string(|i| shell::text::Text::at(&s, i), shell::text::Text::len(&s), &mut id);
    if r == hr::S_OK {
        GuestPtr::<[u8; 16]>::new(out).write(id);
    }
    u32::from(r == hr::S_OK)
}

exports! {
    /// `HRESULT ConnectToConnectionPoint(IUnknown *punk, REFIID riidEvent, BOOL
    /// fConnect, IUnknown *punkTarget, DWORD *pdwCookie, IConnectionPoint
    /// **ppcpOut)`.
    fn ConnectToConnectionPoint(sink: Ptr, iid: Ptr, connect: u32, target: Ptr, cookie: Ptr, out: Ptr) -> u32 {
        if out != 0 {
            ptr::write_ptr(out, 0);
        }
        if target == 0 || cookie == 0 || iid == 0 || (connect != 0 && sink == 0) {
            return hr::E_INVALIDARG;
        }
        let point = match connection_point(target, iid) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let r = if connect != 0 {
            let f = GuestFn::<extern "system" fn(Ptr, Ptr, Ptr) -> u32>::new(method(point, 5));
            f.call((narrow(point), narrow(sink), narrow(cookie)))
        } else {
            let f = GuestFn::<extern "system" fn(Ptr, u32) -> u32>::new(method(point, 6));
            f.call((narrow(point), ptr::read_u32(cookie)))
        };
        if r & 0x8000_0000 == 0 && out != 0 {
            ptr::write_ptr(out, point);
        } else {
            release(point);
        }
        r
    }

    /// `int GetMenuPosFromID(HMENU hmenu, UINT id)`: -1 when no item has it
    /// (inferred). An item that opens a menu has an ID too, which
    /// `GetMenuItemID` does not give.
    fn GetMenuPosFromID(menu: SPtr, id: u32) -> i32 {
        const MIIM_ID: u32 = 2;
        let has = |i: &i32| {
            let size = size_of::<MenuItemInfoW>() as u32;
            let mut item = MenuItemInfoW { cb_size: size, mask: MIIM_ID, ..Default::default() };
            late::GetMenuItemInfoW(menu, *i as u32, 1, addr_of(&mut item)) != 0 && item.id == id
        };
        (0..late::GetMenuItemCount(menu)).find(has).unwrap_or(FAILED)
    }

    /// `HRESULT SHIsChildOrSelf(HWND hwndParent, HWND hwnd)`: `S_OK` for a
    /// window and what is below it, `S_FALSE` for another. NULL is `S_FALSE`
    /// (inferred).
    fn SHIsChildOrSelf(parent: SPtr, window: SPtr) -> u32 {
        let is = parent != 0 && window != 0 && (parent == window || late::IsChild(parent, window) != 0);
        if is { hr::S_OK } else { hr::S_FALSE }
    }

    /// `BOOL SHIsLowMemoryMachine(DWORD dwType)`: "Always returns FALSE under
    /// Windows XP" (Learn), whatever the type.
    fn SHIsLowMemoryMachine(_kind: u32) -> u32 {
        0
    }

    /// `HRESULT WhichPlatform(void)`: "always returns PLATFORM_INTEGRATED"
    /// (Learn).
    fn WhichPlatform() -> u32 {
        const PLATFORM_INTEGRATED: u32 = 2;
        PLATFORM_INTEGRATED
    }

    /// `HRESULT SHAutoComplete(HWND hwndEdit, DWORD dwFlags)`: minwine has no
    /// AutoComplete object, so the edit control stays as it is and the call
    /// says so.
    fn SHAutoComplete(_edit: SPtr, _flags: u32) -> u32 {
        hr::E_NOTIMPL
    }

    /// `HRESULT DllGetVersion(DLLVERSIONINFO *pdvi)`: the system's version, as
    /// Learn's table has for the shell's DLLs since Windows Vista (inferred
    /// for the versions after its last row).
    fn DllGetVersion(info: Ptr) -> u32 {
        const SIZE: u32 = size_of::<DllVersionInfo>() as u32;
        const SIZE_2: u32 = size_of::<DllVersionInfo2>() as u32;
        let v = GuestPtr::<DllVersionInfo>::new(info);
        if info == 0 || ![SIZE, SIZE_2].contains(&field!(v, DllVersionInfo.cb_size).read()) {
            return hr::E_INVALIDARG;
        }
        let mut os = OsVersionInfoExW {
            os_version_info_size: size_of::<OsVersionInfoExW>() as u32,
            major_version: 0,
            minor_version: 0,
            build_number: 0,
            platform_id: 0,
            csd_version: [0; 128],
            service_pack_major: 0,
            service_pack_minor: 0,
            suite_mask: 0,
            product_type: 0,
            reserved: 0,
        };
        // GetVersionEx answers by the program's manifest.
        k::RtlGetVersion(GuestPtr::of(&mut os).addr());
        field!(v, DllVersionInfo.major_version).write(os.major_version);
        field!(v, DllVersionInfo.minor_version).write(os.minor_version);
        field!(v, DllVersionInfo.build_number).write(os.build_number);
        field!(v, DllVersionInfo.platform_id).write(DllVersionInfo::PLATFORM_NT);
        if field!(v, DllVersionInfo.cb_size).read() == SIZE_2 {
            let v = v.cast::<DllVersionInfo2>();
            field!(v, DllVersionInfo2.flags).write(0);
            let version = u64::from(os.major_version) << 48
                | u64::from(os.minor_version) << 32
                | u64::from(os.build_number & 0xFFFF) << 16;
            field!(v, DllVersionInfo2.version).write(version);
        }
        hr::S_OK
    }
}

/// `BOOL GUIDFromStringW(LPCWSTR psz, LPGUID pguid)`: the form in braces
/// alone. NULL is FALSE (inferred).
pub extern "system" fn GUIDFromStringW(text: Ptr, out: Ptr) -> u32 {
    guid_from_string(wide(text), wide(out), true)
}

/// `BOOL GUIDFromStringA(LPCSTR psz, LPGUID pguid)`, by its ordinal alone
/// (Learn).
pub extern "system" fn GUIDFromStringA(text: Ptr, out: Ptr) -> u32 {
    guid_from_string(wide(text), wide(out), false)
}

// At the ordinals that Learn states, 269 and 270.
guest_common::own_entry! { GUIDFromStringA, GUIDFromStringW }

/// Send a message to every top-level window, but do not wait for one that
/// hangs. The time for each of the others is inferred, and "the return value is
/// not meaningful" (Learn): 0 without memory.
fn broadcast(message: u32, w: u64, l: u64, wide: bool) -> u64 {
    const GW_HWNDNEXT: u32 = 2;
    const SMTO_ABORTIFHUNG: u32 = 2;
    const WAIT_MS: u32 = 5000;
    // The windows as they are now: a message may change their order.
    let mut windows: Vec<u64, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let mut window = late::GetTopWindow(0);
    while window != 0 {
        if windows.try_reserve(1).is_err() {
            return 0;
        }
        windows.push(window);
        window = late::GetWindow(window, GW_HWNDNEXT);
    }
    let send = if wide { late::SendMessageTimeoutW } else { late::SendMessageTimeoutA };
    for &window in &windows {
        send(window, message, w, l, SMTO_ABORTIFHUNG, WAIT_MS, 0);
    }
    1
}

/// `LRESULT SHSendMessageBroadcastA(UINT uMsg, WPARAM wParam, LPARAM lParam)`
pub extern "system" fn SHSendMessageBroadcastA(message: u32, w: Ptr, l: SPtr) -> u64 {
    broadcast(message, wide(w), nt_types::wide_s(l), false)
}

/// `LRESULT SHSendMessageBroadcastW(UINT uMsg, WPARAM wParam, LPARAM lParam)`
pub extern "system" fn SHSendMessageBroadcastW(message: u32, w: Ptr, l: SPtr) -> u64 {
    broadcast(message, wide(w), nt_types::wide_s(l), true)
}

// At the ordinals that Learn states, 432 and 433.
guest_common::own_entry! { SHSendMessageBroadcastA, SHSendMessageBroadcastW }

// -------------------------------------------------------- ShellMessageBox

/// The string `at_or_id` names: text, or a resource of `module`.
fn message_text(module: u64, at_or_id: u64, wide: bool) -> Option<Wide> {
    if at_or_id >> 16 != 0 {
        return base::text_of(at_or_id, wide);
    }
    // Without a size LoadString gives the resource itself, which is not
    // terminated.
    let mut text: Ptr = 0;
    let n = k::LoadStringW(module, at_or_id as u32, addr_of(&mut text), 0);
    if n <= 0 {
        return None;
    }
    let mut own = base::zeros::<u16>(n as usize)?;
    ptr::copy(own.as_mut_ptr() as u64, self::wide(text), 2 * n as u64);
    Some(own)
}

/// `text` with `FormatMessage`'s inserts from the list of variable arguments
/// at `list`: strings of the function's width unless the text says otherwise.
fn formatted(text: &Wide, list: u64, wide: bool) -> Option<Wide> {
    const FROM_STRING: u32 = 0x400;
    const ALLOCATE_BUFFER: u32 = 0x100;
    let (mut made, mut args): (Ptr, Ptr) = (0, narrow(list));
    let (made_at, args_at) = (addr_of(&mut made), addr_of(&mut args));
    let flags = FROM_STRING | ALLOCATE_BUFFER;
    let n = if wide {
        let mut from = base::empty();
        push(&mut from, text.iter().copied().chain([0]))?;
        k::FormatMessageW(flags, at(&from), 0, 0, made_at, 0, args_at)
    } else {
        let mut from = base::ansi(text)?;
        from.try_reserve(1).ok()?;
        from.push(0);
        k::FormatMessageA(flags, from.as_ptr() as u64, 0, 0, made_at, 0, args_at)
    };
    let made = LocalBlock::from_raw(self::wide(made));
    if n == 0 {
        // An empty text is no failure.
        return text.is_empty().then(base::empty);
    }
    base::text_of(made?.addr(), wide)
}

/// Both widths of `ShellMessageBox`. `rest` is where the title stands, with the
/// style and the variable arguments in the slots after it.
fn shell_message_box(module: u64, owner: u64, text: u64, rest: u64, wide: bool) -> i32 {
    const SLOT: u64 = size_of::<Ptr>() as u64;
    let [title, style] = GuestPtr::<[Ptr; 2]>::new(rest).read();
    let (title, style) = (self::wide(title), self::wide(style) as u32);
    let shown = || {
        let text = formatted(&message_text(module, text, wide)?, rest + 2 * SLOT, wide)?;
        // Learn: the owner's title is the box's, unless one is given
        // (inferred for a text), and without both there is none.
        let mut title = match (title, owner) {
            (0, 0) => base::empty(),
            (0, owner) => {
                let mut own = base::zeros::<u16>(256)?;
                let n = late::GetWindowTextW(owner, own.as_mut_ptr() as u64, own.len() as i32);
                own.truncate(n.max(0) as usize);
                own
            }
            (title, _) => message_text(module, title, wide)?,
        };
        let mut text = text;
        push(&mut text, [0])?;
        push(&mut title, [0])?;
        Some(late::MessageBoxW(owner, at(&text), at(&title), style))
    };
    shown().unwrap_or(0)
}

/// What `ShellMessageBoxA` does: `int __cdecl (HINSTANCE hAppInst, HWND hWnd,
/// LPCSTR lpcText, LPCSTR lpcTitle, UINT fuStyle, ...)`.
#[cfg_attr(not(windows), allow(dead_code))] // named by ptr.rs's assembly, which is Windows-only
pub extern "system" fn shell_message_box_a(module: Ptr, owner: SPtr, text: Ptr, rest: Ptr) -> i32 {
    shell_message_box(wide(module), nt_types::wide_s(owner), wide(text), wide(rest), false)
}

/// What `ShellMessageBoxW` does.
#[cfg_attr(not(windows), allow(dead_code))] // named by ptr.rs's assembly, which is Windows-only
pub extern "system" fn shell_message_box_w(module: Ptr, owner: SPtr, text: Ptr, rest: Ptr) -> i32 {
    shell_message_box(wide(module), nt_types::wide_s(owner), wide(text), wide(rest), true)
}

// ------------------------------------------------------ SHMessageBoxCheck

const IDCANCEL: u32 = 2;
const TEXT: u16 = 100;
const ICON: u16 = 101;
const CHECK: u16 = 102;
/// Where Learn says that the suppressed boxes are, below `HKEY_CURRENT_USER`.
const SUPPRESSED: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\LowRegistry\\DontShowMeThisDialogAgain";

fn units(text: &str) -> Option<Wide> {
    let mut t = base::empty();
    push(&mut t, text.encode_utf16().chain([0]))?;
    Some(t)
}

/// The buttons of the three types that Learn lists.
fn buttons(style: u32) -> Option<&'static [(&'static str, u16)]> {
    Some(match style & 0xF {
        0 => &[("OK", 1)],
        1 => &[("OK", 1), ("Cancel", 2)],
        4 => &[("&Yes", 6), ("&No", 7)],
        _ => return None,
    })
}

/// A `DLGTEMPLATE` with its items; what stands where is [`arrange`]'s.
fn template(style: u32, icon: u64, text: &[u16], title: &[u16]) -> Option<Wide> {
    // WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME | DS_SETFONT |
    // DS_CENTER.
    const DIALOG: u32 = 0x8000_0000 | 0x00C0_0000 | 0x0008_0000 | 0x80 | 0x40 | 0x800;
    // WS_CHILD | WS_VISIBLE, and WS_TABSTOP.
    const SHOWN: u32 = 0x5000_0000;
    const TAB: u32 = 0x1_0000;
    const GROUP: u32 = 0x2_0000;
    const BUTTON: u16 = 0x80;
    const STATIC: u16 = 0x82;
    let list = buttons(style)?;
    let mut t = base::empty();
    let double = |t: &mut Wide, v: u32| push(t, [v as u16, (v >> 16) as u16]);
    double(&mut t, DIALOG)?;
    double(&mut t, 0)?;
    let count = list.len() as u16 + 2 + u16::from(icon != 0);
    push(&mut t, [count, 0, 0, 0, 0, 0, 0])?;
    push(&mut t, title.iter().copied().chain([0, 9]))?;
    push(&mut t, "Segoe UI\0".encode_utf16())?;
    let mut item = |style: u32, id: u16, class: u16, text: &mut dyn Iterator<Item = u16>| {
        if t.len() % 2 == 1 {
            push(&mut t, [0])?;
        }
        double(&mut t, SHOWN | style)?;
        double(&mut t, 0)?;
        push(&mut t, [0, 0, 0, 0, id, 0xFFFF, class])?;
        push(&mut t, text)?;
        push(&mut t, [0, 0])
    };
    for (i, (label, id)) in list.iter().enumerate() {
        // BS_DEFPUSHBUTTON on the first, as Learn advises the default answer.
        let style = TAB | if i == 0 { GROUP | 1 } else { 0 };
        item(style, *id, BUTTON, &mut label.encode_utf16())?;
    }
    // BS_AUTOCHECKBOX.
    let label = "In the future, do not show me this dialog box";
    item(TAB | GROUP | 3, CHECK, BUTTON, &mut label.encode_utf16())?;
    if icon != 0 {
        // SS_ICON.
        item(3, ICON, STATIC, &mut core::iter::empty())?;
    }
    // SS_NOPREFIX | SS_EDITCONTROL.
    item(0x80 | 0x2000, TEXT, STATIC, &mut text.iter().copied())?;
    Some(t)
}

/// Put the items of the dialog around its text, measured in its font.
fn arrange(dialog: u64, style: u32, icon: u64, text: u64) {
    const WM_GETFONT: u32 = 0x31;
    const STM_SETICON: u32 = 0x170;
    const MARGIN: i32 = 12;
    const GAP: i32 = 6;
    const ICON_SIZE: i32 = 32;
    let dpi = |v: i32| v * late::GetDpiForSystem().max(96) as i32 / 96;
    let (margin, gap) = (dpi(MARGIN), dpi(GAP));
    let mut area = [0i32, 0, dpi(400), 0];
    // DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL.
    let measure = |dc: u64, text: u64, area: &mut [i32; 4], flags: u32| {
        late::DrawTextW(dc, text, -1, addr_of(area), 0x400 | 0x10 | 0x2000 | flags);
        (area[2] - area[0], area[3] - area[1])
    };
    let dc = late::GetDC(dialog);
    let font = late::SendMessageW(dialog, WM_GETFONT, 0, 0);
    let old = if font == 0 { 0 } else { late::SelectObject(dc, font) };
    let (text_w, text_h) = measure(dc, text, &mut area, 0x800);
    // A line's height, by the check box's own text.
    let label = late::GetDlgItem(dialog, i32::from(CHECK));
    let mut caption = [0u16; 64];
    late::GetWindowTextW(label, addr_of(&mut caption), caption.len() as i32);
    let (check_w, line) = measure(dc, addr_of(&mut caption), &mut [0, 0, dpi(400), 0], 0);
    if old != 0 {
        late::SelectObject(dc, old);
    }
    late::ReleaseDC(dialog, dc);
    let place = |id: u16, x: i32, y: i32, w: i32, h: i32| {
        // SWP_NOZORDER | SWP_NOACTIVATE.
        late::SetWindowPos(late::GetDlgItem(dialog, i32::from(id)), 0, x, y, w, h, 0x14);
    };
    let size = if icon == 0 { 0 } else { dpi(ICON_SIZE) };
    let x = margin + if icon == 0 { 0 } else { size + margin };
    let body = text_h.max(size);
    if icon != 0 {
        late::SendMessageW(late::GetDlgItem(dialog, i32::from(ICON)), STM_SETICON, icon, 0);
        place(ICON, margin, margin, size, size);
    }
    place(TEXT, x, margin + (body - text_h) / 2, text_w, text_h);
    let list = buttons(style).unwrap_or_default();
    let (button_w, button_h) = (dpi(75), line + dpi(10));
    let row = list.len() as i32 * (button_w + gap) - gap;
    // The box itself takes about a line's height beside its text.
    let check_w = check_w + line + gap;
    let inner = (x - margin + text_w).max(row).max(x - margin + check_w);
    let mut y = margin + body + margin;
    for (i, (_, id)) in list.iter().enumerate() {
        place(*id, margin + (inner - row) / 2 + i as i32 * (button_w + gap), y, button_w, button_h);
    }
    y += button_h + margin;
    place(CHECK, x, y, check_w, line);
    let mut window = [0, 0, inner + 2 * margin, y + line + margin];
    const GWL_STYLE: i32 = -16;
    late::AdjustWindowRectEx(addr_of(&mut window), late::GetWindowLongW(dialog, GWL_STYLE) as u32, 0, 0);
    let (w, h) = (window[2] - window[0], window[3] - window[1]);
    // SPI_GETWORKAREA.
    let mut work = [0i32; 4];
    late::SystemParametersInfoW(0x30, 0, addr_of(&mut work), 0);
    let (left, top) = (work[0] + (work[2] - work[0] - w) / 2, work[1] + (work[3] - work[1] - h) / 2);
    late::SetWindowPos(dialog, 0, left.max(work[0]), top.max(work[1]), w, h, 0x14);
}

/// The dialog's procedure: it ends with the button, and with the check box in
/// the upper half.
extern "system" fn box_proc(dialog: SPtr, message: u32, w: Ptr, l: SPtr) -> Ptr {
    const WM_INITDIALOG: u32 = 0x110;
    const WM_COMMAND: u32 = 0x111;
    let dialog = nt_types::wide_s(dialog);
    match message {
        WM_INITDIALOG => {
            let [style, icon, text] = GuestPtr::<[u64; 3]>::new(nt_types::wide_s(l)).read();
            arrange(dialog, style as u32, icon, text);
            1
        }
        WM_COMMAND => {
            let id = wide(w) as u32 & 0xFFFF;
            if ![1, IDCANCEL, 6, 7].contains(&id) {
                return 0;
            }
            let checked = u32::from(late::IsDlgButtonChecked(dialog, i32::from(CHECK)) == 1);
            late::EndDialog(dialog, u64::from(id | checked << 16));
            1
        }
        _ => 0,
    }
}

fn message_box_check(owner: u64, text: &Wide, title: &Wide, style: u32, name: &Wide) -> Option<i32> {
    let icon = match style & 0xF0 {
        0 => 0,
        // MB_ICONHAND to MB_ICONINFORMATION: IDI_HAND to IDI_ASTERISK.
        s @ (0x10 | 0x20 | 0x30 | 0x40) => late::LoadIconW(0, 32512 + u64::from(s >> 4)),
        _ => return None,
    };
    let bare = |t: &Wide| t.len() - 1;
    let t = template(style, icon, &text[..bare(text)], &title[..bare(title)])?;
    let mut about = [u64::from(style), icon, at(text)];
    let procedure = box_proc as extern "system" fn(SPtr, u32, Ptr, SPtr) -> Ptr as usize as u64;
    let r = late::DialogBoxIndirectParamW(0, at(&t), owner, procedure, addr_of(&mut about)) as u32;
    if r == 0 || r == u32::MAX {
        return None;
    }
    if r >> 16 != 0 {
        // The value's form is not on Learn: a Boolean that says no to showing
        // the box (inferred).
        const REG_SZ: u32 = 1;
        const FORCE_HKCU: u32 = 2;
        let no = units("no")?;
        k::SHRegSetUSValueW(at(&units(SUPPRESSED)?), at(name), REG_SZ, at(&no), 2 * no.len() as u32, FORCE_HKCU);
    }
    Some((r & 0xFFFF) as i32)
}

exports_aw! {
    /// `int SHMessageBoxCheck(HWND hwnd, LPCTSTR pszText, LPCTSTR pszCaption,
    /// UINT uType, int iDefault, LPCTSTR pszRegVal)`: -1 for a type that Learn
    /// does not list, and without a text or a name (inferred).
    fn SHMessageBoxCheckA/SHMessageBoxCheckW(owner: SPtr, text: Ptr, title: Ptr, style: u32, default: i32, name: Ptr; wide) -> i32 {
        let shown = || {
            let (text, name) = (terminated(text, wide)?, terminated(name, wide)?);
            // Asked whether to show it, "yes" without a value.
            if k::SHRegGetBoolUSValueW(at(&units(SUPPRESSED)?), at(&name), 0, 1) == 0 {
                return Some(default);
            }
            let title = if title == 0 { units("Error!")? } else { terminated(title, wide)? };
            message_box_check(owner, &text, &title, style, &name)
        };
        shown().unwrap_or(FAILED)
    }
}

// ------------------------------------------------------- SHFormatDateTime

/// A picture of the user's locale.
fn picture(what: u32) -> Option<Wide> {
    const LOCALE_USER_DEFAULT: u32 = 0x400;
    let mut text = base::zeros::<u16>(80)?;
    let n = k::GetLocaleInfoW(LOCALE_USER_DEFAULT, what, text.as_mut_ptr() as u64, text.len() as i32);
    if n <= 0 {
        return None;
    }
    text.truncate(n as usize - 1);
    Some(text)
}

/// The text of a file time with its terminator, and the caller's flags, without
/// `FDTF_RELATIVE` when no word stands in the text (run 52106714478 shows that a
/// default date's do not get Learn's `FDTF_LTRDATE`, and a short one's keep
/// `FDTF_NOAUTOREADINGORDER`).
fn date_time(time: u64, flags: u32) -> Option<(Wide, u32)> {
    const LOCALE_USER_DEFAULT: u32 = 0x400;
    const LONG_DATE_PICTURE: u32 = 0x20;
    const SHORT_DATE_PICTURE: u32 = 0x1F;
    const TIME_NOSECONDS: u32 = 2;
    if !dates::valid(flags) {
        return None;
    }
    let (mut local, mut now, mut system) = (0u64, 0u64, [0u16; 8]);
    if k::FileTimeToLocalFileTime(time, addr_of(&mut local)) == 0
        || k::FileTimeToSystemTime(addr_of(&mut local), addr_of(&mut system)) == 0
    {
        return None;
    }
    let mut made = flags & !dates::RELATIVE;
    // minwine's locales are written from left to right. An ANSI text gets the
    // marks too, as `?` (run 52106714478).
    let order = match flags & (dates::LTR_DATE | dates::RTL_DATE | dates::NO_AUTO_ORDER) {
        0 => dates::LTR_DATE,
        order => order & !dates::NO_AUTO_ORDER,
    };
    let mark = match order {
        dates::LTR_DATE => Some(dates::LTR_MARK),
        dates::RTL_DATE => Some(dates::RTL_MARK),
        _ => None,
    };
    let mut text = base::empty();
    let mut part = |get: &dyn Fn(u64, i32) -> i32| {
        let mut buf = base::zeros::<u16>(160)?;
        let n = get(buf.as_mut_ptr() as u64, buf.len() as i32);
        if n <= 0 {
            return None;
        }
        push(&mut text, buf[..n as usize - 1].iter().copied())
    };
    let long = flags & dates::LONG_DATE != 0;
    if flags & (dates::SHORT_DATE | dates::LONG_DATE) != 0 {
        let word = if long && flags & dates::RELATIVE != 0 {
            let mut utc = 0u64;
            k::GetSystemTimeAsFileTime(addr_of(&mut utc));
            k::FileTimeToLocalFileTime(addr_of(&mut utc), addr_of(&mut now));
            dates::near(local, now)
        } else {
            None
        };
        let own = picture(if long { LONG_DATE_PICTURE } else { SHORT_DATE_PICTURE })?;
        let mut p: Vec<u16, ProcessHeap> = base::empty();
        let mut room = Some(());
        let used = dates::rewrite(&own, word, mark, |c| room = room.and_then(|()| push(&mut p, [c])));
        room?;
        push(&mut p, [0])?;
        if used {
            made |= dates::RELATIVE;
        }
        part(&|buf, n| k::GetDateFormatW(LOCALE_USER_DEFAULT, 0, addr_of(&mut system.clone()), at(&p), buf, n))?;
    }
    if flags & (dates::SHORT_TIME | dates::LONG_TIME) != 0 {
        if flags & (dates::SHORT_DATE | dates::LONG_DATE) != 0 {
            // Two marks before the time of a date read from left to right: that
            // there are two is what run 52106714478 shows, which is inferred.
            let marks = if order == dates::LTR_DATE { "\u{200F}\u{200E}" } else { "" };
            let between = if long { ", " } else { " " };
            let between = || between.encode_utf16().chain(marks.encode_utf16());
            part(&|buf, _| {
                let mut to = GuestPtr::<u16>::new(buf);
                between().chain([0]).for_each(|c| {
                    to.write(c);
                    to = to.add(1);
                });
                between().count() as i32 + 1
            })?;
        }
        let seconds = if flags & dates::LONG_TIME != 0 { 0 } else { TIME_NOSECONDS };
        part(&|buf, n| k::GetTimeFormatW(LOCALE_USER_DEFAULT, seconds, addr_of(&mut system.clone()), 0, buf, n))?;
    }
    Some((text, made))
}

exports_aw! {
    /// `int SHFormatDateTime(const FILETIME *pft, DWORD *pdwFlags, LPTSTR
    /// pszBuf, UINT cchBuf)`: 0 for flags that do not go together, for none,
    /// and for a buffer without room for the whole text (inferred), else the
    /// characters written, with the terminator in the A form alone (run
    /// 52106714478; Learn counts it).
    fn SHFormatDateTimeA/SHFormatDateTimeW(time: Ptr, flags: Ptr, buf: Ptr, cch: u32; wide) -> i32 {
        if time == 0 || buf == 0 || cch == 0 {
            return 0;
        }
        let asked = if flags == 0 { dates::SHORT_DATE | dates::SHORT_TIME } else { ptr::read_u32(flags) };
        let Some((text, made)) = date_time(time, asked) else { return 0 };
        match base::width(&text, wide) {
            Some(n) if n < cch as usize => {}
            _ => return 0,
        }
        let Some((n, _)) = base::put(&text, buf, cch as usize, wide) else { return 0 };
        if flags != 0 {
            ptr::write_u32(flags, made);
        }
        n as i32 + i32::from(!wide)
    }
}
