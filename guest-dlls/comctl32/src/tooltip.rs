//! `tooltips_class32` (D440): tools, the delays, TTN_GETDISPINFO, the
//! tip window and tracking tips.
//!
//! The tooltip is a WS_POPUP, WS_EX_TOOLWINDOW window whatever its creator
//! asked (Learn, "Tooltip Styles"). minwine shows it as a compositor
//! tooltip over its owner's toplevel, made when it shows and gone when it
//! hides (the runtime knows the class by name, D440). Its owner relays
//! mouse messages (TTM_RELAYEVENT), or TTF_SUBCLASS subclasses the tool's
//! window to relay them; while a tip is pending or shown a timer checks
//! that the cursor is still on the tool.

use controls::tabs::contains;
use controls::theme::Rect;
use controls::tooltip::{self as tt, Delays};
use core::mem::{offset_of, size_of};
use guest_common::field;
use guest_common::ptr::{GuestPtr, start_of};
use nt_types::Ptr;
use nt_types::abi::{
    self, CreateStructW, MonitorInfo, Msg, NmHdr, NmTtDispInfoA, NmTtDispInfoW, Point, TtGetTitle, TtHitTestInfoW,
    TtToolInfoW,
};

use crate::ctl::*;
use crate::imports as im;
use crate::subclass::{self, SubclassProc};
use crate::tip::{TTM_ADDTOOLW, TTM_DELTOOLW, TTM_ENUMTOOLSW, TTM_GETTOOLCOUNT, TTM_NEWTOOLRECTW, TTM_RELAYEVENT};
use crate::window;

/// "tooltips_class32".
pub(crate) const CLASS: &[u16] = &[116, 111, 111, 108, 116, 105, 112, 115, 95, 99, 108, 97, 115, 115, 51, 50, 0];

const TTM_ACTIVATE: u32 = 0x401;
const TTM_SETDELAYTIME: u32 = 0x403;
const TTM_ADDTOOLA: u32 = 0x404;
const TTM_DELTOOLA: u32 = 0x405;
const TTM_NEWTOOLRECTA: u32 = 0x406;
const TTM_GETTOOLINFOA: u32 = 0x408;
const TTM_SETTOOLINFOA: u32 = 0x409;
const TTM_HITTESTA: u32 = 0x40A;
const TTM_GETTEXTA: u32 = 0x40B;
const TTM_UPDATETIPTEXTA: u32 = 0x40C;
const TTM_ENUMTOOLSA: u32 = 0x40E;
const TTM_GETCURRENTTOOLA: u32 = 0x40F;
const TTM_WINDOWFROMPOINT: u32 = 0x410;
const TTM_TRACKACTIVATE: u32 = 0x411;
const TTM_TRACKPOSITION: u32 = 0x412;
const TTM_SETTIPBKCOLOR: u32 = 0x413;
const TTM_SETTIPTEXTCOLOR: u32 = 0x414;
const TTM_GETDELAYTIME: u32 = 0x415;
const TTM_GETTIPBKCOLOR: u32 = 0x416;
const TTM_GETTIPTEXTCOLOR: u32 = 0x417;
const TTM_SETMAXTIPWIDTH: u32 = 0x418;
const TTM_GETMAXTIPWIDTH: u32 = 0x419;
const TTM_SETMARGIN: u32 = 0x41A;
const TTM_GETMARGIN: u32 = 0x41B;
const TTM_POP: u32 = 0x41C;
const TTM_UPDATE: u32 = 0x41D;
const TTM_GETBUBBLESIZE: u32 = 0x41E;
const TTM_ADJUSTRECT: u32 = 0x41F;
const TTM_SETTITLEA: u32 = 0x420;
const TTM_SETTITLEW: u32 = 0x421;
const TTM_POPUP: u32 = 0x422;
const TTM_GETTITLE: u32 = 0x423;
const TTM_GETTOOLINFOW: u32 = 0x435;
const TTM_SETTOOLINFOW: u32 = 0x436;
const TTM_HITTESTW: u32 = 0x437;
const TTM_GETTEXTW: u32 = 0x438;
const TTM_UPDATETIPTEXTW: u32 = 0x439;
const TTM_GETCURRENTTOOLW: u32 = 0x43B;

const TTN_GETDISPINFOA: i32 = -520;
const TTN_GETDISPINFOW: i32 = -530;
const TTN_SHOW: i32 = -521;
const TTN_POP: i32 = -522;

nt_types::abi_struct! {
    #[layout(size = 192, no_padding)]
    /// The tooltip's block: [`ControlCommon`], then the tooltip's own fields,
    /// one 8-byte slot each. A program can reach it through the window's
    /// extra bytes, so its size stays (D688 rule 3).
    #[repr(C)]
    pub(crate) struct Tooltip {
        common: ControlCommon = 0,
        tools: ItemSlots = 32,
        /// TTM_ACTIVATE(FALSE).
        active_off: Slot<bool> = 56,
        /// The tool under the cursor or shown.
        cur: Slot<Option<usize>> = 64,
        shown: Slot<bool> = 72,
        initial: Slot<u32> = 80,
        autopop: Slot<u32> = 88,
        reshow: Slot<u32> = 96,
        /// The delays were set (else they follow the double-click time).
        delays_set: Slot<bool> = 104,
        /// TTM_SETMAXTIPWIDTH (negative: none, the default).
        maxw: Slot<i32> = 112,
        /// The colours that were set.
        bk: Slot<Option<u32>> = 120,
        fg: Slot<Option<u32>> = 128,
        margin: Slot<Margin> = 136,
        /// The text shown.
        text: Slot<ItemText> = 144,
        /// A tracking tool, and the tracking position.
        track: Slot<Option<usize>> = 152,
        trackpos: Slot<(i32, i32)> = 160,
        /// When the last tip went (tick), for the reshow delay.
        popped: Slot<u32> = 168,
        title: Slot<ItemText> = 176,
        title_icon: Slot<u32> = 184,
    }
}

