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
//! on Windows and Linux x86-64. A bad guest pointer faults in the driver,
//! as it would in a Windows driver.

use core::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

/// A Vulkan function the host loader returned. Only this module makes one,
/// from `vkGetInstanceProcAddr` or `vkGetDeviceProcAddr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VkFn(usize);

impl VkFn {
    /// The address, for logs.
    pub fn addr(self) -> usize {
        self.0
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
    /// commands.
    pub fn instance_proc(&self, instance: u64, name: &CStr) -> Option<VkFn> {
        // SAFETY: the address is the loader's exported
        // vkGetInstanceProcAddr, whose C signature this type is.
        let gipa = unsafe { core::mem::transmute::<usize, GetInstanceProcAddr>(self.get_instance_proc_addr) };
        // SAFETY: the loader accepts any instance it returned or NULL, and
        // name is NUL-terminated.
        let f = unsafe { gipa(instance, name.as_ptr()) };
        (!f.is_null()).then_some(VkFn(f as usize))
    }

    /// The device-level lookup of `instance`'s devices: its
    /// `vkGetDeviceProcAddr`.
    pub fn device_lookup(&self, instance: u64) -> Option<DeviceLookup> {
        let f = self.instance_proc(instance, c"vkGetDeviceProcAddr")?;
        Some(DeviceLookup { get_device_proc_addr: f.0 })
    }
}

/// An instance's `vkGetDeviceProcAddr`.
#[derive(Clone, Copy, Debug)]
pub struct DeviceLookup {
    get_device_proc_addr: usize,
}

impl DeviceLookup {
    /// `vkGetDeviceProcAddr(device, name)`.
    pub fn proc(&self, device: u64, name: &CStr) -> Option<VkFn> {
        // SAFETY: the address is the loader's vkGetDeviceProcAddr for this
        // instance, whose C signature this type is.
        let gdpa = unsafe { core::mem::transmute::<usize, GetDeviceProcAddr>(self.get_device_proc_addr) };
        // SAFETY: device is the caller's (the driver checks nothing; a
        // device of another instance is the guest's invalid use), name is
        // NUL-terminated.
        let f = unsafe { gdpa(device, name.as_ptr()) };
        (!f.is_null()).then_some(VkFn(f as usize))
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
        // SAFETY: f is a Vulkan function the host loader returned, and the
        // caller picked its shape from the registry: this many integer and
        // float arguments, integers before floats, which on System V x86-64
        // is the same assignment as the command's own order (integers and
        // floats use separate registers; no float reaches the stack).
        let g = unsafe { core::mem::transmute::<usize, Shape>($f.0) };
        // SAFETY: as above. 32-bit parameters read the low half of their
        // register or stack slot; a void function's rax is ignored by the
        // caller.
        unsafe { g($($ints[$i],)* $($floats[$x],)*) }
    }};
}

/// Calls the host function `f` with `ints` then `floats`. `None` when the
/// shape is beyond 15 integers or 3 floats, which the generator never lets
/// through.
pub fn call(f: VkFn, ints: &[u64], floats: &[f32]) -> Option<u64> {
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

    extern "C" fn sum(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64, h: u64, x: f32, y: f32) -> u64 {
        a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f + 7 * g + 8 * h + (x * 100.0) as u64 + (y * 1000.0) as u64
    }

    extern "C" fn none() -> u64 {
        42
    }

    #[test]
    fn shapes_reach_their_arguments() {
        let f = VkFn(sum as *const () as usize);
        let r = call(f, &[1, 2, 3, 4, 5, 6, 7, 8], &[0.5, 0.25]).unwrap();
        assert_eq!(r, 1 + 4 + 9 + 16 + 25 + 36 + 49 + 64 + 50 + 250);
        assert_eq!(call(VkFn(none as *const () as usize), &[], &[]), Some(42));
        assert_eq!(call(f, &[0; 16], &[]), None);
        assert_eq!(call(f, &[], &[0.0; 4]), None);
    }
}
