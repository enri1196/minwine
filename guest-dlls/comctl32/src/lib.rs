//! Original comctl32 (M9 Task 26, D372, D398): InitCommonControlsEx,
//! DllGetVersion, the image lists and property sheet pages; and (D434) the
//! functions the targets import by ordinal: InitCommonControls, the
//! subclass helpers, LoadIconWithScaleDown, TaskDialogIndirect and
//! TaskDialog.
//!
//! One DLL serves both versions: it behaves as version 6 (6.16) for a
//! process whose manifest depends on Common-Controls 6.0, and as version 5
//! (5.82) otherwise (D372). The functions only version 6 has on Windows
//! (TaskDialog, TaskDialogIndirect, LoadIconWithScaleDown) work in both
//! (D434). D440 adds the window classes Notepad++'s main window needs:
//! SysTabControl32, ToolbarWindow32, tooltips_class32,
//! msctls_statusbar32 and ReBarWindow32, D743 msctls_trackbar32, D1142 the
//! list view, header, tree view and progress bar, D1196 the animation, D1223
//! msctls_updown32 and msctls_hotkey32 and D1224 ComboBoxEx32, registered as
//! the DLL loads (D1231); a family that InitCommonControls or
//! InitCommonControlsEx asks for and has another class still says so. GetMUILanguage and InitMUILanguage (M9 Task 41,
//! D667 item 1) are at Windows' ordinals 38 and 84.
#![no_std]
#![allow(non_snake_case)]

mod animate;
mod block;
mod comboex;
mod ctl;
mod data;
mod draw;
mod handle;
mod header;
mod hotkey;
mod icon;
mod imagelist;
mod imports;
mod listview;
mod progress;
mod ptr;
mod rebar;
mod status;
mod subclass;
mod tab;
mod taskdialog;
mod text;
mod tip;
mod toolbar;
mod tooltip;
mod trackbar;
mod treeview;
mod updown;
mod window;

use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use guest_common::field;
use guest_common::handles::{HandleTable, Owner};
use guest_common::ptr::{GuestPtr, start_of};
use handle::{HActCtx, HModule, Hwnd};
use imports::{self as im, HeapBlock};
use nt_types::Ptr;
use nt_types::abi::{ActCtxSectionKeyedData, DllVersionInfo, InitCommonControlsEx as Icc, Peb, PropSheetPageW};
use window::{LParam, callback};

// The forwarders of exports.def: `_TrackMouseEvent` is user32's
// TrackMouseEvent (M9 Task 28, D365, D430).
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);

// Windows' ordinals (Notepad++ and SumatraPDF import these by ordinal).
// Export `name` at its ordinal (D434, as oleaut32 does, D321): rustc would
// export a `#[no_mangle]` function itself at an ordinal of its own
// choosing, so each of these is an assembly label that jumps to the Rust
// function, and `exports.def`'s `name @N` line makes guest-build's
// `-export:name,@N` directive export that label.
guest_common::own_entry! {
    InitCommonControls => init_common_controls,
    TaskDialog => taskdialog::TaskDialog,
    TaskDialogIndirect => taskdialog::TaskDialogIndirect,
    LoadIconWithScaleDown => icon::LoadIconWithScaleDown,
    SetWindowSubclass => subclass::SetWindowSubclass,
    GetWindowSubclass => subclass::GetWindowSubclass,
    RemoveWindowSubclass => subclass::RemoveWindowSubclass,
    DefSubclassProc => subclass::DefSubclassProc,
    GetMUILanguage => get_mui_language,
    InitMUILanguage => init_mui_language,
}

const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;

/// The DLL's module handle: the instance its window classes have.
static INSTANCE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn instance() -> HModule {
    HModule::from_wide(INSTANCE.load(Ordering::Relaxed))
}

extern "system" fn dll_main(instance: Ptr, reason: u32, reserved: Ptr) -> u32 {
    match reason {
        DLL_PROCESS_ATTACH => {
            INSTANCE.store(nt_types::wide(instance), Ordering::Relaxed);
            note_activated_context();
            register_at_load();
        }
        // The process goes on without the DLL.
        DLL_PROCESS_DETACH if reserved == 0 => unregister(),
        _ => {}
    }
    1
}

// ------------------------------------------------------------ flat scroll bars

