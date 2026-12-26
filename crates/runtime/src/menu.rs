//! Menus (M9 Task 26, D370) behind the private window bridge: the objects
//! are nt-layer's (`Desktop::menus`); user32 turns the A and W functions
//! and the MF_* forms into MENUITEMINFOW records with UTF-16 strings.

use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::rect::Rect;
use guest_mem::{GuestMemoryExt, GuestPtr, Plain, field, to_bytes};
use nt_layer::menus::{INVALID_MENU, Info, MenuInfo, PopupLayout, RESOURCE_DATA_NOT_FOUND, mf, miim};
use nt_types::abi::{self, MenuBarInfo, MenuItemInfoW};
use nt_types::window::menu as sel;

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const INVALID_WINDOW: u32 = 1400;
const CHILD_WINDOW_MENU: u32 = 1436;
const NOT_SUPPORTED: u32 = 50;
const WS_CHILD: u32 = 0x4000_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
/// A menu bar item's padding on either side of its label (D384).
const ITEM_PAD: i32 = 6;
/// COLOR_MENUTEXT, COLOR_GRAYTEXT and COLOR_HIGHLIGHTTEXT.
const MENUTEXT: usize = 7;
const GRAYTEXT: usize = 17;
const HIGHLIGHTTEXT: usize = 14;
/// COLOR_MENU + 1, COLOR_BTNSHADOW + 1, COLOR_BTNHIGHLIGHT + 1 and
/// COLOR_MENUHILIGHT + 1 as FillRect brushes.
const MENU_BRUSH: u64 = 5;
const SHADOW_BRUSH: u64 = 17;
const HILIGHT_BRUSH: u64 = 21;
const SELECTED_BRUSH: u64 = 30;
/// The menu window's styles (run r3 menu-window-style, -exstyle).
const POPUP_STYLE: u32 = 0x9480_0000;
const POPUP_EX: u32 = 0x189;
const POPUP_ALREADY_ACTIVE: u32 = 1446;
/// COLOR_MENUBAR + 1 and COLOR_WINDOW + 1 as FillRect brushes.
const MENUBAR_BRUSH: u64 = 31;
const WINDOW_BRUSH: u64 = 6;
const OBJID_MENU: u32 = 0xFFFF_FFFD;
const OBJID_SYSMENU: u32 = 0xFFFF_FFFF;
/// MENUITEMINFOW's two sizes: whole, and without hbmpItem.
const FULL_ITEM_INFO: u32 = MenuItemInfoW::SIZE as u32;
const SHORT_ITEM_INFO: u32 = std::mem::offset_of!(MenuItemInfoW, bmp_item) as u32;

/// The most of a template in memory that is read.
const MAX_TEMPLATE: usize = 1 << 18;

impl<H: Host> Runtime<H> {
    /// LoadMenuIndirect: the template at `at`, whose size nobody gives, is
    /// read page by page until its last item is there. One that never ends,
    /// or runs into memory that cannot be read, is no template.
    fn load_menu_in_memory(&self, at: u64) -> R {
        let mut b = Vec::new();
        loop {
            let next = at.checked_add(b.len() as u64).ok_or(BAD_POINTER)?;
            match self.mem.read_vec(next, 4096 - (next & 4095) as usize) {
                Ok(page) => b.extend(page),
                Err(_) => return Err(if b.is_empty() { BAD_POINTER } else { RESOURCE_DATA_NOT_FOUND }),
            }
            match lock(&self.windows).menus.load(&b) {
                Err(RESOURCE_DATA_NOT_FOUND) if b.len() < MAX_TEMPLATE => {}
                done => return done,
            }
        }
    }

