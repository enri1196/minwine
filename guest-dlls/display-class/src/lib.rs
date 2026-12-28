//! atiadlxx.dll's and gdi32's D3DKMT shared code (D845, D849): the display
//! adapters as their class keys describe them,
//! `HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\NNNN`,
//! which the NT layer serves from the host's cards. The keys are read in
//! order from `0000` to the first that is absent; `0000` is the display
//! adapter (minwine numbers them in adapter LUID order, D825).
//!
//! Each DLL links its own copy. Nothing here is `#[no_mangle]` (D11), and
//! nothing allocates.

#![no_std]
#![allow(non_snake_case)]

mod imports;

use gpu_driver::{HardwareId, Text, names};
use guest_common::handle::{HKey, Handle};
use guest_common::ptr::{GuestPtr, addr_of, start_of_mut};
use nt_types::abi::{BuffPtr, KeyValuePartialInformation, ObjectAttributes, Plain, UnicodeString};

use imports as k;

const OBJ_CASE_INSENSITIVE: u32 = 0x40;
const KEY_READ: u32 = 0x2_0019;
const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;
const REG_SZ: u32 = 1;
const REG_MULTI_SZ: u32 = 7;
const REG_QWORD: u32 = 11;

/// The most adapters read.
pub const MAX_ADAPTERS: usize = 8;

/// A display adapter, from its class key.
#[derive(Clone, Copy, Debug)]
pub struct Adapter {
    /// Its class key's instance number (`0000` is 0).
    pub index: u32,
    /// The first of its `HardwareID` strings.
    pub id: HardwareId,
    /// `LocationInformation`: PCI bus, device, function.
    pub bus: u32,
    pub slot: u32,
    pub function: u32,
    /// `DriverDesc`.
    pub name: Text<128>,
    /// `DriverVersion`.
    pub driver_version: Text<64>,
    /// `HardwareInformation.qwMemorySize`, when present.
    pub memory: Option<u64>,
    /// AMD's `ReleaseVersion` and `RadeonSoftwareVersion` (empty
    /// elsewhere).
    pub release_version: Text<64>,
    pub software_version: Text<64>,
}

/// An open key, closed when it goes.
struct Key(HKey);

impl Drop for Key {
    fn drop(&mut self) {
        k::NtClose(self.0.object());
    }
}

fn open(name: &[u16]) -> Option<Key> {
    let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
    let mut oa = ObjectAttributes::new(addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    let mut key = HKey::NULL;
    (k::NtOpenKey(GuestPtr::of(&mut key), KEY_READ, GuestPtr::of(&mut oa)) == 0).then_some(Key(key))
}

/// The value `name` of `key`: its type and data, copied into `buf`.
fn value<'a>(key: &Key, name: &str, buf: &'a mut [u8; 1024]) -> Option<(u32, &'a [u8])> {
    let mut wide = [0u16; 64];
    let mut n = 0;
    for (d, u) in wide.iter_mut().zip(name.encode_utf16()) {
        *d = u;
        n += 1;
    }
    let mut us = UnicodeString::counted(BuffPtr::of(&wide[..n]), n);
    let mut got = 0u32;
    let st = k::NtQueryValueKey(
        key.0,
        GuestPtr::of(&mut us),
        KEY_VALUE_PARTIAL_INFORMATION,
        start_of_mut(buf),
        buf.len() as u32,
        GuestPtr::of(&mut got),
    );
    if st != 0 {
        return None;
    }
    let head = KeyValuePartialInformation::read_from(&buf[..])?;
    let at = KeyValuePartialInformation::SIZE;
    Some((head.type_, buf.get(at..at + head.data_length as usize)?))
}

/// A `REG_SZ` (or a `REG_MULTI_SZ`'s first string) as ASCII: each unit
/// above 0x7F becomes `?`. `None` for another type.
fn text<const N: usize>(key: &Key, name: &str) -> Option<Text<N>> {
    let mut buf = [0u8; 1024];
    let (ty, data) = value(key, name, &mut buf)?;
    if ty != REG_SZ && ty != REG_MULTI_SZ {
        return None;
    }
    let mut t = Text::<N>::default();
    for c in data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&u| u != 0) {
        let b = if c < 0x80 { c as u8 } else { b'?' };
        if core::fmt::Write::write_char(&mut t, b as char).is_err() {
            break;
        }
    }
    Some(t)
}

fn qword(key: &Key, name: &str) -> Option<u64> {
    let mut buf = [0u8; 1024];
    match value(key, name, &mut buf)? {
        (REG_QWORD, d) if d.len() == 8 => Some(u64::from_le_bytes(d.try_into().ok()?)),
        _ => None,
    }
}

/// The adapter of class key `index`, if the key exists and names a PCI
/// device (gdi32's D3DKMT functions read every key, D849).
pub fn adapter(index: u32) -> Option<Adapter> {
    let mut path = Text::<160>::default();
    core::fmt::Write::write_str(&mut path, "\\Registry\\Machine\\SYSTEM\\CurrentControlSet\\").ok()?;
    gpu_driver::class_key(index, &mut path).ok()?;
    let mut wide = [0u16; 160];
    for (d, &b) in wide.iter_mut().zip(path.as_bytes()) {
        *d = u16::from(b);
    }
    let key = open(&wide[..path.as_bytes().len()])?;
    let id = gpu_driver::parse_hardware_id(text::<128>(&key, names::HARDWARE_ID)?.as_str())?;
    let location = text::<64>(&key, names::LOCATION).and_then(|t| gpu_driver::parse_location(t.as_str()));
    let (bus, slot, function) = location.unwrap_or((0, 0, 0));
    Some(Adapter {
        index,
        id,
        bus,
        slot,
        function,
        name: text(&key, names::DRIVER_DESC).unwrap_or_default(),
        driver_version: text(&key, names::DRIVER_VERSION).unwrap_or_default(),
        memory: qword(&key, names::MEMORY_SIZE),
        release_version: text(&key, names::RELEASE_VERSION).unwrap_or_default(),
        software_version: text(&key, names::RADEON_SOFTWARE_VERSION).unwrap_or_default(),
    })
}

/// The adapters of `vendor`, in class key order, into `out`; their count.
pub fn adapters(vendor: u16, out: &mut [Option<Adapter>; MAX_ADAPTERS]) -> usize {
    let mut n = 0;
    for index in 0..64 {
        let Some(a) = adapter(index) else { break };
        if a.id.vendor == vendor && n < MAX_ADAPTERS {
            out[n] = Some(a);
            n += 1;
        }
    }
    n
}
