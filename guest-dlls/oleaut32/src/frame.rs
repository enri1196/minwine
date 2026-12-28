//! `OleCreatePropertyFrame` and `OleCreatePropertyFrameIndirect`: the dialog
//! box around the property pages of some objects (D1321).
//!
//! The pages are the program's classes (`IPropertyPage`). The frame is a
//! dialog box of its own with a tab for each and the buttons of a property
//! sheet, and runs until one of them closes it.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use com::guid::of;
use com::hr;
use guest_common::field;
use guest_common::interface;
use guest_common::object::{self, Answer, Class, Com, FALSE, OK, Shared, code, create, read_guid, received};
use guest_common::ptr::{GuestPtr, addr_of, write_ptr, write_u32};
use guest_common::sync::SpinLock;
use nt_types::abi::{
    IPerPropertyBrowsingVtbl, IPropertyPage2Vtbl, IPropertyPageSiteVtbl, InitCommonControlsEx, Msg, NmHdr,
    NonClientMetricsW, OcpfiParams, Point, PropPageInfo, Rect, Size, TcItemW,
};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::base::{HEAP, Vector, append, place, push, text, with_nul};
use crate::class;
use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::late::{comctl32, user32};
use crate::system::Key;

const fn page_iid(d1: u32) -> [u8; 16] {
    of(d1, 0xBAB4, 0x101A, [0xB6, 0x9C, 0x00, 0xAA, 0x00, 0x34, 0x1D, 0x07])
}
const IID_IPROPERTYPAGESITE: [u8; 16] = page_iid(0xB196_B28C);
const IID_IPROPERTYPAGE: [u8; 16] = page_iid(0xB196_B28D);
const IID_IPROPERTYPAGE2: [u8; 16] = of(0x01E4_4665, 0x24AC, 0x101B, [0x84, 0xED, 0x08, 0x00, 0x2B, 0x2E, 0xC7, 0x13]);
const IID_IPERPROPERTYBROWSING: [u8; 16] =
    of(0x376B_D3AA, 0x3845, 0x101B, [0x84, 0xED, 0x08, 0x00, 0x2B, 0x2E, 0xC7, 0x13]);

const DISPID_UNKNOWN: i32 = -1;

// The controls. A property sheet's tab control and "Apply" have these numbers.
const OK_BUTTON: u16 = 1;
const CANCEL: u16 = 2;
const HELP: u16 = 9;
const TABS: u16 = 0x3020;
const APPLY: u16 = 0x3021;

const WM_NULL: u32 = 0;
const WM_DESTROY: u32 = 2;
const WM_CLOSE: u32 = 0x10;
const WM_QUIT_ANSWER: i32 = 0;
const WM_NOTIFY: u32 = 0x4E;
const WM_KEYFIRST: u32 = 0x100;
const WM_KEYLAST: u32 = 0x109;
const WM_INITDIALOG: u32 = 0x110;
const WM_COMMAND: u32 = 0x111;
/// The frame's own: a page's state has changed (`PROPPAGESTATUS_*`).
const WM_PAGE_STATUS: u32 = 0x8001;

const TCM_INSERTITEMW: u32 = 0x133E;
const TCM_GETCURSEL: u32 = 0x130B;
const TCM_SETCURSEL: u32 = 0x130C;
const TCM_ADJUSTRECT: u32 = 0x1328;
const TCN_SELCHANGE: u32 = 0u32.wrapping_sub(551);

const SW_HIDE: u32 = 0;
const SW_SHOW: u32 = 5;
const SWP_NOSIZE: u32 = 1;
const SWP_NOMOVE: u32 = 2;
const SWP_NOZORDER: u32 = 4;
const SWP_NOACTIVATE: u32 = 0x10;

/// What `IPropertyPageSite::OnStatusChange` may say.
mod status {
    pub const DIRTY: u32 = 1;
    pub const VALIDATE: u32 = 2;
    pub const CLEAN: u32 = 4;
}

// ------------------------------------------------------------ the pages' site

