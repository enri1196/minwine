//! The host's Vulkan loader for `vulkan-1.dll` (M10, D754).
//!
//! - [`loader`]: `libvulkan.so.1`, opened with `dlopen` at the first call
//!   and kept for the process's life. Nothing links it: without it there
//!   is no loader and `vkCreateInstance` answers
//!   `VK_ERROR_INCOMPATIBLE_DRIVER` (the safe side's rule).
//! - [`Loader::instance_proc`] and [`DeviceLookup::proc`]: the host's
//!   `vkGetInstanceProcAddr` and `vkGetDeviceProcAddr`, as [`VkFn`]s.
//! - [`call`]: one generic System V caller per shape, at most 15 integer
//!   and 3 `float` arguments (D754 "The host call"; the split is
//!   `vulkan::args`). There is no per-command code.
//!
//! The arguments are the guest's own values, pointers included: the guest
//! runs in the host's address space (D89) and Vulkan's layouts are the same
//! on Windows and Linux x86-64. A bad pointer that reaches the driver
//! faults in host code, which ends the process (D761, an exception to
//! invariant 2): the driver's frames cannot be abandoned with its locks
//! held and its objects half built. [`running`] records the guest's
//! command on the thread, so that the fault handler names it first.

use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use nt_types::abi::TebBlock;
use nt_types::layout::{GUEST_END, GUEST_START};
use nt_types::vulkan::{FAST_SLOTS, FastDevices};

pub(crate) mod x86;
pub use x86::{Resolve, direct_from_32};

thread_local! {
    /// The `vulkan-1.dll` command this thread's gate call runs, plus 1; 0
    /// outside one. Read by the fault handler (a const-initialized cell:
    /// no lazy initialization, no allocation).
    static RUNNING: Cell<u32> = const { Cell::new(0) };
}

/// Runs `f`, a `MinwineVulkan` gate call of command `command`, with the
/// command recorded on the thread for the fault handler (D761).
pub fn running<R>(command: u16, f: impl FnOnce() -> R) -> R {
    let outer = RUNNING.with(|r| r.replace(u32::from(command) + 1));
    let result = f();
    RUNNING.with(|r| r.set(outer));
    result
}

/// The name of the command [`running`] records on this thread, if any.
/// Async-signal-safe: a thread-local read and a lookup in a static table.
pub(crate) fn running_command() -> Option<&'static str> {
    let n = RUNNING.with(Cell::get);
    let index = u16::try_from(n.checked_sub(1)?).ok()?;
    nt_types::vulkan::command(index).map(|c| c.name)
}

/// The name of the command a direct call (D827) runs on this thread, from
/// its TEB block's `vulkan_call`. Async-signal-safe: `arch_prctl` and a
/// read of the guest's TEB.
pub(crate) fn direct_command() -> Option<&'static str> {
    let w = teb_word(offset_of!(TebBlock, vulkan_call))?.load(Ordering::Relaxed);
    let index = u16::try_from(w.checked_sub(1)?).ok()?;
    nt_types::vulkan::command(index).map(|c| c.name)
}

/// For the park handler (D72, D1106): if the thread is inside a direct
/// call, mark the stop as pending in its TEB block (`vulkan_park`), which
/// the guest's thunk acts on as the call returns by entering the gate
/// (which parks, stops or ends the thread), and answer true. The driver may
/// hold locks of its own, so the thread is not stopped inside it.
/// Async-signal-safe.
pub(crate) fn defer_park() -> bool {
    let (Some(call), Some(park)) =
        (teb_word(offset_of!(TebBlock, vulkan_call)), teb_word(offset_of!(TebBlock, vulkan_park)))
    else {
        return false;
    };
    // The handler interrupts this very thread, the only writer of
    // `vulkan_call`: the thunk clears it before it reads `vulkan_park`, so
    // either it sees this store or this handler sees 0 and parks at once.
    if call.load(Ordering::Relaxed) == 0 {
        return false;
    }
    park.store(1, Ordering::Relaxed);
    true
}