/// `BOOL InitializeFlatSB(HWND)`: FALSE, as with visual styles (Learn). No
/// window has flat scroll bars, so the other `FlatSB_*` functions are
/// user32's standard ones, which Learn has them call then (`exports.def`).
#[unsafe(no_mangle)]
pub extern "system" fn InitializeFlatSB(_window: Hwnd) -> i32 {
    0
}

/// `BOOL FlatSB_SetScrollProp(HWND, UINT index, INT_PTR value, BOOL redraw)`:
/// FALSE without flat scroll bars.
#[unsafe(no_mangle)]
pub extern "system" fn FlatSB_SetScrollProp(_window: Hwnd, _index: u32, _value: LParam, _redraw: u32) -> u32 {
    0
}

/// `BOOL FlatSB_GetScrollProp(HWND, int index, LPINT)`: FALSE without flat
/// scroll bars.
#[unsafe(no_mangle)]
pub extern "system" fn FlatSB_GetScrollProp(_window: Hwnd, _index: i32, _out: GuestPtr<i32>) -> u32 {
    0
}

/// `HRESULT UninitializeFlatSB(HWND)`: S_FALSE, there are none to remove.
#[unsafe(no_mangle)]
pub extern "system" fn UninitializeFlatSB(_window: Hwnd) -> u32 {
    1
}

// ------------------------------------------------------------ diagnostics

pub(crate) use guest_common::log::log;

// ------------------------------------------------------------ the version

/// 0 not yet known, 5 or 6.
static VERSION: AtomicU32 = AtomicU32::new(0);

const COMMON_CONTROLS: &str = "Microsoft.Windows.Common-Controls";

/// Version 6 when the process's own context (its manifest,
/// `PEB.ActivationContextData`, D314) holds Common-Controls 6 (D372).
pub(crate) fn v6() -> bool {
    match VERSION.load(Ordering::Relaxed) {
        0 => {
            let v = if manifest_v6() { 6 } else { 5 };
            VERSION.store(v, Ordering::Relaxed);
            v == 6
        }
        v => v == 6,
    }
}

fn manifest_v6() -> bool {
    use manifest::blob::{Blob, S_ASSEMBLY};
    let a = field!(ptr::peb(), Peb.activation_context_data).read();
    if a == 0 {
        return false;
    }
    let Ok(blob) = Blob::new(ptr::bytes(nt_types::wide(a), ptr::activation_context_total(nt_types::wide(a)) as usize))
    else {
        return false;
    };
    (0..blob.count(S_ASSEMBLY)).any(|i| {
        let asm = blob.assembly(i);
        asm.version[0] == 6
            && blob.units(asm.name).map(|u| u as u8 | 0x20).eq(COMMON_CONTROLS.bytes().map(|b| b | 0x20))
    })
}

/// The activated-context diagnostic was written.
static CONTEXT_NOTED: AtomicBool = AtomicBool::new(false);

/// D372: one copy per process follows the process's manifest. Loaded while
/// a context of the caller's own redirects comctl32.dll (CreateActCtx and
/// ActivateActCtx at run time) without a version 6 manifest, the program
/// gets version 5: the diagnostic says so.
pub(crate) fn note_activated_context() {
    if v6() || CONTEXT_NOTED.load(Ordering::Relaxed) {
        return;
    }
    let mut active = HActCtx::NULL;
    if im::GetCurrentActCtx(GuestPtr::of(&mut active)) == 0 || active.is_null() {
        return;
    }
    // The 112-byte form, which ends after AssemblyMetadata.
    let mut data = ActCtxSectionKeyedData { cb_size: size_of::<ActCtxSectionKeyedData>() as u32, ..Default::default() };
    let name: [u16; 13] = [99, 111, 109, 99, 116, 108, 51, 50, 46, 100, 108, 108, 0];
    // FIND_ACTCTX_SECTION_KEY_RETURN_HACTCTX, the DLL redirection section.
    if im::FindActCtxSectionStringW(1, GuestPtr::null(), 2, start_of(&name), GuestPtr::of(&mut data)) != 0 {
        let found = HActCtx::new(data.act_ctx);
        if found == active && !CONTEXT_NOTED.swap(true, Ordering::Relaxed) {
            log(&[b"comctl32: loaded under an activated context; this process has no Common-Controls 6 manifest, \
                     so comctl32 is version 5.82 (D372)"]);
        }
        if !found.is_null() {
            im::ReleaseActCtx(found);
        }
    }
    im::ReleaseActCtx(active);
}

