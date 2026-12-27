//! Menus (M9 Task 26, D370): USER objects holding a list of items, each
//! with type and state bits, an id, a UTF-16 string, an optional submenu,
//! bitmaps and item data, plus the menu's MENUINFO. The rules are native
//! run r3's `menu-*` lines of `m9_focus_probe`.

use std::collections::HashMap;

use crate::marks::Mark;

pub type Result<T> = std::result::Result<T, u32>;

pub const INVALID_MENU: u32 = 1401;
pub const ITEM_NOT_FOUND: u32 = 1456;
pub const INVALID_PARAMETER: u32 = 87;
pub const RESOURCE_DATA_NOT_FOUND: u32 = 1812;

/// The handle mark ("MN"), as D369's cursors and icons.
const MARK: Mark = Mark { wide: 0x4D4E, narrow: 1 };

/// MF_*, MFT_* and MFS_* bits.
pub mod mf {
    pub const GRAYED: u32 = 0x1;
    pub const DISABLED: u32 = 0x2;
    pub const BITMAP: u32 = 0x4;
    pub const CHECKED: u32 = 0x8;
    pub const POPUP: u32 = 0x10;
    pub const MENUBARBREAK: u32 = 0x20;
    pub const MENUBREAK: u32 = 0x40;
    pub const HILITE: u32 = 0x80;
    pub const OWNERDRAW: u32 = 0x100;
    pub const RADIOCHECK: u32 = 0x200;
    pub const BYPOSITION: u32 = 0x400;
    pub const SEPARATOR: u32 = 0x800;
    pub const RIGHTORDER: u32 = 0x2000;
    pub const DEFAULT: u32 = 0x1000;
    pub const RIGHTJUSTIFY: u32 = 0x4000;
    /// The type bits an item keeps (fType).
    pub const TYPES: u32 =
        BITMAP | MENUBARBREAK | MENUBREAK | OWNERDRAW | RADIOCHECK | SEPARATOR | RIGHTORDER | RIGHTJUSTIFY;
    /// The state bits an item keeps (fState).
    pub const STATES: u32 = GRAYED | DISABLED | CHECKED | HILITE | DEFAULT;
    /// A bit GetMenuState shows on the system menu's items with a system
    /// bitmap (restore, minimize, maximize, close: run r3 menu-system-items).
    pub const SYSTEM_BITMAP: u32 = 0x2000_0000;
}

/// MIIM_* bits of MENUITEMINFO.fMask.
pub mod miim {
    pub const STATE: u32 = 0x1;
    pub const ID: u32 = 0x2;
    pub const SUBMENU: u32 = 0x4;
    pub const CHECKMARKS: u32 = 0x8;
    pub const TYPE: u32 = 0x10;
    pub const DATA: u32 = 0x20;
    pub const STRING: u32 = 0x40;
    pub const BITMAP: u32 = 0x80;
    pub const FTYPE: u32 = 0x100;
}

/// MIM_* bits of MENUINFO.fMask.
pub mod mim {
    pub const MAXHEIGHT: u32 = 0x1;
    pub const BACKGROUND: u32 = 0x2;
    pub const HELPID: u32 = 0x4;
    pub const MENUDATA: u32 = 0x8;
    pub const STYLE: u32 = 0x10;
    pub const APPLYTOSUBMENUS: u32 = 0x8000_0000;
}

/// One item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// fType (MFT_* bits; MFT_STRING is 0).
    pub kind: u32,
    /// fState (MFS_* bits).
    pub state: u32,
    pub id: u32,
    pub text: Option<Vec<u16>>,
    pub submenu: u64,
    pub checked: u64,
    pub unchecked: u64,
    pub data: u64,
    /// hbmpItem.
    pub bitmap: u64,
    /// A system-menu item with a system bitmap ([`mf::SYSTEM_BITMAP`]).
    pub system_bitmap: bool,
}

impl Item {
    pub fn is_separator(&self) -> bool {
        self.kind & mf::SEPARATOR != 0
    }

    /// What the menu bar shows for the item: its [`label`], or a character for
    /// one of the system's bitmaps (HBMMENU_SYSTEM and the HBMMENU_MBAR ones,
    /// Learn's MENUITEMINFO), which a maximized MDI child puts there (D1314).
    /// Another bitmap is not drawn in the bar.
    pub fn bar_label(&self) -> Vec<u16> {
        // The caller's bitmap handles are never this small.
        match self.bitmap {
            1 => vec![0x2261],
            2 => vec![0x25A1],
            3 | 6 => vec![0x2013],
            5 | 7 => vec![0x00D7],
            _ => label(self.text.as_deref().unwrap_or(&[])).0,
        }
    }
}

/// A MENUITEMINFOW's fields, read by the runtime ([`miim`] says which).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub mask: u32,
    pub kind: u32,
    pub state: u32,
    pub id: u32,
    pub submenu: u64,
    pub checked: u64,
    pub unchecked: u64,
    pub data: u64,
    /// dwTypeData as a string (MIIM_STRING, or MIIM_TYPE of a string item).
    pub text: Option<Vec<u16>>,
    /// dwTypeData as a value (MIIM_TYPE of a bitmap item).
    pub type_data: u64,
    pub bitmap: u64,
}

/// MENUINFO's fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuInfo {
    pub style: u32,
    pub max_height: u32,
    pub background: u64,
    pub help: u32,
    pub data: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Menu {
    pub items: Vec<Item>,
    /// CreatePopupMenu's, not CreateMenu's.
    pub popup: bool,
    pub info: MenuInfo,
}

#[derive(Debug)]
struct Slot {
    generation: u32,
    value: Option<Menu>,
}

/// A menu a thread is tracking (TrackPopupMenu, D370, D386).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Track {
    pub owner: u64,
    pub menu: u64,
    /// EndMenu, or the owner's toplevel lost the native focus: the loop
    /// ends at its next look.
    pub ended: bool,
}