/// A word at `offset` in the current guest thread's TEB block, `None` on a
/// thread whose GS base is not a TEB in the guest range.
pub(crate) fn teb_word(offset: usize) -> Option<&'static AtomicU64> {
    let teb = crate::thread::gs_base().ok()?;
    let at = teb.checked_add(offset as u64)?;
    if teb == 0 || !(GUEST_START..GUEST_END).contains(&teb) || at.checked_add(8)? > GUEST_END {
        return None;
    }
    // SAFETY: a guest thread's GS base is its TEB, two committed pages the
    // runtime keeps for the thread's life (`Teb::ALLOC_SIZE`); the word is
    // 8-byte aligned in it and is only accessed atomically here.
    Some(unsafe { &*(at as *const AtomicU64) })
}

/// The directory of direct calls (D827) the guest's `vulkan-1.dll` reads.
static FAST: FastDevices = FastDevices::new();
/// Each slot's table, allocated at its first use and kept for the
/// process's life (a thread that read a key just before its device went
/// away still reads mapped memory).
static TABLES: [OnceLock<Box<[AtomicU64]>>; FAST_SLOTS] = [const { OnceLock::new() }; FAST_SLOTS];
/// Publications and withdrawals take turns.
static FAST_TURN: Mutex<()> = Mutex::new(());

/// The address of the directory, for `MinwineVulkan(FAST_DEVICES)`.
pub fn fast_devices() -> u64 {
    &raw const FAST as u64
}

/// The dispatch key of a device-level dispatchable handle the host's
/// loader returned: its first word, the loader's pointer to the device's
/// dispatch table (the loader-driver interface puts it there).
fn dispatch_key(handle: u64) -> u64 {
    if handle == 0 {
        return 0;
    }
    // SAFETY: `handle` is a live device the host's vkCreateDevice just
    // returned (or one about to be destroyed): a pointer to the driver's
    // object, whose first word the loader owns.
    unsafe { (handle as *const u64).read() }
}

/// `device` was created: its commands in `fns` may be called directly from
/// the guest. The table is written before the key is published. Without a
/// free slot the device keeps the gate for everything.
pub fn publish_device(device: u64, fns: &[(u16, VkFn)]) {
    let key = dispatch_key(device);
    if key == 0 {
        return;
    }
    let _turn = FAST_TURN.lock().unwrap_or_else(|p| p.into_inner());
    let Some(slot) = (0..FAST_SLOTS).find(|&i| FAST.keys[i].load(Ordering::Relaxed) == 0) else { return };
    let table = TABLES[slot].get_or_init(|| (0..nt_types::vulkan::COMMANDS.len()).map(|_| AtomicU64::new(0)).collect());
    for e in table.iter() {
        e.store(0, Ordering::Relaxed);
    }
    for (index, f) in fns {
        if let Some(e) = table.get(usize::from(*index)) {
            e.store(f.addr as u64, Ordering::Relaxed);
        }
    }
    FAST.tables[slot].store(table.as_ptr() as u64, Ordering::Relaxed);
    FAST.keys[slot].store(key, Ordering::Release);
}

/// `device` is about to be destroyed: its key leaves the directory.
pub fn withdraw_device(device: u64) {
    let key = dispatch_key(device);
    if key == 0 {
        return;
    }
    let _turn = FAST_TURN.lock().unwrap_or_else(|p| p.into_inner());
    for k in &FAST.keys {
        if k.load(Ordering::Relaxed) == key {
            k.store(0, Ordering::Release);
        }
    }
}

/// A Vulkan function the host loader returned, with the command of the
/// registry it was looked up as. Only this module makes one, from
/// `vkGetInstanceProcAddr` or `vkGetDeviceProcAddr`, and only for a name in
/// the generated command table, so [`call`] knows its C signature's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VkFn {
    addr: usize,
    command: u16,
}