/// `HRESULT DllGetVersion(DLLVERSIONINFO *)`: 6.16 or 5.82 (run r3
/// `cc-v6-version`, `cc-v5-version`), build 10586 for both, as 10.0.26100
/// answers (native run r1 of `m9_version_probe`, `comctl-default-version`
/// and `comctl-v6-version`, D598), DLLVER_PLATFORM_NT; a DLLVERSIONINFO2
/// also gets its packed version.
#[unsafe(no_mangle)]
pub extern "system" fn DllGetVersion(info: GuestPtr<DllVersionInfo>) -> u32 {
    note_activated_context();
    let (major, minor) = if v6() { (6, 16) } else { (5, 82) };
    guest_common::dllversion::answer(info.arg(), (major, minor, 10586))
}

// ------------------------------------------------------------ classes

/// The ICC_* families (ICC_LISTVIEW_CLASSES to ICC_LINK_CLASS) and the
/// classes Learn lists for each (INITCOMMONCONTROLSEX), as bits of
/// [`CLASSES`].
const FAMILIES: [(u32, u32); 15] = [
    (0x1, LISTVIEW | HEADER),
    (0x2, TREEVIEW | TOOLTIPS),
    (0x4, TOOLBAR | STATUS | TRACKBAR | TOOLTIPS),
    (0x8, TAB | TOOLTIPS),
    (0x10, UPDOWN),
    (0x20, PROGRESS),
    (0x40, HOTKEY),
    (0x80, ANIMATE),
    (0x100, DATE),
    (0x200, COMBOEX),
    (0x400, REBAR),
    (0x800, IPADDRESS),
    (0x1000, PAGER),
    (0x2000, NATIVEFONT),
    (0x8000, LINK),
];

const TAB: u32 = 1 << 0;
const TOOLTIPS: u32 = 1 << 1;
const TOOLBAR: u32 = 1 << 2;
const STATUS: u32 = 1 << 3;
const REBAR: u32 = 1 << 4;
const LISTVIEW: u32 = 1 << 5;
const HEADER: u32 = 1 << 6;
const TREEVIEW: u32 = 1 << 7;
const TRACKBAR: u32 = 1 << 8;
const UPDOWN: u32 = 1 << 9;
const PROGRESS: u32 = 1 << 10;
const HOTKEY: u32 = 1 << 11;
const ANIMATE: u32 = 1 << 12;
const DATE: u32 = 1 << 13;
const COMBOEX: u32 = 1 << 14;
const IPADDRESS: u32 = 1 << 15;
const PAGER: u32 = 1 << 16;
const NATIVEFONT: u32 = 1 << 17;
const LINK: u32 = 1 << 18;

/// A class's registration.
type Register = Option<fn() -> bool>;

/// The classes: their names and, for those minwine has (D440), how to
/// register them.
const CLASSES: [(u32, &[u8], Register); 19] = [
    (TAB, b"SysTabControl32", Some(ctl::register::<tab::TabCtl>)),
    (TOOLTIPS, b"tooltips_class32", Some(ctl::register::<tooltip::Tooltip>)),
    (TOOLBAR, b"ToolbarWindow32", Some(ctl::register::<toolbar::Toolbar>)),
    (STATUS, b"msctls_statusbar32", Some(ctl::register::<status::Status>)),
    (REBAR, b"ReBarWindow32", Some(ctl::register::<rebar::Rebar>)),
    (LISTVIEW, b"SysListView32", Some(listview::register)),
    (HEADER, b"SysHeader32", Some(ctl::register::<header::Header>)),
    (TREEVIEW, b"SysTreeView32", Some(ctl::register::<treeview::TreeView>)),
    (TRACKBAR, b"msctls_trackbar32", Some(ctl::register::<trackbar::Trackbar>)),
    (UPDOWN, b"msctls_updown32", Some(ctl::register::<updown::Arrows>)),
    (PROGRESS, b"msctls_progress32", Some(ctl::register::<progress::Bar>)),
    (HOTKEY, b"msctls_hotkey32", Some(ctl::register::<hotkey::HotKey>)),
    (ANIMATE, b"SysAnimate32", Some(ctl::register::<animate::Animation>)),
    (DATE, b"SysDateTimePick32 SysMonthCal32", None),
    (COMBOEX, b"ComboBoxEx32", Some(ctl::register::<comboex::ComboEx>)),
    (IPADDRESS, b"SysIPAddress32", None),
    (PAGER, b"SysPager", None),
    (NATIVEFONT, b"NativeFontCtl", None),
    (LINK, b"SysLink", None),
];