/// A popup menu's layout in its client: each item's top and bottom, the
/// label column's left, the accelerator column's left, and the size.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PopupLayout {
    pub rows: Vec<(i32, i32)>,
    pub label_left: i32,
    pub accel_left: i32,
    pub width: i32,
    pub height: i32,
}

/// The process's menus.
#[derive(Debug, Default)]
pub struct Menus {
    slots: Vec<Slot>,
    /// A WoW64 process's handles ([`Mark`]).
    wow64: bool,
    /// A window's system menu copy (GetSystemMenu(FALSE)).
    system: HashMap<u64, u64>,
    /// The menu each thread tracks.
    tracking: HashMap<u32, Track>,
}

/// The standard system menu (run r3 menu-system-items; en-US strings as an
/// en-US Windows shows them, D371): id, string, system bitmap.
const SYSTEM_ITEMS: [(u32, &str, bool); 7] = [
    (0xF120, "&Restore", true),
    (0xF010, "&Move", false),
    (0xF000, "&Size", false),
    (0xF020, "Mi&nimize", true),
    (0xF030, "Ma&ximize", true),
    (0, "", false),
    (0xF060, "&Close\tAlt+F4", true),
];

impl Menus {
    /// The process runs 32-bit code: its handles fit 32 bits ([`Mark`]).
    pub fn set_wow64(&mut self) {
        self.wow64 = true;
    }

    /// The menus there are, and were at most: a slot is used again before a
    /// new one is added (D1314).
    pub fn tally(&self) -> (usize, usize) {
        (self.slots.iter().filter(|s| s.value.is_some()).count(), self.slots.len())
    }

    /// CreateMenu (`popup` false) and CreatePopupMenu.
    pub fn create(&mut self, popup: bool) -> Result<u64> {
        let i = self.slots.iter().position(|s| s.value.is_none()).unwrap_or(self.slots.len());
        if i == self.slots.len() {
            if i >= 65535 {
                return Err(8);
            }
            self.slots.push(Slot { generation: 1, value: None });
        }
        let s = &mut self.slots[i];
        s.value = Some(Menu { popup, ..Menu::default() });
        Ok(MARK.handle(self.wow64, i, s.generation))
    }

    fn index(&self, h: u64) -> Option<usize> {
        let i = MARK.slot(self.wow64, h)?;
        let s = self.slots.get(i)?;
        (s.value.is_some() && MARK.handle(self.wow64, i, s.generation) == h).then_some(i)
    }

    pub fn is_menu(&self, h: u64) -> bool {
        self.index(h).is_some()
    }

    pub fn get(&self, h: u64) -> Result<&Menu> {
        let i = self.index(h).ok_or(INVALID_MENU)?;
        Ok(self.slots[i].value.as_ref().expect("live"))
    }

    fn get_mut(&mut self, h: u64) -> Result<&mut Menu> {
        let i = self.index(h).ok_or(INVALID_MENU)?;
        Ok(self.slots[i].value.as_mut().expect("live"))
    }

    /// DestroyMenu: the menu and its submenus (run r3
    /// menu-ismenu-p2-after-bar2 0).
    pub fn destroy(&mut self, h: u64) -> Result<()> {
        let mut stack = vec![h];
        self.get(h)?;
        let mut depth = 0;
        while let Some(m) = stack.pop() {
            depth += 1;
            let Some(i) = self.index(m) else { continue };
            let menu = self.slots[i].value.take().expect("live");
            let s = &mut self.slots[i];
            s.generation = s.generation.checked_add(1).unwrap_or(1);
            if depth < 4096 {
                stack.extend(menu.items.iter().filter(|it| it.submenu != 0).map(|it| it.submenu));
            }
        }
        self.system.retain(|_, v| *v != h);
        Ok(())
    }

    /// The menu and index of an item: by position in `h`, or by command
    /// in `h` and its submenus (depth first).
    pub fn find(&self, h: u64, item: u32, by_position: bool) -> Result<Option<(u64, usize)>> {
        let m = self.get(h)?;
        if by_position {
            return Ok(((item as usize) < m.items.len()).then_some((h, item as usize)));
        }
        Ok(self.find_command(h, item, 0))
    }

    fn find_command(&self, h: u64, id: u32, depth: u32) -> Option<(u64, usize)> {
        let m = self.get(h).ok()?;
        for (i, it) in m.items.iter().enumerate() {
            if it.submenu != 0 {
                if depth < 64
                    && let Some(f) = self.find_command(it.submenu, id, depth + 1)
                {
                    return Some(f);
                }
            } else if it.id == id {
                return Some((h, i));
            }
        }
        None
    }

    fn item(&self, at: (u64, usize)) -> &Item {
        &self.get(at.0).expect("found").items[at.1]
    }

    fn item_mut(&mut self, at: (u64, usize)) -> &mut Item {
        &mut self.get_mut(at.0).expect("found").items[at.1]
    }

    /// GetMenuItemCount.
    pub fn count(&self, h: u64) -> Result<usize> {
        Ok(self.get(h)?.items.len())
    }

    /// GetMenuItemID: -1 for a submenu; ERROR_INVALID_PARAMETER past the
    /// end (run r3 menu-id-out-of-range -1 87).
    pub fn item_id(&self, h: u64, pos: u32) -> Result<u32> {
        let m = self.get(h)?;
        let it = m.items.get(pos as usize).ok_or(INVALID_PARAMETER)?;
        Ok(if it.submenu != 0 { u32::MAX } else { it.id })
    }

    /// GetMenuState: a submenu's item count in the high byte with MF_POPUP;
    /// a separator shows MF_GRAYED | MF_DISABLED (run r3 menu-items-*);
    /// `None` for a missing item (-1, no error).
    pub fn state(&self, h: u64, item: u32, by_position: bool) -> Result<Option<u32>> {
        let Some(at) = self.find(h, item, by_position)? else { return Ok(None) };
        let it = self.item(at);
        if it.submenu != 0 {
            let n = self.get(it.submenu).map_or(0, |m| m.items.len() as u32);
            return Ok(Some((n << 8) | ((it.kind | it.state | mf::POPUP) & 0xFF)));
        }
        let mut s = it.kind | it.state;
        if it.is_separator() {
            s |= mf::GRAYED | mf::DISABLED;
        }
        if it.system_bitmap {
            s |= mf::SYSTEM_BITMAP;
        }
        Ok(Some(s))
    }