/// `IPropertyPageSite`, which the pages of a frame share.
struct Site {
    lcid: u32,
    /// The dialog box while there is one.
    window: AtomicU64,
}

impl Class for Site {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [SiteVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IPROPERTYPAGESITE).then_some(0)
    }
}

interface! {
    SiteVt: IPropertyPageSiteVtbl for Site[0] {
        fn on_status_change(s, flags: u32) {
            if flags == 0 || flags & !(status::DIRTY | status::VALIDATE | status::CLEAN) != 0 {
                return Err(hr::E_INVALIDARG);
            }
            send(s.window.load(Ordering::Relaxed), WM_PAGE_STATUS, flags.into(), 0);
            OK
        }
        fn get_locale_id(s, out: P) {
            write_u32(place(out)?, s.lcid);
            OK
        }
        fn get_page_container(s, out: P) {
            // Learn: there is no interface for it, so it always fails.
            write_ptr(place(out)?, 0);
            Err(hr::E_NOTIMPL)
        }
        fn translate_accelerator(s, msg: P) {
            let window = s.window.load(Ordering::Relaxed);
            let done = window != 0 && user32::IsDialogMessageW(window as SPtr, narrow(place(msg)?)).unwrap_or(0) != 0;
            if done { OK } else { FALSE }
        }
    }
}

// ------------------------------------------------------------ a page

struct Page {
    page: Com,
    class: [u8; 16],
    title: Vector<u16>,
    size: Size,
    /// Its window was made.
    active: AtomicBool,
}

impl Page {
    /// The page of `class`, which knows its site and its objects.
    fn open(class: [u8; 16], site: &Shared<Site>, count: u32, objects: u64) -> Result<Page, u32> {
        const CLSCTX_INPROC_SERVER: u32 = 1;
        let (mut id, mut iid) = (class, IID_IPROPERTYPAGE);
        let page = received(|out| {
            let (id, iid) = (GuestPtr::of(&mut id), GuestPtr::of(&mut iid));
            object::check(k::CoCreateInstance(id, GuestPtr::null(), CLSCTX_INPROC_SERVER, iid, GuestPtr::new(out)))
        })?;
        guest_common::invoke!(page.addr(), IPropertyPage2Vtbl.set_page_site(&site.interface(0)))?;
        let mut p = Page { page, class, title: Vector::new_in(HEAP), size: Size::default(), active: false.into() };
        match p.learn().and_then(|()| {
            guest_common::invoke!(p.page.addr(), IPropertyPage2Vtbl.set_objects(count, objects)).map(drop)
        }) {
            Ok(()) => Ok(p),
            Err(e) => {
                p.close();
                Err(e)
            }
        }
    }

    /// What it says of itself. Its texts are the caller's to free.
    fn learn(&mut self) -> Result<(), u32> {
        let mut i = PropPageInfo { cb: size_of::<PropPageInfo>() as u32, ..Default::default() };
        guest_common::invoke!(self.page.addr(), IPropertyPage2Vtbl.get_page_info(addr_of(&mut i)))?;
        let [title, _doc, _help] =
            [i.title, i.doc_string, i.help_file].map(|p| CoTaskBlock::from_raw(wide(p)).map(|b| (wide(p), b)));
        if let Some((p, _)) = &title {
            self.title = text(*p)?;
        }
        self.size = Size { cx: i.size.cx.clamp(0, LARGEST), cy: i.size.cy.clamp(0, LARGEST) };
        Ok(())
    }

    fn show(&self, how: u32) {
        // A page that cannot be hidden or shown is not the frame's to mend.
        let _ = guest_common::invoke!(self.page.addr(), IPropertyPage2Vtbl.show(how));
    }

    fn is_dirty(&self) -> bool {
        self.active.load(Ordering::Relaxed)
            && guest_common::invoke!(self.page.addr(), IPropertyPage2Vtbl.is_page_dirty()) == OK
    }

