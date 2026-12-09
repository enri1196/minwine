//! Where the colour and font dialogs keep their state: a window property
//! of comdlg32's own name, set at `WM_INITDIALOG` and removed at
//! `WM_NCDESTROY`.
//!
//! Not `DWLP_USER`: those dialogs hand their own window to the program's
//! hook, and a hook that keeps its own value in `DWLP_USER` at
//! `WM_INITDIALOG` (a common pattern) would replace the state there. The
//! file dialog's window keeps `DWLP_USER`: its hook is a child dialog of
//! its own (D753 §3).

use crate::imports as k;

const NAME_A: &[u8] = b"minwine_comdlg32_dialog_state\0";

const fn wide<const N: usize>(s: &[u8]) -> [u16; N] {
    let mut w = [0u16; N];
    let mut i = 0;
    while i < N {
        w[i] = s[i] as u16;
        i += 1;
    }
    w
}

/// The property's name, NUL-terminated UTF-16 (minwine's own).
static NAME: [u16; NAME_A.len()] = wide(NAME_A);

fn name() -> u64 {
    NAME.as_ptr() as u64
}

/// Keep `state` (an address of comdlg32's own) with dialog `h`.
pub fn set(h: u64, state: u64) {
    k::SetPropW(h, name(), state);
}

/// The state kept with dialog `h`; 0 before `WM_INITDIALOG` and after
/// [`remove`].
pub fn get(h: u64) -> u64 {
    k::GetPropW(h, name())
}

/// Forget the state of dialog `h` (it is ending).
pub fn remove(h: u64) {
    k::RemovePropW(h, name());
}