    /// An item's string (GetMenuStringW): `None` for a missing item
    /// (ERROR_MENU_ITEM_NOT_FOUND); empty for an item without one.
    pub fn string(&self, h: u64, item: u32, by_position: bool) -> Result<Vec<u16>> {
        let at = self.find(h, item, by_position)?.ok_or(ITEM_NOT_FOUND)?;
        let it = self.item(at);
        Ok(if it.kind & (mf::SEPARATOR | mf::BITMAP | mf::OWNERDRAW) != 0 {
            Vec::new()
        } else {
            it.text.clone().unwrap_or_default()
        })
    }

    /// GetSubMenu: 0 when the item is missing or opens no submenu.
    pub fn submenu(&self, h: u64, pos: u32) -> Result<u64> {
        Ok(self.get(h)?.items.get(pos as usize).map_or(0, |it| it.submenu))
    }

    /// Apply the fields of `info` its mask names to `it` (InsertMenuItemW,
    /// SetMenuItemInfoW).
    fn apply(it: &mut Item, info: &Info) {
        let m = info.mask;
        if m & miim::TYPE != 0 {
            it.kind = info.kind & mf::TYPES;
            it.text = None;
            if info.kind & mf::BITMAP != 0 {
                it.bitmap = info.type_data;
            } else if info.kind & (mf::SEPARATOR | mf::OWNERDRAW) == 0 {
                it.text = info.text.clone();
            }
        }
        if m & miim::FTYPE != 0 {
            it.kind = info.kind & mf::TYPES;
        }
        if m & miim::STRING != 0 {
            it.text = info.text.clone();
        }
        if m & miim::STATE != 0 {
            it.state = info.state & mf::STATES;
        }
        if m & miim::ID != 0 {
            it.id = info.id;
        }
        if m & miim::SUBMENU != 0 {
            it.submenu = info.submenu;
        }
        if m & miim::CHECKMARKS != 0 {
            it.checked = info.checked;
            it.unchecked = info.unchecked;
        }
        if m & miim::DATA != 0 {
            it.data = info.data;
        }
        if m & miim::BITMAP != 0 {
            it.bitmap = info.bitmap;
        }
    }

    fn check_submenu(&self, info: &Info) -> Result<()> {
        if info.mask & miim::SUBMENU != 0 && info.submenu != 0 {
            self.get(info.submenu)?;
        }
        Ok(())
    }

    /// One default item per menu (D370): `keep` keeps MFS_DEFAULT.
    fn single_default(&mut self, h: u64, keep: usize) {
        if let Ok(m) = self.get_mut(h) {
            for (i, it) in m.items.iter_mut().enumerate() {
                if i != keep {
                    it.state &= !mf::DEFAULT;
                }
            }
        }
    }

    /// InsertMenuItemW (and AppendMenu, InsertMenu): before `item`, or at
    /// the end when the position is past it; a missing command is
    /// ERROR_MENU_ITEM_NOT_FOUND.
    pub fn insert(&mut self, h: u64, item: u32, by_position: bool, info: &Info) -> Result<()> {
        self.get(h)?;
        self.check_submenu(info)?;
        let (menu, at) = if by_position {
            let n = self.get(h)?.items.len();
            (h, (item as usize).min(n))
        } else {
            self.find(h, item, false)?.ok_or(ITEM_NOT_FOUND)?
        };
        let mut it = Item::default();
        Self::apply(&mut it, info);
        let default = it.state & mf::DEFAULT != 0;
        self.get_mut(menu)?.items.insert(at, it);
        if default {
            self.single_default(menu, at);
        }
        Ok(())
    }

    /// SetMenuItemInfoW; `replace` is ModifyMenu's: the whole item is
    /// replaced and a submenu it opened is destroyed (Windows
    /// documentation of ModifyMenu).
    pub fn set_item(&mut self, h: u64, item: u32, by_position: bool, info: &Info, replace: bool) -> Result<()> {
        self.check_submenu(info)?;
        let at = self.find(h, item, by_position)?.ok_or(ITEM_NOT_FOUND)?;
        if replace {
            let old = std::mem::take(self.item_mut(at));
            if old.submenu != 0 && old.submenu != info.submenu {
                let _ = self.destroy(old.submenu);
            }
        }
        let it = self.item_mut(at);
        Self::apply(it, info);
        if it.state & mf::DEFAULT != 0 {
            self.single_default(at.0, at.1);
        }
        Ok(())
    }

    /// GetMenuItemInfoW's item.
    pub fn item_info(&self, h: u64, item: u32, by_position: bool) -> Result<Item> {
        let at = self.find(h, item, by_position)?.ok_or(ITEM_NOT_FOUND)?;
        Ok(self.item(at).clone())
    }

    /// DeleteMenu (`destroy`: its submenu goes too) and RemoveMenu (the
    /// submenu stays, run r3 menu-ismenu-removed-popup 1); false for a
    /// missing item, with no error (run r3 menu-delete-missing 0 12345).
    pub fn delete(&mut self, h: u64, item: u32, by_position: bool, destroy: bool) -> Result<bool> {
        let Some(at) = self.find(h, item, by_position)? else { return Ok(false) };
        let it = self.get_mut(at.0)?.items.remove(at.1);
        if destroy && it.submenu != 0 {
            let _ = self.destroy(it.submenu);
        }
        Ok(true)
    }

    /// CheckMenuItem: the previous MF_CHECKED, `None` for a missing item.
    pub fn check(&mut self, h: u64, item: u32, by_position: bool, check: bool) -> Result<Option<u32>> {
        let Some(at) = self.find(h, item, by_position)? else { return Ok(None) };
        let it = self.item_mut(at);
        let old = it.state & mf::CHECKED;
        if check {
            it.state |= mf::CHECKED;
        } else {
            it.state &= !mf::CHECKED;
        }
        Ok(Some(old))
    }

