//! Menus (M9 Task 26, D370) behind the private window bridge: the objects
//! are nt-layer's (`Desktop::menus`); user32 turns the A and W functions
//! and the MF_* forms into MENUITEMINFOW records with UTF-16 strings.

use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::rect::Rect;
use guest_mem::GuestMemoryExt;
use nt_layer::menus::{INVALID_MENU, Info, MenuInfo, mf, miim};
use nt_types::window::menu as sel;

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const INVALID_WINDOW: u32 = 1400;
const CHILD_WINDOW_MENU: u32 = 1436;
const NOT_SUPPORTED: u32 = 50;
const WS_CHILD: u32 = 0x4000_0000;
/// A menu bar item's padding on either side of its label (D384).
const ITEM_PAD: i32 = 6;
/// COLOR_MENUTEXT and COLOR_GRAYTEXT.
const MENUTEXT: usize = 7;
const GRAYTEXT: usize = 17;
/// COLOR_MENUBAR + 1 and COLOR_WINDOW + 1 as FillRect brushes.
const MENUBAR_BRUSH: u64 = 31;
const WINDOW_BRUSH: u64 = 6;
const OBJID_MENU: u32 = 0xFFFF_FFFD;
const OBJID_SYSMENU: u32 = 0xFFFF_FFFF;

