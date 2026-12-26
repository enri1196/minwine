//! Running a dialog (D1344). A dialog's state is a type with [`Modal`], and
//! [`run`] is the one way to show it: the window's procedure is made for that
//! type, so the address that user32 keeps for the window is always a state of
//! the type its messages go to.

use alloc::boxed::Box;
use core::cell::RefCell;

use nt_types::Ptr;

use guest_common::message::{LParam, WParam};

use crate::handle::{HModule, Hwnd};
use crate::imports::{self as k, ProcessHeap};
use crate::prop;
use crate::ptr::{self, GuestFn, GuestPtr};
use crate::tpl::Tpl;
use crate::window::Dialog;

pub const WM_INITDIALOG: u32 = 0x110;
pub const WM_COMMAND: u32 = 0x111;
pub const WM_NOTIFY: u32 = 0x4E;
pub const WM_DRAWITEM: u32 = 0x2B;
const WM_NCDESTROY: u32 = 0x82;

/// The code of a [`DlgProc`]. Its result is an `INT_PTR`, or a hook's
/// `UINT_PTR`.
type DlgProcFn = extern "system" fn(Hwnd, u32, WParam, LParam) -> Ptr;

/// A `DLGPROC`'s address, or a hook's (`LPCCHOOKPROC`, `LPCFHOOKPROC`,
/// `LPOFNHOOKPROC`), which has the same parameters.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct DlgProc(Ptr);

impl DlgProc {
    /// The hook a program's structure names, if any.
    pub fn given(addr: Ptr) -> Option<DlgProc> {
        (addr != 0).then_some(DlgProc(addr))
    }

    fn ours(f: DlgProcFn) -> DlgProc {
        DlgProc(nt_types::narrow(f as usize as u64))
    }

    /// Give it `m`, sent to `h`.
    pub fn call(self, h: Dialog, m: Message) -> Ptr {
        GuestFn::<DlgProcFn>::new(nt_types::wide(self.0)).call((h.hwnd(), m.id, m.wp, m.lp))
    }
}

/// A message to a dialog.
#[derive(Clone, Copy)]
pub struct Message {
    pub id: u32,
    pub wp: WParam,
    pub lp: LParam,
}

/// A running dialog: its state and its window.
pub struct Running<'a, T> {
    /// Borrowed only for steps that call neither user32 (whose controls notify
    /// the dialog back) nor the program.
    pub state: &'a RefCell<T>,
    pub window: Dialog,
}

impl<T> Clone for Running<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Running<'_, T> {}

/// The message `m` to a dialog whose messages the program's `hook` gets too,
/// each one first: `WM_INITDIALOG` after the dialog's own work `init`, with
/// `param`, and any other one before `answer`, which gets it if the hook
/// answers 0. The dialog procedure's result.
pub fn hooked(
    window: Dialog,
    m: Message,
    hook: Option<DlgProc>,
    param: LParam,
    init: impl FnOnce(),
    answer: impl FnOnce() -> bool,
) -> Ptr {
    match m.id {
        WM_INITDIALOG => {
            init();
            hook.map_or(1, |f| f.call(window, Message { lp: param, ..m }))
        }
        WM_NCDESTROY => hook.map_or(0, |f| f.call(window, m)),
        _ => match hook.map_or(0, |f| f.call(window, m)) {
            0 => Ptr::from(answer()),
            r => r,
        },
    }
}

/// The state of a dialog.
pub trait Modal: Sized {
    /// Answer the message `m` to `dialog`: the dialog procedure's result. The
    /// first one is `WM_INITDIALOG` and the last `WM_NCDESTROY`.
    fn message(dialog: Running<Self>, m: Message) -> Ptr;

    /// Keep the state's address with its window.
    fn keep(h: Hwnd, state: GuestPtr<RefCell<Self>>) {
        prop::set(h, state);
    }

    /// The address kept, NULL for none.
    fn kept(h: Hwnd) -> GuestPtr<RefCell<Self>> {
        prop::get(h)
    }

    /// The window is ending: forget the address. The state itself is freed
    /// once [`run`] has the dialog's result.
    fn forget(h: Hwnd) {
        prop::remove(h);
    }
}

/// How a dialog ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// With [`Dialog::end`]`(true)`.
    Accepted,
    /// Any other way: cancelled, closed, or ended by the program's hook.
    Cancelled,
    /// It could not be made.
    Failed,
}

/// Show the dialog `tpl` over `owner` with `state` until it ends: how, and the
/// state then.
pub fn run<T: Modal>(tpl: &Tpl, owner: Hwnd, state: T) -> (End, T) {
    let b = Box::new_in(RefCell::new(state), ProcessHeap::new());
    let (raw, heap) = Box::into_raw_with_allocator(b);
    let state = LParam::at(GuestPtr::<RefCell<T>>::new(raw as u64));
    let proc = DlgProc::ours(dialog_proc::<T>);
    // The result has the program's width: a 32-bit -1 is -1 here (D1345).
    let end = match nt_types::wide_s(k::DialogBoxIndirectParamW(HModule::NULL, tpl.ptr(), owner, proc, state)) as i64 {
        -1 => End::Failed,
        1 => End::Accepted,
        _ => End::Cancelled,
    };
    // The dialog has ended, so nothing reaches the state any more.
    (end, ptr::unleak(raw, heap).into_inner())
}

extern "system" fn dialog_proc<T: Modal>(h: Hwnd, id: u32, wp: WParam, lp: LParam) -> Ptr {
    if id == WM_INITDIALOG {
        T::keep(h, lp.ptr());
    }
    let state = T::kept(h);
    if state.is_null() {
        return 0;
    }
    if id == WM_NCDESTROY {
        T::forget(h);
    }
    T::message(Running { state: ptr::leaked(state), window: Dialog::new(h) }, Message { id, wp, lp })
}