    /// CheckMenuRadioItem: `check` checked with MFT_RADIOCHECK, the rest of
    /// `first..=last` (in the menu holding `first`) unchecked; a range not
    /// in one menu is ERROR_MENU_ITEM_NOT_FOUND (run r3 menu-radio-*).
    pub fn radio(&mut self, h: u64, first: u32, last: u32, check: u32, by_position: bool) -> Result<()> {
        let f = self.find(h, first, by_position)?.ok_or(ITEM_NOT_FOUND)?;
        let l = self.find(h, last, by_position)?.ok_or(ITEM_NOT_FOUND)?;
        let c = self.find(h, check, by_position)?.ok_or(ITEM_NOT_FOUND)?;
        if f.0 != l.0 || c.0 != f.0 || f.1 > l.1 || !(f.1..=l.1).contains(&c.1) {
            return Err(ITEM_NOT_FOUND);
        }
        let m = self.get_mut(f.0)?;
        for (i, it) in m.items.iter_mut().enumerate().take(l.1 + 1).skip(f.1) {
            if it.is_separator() {
                continue;
            }
            if i == c.1 {
                it.state |= mf::CHECKED;
                it.kind |= mf::RADIOCHECK;
            } else {
                it.state &= !mf::CHECKED;
            }
        }
        Ok(())
    }

    /// EnableMenuItem: the previous MF_GRAYED | MF_DISABLED, `None` for a
    /// missing item.
    pub fn enable(&mut self, h: u64, item: u32, by_position: bool, flags: u32) -> Result<Option<u32>> {
        let Some(at) = self.find(h, item, by_position)? else { return Ok(None) };
        let it = self.item_mut(at);
        let old = it.state & (mf::GRAYED | mf::DISABLED);
        it.state = (it.state & !(mf::GRAYED | mf::DISABLED)) | (flags & (mf::GRAYED | mf::DISABLED));
        Ok(Some(old))
    }

    /// GetMenuDefaultItem: the default item's id (or position), -1 for
    /// none; GMDI_USEDISABLED (1) allows a disabled one, GMDI_GOINTOPOPUPS
    /// (2) follows a default submenu.
    pub fn default_item(&self, h: u64, by_position: bool, flags: u32) -> Result<u32> {
        let mut menu = h;
        for _ in 0..64 {
            let m = self.get(menu)?;
            let Some((i, it)) = m.items.iter().enumerate().find(|(_, it)| it.state & mf::DEFAULT != 0) else {
                return Ok(u32::MAX);
            };
            if flags & 1 == 0 && it.state & (mf::GRAYED | mf::DISABLED) != 0 {
                return Ok(u32::MAX);
            }
            if it.submenu != 0 && flags & 2 != 0 && self.is_menu(it.submenu) {
                menu = it.submenu;
                continue;
            }
            return Ok(if by_position { i as u32 } else { it.id });
        }
        Ok(u32::MAX)
    }

    /// SetMenuDefaultItem: `item` -1 clears it; a missing item is false
    /// with no error (run r3 menu-default-set-missing 0 12345). Only `h`'s
    /// own items count.
    pub fn set_default(&mut self, h: u64, item: u32, by_position: bool) -> Result<bool> {
        let m = self.get_mut(h)?;
        if item == u32::MAX {
            for it in &mut m.items {
                it.state &= !mf::DEFAULT;
            }
            return Ok(true);
        }
        let at = if by_position {
            ((item as usize) < m.items.len()).then_some(item as usize)
        } else {
            m.items.iter().position(|it| it.submenu == 0 && it.id == item)
        };
        let Some(at) = at else { return Ok(false) };
        for (i, it) in m.items.iter_mut().enumerate() {
            if i == at {
                it.state |= mf::DEFAULT;
            } else {
                it.state &= !mf::DEFAULT;
            }
        }
        Ok(true)
    }

    /// SetMenuItemBitmaps.
    pub fn set_bitmaps(&mut self, h: u64, item: u32, by_position: bool, checked: u64, unchecked: u64) -> Result<()> {
        let at = self.find(h, item, by_position)?.ok_or(ITEM_NOT_FOUND)?;
        let it = self.item_mut(at);
        it.checked = checked;
        it.unchecked = unchecked;
        Ok(())
    }

    pub fn info(&self, h: u64) -> Result<MenuInfo> {
        Ok(self.get(h)?.info)
    }

    /// SetMenuInfo: the fields `mask` names, to the submenus too under
    /// MIM_APPLYTOSUBMENUS.
    pub fn set_info(&mut self, h: u64, mask: u32, info: MenuInfo) -> Result<()> {
        self.get(h)?;
        let mut stack = vec![h];
        let mut seen = 0;
        while let Some(m) = stack.pop() {
            seen += 1;
            let Ok(menu) = self.get_mut(m) else { continue };
            let i = &mut menu.info;
            if mask & mim::MAXHEIGHT != 0 {
                i.max_height = info.max_height;
            }
            if mask & mim::BACKGROUND != 0 {
                i.background = info.background;
            }
            if mask & mim::HELPID != 0 {
                i.help = info.help;
            }
            if mask & mim::MENUDATA != 0 {
                i.data = info.data;
            }
            if mask & mim::STYLE != 0 {
                i.style = info.style;
            }
            if mask & mim::APPLYTOSUBMENUS != 0 && seen < 4096 {
                stack.extend(menu.items.iter().filter(|it| it.submenu != 0).map(|it| it.submenu));
            }
        }
        Ok(())
    }

    /// GetSystemMenu(FALSE): window `hwnd`'s copy of the standard system
    /// menu, made at its first need (run r3 menu-system-again same).
    pub fn system(&mut self, hwnd: u64) -> Result<u64> {
        if let Some(&h) = self.system.get(&hwnd)
            && self.is_menu(h)
        {
            return Ok(h);
        }
        let h = self.create(true)?;
        let m = self.get_mut(h)?;
        for (id, s, bmp) in SYSTEM_ITEMS {
            m.items.push(if id == 0 {
                Item { kind: mf::SEPARATOR, ..Item::default() }
            } else {
                Item { id, text: Some(s.encode_utf16().collect()), system_bitmap: bmp, ..Item::default() }
            });
        }
        self.system.insert(hwnd, h);
        Ok(h)
    }

