//! shlwapi's functions of windows and dialogs for the reader, and its small ones of COM
//! and of the system (M11, D1324, D1467). user32 loads at the first call that needs it.

use alloc::vec::Vec;

use com::hr;
use guest_common::com::{Guid, IConnectionPoint, IConnectionPointContainer, IUnknown, received};
use guest_common::field;
use guest_common::message::{LParam, LResult, WParam};
use guest_common::object::check;
use nt_types::Ptr;
use nt_types::abi::{DllVersionInfo, DllVersionInfo2, MenuItemInfoW, Rect};
use shell::assoc::file_name;

use crate::handle::{HIcon, HMenu, HModule, Hwnd, Win32, WindowDc, window_font};
use crate::imports::{self as k, LocalBlock, ProcessHeap};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, give_object, keeping, start_of_mut, va_list};
use crate::text::{InPlace, NoMemory, Text, Unit, copied, optional};
use crate::{late, version_info, widths};

const FAILED: i32 = -1;

// ------------------------------------------------------------------ COM

/// `HRESULT ConnectToConnectionPoint(IUnknown *punk, REFIID riidEvent, BOOL
/// fConnect, IUnknown *punkTarget, DWORD *pdwCookie, IConnectionPoint
/// **ppcpOut)` (run C41).
#[unsafe(no_mangle)]
pub extern "system" fn ConnectToConnectionPoint(
    sink: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    connect: u32,
    target: GuestPtr<IUnknown>,
    cookie: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<IConnectionPoint>>,
) -> u32 {
    if target.is_null() || (connect != 0 && sink.is_null()) {
        return hr::E_FAIL;
    }
    if !out.is_null() {
        out.write(GuestPtr::null());
    }
    // The objects are the program's, and so is what they are given: either may fault.
    let point = target.query::<IConnectionPointContainer>().and_then(|container| {
        keeping(container, |container| received(|out| container.ptr().find_connection_point(iid, out))).1
    });
    let point = match point {
        Ok(point) => point,
        Err(e) => return e,
    };
    let (point, answer) = keeping(point, |point| {
        if connect != 0 {
            let answer = point.ptr().advise(sink, cookie);
            if check(answer).is_err() {
                cookie.write(0);
            }
            return answer;
        }
        let answer = point.ptr().unadvise(cookie.read());
        cookie.write(0);
        answer
    });
    if check(answer).is_ok() && !out.is_null() {
        give_object(point, out);
    }
    answer
}

/// The GUID that the text says: of one that is wrong the bytes before the fault (run C41).
fn guid_from_string<T: Unit>(text: GuestPtr<T>, out: GuestPtr<Guid>) -> u32 {
    let (id, n) = shell::strs::guid(&InPlace(text));
    GuestSlice::new(out.cast::<u8>(), n).copy_from(&id[..n]);
    (n == id.len()).into()
}

/// `BOOL GUIDFromStringW(LPCWSTR psz, LPGUID pguid)`: the form in braces
/// alone.
pub extern "system" fn GUIDFromStringW(text: GuestPtr<u16>, out: GuestPtr<Guid>) -> u32 {
    guid_from_string(text, out)
}

/// `BOOL GUIDFromStringA(LPCSTR psz, LPGUID pguid)`, by its ordinal alone
/// (Learn): it alone takes NULL for a text (run C41).
pub extern "system" fn GUIDFromStringA(text: GuestPtr<u8>, out: GuestPtr<Guid>) -> u32 {
    if text.is_null() { 0 } else { guid_from_string(text, out) }
}

// At the ordinals that Learn states, 269 and 270.
guest_common::own_entry! { GUIDFromStringA, GUIDFromStringW }

// ------------------------------------------------------ menus and windows

/// `int GetMenuPosFromID(HMENU hmenu, UINT id)`: -1 when no item has it. An item that
/// opens a menu has an ID too, which `GetMenuItemID` does not give.
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuPosFromID(menu: HMenu, id: u32) -> i32 {
    const MIIM_ID: u32 = 2;
    let has = |i: &i32| {
        let size = size_of::<MenuItemInfoW>() as u32;
        let mut item = MenuItemInfoW { cb_size: size, mask: MIIM_ID, ..Default::default() };
        late::GetMenuItemInfoW(menu, *i as u32, 1, GuestPtr::of(&mut item)) != 0 && item.id == id
    };
    (0..late::GetMenuItemCount(menu)).find(has).unwrap_or(FAILED)
}