/// ICC_STANDARD_CLASSES: user32's Button, Static, Edit, ListBox, ComboBox
/// and ScrollBar, which exist already.
const ICC_STANDARD_CLASSES: u32 = 0x4000;
/// The families version 5.82 does not know: InitCommonControlsEx is FALSE
/// there (run r3 `cc-init 0 12345` with ICC_STANDARD_CLASSES asked).
const V6_FAMILIES: u32 = ICC_STANDARD_CLASSES | 0x8000;

/// Classes already registered, and classes already named in a
/// diagnostic.
static REGISTERED: AtomicU32 = AtomicU32::new(0);
static NOTED: AtomicU32 = AtomicU32::new(0);

/// `BOOL InitCommonControlsEx(const INITCOMMONCONTROLSEX *)` (D372,
/// D440): dwSize must be 8 (run r3 `cc-init-bad-size 0 12345`); unknown
/// bits are accepted (`cc-init-unknown-class 1`). The classes of the
/// families asked for (Learn's lists) that minwine has are there since the
/// DLL loaded (D1231); TRUE when all of them are. A class minwine does not have makes it FALSE with
/// ERROR_NOT_SUPPORTED and a diagnostic naming it. The standard classes
/// are user32's; version 6 then leaves ERROR_CLASS_ALREADY_EXISTS, as r3
/// shows (`cc-init 1 1410`); version 5.82 does not know them (FALSE, the
/// error untouched).
#[unsafe(no_mangle)]
pub extern "system" fn InitCommonControlsEx(p: GuestPtr<Icc>) -> u32 {
    note_activated_context();
    // dwSize first, then dwICC only once it says 8, as before.
    if field!(p, Icc.size).read() != size_of::<Icc>() as u32 {
        return 0;
    }
    let icc = field!(p, Icc.icc).read();
    if !register_families(icc, b"InitCommonControlsEx") {
        ptr::set_last_error(ERROR_NOT_SUPPORTED);
        return 0;
    }
    if icc & V6_FAMILIES != 0 && !v6() {
        return 0;
    }
    if icc & ICC_STANDARD_CLASSES != 0 {
        ptr::set_last_error(ERROR_CLASS_ALREADY_EXISTS);
    }
    1
}

/// Class `bit` is registered, now if not before.
fn registered(bit: u32, register: fn() -> bool) -> bool {
    if REGISTERED.load(Ordering::Relaxed) & bit == 0 && register() {
        REGISTERED.fetch_or(bit, Ordering::Relaxed);
    }
    REGISTERED.load(Ordering::Relaxed) & bit != 0
}

/// Every class minwine has, as the DLL loads: Windows has the up-down, hot key
/// and extended combo box classes before any InitCommonControlsEx (run
/// 51756426351); that it has the others then too is inferred (D1231).
fn register_at_load() {
    let e = ptr::last_error();
    for (bit, _, register) in CLASSES {
        if let Some(f) = register {
            registered(bit, f);
        }
    }
    ptr::set_last_error(e);
}

/// The classes gone with the DLL, whose procedures they have (Learn,
/// RegisterClassEx: a DLL must unregister its own when it is unloaded).
fn unregister() {
    let had = REGISTERED.swap(0, Ordering::Relaxed);
    for (_, name, _) in CLASSES.iter().filter(|(bit, _, _)| had & bit != 0) {
        let mut wide = [0u16; 24];
        wide.iter_mut().zip(name.iter()).for_each(|(w, &b)| *w = b.into());
        im::UnregisterClassW(start_of(&wide), instance());
    }
}

