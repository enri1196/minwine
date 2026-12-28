//! `OleCreatePropertyFrame` and `OleCreatePropertyFrameIndirect`: the dialog
//! box around the property pages of some objects (D1321, D1491).
//!
//! The pages are the program's classes (`IPropertyPage`). The frame is a dialog
//! box of its own that looks and works as a property sheet, with a tab for each
//! page, and runs until a button or the program closes it. What it calls and when
//! is that of native runs D24 and D25.

use core::sync::atomic::{AtomicBool, Ordering};

use com::hr;
use guest_common::com::{
    Com, Guid, IPerPropertyBrowsing, IPropertyPage, IPropertyPage2, IPropertyPageSite, IUnknown, Identified, received,
};
use guest_common::message::{LParam, LResult, WParam};
use guest_common::object::{Answer, FALSE, OK, Shared, Weak, check, code, create};
use guest_common::ptr::{FnPtr, GuestPtr, start_of};
use guest_common::sync::SpinLock;
use guest_common::{class, field, implement};
use nt_types::abi::{
    InitCommonControlsEx, Msg, NmHdr, NonClientMetricsW, OcpfiParams, Point, PropPageInfo, Rect, Size, TcItemW,
};
use nt_types::{Ptr, narrow, wide};

use crate::base::{HEAP, Vector, append, push, read_text, there, with_nul};
use crate::class::{joined, text};
use crate::handle::{HKey, HModule, Hwnd};
use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::late::user32::DlgProc;
use crate::late::{comctl32, user32};
use crate::system::Key;

const DISPID_UNKNOWN: i32 = -1;

// The controls have a property sheet's numbers.
const OK_BUTTON: u16 = 1;
const CANCEL: u16 = 2;
const HELP: u16 = 9;
const TABS: u16 = 0x3020;
const APPLY: u16 = 0x3021;

const WM_NULL: u32 = 0;
const WM_DESTROY: u32 = 2;
const WM_CLOSE: u32 = 0x10;
const WM_NOTIFY: u32 = 0x4E;
const WM_KEYFIRST: u32 = 0x100;
const WM_KEYLAST: u32 = 0x109;
const WM_INITDIALOG: u32 = 0x110;
const WM_COMMAND: u32 = 0x111;
const DM_REPOSITION: u32 = 0x402;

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

// ------------------------------------------------------------ the pages' site

/// The site of one page.
struct Site {
    lcid: u32,
    frame: Weak<Frame>,
    /// Which one of the frame's pages it is.
    page: usize,
}

class! { Site in ProcessHeap { IPropertyPageSite } }

implement! {
    IPropertyPageSite for Site {
        /// Any number is taken, and `PROPPAGESTATUS_VALIDATE` applies nothing (native
        /// run D24). The page is not asked; what is not `PROPPAGESTATUS_CLEAN` is a
        /// change (native run D25).
        fn on_status_change(s: Uncounted, flags: u32) {
            const PROPPAGESTATUS_CLEAN: u32 = 4;
            let s = s.shared();
            if let Some(frame) = s.frame.get() {
                frame.set_changed(s.page, flags & PROPPAGESTATUS_CLEAN == 0);
            }
            OK
        }
        fn get_locale_id(s: Uncounted, out: GuestPtr<u32>) {
            there(out)?.write(s.lcid);
            OK
        }
        fn get_page_container(s: Uncounted, out: GuestPtr<GuestPtr<IUnknown>>) {
            // Learn: there is no interface for it, so it always fails. `out` is as it
            // was (native run D24).
            Err(hr::E_NOTIMPL)
        }
        fn translate_accelerator(s, message: GuestPtr<Msg>) {
            let message = there(message)?;
            let window = s.frame.get().map_or(Hwnd::NULL, |f| f.window());
            let done = !window.is_null() && user32::IsDialogMessageW(window, message).is_some_and(|done| done != 0);
            if done { OK } else { FALSE }
        }
    }
}

// ------------------------------------------------------------ a page

/// What a page says of itself.
struct About {
    title: Vector<u16>,
    size: Size,
    has_help: bool,
}