/// TTM_SETMARGIN's margins, kept as four 16-bit numbers.
#[derive(Clone, Copy)]
pub(crate) struct Margin(Rect);

impl Word for Margin {
    fn from_word(w: u64) -> Margin {
        let side = |k: u32| i32::from((w >> (16 * k)) as i16);
        Margin(Rect { l: side(0), t: side(1), r: side(2), b: side(3) })
    }
    fn word(self) -> u64 {
        let side = |v: i32, k: u32| u64::from(v as u16) << (16 * k);
        side(self.0.l, 0) | side(self.0.t, 1) | side(self.0.r, 2) | side(self.0.b, 3)
    }
}

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// A tool: TTTOOLINFO's fields from uFlags on. An item of the tooltip's
    /// items block, which is comctl32's own.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Tool {
        /// uFlags, with [`T_ANSI`].
        flags: u32 = 0,
        /// Never written: zero.
        _pad0: u32 = 4,
        hwnd: Slot<Hwnd> = 8,
        /// A number, or a window under TTF_IDISHWND.
        id: Slot<Ptr> = 16,
        rect: abi::Rect = 24,
        /// What `text` is depends on it: see [`Source`].
        hinst: Slot<HModule> = 40,
        text: Slot<ItemText> = 48,
        /// lParam, from a TOOLINFO that has it (V2 and later).
        lparam: Slot<LParam> = 56,
    }
}

const TIMER_SHOW: u32 = 1;
const TIMER_POP: u32 = 2;
const TIMER_CHECK: u32 = 3;

/// Our own bit in a tool's flags: its window wants ANSI notifications.
const T_ANSI: u32 = 0x8000_0000;

/// Where a tool's text comes from.
#[derive(Clone, Copy)]
enum Source {
    /// Asked of the tool's window each time (LPSTR_TEXTCALLBACK).
    Window,
    /// The string `.1` of the module `.0`.
    Resource(HModule, u16),
    /// The tool's own copy, or none.
    Own(ItemText),
}

impl Source {
    /// What an address `p` given with the module `module` is.
    fn of(module: HModule, p: GuestPtr<u16>) -> Option<Source> {
        if p == TEXT_CALLBACK {
            Some(Source::Window)
        } else if p.addr() <= 0xFFFF && !module.is_null() {
            Some(Source::Resource(module, p.addr() as u16))
        } else {
            None
        }
    }
}

impl Tool {
    fn is(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    fn source(&self) -> Source {
        Source::of(self.hinst.get(), self.text.get().ptr()).unwrap_or(Source::Own(self.text.get()))
    }

    /// The window its mouse messages come from.
    fn window(&self) -> Hwnd {
        if self.is(tt::TTF_IDISHWND) { Hwnd::new(self.id.get()) } else { self.hwnd.get() }
    }

    /// Its text goes with it, or another takes its place.
    fn free_text(&self) {
        if let Source::Own(s) = self.source() {
            s.free();
        }
    }
}

/// A program's TOOLINFO whose size reaches lpszText.
#[derive(Clone, Copy)]
struct Info(GuestPtr<TtToolInfoW>);

impl Info {
    fn at(p: GuestPtr<TtToolInfoW>) -> Option<Info> {
        let reaches = |p| field!(p, TtToolInfoW.cb_size).read() >= offset_of!(TtToolInfoW, text) as u32;
        (!p.is_null() && reaches(p)).then_some(Info(p))
    }

    /// Does its size have lParam (V2, `TTTOOLINFOW_V2_SIZE` 64)? Smaller ones
    /// lack it.
    fn has_lparam(self) -> bool {
        field!(self.0, TtToolInfoW.cb_size).read() >= offset_of!(TtToolInfoW, reserved) as u32
    }

    fn lparam(self) -> Option<LParam> {
        self.has_lparam().then(|| LParam::new(field!(self.0, TtToolInfoW.lparam).read()))
    }

    /// Its hinst and lpszText for a tool to keep: a callback, a resource of
    /// hinst, or a copy.
    fn text(self, ansi: bool) -> (HModule, ItemText) {
        let p = GuestPtr::new(nt_types::wide(field!(self.0, TtToolInfoW.text).read()));
        let module = HModule::from_wide(nt_types::wide(field!(self.0, TtToolInfoW.hinst).read()));
        (module, Source::of(module, p).map_or_else(|| ItemText::copy(p, ansi), |_| ItemText::from_word(p.word())))
    }

    /// The program's buffer for a text.
    fn buffer(self, max: i32, ansi: bool) -> Buffer {
        Buffer { at: GuestPtr::new(nt_types::wide(field!(self.0, TtToolInfoW.text).read())), max, ansi }
    }