    /// GetSystemMenu(TRUE): the copy goes (the standard menu is back).
    pub fn revert_system(&mut self, hwnd: u64) {
        if let Some(h) = self.system.remove(&hwnd) {
            let _ = self.destroy(h);
        }
    }

    /// Window `hwnd` went: its menu bar `bar` (when still a menu) and its
    /// system menu go with it (run r3 menu-ismenu-*-after-window).
    pub fn window_gone(&mut self, hwnd: u64, bar: u64) {
        if bar != 0 && self.is_menu(bar) {
            let _ = self.destroy(bar);
        }
        self.revert_system(hwnd);
    }

    /// The menu bar's items as spans (left, right) from the bar's left, in
    /// one row (D384): an item is its label's width (`measure` of
    /// [`label`]'s text) plus `pad` on either side.
    pub fn bar_spans(&self, h: u64, measure: &mut dyn FnMut(&[u16]) -> i32, pad: i32) -> Vec<(i32, i32)> {
        let Ok(m) = self.get(h) else { return Vec::new() };
        let mut x = 0;
        m.items
            .iter()
            .map(|it| {
                let w = if it.is_separator() { 0 } else { measure(&it.bar_label()) } + 2 * pad;
                let span = (x, x + w);
                x += w;
                span
            })
            .collect()
    }

    /// A popup menu's layout at a scale of `dpi` (D386): rows of `item`
    /// pixels (a separator `separator`), the labels after a 32-pixel
    /// check-mark column, accelerators (the text after a tab) after a gap,
    /// and room on the right for a submenu arrow; `measure` gives a text's
    /// width in the menu font.
    pub fn popup_layout(
        &self,
        h: u64,
        measure: &mut dyn FnMut(&[u16]) -> i32,
        item: i32,
        separator: i32,
        dpi: u32,
    ) -> PopupLayout {
        let s = |v: i32| v * dpi.max(1) as i32 / 96;
        let Ok(m) = self.get(h) else { return PopupLayout::default() };
        let (mut labels, mut accels) = (0, 0);
        let mut rows = Vec::new();
        let mut y = 0;
        for it in &m.items {
            let hgt = if it.is_separator() { separator } else { item };
            rows.push((y, y + hgt));
            y += hgt;
            if !it.is_separator() {
                let t = it.text.as_deref().unwrap_or(&[]);
                labels = labels.max(measure(&label(t).0));
                if let Some(tab) = t.iter().position(|&c| c == u16::from(b'\t')) {
                    accels = accels.max(measure(&t[tab + 1..]));
                }
            }
        }
        let label_left = s(32);
        let accel_left = label_left + labels + if accels > 0 { s(24) } else { 0 };
        let width = accel_left + accels + s(61);
        PopupLayout { rows, label_left, accel_left, width, height: y }
    }

    /// The items a key chooses (D370): those whose mnemonic is `c`, or
    /// when none has, those whose label starts with it (run r3
    /// menu-track-returncmd-letter: 'G' chooses "Gamma"); case is ignored.
    pub fn mnemonic(&self, h: u64, c: u16) -> Vec<usize> {
        let Ok(m) = self.get(h) else { return Vec::new() };
        let up = |c: u16| char::from_u32(u32::from(c)).map_or(c, |ch| ch.to_uppercase().next().map_or(c, |u| u as u16));
        let c = up(c);
        let labels: Vec<(Vec<u16>, Option<usize>)> = m
            .items
            .iter()
            .map(|it| if it.is_separator() { (Vec::new(), None) } else { label(it.text.as_deref().unwrap_or(&[])) })
            .collect();
        let by_mnemonic: Vec<usize> = labels
            .iter()
            .enumerate()
            .filter(|(_, (t, k))| k.is_some_and(|k| t.get(k).is_some_and(|&x| up(x) == c)))
            .map(|(i, _)| i)
            .collect();
        if !by_mnemonic.is_empty() {
            return by_mnemonic;
        }
        labels.iter().enumerate().filter(|(_, (t, _))| t.first().is_some_and(|&x| up(x) == c)).map(|(i, _)| i).collect()
    }

    /// TrackPopupMenu starts on thread `tid`: false when it already tracks
    /// one.
    pub fn track_begin(&mut self, tid: u32, owner: u64, menu: u64) -> bool {
        if self.tracking.contains_key(&tid) {
            return false;
        }
        self.tracking.insert(tid, Track { owner, menu, ended: false });
        true
    }

    pub fn track_end(&mut self, tid: u32) {
        self.tracking.remove(&tid);
    }

    /// Every thread's tracked menu.
    pub fn tracks(&self) -> Vec<(u32, Track)> {
        self.tracking.iter().map(|(k, v)| (*k, *v)).collect()
    }

    pub fn tracking(&self, tid: u32) -> Option<Track> {
        self.tracking.get(&tid).copied()
    }

    /// EndMenu on thread `tid`.
    pub fn end_menu(&mut self, tid: u32) {
        if let Some(t) = self.tracking.get_mut(&tid) {
            t.ended = true;
        }
    }

    /// The process lost the native keyboard focus: every menu ends (D370).
    pub fn end_all(&mut self) {
        for t in self.tracking.values_mut() {
            t.ended = true;
        }
    }

    /// LoadMenuIndirectW: a menu from an RT_MENU template, either format.
    pub fn load(&mut self, template: &[u8]) -> Result<u64> {
        let tree = parse_template(template).ok_or(RESOURCE_DATA_NOT_FOUND)?;
        let h = self.create(false)?;
        if let Err(e) = self.build(h, &tree, 0) {
            let _ = self.destroy(h);
            return Err(e);
        }
        Ok(h)
    }

