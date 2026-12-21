//! vkd3d-proton's shader cache, one folder per GPU (D948).
//!
//! vkd3d-proton 3.2 reads `VKD3D_SHADER_CACHE_PATH` as each device's cache
//! folder right after that device's `vkCreateDevice`, on the same thread
//! and under its lock over device creation, and keeps one file there for
//! every GPU: a device of another GPU deletes the file of the one before.
//! So when a device is created and the variable is set, it is pointed at
//! `<base>\<vendor>-<device>`, a folder of the device's GPU, created if
//! needed. `<base>` is the value minwine, Steam's launch or the user gave,
//! remembered while the value stays the one set here
//! (`nt_types::vulkan::shader_cache`). An unset variable stays unset.

use core::sync::atomic::{AtomicU16, AtomicU64, AtomicUsize, Ordering};

use nt_types::vulkan::shader_cache::{self as rules, MAX_UNITS, VARIABLE};

use crate::imports;
use crate::ptr::addr_of;

/// `ERROR_ALREADY_EXISTS`: the folder was there.
const ERROR_ALREADY_EXISTS: u32 = 183;

/// `VkPhysicalDeviceProperties`: 824 bytes; `vendorID` and `deviceID` are
/// the two `uint32_t` at bytes 8 and 12.
const PROPERTIES_WORDS: usize = 824 / 8;

/// The SRW lock over [`SET`] and [`BASE`]: two threads creating devices at
/// once (vkd3d-proton's own creations are already serialized).
static LOCK: AtomicU64 = AtomicU64::new(0);
/// The value set last, and the base it was made from.
static SET: Value = Value::new();
static BASE: Value = Value::new();

/// A value of at most [`MAX_UNITS`] units, read and written under [`LOCK`].
struct Value {
    len: AtomicUsize,
    units: [AtomicU16; MAX_UNITS],
}

impl Value {
    const fn new() -> Value {
        Value { len: AtomicUsize::new(0), units: [const { AtomicU16::new(0) }; MAX_UNITS] }
    }

    fn load(&self, out: &mut [u16; MAX_UNITS]) -> usize {
        let len = self.len.load(Ordering::Relaxed);
        for (o, u) in out.iter_mut().zip(&self.units[..len]) {
            *o = u.load(Ordering::Relaxed);
        }
        len
    }

    fn store(&self, v: &[u16]) {
        for (u, &c) in self.units.iter().zip(v) {
            u.store(c, Ordering::Relaxed);
        }
        self.len.store(v.len().min(MAX_UNITS), Ordering::Relaxed);
    }
}

/// A device of `physical` was just created.
pub(crate) fn device_created(physical: u64) {
    let lock = &LOCK as *const AtomicU64 as u64;
    imports::RtlAcquireSRWLockExclusive(lock);
    point_at_gpu(physical);
    imports::RtlReleaseSRWLockExclusive(lock);
}

fn point_at_gpu(physical: u64) {
    let mut name = [0u16; 32];
    for (n, c) in name.iter_mut().zip(VARIABLE.encode_utf16()) {
        *n = c;
    }
    let mut current = [0u16; MAX_UNITS + 1];
    let n = imports::GetEnvironmentVariableW(addr_of(&mut name), addr_of(&mut current), current.len() as u32) as usize;
    // Unset or empty: vkd3d-proton's own default. Longer than it reads:
    // left as it is.
    if n == 0 || n > MAX_UNITS {
        return;
    }
    let (mut set, mut base) = ([0u16; MAX_UNITS], [0u16; MAX_UNITS]);
    let set_len = SET.load(&mut set);
    let base_len = BASE.load(&mut base);
    let base = rules::base_of(&current[..n], &set[..set_len], &base[..base_len]);
    let (vendor, device) = ids(physical);
    let mut path = [0u16; MAX_UNITS];
    let value = match rules::join(base, vendor, device, &mut path) {
        Some(len) if create(&path[..len]) => &path[..len],
        // No folder of its own: the base, as vkd3d-proton reads it unchanged.
        _ => base,
    };
    let mut z = [0u16; MAX_UNITS + 1];
    z[..value.len()].copy_from_slice(value);
    if imports::SetEnvironmentVariableW(addr_of(&mut name), addr_of(&mut z)) != 0 {
        BASE.store(base);
        SET.store(value);
    }
}

/// The GPU's Vulkan vendor and device ids.
pub(crate) fn ids(physical: u64) -> (u32, u32) {
    let mut props = [0u64; PROPERTIES_WORDS];
    crate::thunks::vkGetPhysicalDeviceProperties(physical, addr_of(&mut props));
    (props[1] as u32, (props[1] >> 32) as u32)
}

/// Create the folder `path`; true when it exists now.
fn create(path: &[u16]) -> bool {
    let mut dos = [0u16; MAX_UNITS + 3];
    let Some(_) = rules::dos_path(path, &mut dos) else { return false };
    imports::CreateDirectoryW(addr_of(&mut dos), 0) != 0 || imports::GetLastError() == ERROR_ALREADY_EXISTS
}