    /// Fill it from `tool`; a text pointer of the caller's gets the text
    /// copied (at most 80 characters, Learn's TTM_GETTOOLINFO buffer). Field
    /// stores, as far as its size goes (D688 rule 10).
    fn fill(self, tool: &Tool, ansi: bool) {
        field!(self.0, TtToolInfoW.flags).write(tool.flags & !T_ANSI);
        field!(self.0, TtToolInfoW.hwnd).write(tool.hwnd.get().raw());
        field!(self.0, TtToolInfoW.id).write(tool.id.get());
        field!(self.0, TtToolInfoW.rect).write(tool.rect);
        field!(self.0, TtToolInfoW.hinst).write(nt_types::narrow(tool.hinst.get().wide()));
        let buffer = self.buffer(80, ansi);
        match tool.source() {
            Source::Own(s) if buffer.at != TEXT_CALLBACK => drop(s.put(buffer)),
            Source::Own(_) => {}
            _ => field!(self.0, TtToolInfoW.text).write(tool.text.get().ptr().arg()),
        }
        if self.has_lparam() {
            field!(self.0, TtToolInfoW.lparam).write(tool.lparam.get().raw());
        }
    }
}

/// The string `id` of `module`, up to 511 characters.
fn load_string(module: HModule, id: u16) -> Text {
    let mut buf = [0u16; 512];
    let n = im::LoadStringW(module, id.into(), GuestPtr::of(&mut buf).cast(), 512);
    Text::given(if n <= 0 { GuestPtr::null() } else { start_of(&buf) }, false)
}

/// The screen's work area around a point.
fn work_area(at: (i32, i32)) -> Rect {
    let monitor = im::MonitorFromPoint(at.word(), 2);
    let mut mi = MonitorInfo { cb_size: size_of::<MonitorInfo>() as u32, ..MonitorInfo::default() };
    if !monitor.is_null() && im::GetMonitorInfoW(monitor, GuestPtr::of(&mut mi)) != 0 {
        return from_abi(mi.work);
    }
    Rect { l: 0, t: 0, r: im::GetSystemMetrics(0), b: im::GetSystemMetrics(1) }
}

/// TTF_SUBCLASS: the tool's window relays its mouse messages to the tooltip
/// `tip`.
extern "system" fn relay_proc(window: Hwnd, id: u32, wp: WParam, lp: LParam, _: Ptr, tip: Ptr) -> LResult {
    Tip::new(Hwnd::new(tip)).relay(window, Message { id, wp, lp });
    subclass::DefSubclassProc(window, id, wp, lp)
}

impl Ctl<Tooltip> {
    fn tools(self) -> Items<Tool> {
        Items::new(field!(self.block, Tooltip.tools))
    }

    fn tool(self, i: Option<usize>) -> Option<Tool> {
        self.tools().get(i?)
    }

    fn delays(self) -> Delays {
        if !get!(self, Tooltip.delays_set) {
            return Delays::automatic(im::GetDoubleClickTime());
        }
        Delays {
            initial: get!(self, Tooltip.initial),
            autopop: get!(self, Tooltip.autopop),
            reshow: get!(self, Tooltip.reshow),
        }
    }

    fn margin(self) -> Rect {
        get!(self, Tooltip.margin).0
    }

    fn bk(self) -> u32 {
        get!(self, Tooltip.bk).unwrap_or_else(|| sys_color(COLOR_INFOBK))
    }

    fn fg(self) -> u32 {
        get!(self, Tooltip.fg).unwrap_or_else(|| sys_color(COLOR_INFOTEXT))
    }

    /// The tool that a TOOLINFO names, by its window and id.
    fn named(self, info: Info) -> Option<usize> {
        let window = Hwnd::new(field!(info.0, TtToolInfoW.hwnd).read());
        let id = field!(info.0, TtToolInfoW.id).read();
        self.tools().places().position(|t| field!(t, Tool.hwnd).get() == window && field!(t, Tool.id).get() == id)
    }

    /// The tool that lParam's TOOLINFO names, and the TOOLINFO.
    fn asked(self, lp: LParam) -> Option<(usize, Info)> {
        let info = Info::at(lp.ptr())?;
        Some((self.named(info)?, info))
    }

    /// TTF_SUBCLASS' relay, keyed by the tooltip.
    fn relay_id(self) -> Ptr {
        nt_types::narrow(self.window.wide())
    }

