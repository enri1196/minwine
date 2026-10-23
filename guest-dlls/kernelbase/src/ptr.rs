//! Calls into guest code by address: FLS callbacks (the only `unsafe` in
//! kernelbase besides `imports.rs`).

/// Call `f` as `void (WINAPI *)(PVOID)`. The guest-pointer contract (D14):
/// a bad callback faults in the guest, as it would on Windows.
pub fn call_fls_callback(f: u64, arg: u64) {
    if f == 0 {
        return;
    }
    // SAFETY: `f` is a callback the program registered with `FlsAlloc`;
    // calling it is what Windows does, with the same contract.
    let cb = unsafe { core::mem::transmute::<u64, extern "system" fn(u64)>(f) };
    cb(arg)
}
