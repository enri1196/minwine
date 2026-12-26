//! `msctls_hotkey32` (D1223): the key combination the user presses, its name
//! and HKM_*.
//!
//! The rules and the text are `controls::hotkey`'s.

use controls::hotkey::{self as hk, Press};
use controls::theme::Rect;
use guest_common::ptr::{GuestSlice, start_of, start_of_mut};

use crate::ctl::*;
use crate::imports as im;

/// "msctls_hotkey32".
const CLASS: &[u16] = &[109, 115, 99, 116, 108, 115, 95, 104, 111, 116, 107, 101, 121, 51, 50, 0];

const WM_ENABLE: u32 = 0x0A;
const WM_KEYUP: u32 = 0x101;
const WM_CHAR: u32 = 0x102;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_SYSKEYUP: u32 = 0x105;
const WM_SYSCHAR: u32 = 0x106;

const HKM_SETHOTKEY: u32 = 0x401;
const HKM_GETHOTKEY: u32 = 0x402;
const HKM_SETRULES: u32 = 0x403;

const EN_CHANGE: u16 = 0x300;
const WS_EX_CLIENTEDGE: u32 = 0x200;

/// Between the edge and the text.
const MARGIN: i32 = 2;

nt_types::abi_struct! {
    #[layout(size = 56, no_padding)]
    /// The control's block, reached as the trackbar's is.
    #[repr(C)]
    pub(crate) struct HotKey {
        common: ControlCommon = 0,
        /// HKM_GETHOTKEY's value.
        key: Slot<Key> = 32,
        /// HKM_SETRULES' `HKCOMB_*` and `HOTKEYF_*`.
        invalid: Slot<u32> = 40,
        default: Slot<u32> = 48,
    }
}

/// A hot key: the virtual key, and the `HOTKEYF_*` above it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key(u16);

impl Key {
    const NONE: Key = Key(0);

    fn new(vk: u8, flags: u8) -> Key {
        Key(u16::from(flags) << 8 | u16::from(vk))
    }

    fn vk(self) -> u8 {
        self.0 as u8
    }

    fn flags(self) -> u8 {
        (self.0 >> 8) as u8
    }
}

impl Word for Key {
    fn from_word(w: u64) -> Key {
        Key(w as u16)
    }
    fn word(self) -> u64 {
        self.0.into()
    }
}

/// The text of a hot key.
struct KeyText {
    units: [u16; hk::TEXT],
    len: usize,
}

impl KeyText {
    fn new(key: Key) -> KeyText {
        let mut name = [0u16; hk::NAME];
        let n = if key.vk() != 0 {
            // MAPVK_VK_TO_VSC; the scan code as WM_KEYDOWN's lParam has it.
            let extended = u32::from(key.flags() & hk::HOTKEYF_EXT != 0) << 24;
            let scan = im::MapVirtualKeyW(key.vk().into(), 0) & 0xFF;
            im::GetKeyNameTextW((scan << 16 | extended) as i32, start_of_mut(&mut name), name.len() as i32)
        } else {
            0
        };
        let mut units = [0u16; hk::TEXT];
        let len = hk::text(key.flags(), &name[..n.max(0) as usize], &mut units);
        KeyText { units, len }
    }

    fn chars(&self) -> GuestSlice<u16> {
        GuestSlice::new(start_of(&self.units), self.len)
    }
}

/// The modifiers held, from the thread's key state (inferred); not from their
/// messages, which leave no modifier in the hot key when the keys are up (run
/// 51756426351, `a modifier alone 0x0`, D1233).
fn modifiers() -> u8 {
    [(0x10, hk::HOTKEYF_SHIFT), (0x11, hk::HOTKEYF_CONTROL), (0x12, hk::HOTKEYF_ALT)]
        .into_iter()
        .filter(|&(vk, _)| held(vk))
        .fold(0, |a, (_, bit)| a | bit)
}

impl Ctl<HotKey> {
    /// The font: WM_SETFONT's, else the system font (Learn).
    fn key_font(self) -> HFont {
        self.own_font().unwrap_or_else(|| HFont::from_wide(im::GetStockObject(13).wide()))
    }

    /// The caret after the text.
    fn place_caret(self) {
        if self.has_focus() {
            let text = KeyText::new(get!(self, HotKey.key));
            let (width, height) = self.extent(self.key_font(), text.chars());
            im::SetCaretPos(MARGIN + width, (self.client().height() - height) / 2);
        }
    }

    fn make_caret(self) {
        im::CreateCaret(self.window, HBitmap::NULL, 0, self.font_height(self.key_font()));
        self.place_caret();
        im::ShowCaret(self.window);
    }