    /// A MENUITEMINFOW (cbSize 80, or 72 without hbmpItem; any other is
    /// ERROR_INVALID_PARAMETER, run r3 menu-iteminfo-bad-cbsize).
    fn read_item_info(&self, at: u64) -> std::result::Result<(Info, u32), u32> {
        let size = self.item_info_size(at)?;
        let m = self.read_item_record(at, size)?;
        let mut info = Info {
            mask: m.mask,
            kind: m.kind,
            state: m.state,
            id: m.id,
            submenu: m.sub_menu,
            checked: m.bmp_checked,
            unchecked: m.bmp_unchecked,
            data: m.item_data,
            type_data: m.type_data,
            bitmap: if size == FULL_ITEM_INFO { m.bmp_item } else { 0 },
            text: None,
        };
        if size == SHORT_ITEM_INFO {
            info.mask &= !miim::BITMAP;
        }
        let string = info.mask & miim::STRING != 0
            || (info.mask & miim::TYPE != 0 && info.kind & (mf::BITMAP | mf::SEPARATOR | mf::OWNERDRAW) == 0);
        if string && info.type_data != 0 {
            info.text = Some(nt_layer::windows::wide_units(&*self.mem, info.type_data)?);
        }
        Ok((info, size))
    }

    /// GetMenuItemInfoW's answer into the caller's record: the fields its
    /// mask names; a string goes to dwTypeData (at most cch - 1 units and a
    /// NUL), cch becomes its length (run r3 menu-iteminfo-*).
    fn write_item_info(&self, at: u64, size: u32, mask: u32, it: &nt_layer::menus::Item) -> R {
        let mut m = self.read_item_record(at, size)?;
        if mask & (miim::FTYPE | miim::TYPE) != 0 {
            m.kind = it.kind;
        }
        if mask & miim::STATE != 0 {
            m.state = it.state;
        }
        if mask & miim::ID != 0 {
            m.id = it.id;
        }
        if mask & miim::SUBMENU != 0 {
            m.sub_menu = it.submenu;
        }
        if mask & miim::CHECKMARKS != 0 {
            m.bmp_checked = it.checked;
            m.bmp_unchecked = it.unchecked;
        }
        if mask & miim::DATA != 0 {
            m.item_data = it.data;
        }
        if mask & miim::BITMAP != 0 && size == FULL_ITEM_INFO {
            m.bmp_item = it.bitmap;
        }
        let mut text: Option<(u64, Vec<u16>)> = None;
        let string_item = it.kind & (mf::BITMAP | mf::SEPARATOR | mf::OWNERDRAW) == 0;
        if mask & miim::TYPE != 0 && it.kind & mf::BITMAP != 0 {
            m.type_data = it.bitmap;
        } else if mask & miim::STRING != 0 || (mask & miim::TYPE != 0 && string_item) {
            let s = if string_item { it.text.clone().unwrap_or_default() } else { Vec::new() };
            let (buffer, cch) = (m.type_data, m.cch as usize);
            if buffer == 0 {
                m.cch = s.len() as u32;
            } else {
                let n = s.len().min(cch.saturating_sub(1));
                m.cch = n as u32;
                if cch > 0 {
                    text = Some((buffer, s[..n].iter().copied().chain([0]).collect()));
                }
            }
        }
        if let Some((p, t)) = text {
            let bytes: Vec<u8> = t.iter().flat_map(|c| c.to_le_bytes()).collect();
            self.mem.write(p, &bytes).map_err(|_| BAD_POINTER)?;
        }
        // The caller's cbSize bytes back, with the fields set (D688 rule 10).
        self.mem.write(at, &to_bytes(&m)[..size as usize]).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }

    /// The caller's MENUITEMINFOW `cbSize`: 80, or 72 without hbmpItem;
    /// any other is ERROR_INVALID_PARAMETER (run r3
    /// menu-iteminfo-bad-cbsize).
    fn item_info_size(&self, at: u64) -> std::result::Result<u32, u32> {
        let p = GuestPtr::<MenuItemInfoW>::new(at);
        let size = self.mem.read_pod(field!(p, MenuItemInfoW.cb_size)).map_err(|_| BAD_POINTER)?;
        if size != FULL_ITEM_INFO && size != SHORT_ITEM_INFO {
            return Err(INVALID_PARAMETER);
        }
        Ok(size)
    }

    /// The record's first `size` bytes (80 or 72), read alone; a 72-byte
    /// record's hbmpItem is zero.
    fn read_item_record(&self, at: u64, size: u32) -> std::result::Result<MenuItemInfoW, u32> {
        let mut b = self.mem.read_vec(at, size as usize).map_err(|_| BAD_POINTER)?;
        b.resize(MenuItemInfoW::SIZE, 0);
        Ok(MenuItemInfoW::read_from(&b).expect("the structure's bytes"))
    }