    /// The page lets go of its window, the objects and the frame.
    fn close(&self) {
        let p = self.page.addr();
        if self.active.swap(false, Ordering::Relaxed) {
            let _ = guest_common::invoke!(p, IPropertyPage2Vtbl.deactivate());
        }
        let _ = guest_common::invoke!(p, IPropertyPage2Vtbl.set_objects(0u32, 0u64));
        let _ = guest_common::invoke!(p, IPropertyPage2Vtbl.set_page_site(0u64));
    }

    /// `IPropertyPage::Help` with the folder of its help: Learn has it in the
    /// class's `HelpDir`, or it is where the server's file is. There is no
    /// help system to go to when the page has no help of its own.
    fn help(&self) -> Result<(), u32> {
        let id = com::guid::format(&self.class);
        let value = |sub: &str| -> Result<Option<Vector<u16>>, u32> {
            let key = class::joined(&[&class::text("CLSID\\")?, &id[..id.len() - 1], &class::text(sub)?])?;
            Ok(Key::open(crate::handle::HKey::CLASSES_ROOT, &key[..key.len() - 1]).and_then(|k| k.value()))
        };
        let folder = match value("\\HelpDir")? {
            Some(f) => f,
            None => {
                let mut f = value("\\InprocServer32")?.unwrap_or(Vector::new_in(HEAP));
                let name = f.iter().rposition(|&c| c == u16::from(b'\\')).map_or(0, |i| i + 1);
                f.truncate(name);
                f
            }
        };
        let folder = with_nul(&folder)?;
        guest_common::invoke!(self.page.addr(), IPropertyPage2Vtbl.help(folder.as_ptr() as u64)).map(drop)
    }
}

/// No page is larger than this, whatever it says.
const LARGEST: i32 = 0x4000;

// ------------------------------------------------------------ the frame

struct Frame {
    pages: Vector<Page>,
    /// Where the pages are in the dialog box.
    area: SpinLock<Rect>,
    /// The page that is seen; past the last one for none.
    shown: AtomicU32,
    done: AtomicBool,
}

impl Class for Frame {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [object::inner_vtable::<Self>()]
    }
    fn find(&self, _iid: &[u8; 16]) -> Option<usize> {
        None
    }
}

fn send(window: u64, message: u32, w: u64, l: u64) -> u64 {
    match window {
        0 => 0,
        h => user32::SendMessageW(h as SPtr, message, narrow(w), l as SPtr).map_or(0, wide_s),
    }
}

fn control(window: u64, id: u16) -> u64 {
    user32::GetDlgItem(window as SPtr, id.into()).map_or(0, wide_s)
}

fn enable(window: u64, on: bool) {
    user32::EnableWindow(window as SPtr, on.into());
}

impl Frame {
    fn page(&self) -> Option<&Page> {
        self.pages.get(self.shown.load(Ordering::Relaxed) as usize)
    }