impl<H: Host> Runtime<H> {
    /// A MENUITEMINFOW (cbSize 80, or 72 without hbmpItem; any other is
    /// ERROR_INVALID_PARAMETER, run r3 menu-iteminfo-bad-cbsize).
    fn read_item_info(&self, at: u64) -> std::result::Result<(Info, u32), u32> {
        let size = self.mem.read_u32(at).map_err(|_| BAD_POINTER)?;
        if size != 80 && size != 72 {
            return Err(INVALID_PARAMETER);
        }
        let b = self.mem.read_vec(at, size as usize).map_err(|_| BAD_POINTER)?;
        let d = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().expect("4"));
        let q = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().expect("8"));
        let mut info = Info {
            mask: d(4),
            kind: d(8),
            state: d(12),
            id: d(16),
            submenu: q(24),
            checked: q(32),
            unchecked: q(40),
            data: q(48),
            type_data: q(56),
            bitmap: if size == 80 { q(72) } else { 0 },
            text: None,
        };
        if size == 72 {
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
        let mut b = self.mem.read_vec(at, size as usize).map_err(|_| BAD_POINTER)?;
        let put4 = |b: &mut Vec<u8>, i: usize, v: u32| b[i..i + 4].copy_from_slice(&v.to_le_bytes());
        let put8 = |b: &mut Vec<u8>, i: usize, v: u64| b[i..i + 8].copy_from_slice(&v.to_le_bytes());
        if mask & (miim::FTYPE | miim::TYPE) != 0 {
            put4(&mut b, 8, it.kind);
        }
        if mask & miim::STATE != 0 {
            put4(&mut b, 12, it.state);
        }
        if mask & miim::ID != 0 {
            put4(&mut b, 16, it.id);
        }
        if mask & miim::SUBMENU != 0 {
            put8(&mut b, 24, it.submenu);
        }
        if mask & miim::CHECKMARKS != 0 {
            put8(&mut b, 32, it.checked);
            put8(&mut b, 40, it.unchecked);
        }
        if mask & miim::DATA != 0 {
            put8(&mut b, 48, it.data);
        }
        if mask & miim::BITMAP != 0 && size == 80 {
            put8(&mut b, 72, it.bitmap);
        }
        let mut text: Option<(u64, Vec<u16>)> = None;
        let string_item = it.kind & (mf::BITMAP | mf::SEPARATOR | mf::OWNERDRAW) == 0;
        if mask & miim::TYPE != 0 && it.kind & mf::BITMAP != 0 {
            put8(&mut b, 56, it.bitmap);
        } else if mask & miim::STRING != 0 || (mask & miim::TYPE != 0 && string_item) {
            let s = if string_item { it.text.clone().unwrap_or_default() } else { Vec::new() };
            let buffer = u64::from_le_bytes(b[56..64].try_into().expect("8"));
            let cch = u32::from_le_bytes(b[64..68].try_into().expect("4")) as usize;
            if buffer == 0 {
                put4(&mut b, 64, s.len() as u32);
            } else {
                let n = s.len().min(cch.saturating_sub(1));
                put4(&mut b, 64, n as u32);
                if cch > 0 {
                    text = Some((buffer, s[..n].iter().copied().chain([0]).collect()));
                }
            }
        }
        if let Some((p, t)) = text {
            let bytes: Vec<u8> = t.iter().flat_map(|c| c.to_le_bytes()).collect();
            self.mem.write(p, &bytes).map_err(|_| BAD_POINTER)?;
        }
        self.mem.write(at, &b).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }

    fn read_menu_info(&self, at: u64) -> std::result::Result<(u32, MenuInfo), u32> {
        let b = self.mem.read_vec(at, 40).map_err(|_| BAD_POINTER)?;
        let d = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().expect("4"));
        let q = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().expect("8"));
        if d(0) != 40 {
            return Err(INVALID_PARAMETER);
        }
        Ok((d(4), MenuInfo { style: d(8), max_height: d(12), background: q(16), help: d(24), data: q(32) }))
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
            Rect::new(c.left, c.top - w.geo.bar, c.right, c.top - 1),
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
        self.realize(&display::metrics::nonclient(dpi).font.logfont_w())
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
                    .map(|it| {
                        let (text, _) = nt_layer::menus::label(it.text.as_deref().unwrap_or(&[]));
                        (text, it.state & (mf::GRAYED | mf::DISABLED) != 0, it.is_separator())
                    })
                    .collect()
            })
        };
        use gdi::objects::text::state;
        let (old_mode, old_color, old_align) = {
            let mut g = lock(&self.gdi);
            (
                g.text_state(hdc, state::BK_MODE, Some(1))?,
                g.text_state(hdc, state::TEXT_COLOR, None)?,
                g.text_state(hdc, state::TEXT_ALIGN, Some(0))?,
            )
        };
        let y = band.top + (band.height() - font.metrics.height) / 2;
        for ((text, gray, separator), (left, _)) in items.iter().zip(spans) {
            if *separator || text.is_empty() {
                continue;
            }
            let rgb = gdi::objects::SYS_COLORS[if *gray { GRAYTEXT } else { MENUTEXT }];
            lock(&self.gdi).text_state(hdc, state::TEXT_COLOR, Some(gdi::objects::colorref_rgb(rgb)))?;
            let clip = Some(band);
            self.ext_text_out(hdc, band.left + left + ITEM_PAD, y, 4, clip, text, None)?;
        }
        let mut g = lock(&self.gdi);
        g.text_state(hdc, state::BK_MODE, Some(old_mode))?;
        g.text_state(hdc, state::TEXT_COLOR, Some(old_color))?;
        g.text_state(hdc, state::TEXT_ALIGN, Some(old_align))?;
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
                let size = self.mem.read_u32(a[4]).map_err(|_| BAD_POINTER)?;
                if size != 80 && size != 72 {
                    return Err(INVALID_PARAMETER);
                }
                let mask = self.mem.read_u32(a[4] + 4).map_err(|_| BAD_POINTER)?;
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
                let mut b = self.mem.read_vec(a[2], 40).map_err(|_| BAD_POINTER)?;
                use nt_layer::menus::mim;
                if mask & mim::STYLE != 0 {
                    b[8..12].copy_from_slice(&i.style.to_le_bytes());
                }
                if mask & mim::MAXHEIGHT != 0 {
                    b[12..16].copy_from_slice(&i.max_height.to_le_bytes());
                }
                if mask & mim::BACKGROUND != 0 {
                    b[16..24].copy_from_slice(&i.background.to_le_bytes());
                }
                if mask & mim::HELPID != 0 {
                    b[24..28].copy_from_slice(&i.help.to_le_bytes());
                }
                if mask & mim::MENUDATA != 0 {
                    b[32..40].copy_from_slice(&i.data.to_le_bytes());
                }
                self.mem.write(a[2], &b).map_err(|_| BAD_POINTER)?;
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
                // A child has none (run r3 menu-system-child zero).
                if w.style & WS_CHILD != 0 {
                    return Ok(0);
                }
                if revert {
                    ui.menus.revert_system(hwnd);
                    return Ok(0);
                }
                Ok(ui.menus.system(hwnd)?)
            }
            sel::BAR_INFO => self.bar_info(a[1], a[2] as u32, a[3] as u32, a[4]),
            sel::LOAD => {
                let size = (a[2] as usize).min(1 << 20);
                let b = self.mem.read_vec(a[1], size).map_err(|_| BAD_POINTER)?;
                Ok(lock(&self.windows).menus.load(&b)?)
            }
            sel::DRAW_BAR => self.draw_bar(a[1], a[2]),
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// GetMenuBarInfo: OBJID_MENU's bar (item 0) or one of its items (a
    /// missing item is FALSE with no error, run r3 menu-barinfo-item9); a
    /// window that is not a menu window answers OBJID_CLIENT with
    /// ERROR_INVALID_MENU_HANDLE (menu-barinfo-client).
    fn bar_info(&self, hwnd: u64, object: u32, item: u32, out: u64) -> R {
        let size = self.mem.read_u32(out).map_err(|_| BAD_POINTER)?;
        if size != 48 {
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
        let mut b = [0u8; 48];
        b[..4].copy_from_slice(&48u32.to_le_bytes());
        b[4..20].copy_from_slice(&r.to_bytes());
        b[24..32].copy_from_slice(&menu.to_le_bytes());
        self.mem.write(out, &b).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }
}
