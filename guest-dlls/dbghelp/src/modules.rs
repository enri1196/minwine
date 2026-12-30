//! The program's modules, from the loader's list and their images' headers.
//!
//! Another thread may load and free modules at any time. The way to one is
//! [`Modules::lock`], and a [`Module`] and an [`Export`] borrow from the
//! [`Modules`] they came from, so neither outlives the lock that keeps the
//! module there.

use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, Ordering};

use guest_common::field;
use guest_common::handle::HModule;
use guest_common::handle_types;
use nt_types::NtStatus;
use nt_types::abi::{LdrDataTableEntry, ListEntry, Peb, PebLdrData};
use pe_core::image::{ImageExportDirectory, ImageNtHeaders64};

use crate::address::Address;
use crate::imports;
use crate::ptr::{self, GuestPtr, GuestSlice};

handle_types! {
    /// What `LdrLockLoaderLock` gives for `LdrUnlockLoaderLock`.
    Cookie;
}

/// `LDR_LOCK_LOADER_LOCK_FLAG_TRY_ONLY`,
/// `LDR_LOCK_LOADER_LOCK_DISPOSITION_LOCK_ACQUIRED`.
const TRY_ONLY: u32 = 2;
const ACQUIRED: u32 = 1;
/// How often the loader lock is asked for, a millisecond apart.
const TRIES: u32 = 1000;
/// `IMAGE_DIRECTORY_ENTRY_EXPORT`.
const EXPORTS: u16 = 0;
/// Room for a module's path in ANSI: `MAX_PATH` characters and the NUL.
const PATH_BYTES: usize = 4 * 260 + 1;

/// Another thread kept the loader lock for all of [`TRIES`]. Until it is free
/// again it is asked for once a time.
static STUCK: AtomicBool = AtomicBool::new(false);

/// Let other threads run for a millisecond.
pub fn sleep() {
    let mut interval = -10_000;
    imports::NtDelayExecution(0, GuestPtr::of(&mut interval));
}

/// The loader's list, which does not change as long as this lives.
///
/// The lock is not waited for without end. A thread may crash in a DLL's entry
/// point, where it owns the lock, and wait there for the thread that writes the
/// report. That owner changes nothing, so the list is read without the lock
/// then.
pub struct Modules {
    held: Option<Cookie>,
}

impl Modules {
    pub fn lock() -> Modules {
        for _ in 0..TRIES {
            let (mut disposition, mut cookie) = (0, Cookie::NULL);
            let status =
                imports::LdrLockLoaderLock(TRY_ONLY, GuestPtr::of(&mut disposition), GuestPtr::of(&mut cookie));
            if NtStatus(status).is_success() && disposition == ACQUIRED {
                STUCK.store(false, Ordering::Relaxed);
                return Modules { held: Some(cookie) };
            }
            if STUCK.load(Ordering::Relaxed) {
                break;
            }
            sleep();
        }
        STUCK.store(true, Ordering::Relaxed);
        Modules { held: None }
    }

    /// The modules, in load order.
    pub fn iter(&self) -> impl Iterator<Item = Module<'_>> {
        let ldr = GuestPtr::<PebLdrData>::new(nt_types::wide(field!(ptr::peb(), Peb.ldr).read()));
        let head = field!(ldr, PebLdrData.in_load_order_module_list);
        let next = |at: GuestPtr<ListEntry>| GuestPtr::new(nt_types::wide(field!(at, ListEntry.flink).read()));
        let mut link: GuestPtr<ListEntry> = next(head);
        core::iter::from_fn(move || {
            if link == head || link.is_null() {
                return None;
            }
            // `InLoadOrderLinks` is the entry's first member.
            const { assert!(core::mem::offset_of!(LdrDataTableEntry, in_load_order_links) == 0) };
            let entry = link.cast();
            link = next(link);
            Some(Module { entry, listed: PhantomData })
        })
    }

    /// The module whose image `at` lies in.
    pub fn holding(&self, at: Address) -> Option<Module<'_>> {
        let at = at.place()?.addr();
        self.iter().find(|m| at.checked_sub(m.base().wide()).is_some_and(|offset| offset < m.size().into()))
    }

    /// The module whose image starts at `base`.
    pub fn based_at(&self, base: HModule) -> Option<Module<'_>> {
        self.iter().find(|m| m.base() == base)
    }
}

impl Drop for Modules {
    fn drop(&mut self) {
        if let Some(cookie) = self.held {
            imports::LdrUnlockLoaderLock(0, cookie);
        }
    }
}

/// A loaded module.
#[derive(Clone, Copy)]
pub struct Module<'a> {
    entry: GuestPtr<LdrDataTableEntry>,
    listed: PhantomData<&'a Modules>,
}

impl<'a> Module<'a> {
    pub fn base(self) -> HModule {
        HModule::from_wide(nt_types::wide(field!(self.entry, LdrDataTableEntry.dll_base).read()))
    }

    /// `SizeOfImage`.
    pub fn size(self) -> u32 {
        field!(self.entry, LdrDataTableEntry.size_of_image).read()
    }