impl VkFn {
    /// The address, for logs.
    pub fn addr(self) -> usize {
        self.addr
    }

    /// The command's index in `nt_types::vulkan::COMMANDS`.
    pub fn command(self) -> u16 {
        self.command
    }

    /// `f` returned for `name`, when `name` is a command of the table.
    fn looked_up(f: *const c_void, name: &CStr) -> Option<VkFn> {
        let command = nt_types::vulkan::command_index(name.to_str().ok()?)?;
        (!f.is_null()).then_some(VkFn { addr: f as usize, command })
    }
}

type GetInstanceProcAddr = unsafe extern "C" fn(u64, *const c_char) -> *const c_void;
type GetDeviceProcAddr = unsafe extern "C" fn(u64, *const c_char) -> *const c_void;

/// The host's Vulkan loader.
#[derive(Debug)]
pub struct Loader {
    get_instance_proc_addr: usize,
}

/// The host loader, opened at the first call; `None` when the host has no
/// `libvulkan.so.1` or it lacks `vkGetInstanceProcAddr`.
pub fn loader() -> Option<&'static Loader> {
    static LOADER: OnceLock<Option<Loader>> = OnceLock::new();
    LOADER.get_or_init(open).as_ref()
}

fn open() -> Option<Loader> {
    // SAFETY: a constant NUL-terminated SONAME. The handle is never closed:
    // the functions it gives are cached for the process's life.
    let handle = unsafe { libc::dlopen(c"libvulkan.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: handle is a live library handle and the name is terminated.
    let gipa = unsafe { libc::dlsym(handle, c"vkGetInstanceProcAddr".as_ptr()) };
    if gipa.is_null() {
        return None;
    }
    Some(Loader { get_instance_proc_addr: gipa as usize })
}

impl Loader {
    /// `vkGetInstanceProcAddr(instance, name)`; `instance` 0 for the global
    /// commands. `None` too for a name outside the command table.
    pub fn instance_proc(&self, instance: u64, name: &CStr) -> Option<VkFn> {
        // SAFETY: the address is the loader's exported
        // vkGetInstanceProcAddr, whose C signature this type is.
        let gipa = unsafe { core::mem::transmute::<usize, GetInstanceProcAddr>(self.get_instance_proc_addr) };
        // SAFETY: the loader accepts any instance it returned or NULL, and
        // name is NUL-terminated.
        let f = unsafe { gipa(instance, name.as_ptr()) };
        VkFn::looked_up(f, name)
    }

    /// The device-level lookup of `instance`'s devices: its
    /// `vkGetDeviceProcAddr`.
    pub fn device_lookup(&self, instance: u64) -> Option<DeviceLookup> {
        let f = self.instance_proc(instance, c"vkGetDeviceProcAddr")?;
        Some(DeviceLookup { get_device_proc_addr: f.addr })
    }
}

/// An instance's `vkGetDeviceProcAddr`.
#[derive(Clone, Copy, Debug)]
pub struct DeviceLookup {
    get_device_proc_addr: usize,
}

impl DeviceLookup {
    /// `vkGetDeviceProcAddr(device, name)`; `None` too for a name outside
    /// the command table.
    pub fn proc(&self, device: u64, name: &CStr) -> Option<VkFn> {
        // SAFETY: the address is the loader's vkGetDeviceProcAddr for this
        // instance, whose C signature this type is.
        let gdpa = unsafe { core::mem::transmute::<usize, GetDeviceProcAddr>(self.get_device_proc_addr) };
        // SAFETY: device is the caller's (the driver checks nothing; a
        // device of another instance is the guest's invalid use), name is
        // NUL-terminated.
        let f = unsafe { gdpa(device, name.as_ptr()) };
        VkFn::looked_up(f, name)
    }
}

/// `u64` for one integer argument of a shape.
macro_rules! int_arg {
    ($i:tt) => {
        u64
    };
}

/// `f32` for one float argument of a shape.
macro_rules! float_arg {
    ($i:tt) => {
        f32
    };
}

/// Calls `f` as `extern "C" fn(ints[0], .., floats[0], ..) -> u64`.
macro_rules! shape {
    ($f:ident, $ints:ident, $floats:ident; $($i:literal)*; $($x:literal)*) => {{
        type Shape = unsafe extern "C" fn($(int_arg!($i),)* $(float_arg!($x),)*) -> u64;
        // SAFETY: f is a Vulkan function the host loader returned for a
        // command of the generated table, and `call` checked that this
        // shape is that command's: this many integer and float arguments,
        // integers before floats, which on System V x86-64 is the same
        // assignment as the command's own order (integers and floats use
        // separate registers; no float reaches the stack).
        let g = unsafe { core::mem::transmute::<usize, Shape>($f.addr) };
        // SAFETY: as above. 32-bit parameters read the low half of their
        // register or stack slot; a void function's rax is ignored by the
        // caller.
        unsafe { g($($ints[$i],)* $($floats[$x],)*) }
    }};
}

/// Calls the host function `f` with `ints` then `floats`. `None` when they
/// are not as many as `f`'s command takes (`nt_types::vulkan::COMMANDS`),
/// so the call always matches the function's C signature.
pub fn call(f: VkFn, ints: &[u64], floats: &[f32]) -> Option<u64> {
    let command = nt_types::vulkan::command(f.command)?;
    if ints.len() != command.ints() as usize || floats.len() != command.float_count() as usize {
        return None;
    }
    Some(match (ints.len(), floats.len()) {
        (0, 0) => shape!(f, ints, floats; ; ),
        (1, 0) => shape!(f, ints, floats; 0; ),
        (2, 0) => shape!(f, ints, floats; 0 1; ),
        (3, 0) => shape!(f, ints, floats; 0 1 2; ),
        (4, 0) => shape!(f, ints, floats; 0 1 2 3; ),
        (5, 0) => shape!(f, ints, floats; 0 1 2 3 4; ),
        (6, 0) => shape!(f, ints, floats; 0 1 2 3 4 5; ),
        (7, 0) => shape!(f, ints, floats; 0 1 2 3 4 5 6; ),
        (8, 0) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7; ),
        (9, 0) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8; ),
        (10, 0) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9; ),
        (11, 0) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10; ),
        (12, 0) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11; ),
        (13, 0) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11 12; ),
        (14, 0) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11 12 13; ),
        (15, 0) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14; ),
        (0, 1) => shape!(f, ints, floats; ; 0),
        (1, 1) => shape!(f, ints, floats; 0; 0),
        (2, 1) => shape!(f, ints, floats; 0 1; 0),
        (3, 1) => shape!(f, ints, floats; 0 1 2; 0),
        (4, 1) => shape!(f, ints, floats; 0 1 2 3; 0),
        (5, 1) => shape!(f, ints, floats; 0 1 2 3 4; 0),
        (6, 1) => shape!(f, ints, floats; 0 1 2 3 4 5; 0),
        (7, 1) => shape!(f, ints, floats; 0 1 2 3 4 5 6; 0),
        (8, 1) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7; 0),
        (9, 1) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8; 0),
        (10, 1) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9; 0),
        (11, 1) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10; 0),
        (12, 1) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11; 0),
        (13, 1) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11 12; 0),
        (14, 1) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11 12 13; 0),
        (0, 2) => shape!(f, ints, floats; ; 0 1),
        (1, 2) => shape!(f, ints, floats; 0; 0 1),
        (2, 2) => shape!(f, ints, floats; 0 1; 0 1),
        (3, 2) => shape!(f, ints, floats; 0 1 2; 0 1),
        (4, 2) => shape!(f, ints, floats; 0 1 2 3; 0 1),
        (5, 2) => shape!(f, ints, floats; 0 1 2 3 4; 0 1),
        (6, 2) => shape!(f, ints, floats; 0 1 2 3 4 5; 0 1),
        (7, 2) => shape!(f, ints, floats; 0 1 2 3 4 5 6; 0 1),
        (8, 2) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7; 0 1),
        (9, 2) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8; 0 1),
        (10, 2) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9; 0 1),
        (11, 2) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10; 0 1),
        (12, 2) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11; 0 1),
        (13, 2) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11 12; 0 1),
        (0, 3) => shape!(f, ints, floats; ; 0 1 2),
        (1, 3) => shape!(f, ints, floats; 0; 0 1 2),
        (2, 3) => shape!(f, ints, floats; 0 1; 0 1 2),
        (3, 3) => shape!(f, ints, floats; 0 1 2; 0 1 2),
        (4, 3) => shape!(f, ints, floats; 0 1 2 3; 0 1 2),
        (5, 3) => shape!(f, ints, floats; 0 1 2 3 4; 0 1 2),
        (6, 3) => shape!(f, ints, floats; 0 1 2 3 4 5; 0 1 2),
        (7, 3) => shape!(f, ints, floats; 0 1 2 3 4 5 6; 0 1 2),
        (8, 3) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7; 0 1 2),
        (9, 3) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8; 0 1 2),
        (10, 3) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9; 0 1 2),
        (11, 3) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10; 0 1 2),
        (12, 3) => shape!(f, ints, floats; 0 1 2 3 4 5 6 7 8 9 10 11; 0 1 2),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nt_types::vulkan::command_index;

    extern "C" fn create(a: u64, b: u64, c: u64) -> u64 {
        a + 2 * b + 3 * c
    }

    extern "C" fn depth_bias(cb: u64, x: f32, y: f32, z: f32) -> u64 {
        cb + (x * 10.0) as u64 + (y * 100.0) as u64 + (z * 1000.0) as u64
    }

    fn vk_fn(f: usize, name: &str) -> VkFn {
        VkFn { addr: f, command: command_index(name).unwrap() }
    }

    #[test]
    fn shapes_reach_their_arguments() {
        let f = vk_fn(create as *const () as usize, "vkCreateInstance");
        assert_eq!(call(f, &[1, 2, 3], &[]), Some(1 + 4 + 9));
        let g = vk_fn(depth_bias as *const () as usize, "vkCmdSetDepthBias");
        assert_eq!(call(g, &[5], &[0.5, 0.25, 0.125]), Some(5 + 5 + 25 + 125));
    }

    #[test]
    fn a_shape_other_than_the_command_s_is_refused() {
        let f = vk_fn(create as *const () as usize, "vkCreateInstance");
        assert_eq!(call(f, &[1, 2], &[]), None);
        assert_eq!(call(f, &[1, 2, 3], &[1.0]), None);
        assert_eq!(call(f, &[0; 16], &[]), None);
        let bogus = VkFn { addr: create as *const () as usize, command: u16::MAX };
        assert_eq!(call(bogus, &[1, 2, 3], &[]), None);
    }

    #[test]
    fn the_running_command_is_recorded_per_call() {
        assert_eq!(running_command(), None);
        let draw = command_index("vkCmdDraw").unwrap();
        let submit = command_index("vkQueueSubmit").unwrap();
        running(draw, || {
            assert_eq!(running_command(), Some("vkCmdDraw"));
            running(submit, || assert_eq!(running_command(), Some("vkQueueSubmit")));
            assert_eq!(running_command(), Some("vkCmdDraw"));
            std::thread::spawn(|| assert_eq!(running_command(), None, "per thread")).join().unwrap();
        });
        assert_eq!(running_command(), None);
    }

    #[test]
    fn only_table_commands_are_looked_up() {
        let p = create as *const () as *const c_void;
        assert_eq!(VkFn::looked_up(p, c"vkCreateInstance").map(VkFn::command), command_index("vkCreateInstance"));
        assert_eq!(VkFn::looked_up(p, c"vkNotACommand"), None);
        assert_eq!(VkFn::looked_up(core::ptr::null(), c"vkCreateInstance"), None);
    }
}