/// `HRESULT SHIsChildOrSelf(HWND hwndParent, HWND hwnd)`: `S_OK` for a window and what is
/// below it, `S_FALSE` for another, and for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn SHIsChildOrSelf(parent: Hwnd, window: Hwnd) -> u32 {
    let is = !parent.is_null() && !window.is_null() && (parent == window || late::IsChild(parent, window) != 0);
    if is { hr::S_OK } else { hr::S_FALSE }
}

/// `BOOL SHIsLowMemoryMachine(DWORD dwType)`: "Always returns FALSE under
/// Windows XP" (Learn), whatever the type.
#[unsafe(no_mangle)]
pub extern "system" fn SHIsLowMemoryMachine(_kind: u32) -> u32 {
    0
}

/// `HRESULT WhichPlatform(void)`: "always returns PLATFORM_INTEGRATED"
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn WhichPlatform() -> u32 {
    const PLATFORM_INTEGRATED: u32 = 2;
    PLATFORM_INTEGRATED
}

/// `HRESULT SHAutoComplete(HWND hwndEdit, DWORD dwFlags)`: minwine has no
/// AutoComplete object, so the edit control stays as it is and the call
/// says so.
#[unsafe(no_mangle)]
pub extern "system" fn SHAutoComplete(_edit: Hwnd, _flags: u32) -> u32 {
    hr::E_NOTIMPL
}

/// `HRESULT DllGetVersion(DLLVERSIONINFO *pdvi)`: the system's version, as Learn's table
/// has for the shell's DLLs since Windows Vista, of the two structures there are (run
/// C41).
#[unsafe(no_mangle)]
pub extern "system" fn DllGetVersion(info: GuestPtr<DllVersionInfo>) -> u32 {
    const SIZE: u32 = size_of::<DllVersionInfo>() as u32;
    const SIZE_2: u32 = size_of::<DllVersionInfo2>() as u32;
    /// `DLLVER_PLATFORM_WINDOWS`, which run C41 has, and not `DLLVER_PLATFORM_NT`.
    const PLATFORM_WINDOWS: u32 = 1;
    if info.is_null() {
        return hr::E_INVALIDARG;
    }
    let size = field!(info, DllVersionInfo.cb_size).read();
    if ![SIZE, SIZE_2].contains(&size) {
        return hr::E_INVALIDARG;
    }
    let mut os = version_info();
    // GetVersionEx answers by the program's manifest; this one does not fail.
    k::RtlGetVersion(GuestPtr::of(&mut os));
    field!(info, DllVersionInfo.major_version).write(os.major_version);
    field!(info, DllVersionInfo.minor_version).write(os.minor_version);
    field!(info, DllVersionInfo.build_number).write(os.build_number);
    field!(info, DllVersionInfo.platform_id).write(PLATFORM_WINDOWS);
    if size == SIZE_2 {
        let info = info.cast::<DllVersionInfo2>();
        field!(info, DllVersionInfo2.flags).write(0);
        let version = u64::from(os.major_version) << 48
            | u64::from(os.minor_version) << 32
            | u64::from(os.build_number & 0xFFFF) << 16;
        field!(info, DllVersionInfo2.version).write(version);
    }
    hr::S_OK
}

/// `SendMessageTimeoutA` or `SendMessageTimeoutW`.
type SendTimeout = fn(Hwnd, u32, WParam, LParam, u32, u32, GuestPtr<usize>) -> LResult;