    fn read_menu_info(&self, at: u64) -> std::result::Result<(u32, MenuInfo), u32> {
        let m = self.mem.read_pod(GuestPtr::<abi::MenuInfo>::new(at)).map_err(|_| BAD_POINTER)?;
        if m.cb_size != abi::MenuInfo::SIZE as u32 {
            return Err(INVALID_PARAMETER);
        }
        let info = MenuInfo {
            style: m.style,
            max_height: m.cy_max,
            background: m.hbr_back,
            help: m.context_help_id,
            data: m.menu_data,
        };
        Ok((m.mask, info))
    }

    /// A top-level window's menu bar and its rectangle in window
    /// coordinates (the band above the client, less its 1-pixel line).
    fn bar_of(&self, hwnd: u64) -> std::result::Result<Option<(u64, Rect, Rect)>, u32> {
        let ui = lock(&self.windows);
        let w = ui.windows.get(hwnd).map_err(|_| INVALID_WINDOW)?;
        if w.geo.bar == 0 || w.style & WS_CHILD != 0 {
            return Ok(None);
        }
        let c = w.geo.client;
        let r = ui.windows.screen_rect(hwnd).map_err(|_| INVALID_WINDOW)?;
        Ok(Some((
            w.menu,
            // Across a vertical scroll bar too (D395).
            Rect::new(c.left, c.top - w.geo.bar, c.right + w.geo.scroll.0, c.top - 1),
            Rect::new(r.left, r.top, r.right, r.bottom),
        )))
    }

    /// The menu font (NONCLIENTMETRICS' lfMenuFont) at window `hwnd`'s DPI.
    fn menu_font(&self, hwnd: u64) -> std::result::Result<text::Font, u32> {
        let dpi = {
            let ui = lock(&self.windows);
            let w = ui.windows.get(hwnd).map_err(|_| INVALID_WINDOW)?;
            crate::geometry::window_dpi(&ui.display, w)
        };
        self.realize(&display::metrics::nonclient(dpi).font.log_font_w())
    }

    /// The menu bar's item spans, measured in the menu font (nothing
    /// measured without a font).
    fn spans(&self, hwnd: u64, menu: u64) -> Vec<(i32, i32)> {
        let font = self.menu_font(hwnd).ok();
        let mut measure = |t: &[u16]| font.as_ref().map_or(0, |f| lock(&self.fonts).layout(f, t).width);
        lock(&self.windows).menus.bar_spans(menu, &mut measure, ITEM_PAD)
    }

    /// DefWindowProc's WM_NCPAINT of the menu bar through window DC `hdc`:
    /// the bar in COLOR_MENUBAR, the line under it in COLOR_WINDOW, each
    /// label in the menu font in COLOR_MENUTEXT (COLOR_GRAYTEXT when grayed
    /// or disabled), centred in the bar's height. Mnemonics are not
    /// underlined: Windows shows them once the keyboard is used (keyboard
    /// cues, off by default).
    fn draw_bar(&self, hwnd: u64, hdc: u64) -> R {
        let Some((menu, band, _)) = self.bar_of(hwnd)? else { return Ok(0) };
        {
            let f = self.rt_frames();
            let mem = &*self.mem;
            let mut g = lock(&self.gdi);
            g.fill_rect(hdc, mem, &f, band, MENUBAR_BRUSH)?;
            let line = Rect::new(band.left, band.bottom, band.right, band.bottom + 1);
            g.fill_rect(hdc, mem, &f, line, WINDOW_BRUSH)?;
        }
        let Ok(font) = self.menu_font(hwnd) else { return Ok(1) };
        let spans = self.spans(hwnd, menu);
        let items: Vec<(Vec<u16>, bool, bool)> = {
            let ui = lock(&self.windows);
            ui.menus.get(menu).map_or(Vec::new(), |m| {
                m.items
                    .iter()
                    .map(|it| (it.bar_label(), it.state & (mf::GRAYED | mf::DISABLED) != 0, it.is_separator()))
                    .collect()
            })
        };
        use gdi::objects::text::state;
        let old_color = lock(&self.gdi).text_state(hdc, state::TEXT_COLOR, None)?;
        let y = band.top + (band.height() - font.metrics.height) / 2;
        for ((text, gray, separator), (left, _)) in items.iter().zip(spans) {
            if *separator || text.is_empty() {
                continue;
            }
            let mut g = lock(&self.gdi);
            let color = g.sys_color(if *gray { GRAYTEXT } else { MENUTEXT });
            g.text_state(hdc, state::TEXT_COLOR, Some(color))?;
            drop(g);
            self.draw_label(hdc, &font, (band.left + left + ITEM_PAD, y), band, text)?;
        }
        lock(&self.gdi).text_state(hdc, state::TEXT_COLOR, Some(old_color))?;
        Ok(1)
    }