    fn add_tool(self, info: Info, ansi: bool) -> Alive<bool> {
        let tools = self.tools();
        let i = tools.len();
        let Some(at) = tools.insert(i) else { return Ok(false) };
        // The TOOLINFO's fields as far as its size goes: lParam only from V2.
        field!(at, Tool.flags).set(field!(info.0, TtToolInfoW.flags).read());
        field!(at, Tool.hwnd).set(Hwnd::new(field!(info.0, TtToolInfoW.hwnd).read()));
        field!(at, Tool.id).set(field!(info.0, TtToolInfoW.id).read());
        field!(at, Tool.rect).set(field!(info.0, TtToolInfoW.rect).read());
        let (hinst, text) = info.text(ansi);
        field!(at, Tool.hinst).set(hinst);
        field!(at, Tool.text).set(text);
        if let Some(lparam) = info.lparam() {
            field!(at, Tool.lparam).set(lparam);
        }
        // The tool's window says which notifications it reads (NF_QUERY).
        let owner = field!(at, Tool.hwnd).get();
        let ansi =
            !owner.is_null() && owner.send(WM_NOTIFYFORMAT, WParam::window(self.window), LParam::number(3)).wide() == 1;
        self.alive()?;
        // The tools are read again after the window's answer.
        let Some(at) = self.tools().find(i) else { return Ok(true) };
        if ansi {
            let flags = field!(at, Tool.flags);
            flags.set(flags.get() | T_ANSI);
        }
        let tool = at.read();
        if tool.is(tt::TTF_SUBCLASS) && !tool.window().is_null() {
            let id = self.relay_id();
            subclass::SetWindowSubclass(tool.window(), SubclassProc::ours(relay_proc), id, id);
        }
        Ok(true)
    }

    fn del_tool(self, i: usize) -> Alive {
        let Some(tool) = self.tools().get(i) else { return Ok(()) };
        if get!(self, Tooltip.cur) == Some(i) || get!(self, Tooltip.track) == Some(i) {
            self.pop()?;
            set!(self, Tooltip.cur, None);
            set!(self, Tooltip.track, None);
        }
        // The tools are read again after TTN_POP.
        let tools = self.tools();
        let Some(now) = tools.get(i) else { return Ok(()) };
        tools.remove(i);
        now.free_text();
        for place in [field!(self.block, Tooltip.cur), field!(self.block, Tooltip.track)] {
            if let Some(c) = place.get()
                && c > i
            {
                place.set(Some(c - 1));
            }
        }
        // The window's relay goes with its last subclassing tool.
        let relays = |t: &Tool| t.is(tt::TTF_SUBCLASS) && t.window() == tool.window();
        if relays(&tool) && !tool.window().is_null() && !tools.places().any(|at| relays(&at.read())) {
            subclass::RemoveWindowSubclass(tool.window(), SubclassProc::ours(relay_proc), self.relay_id());
        }
        Ok(())
    }

    /// Tool `i`'s text from the TOOLINFO `info` from now on.
    fn set_text(self, i: usize, info: Info, ansi: bool) {
        let at = self.tools().at(i);
        let old = at.read();
        let (hinst, text) = info.text(ansi);
        field!(at, Tool.hinst).set(hinst);
        field!(at, Tool.text).set(text);
        old.free_text();
    }

    /// The tool under point (`x`, `y`) of `window` (its client coordinates).
    fn tool_at(self, window: Hwnd, (x, y): (i32, i32)) -> Option<usize> {
        self.tools().places().map(GuestPtr::read).position(|t| {
            if t.is(tt::TTF_IDISHWND) {
                return t.window() == window;
            }
            // A tracking tool is shown by TTM_TRACKACTIVATE only.
            !t.is(tt::TTF_TRACK) && t.window() == window && contains(from_abi(t.rect), x, y)
        })
    }

    /// The text of tool `i` for showing: its own, its resource string, or
    /// what its window answers to TTN_GETDISPINFO (TTF_DI_SETITEM keeps it).
    fn fetch_text(self, i: usize) -> Alive<Text> {
        let Some(tool) = self.tools().get(i) else { return Ok(Text::given(GuestPtr::null(), false)) };
        match tool.source() {
            Source::Own(s) => return Ok(Text::given(s.ptr(), false)),
            Source::Resource(module, id) => return Ok(load_string(module, id)),
            Source::Window => {}
        }
        let ansi = tool.is(T_ANSI);
        // NMTTDISPINFOA or NMTTDISPINFOW, as the tool's window reads, in one
        // zeroed buffer of the W form's size; the A form's tail starts 80
        // bytes earlier, after its 80-byte szText.
        let mut nm = NmTtDispInfoW::default();
        let w = GuestPtr::of(&mut nm);
        let a = w.cast::<NmTtDispInfoA>();
        let buf = if ansi { field!(a, NmTtDispInfoA.sz_text).cast() } else { field!(w, NmTtDispInfoW.sz_text).cast() };
        let (inst, flags, lparam) = if ansi {
            (field!(a, NmTtDispInfoA.hinst), field!(a, NmTtDispInfoA.flags), field!(a, NmTtDispInfoA.lparam))
        } else {
            (field!(w, NmTtDispInfoW.hinst), field!(w, NmTtDispInfoW.flags), field!(w, NmTtDispInfoW.lparam))
        };
        let text = field!(w, NmTtDispInfoW.text);
        text.write(buf.arg());
        flags.write(tool.flags & !T_ANSI);
        lparam.write(tool.lparam.get().raw());
        self.tell_tool(&tool, w.cast(), if ansi { TTN_GETDISPINFOA } else { TTN_GETDISPINFOW })?;
        let p = GuestPtr::new(nt_types::wide(text.read()));
        let out = match Source::of(HModule::from_wide(nt_types::wide(inst.read())), p) {
            _ if p.is_null() => Text::given(buf, ansi),
            Some(Source::Resource(module, id)) => load_string(module, id),
            // None for the callback marker again.
            _ => Text::given(p, ansi),
        };
        // The tools are read again after the window's answer.
        if flags.read() & tt::TTF_DI_SETITEM != 0
            && !out.is_none()
            && let Some(at) = self.tools().find(i)
        {
            let old = at.read();
            field!(at, Tool.hinst).set(HModule::NULL);
            field!(at, Tool.text).set(ItemText::copy(out.chars().ptr(), false));
            old.free_text();
        }
        Ok(out)
    }