struct Page {
    page: Com<IPropertyPage>,
    site: Shared<Site>,
    class: Guid,
    about: About,
    /// Its `Activate` made its window.
    made: AtomicBool,
    /// It has something to apply.
    changed: AtomicBool,
    /// The frame's window that the page's own is in.
    holder: SpinLock<Hwnd>,
}

impl Page {
    /// The page of `class`, which knows its site.
    fn open(class: Guid, site: Site) -> Result<Page, u32> {
        const CLSCTX_INPROC_SERVER: u32 = 1;
        let (mut id, mut iid) = (class, IPropertyPage::IID);
        let page: Com<IPropertyPage> = received(|out: GuestPtr<GuestPtr<IPropertyPage>>| {
            let (id, iid) = (GuestPtr::of(&mut id), GuestPtr::of(&mut iid));
            k::CoCreateInstance(id, GuestPtr::null(), CLSCTX_INPROC_SERVER, iid, out.cast())
        })?;
        let site = create(site)?;
        check(page.ptr().set_page_site(site.as_ptr()))?;
        let about = Page::learn(page.ptr())?;
        let (made, changed) = (AtomicBool::new(false), AtomicBool::new(false));
        Ok(Page { page, site, class, about, made, changed, holder: SpinLock::new(Hwnd::NULL) })
    }

    /// Its texts are the caller's to free.
    fn learn(page: GuestPtr<IPropertyPage>) -> Result<About, u32> {
        let mut i = PropPageInfo { cb: size_of::<PropPageInfo>() as u32, ..PropPageInfo::default() };
        check(page.get_page_info(GuestPtr::of(&mut i)))?;
        let _texts = [i.title, i.doc_string, i.help_file].map(|p| CoTaskBlock::from_raw(wide(p)));
        let title = match i.title {
            0 => Vector::new_in(HEAP),
            p => read_text(GuestPtr::new(wide(p)))?,
        };
        let size = Size { cx: i.size.cx.clamp(0, LARGEST), cy: i.size.cy.clamp(0, LARGEST) };
        Ok(About { title, size, has_help: i.help_file != 0 })
    }

    fn is_made(&self) -> bool {
        self.made.load(Ordering::Relaxed)
    }

    fn holder(&self) -> Hwnd {
        self.holder.with(|h| *h)
    }

    /// Apply its changes; whether it could. It is not asked whether it has any
    /// (native run D25).
    fn apply(&self) -> bool {
        let done = check(self.page.ptr().apply()).is_ok();
        if done {
            self.changed.store(false, Ordering::Relaxed);
        }
        done
    }

    /// The page's window goes, which is in the frame's.
    fn close(&self) {
        if self.made.swap(false, Ordering::Relaxed) {
            self.page.ptr().deactivate();
        }
    }

    /// `IPropertyPage::Help` with the folder of its help: Learn has it in the
    /// class's `HelpDir`, or it is where the server's file is. There is no help
    /// system to go to when the page has no help of its own.
    fn help(&self) -> Answer {
        let id = com::guid::format(&self.class);
        let value = |sub: &str| -> Result<Option<Vector<u16>>, u32> {
            let key = joined(&[&text("CLSID\\")?, &id[..id.len() - 1], &text(sub)?])?;
            Ok(Key::open(HKey::CLASSES_ROOT, &key[..key.len() - 1]).and_then(|k| k.value()))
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
        check(self.page.ptr().help(start_of(&with_nul(&folder)?)))
    }
}

/// No page is larger than this, whatever it says.
const LARGEST: i32 = 0x4000;

// ------------------------------------------------------------ the frame

struct Frame {
    pages: Vector<Page>,
    window: SpinLock<Hwnd>,
    /// Where the holders of the pages are in it.
    area: SpinLock<Rect>,
    /// The page that is seen.
    shown: SpinLock<Option<usize>>,
    /// A page's own code runs in a turn to it, and may have the frame turn again.
    turning: AtomicBool,
    done: AtomicBool,
}

class! { Frame in ProcessHeap { IUnknown } }

fn send(window: Hwnd, message: u32, w: WParam, l: LParam) -> LResult {
    if window.is_null() {
        return LResult::ZERO;
    }
    user32::SendMessageW(window, message, w, l).unwrap_or(LResult::ZERO)
}

fn control(window: Hwnd, id: u16) -> Hwnd {
    user32::GetDlgItem(window, id.into()).unwrap_or(Hwnd::NULL)
}

const fn index(i: usize) -> WParam {
    WParam::number(i as u64)
}

const fn sized(cx: i32, cy: i32) -> Rect {
    Rect { left: 0, top: 0, right: cx, bottom: cy }
}

/// Pixels of dialog units in the font of `window`.
fn units(window: Hwnd, x: i32, y: i32) -> (i32, i32) {
    let mut r = sized(x, y);
    user32::MapDialogRect(window, GuestPtr::of(&mut r));
    (r.right, r.bottom)
}

/// One turn at a time.
struct Turn<'a>(&'a AtomicBool);

