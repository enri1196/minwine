//! Accelerator tables (M9 Task 27, D409, D416): USER objects holding
//! ACCEL entries exactly as given. TranslateAccelerator matches them in
//! user32; the host keeps the tables and loads RT_ACCELERATOR resources.

use std::collections::HashMap;

use nt_types::abi::{self, Plain};

use crate::marks::Mark;

pub type Result<T> = std::result::Result<T, u32>;

pub const INVALID_ACCEL_HANDLE: u32 = 1403;
pub const INVALID_PARAMETER: u32 = 87;
pub const NOT_ENOUGH_MEMORY: u32 = 8;
pub const RESOURCE_DATA_NOT_FOUND: u32 = 1812;

/// The most entries one table holds (D416).
pub const MAX_ENTRIES: usize = 32767;
/// The most tables a process holds (D416).
const MAX_TABLES: usize = 65535;
/// The handle mark ("AC").
const MARK: Mark = Mark { wide: 0x4143, narrow: 3 };
/// The flag that ends an RT_ACCELERATOR resource.
const LAST_ENTRY: u16 = 0x80;

/// One ACCEL: fVirt, key and cmd as given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accel {
    pub virt: u8,
    pub key: u16,
    pub cmd: u16,
}

impl Accel {
    /// The guest's ACCEL ([`abi::Accel`]): fVirt, a padding byte, key, cmd
    /// (6 bytes).
    pub fn read(b: &[u8; abi::Accel::SIZE]) -> Self {
        let a = abi::Accel::read_from(b).expect("the structure's bytes");
        Self { virt: a.virt, key: a.key, cmd: a.cmd }
    }

    /// The guest's ACCEL, its padding byte zero.
    pub fn bytes(&self) -> [u8; abi::Accel::SIZE] {
        let mut b = [0; abi::Accel::SIZE];
        abi::Accel { virt: self.virt, _pad0: 0, key: self.key, cmd: self.cmd }.write_to(&mut b);
        b
    }
}

#[derive(Debug, Default)]
struct Slot {
    generation: u32,
    value: Option<Vec<Accel>>,
}

/// The process's accelerator tables.
#[derive(Debug, Default)]
pub struct Accels {
    slots: Vec<Slot>,
    /// A WoW64 process's handles ([`Mark`]).
    wow64: bool,
    /// LoadAccelerators' tables by the address of their resource data.
    loaded: HashMap<u64, u64>,
}

impl Accels {
    /// The process runs 32-bit code: its handles fit 32 bits ([`Mark`]).
    pub fn set_wow64(&mut self) {
        self.wow64 = true;
    }

    /// CreateAcceleratorTable: a count of 0 or less is
    /// ERROR_INVALID_PARAMETER (r2 `acc-create-0`, `-negative`).
    pub fn create(&mut self, entries: Vec<Accel>) -> Result<u64> {
        if entries.is_empty() {
            return Err(INVALID_PARAMETER);
        }
        if entries.len() > MAX_ENTRIES {
            return Err(NOT_ENOUGH_MEMORY);
        }
        let i = self.slots.iter().position(|s| s.value.is_none()).unwrap_or(self.slots.len());
        if i == self.slots.len() {
            if i >= MAX_TABLES {
                return Err(NOT_ENOUGH_MEMORY);
            }
            self.slots.push(Slot { generation: 1, value: None });
        }
        let s = &mut self.slots[i];
        s.value = Some(entries);
        Ok(MARK.handle(self.wow64, i, s.generation))
    }

    fn index(&self, h: u64) -> Option<usize> {
        let i = MARK.slot(self.wow64, h)?;
        let s = self.slots.get(i)?;
        (s.value.is_some() && MARK.handle(self.wow64, i, s.generation) == h).then_some(i)
    }

    /// The entries of a live table; ERROR_INVALID_ACCEL_HANDLE otherwise
    /// (r2 `acc-copy-destroyed`, `ta-null-table`, `ta-bad-table`).
    pub fn get(&self, h: u64) -> Result<&[Accel]> {
        let i = self.index(h).ok_or(INVALID_ACCEL_HANDLE)?;
        Ok(self.slots[i].value.as_deref().expect("live"))
    }