    fn dpi_of(&self, hwnd: u64) -> u32 {
        let ui = lock(&self.windows);
        ui.windows.get(hwnd).map_or(96, |w| crate::geometry::window_dpi(&ui.display, w))
    }

    /// A popup menu's font and layout at `dpi` (D386): rows of 22 pixels at
    /// 96 DPI (r3's menu window: 72 = 3 rows of 22 and its 3-pixel frame),
    /// or the font's height and 6 when taller; separators of 9.
    fn popup_layout(&self, menu: u64, dpi: u32) -> std::result::Result<(text::Font, PopupLayout), u32> {
        let font = self.realize(&display::metrics::nonclient(dpi).font.log_font_w())?;
        let s = |v: i32| v * dpi as i32 / 96;
        let item = s(22).max(font.metrics.height + s(6));
        let mut measure = |t: &[u16]| lock(&self.fonts).layout(&font, t).width;
        let l = lock(&self.windows).menus.popup_layout(menu, &mut measure, item, s(9), dpi);
        Ok((font, l))
    }

    /// Paint popup menu window `hwnd` (D386) through its window DC: the
    /// menu colour inside a 1-pixel shadow border, each item's label,
    /// accelerator, check mark and submenu arrow, item `selected`
    /// highlighted, separators as an etched line.
    fn draw_popup(&self, hwnd: u64, hdc: u64, menu: u64, selected: usize) -> R {
        let dpi = self.dpi_of(hwnd);
        let s = |v: i32| v * dpi as i32 / 96;
        let (font, l) = self.popup_layout(menu, dpi)?;
        let (w, h) = {
            let ui = lock(&self.windows);
            let g = &ui.windows.get(hwnd).map_err(|_| INVALID_WINDOW)?.geo;
            (g.rect.width(), g.rect.height())
        };
        let f = display::metrics::frame(POPUP_STYLE, POPUP_EX, false, dpi);
        {
            let fr = self.rt_frames();
            let mem = &*self.mem;
            let mut g = lock(&self.gdi);
            g.fill_rect(hdc, mem, &fr, Rect::new(0, 0, w, h), MENU_BRUSH)?;
            for r in
                [Rect::new(0, 0, w, 1), Rect::new(0, h - 1, w, h), Rect::new(0, 0, 1, h), Rect::new(w - 1, 0, w, h)]
            {
                g.fill_rect(hdc, mem, &fr, r, SHADOW_BRUSH)?;
            }
        }
        let items: Vec<nt_layer::menus::Item> =
            lock(&self.windows).menus.get(menu).map_or(Vec::new(), |m| m.items.clone());
        use gdi::objects::text::state;
        let old_color = lock(&self.gdi).text_state(hdc, state::TEXT_COLOR, None)?;
        for (i, (it, &(top, bottom))) in items.iter().zip(&l.rows).enumerate() {
            let row = Rect::new(f[0], f[1] + top, w - f[2], f[1] + bottom);
            if it.is_separator() {
                let y = (row.top + row.bottom) / 2;
                let line = Rect::new(f[0] + l.label_left - s(4), y, w - f[2] - s(4), y + 1);
                let fr = self.rt_frames();
                let mut g = lock(&self.gdi);
                g.fill_rect(hdc, &*self.mem, &fr, line, SHADOW_BRUSH)?;
                g.fill_rect(hdc, &*self.mem, &fr, line.offset(0, 1), HILIGHT_BRUSH)?;
                continue;
            }
            let gray = it.state & (mf::GRAYED | mf::DISABLED) != 0;
            if i == selected {
                let fr = self.rt_frames();
                lock(&self.gdi).fill_rect(hdc, &*self.mem, &fr, row, SELECTED_BRUSH)?;
            }
            let index = if gray {
                GRAYTEXT
            } else if i == selected {
                HIGHLIGHTTEXT
            } else {
                MENUTEXT
            };
            let mut g = lock(&self.gdi);
            let color = g.sys_color(index);
            g.text_state(hdc, state::TEXT_COLOR, Some(color))?;
            drop(g);
            let y = row.top + (row.height() - font.metrics.height) / 2;
            let t = it.text.as_deref().unwrap_or(&[]);
            let (label, _) = nt_layer::menus::label(t);
            self.draw_label(hdc, &font, (row.left + l.label_left, y), row, &label)?;
            if let Some(tab) = t.iter().position(|&c| c == u16::from(b'\t')) {
                self.draw_label(hdc, &font, (row.left + l.accel_left, y), row, &t[tab + 1..])?;
            }
            if it.state & mf::CHECKED != 0 {
                let mark: &[u16] = if it.kind & mf::RADIOCHECK != 0 { &[0x25CF] } else { &[0x2713] };
                self.draw_label(hdc, &font, (row.left + s(10), y), row, mark)?;
            }
            if it.submenu != 0 {
                self.draw_label(hdc, &font, (row.right - s(20), y), row, &[0x25B8])?;
            }
        }
        lock(&self.gdi).text_state(hdc, state::TEXT_COLOR, Some(old_color))?;
        Ok(1)
    }