    /// Show page `i`. The others keep their windows, and what the user
    /// changed there, until the frame is closed (Learn leaves it to the frame).
    fn turn_to(&self, window: u64, i: usize) -> Result<(), u32> {
        let before = self.shown.load(Ordering::Relaxed) as usize;
        let Some(p) = self.pages.get(i).filter(|_| i != before) else { return Ok(()) };
        if !p.active.load(Ordering::Relaxed) {
            let mut area = self.area.with(|a| *a);
            guest_common::invoke!(p.page.addr(), IPropertyPage2Vtbl.activate(window, addr_of(&mut area), 1u32))?;
            p.active.store(true, Ordering::Relaxed);
        }
        if let Some(old) = self.pages.get(before) {
            old.show(SW_HIDE);
        }
        self.shown.store(i as u32, Ordering::Relaxed);
        // The page lies on the tab control.
        const HWND_BOTTOM: SPtr = 1;
        let tabs = control(window, TABS);
        send(tabs, TCM_SETCURSEL, i as u64, 0);
        user32::SetWindowPos(tabs as SPtr, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
        p.show(SW_SHOW);
        self.look(window);
        Ok(())
    }

    /// "Apply" can be pressed while a page has changes.
    fn look(&self, window: u64) {
        enable(control(window, APPLY), self.pages.iter().any(Page::is_dirty));
    }

    /// Apply what was changed; `false` when a page cannot, which is shown.
    fn apply(&self, window: u64) -> bool {
        let failed = self
            .pages
            .iter()
            .position(|p| p.is_dirty() && guest_common::invoke!(p.page.addr(), IPropertyPage2Vtbl.apply()).is_err());
        if let Some(i) = failed {
            let _ = self.turn_to(window, i);
        }
        self.look(window);
        failed.is_none()
    }

    fn finish(&self, window: u64) {
        self.done.store(true, Ordering::Relaxed);
        // The loop may be waiting while another thread's message says it.
        user32::PostMessageW(window as SPtr, WM_NULL, 0, 0);
    }

    fn message(&self, window: u64, message: u32, w: u64, l: u64) -> bool {
        match message {
            WM_COMMAND => match w as u16 {
                OK_BUTTON => {
                    if self.apply(window) {
                        self.finish(window);
                    }
                }
                CANCEL => self.finish(window),
                APPLY => _ = self.apply(window),
                HELP => _ = self.page().map(Page::help),
                _ => return false,
            },
            WM_NOTIFY => {
                let n = GuestPtr::<NmHdr>::new(l);
                let tabs = control(window, TABS);
                if l == 0
                    || field!(n, NmHdr.code).read() != TCN_SELCHANGE
                    || wide_s(field!(n, NmHdr.hwnd_from).read()) != tabs
                {
                    return false;
                }
                if self.turn_to(window, send(tabs, TCM_GETCURSEL, 0, 0) as usize).is_err() {
                    send(tabs, TCM_SETCURSEL, self.shown.load(Ordering::Relaxed).into(), 0);
                }
            }
            WM_PAGE_STATUS if w as u32 & status::VALIDATE != 0 => _ = self.apply(window),
            WM_PAGE_STATUS => self.look(window),
            WM_CLOSE | WM_DESTROY => self.finish(window),
            _ => return false,
        }
        true
    }

    /// The tabs, and the place and the size of everything.
    fn arrange(&self, window: u64) {
        let h = window as SPtr;
        let units = |x: i32, y: i32| {
            let mut r = Rect { left: 0, top: 0, right: x, bottom: y };
            user32::MapDialogRect(h, narrow(addr_of(&mut r)));
            (r.right, r.bottom)
        };
        let ((gap_x, gap_y), (button_x, button_y)) = (units(4, 4), units(50, 14));
        let tabs = control(window, TABS);
        for (i, p) in self.pages.iter().enumerate() {
            const TCIF_TEXT: u32 = 1;
            let Ok(title) = with_nul(&p.title) else { continue };
            let mut t = TcItemW { mask: TCIF_TEXT, text: narrow(title.as_ptr() as u64), ..Default::default() };
            send(tabs, TCM_INSERTITEMW, i as u64, addr_of(&mut t));
        }
        let largest = |f: fn(&Size) -> i32| self.pages.iter().map(|p| f(&p.size)).max().unwrap_or(0);
        let buttons = BUTTONS.len() as i32;
        let (cx, cy) = (largest(|s| s.cx).max(buttons * (button_x + gap_x)), largest(|s| s.cy));
        // What the tab control needs around it.
        let mut r = Rect { left: 0, top: 0, right: cx, bottom: cy };
        send(tabs, TCM_ADJUSTRECT, 1, addr_of(&mut r));
        let (left, top) = (gap_x - r.left, gap_y - r.top);
        self.area.with(|a| *a = Rect { left, top, right: left + cx, bottom: top + cy });
        let (tabs_x, tabs_y) = (r.right - r.left, r.bottom - r.top);
        const STILL: u32 = SWP_NOZORDER | SWP_NOACTIVATE;
        user32::SetWindowPos(tabs as SPtr, 0, gap_x, gap_y, tabs_x, tabs_y, STILL);
        let (width, y) = (tabs_x + 2 * gap_x, tabs_y + 2 * gap_y);
        for (i, (id, _)) in BUTTONS.iter().enumerate() {
            let x = width - (buttons - i as i32) * (button_x + gap_x);
            user32::SetWindowPos(control(window, *id) as SPtr, 0, x, y, button_x, button_y, STILL);
        }
        let (mut outer, mut inner) = (Rect::default(), Rect::default());
        user32::GetWindowRect(h, narrow(addr_of(&mut outer)));
        user32::GetClientRect(h, narrow(addr_of(&mut inner)));
        let around = (outer.right - outer.left - inner.right, outer.bottom - outer.top - inner.bottom);
        let size = (width + around.0, y + button_y + gap_y + around.1);
        user32::SetWindowPos(h, 0, 0, 0, size.0, size.1, STILL | SWP_NOMOVE);
    }

    /// Messages, until a button closes the frame.
    fn run(&self, window: u64) {
        let mut m = Msg::default();
        while !self.done.load(Ordering::Relaxed) && user32::IsWindow(window as SPtr).unwrap_or(0) != 0 {
            let at = narrow(addr_of(&mut m));
            match user32::GetMessageW(at, 0, 0, 0) {
                Some(WM_QUIT_ANSWER) => {
                    // It is for the program's own loop.
                    user32::PostQuitMessage(m.w_param as i32);
                    return;
                }
                Some(-1) | None => return,
                Some(_) => {}
            }
            // The page has the first look at a key.
            if (WM_KEYFIRST..=WM_KEYLAST).contains(&m.message)
                && let Some(p) = self.page()
                && guest_common::invoke!(p.page.addr(), IPropertyPage2Vtbl.translate_accelerator(addr_of(&mut m))) == OK
            {
                continue;
            }
            if user32::IsDialogMessageW(window as SPtr, at).unwrap_or(0) == 0 {
                user32::TranslateMessage(at);
                user32::DispatchMessageW(at);
            }
        }
    }
}

/// The dialog box's procedure: its long word has the frame.
extern "system" fn frame_proc(window: SPtr, message: u32, w: Ptr, l: SPtr) -> u64 {
    // `DWLP_USER`.
    const FRAME: i32 = 2 * size_of::<Ptr>() as i32;
    let long = || user32::GetWindowLongPtrW(window, FRAME).or_else(|| user32::GetWindowLongW(window, FRAME));
    if message == WM_INITDIALOG {
        if user32::SetWindowLongPtrW(window, FRAME, l).is_none() {
            user32::SetWindowLongW(window, FRAME, l);
        }
        return 1;
    }
    match long().map_or(0, |v| v as Ptr) {
        0 => 0,
        // `run`'s frame is there as long as the window is.
        f => object::at::<Frame, 0>(f).message(wide_s(window), message, wide(w), wide_s(l)).into(),
    }
}

// ------------------------------------------------------------ the dialog box

const BUTTONS: [(u16, &str); 4] = [(OK_BUTTON, "OK"), (CANCEL, "Cancel"), (APPLY, "&Apply"), (HELP, "Help")];

/// A `DLGTEMPLATE`: guest DLLs have no resources (D753).
fn template(caption: &[u16]) -> Result<Vector<u16>, u32> {
    const WS_CHILD_VISIBLE: u32 = 0x5000_0000;
    const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
    const WS_TABSTOP: u32 = 0x0001_0000;
    const BS_DEFPUSHBUTTON: u32 = 1;
    // WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME | DS_SETFONT | DS_3DLOOK.
    const DIALOG: u32 = 0x80C8_00C4;
    const BUTTON_CLASS: u16 = 0x80;
    let two = |v: u32| [v as u16, (v >> 16) as u16];
    let mut t = Vector::new_in(HEAP);
    append(&mut t, &two(DIALOG))?;
    // No extended style, five controls, no place or size yet, no menu, no class.
    append(&mut t, &[0, 0, 1 + BUTTONS.len() as u16, 0, 0, 0, 0, 0, 0])?;
    append(&mut t, &with_nul(caption)?)?;
    push(&mut t, 8)?;
    append(&mut t, &message_face()?)?;
    let mut control = |style: u32, id: u16, class: &[u16], text: &[u16]| {
        if t.len() % 2 == 1 {
            push(&mut t, 0)?;
        }
        append(&mut t, &two(WS_CHILD_VISIBLE | WS_TABSTOP | style))?;
        append(&mut t, &[0, 0, 0, 0, 0, 0, id])?;
        append(&mut t, class)?;
        append(&mut t, &with_nul(text)?)?;
        push(&mut t, 0)
    };
    control(WS_CLIPSIBLINGS, TABS, &with_nul(&class::text("SysTabControl32")?)?, &[])?;
    for (id, label) in BUTTONS {
        let style = if id == OK_BUTTON { BS_DEFPUSHBUTTON } else { 0 };
        control(style, id, &[0xFFFF, BUTTON_CLASS], &class::text(label)?)?;
    }
    Ok(t)
}

/// The face of the message font, as the other dialog boxes have it (D434), and
/// a NUL.
fn message_face() -> Result<Vector<u16>, u32> {
    const SPI_GETNONCLIENTMETRICS: u32 = 0x29;
    let size = size_of::<NonClientMetricsW>() as u32;
    let mut m = NonClientMetricsW { cb_size: size, ..Default::default() };
    let got = user32::SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, size, narrow(addr_of(&mut m)), 0);
    let face = m.message_font.face_name;
    match face.split(|&c| c == 0).next() {
        Some(f) if got.unwrap_or(0) != 0 && !f.is_empty() => with_nul(f),
        _ => with_nul(&class::text("Segoe UI")?),
    }
}