    fn build(&mut self, h: u64, items: &[TemplateItem], depth: u32) -> Result<()> {
        for t in items {
            let submenu = match &t.children {
                Some(c) => {
                    let sub = self.create(true)?;
                    if depth >= 64 || self.build(sub, c, depth + 1).is_err() {
                        let _ = self.destroy(sub);
                        return Err(RESOURCE_DATA_NOT_FOUND);
                    }
                    sub
                }
                None => 0,
            };
            let separator = t.kind & mf::SEPARATOR != 0 || (t.children.is_none() && t.id == 0 && t.text.is_empty());
            let it = Item {
                kind: (t.kind & mf::TYPES) | if separator { mf::SEPARATOR } else { 0 },
                state: t.state & mf::STATES,
                id: if submenu != 0 { submenu as u32 } else { t.id },
                text: (!separator).then(|| t.text.clone()),
                submenu,
                ..Item::default()
            };
            self.get_mut(h)?.items.push(it);
        }
        Ok(())
    }
}

/// What a menu string shows: the text up to its tab with the `&` prefixes
/// dropped (`&&` shows one `&`), and the index there of the character a
/// single `&` marks (its mnemonic, drawn underlined).
pub fn label(text: &[u16]) -> (Vec<u16>, Option<usize>) {
    let mut out = Vec::new();
    let mut mnemonic = None;
    let mut amp = false;
    for &c in text {
        if c == u16::from(b'\t') {
            break;
        }
        if c == u16::from(b'&') && !amp {
            amp = true;
            continue;
        }
        if amp && c != u16::from(b'&') && mnemonic.is_none() {
            mnemonic = Some(out.len());
        }
        amp = false;
        out.push(c);
    }
    (out, mnemonic)
}

/// One item of an RT_MENU template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateItem {
    pub kind: u32,
    pub state: u32,
    pub id: u32,
    pub text: Vec<u16>,
    pub children: Option<Vec<TemplateItem>>,
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn u16(&mut self) -> Option<u16> {
        let v = u16::from_le_bytes(self.b.get(self.at..self.at + 2)?.try_into().ok()?);
        self.at += 2;
        Some(v)
    }
    fn u32(&mut self) -> Option<u32> {
        let v = u32::from_le_bytes(self.b.get(self.at..self.at + 4)?.try_into().ok()?);
        self.at += 4;
        Some(v)
    }
    fn string(&mut self) -> Option<Vec<u16>> {
        let mut s = Vec::new();
        loop {
            match self.u16()? {
                0 => return Some(s),
                c => s.push(c),
            }
        }
    }
    fn align4(&mut self) {
        self.at = (self.at + 3) & !3;
    }
}

/// Parse an RT_MENU template: the standard format (MENUITEMTEMPLATEHEADER
/// version 0; items with MF_POPUP, MF_END and, for others, an id) or the
/// extended one (version 1: MENUEX_TEMPLATE_ITEM with dwType, dwState,
/// uId, wResInfo 0x80 last and 0x01 popup, a DWORD-aligned string and a
/// popup's help id). `None` for a malformed one.
pub fn parse_template(b: &[u8]) -> Option<Vec<TemplateItem>> {
    let mut r = Reader { b, at: 0 };
    let version = r.u16()?;
    let offset = r.u16()?;
    match version {
        0 => {
            r.at += offset as usize;
            standard(&mut r, 0)
        }
        1 => {
            r.at = 4 + offset as usize;
            extended(&mut r, 0)
        }
        _ => None,
    }
}

fn standard(r: &mut Reader<'_>, depth: u32) -> Option<Vec<TemplateItem>> {
    if depth > 64 {
        return None;
    }
    let mut items = Vec::new();
    loop {
        let option = u32::from(r.u16()?);
        let popup = option & mf::POPUP != 0;
        let id = if popup { 0 } else { u32::from(r.u16()?) };
        let text = r.string()?;
        let children = if popup { Some(standard(r, depth + 1)?) } else { None };
        let kind = option & (mf::TYPES & !(mf::BITMAP | mf::OWNERDRAW));
        // 0x80 is MF_END here, not MF_HILITE.
        let state = option & (mf::GRAYED | mf::DISABLED | mf::CHECKED);
        items.push(TemplateItem { kind, state, id, text, children });
        if option & 0x80 != 0 {
            return Some(items);
        }
    }
}