/// Send a message to every top-level window, but do not wait for one that
/// hangs. The time for each of the others is inferred, and "the return value is
/// not meaningful" (Learn): 0 without memory.
fn broadcast(send: SendTimeout, message: u32, w: WParam, l: LParam) -> LResult {
    const GW_HWNDNEXT: u32 = 2;
    const SMTO_ABORTIFHUNG: u32 = 2;
    const WAIT_MS: u32 = 5000;
    // The windows as they are now: a message may change their order.
    let mut windows: Vec<Hwnd, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let mut window = late::GetTopWindow(Hwnd::NULL);
    while !window.is_null() {
        if windows.try_reserve(1).is_err() {
            return LResult::ZERO;
        }
        windows.push(window);
        window = late::GetWindow(window, GW_HWNDNEXT);
    }
    for &window in &windows {
        send(window, message, w, l, SMTO_ABORTIFHUNG, WAIT_MS, GuestPtr::null());
    }
    LResult::TRUE
}

/// `LRESULT SHSendMessageBroadcastA(UINT uMsg, WPARAM wParam, LPARAM lParam)`
pub extern "system" fn SHSendMessageBroadcastA(message: u32, w: WParam, l: LParam) -> LResult {
    broadcast(late::SendMessageTimeoutA, message, w, l)
}

/// `LRESULT SHSendMessageBroadcastW(UINT uMsg, WPARAM wParam, LPARAM lParam)`
pub extern "system" fn SHSendMessageBroadcastW(message: u32, w: WParam, l: LParam) -> LResult {
    broadcast(late::SendMessageTimeoutW, message, w, l)
}

// At the ordinals that Learn states, 432 and 433.
guest_common::own_entry! { SHSendMessageBroadcastA, SHSendMessageBroadcastW }

// -------------------------------------------------------- ShellMessageBox

/// The text of a string resource, empty when the module does not have it.
fn resource(module: HModule, id: u16) -> Result<Text, NoMemory> {
    // Without a size LoadString gives the resource itself, which is not
    // terminated.
    let mut at = GuestPtr::<u16>::null();
    let n = k::LoadStringW(module, id.into(), GuestPtr::of(&mut at).cast(), 0);
    match usize::try_from(n) {
        Ok(n @ 1..) => u16::copied(GuestSlice::new(at, n)),
        _ => Ok(Text::new()),
    }
}

/// The name of the program's file, which stands for a title that is not given (run C45).
fn program_name() -> Result<Text, NoMemory> {
    /// More than a path of the file system has.
    const MOST: usize = 1024;
    let path = Text::filled(MOST, |to| k::GetModuleFileNameW(HModule::NULL, to.ptr(), to.len() as u32) as usize)?;
    Text::of(file_name(path.units()).iter().copied())
}

/// `FormatMessageA` or `FormatMessageW`.
type FormatMessage<T> = fn(u32, GuestPtr<T>, u32, u32, GuestPtr<GuestPtr<T>>, u32, GuestPtr<GuestPtr<u8>>) -> u32;

/// `text` with `FormatMessage`'s inserts from the variable arguments at `list`: strings
/// of the function's width unless the text says otherwise.
fn formatted<T: Unit>(
    format_message: FormatMessage<T>,
    text: GuestPtr<T>,
    mut list: GuestPtr<u8>,
) -> Result<Text, NoMemory> {
    const FROM_STRING: u32 = 0x400;
    const ALLOCATE_BUFFER: u32 = 0x100;
    let mut made = GuestPtr::<T>::null();
    let (made_at, list_at) = (GuestPtr::of(&mut made), GuestPtr::of(&mut list));
    let n = format_message(FROM_STRING | ALLOCATE_BUFFER, text, 0, 0, made_at, 0, list_at);
    let block = LocalBlock::from_ptr(made);
    if n == 0 {
        // An empty text is no failure.
        return if text.read() == T::NUL { Ok(Text::new()) } else { Err(NoMemory) };
    }
    let block = block.ok_or(NoMemory)?;
    T::copied(T::measure(block.ptr()))
}

/// `text` in the wanted width with a NUL.
fn terminated<T: Unit>(text: &Text) -> Result<Vec<T, ProcessHeap>, NoMemory> {
    T::made(text.units(), |units| {
        let mut own = Vec::new_in(ProcessHeap::new());
        own.try_reserve_exact(units.len() + 1).map_err(|_| NoMemory)?;
        own.extend_from_slice(units);
        own.push(T::NUL);
        Ok(own)
    })?
}