fn frame(p: &OcpfiParams) -> Answer {
    if p.caption == 0 || p.objects == 0 || p.pages == 0 {
        return Err(hr::E_POINTER);
    }
    // Inferred: Learn does not say what no object or no page is.
    if p.object_count == 0 || p.page_count == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let site = create(Site { lcid: p.lcid, window: AtomicU64::new(0) })?;
    let mut pages: Vector<Page> = Vector::new_in(HEAP);
    let ids = GuestPtr::<[u8; 16]>::new(wide(p.pages));
    let all = (0..p.page_count as usize).try_for_each(|i| {
        pages.try_reserve(1).map_err(|_| hr::E_OUTOFMEMORY)?;
        pages.push(Page::open(ids.add(i).read(), &site, p.object_count, wide(p.objects))?);
        Ok(())
    });
    if let Err(e) = all {
        pages.iter().for_each(Page::close);
        return Err(e);
    }
    let area = SpinLock::new(Rect::default());
    let frame = Frame { pages, area, shown: AtomicU32::new(u32::MAX), done: AtomicBool::new(false) };
    let r = match create(frame) {
        Ok(frame) => {
            let r = dialog(p, &site, &frame);
            frame.pages.iter().for_each(Page::close);
            r
        }
        Err(e) => Err(e),
    };
    site.window.store(0, Ordering::Relaxed);
    r
}