    /// Send the window of `tool` the notification `nm`.
    fn tell_tool(self, tool: &Tool, nm: GuestPtr<NmHdr>, code: i32) -> Alive<LResult> {
        let owner = tool.hwnd.get();
        if owner.is_null() {
            return Ok(LResult::ZERO);
        }
        field!(nm, NmHdr.hwnd_from).write(self.window.raw());
        field!(nm, NmHdr.id_from).write(tool.id.get());
        field!(nm, NmHdr.code).write(code as u32);
        let answer = owner.send(WM_NOTIFY, WParam::number(nt_types::wide(tool.id.get())), LParam::at(nm));
        self.alive()?;
        Ok(answer)
    }

    fn draw_format(self) -> u32 {
        let prefix = if self.has(tt::TTS_NOPREFIX) { DT_NOPREFIX } else { 0 };
        DT_NOCLIP | prefix | if get!(self, Tooltip.maxw) >= 0 { DT_WORDBREAK } else { DT_SINGLELINE }
    }

    /// The size of a tip with `text`, in the tooltip's font.
    fn tip_size(self, text: &Text) -> (i32, i32) {
        let dc = self.dc();
        let _font = dc.select(self.font());
        let maxw = get!(self, Tooltip.maxw);
        let mut r = Rect { l: 0, t: 0, r: if maxw >= 0 { maxw } else { 0x7FFF }, b: 0 };
        if !text.is_none() {
            r = dc.draw_text(r, text.chars(), self.draw_format() | DT_CALCRECT).0;
        }
        let title = get!(self, Tooltip.title);
        if !title.is_none() {
            let t = dc.draw_text(Rect::default(), title.chars(), DT_SINGLELINE | DT_CALCRECT).0;
            r.r = r.r.max(t.r);
            r.b += t.b + 2;
        }
        tt::size((r.width(), r.height()), self.margin())
    }

    /// Where a tip of `size` for `tool` goes: below the cursor, at the
    /// tracking position, or centred under the tool.
    fn tip_place(self, tool: &Tool, size: (i32, i32), tracking: bool) -> Rect {
        if tracking {
            let at = get!(self, Tooltip.trackpos);
            return tt::place(at, size, false, work_area(at));
        }
        if tool.is(tt::TTF_CENTERTIP) {
            let w = tool.window();
            let r = if tool.is(tt::TTF_IDISHWND) { w.client() } else { from_abi(tool.rect) };
            let r = w.rect_in(Hwnd::NULL, r);
            return tt::centred(r, size, work_area((r.l, r.b)));
        }
        let at = window::cursor();
        tt::place(at, size, true, work_area(at))
    }

    /// Show tool `i`'s tip: its text, size and place, TTN_SHOW (TRUE: the
    /// owner placed it), shown without activation.
    fn show_tool(self, i: usize, tracking: bool) -> Alive {
        let text = self.fetch_text(i)?;
        if text.len() == 0 {
            return self.pop();
        }
        let size = self.tip_size(&text);
        field!(self.block, Tooltip.text).swap(text.into_item()).free();
        let Some(tool) = self.tools().get(i) else { return Ok(()) };
        let r = self.tip_place(&tool, size, tracking);
        // Hidden first so the compositor's tooltip is made again at the new
        // place.
        if get!(self, Tooltip.shown) {
            self.show(0);
        }
        // SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER.
        self.place(Hwnd::NULL, r, 0x10 | 0x4 | 0x200);
        self.alive()?;
        set!(self, Tooltip.shown, true);
        self.tell_tool(&tool, GuestPtr::of(&mut NmHdr::default()), TTN_SHOW)?;
        // SW_SHOWNOACTIVATE.
        self.show(4);
        self.alive()?;
        self.redraw();
        if !tracking {
            self.set_timer(TIMER_POP, self.delays().autopop.max(1));
            self.set_timer(TIMER_CHECK, 100);
        }
        Ok(())
    }

    /// The tool whose tip is shown, or would be.
    fn current(self) -> Option<usize> {
        get!(self, Tooltip.cur).max(get!(self, Tooltip.track))
    }

    /// Hide the tip (TTN_POP to its tool).
    fn pop(self) -> Alive {
        self.kill_timer(TIMER_SHOW);
        self.kill_timer(TIMER_POP);
        if field!(self.block, Tooltip.shown).swap(false) {
            self.show(0);
            self.alive()?;
            set!(self, Tooltip.popped, im::GetTickCount());
            if let Some(tool) = self.tool(self.current()) {
                self.tell_tool(&tool, GuestPtr::of(&mut NmHdr::default()), TTN_POP)?;
            }
        }
        if get!(self, Tooltip.cur).is_none() {
            self.kill_timer(TIMER_CHECK);
        }
        Ok(())
    }

    /// The cursor is on no tool any more.
    fn leave(self) -> Alive {
        set!(self, Tooltip.cur, None);
        self.pop()
    }