/// What names a text: its number among the module's strings, or itself.
#[derive(Clone, Copy)]
enum Named<S> {
    Resource(u16),
    Text(S),
}

/// Both widths of `ShellMessageBox`. `rest` is where the title stands, with the style and
/// the variable arguments in the slots after it. A string that the module does not have is
/// an empty text, and no text is no box (run C45). The program's name stands for a title that
/// is not given or empty, and never the owner's, as Learn has it (run C47).
fn shell_message_box<T: Unit>(
    format_message: FormatMessage<T>,
    module: HModule,
    owner: Hwnd,
    text: GuestPtr<T>,
    rest: GuestPtr<u8>,
) -> i32 {
    const OUT_OF_MEMORY: Win32 = Win32(14);
    let mut list = va_list(rest);
    let title = ptr::argument::<T>(&mut list);
    let style = list.arg() as u32;
    let inserts = rest.add(2 * size_of::<Ptr>());
    if text.is_null() {
        k::SetLastError(OUT_OF_MEMORY);
        return 0;
    }
    // The title may be bad: it is looked at before there is a text to lose.
    let title = match ptr::resource_id(title) {
        Some(0) => None,
        Some(id) => Some(Named::Resource(id)),
        None => Some(Named::Text(T::measure(title))),
    };
    let made = || {
        let text = match ptr::resource_id(text) {
            None => formatted(format_message, text, inserts)?,
            Some(id) => {
                let own = terminated::<T>(&resource(module, id)?)?;
                // An insert may be bad.
                keeping(own, |own| formatted(format_message, start_of_mut(own), inserts)).1?
            }
        };
        let title = match title {
            Some(Named::Text(title)) => T::copied(title)?,
            Some(Named::Resource(id)) => resource(module, id)?,
            None => Text::new(),
        };
        let title = if title.is_empty() { program_name()? } else { title };
        Ok::<_, NoMemory>((text, title))
    };
    made().map_or(0, |(text, title)| late::MessageBoxW(owner, text.ptr(), title.ptr(), style))
}

/// What `ShellMessageBoxA` does: `int __cdecl (HINSTANCE hAppInst, HWND hWnd,
/// LPCSTR lpcText, LPCSTR lpcTitle, UINT fuStyle, ...)`.
#[cfg_attr(not(windows), allow(dead_code))] // named by ptr.rs's assembly, which is Windows-only
pub extern "system" fn shell_message_box_a(
    module: HModule,
    owner: Hwnd,
    text: GuestPtr<u8>,
    rest: GuestPtr<u8>,
) -> i32 {
    shell_message_box(k::FormatMessageA, module, owner, text, rest)
}

/// What `ShellMessageBoxW` does.
#[cfg_attr(not(windows), allow(dead_code))] // named by ptr.rs's assembly, which is Windows-only
pub extern "system" fn shell_message_box_w(
    module: HModule,
    owner: Hwnd,
    text: GuestPtr<u16>,
    rest: GuestPtr<u8>,
) -> i32 {
    shell_message_box(k::FormatMessageW, module, owner, text, rest)
}

// ------------------------------------------------------ SHMessageBoxCheck

const IDOK: u16 = 1;
const IDCANCEL: u16 = 2;
const TEXT: u16 = 100;
const ICON: u16 = 101;
const CHECK: u16 = 102;
/// Where the suppressed boxes are, below `HKEY_CURRENT_USER` (run C45; Learn has another
/// key above the last one).
const SUPPRESSED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\DontShowMeThisDialogAgain";

/// The buttons of a type: Learn lists three, and Windows shows each of `MessageBox` (run C46).
fn buttons(style: u32) -> Option<&'static [(&'static str, u16)]> {
    Some(match style & 0xF {
        0 => &[("OK", IDOK)],
        1 => &[("OK", IDOK), ("Cancel", IDCANCEL)],
        2 => &[("&Abort", 3), ("&Retry", 4), ("&Ignore", 5)],
        3 => &[("&Yes", 6), ("&No", 7), ("Cancel", IDCANCEL)],
        4 => &[("&Yes", 6), ("&No", 7)],
        5 => &[("&Retry", 4), ("Cancel", IDCANCEL)],
        6 => &[("Cancel", IDCANCEL), ("&Try Again", 10), ("&Continue", 11)],
        _ => return None,
    })
}