    pub(crate) fn menu_op(&self, a: [u64; 12]) -> R {
        let (h, item, by) = (a[1], a[2] as u32, a[3] & 1 != 0);
        match a[0] {
            sel::CREATE => Ok(lock(&self.windows).menus.create(a[1] != 0)?),
            sel::DESTROY => lock(&self.windows).menus.destroy(h).map(|()| 1),
            sel::IS => lock(&self.windows).menus.get(h).map(|_| 1),
            sel::COUNT => Ok(lock(&self.windows).menus.count(h)? as u64),
            sel::ITEM_ID => Ok(u64::from(lock(&self.windows).menus.item_id(h, item)?)),
            sel::STATE => Ok(u64::from(lock(&self.windows).menus.state(h, item, by)?.unwrap_or(u32::MAX))),
            sel::STRING => {
                let s = lock(&self.windows).menus.string(h, item, by)?;
                let (buffer, cap) = (a[4], a[5] as usize);
                if buffer == 0 {
                    return Ok(s.len() as u64);
                }
                if cap == 0 {
                    return Ok(0);
                }
                let n = s.len().min(cap - 1);
                let bytes: Vec<u8> = s[..n].iter().copied().chain([0]).flat_map(u16::to_le_bytes).collect();
                self.mem.write(buffer, &bytes).map_err(|_| BAD_POINTER)?;
                Ok(n as u64)
            }
            sel::INSERT => {
                let (info, _) = self.read_item_info(a[4])?;
                lock(&self.windows).menus.insert(h, item, by, &info).map(|()| 1)
            }
            sel::SET_ITEM => {
                let (info, _) = self.read_item_info(a[4])?;
                lock(&self.windows).menus.set_item(h, item, by, &info, a[5] != 0).map(|()| 1)
            }
            sel::GET_ITEM => {
                let size = self.item_info_size(a[4])?;
                let p = GuestPtr::<MenuItemInfoW>::new(a[4]);
                let mask = self.mem.read_pod(field!(p, MenuItemInfoW.mask)).map_err(|_| BAD_POINTER)?;
                let it = lock(&self.windows).menus.item_info(h, item, by)?;
                self.write_item_info(a[4], size, mask, &it)
            }
            sel::DELETE => Ok(u64::from(lock(&self.windows).menus.delete(h, item, by, a[4] != 0)?)),
            sel::CHECK => {
                let old = lock(&self.windows).menus.check(h, item, by, a[4] != 0)?;
                Ok(old.map_or(u64::MAX, u64::from))
            }
            sel::RADIO => {
                let (first, last, check, by) = (a[2] as u32, a[3] as u32, a[4] as u32, a[5] & 1 != 0);
                lock(&self.windows).menus.radio(h, first, last, check, by).map(|()| 1)
            }
            sel::ENABLE => {
                let old = lock(&self.windows).menus.enable(h, item, by, a[4] as u32)?;
                Ok(old.map_or(u64::MAX, u64::from))
            }
            sel::DEFAULT_GET => Ok(u64::from(lock(&self.windows).menus.default_item(h, a[2] != 0, a[3] as u32)?)),
            sel::DEFAULT_SET => Ok(u64::from(lock(&self.windows).menus.set_default(h, item, by)?)),
            sel::SUBMENU => Ok(lock(&self.windows).menus.submenu(h, item)?),
            sel::BITMAPS => lock(&self.windows).menus.set_bitmaps(h, item, by, a[4], a[5]).map(|()| 1),
            sel::INFO_GET => {
                let (mask, _) = self.read_menu_info(a[2])?;
                let i = lock(&self.windows).menus.info(h)?;
                // The caller's 40 bytes again, the fields the mask names
                // replaced, all written back.
                let at = GuestPtr::<abi::MenuInfo>::new(a[2]);
                let mut m = self.mem.read_pod(at).map_err(|_| BAD_POINTER)?;
                use nt_layer::menus::mim;
                if mask & mim::STYLE != 0 {
                    m.style = i.style;
                }
                if mask & mim::MAXHEIGHT != 0 {
                    m.cy_max = i.max_height;
                }
                if mask & mim::BACKGROUND != 0 {
                    m.hbr_back = i.background;
                }
                if mask & mim::HELPID != 0 {
                    m.context_help_id = i.help;
                }
                if mask & mim::MENUDATA != 0 {
                    m.menu_data = i.data;
                }
                self.mem.write_pod(at, &m).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::INFO_SET => {
                let (mask, info) = self.read_menu_info(a[2])?;
                lock(&self.windows).menus.set_info(h, mask, info).map(|()| 1)
            }
            sel::SET_MENU => {
                let (hwnd, menu) = (a[1], a[2]);
                let mut ui = lock(&self.windows);
                let w = ui.windows.get(hwnd).map_err(|_| INVALID_WINDOW)?;
                if w.style & WS_CHILD != 0 {
                    return Err(CHILD_WINDOW_MENU);
                }
                if menu != 0 && !ui.menus.is_menu(menu) {
                    return Err(INVALID_MENU);
                }
                ui.windows.get_mut(hwnd).map_err(|_| INVALID_WINDOW)?.menu = menu;
                Ok(1)
            }
            sel::GET_MENU => Ok(lock(&self.windows).windows.get(a[1]).map_err(|_| INVALID_WINDOW)?.menu),
            sel::HAS_BAR => {
                let ui = lock(&self.windows);
                let w = ui.windows.get(a[1]).map_err(|_| INVALID_WINDOW)?;
                Ok(u64::from(w.style & WS_CHILD == 0 && w.menu != 0))
            }
            sel::SYSTEM => {
                let (hwnd, revert) = (a[1], a[2] != 0);
                let mut ui = lock(&self.windows);
                let w = ui.windows.get(hwnd).map_err(|_| INVALID_WINDOW)?;
                // A child without WS_SYSMENU has none (run r3
                // menu-system-child zero); an MDI child has one (D1314).
                if w.style & (WS_CHILD | WS_SYSMENU) == WS_CHILD {
                    return Ok(0);
                }
                if revert {
                    ui.menus.revert_system(hwnd);
                    return Ok(0);
                }
                Ok(ui.menus.system(hwnd)?)
            }
            sel::BAR_INFO => self.bar_info(a[1], a[2] as u32, a[3] as u32, a[4]),
            sel::LOAD if a[3] != 0 => self.load_menu_in_memory(a[1]),
            sel::LOAD => {
                let size = (a[2] as usize).min(1 << 20);
                let b = self.mem.read_vec(a[1], size).map_err(|_| BAD_POINTER)?;
                Ok(lock(&self.windows).menus.load(&b)?)
            }
            sel::DRAW_BAR => self.draw_bar(a[1], a[2]),
            sel::TRACK => {
                let tid = self.tid();
                let mut ui = lock(&self.windows);
                if a[3] == 0 {
                    ui.menus.track_end(tid);
                    return Ok(1);
                }
                if ui.menus.track_begin(tid, a[1], a[2]) { Ok(1) } else { Err(POPUP_ALREADY_ACTIVE) }
            }
            sel::END_MENU => {
                let tid = self.tid();
                lock(&self.windows).menus.end_menu(tid);
                Ok(1)
            }
            sel::TRACK_ENDED => {
                let tid = self.tid();
                Ok(u64::from(lock(&self.windows).menus.tracking(tid).is_some_and(|t| t.ended)))
            }
            sel::POPUP_SIZE => {
                let dpi = self.dpi_of(a[2]);
                let (_, l) = self.popup_layout(a[1], dpi)?;
                let f = display::metrics::frame(POPUP_STYLE, POPUP_EX, false, dpi);
                let (w, h) = (l.width + f[0] + f[2], l.height + f[1] + f[3]);
                Ok((u64::from(w as u32) << 32) | u64::from(h as u32))
            }
            sel::DRAW_POPUP => self.draw_popup(a[1], a[2], a[3], a[4] as usize),
            sel::MNEMONIC => {
                let found = lock(&self.windows).menus.mnemonic(a[1], a[2] as u16);
                let first = found.first().map_or(u32::MAX, |&i| i as u32);
                Ok((u64::from(found.len() as u32) << 32) | u64::from(first))
            }
            sel::POPUP_ITEM_AT => {
                let rows = self.popup_rows(a[1], a[2])?;
                Ok(item_at(&rows, a[3] as i32, a[4] as i32))
            }
            sel::BAR_ITEM_AT => {
                let Some((menu, band, screen)) = self.bar_of(a[1])? else { return Ok(u64::MAX) };
                let items = bar_rects(&self.spans(a[1], menu), band.offset(screen.left, screen.top));
                Ok(item_at(&items, a[2] as i32, a[3] as i32))
            }
            sel::ITEM_RECT => {
                let rows = self.popup_rows(a[1], a[2])?;
                let Some(r) = rows.get(a[3] as usize) else { return Ok(0) };
                self.mem.write(a[4], &r.to_bytes()).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// Popup menu window `window`'s item rows on screen: D386's layout of
    /// `menu` inside the window's frame, as [`Self::draw_popup`] draws them.
    fn popup_rows(&self, window: u64, menu: u64) -> std::result::Result<Vec<Rect>, u32> {
        // A handle that is no menu is ERROR_INVALID_MENU_HANDLE, as every
        // other MENU selector answers it.
        lock(&self.windows).menus.get(menu)?;
        let dpi = self.dpi_of(window);
        let (_, l) = self.popup_layout(menu, dpi)?;
        let r = lock(&self.windows).windows.screen_rect(window).map_err(|_| INVALID_WINDOW)?;
        let f = display::metrics::frame(POPUP_STYLE, POPUP_EX, false, dpi);
        Ok(popup_rects(&l.rows, f, Rect::new(r.left, r.top, r.right, r.bottom)))
    }

    /// GetMenuBarInfo: OBJID_MENU's bar (item 0) or one of its items (a
    /// missing item is FALSE with no error, run r3 menu-barinfo-item9); a
    /// window that is not a menu window answers OBJID_CLIENT with
    /// ERROR_INVALID_MENU_HANDLE (menu-barinfo-client).
    fn bar_info(&self, hwnd: u64, object: u32, item: u32, out: u64) -> R {
        let out = GuestPtr::<MenuBarInfo>::new(out);
        let size = self.mem.read_pod(field!(out, MenuBarInfo.cb_size)).map_err(|_| BAD_POINTER)?;
        if size != MenuBarInfo::SIZE as u32 {
            return Err(INVALID_PARAMETER);
        }
        match object {
            OBJID_MENU => {}
            OBJID_SYSMENU => return Err(NOT_SUPPORTED),
            _ => {
                lock(&self.windows).windows.get(hwnd).map_err(|_| INVALID_WINDOW)?;
                return Err(INVALID_MENU);
            }
        }
        let (menu, band, screen) = self.bar_of(hwnd)?.ok_or(INVALID_MENU)?;
        let spans = self.spans(hwnd, menu);
        // Window coordinates to screen.
        let mut r = band.offset(screen.left, screen.top);
        if item != 0 {
            let Some(&(l, rr)) = spans.get(item as usize - 1) else { return Ok(0) };
            r = Rect::new(r.left + l, r.top, (r.left + rr).min(r.right), r.bottom);
        }
        let bar = abi::Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
        let info = MenuBarInfo { cb_size: MenuBarInfo::SIZE as u32, bar, menu, ..MenuBarInfo::default() };
        self.mem.write_pod(out, &info).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }
}

/// A popup's item rows (`rows` in its client) on screen, for window
/// rectangle `window` with frame `f` (left, top, right, bottom).
fn popup_rects(rows: &[(i32, i32)], f: [i32; 4], window: Rect) -> Vec<Rect> {
    rows.iter()
        .map(|&(t, b)| Rect::new(window.left + f[0], window.top + f[1] + t, window.right - f[2], window.top + f[1] + b))
        .collect()
}

/// The menu bar's items on screen: `spans` from the left of `band` (the
/// bar's band on screen), cut at its right (GetMenuBarInfo's items).
fn bar_rects(spans: &[(i32, i32)], band: Rect) -> Vec<Rect> {
    spans
        .iter()
        .map(|&(l, r)| Rect::new(band.left + l, band.top, (band.left + r).min(band.right), band.bottom))
        .collect()
}

/// The item of `items` holding (x, y), or -1.
fn item_at(items: &[Rect], x: i32, y: i32) -> u64 {
    items.iter().position(|r| r.contains(x, y)).map_or(u64::MAX, |i| i as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_hit_testing_follows_the_drawn_rows_inside_the_frame() {
        // r4's P at 96 DPI: three rows of 22, a separator of 9, a row of 22,
        // in a window at (100, 50) with a 3-pixel frame.
        let rows = [(0, 22), (22, 44), (44, 66), (66, 75), (75, 97)];
        let w = Rect::new(100, 50, 230, 153);
        let r = popup_rects(&rows, [3, 3, 3, 3], w);
        assert_eq!(r[0], Rect::new(103, 53, 227, 75));
        assert_eq!(r[4], Rect::new(103, 128, 227, 150));
        assert_eq!(item_at(&r, 103, 53), 0);
        assert_eq!(item_at(&r, 150, 75), 1);
        assert_eq!(item_at(&r, 150, 120), 3);
        assert_eq!(item_at(&r, 150, 149), 4);
        // The frame and outside: none.
        assert_eq!(item_at(&r, 101, 60), u64::MAX);
        assert_eq!(item_at(&r, 228, 60), u64::MAX);
        assert_eq!(item_at(&r, 150, 151), u64::MAX);
        assert_eq!(item_at(&r, 150, 20), u64::MAX);
    }

    #[test]
    fn bar_hit_testing_follows_the_spans_and_stops_at_the_band() {
        let band = Rect::new(68, 91, 476, 110);
        let r = bar_rects(&[(0, 33), (33, 65), (65, 420), (420, 450)], band);
        assert_eq!(r[1], Rect::new(101, 91, 133, 110));
        assert_eq!(item_at(&r, 68, 91), 0);
        assert_eq!(item_at(&r, 101, 100), 1);
        assert_eq!(item_at(&r, 475, 100), 2);
        // Past the band's right (the last item is cut away), above or below.
        assert_eq!(item_at(&r, 476, 100), u64::MAX);
        assert_eq!(item_at(&r, 80, 90), u64::MAX);
        assert_eq!(item_at(&r, 80, 110), u64::MAX);
    }
}