/// The classes of the families in `icc` are registered; false when one has no
/// class in minwine (one line names the classes not named before, D66).
fn register_families(icc: u32, caller: &[u8]) -> bool {
    let wanted: u32 = FAMILIES.iter().filter(|(bit, _)| icc & bit != 0).fold(0, |a, (_, c)| a | c);
    let mut missing = 0;
    for (bit, _, reg) in CLASSES {
        if wanted & bit == 0 {
            continue;
        }
        match reg {
            Some(f) if registered(bit, f) => {}
            _ => missing |= bit,
        }
    }
    if missing == 0 {
        return true;
    }
    let new = missing & !NOTED.fetch_or(missing, Ordering::Relaxed);
    if new != 0 {
        let mut line = [0u8; 200];
        let mut n = 0;
        for (bit, name, _) in CLASSES {
            if new & bit != 0 {
                for &b in name.iter().chain(b" ") {
                    if n < line.len() {
                        line[n] = b;
                        n += 1;
                    }
                }
            }
        }
        log(&[b"comctl32: ", caller, b": no window class yet for ", &line[..n], b"(D372, D440)"]);
    }
    false
}

/// ICC_WIN95_CLASSES: the families InitCommonControls registers.
const ICC_WIN95_CLASSES: u32 = 0xFF;

/// `void InitCommonControls(void)`, ordinal 17 (D434, D440): registers
/// the ICC_WIN95_CLASSES families' classes minwine has, with
/// InitCommonControlsEx's diagnostic for the others; it has no result and
/// leaves the last error alone.
pub extern "system" fn init_common_controls() {
    note_activated_context();
    let e = ptr::last_error();
    register_families(ICC_WIN95_CLASSES, b"InitCommonControls");
    ptr::set_last_error(e);
}

// ------------------------------------------------------------ property sheet pages

guest_common::handle_types! {
    /// `HPROPSHEETPAGE`: the address of the page's copy.
    HPropSheetPage;
}

/// The live pages, owned by the table, each one's handle its copy's address:
/// a stale or foreign handle finds nothing.
static PAGES: HandleTable<Page, 1024, HPropSheetPage> = HandleTable::new();

const PAGE: u64 = u64::from_le_bytes(*b"MWPSPAGE");
const PSP_USETITLE: u32 = 0x8;
const PSP_USEREFPARENT: u32 = 0x40;
const PSP_USECALLBACK: u32 = 0x80;
const PSP_USEHEADERTITLE: u32 = 0x1000;
const PSP_USEHEADERSUBTITLE: u32 = 0x2000;
const PSPCB_ADDREF: u32 = 0;
const PSPCB_RELEASE: u32 = 1;

/// `LPFNPSPCALLBACK`.
type PageCallback = extern "system" fn(Hwnd, u32, GuestPtr<PropSheetPageW>) -> u32;

/// A page's block: the magic, then the copy of the program's page, whose
/// address is the handle. Only the copy's first `dwSize` bytes exist (the
/// block is 8 + `dwSize` bytes, as before), so the copy is reached only by
/// field, never read or written whole.
#[repr(C)]
struct PageBlock {
    magic: u64,
    page: PropSheetPageW,
}

/// The block's header: the handle's distance from the block.
const PAGE_HEADER: u64 = offset_of!(PageBlock, page) as u64;
const _: () = assert!(PAGE_HEADER == 8);

/// A page and its own copies of its strings, freed when dropped.
struct Page {
    block: HeapBlock,
    size: u32,
    /// Its `PSP_*` flags when it was made: which strings are its own.
    flags: u32,
}

impl Owner for Page {
    fn handle(&self) -> u64 {
        self.at().addr()
    }
}

impl Page {
    /// A copy of the program's `p`, `size` bytes, with its own strings;
    /// `None` without memory.
    fn copy(p: GuestPtr<PropSheetPageW>, size: u32) -> Option<Page> {
        let block = HeapBlock::new_zeroed(PAGE_HEADER + u64::from(size))?;
        let b = GuestPtr::<PageBlock>::new(block.addr());
        let page = field!(b, PageBlock.page);
        field!(b, PageBlock.magic).write(PAGE);
        // The program's page, as far as its dwSize.
        ptr::copy(page.addr(), p.addr(), u64::from(size));
        let page = Page { block, size, flags: field!(page, PropSheetPageW.flags).read() };
        for at in page.strings() {
            let units = ptr::wide_str(at.read()).iter();
            // The page's: its `drop` takes it back.
            at.write(GuestPtr::new(HeapBlock::from_units(units).map_or(0, HeapBlock::into_raw)));
        }
        Some(page)
    }

    /// The copy.
    fn at(&self) -> GuestPtr<PropSheetPageW> {
        field!(GuestPtr::<PageBlock>::new(self.block.addr()), PageBlock.page)
    }

