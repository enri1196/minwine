//! Key-state arrays (D406): 256 bytes, 0x80 down and 0x01 toggled, the
//! left and right Shift, Ctrl and Alt kept with their combined keys.

pub const VK_SHIFT: u8 = 0x10;
pub const VK_CONTROL: u8 = 0x11;
pub const VK_MENU: u8 = 0x12;
pub const VK_LSHIFT: u8 = 0xA0;
pub const VK_RSHIFT: u8 = 0xA1;
pub const VK_LCONTROL: u8 = 0xA2;
pub const VK_RCONTROL: u8 = 0xA3;
pub const VK_LMENU: u8 = 0xA4;
pub const VK_RMENU: u8 = 0xA5;

/// The left or right key a key message for a combined key means: right
/// Shift by its scan code (0x36), right Ctrl and Alt by the extended bit.
pub fn side(vk: u8, lparam: u32) -> Option<u8> {
    let sc = (lparam >> 16) as u8;
    let ext = lparam & crate::lparam::EXTENDED != 0;
    match vk {
        VK_SHIFT => Some(if sc == 0x36 { VK_RSHIFT } else { VK_LSHIFT }),
        VK_CONTROL => Some(if ext { VK_RCONTROL } else { VK_LCONTROL }),
        VK_MENU => Some(if ext { VK_RMENU } else { VK_LMENU }),
        _ => None,
    }
}

/// One key's byte goes down or up; a down that finds it up flips its
/// toggle (run r2 `ks-q -127`).
fn set(keys: &mut [u8; 256], vk: u8, down: bool) {
    let k = &mut keys[usize::from(vk)];
    if down {
        if *k & 0x80 == 0 {
            *k ^= 1;
        }
        *k |= 0x80;
    } else {
        *k &= !0x80;
    }
}

/// Key `vk` (as a key message carries it, with its lParam) went down or up:
/// its byte, and for Shift, Ctrl and Alt the side's byte and the combined
/// key's, down while either side is.
pub fn apply(keys: &mut [u8; 256], vk: u8, lparam: u32, down: bool) {
    apply_side(keys, side(vk, lparam).unwrap_or(vk), down);
}

/// Key `vk`, a left or right Shift, Ctrl or Alt named as such, went down or
/// up: [`apply`] for a key whose lParam does not tell its side (an injected
/// key with no scan code, D1208).
pub fn apply_side(keys: &mut [u8; 256], vk: u8, down: bool) {
    set(keys, vk, down);
    let (vk, l, r) = match vk {
        VK_LSHIFT | VK_RSHIFT => (VK_SHIFT, VK_LSHIFT, VK_RSHIFT),
        VK_LCONTROL | VK_RCONTROL => (VK_CONTROL, VK_LCONTROL, VK_RCONTROL),
        VK_LMENU | VK_RMENU => (VK_MENU, VK_LMENU, VK_RMENU),
        _ => return,
    };
    let either = (keys[usize::from(l)] | keys[usize::from(r)]) & 0x80 != 0;
    set(keys, vk, either);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lparam::make;

    #[test]
    fn toggles_and_sides() {
        let mut k = [0u8; 256];
        apply(&mut k, b'Q', make(1, 0x10, false, false, false, false), true);
        assert_eq!(k[usize::from(b'Q')] as i8, -127);
        // A repeat keeps the toggle.
        apply(&mut k, b'Q', make(1, 0x10, false, false, true, false), true);
        assert_eq!(k[usize::from(b'Q')], 0x81);
        apply(&mut k, b'Q', make(1, 0x10, false, false, true, true), false);
        assert_eq!(k[usize::from(b'Q')], 0x01);
        // Both Shifts: the combined key stays down until both are up.
        apply(&mut k, VK_SHIFT, make(1, 0x2A, false, false, false, false), true);
        apply(&mut k, VK_SHIFT, make(1, 0x36, false, false, false, false), true);
        assert_eq!(k[usize::from(VK_SHIFT)] & 0x80, 0x80);
        assert_eq!(k[usize::from(VK_LSHIFT)] & 0x80, 0x80);
        assert_eq!(k[usize::from(VK_RSHIFT)] & 0x80, 0x80);
        apply(&mut k, VK_SHIFT, make(1, 0x2A, false, false, true, true), false);
        assert_eq!(k[usize::from(VK_SHIFT)] & 0x80, 0x80);
        apply(&mut k, VK_SHIFT, make(1, 0x36, false, false, true, true), false);
        assert_eq!(k[usize::from(VK_SHIFT)] & 0x80, 0);
        // Right Ctrl and Alt by the extended bit.
        apply(&mut k, VK_CONTROL, make(1, 0x1D, true, false, false, false), true);
        assert_eq!(k[usize::from(VK_RCONTROL)] & 0x80, 0x80);
        assert_eq!(k[usize::from(VK_LCONTROL)], 0);
        apply(&mut k, VK_MENU, make(1, 0x38, false, true, false, false), true);
        assert_eq!(k[usize::from(VK_LMENU)] & 0x80, 0x80);
        // A side named as such.
        let mut k = [0u8; 256];
        apply_side(&mut k, VK_RSHIFT, true);
        assert_eq!((k[usize::from(VK_SHIFT)], k[usize::from(VK_RSHIFT)], k[usize::from(VK_LSHIFT)]), (0x81, 0x81, 0));
        apply_side(&mut k, VK_RSHIFT, false);
        assert_eq!((k[usize::from(VK_SHIFT)], k[usize::from(VK_RSHIFT)]), (1, 1));
    }
}