    /// Show the hot key `key`.
    fn show(self, key: Key) {
        set!(self, HotKey.key, key);
        self.redraw();
        self.place_caret();
    }

    /// The user's hot key: EN_CHANGE when it is another one (Learn).
    fn change(self, key: Key) -> Alive {
        if get!(self, HotKey.key) != key {
            self.show(key);
            self.command(EN_CHANGE)?;
        }
        self.alive()
    }

    /// The modifiers held, as HKM_SETRULES allows them.
    fn ruled(self) -> u8 {
        hk::ruled(modifiers(), get!(self, HotKey.invalid), get!(self, HotKey.default) as u8)
    }

    /// A key goes down; false when it is DefWindowProc's as well.
    fn key_down(self, wp: WParam, lp: LParam) -> Alive<bool> {
        let vk = wp.low() as u8;
        match hk::press(vk) {
            Press::Modifier(_) => {
                self.change(Key::new(0, self.ruled()))?;
                Ok(true)
            }
            Press::Passed => {
                // No hot key any more (inferred).
                self.change(Key::NONE)?;
                Ok(false)
            }
            Press::Key => {
                let extended = if lp.high() >> 8 & 1 != 0 { hk::HOTKEYF_EXT } else { 0 };
                self.change(Key::new(vk, self.ruled() | extended))?;
                Ok(true)
            }
        }
    }

    fn key_up(self, wp: WParam) -> Alive<bool> {
        match hk::press(wp.low() as u8) {
            Press::Modifier(_) => {
                let (invalid, default) = (get!(self, HotKey.invalid), get!(self, HotKey.default) as u8);
                self.change(Key(hk::released(get!(self, HotKey.key).0, modifiers(), invalid, default)))?;
                Ok(true)
            }
            Press::Passed => Ok(false),
            Press::Key => Ok(true),
        }
    }

    fn paint(self, dc: HDc) {
        let enabled = !self.has(WS_DISABLED);
        let c = self.client();
        dc.fill(c, if enabled { COLOR_WINDOW } else { COLOR_BTNFACE });
        let text = KeyText::new(get!(self, HotKey.key));
        let _font = dc.select(self.key_font());
        let color = sys_color(if enabled { COLOR_WINDOWTEXT } else { COLOR_GRAYTEXT });
        dc.text(Rect { l: c.l + MARGIN, ..c }, text.chars(), DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX, color);
    }
}

impl Control for HotKey {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0;

    fn prepare(window: Hwnd) {
        // A sunken edge (inferred).
        window.set_ex_style(window.ex_style() | WS_EX_CLIENTEDGE);
    }

    fn message(c: Ctl<HotKey>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        Ok(match m.id {
            WM_CREATE | WM_CHAR | WM_SYSCHAR => LResult::ZERO,
            WM_ERASEBKGND => LResult::TRUE,
            WM_PAINT | WM_PRINTCLIENT => {
                return c.painted(wp, |dc| {
                    c.paint(dc);
                    Ok(())
                });
            }
            // DLGC_WANTCHARS | DLGC_WANTARROWS.
            WM_GETDLGCODE => LResult::from(0x81),
            WM_LBUTTONDOWN => {
                c.focus();
                LResult::ZERO
            }
            WM_SETFOCUS => {
                c.make_caret();
                LResult::ZERO
            }
            WM_KILLFOCUS => {
                // The releases go to another window: a modifier alone goes now.
                im::DestroyCaret();
                if get!(c, HotKey.key).vk() == 0 {
                    c.change(Key::NONE)?;
                }
                LResult::ZERO
            }
            WM_ENABLE => {
                c.redraw();
                LResult::ZERO
            }
            WM_SETFONT => {
                let r = c.default(m);
                if c.has_focus() {
                    im::DestroyCaret();
                    c.make_caret();
                }
                r
            }
            WM_KEYDOWN | WM_SYSKEYDOWN if c.key_down(wp, lp)? => LResult::ZERO,
            WM_KEYUP | WM_SYSKEYUP if c.key_up(wp)? => LResult::ZERO,
            HKM_SETHOTKEY => {
                c.show(Key(wp.low()));
                LResult::ZERO
            }
            HKM_GETHOTKEY => LResult::from(u32::from(get!(c, HotKey.key).0)),
            HKM_SETRULES => {
                set!(c, HotKey.invalid, wp.low().into());
                set!(c, HotKey.default, u32::from(lp.low() as u8));
                LResult::ZERO
            }
            _ => c.default(m),
        })
    }
}