/// A `DLGTEMPLATE` with its items; what stands where is [`arrange`]'s.
fn template(list: &[(&str, u16)], icon: bool, text: &[u16], title: &[u16]) -> Result<Template, NoMemory> {
    // WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME | DS_SETFONT |
    // DS_CENTER.
    const DIALOG: u32 = 0x8000_0000 | 0x00C0_0000 | 0x0008_0000 | 0x80 | 0x40 | 0x800;
    const TAB: u32 = 0x1_0000;
    const GROUP: u32 = 0x2_0000;
    const BUTTON: u16 = 0x80;
    const STATIC: u16 = 0x82;
    let mut t = Template(Vec::new_in(ProcessHeap::new()));
    t.double(DIALOG)?;
    t.double(0)?;
    let count = list.len() as u16 + 2 + u16::from(icon);
    t.push([count, 0, 0, 0, 0, 0, 0])?;
    t.push(title.iter().copied().chain([0, 9]))?;
    t.push("Segoe UI\0".encode_utf16())?;
    for (i, (label, id)) in list.iter().enumerate() {
        // BS_DEFPUSHBUTTON on the first, as Learn advises the default answer.
        let style = TAB | if i == 0 { GROUP | 1 } else { 0 };
        t.item(style, *id, BUTTON, label.encode_utf16())?;
    }
    // BS_AUTOCHECKBOX.
    let label = "In the future, do not show me this dialog box";
    t.item(TAB | GROUP | 3, CHECK, BUTTON, label.encode_utf16())?;
    if icon {
        // SS_ICON.
        t.item(3, ICON, STATIC, [])?;
    }
    // SS_NOPREFIX | SS_EDITCONTROL.
    t.item(0x80 | 0x2000, TEXT, STATIC, text.iter().copied())?;
    Ok(t)
}

/// A `DLGTEMPLATE` as it is written.
struct Template(Vec<u16, ProcessHeap>);

impl Template {
    fn push(&mut self, units: impl IntoIterator<Item = u16>) -> Result<(), NoMemory> {
        for u in units {
            self.0.try_reserve(1).map_err(|_| NoMemory)?;
            self.0.push(u);
        }
        Ok(())
    }

    fn double(&mut self, v: u32) -> Result<(), NoMemory> {
        self.push([v as u16, (v >> 16) as u16])
    }

    /// A `DLGITEMTEMPLATE`, which begins at a multiple of 4 bytes.
    fn item(&mut self, style: u32, id: u16, class: u16, text: impl IntoIterator<Item = u16>) -> Result<(), NoMemory> {
        // WS_CHILD | WS_VISIBLE.
        const SHOWN: u32 = 0x5000_0000;
        if self.0.len() % 2 == 1 {
            self.push([0])?;
        }
        self.double(SHOWN | style)?;
        self.double(0)?;
        self.push([0, 0, 0, 0, id, 0xFFFF, class])?;
        self.push(text)?;
        self.push([0, 0])
    }
}

/// `DLGPROC`, whose `INT_PTR` is a message's answer.
pub type DialogProc = extern "system" fn(Hwnd, u32, WParam, LParam) -> LResult;

/// What the dialog is about, for its procedure.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Asked {
    style: u32,
    icon: HIcon,
    text: GuestPtr<u16>,
}

/// A stock icon by its number (`IDI_*`), which `LoadIcon` takes in place of a name.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct IconId(Ptr);

#[cfg(target_arch = "x86")]
impl ptr::Arg32 for IconId {}