fn extended(r: &mut Reader<'_>, depth: u32) -> Option<Vec<TemplateItem>> {
    if depth > 64 {
        return None;
    }
    let mut items = Vec::new();
    loop {
        r.align4();
        let kind = r.u32()?;
        let state = r.u32()?;
        let id = r.u32()?;
        let flags = r.u16()?;
        let text = r.string()?;
        let children = if flags & 1 != 0 {
            r.align4();
            r.u32()?;
            Some(extended(r, depth + 1)?)
        } else {
            None
        };
        items.push(TemplateItem { kind, state, id, text, children });
        if flags & 0x80 != 0 {
            return Some(items);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: &str) -> Option<Vec<u16>> {
        Some(t.encode_utf16().collect())
    }

    fn string_item(id: u32, t: Option<&str>, state: u32) -> Info {
        match t {
            Some(t) => Info { mask: miim::TYPE | miim::STATE | miim::ID, id, state, text: s(t), ..Info::default() },
            None => {
                Info { mask: miim::TYPE | miim::STATE | miim::ID, kind: mf::SEPARATOR, id, state, ..Info::default() }
            }
        }
    }

    fn items(m: &Menus, h: u64) -> Vec<(u32, u32)> {
        (0..m.count(h).unwrap() as u32)
            .map(|i| (m.item_id(h, i).unwrap(), m.state(h, i, true).unwrap().unwrap()))
            .collect()
    }

    const END: u32 = u32::MAX;

    /// Run r3's `menu-*` item lines, in the probe's order.
    #[test]
    fn items_follow_r3() {
        let mut m = Menus::default();
        let bar = m.create(false).unwrap();
        let p = m.create(true).unwrap();
        assert!(m.is_menu(bar) && !m.is_menu(0x1234_5678));
        assert_eq!(m.count(p), Ok(0));
        m.insert(p, END, true, &string_item(101, Some("&One"), 0)).unwrap();
        m.insert(p, END, true, &string_item(0, None, 0)).unwrap();
        m.insert(p, END, true, &string_item(102, Some("Two"), mf::GRAYED)).unwrap();
        m.insert(p, END, true, &string_item(103, Some("Three\tCtrl+T"), mf::CHECKED)).unwrap();
        m.insert(p, END, true, &string_item(104, Some("Four"), 0)).unwrap();
        let popup = Info {
            mask: miim::TYPE | miim::ID | miim::SUBMENU,
            submenu: p,
            id: p as u32,
            text: s("&File"),
            ..Info::default()
        };
        m.insert(bar, END, true, &popup).unwrap();
        // MF_STRING with a NULL string is a separator.
        m.insert(p, END, true, &string_item(105, None, 0)).unwrap();
        assert_eq!(
            items(&m, p),
            [(101, 0), (0, 0x803), (102, 1), (103, 8), (104, 0), (105, 0x803)],
            "menu-items-popup"
        );
        assert_eq!(items(&m, bar), [(u32::MAX, 0x610)], "menu-items-bar");
        assert_eq!(m.count(0x1234_5678), Err(INVALID_MENU));
        assert_eq!(m.item_id(p, 50), Err(INVALID_PARAMETER));
        assert_eq!(m.state(p, 999, false), Ok(None));
        assert_eq!(m.state(p, 103, false), Ok(Some(8)));
        assert_eq!(m.string(p, 103, false).unwrap(), s("Three\tCtrl+T").unwrap());
        assert_eq!(m.string(p, 1, true).unwrap(), Vec::<u16>::new());
        assert_eq!(m.string(p, 999, false), Err(ITEM_NOT_FOUND));
        assert_eq!(m.submenu(bar, 0), Ok(p));
        assert_eq!(m.submenu(p, 0), Ok(0));
        // InsertMenuItemW at 0, then MFS_DEFAULT on it.
        let ins = Info { mask: miim::STRING | miim::ID, id: 106, text: s("Inserted"), ..Info::default() };
        m.insert(p, 0, true, &ins).unwrap();
        m.set_item(p, 106, false, &Info { mask: miim::STATE, state: mf::DEFAULT, ..Info::default() }, false).unwrap();
        m.insert(p, 2, true, &string_item(107, Some("Ins"), 0)).unwrap();
        m.insert(p, 101, false, &string_item(108, Some("Before101"), 0)).unwrap();
        m.insert(p, END, true, &string_item(109, Some("End"), 0)).unwrap();
        assert_eq!(
            items(&m, p),
            [
                (106, 0x1000),
                (108, 0),
                (101, 0),
                (107, 0),
                (0, 0x803),
                (102, 1),
                (103, 8),
                (104, 0),
                (105, 0x803),
                (109, 0)
            ],
            "menu-items-after-insert"
        );
        m.set_item(p, 107, false, &string_item(110, Some("Mod"), 0), true).unwrap();
        assert_eq!(m.set_item(p, 999, false, &string_item(111, Some("x"), 0), true), Err(ITEM_NOT_FOUND));
        assert_eq!(m.check(p, 101, false, true), Ok(Some(0)));
        assert_eq!(m.check(p, 101, false, false), Ok(Some(8)));
        assert_eq!(m.check(p, 999, false, true), Ok(None));
        m.radio(p, 101, 104, 103, false).unwrap();
        assert_eq!(
            items(&m, p),
            [
                (106, 0x1000),
                (108, 0),
                (101, 0),
                (110, 0),
                (0, 0x803),
                (102, 1),
                (103, 0x208),
                (104, 0),
                (105, 0x803),
                (109, 0)
            ],
            "menu-items-after-radio"
        );
        assert_eq!(m.radio(p, 900, 901, 900, false), Err(ITEM_NOT_FOUND));
        assert_eq!(m.enable(p, 102, false, 0), Ok(Some(1)));
        assert_eq!(m.enable(p, 102, false, mf::GRAYED), Ok(Some(0)));
        assert_eq!(m.enable(p, 999, false, mf::GRAYED), Ok(None));
        assert_eq!(m.default_item(p, false, 0), Ok(106));
        assert_eq!(m.set_default(p, 101, false), Ok(true));
        assert_eq!(m.default_item(p, false, 0), Ok(101));
        assert_eq!(m.set_default(p, 999, false), Ok(false));
        assert_eq!(m.delete(p, 110, false, true), Ok(true));
        assert_eq!(m.delete(p, 999, false, true), Ok(false));
        assert_eq!(m.delete(p, 109, false, false), Ok(true));
        assert_eq!(
            items(&m, p),
            [(106, 0), (108, 0), (101, 0x1000), (0, 0x803), (102, 1), (103, 0x208), (104, 0), (105, 0x803)],
            "menu-items-after-delete"
        );
        // RemoveMenu keeps the submenu; DeleteMenu destroys it.
        let sub = m.create(true).unwrap();
        let pop = Info { mask: miim::SUBMENU | miim::STRING, submenu: sub, text: s("Sub"), ..Info::default() };
        m.insert(p, END, true, &pop).unwrap();
        let last = m.count(p).unwrap() as u32 - 1;
        assert_eq!(m.delete(p, last, true, false), Ok(true));
        assert!(m.is_menu(sub));
        m.insert(p, END, true, &pop).unwrap();
        assert_eq!(m.delete(p, last, true, true), Ok(true));
        assert!(!m.is_menu(sub));
        // DestroyMenu takes the submenus.
        m.destroy(bar).unwrap();
        assert!(!m.is_menu(p) && !m.is_menu(bar));
        assert_eq!(m.destroy(bar), Err(INVALID_MENU));
    }

    #[test]
    fn menu_info_and_strings() {
        let mut m = Menus::default();
        let p = m.create(true).unwrap();
        assert_eq!(m.info(p), Ok(MenuInfo::default()));
        m.set_info(p, mim::MENUDATA | mim::STYLE, MenuInfo { data: 0x55, style: 0x0800_0000, ..MenuInfo::default() })
            .unwrap();
        assert_eq!(m.info(p).unwrap().data, 0x55);
        assert_eq!(m.info(p).unwrap().style, 0x0800_0000);
        assert_eq!(m.info(p).unwrap().max_height, 0);
        // A handle reused after DestroyMenu is a new one.
        m.destroy(p).unwrap();
        let q = m.create(true).unwrap();
        assert_ne!(p, q);
        assert!(!m.is_menu(p));
    }

    #[test]
    fn system_menu_is_r3s() {
        let mut m = Menus::default();
        let s = m.system(0x10).unwrap();
        assert_eq!(m.system(0x10), Ok(s), "the same copy");
        assert_eq!(
            items(&m, s),
            [
                (61728, 0x2000_0000),
                (61456, 0),
                (61440, 0),
                (61472, 0x2000_0000),
                (61488, 0x2000_0000),
                (0, 0x803),
                (61536, 0x2000_0000)
            ]
        );
        m.revert_system(0x10);
        assert!(!m.is_menu(s));
        let bar = m.create(false).unwrap();
        let s2 = m.system(0x20).unwrap();
        m.window_gone(0x20, bar);
        assert!(!m.is_menu(bar) && !m.is_menu(s2));
    }

    #[test]
    fn bar_spans_and_labels() {
        let mut m = Menus::default();
        let bar = m.create(false).unwrap();
        m.insert(bar, END, true, &string_item(1, Some("&File"), 0)).unwrap();
        m.insert(bar, END, true, &string_item(2, Some("&&Me\tx"), 0)).unwrap();
        // Seven pixels a character.
        assert_eq!(m.bar_spans(bar, &mut |t| 7 * t.len() as i32, 6), [(0, 40), (40, 73)]);
        assert_eq!(label(&s("&File").unwrap()), (s("File").unwrap(), Some(0)));
        assert_eq!(label(&s("a&&b").unwrap()), (s("a&b").unwrap(), None));
        assert_eq!(label(&s("Sa&ve\tCtrl+S").unwrap()), (s("Save").unwrap(), Some(2)));
    }

    #[test]
    fn popups_tracking_and_mnemonics() {
        let mut m = Menus::default();
        let q = m.create(true).unwrap();
        m.insert(q, END, true, &string_item(201, Some("Alpha"), 0)).unwrap();
        m.insert(q, END, true, &string_item(202, Some("Beta"), mf::GRAYED)).unwrap();
        m.insert(q, END, true, &string_item(203, Some("Gamma"), 0)).unwrap();
        // No mnemonics: the first letter (r3 menu-track-returncmd-letter).
        assert_eq!(m.mnemonic(q, u16::from(b'g')), [2]);
        m.insert(q, END, true, &string_item(204, Some("&Go\tCtrl+G"), 0)).unwrap();
        assert_eq!(m.mnemonic(q, u16::from(b'G')), [3], "a mnemonic wins");
        m.insert(q, 1, true, &string_item(0, None, 0)).unwrap();
        let l = m.popup_layout(q, &mut |t| 7 * t.len() as i32, 22, 9, 96);
        assert_eq!(l.rows, [(0, 22), (22, 31), (31, 53), (53, 75), (75, 97)]);
        assert_eq!((l.label_left, l.accel_left), (32, 32 + 35 + 24));
        assert_eq!(l.width, 32 + 35 + 24 + 42 + 61);
        assert_eq!(l.height, 97);
        // Tracking: one menu per thread; EndMenu marks it.
        assert!(m.track_begin(7, 0x10, q));
        assert!(!m.track_begin(7, 0x10, q));
        m.end_menu(7);
        assert_eq!(m.tracking(7), Some(Track { owner: 0x10, menu: q, ended: true }));
        m.track_end(7);
        assert_eq!(m.tracking(7), None);
    }

    fn w(t: &str) -> Vec<u8> {
        t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn templates_both_formats() {
        // Standard: "&File" popup with "&Open" (1) and a separator, then
        // "&Help" (2) last.
        let mut b = vec![0, 0, 0, 0];
        b.extend(0x10u16.to_le_bytes());
        b.extend(w("&File"));
        b.extend(0u16.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(w("&Open"));
        b.extend(0x80u16.to_le_bytes());
        b.extend(0u16.to_le_bytes());
        b.extend(w(""));
        b.extend(0x80u16.to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(w("&Help"));
        let mut m = Menus::default();
        let h = m.load(&b).unwrap();
        assert_eq!(m.count(h), Ok(2));
        let file = m.submenu(h, 0).unwrap();
        assert_eq!(items(&m, file), [(1, 0), (0, 0x803)]);
        assert_eq!(m.string(h, 2, false).unwrap(), s("&Help").unwrap());
        // Extended: one popup with one grayed item.
        let mut e = vec![1, 0, 4, 0, 0, 0, 0, 0];
        let item = |b: &mut Vec<u8>, kind: u32, state: u32, id: u32, flags: u16, t: &str| {
            while !b.len().is_multiple_of(4) {
                b.push(0);
            }
            b.extend(kind.to_le_bytes());
            b.extend(state.to_le_bytes());
            b.extend(id.to_le_bytes());
            b.extend(flags.to_le_bytes());
            b.extend(w(t));
        };
        item(&mut e, 0, 0, 0, 0x81, "&Edit");
        while !e.len().is_multiple_of(4) {
            e.push(0);
        }
        e.extend(0u32.to_le_bytes());
        item(&mut e, 0, 3, 7, 0x80, "&Undo");
        let h = m.load(&e).unwrap();
        let edit = m.submenu(h, 0).unwrap();
        assert_eq!(items(&m, edit), [(7, 3)]);
        assert_eq!(m.load(&[2, 0]), Err(RESOURCE_DATA_NOT_FOUND));
        assert_eq!(m.load(&[0, 0, 0, 0, 0]), Err(RESOURCE_DATA_NOT_FOUND));
    }
}