    /// The string fields the page keeps its own copy of: a pointer (not a
    /// resource id) under its flag, the header strings only from V2 on.
    fn strings(&self) -> impl Iterator<Item = GuestPtr<GuestPtr<u16>>> {
        let (page, flags) = (self.at(), self.flags);
        let v2 = self.size >= PropSheetPageW::SIZE_V2;
        [
            (field!(page, PropSheetPageW.title), flags & PSP_USETITLE != 0),
            (field!(page, PropSheetPageW.header_title), v2 && flags & PSP_USEHEADERTITLE != 0),
            (field!(page, PropSheetPageW.header_subtitle), v2 && flags & PSP_USEHEADERSUBTITLE != 0),
        ]
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(at, _)| at.cast())
        .filter(|at: &GuestPtr<GuestPtr<u16>>| at.read().addr() > 0xFFFF)
    }

    /// PSP_USEREFPARENT: the program's count of its pages.
    fn count(flags: u32, page: GuestPtr<PropSheetPageW>, by: u32) {
        let count = GuestPtr::<u32>::new(nt_types::wide(field!(page, PropSheetPageW.ref_parent).read()));
        if flags & PSP_USEREFPARENT != 0 && !count.is_null() {
            count.write(count.read().wrapping_add(by));
        }
    }

    /// PSP_USECALLBACK: tell the program `what`.
    fn call(flags: u32, page: GuestPtr<PropSheetPageW>, what: u32) {
        if flags & PSP_USECALLBACK != 0
            && let Some(f) = callback::<PageCallback>(field!(page, PropSheetPageW.callback).read())
        {
            f.call((Hwnd::NULL, what, page));
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.strings().for_each(|at| drop(HeapBlock::from_raw(at.read().addr())));
    }
}

/// `HPROPSHEETPAGE CreatePropertySheetPageW(LPCPROPSHEETPAGEW)` (D372):
/// a copy of the page (its V1 to V4 size; any other size is NULL, run r3
/// `cc-psp-create-bad-size 0`) with its own copies of the title strings;
/// PSP_USEREFPARENT counts on, PSP_USECALLBACK gets PSPCB_ADDREF. The
/// handle is the copy, after an 8-byte header.
#[unsafe(no_mangle)]
pub extern "system" fn CreatePropertySheetPageW(p: GuestPtr<PropSheetPageW>) -> HPropSheetPage {
    if p.is_null() {
        return HPropSheetPage::NULL;
    }
    let size = field!(p, PropSheetPageW.size).read();
    if !PropSheetPageW::is_size(size) {
        return HPropSheetPage::NULL;
    }
    let Some(page) = Page::copy(p, size) else {
        ptr::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
        return HPropSheetPage::NULL;
    };
    let flags = page.flags;
    // The table's until DestroyPropertySheetPage.
    match PAGES.insert(page) {
        Ok(h) => {
            let page = GuestPtr::new(h.wide());
            Page::count(flags, page, 1);
            Page::call(flags, page, PSPCB_ADDREF);
            h
        }
        Err(_) => {
            ptr::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
            HPropSheetPage::NULL
        }
    }
}

/// `BOOL DestroyPropertySheetPage(HPROPSHEETPAGE)`: PSPCB_RELEASE, the
/// parent's count back, the copy freed (run r3 `cc-psp-destroy 1`); a
/// handle that is no page is FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn DestroyPropertySheetPage(h: HPropSheetPage) -> u32 {
    let Some(page) = PAGES.remove(h) else { return 0 };
    Page::call(page.flags, page.at(), PSPCB_RELEASE);
    Page::count(page.flags, page.at(), u32::MAX);
    1
}

// ------------------------------------------------------------ MUI language (D667 item 1)

/// The LANGID `InitMUILanguage` set for the process: what comctl32 loads
/// its resources in. 0 until set, as native run r2 shows
/// (`comctl-initial lang=0x0`).
static MUI_LANGUAGE: AtomicU32 = AtomicU32::new(0);

/// `void InitMUILanguage(LANGID uiLang)` (ordinal 84)
pub extern "system" fn init_mui_language(lang: u16) {
    MUI_LANGUAGE.store(u32::from(lang), Ordering::Relaxed);
}

/// `LANGID GetMUILanguage(void)` (ordinal 38): what `InitMUILanguage` set.
pub extern "system" fn get_mui_language() -> u16 {
    MUI_LANGUAGE.load(Ordering::Relaxed) as u16
}