/// Put the items of the dialog around its text, measured in its font.
fn arrange(dialog: Hwnd, asked: Asked) {
    const STM_SETICON: u32 = 0x170;
    const GWL_STYLE: i32 = -16;
    const SPI_GETWORKAREA: u32 = 0x30;
    const MARGIN: i32 = 12;
    const GAP: i32 = 6;
    const ICON_SIZE: i32 = 32;
    let dpi = |v: i32| v * late::GetDpiForSystem().max(96) as i32 / 96;
    let (margin, gap) = (dpi(MARGIN), dpi(GAP));
    let item = |id: u16| late::GetDlgItem(dialog, i32::from(id));
    // Width and height of a text of at most 400 pixels in a line.
    let measure = |dc: &WindowDc, text: GuestPtr<u16>, flags: u32| {
        let mut area = Rect { left: 0, top: 0, right: dpi(400), bottom: 0 };
        // DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL.
        late::DrawTextW(dc.get(), text, -1, GuestPtr::of(&mut area), 0x400 | 0x10 | 0x2000 | flags);
        (area.right - area.left, area.bottom - area.top)
    };
    let mut caption = [0u16; 64];
    late::GetWindowTextW(item(CHECK), start_of_mut(&mut caption), caption.len() as i32);
    let dc = WindowDc::of(dialog, window_font(dialog));
    // DT_NOPREFIX.
    let (text_w, text_h) = measure(&dc, asked.text, 0x800);
    // A line's height, by the check box's own text.
    let (check_w, line) = measure(&dc, start_of_mut(&mut caption), 0);
    drop(dc);
    // SWP_NOZORDER | SWP_NOACTIVATE.
    let put = |window: Hwnd, x: i32, y: i32, w: i32, h: i32| late::SetWindowPos(window, Hwnd::NULL, x, y, w, h, 0x14);
    let has_icon = !asked.icon.is_null();
    let size = if has_icon { dpi(ICON_SIZE) } else { 0 };
    let x = margin + if has_icon { size + margin } else { 0 };
    let body = text_h.max(size);
    if has_icon {
        late::SendMessageW(item(ICON), STM_SETICON, WParam::number(asked.icon.wide()), LParam::ZERO);
        put(item(ICON), margin, margin, size, size);
    }
    put(item(TEXT), x, margin + (body - text_h) / 2, text_w, text_h);
    let list = buttons(asked.style).unwrap_or_default();
    let (button_w, button_h) = (dpi(75), line + dpi(10));
    let row = list.len() as i32 * (button_w + gap) - gap;
    // The box itself takes about a line's height beside its text.
    let check_w = check_w + line + gap;
    let inner = (x - margin + text_w).max(row).max(x - margin + check_w);
    let mut y = margin + body + margin;
    for (i, (_, id)) in list.iter().enumerate() {
        put(item(*id), margin + (inner - row) / 2 + i as i32 * (button_w + gap), y, button_w, button_h);
    }
    y += button_h + margin;
    put(item(CHECK), x, y, check_w, line);
    let mut window = Rect { left: 0, top: 0, right: inner + 2 * margin, bottom: y + line + margin };
    late::AdjustWindowRectEx(GuestPtr::of(&mut window), late::GetWindowLongW(dialog, GWL_STYLE) as u32, 0, 0);
    let (w, h) = (window.right - window.left, window.bottom - window.top);
    let mut work = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    late::SystemParametersInfoW(SPI_GETWORKAREA, 0, GuestPtr::of(&mut work), 0);
    let left = work.left + (work.right - work.left - w) / 2;
    let top = work.top + (work.bottom - work.top - h) / 2;
    put(dialog, left.max(work.left), top.max(work.top), w, h);
}

/// The dialog's procedure: it ends with the button, and with the check box in
/// the upper half. Closing it is `Cancel`, or `OK` where that is the only button; a box with
/// neither stays (run C47).
extern "system" fn box_proc(dialog: Hwnd, message: u32, w: WParam, l: LParam) -> LResult {
    const WM_INITDIALOG: u32 = 0x110;
    const WM_COMMAND: u32 = 0x111;
    const BST_CHECKED: u32 = 1;
    match message {
        WM_INITDIALOG => {
            arrange(dialog, l.ptr::<Asked>().read());
            LResult::TRUE
        }
        WM_COMMAND => {
            let has = |id: u16| !late::GetDlgItem(dialog, i32::from(id)).is_null();
            let id = match w.low() {
                IDCANCEL if !has(IDCANCEL) && has(IDOK) => IDOK,
                id @ (1..=7 | 10 | 11) if has(id) => id,
                _ => return LResult::ZERO,
            };
            let checked = late::IsDlgButtonChecked(dialog, i32::from(CHECK)) == BST_CHECKED;
            late::EndDialog(dialog, LResult::number(u64::from(id) | u64::from(checked) << 16));
            LResult::TRUE
        }
        _ => LResult::ZERO,
    }
}