    /// DestroyAcceleratorTable: once (r2 `acc-destroy-again 0 1403`).
    pub fn destroy(&mut self, h: u64) -> Result<()> {
        let i = self.index(h).ok_or(INVALID_ACCEL_HANDLE)?;
        let s = &mut self.slots[i];
        s.value = None;
        s.generation = s.generation.checked_add(1).unwrap_or(1);
        self.loaded.retain(|_, v| *v != h);
        Ok(())
    }

    /// LoadAccelerators: the table of the RT_ACCELERATOR resource whose
    /// data is `data` at `at`, the same one while it lives (D409, D416).
    pub fn load(&mut self, at: u64, data: &[u8]) -> Result<u64> {
        if let Some(&h) = self.loaded.get(&at)
            && self.index(h).is_some()
        {
            return Ok(h);
        }
        let entries = parse_resource(data);
        if entries.is_empty() {
            return Err(RESOURCE_DATA_NOT_FOUND);
        }
        let h = self.create(entries)?;
        self.loaded.insert(at, h);
        Ok(h)
    }
}

/// An RT_ACCELERATOR resource's entries: (flags, key, cmd, padding) words,
/// up to the one with flag 0x80, which is dropped (D409).
pub fn parse_resource(data: &[u8]) -> Vec<Accel> {
    let mut out = Vec::new();
    for e in data.as_chunks::<8>().0.iter().take(MAX_ENTRIES) {
        let w = |i: usize| u16::from_le_bytes([e[2 * i], e[2 * i + 1]]);
        let flags = w(0);
        out.push(Accel { virt: (flags & !LAST_ENTRY) as u8, key: w(1), cmd: w(2) });
        if flags & LAST_ENTRY != 0 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(virt: u8, key: u16, cmd: u16) -> Accel {
        Accel { virt, key, cmd }
    }

    #[test]
    fn tables_keep_their_entries_and_die_once() {
        let mut t = Accels::default();
        assert_eq!(t.create(vec![]), Err(INVALID_PARAMETER), "r2 acc-create-0");
        let e = vec![a(0x9, 0x53, 0x64), a(0x41, 0x75, 0x6e)];
        let h = t.create(e.clone()).unwrap();
        assert_eq!(t.get(h).unwrap(), &e[..], "r2 acc-copy: 0x41 kept");
        assert_eq!(t.get(0x1234_5678), Err(INVALID_ACCEL_HANDLE));
        assert_eq!(t.destroy(h), Ok(()));
        assert_eq!(t.destroy(h), Err(INVALID_ACCEL_HANDLE), "r2 acc-destroy-again");
        assert_eq!(t.get(h), Err(INVALID_ACCEL_HANDLE), "r2 acc-copy-destroyed");
        let h2 = t.create(e).unwrap();
        assert_ne!(h, h2, "a new generation");
    }

    #[test]
    fn accel_bytes_round_trip() {
        let x = a(0x11, 0x73, 0xF060);
        assert_eq!(Accel::read(&x.bytes()), x);
    }

    #[test]
    fn resources_end_at_their_last_flag_and_load_once() {
        let mut data = Vec::new();
        for (f, k, c) in [(0x09u16, 0x53u16, 100u16), (0x81, 0x74, 101), (0x01, 0x75, 102)] {
            for w in [f, k, c, 0] {
                data.extend_from_slice(&w.to_le_bytes());
            }
        }
        assert_eq!(parse_resource(&data), vec![a(0x09, 0x53, 100), a(0x01, 0x74, 101)]);
        let mut t = Accels::default();
        let h = t.load(0x1000, &data).unwrap();
        assert_eq!(t.load(0x1000, &data), Ok(h), "the same table while it lives");
        t.destroy(h).unwrap();
        let h2 = t.load(0x1000, &data).unwrap();
        assert_ne!(h, h2, "a new table after the old one died");
        assert_eq!(t.load(0x2000, &[]), Err(RESOURCE_DATA_NOT_FOUND));
    }
}