fn dialog(p: &OcpfiParams, site: &Shared<Site>, frame: &Shared<Frame>) -> Answer {
    const ICC_TAB_CLASSES: u32 = 8;
    const GA_ROOT: u32 = 2;
    let mut classes = InitCommonControlsEx { size: 8, icc: ICC_TAB_CLASSES };
    comctl32::InitCommonControlsEx(narrow(addr_of(&mut classes)));
    let owner = match wide_s(p.owner) {
        0 => 0,
        h => user32::GetAncestor(h as SPtr, GA_ROOT).map_or(0, wide_s),
    };
    let template = template(&text(wide(p.caption))?)?;
    let proc_ = frame_proc as extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64;
    let window = user32::CreateDialogIndirectParamW(
        0,
        narrow(template.as_ptr() as u64),
        owner as SPtr,
        narrow(proc_ as usize as u64),
        frame.head(0) as SPtr,
    );
    let window = window.map_or(0, wide_s);
    if window == 0 {
        return Err(hr::E_UNEXPECTED);
    }
    site.window.store(window, Ordering::Relaxed);
    frame.arrange(window);
    let mut at = Point { x: p.x, y: p.y };
    if p.owner != 0 {
        user32::ClientToScreen(p.owner, narrow(addr_of(&mut at)));
    }
    user32::SetWindowPos(window as SPtr, 0, at.x, at.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);

    // Modal: the owner takes no input meanwhile.
    let was_on = owner != 0 && user32::IsWindowEnabled(owner as SPtr).unwrap_or(0) != 0;
    if was_on {
        enable(owner, false);
    }
    let first = first_page(p, frame);
    let r = frame.turn_to(window, first.unwrap_or(0));
    if r.is_ok() {
        if first.is_some() {
            edit(&frame.pages[first.unwrap_or(0)], p.initial_property);
        }
        user32::ShowWindow(window as SPtr, SW_SHOW as i32);
        frame.run(window);
    }
    // The pages' windows go before the one that they are in.
    frame.pages.iter().for_each(|p| {
        if p.active.swap(false, Ordering::Relaxed) {
            let _ = guest_common::invoke!(p.page.addr(), IPropertyPage2Vtbl.deactivate());
        }
    });
    if was_on {
        enable(owner, true);
    }
    site.window.store(0, Ordering::Relaxed);
    user32::DestroyWindow(window as SPtr);
    r.and(OK)
}

