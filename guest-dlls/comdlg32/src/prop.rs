//! Where the colour, font and folder dialogs keep their state: a window
//! property of comdlg32's own name, set at `WM_INITDIALOG` and removed at
//! `WM_NCDESTROY` ([`modal`](crate::modal)).
//!
//! Not `DWLP_USER`: those dialogs hand their own window to the program's
//! hook, and a hook that keeps its own value in `DWLP_USER` at
//! `WM_INITDIALOG` (a common pattern) would replace the state there. The
//! file dialog's window keeps `DWLP_USER`: its hook is a child dialog of
//! its own (D753 §3).

use crate::handle::{Handle, Hwnd};
use crate::imports as k;
use crate::ptr::{GuestPtr, start_of};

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

/// Keep `state` with dialog `h`.
pub fn set<T>(h: Hwnd, state: GuestPtr<T>) {
    k::SetPropW(h, start_of(&NAME), Handle::from_wide(state.addr()));
}

/// The state kept with dialog `h`; NULL before `WM_INITDIALOG` and after
/// [`remove`]. It is a `T` as [`set`] was given: only `modal` calls either.
pub fn get<T>(h: Hwnd) -> GuestPtr<T> {
    GuestPtr::new(k::GetPropW(h, start_of(&NAME)).wide())
}

/// Forget the state of dialog `h` (it is ending).
pub fn remove(h: Hwnd) {
    k::RemovePropW(h, start_of(&NAME));
}