    /// TTM_RELAYEVENT: a mouse move starts the delay for the tool under the
    /// cursor (the reshow delay right after a tip), or moves to another tool;
    /// a button press hides the tip.
    fn relay_event(self, msg: GuestPtr<Msg>) -> Alive {
        if msg.is_null() || get!(self, Tooltip.active_off) || get!(self, Tooltip.track).is_some() {
            return Ok(());
        }
        let window = Hwnd::new(field!(msg, Msg.hwnd).read());
        match field!(msg, Msg.message).read() {
            WM_MOUSEMOVE => {
                let found = self.tool_at(window, LParam::new(field!(msg, Msg.l_param).read()).point());
                if found == get!(self, Tooltip.cur) {
                    return Ok(());
                }
                let was_shown = get!(self, Tooltip.shown);
                self.pop()?;
                set!(self, Tooltip.cur, found);
                if found.is_none() {
                    self.kill_timer(TIMER_CHECK);
                    return Ok(());
                }
                let d = self.delays();
                let recent = im::GetTickCount().wrapping_sub(get!(self, Tooltip.popped)) < d.initial;
                let wait = if was_shown || recent { d.reshow } else { d.initial };
                self.set_timer(TIMER_SHOW, wait.max(1));
                self.set_timer(TIMER_CHECK, 100);
                Ok(())
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK => self.pop(),
            _ => Ok(()),
        }
    }

    /// The cursor still on the current tool (in its window, on its rectangle).
    fn still_on(self) -> bool {
        let Some(tool) = self.tool(get!(self, Tooltip.cur)) else { return false };
        let w = tool.window();
        let under = im::WindowFromPoint(window::cursor().word());
        if under != w && im::IsChild(w, under) == 0 {
            return false;
        }
        let (x, y) = w.cursor();
        tool.is(tt::TTF_IDISHWND) || contains(from_abi(tool.rect), x, y)
    }

    fn timer(self, id: WParam) -> Alive {
        let is = |timer: u32| id == WParam::number(timer.into());
        if is(TIMER_SHOW) {
            self.kill_timer(TIMER_SHOW);
            match get!(self, Tooltip.cur) {
                Some(cur) if self.still_on() => self.show_tool(cur, false),
                _ => self.leave(),
            }
        } else if is(TIMER_POP) {
            self.pop()
        } else if !self.still_on() {
            self.leave()?;
            self.kill_timer(TIMER_CHECK);
            Ok(())
        } else {
            Ok(())
        }
    }

    fn paint(self, dc: HDc) {
        let c = self.client();
        dc.fill_rgb(c, self.bk());
        dc.frame(c, COLOR_INFOTEXT);
        let mut r = tt::text_rect((c.width(), c.height()), self.margin());
        let _font = dc.select(self.font());
        let title = get!(self, Tooltip.title);
        if !title.is_none() {
            dc.text(r, title.chars(), DT_SINGLELINE, self.fg());
            r.t += self.extent(self.font(), title.chars()).1 + 2;
        }
        dc.text(r, get!(self, Tooltip.text).chars(), self.draw_format(), self.fg());
    }

    /// TTM_TRACKACTIVATE: show or hide a tracking tool's tip at once.
    fn track(self, on: bool, lp: LParam) -> Alive {
        if !on {
            self.pop()?;
            set!(self, Tooltip.track, None);
            return Ok(());
        }
        let Some((i, _)) = self.asked(lp) else { return Ok(()) };
        set!(self, Tooltip.track, Some(i));
        set!(self, Tooltip.cur, None);
        self.show_tool(i, true)
    }

    /// The tip that is shown is shown again.
    fn show_again(self) -> Alive {
        match self.current() {
            Some(i) if get!(self, Tooltip.shown) => self.show_tool(i, get!(self, Tooltip.track).is_some()),
            _ => Ok(()),
        }
    }

    /// WM_DESTROY: the tools and the texts go.
    fn empty(self) -> Alive {
        [TIMER_SHOW, TIMER_POP, TIMER_CHECK].into_iter().for_each(|id| self.kill_timer(id));
        while let Some(last) = self.tools().len().checked_sub(1) {
            self.del_tool(last)?;
        }
        self.tools().clear();
        for text in [field!(self.block, Tooltip.text), field!(self.block, Tooltip.title)] {
            text.swap(ItemText::NONE).free();
        }
        Ok(())
    }
}

/// `r` with `by` around it, or without it.
fn grown(r: Rect, by: Rect, out: bool) -> Rect {
    let s = if out { 1 } else { -1 };
    Rect { l: r.l - s * by.l, t: r.t - s * by.t, r: r.r + s * by.r, b: r.b + s * by.b }
}

impl Control for Tooltip {
    const CLASS: &'static [u16] = CLASS;
    // CS_DBLCLKS and CS_SAVEBITS (Learn).
    const STYLE: u32 = 0x808;

    fn begin(c: Ctl<Tooltip>, _made: GuestPtr<CreateStructW>) {
        set!(c, Tooltip.cur, None);
        set!(c, Tooltip.track, None);
        set!(c, Tooltip.maxw, -1);
        // WS_POPUP and WS_EX_TOOLWINDOW whatever was asked; the creator's
        // tooltip styles kept.
        c.set_style((c.style() & 0xFFFF) | 0x8000_0000);
        c.set_ex_style(c.ex_style() | 0x80 | 0x8);
    }