/// The box: its button, and whether it is to be the last one. A type that is none has no box
/// and the answer 0 (run C46), an icon that is none just does not show (run C47). `None` for a
/// dialog that does not come.
fn checked_box(owner: Hwnd, text: &Text, title: &Text, style: u32) -> Result<Option<(i32, bool)>, NoMemory> {
    let icon = match style & 0xF0 {
        // MB_ICONHAND to MB_ICONINFORMATION: IDI_HAND to IDI_ASTERISK.
        s @ (0x10 | 0x20 | 0x30 | 0x40) => late::LoadIconW(HModule::NULL, IconId(32512 + (s >> 4) as Ptr)),
        _ => HIcon::NULL,
    };
    let Some(list) = buttons(style) else {
        k::SetLastError(Win32::INVALID_PARAMETER);
        return Ok(Some((0, false)));
    };
    let mut t = template(list, !icon.is_null(), text.units(), title.units())?;
    let mut asked = Asked { style, icon, text: text.ptr() };
    let (template, asked) = (start_of_mut(&mut t.0), GuestPtr::of(&mut asked));
    let answer = late::DialogBoxIndirectParamW(HModule::NULL, template, owner, FnPtr::of(box_proc), asked);
    Ok(match answer.wide() as u32 {
        0 | u32::MAX => None,
        r => Some(((r & 0xFFFF) as i32, r >> 16 != 0)),
    })
}

widths! {
    /// `int SHMessageBoxCheck(HWND hwnd, LPCTSTR pszText, LPCTSTR pszCaption, UINT
    /// uType, int iDefault, LPCTSTR pszRegVal)`: -1 for a box that does not come. Without a name
    /// there is nothing to remember, and the program's name stands for a title that is not given
    /// or empty (runs C45 and C48).
    fn SHMessageBoxCheckA/SHMessageBoxCheckW(
        owner: Hwnd, text: GuestPtr<T>, title: GuestPtr<T>, style: u32, default: i32, name: GuestPtr<T>,
    ) -> i32 {
        let (text, title, name) = (optional(text), optional(title), optional(name));
        let shown = || {
            let (name, key) = (copied(name)?, Text::of(SUPPRESSED.encode_utf16())?);
            // Asked whether to show it, "yes" without a value.
            if name.as_ref().is_some_and(|name| k::SHRegGetBoolUSValueW(key.ptr(), name.ptr(), 0, 1) == 0) {
                return Ok(Some(default));
            }
            // A NUL that another thread puts in would end a text of the dialog's template
            // early, and the rest of it would be taken for the items.
            let text = copied(text)?.unwrap_or(Text::new()).up_to_nul();
            let title = copied(title)?.map(Text::up_to_nul).filter(|title| !title.is_empty());
            let title = title.map_or_else(program_name, Ok)?;
            let Some((button, last)) = checked_box(owner, &text, &title, style)? else { return Ok(None) };
            if let Some(name) = name.filter(|_| last) {
                // A Boolean that says no to showing the box (run C45).
                const REG_SZ: u32 = 1;
                const SHREGSET_FORCE_HKCU: u32 = 2;
                let no = Text::of("no".encode_utf16())?;
                let (data, size) = (no.ptr().cast(), no.byte_len() as u32);
                k::SHRegSetUSValueW(key.ptr(), name.ptr(), REG_SZ, data, size, SHREGSET_FORCE_HKCU);
            }
            Ok::<_, NoMemory>(Some(button))
        };
        shown().ok().flatten().unwrap_or(FAILED)
    }
}
