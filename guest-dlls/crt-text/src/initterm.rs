//! The initializers of an image, which its startup code has the runtime call:
//! `_initterm` and `_initterm_e`.

use guest_common::ptr::{FnPtr, GuestPtr};

/// `_PVFV`: an initializer, or a function to run at exit.
pub type Initializer = extern "C" fn();
/// `_PIFV`: an initializer that may fail.
pub type InitializerE = extern "C" fn() -> i32;

/// The functions of the table from `first` to `last`, without its NULLs.
fn functions<F>(first: GuestPtr<FnPtr<F>>, last: GuestPtr<FnPtr<F>>) -> impl Iterator<Item = FnPtr<F>> {
    let entries = (0..).map(move |i| first.add(i)).take_while(move |p| p.addr() < last.addr());
    entries.map(GuestPtr::read).filter(|f| !f.is_null())
}

/// Call each, in order.
pub fn run(first: GuestPtr<FnPtr<Initializer>>, last: GuestPtr<FnPtr<Initializer>>) {
    for f in functions(first, last).filter_map(FnPtr::get) {
        f.call(());
    }
}

/// Call each until one gives an error, and give that; 0 for none.
pub fn run_e(first: GuestPtr<FnPtr<InitializerE>>, last: GuestPtr<FnPtr<InitializerE>>) -> i32 {
    functions(first, last).filter_map(FnPtr::get).map(|f| f.call(())).find(|&error| error != 0).unwrap_or(0)
}