    fn message(c: Ctl<Tooltip>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        Ok(match m.id {
            WM_DESTROY => {
                c.empty()?;
                LResult::ZERO
            }
            // The cursor goes through the tip; it never activates.
            WM_NCHITTEST => LResult::signed(-1),
            WM_MOUSEACTIVATE => LResult::signed(3),
            WM_PAINT | WM_PRINTCLIENT => {
                return c.painted(wp, |dc| {
                    c.paint(dc);
                    Ok(())
                });
            }
            WM_ERASEBKGND => LResult::TRUE,
            WM_SETFONT => {
                c.set_font(HFont::from_wide(wp.wide()));
                LResult::ZERO
            }
            WM_GETFONT => LResult::number(c.font().wide()),
            WM_TIMER => {
                c.timer(wp)?;
                LResult::ZERO
            }
            WM_NOTIFYFORMAT => LResult::signed(2),
            WM_GETTEXT => {
                let to = Buffer { at: lp.ptr(), max: wp.int(), ansi: false };
                LResult::number(get!(c, Tooltip.text).put(to) as u64)
            }
            WM_GETTEXTLENGTH => LResult::number(get!(c, Tooltip.text).chars().len() as u64),
            TTM_ACTIVATE => {
                set!(c, Tooltip.active_off, wp.is_zero());
                if wp.is_zero() {
                    c.leave()?;
                }
                LResult::ZERO
            }
            TTM_SETDELAYTIME => {
                let mut d = c.delays();
                let time = i32::from(lp.low() as i16);
                d.set(wp.uint(), time, im::GetDoubleClickTime());
                set!(c, Tooltip.initial, d.initial);
                set!(c, Tooltip.autopop, d.autopop);
                set!(c, Tooltip.reshow, d.reshow);
                set!(c, Tooltip.delays_set, wp.uint() != tt::TTDT_AUTOMATIC || time >= 0);
                LResult::ZERO
            }
            TTM_GETDELAYTIME => LResult::from(c.delays().get(wp.uint())),
            TTM_ADDTOOLA | TTM_ADDTOOLW => match Info::at(lp.ptr()) {
                Some(info) => c.add_tool(info, m.id == TTM_ADDTOOLA)?.into(),
                None => LResult::ZERO,
            },
            TTM_DELTOOLA | TTM_DELTOOLW => {
                if let Some((i, _)) = c.asked(lp) {
                    c.del_tool(i)?;
                }
                LResult::ZERO
            }
            TTM_NEWTOOLRECTA | TTM_NEWTOOLRECTW => {
                if let Some((i, info)) = c.asked(lp) {
                    field!(c.tools().at(i), Tool.rect).set(field!(info.0, TtToolInfoW.rect).read());
                }
                LResult::ZERO
            }
            TTM_GETTOOLINFOA | TTM_GETTOOLINFOW => match c.asked(lp) {
                Some((i, info)) => {
                    info.fill(&c.tools().at(i).read(), m.id == TTM_GETTOOLINFOA);
                    LResult::TRUE
                }
                None => LResult::ZERO,
            },
            TTM_SETTOOLINFOA | TTM_SETTOOLINFOW => {
                if let Some((i, info)) = c.asked(lp) {
                    let at = c.tools().at(i);
                    let ansi = field!(at, Tool.flags).get() & T_ANSI;
                    field!(at, Tool.flags).set(field!(info.0, TtToolInfoW.flags).read() | ansi);
                    field!(at, Tool.rect).set(field!(info.0, TtToolInfoW.rect).read());
                    c.set_text(i, info, m.id == TTM_SETTOOLINFOA);
                    if let Some(lparam) = info.lparam() {
                        field!(at, Tool.lparam).set(lparam);
                    }
                }
                LResult::ZERO
            }
            TTM_HITTESTA | TTM_HITTESTW => {
                if lp.is_zero() {
                    return Ok(LResult::ZERO);
                }
                let hit: GuestPtr<TtHitTestInfoW> = lp.ptr();
                let pt = field!(hit, TtHitTestInfoW.pt).read();
                let window = Hwnd::new(field!(hit, TtHitTestInfoW.hwnd).read());
                match c.tool(c.tool_at(window, (pt.x, pt.y))) {
                    Some(tool) => {
                        if let Some(info) = Info::at(field!(hit, TtHitTestInfoW.ti)) {
                            info.fill(&tool, m.id == TTM_HITTESTA);
                        }
                        LResult::TRUE
                    }
                    None => LResult::ZERO,
                }
            }
            TTM_GETTEXTA | TTM_GETTEXTW => {
                if let Some((i, info)) = c.asked(lp) {
                    // wParam: the buffer's size in characters (version 6).
                    let max = if wp.is_zero() { 80 } else { wp.int() };
                    let to = info.buffer(max, m.id == TTM_GETTEXTA);
                    match c.tools().at(i).read().source() {
                        Source::Own(s) => s.put(to),
                        _ => to.put(c.fetch_text(i)?.chars()),
                    };
                }
                LResult::ZERO
            }
            TTM_UPDATETIPTEXTA | TTM_UPDATETIPTEXTW => {
                if let Some((i, info)) = c.asked(lp) {
                    c.set_text(i, info, m.id == TTM_UPDATETIPTEXTA);
                    let track = get!(c, Tooltip.track);
                    if get!(c, Tooltip.shown) && (get!(c, Tooltip.cur) == Some(i) || track == Some(i)) {
                        c.show_tool(i, track.is_some())?;
                    }
                }
                LResult::ZERO
            }
            TTM_GETTOOLCOUNT => LResult::number(c.tools().len() as u64),
            TTM_ENUMTOOLSA | TTM_ENUMTOOLSW => match (c.tools().get(wp.wide() as usize), Info::at(lp.ptr())) {
                (Some(tool), Some(info)) => {
                    info.fill(&tool, m.id == TTM_ENUMTOOLSA);
                    LResult::TRUE
                }
                _ => LResult::ZERO,
            },
            TTM_GETCURRENTTOOLA | TTM_GETCURRENTTOOLW => match c.tool(c.current()) {
                Some(tool) if get!(c, Tooltip.shown) => {
                    if let Some(info) = Info::at(lp.ptr()) {
                        info.fill(&tool, m.id == TTM_GETCURRENTTOOLA);
                    }
                    LResult::TRUE
                }
                _ => LResult::ZERO,
            },
            TTM_WINDOWFROMPOINT => {
                let pt = lp.ptr::<Point>().read();
                LResult::window(im::WindowFromPoint((pt.x, pt.y).word()))
            }
            TTM_RELAYEVENT => {
                c.relay_event(lp.ptr())?;
                LResult::ZERO
            }
            TTM_TRACKACTIVATE => {
                c.track(!wp.is_zero(), lp)?;
                LResult::ZERO
            }
            TTM_TRACKPOSITION => {
                set!(c, Tooltip.trackpos, lp.point());
                if let Some(i) = get!(c, Tooltip.track)
                    && get!(c, Tooltip.shown)
                {
                    c.show_tool(i, true)?;
                }
                LResult::ZERO
            }
            TTM_SETTIPBKCOLOR => {
                set!(c, Tooltip.bk, Some(wp.uint()));
                c.redraw();
                LResult::ZERO
            }
            TTM_SETTIPTEXTCOLOR => {
                set!(c, Tooltip.fg, Some(wp.uint()));
                c.redraw();
                LResult::ZERO
            }
            TTM_GETTIPBKCOLOR => LResult::from(c.bk()),
            TTM_GETTIPTEXTCOLOR => LResult::from(c.fg()),
            TTM_SETMAXTIPWIDTH => LResult::signed(field!(c.block, Tooltip.maxw).swap(lp.int())),
            TTM_GETMAXTIPWIDTH => LResult::signed(get!(c, Tooltip.maxw)),
            TTM_SETMARGIN => {
                if !lp.is_zero() {
                    set!(c, Tooltip.margin, Margin(from_abi(lp.ptr().read())));
                }
                LResult::ZERO
            }
            TTM_GETMARGIN => {
                if !lp.is_zero() {
                    lp.ptr().write(to_abi(c.margin()));
                }
                LResult::ZERO
            }
            TTM_POP => {
                c.leave()?;
                LResult::ZERO
            }
            TTM_POPUP => {
                if let Some(i) = get!(c, Tooltip.cur) {
                    c.show_tool(i, false)?;
                }
                LResult::ZERO
            }
            TTM_UPDATE => {
                c.show_again()?;
                LResult::ZERO
            }
            TTM_GETBUBBLESIZE => match c.asked(lp) {
                Some((i, _)) => {
                    let (w, h) = c.tip_size(&c.fetch_text(i)?);
                    LResult::pair(w, h)
                }
                None => LResult::ZERO,
            },
            TTM_ADJUSTRECT => {
                if lp.is_zero() {
                    return Ok(LResult::ZERO);
                }
                // Text rectangle to window rectangle (TRUE) or back.
                let (x, y) = (1 + tt::INSET.0, 1 + tt::INSET.1);
                let mg = c.margin();
                let around = Rect { l: x + mg.l, t: y + mg.t, r: x + mg.r, b: y + mg.b };
                lp.ptr().write(to_abi(grown(from_abi(lp.ptr().read()), around, !wp.is_zero())));
                LResult::TRUE
            }
            TTM_SETTITLEA | TTM_SETTITLEW => {
                let title = ItemText::copy(lp.ptr(), m.id == TTM_SETTITLEA);
                field!(c.block, Tooltip.title).swap(title).free();
                set!(c, Tooltip.title_icon, wp.uint());
                LResult::TRUE
            }
            TTM_GETTITLE => {
                if !lp.is_zero() {
                    let to: GuestPtr<TtGetTitle> = lp.ptr();
                    field!(to, TtGetTitle.bitmap).write(get!(c, Tooltip.title_icon));
                    let max = field!(to, TtGetTitle.cch).read() as i32;
                    let at = GuestPtr::new(nt_types::wide(field!(to, TtGetTitle.title).read()));
                    get!(c, Tooltip.title).put(Buffer { at, max, ansi: false });
                }
                LResult::ZERO
            }
            WM_NCDESTROY | CCM_SETWINDOWTHEME | CCM_GETVERSION => c.default(m),
            _ => c.default_proc(m),
        })
    }
}