impl Turn<'_> {
    fn start(frame: &Frame) -> Option<Turn<'_>> {
        (!frame.turning.swap(true, Ordering::Relaxed)).then_some(Turn(&frame.turning))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

impl Frame {
    fn window(&self) -> Hwnd {
        self.window.with(|w| *w)
    }

    fn shown(&self) -> Option<&Page> {
        self.shown.with(|s| *s).and_then(|i| self.pages.get(i))
    }

    /// Show page `i`: whether it is seen. The one before is applied first, and is
    /// seen still when it cannot be or the other one cannot be shown (native run
    /// D24). It keeps its window until the frame is closed, and is told only once
    /// that it is seen (native run D25).
    fn turn_to(&self, i: usize) -> bool {
        let Some(_turn) = Turn::start(self) else { return false };
        let before = self.shown();
        let Some(p) = self.pages.get(i) else { return false };
        if before.is_some_and(|b| core::ptr::eq(b, p)) {
            return true;
        }
        let is_new = !p.is_made();
        if before.is_some_and(|b| !b.apply()) || !self.make(p) {
            self.look();
            return false;
        }
        if let Some(b) = before {
            user32::ShowWindow(b.holder(), SW_HIDE as i32);
        }
        self.shown.with(|s| *s = Some(i));
        send(control(self.window(), TABS), TCM_SETCURSEL, index(i), LParam::ZERO);
        const HWND_TOP: Hwnd = Hwnd::NULL;
        user32::SetWindowPos(p.holder(), HWND_TOP, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
        user32::ShowWindow(p.holder(), SW_SHOW as i32);
        if is_new {
            p.page.ptr().show(SW_SHOW);
        }
        self.look();
        true
    }

    /// The page has its window.
    fn make(&self, p: &Page) -> bool {
        if p.is_made() {
            return true;
        }
        let r = self.area.with(|a| *a);
        let (cx, cy) = (r.right - r.left, r.bottom - r.top);
        if p.holder().is_null() {
            let Some(holder) = holder(self.window()) else { return false };
            user32::SetWindowPos(holder, Hwnd::NULL, r.left, r.top, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE);
            p.holder.with(|h| *h = holder);
        }
        let mut place = sized(cx, cy);
        if check(p.page.ptr().activate(p.holder(), GuestPtr::of(&mut place), 1)).is_err() {
            return false;
        }
        p.made.store(true, Ordering::Relaxed);
        true
    }

    /// "Apply" can be pressed while a page has changes, and "Help", which is hidden
    /// when no page has a help file, while one that has is seen (native run D26).
    fn look(&self) {
        let any = self.pages.iter().any(|p| p.changed.load(Ordering::Relaxed));
        user32::EnableWindow(control(self.window(), APPLY), any.into());
        let helps = self.shown().is_some_and(|p| p.about.has_help) || self.pages.iter().all(|p| !p.about.has_help);
        user32::EnableWindow(control(self.window(), HELP), helps.into());
    }

    fn set_changed(&self, page: usize, changed: bool) {
        if let Some(p) = self.pages.get(page) {
            p.changed.store(changed, Ordering::Relaxed);
            self.look();
        }
    }

    /// Apply all pages; `false` when one cannot, which is shown. As a property sheet
    /// does it the page that is seen is applied first, as if it were left, and then
    /// each one that was ever seen, changed or not (native run D25).
    fn apply(&self) -> bool {
        let done = self.shown().is_none_or(Page::apply) && {
            let failed = self.pages.iter().position(|p| p.is_made() && !p.apply());
            if let Some(i) = failed {
                self.turn_to(i);
            }
            failed.is_none()
        };
        self.look();
        done
    }

    /// The pages' windows go, the one that is seen first (native run D25).
    fn close(&self) {
        self.shown().into_iter().chain(&self.pages).for_each(Page::close);
    }

    /// Whether the page that is seen gets message `m`: a key that goes to one of its
    /// windows. Alt and a letter is the frame's (native run D25).
    fn is_for_page(&self, m: &Msg) -> bool {
        const WM_SYSCHAR: u32 = 0x106;
        (WM_KEYFIRST..=WM_KEYLAST).contains(&m.message)
            && m.message != WM_SYSCHAR
            && self.shown().is_some_and(|p| user32::IsChild(p.holder(), Hwnd::new(m.hwnd)).is_some_and(|is| is != 0))
    }

    fn finish(&self) {
        self.done.store(true, Ordering::Relaxed);
        // The loop may be waiting while another thread's message says it.
        user32::PostMessageW(self.window(), WM_NULL, WParam::ZERO, LParam::ZERO);
    }

    /// Whether it was the frame's to answer.
    fn message(&self, message: u32, w: WParam, l: LParam) -> bool {
        match message {
            WM_COMMAND => match w.low() {
                OK_BUTTON => {
                    if self.apply() {
                        self.finish();
                    }
                }
                CANCEL => self.finish(),
                APPLY => _ = self.apply(),
                HELP => _ = self.shown().map(Page::help),
                _ => return false,
            },
            WM_NOTIFY => {
                let (head, tabs) = (l.ptr::<NmHdr>(), control(self.window(), TABS));
                if head.is_null()
                    || field!(head, NmHdr.code).read() != TCN_SELCHANGE
                    || Hwnd::new(field!(head, NmHdr.hwnd_from).read()) != tabs
                {
                    return false;
                }
                let i = send(tabs, TCM_GETCURSEL, WParam::ZERO, LParam::ZERO).uint() as usize;
                if !self.turn_to(i)
                    && let Some(i) = self.shown.with(|s| *s)
                {
                    send(tabs, TCM_SETCURSEL, index(i), LParam::ZERO);
                }
            }
            WM_CLOSE | WM_DESTROY => self.finish(),
            _ => return false,
        }
        true
    }

    /// The tabs, and the place and the size of everything (native runs D24 and
    /// D25): the frame is where the client area of `owner` begins, or a little inside
    /// a window that is seen.
    fn arrange(&self, owner: Hwnd) {
        let window = self.window();
        let tabs = control(window, TABS);
        for (i, p) in self.pages.iter().enumerate() {
            const TCIF_TEXT: u32 = 1;
            let Ok(title) = with_nul(&p.about.title) else { continue };
            let mut t = TcItemW { mask: TCIF_TEXT, text: narrow(start_of(&title).addr()), ..TcItemW::default() };
            send(tabs, TCM_INSERTITEMW, index(i), LParam::at(GuestPtr::of(&mut t)));
        }
        // The largest page, in whole dialog units.
        const LEAST: (i32, i32) = (212, 114);
        let (base_x, base_y) = units(window, 4, 8);
        let largest = |f: fn(&Size) -> i32| self.pages.iter().map(|p| f(&p.about.size)).max().unwrap_or(0);
        let whole = |pixels: i32, units: i32, base: i32| (pixels * units + base / 2) / base.max(1);
        let (cx, cy) = units(
            window,
            whole(largest(|s| s.cx), 4, base_x).max(LEAST.0),
            whole(largest(|s| s.cy), 8, base_y).max(LEAST.1),
        );
        let ((gap_x, gap_y), (button_x, button_y)) = (units(window, 4, 4), units(window, 50, 14));
        const STILL: u32 = SWP_NOZORDER | SWP_NOACTIVATE;
        // What the tab control needs around it, whose width says how many rows of
        // tabs there are.
        user32::SetWindowPos(tabs, Hwnd::NULL, gap_x, gap_y, cx, cy, STILL);
        let mut r = sized(cx, cy);
        send(tabs, TCM_ADJUSTRECT, WParam::number(1), LParam::at(GuestPtr::of(&mut r)));
        let (left, top) = (gap_x - r.left, gap_y - r.top);
        self.area.with(|a| *a = Rect { left, top, right: left + cx, bottom: top + cy });
        let (tabs_x, tabs_y) = (r.right - r.left, r.bottom - r.top);
        user32::SetWindowPos(tabs, Hwnd::NULL, gap_x, gap_y, tabs_x, tabs_y, STILL);
        let (width, y) = (tabs_x + 2 * gap_x, gap_y + tabs_y + base_y - gap_y);
        // "Help" is past the edge, and not to be seen, when no page has any.
        let has_help = self.pages.iter().any(|p| p.about.has_help);
        for (x, id) in (0..).zip([OK_BUTTON, CANCEL, APPLY, HELP]) {
            let x = width - (3 + i32::from(has_help) - x) * (button_x + gap_x);
            user32::SetWindowPos(control(window, id), Hwnd::NULL, x, y, button_x, button_y, STILL);
        }
        if has_help {
            user32::ShowWindow(control(window, HELP), SW_SHOW as i32);
        }
        let (mut outer, mut inner) = (Rect::default(), Rect::default());
        user32::GetWindowRect(window, GuestPtr::of(&mut outer));
        user32::GetClientRect(window, GuestPtr::of(&mut inner));
        let around = (outer.right - outer.left - inner.right, outer.bottom - outer.top - inner.bottom);
        let size = (width + around.0, y + button_y + gap_y + around.1);
        user32::SetWindowPos(window, Hwnd::NULL, 0, 0, size.0, size.1, STILL | SWP_NOMOVE);
        if !owner.is_null() {
            let mut at = Point::default();
            if user32::IsWindowVisible(owner).is_some_and(|seen| seen != 0) {
                const INSIDE: i32 = 16;
                user32::GetWindowRect(owner, GuestPtr::of(&mut outer));
                at = Point { x: outer.left.wrapping_add(INSIDE), y: outer.top.wrapping_add(INSIDE) };
            } else {
                user32::ClientToScreen(owner, GuestPtr::of(&mut at));
            }
            user32::SetWindowPos(window, Hwnd::NULL, at.x, at.y, 0, 0, STILL | SWP_NOSIZE);
        }
        send(window, DM_REPOSITION, WParam::ZERO, LParam::ZERO);
    }

    /// Messages, until a button closes the frame.
    fn run(&self) {
        let (window, mut m) = (self.window(), Msg::default());
        while !self.done.load(Ordering::Relaxed) && user32::IsWindow(window).is_some_and(|there| there != 0) {
            let at = GuestPtr::of(&mut m);
            match user32::GetMessageW(at, Hwnd::NULL, 0, 0) {
                Some(0) => {
                    // `WM_QUIT` is for the program's own loop.
                    user32::PostQuitMessage(m.w_param as i32);
                    return;
                }
                Some(-1) | None => return,
                Some(_) => {}
            }
            // The page has the first look at a key of its own.
            if self.is_for_page(&m) && self.shown().is_some_and(|p| p.page.ptr().translate_accelerator(at) == 0) {
                continue;
            }
            if user32::IsDialogMessageW(window, at).is_none_or(|done| done == 0) {
                user32::TranslateMessage(at);
                user32::DispatchMessageW(at);
            }
        }
    }
}

/// `DWLP_USER`: the frame's window has a pointer to the frame there, which is as
/// long as the window.
const FRAME: i32 = 2 * size_of::<Ptr>() as i32;

/// The dialog box's procedure.
extern "system" fn frame_proc(window: Hwnd, message: u32, w: WParam, l: LParam) -> LResult {
    if message == WM_INITDIALOG {
        if user32::SetWindowLongPtrW(window, FRAME, narrow(l.wide())).is_none() {
            user32::SetWindowLongW(window, FRAME, narrow(l.wide()));
        }
        return LResult::TRUE;
    }
    let long = user32::GetWindowLongPtrW(window, FRAME).or_else(|| user32::GetWindowLongW(window, FRAME));
    let frame = Shared::<Frame>::of_ptr(GuestPtr::<IUnknown>::new(long.map_or(0, wide)));
    frame.is_some_and(|f| f.message(message, w, l)).into()
}

/// The procedure of a page's holder.
extern "system" fn holder_proc(_window: Hwnd, _message: u32, _w: WParam, _l: LParam) -> LResult {
    LResult::ZERO
}

// ------------------------------------------------------------ the dialog box

const WS_POPUP: u32 = 0x8000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_DISABLED: u32 = 0x0800_0000;
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_GROUP: u32 = 0x0002_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const DS_3DLOOK: u32 = 4;
const DS_SETFONT: u32 = 0x40;
const DS_MODALFRAME: u32 = 0x80;
const DS_CONTROL: u32 = 0x400;
const DS_CENTER: u32 = 0x800;
const DS_CONTEXTHELP: u32 = 0x2000;

const fn two(v: u32) -> [u16; 2] {
    [v as u16, (v >> 16) as u16]
}

/// A `DLGTEMPLATE`: guest DLLs have no resources (D753). Its places and sizes are 0:
/// `arrange` has them.
fn template(title: &[u16], owned: bool) -> Result<Vector<u16>, u32> {
    const BS_DEFPUSHBUTTON: u32 = 1;
    const TCS_MULTILINE: u32 = 0x200;
    const BUTTON_CLASS: &[u16] = &[0xFFFF, 0x80];
    const DS_USUAL: u32 = DS_CONTEXTHELP | DS_MODALFRAME | DS_SETFONT | DS_3DLOOK;
    let dialog = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPSIBLINGS | DS_USUAL;
    let tabs = with_nul(&text("SysTabControl32")?)?;
    let button = WS_CHILD | WS_VISIBLE | WS_TABSTOP;
    let controls: [(u32, u16, &[u16], &str); 5] = [
        (button | WS_GROUP | BS_DEFPUSHBUTTON, OK_BUTTON, BUTTON_CLASS, "OK"),
        (button, CANCEL, BUTTON_CLASS, "Cancel"),
        (button | WS_DISABLED, APPLY, BUTTON_CLASS, "&Apply"),
        // It is seen when a page has help (native runs D24 and D25).
        (WS_CHILD | WS_TABSTOP | WS_GROUP, HELP, BUTTON_CLASS, "Help"),
        (button | WS_GROUP | WS_CLIPSIBLINGS | TCS_MULTILINE, TABS, &tabs, ""),
    ];
    let mut t = Vector::new_in(HEAP);
    append(&mut t, &two(if owned { dialog } else { dialog | DS_CENTER }))?;
    // No extended style, the controls, no place or size yet, no menu, no class.
    append(&mut t, &[0, 0, controls.len() as u16, 0, 0, 0, 0, 0, 0])?;
    append(&mut t, &with_nul(title)?)?;
    push(&mut t, 8)?;
    append(&mut t, &message_face()?)?;
    for (style, id, class, label) in controls {
        if t.len() % 2 == 1 {
            push(&mut t, 0)?;
        }
        append(&mut t, &two(style))?;
        append(&mut t, &[0, 0, 0, 0, 0, 0, id])?;
        append(&mut t, class)?;
        append(&mut t, &with_nul(&text(label)?)?)?;
        push(&mut t, 0)?;
    }
    Ok(t)
}

/// The window that a page is in: a dialog box without anything of its own.
fn holder(frame: Hwnd) -> Option<Hwnd> {
    let [low, high] = two(WS_CHILD | WS_TABSTOP | DS_CONTROL | DS_3DLOOK);
    let template = [low, high, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    new_dialog(&template, frame, holder_proc, LParam::ZERO)
}

fn new_dialog(template: &[u16], owner: Hwnd, procedure: DlgProc, with: LParam) -> Option<Hwnd> {
    // It is aligned as a `DWORD`: a block of the heap, or a constant's copy there.
    let template = crate::base::copied(template).ok()?;
    let (at, procedure) = (start_of(&template), FnPtr::of(procedure));
    user32::CreateDialogIndirectParamW(HModule::NULL, at, owner, procedure, with).filter(|h| !h.is_null())
}

/// The face of the message font, as the other dialog boxes have it (D434), and
/// a NUL.
fn message_face() -> Result<Vector<u16>, u32> {
    const SPI_GETNONCLIENTMETRICS: u32 = 0x29;
    let size = size_of::<NonClientMetricsW>() as u32;
    let mut m = NonClientMetricsW { cb_size: size, ..NonClientMetricsW::default() };
    let got = user32::SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, size, GuestPtr::of(&mut m), 0);
    let face = m.message_font.face_name;
    match face.split(|&c| c == 0).next() {
        Some(f) if got.unwrap_or(0) != 0 && !f.is_empty() => with_nul(f),
        _ => with_nul(&text("Segoe UI")?),
    }
}

/// The program's arrays: the objects of a frame, and the classes of its pages.
#[derive(Clone, Copy)]
struct Objects {
    n: u32,
    all: GuestPtr<GuestPtr<IUnknown>>,
}

fn frame(p: &OcpfiParams) -> Answer {
    let objects = Objects { n: p.object_count, all: GuestPtr::new(wide(p.objects)) };
    let classes = GuestPtr::<Guid>::new(wide(p.pages));
    // The answers are native run D24's.
    if objects.all.is_null() || classes.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    let title = match p.caption {
        0 => text("Properties")?,
        at => {
            let mut t = read_text(GuestPtr::new(wide(at)))?;
            append(&mut t, &text(" Properties")?)?;
            t
        }
    };
    let mut pages: Vector<Page> = Vector::new_in(HEAP);
    for i in 0..p.page_count as usize {
        // One that is not there, or does not work, is left out.
        let site = Site { lcid: p.lcid, frame: Weak::new(), page: pages.len() };
        if let Ok(page) = Page::open(classes.add(i).read(), site) {
            push(&mut pages, page)?;
        }
    }
    if pages.is_empty() {
        return Err(hr::E_FAIL);
    }
    for p in &pages {
        // Whatever it answers it is shown.
        p.page.ptr().set_objects(objects.n, objects.all);
    }
    let frame = create(Frame {
        pages,
        window: SpinLock::new(Hwnd::NULL),
        area: SpinLock::new(Rect::default()),
        shown: SpinLock::new(None),
        turning: AtomicBool::new(false),
        done: AtomicBool::new(false),
    })?;
    frame.pages.iter().for_each(|p| p.site.frame.set(&frame));
    let r = dialog(p, &title, &frame, objects);
    frame.pages.iter().for_each(|p| p.site.frame.clear());
    r
}

/// The dialog box, until this drops.
struct Dialog(Hwnd);

impl Drop for Dialog {
    fn drop(&mut self) {
        user32::DestroyWindow(self.0);
    }
}

/// The owner of a modal dialog box, which takes no input until this drops.
struct Waiting(Hwnd);

impl Waiting {
    fn new(owner: Hwnd) -> Option<Waiting> {
        let on = !owner.is_null() && user32::IsWindowEnabled(owner).is_some_and(|on| on != 0);
        on.then(|| {
            user32::EnableWindow(owner, 0);
            Waiting(owner)
        })
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        user32::EnableWindow(self.0, 1);
    }
}

fn dialog(p: &OcpfiParams, title: &[u16], frame: &Shared<Frame>, objects: Objects) -> Answer {
    const ICC_TAB_CLASSES: u32 = 8;
    const GA_ROOT: u32 = 2;
    let mut classes = InitCommonControlsEx { size: size_of::<InitCommonControlsEx>() as u32, icc: ICC_TAB_CLASSES };
    comctl32::InitCommonControlsEx(GuestPtr::of(&mut classes));
    let owner = match Hwnd::new(p.owner) {
        Hwnd::NULL => Hwnd::NULL,
        h => user32::GetAncestor(h, GA_ROOT).unwrap_or(Hwnd::NULL),
    };
    let with = LParam::at(frame.as_ptr::<IUnknown>());
    let window = new_dialog(&template(title, !owner.is_null())?, owner, frame_proc, with).ok_or(hr::E_UNEXPECTED)?;
    // The owner takes input again before the window goes, so that it is the next
    // active one.
    let _dialog = Dialog(window);
    frame.window.with(|w| *w = window);
    frame.arrange(Hwnd::new(p.owner));
    let _waiting = Waiting::new(owner);
    let first = first_page(p.initial_property, frame, objects);
    // The next page when one cannot be shown (native run D24, in 32 bits).
    let shown = (first.unwrap_or(0)..frame.pages.len()).chain(0..first.unwrap_or(0)).find(|&i| frame.turn_to(i));
    if let Some(i) = shown {
        if first == Some(i) {
            edit(&frame.pages[i], p.initial_property);
        }
        user32::ShowWindow(window, SW_SHOW as i32);
        frame.run();
    }
    // The pages' windows go before the one that they are in.
    frame.close();
    OK
}

/// The page of the property that is to be shown first: the first object says
/// which it is.
fn first_page(property: i32, frame: &Frame, objects: Objects) -> Option<usize> {
    if property == DISPID_UNKNOWN || objects.n == 0 {
        return None;
    }
    let object = objects.all.read();
    if object.is_null() {
        return None;
    }
    let (map, mut class) = (object.query::<IPerPropertyBrowsing>().ok()?, Guid::default());
    check(map.ptr().map_property_to_page(property, GuestPtr::of(&mut class))).ok()?;
    frame.pages.iter().position(|p| p.class == class)
}

/// Highlight the property, when the page can.
fn edit(p: &Page, property: i32) {
    if let Ok(page) = p.page.query::<IPropertyPage2>() {
        page.ptr().edit_property(property);
    }
}

/// `HRESULT OleCreatePropertyFrame(HWND hwndOwner, UINT x, UINT y, LPCOLESTR
/// lpszCaption, ULONG cObjects, LPUNKNOWN *ppUnk, ULONG cPages, LPCLSID
/// pPageClsID, LCID lcid, DWORD dwReserved, LPVOID pvReserved)`. Where it is to be,
/// and what must be 0, is not looked at (native run D24).
#[allow(clippy::too_many_arguments)]
pub extern "system" fn OleCreatePropertyFrame(
    owner: Hwnd,
    x: u32,
    y: u32,
    caption: GuestPtr<u16>,
    object_count: u32,
    objects: GuestPtr<GuestPtr<IUnknown>>,
    page_count: u32,
    pages: GuestPtr<Guid>,
    lcid: u32,
    _reserved: u32,
    _reserved_ptr: Ptr,
) -> u32 {
    code(frame(&OcpfiParams {
        size: size_of::<OcpfiParams>() as u32,
        owner: owner.raw(),
        x: x as i32,
        y: y as i32,
        caption: narrow(caption.addr()),
        object_count,
        objects: narrow(objects.addr()),
        page_count,
        pages: narrow(pages.addr()),
        lcid,
        initial_property: DISPID_UNKNOWN,
        ..OcpfiParams::default()
    }))
}

/// `HRESULT OleCreatePropertyFrameIndirect(LPOCPFIPARAMS lpParams)`. The size that
/// it says is not looked at (native run D24).
pub extern "system" fn OleCreatePropertyFrameIndirect(params: GuestPtr<OcpfiParams>) -> u32 {
    code(there(params).and_then(|p| frame(&p.read())))
}