    /// The full path.
    pub fn path(self) -> GuestSlice<u16> {
        let name = field!(self.entry, LdrDataTableEntry.full_dll_name).read();
        GuestSlice::new(name.buffer.into(), usize::from(name.length) / 2)
    }

    /// The full path in ANSI.
    pub fn ansi_path(self) -> AnsiPath {
        let path = self.path();
        let (mut room, mut written) = ([0; PATH_BYTES], 0);
        let most = PATH_BYTES - 1;
        imports::RtlUnicodeToMultiByteN(
            ptr::start_of_mut(&mut room),
            most as u32,
            GuestPtr::of(&mut written),
            path.ptr(),
            2 * path.len() as u32,
        );
        let len = (written as usize).min(most);
        room[len] = 0;
        AnsiPath { room, len }
    }

    /// The image's headers. The file header, and the optional header up to its
    /// checksum, are the same in both widths' images.
    pub fn headers(self) -> Option<GuestPtr<ImageNtHeaders64>> {
        let headers = imports::RtlImageNtHeader(self.base());
        (!headers.is_null()).then_some(headers)
    }

    /// The export directory and its size.
    fn exports(self) -> Option<(GuestPtr<ImageExportDirectory>, u32)> {
        let mut size = 0;
        let at = imports::RtlImageDirectoryEntryToData(self.base(), 1, EXPORTS, GuestPtr::of(&mut size));
        (!at.is_null()).then_some((at, size))
    }

    /// How many names the module exports.
    pub fn export_names(self) -> u32 {
        self.exports().map_or(0, |(at, _)| field!(at, ImageExportDirectory.number_of_names).read())
    }

    /// The nearest export at or below `at`, an address in the module.
    pub fn nearest_export(self, at: Address) -> Option<Export<'a>> {
        let base = self.base().wide();
        let rva = at.place()?.addr().checked_sub(base)?;
        let (directory, size) = self.exports()?;
        let directory_rva = directory.addr() - base;
        let names = field!(directory, ImageExportDirectory.number_of_names).read().min(0x10_0000) as usize;
        let table = |rva: GuestPtr<u32>| base + u64::from(rva.read());
        let functions = GuestPtr::<u32>::new(table(field!(directory, ImageExportDirectory.address_of_functions)));
        let name_rvas = GuestPtr::<u32>::new(table(field!(directory, ImageExportDirectory.address_of_names)));
        let ordinals = GuestPtr::<u16>::new(table(field!(directory, ImageExportDirectory.address_of_name_ordinals)));
        let mut best: Option<(u64, usize)> = None;
        for i in 0..names {
            let f = u64::from(functions.add(ordinals.add(i).read().into()).read());
            // A forwarder's "address" is its text inside the directory.
            let forwarder = f >= directory_rva && f < directory_rva + u64::from(size);
            if f <= rva && !forwarder && best.is_none_or(|(b, _)| f > b) {
                best = Some((f, i));
            }
        }
        let (f, i) = best?;
        Some(Export {
            address: Address::new(base + f),
            displacement: rva - f,
            name: GuestPtr::new(base + u64::from(name_rvas.add(i).read())),
            listed: PhantomData,
        })
    }
}

/// A module's full path in ANSI.
pub struct AnsiPath {
    room: [u8; PATH_BYTES],
    len: usize,
}

impl AnsiPath {
    pub fn bytes(&self) -> &[u8] {
        &self.room[..self.len]
    }

    /// The path, NUL-terminated.
    pub fn text(&mut self) -> GuestPtr<u8> {
        ptr::start_of_mut(&mut self.room)
    }

    /// Its file name.
    pub fn file_name(&self) -> &[u8] {
        file_name(self.bytes())
    }
}

/// The file name of a path.
pub fn file_name(path: &[u8]) -> &[u8] {
    &path[path.iter().rposition(|&c| matches!(c, b'\\' | b'/' | b':')).map_or(0, |i| i + 1)..]
}

/// An export near an address.
pub struct Export<'a> {
    pub address: Address,
    /// How far above it the address is.
    pub displacement: u64,
    name: GuestPtr<u8>,
    listed: PhantomData<&'a Modules>,
}

impl Export<'_> {
    /// Copy the name to `out`, which has room for `room` characters: as many
    /// as fit, and a NUL. The length of the whole name.
    pub fn copy_name(&self, out: GuestPtr<u8>, room: u32) -> u32 {
        let len = ptr::strlen(self.name.addr());
        if let Some(most) = room.checked_sub(1) {
            let n = len.min(most as usize);
            ptr::copy(out.addr(), self.name.addr(), n as u64);
            out.add(n).write(0);
        }
        len as u32
    }

    /// As [`copy_name`](Self::copy_name), in UTF-16: an export's name is ASCII.
    pub fn copy_wide_name(&self, out: GuestPtr<u16>, room: u32) -> u32 {
        // Without room it gives the length only.
        let len = self.copy_name(GuestPtr::null(), 0) as usize;
        if let Some(most) = room.checked_sub(1) {
            let n = len.min(most as usize);
            for i in 0..n {
                out.add(i).write(self.name.add(i).read().into());
            }
            out.add(n).write(0);
        }
        len as u32
    }
}