/// The page of the property that is to be shown first: the first object says
/// which it is.
fn first_page(p: &OcpfiParams, frame: &Frame) -> Option<usize> {
    if p.initial_property == DISPID_UNKNOWN {
        return None;
    }
    let object = wide(GuestPtr::<Ptr>::new(wide(p.objects)).read());
    if object == 0 {
        return None;
    }
    let map = object::query(object, &IID_IPERPROPERTYBROWSING).ok()?;
    let mut class = [0u8; 16];
    let to = addr_of(&mut class);
    guest_common::invoke!(map.addr(), IPerPropertyBrowsingVtbl.map_property_to_page(p.initial_property, to)).ok()?;
    let class = read_guid(to);
    frame.pages.iter().position(|p| p.class == class)
}

/// Highlight the property, when the page can.
fn edit(p: &Page, property: i32) {
    if let Ok(p) = p.page.query(&IID_IPROPERTYPAGE2) {
        let _ = guest_common::invoke!(p.addr(), IPropertyPage2Vtbl.edit_property(property));
    }
}

/// `HRESULT OleCreatePropertyFrame(HWND hwndOwner, UINT x, UINT y, LPCOLESTR
/// lpszCaption, ULONG cObjects, LPUNKNOWN *ppUnk, ULONG cPages, LPCLSID
/// pPageClsID, LCID lcid, DWORD dwReserved, LPVOID pvReserved)`
#[allow(clippy::too_many_arguments)]
pub extern "system" fn OleCreatePropertyFrame(
    owner: SPtr,
    x: u32,
    y: u32,
    caption: Ptr,
    object_count: u32,
    objects: Ptr,
    page_count: u32,
    pages: Ptr,
    lcid: u32,
    reserved: u32,
    reserved_ptr: Ptr,
) -> u32 {
    if reserved != 0 || reserved_ptr != 0 {
        return hr::E_INVALIDARG;
    }
    code(frame(&OcpfiParams {
        size: size_of::<OcpfiParams>() as u32,
        owner,
        x: x as i32,
        y: y as i32,
        caption,
        object_count,
        objects,
        page_count,
        pages,
        lcid,
        initial_property: DISPID_UNKNOWN,
        ..Default::default()
    }))
}

/// `HRESULT OleCreatePropertyFrameIndirect(LPOCPFIPARAMS lpParams)`
pub extern "system" fn OleCreatePropertyFrameIndirect(params: Ptr) -> u32 {
    code((|| {
        let p = GuestPtr::<OcpfiParams>::new(place(wide(params))?);
        if field!(p, OcpfiParams.size).read() != size_of::<OcpfiParams>() as u32 {
            return Err(hr::E_INVALIDARG);
        }
        frame(&p.read())
    })())
}
