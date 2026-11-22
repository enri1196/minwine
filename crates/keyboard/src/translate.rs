//! TranslateMessage's character messages (D407; run r2 `tm-*`).

use crate::layout::{DeadState, Layout, VK_PACKET};

pub const WM_KEYDOWN: u32 = 0x100;
pub const WM_CHAR: u32 = 0x102;
pub const WM_DEADCHAR: u32 = 0x103;
pub const WM_SYSKEYDOWN: u32 = 0x104;
pub const WM_SYSCHAR: u32 = 0x106;
pub const WM_SYSDEADCHAR: u32 = 0x107;

/// The bit a dead key's spacing character carries when the next key does
/// not compose with it (`tm-usx-then-x`: 0x022D0001).
pub const SPACING: u32 = 1 << 25;

/// The messages TranslateMessage posts: (message, character, lParam).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Posts {
    pub n: usize,
    pub items: [(u32, u16, u32); 4],
}

impl Posts {
    fn push(&mut self, m: u32, c: u16, lp: u32) {
        if self.n < self.items.len() {
            self.items[self.n] = (m, c, lp);
            self.n += 1;
        }
    }
    pub fn as_slice(&self) -> &[(u32, u16, u32)] {
        &self.items[..self.n]
    }
}

/// The character messages for key message `message` (wParam, lParam) under
/// key state `keys`, with the thread's dead-key state. A key-down gives
/// WM_CHAR (WM_SYSCHAR for WM_SYSKEYDOWN) per unit, a dead key WM_DEADCHAR
/// (WM_SYSDEADCHAR); key-ups give nothing. The virtual key is wParam's low
/// byte and the lParam is cut to 32 bits (`tm-a-wparam-high`,
/// `tm-a-lparam-high`); the scan code does not matter (`tm-a-wrongscan`).
pub fn translate(l: &Layout, message: u32, wparam: u64, lparam: u64, keys: &[u8; 256], dead: &mut DeadState) -> Posts {
    let mut out = Posts::default();
    let sys = match message {
        WM_KEYDOWN => false,
        WM_SYSKEYDOWN => true,
        _ => return out,
    };
    let (chr, deadchr) = if sys { (WM_SYSCHAR, WM_SYSDEADCHAR) } else { (WM_CHAR, WM_DEADCHAR) };
    let vk = wparam as u8;
    let lp = lparam as u32;
    if vk == VK_PACKET {
        // A hand-built VK_PACKET: WM_CHAR 0 when its scan code byte is 0
        // (`tm-vkpacket-wphigh`, `-surrogate`), nothing otherwise
        // (`tm-vkpacket-lphigh`).
        if (lp >> 16) & 0xFF == 0 {
            out.push(chr, 0, lp);
        }
        return out;
    }
    let pending = dead.is_some();
    let c = l.to_unicode(vk, (lp >> 16) & 0xFF, keys, 4, 0, dead);
    match c.rc {
        -1 => out.push(deadchr, c.units[0], lp),
        n if n > 0 => {
            for (i, u) in c.as_slice().iter().enumerate() {
                let bit = if pending && n == 2 && i == 0 { SPACING } else { 0 };
                out.push(chr, *u, lp | bit);
            }
        }
        _ => {}
    }
    out
}
