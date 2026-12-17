//! Resource directories (D181) and MUI satellites (M9 Task 41 slice 3,
//! D668 item 3), as native run r2 of `m9_mui_probe` shows them on
//! 10.0.26100 (`docs/m9-evidence/task41-mui-r2-windows/`). The rules are
//! `rtl::mui`'s; this module walks the trees in guest memory and keeps the
//! satellites.
//!
//! - **Trees.** A loaded image's resource directory is laid out by RVA and
//!   bounded by `SizeOfImage`; a file mapped flat (a satellite, or a
//!   handle read flat) by its section table and the mapping's length.
//! - **The language** of a lookup follows `rtl::mui::order` over the
//!   thread's resolved UI languages (`uilang::resource_order`): this
//!   replaces D196's unverified "neutral, US English, then first".
//! - **Satellites.** An image whose `RT_MUI` configuration says it is
//!   language neutral keeps the types its MUI lists name in satellites:
//!   `<directory>\<language>\<file name>.mui`, mapped flat as a read-only
//!   data view (r2: `mapped-other`, `size=4096` for a satellite of under
//!   4 KiB). Each (module, language) is tried once: a satellite found is
//!   kept until the module unloads or `LdrUnloadAlternateResourceModule`,
//!   one not found is remembered, so the first lookup fails with
//!   `STATUS_MUI_FILE_NOT_FOUND` (15100) and later ones with
//!   `STATUS_MUI_FILE_NOT_LOADED` (15105), as r2's `satellite` lines do.
//!   A type the configuration lists only as a MUI type is looked up in
//!   satellites alone; one it also lists as a main type falls back to the
//!   module (r1's kernelbase.dll `"MUI"` lines).
//! - **The `LdrRes*` helpers** have phnt's declarations (D666 item 6) and
//!   r2's behaviour on the generated image (`ldrres-gen-*`).

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{IoStatusBlock, LdrDataTableEntry, LdrEnumResourceEntry, LdrResourceInfo};
use nt_types::file::{access, options, share};
use rtl::heap::RecursiveLock;
use rtl::mui::{self, Config, Key, Step};
use rtl::uilang;

use pe_core::image::{
    Format, IMAGE_DIRECTORY_ENTRY_RESOURCE, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, IMAGE_RESOURCE_DATA_IS_DIRECTORY,
    IMAGE_RESOURCE_NAME_IS_STRING, ImageDataDirectory, ImageDosHeader, ImageHeaders, ImageResourceDataEntry,
    ImageResourceDirStringU, ImageResourceDirectory, ImageResourceDirectoryEntry, ImageSectionHeader, Infallibly,
    MessageResourceBlock, MessageResourceData, MessageResourceEntry, OPTIONAL_HEADER,
};

use crate::image::{LdrFindEntryForAddress, RtlImageNtHeader, headers};
use crate::path::NtPath;
use crate::ptr::{
    GuestImage, GuestPtr, GuestSlice, addr_of, read_u32, read_u64, write_ptr, write_u16, write_u32, write_u64,
};
use crate::{stubs, sync};
use nt_types::Ptr;

const DATA: u32 = 0xC000_0089;
const TYPE: u32 = 0xC000_008A;
const NAME: u32 = 0xC000_008B;
const LANG: u32 = 0xC000_0204;
const BAD: u32 = 0xC000_007B;
const INVALID: u32 = 0xC000_000D;
const BUFFER_TOO_SMALL: u32 = 0xC000_0023;
const MUI_FILE_NOT_FOUND: u32 = 0xC00B_0001;
const MUI_INVALID_FILE: u32 = 0xC00B_0002;
const MUI_FILE_NOT_LOADED: u32 = 0xC00B_0006;

/// No language level (a directory found above it).
const NO_LANG: u64 = u64::MAX;

/// The resource directory entry of the NT headers at `nt`: (RVA, size),
/// (0, 0) when the header has no such entry.
fn resource_dir(nt: u64) -> Result<(u64, u64), u32> {
    let h = headers(nt);
    let Some(format) = Format::of(h.magic().infallible()) else { return Err(BAD) };
    if h.number_of_rva_and_sizes(format).infallible() <= IMAGE_DIRECTORY_ENTRY_RESOURCE {
        return Ok((0, 0));
    }
    let d = h.data_directory(format, IMAGE_DIRECTORY_ENTRY_RESOURCE).infallible();
    Ok((u64::from(d.virtual_address), u64::from(d.size)))
}

struct Tree {
    base: u64,
    root: u64,
    end: u64,
    nt: u64,
    /// A flat mapping's length; `None` for an image.
    flat: Option<u64>,
    /// SizeOfImage (an image) or the mapping's length.
    size: u64,
}

impl Tree {
    /// A loaded image's tree.
    fn new(base: u64) -> Result<Self, u32> {
        if base == 0 || base & 3 != 0 {
            return Err(INVALID);
        }
        let nt = RtlImageNtHeader(nt_types::narrow(base));
        if nt == 0 {
            return Err(BAD);
        }
        let size = u64::from(headers(nt).size_of_image().infallible());
        let (rva, len) = resource_dir(nt)?;
        if rva == 0 || len == 0 {
            return Err(DATA);
        }
        if rva > size || len > size - rva {
            return Err(BAD);
        }
        Ok(Self { base, root: base + rva, end: base + rva + len, nt, flat: None, size })
    }

    /// The tree of a file mapped flat at `base`, `len` bytes.
    fn flat(base: u64, len: u64) -> Result<Self, u32> {
        if base == 0 {
            return Err(INVALID);
        }
        if len < size_of::<ImageDosHeader>() as u64
            || ImageHeaders::dos_magic(&GuestImage, base).infallible() != IMAGE_DOS_SIGNATURE
        {
            return Err(BAD);
        }
        let lfanew = u64::from(ImageHeaders::e_lfanew(&GuestImage, base).infallible());
        // The signature, the file header and the optional header's Magic.
        if lfanew > len || len - lfanew < OPTIONAL_HEADER as u64 + 2 {
            return Err(BAD);
        }
        let nt = base + lfanew;
        let h = headers(nt);
        if h.signature().infallible() != IMAGE_NT_SIGNATURE {
            return Err(BAD);
        }
        let opt_size = h.size_of_optional_header().infallible();
        let sections = lfanew + OPTIONAL_HEADER as u64 + u64::from(opt_size);
        let count = u64::from(h.number_of_sections().infallible());
        let section_size = size_of::<ImageSectionHeader>() as u64;
        if count > 96 || sections > len || section_size * count > len - sections || opt_size < 2 {
            return Err(BAD);
        }
        let Some(format) = Format::of(h.magic().infallible()) else { return Err(BAD) };
        // The directories up to the resource directory's.
        let through_resources =
            format.data_directory() + (IMAGE_DIRECTORY_ENTRY_RESOURCE as usize + 1) * size_of::<ImageDataDirectory>();
        if usize::from(opt_size) < through_resources {
            return Err(BAD);
        }
        let (rva, size) = resource_dir(nt)?;
        if rva == 0 || size == 0 {
            return Err(DATA);
        }
        let mut t = Self { base, root: 0, end: 0, nt, flat: Some(len), size: len };
        let root = t.va(rva, size)?;
        t.root = root;
        t.end = root + size;
        Ok(t)
    }

    /// The address of `n` bytes at `rva`.
    fn va(&self, rva: u64, n: u64) -> Result<u64, u32> {
        let Some(len) = self.flat else {
            return if rva > self.size || n > self.size - rva { Err(BAD) } else { Ok(self.base + rva) };
        };
        let h = headers(self.nt);
        let first = h.section_table(h.size_of_optional_header().infallible());
        for i in 0..u64::from(h.number_of_sections().infallible()).min(96) {
            let s = h.section(first, i);
            let (va, raw, at) = (
                u64::from(s.virtual_address().infallible()),
                u64::from(s.size_of_raw_data().infallible()),
                u64::from(s.pointer_to_raw_data().infallible()),
            );
            if rva >= va && rva - va <= raw && n <= raw - (rva - va) {
                let off = at + (rva - va);
                if off > len || n > len - off {
                    return Err(BAD);
                }
                return Ok(self.base + off);
            }
        }
        Err(BAD)
    }

    /// The first entry of the directory at `dir`, after its header.
    fn entries(dir: u64) -> GuestPtr<ImageResourceDirectoryEntry> {
        GuestPtr::<ImageResourceDirectory>::new(dir).add(1).cast()
    }

    fn contains(&self, p: u64) -> bool {
        p >= self.root && p < self.end
    }
    fn range(&self, p: u64, len: u64) -> Result<(), u32> {
        if p < self.root || p > self.end || len > self.end - p { Err(BAD) } else { Ok(()) }
    }
    fn count(&self, dir: u64) -> Result<u32, u32> {
        self.range(dir, size_of::<ImageResourceDirectory>() as u64)?;
        let d = GuestPtr::<ImageResourceDirectory>::new(dir);
        let count = u32::from(field!(d, ImageResourceDirectory.number_of_named_entries).read())
            + u32::from(field!(d, ImageResourceDirectory.number_of_id_entries).read());
        self.range(Self::entries(dir).addr(), size_of::<ImageResourceDirectoryEntry>() as u64 * u64::from(count))?;
        Ok(count)
    }
    /// The entry's key: an ID, or the address of its name.
    fn key(&self, e: GuestPtr<ImageResourceDirectoryEntry>) -> Result<u64, u32> {
        let key = field!(e, ImageResourceDirectoryEntry.name).read();
        if key & IMAGE_RESOURCE_NAME_IS_STRING == 0 {
            return Ok(u64::from(key));
        }
        let p = self.root + u64::from(key & !IMAGE_RESOURCE_NAME_IS_STRING);
        let name = GuestPtr::<ImageResourceDirStringU>::new(p);
        self.range(p, offset_of!(ImageResourceDirStringU, name_string) as u64)?;
        let units = u64::from(field!(name, ImageResourceDirStringU.length).read());
        self.range(field!(name, ImageResourceDirStringU.name_string).addr(), 2 * units)?;
        Ok(p)
    }
    /// The subdirectory (`directory`) or data entry the entry points to.
    fn child(&self, e: GuestPtr<ImageResourceDirectoryEntry>, directory: bool) -> Result<u64, u32> {
        let v = field!(e, ImageResourceDirectoryEntry.offset_to_data).read();
        if (v & IMAGE_RESOURCE_DATA_IS_DIRECTORY != 0) != directory {
            return Err(BAD);
        }
        let p = self.root + u64::from(v & !IMAGE_RESOURCE_DATA_IS_DIRECTORY);
        // A directory's header or a data entry: 16 bytes either way.
        self.range(p, size_of::<ImageResourceDirectory>() as u64)?;
        Ok(p)
    }
    fn find(&self, dir: u64, want: u64, directory: bool, missing: u32) -> Result<u64, u32> {
        for i in 0..self.count(dir)? {
            let e = Self::entries(dir).add(i as usize);
            let key = self.key(e)?;
            if key_matches(key, want) {
                return self.child(e, directory);
            }
        }
        Err(missing)
    }

    /// The entry of a language directory `dir` for `want`, in
    /// `rtl::mui::order`'s order, and the language found.
    fn language(&self, dir: u64, want: u16, directory: bool) -> Result<(u64, u64), u32> {
        match self.find(dir, u64::from(want), directory, LANG) {
            Ok(p) => return Ok((p, u64::from(want))),
            Err(LANG) => {}
            Err(e) => return Err(e),
        }
        let list = crate::uilang::resource_order();
        for step in mui::order(want, list.as_slice()).as_slice().iter().skip(1) {
            match *step {
                Step::Lang(l) => match self.find(dir, u64::from(l), directory, LANG) {
                    Ok(p) => return Ok((p, u64::from(l))),
                    Err(LANG) => {}
                    Err(e) => return Err(e),
                },
                Step::First => {
                    if self.count(dir)? > 0 {
                        let e = Self::entries(dir);
                        let k = self.key(e)?;
                        return Ok((self.child(e, directory)?, k));
                    }
                }
            }
        }
        Err(LANG)
    }

    /// The entry (or directory) at `info[..level]`, and the language key
    /// matched ([`NO_LANG`] above the language level).
    fn lookup(&self, info: u64, level: u32, directory: bool) -> Result<(u64, u64), u32> {
        if level > 3 || (info == 0 && level != 0) || (!directory && level != 3) {
            return Err(INVALID);
        }
        // The keys as `LdrResSearchResource`'s path: an array of `level`
        // `ULONG_PTR`s, `LDR_RESOURCE_INFO`'s fields in order.
        let path = GuestSlice::new(GuestPtr::<nt_types::Ptr>::new(info), level as usize);
        let mut at = self.root;
        let mut lang = NO_LANG;
        for depth in 0..level {
            let want = nt_types::wide(path.get(depth as usize));
            let isdir = depth < 2 || directory;
            if depth == 2 && want >> 16 == 0 {
                (at, lang) = self.language(at, want as u16, isdir)?;
                continue;
            }
            at = self.find(at, want, isdir, [TYPE, NAME, LANG][depth as usize])?;
            if depth == 2 {
                lang = want;
            }
        }
        Ok((at, lang))
    }

    fn data(&self, entry: u64) -> Result<(u64, u32), u32> {
        self.range(entry, size_of::<ImageResourceDataEntry>() as u64)?;
        let d = GuestPtr::<ImageResourceDataEntry>::new(entry);
        let rva = u64::from(field!(d, ImageResourceDataEntry.offset_to_data).read());
        let len = field!(d, ImageResourceDataEntry.size).read();
        Ok((self.va(rva, u64::from(len))?, len))
    }

    /// The data of type `"MUI"`, ID 1, in its first language: the `RT_MUI`
    /// configuration, borrowed for as long as the tree (D683). A tree's
    /// memory outlives it: a module's image stays loaded while the call
    /// that made the tree runs, and a flat view is unmapped only after its
    /// tree is gone (`file_is_ln`). No configuration is read from a view in
    /// `SATELLITES`, which `forget` can unmap on another thread.
    fn config(&self) -> Option<Config<'_>> {
        let mut name = [u16::from(b'M'), u16::from(b'U'), u16::from(b'I'), 0];
        let names = self.find(self.root, addr_of(&mut name), true, TYPE).ok()?;
        let langs = self.find(names, 1, true, NAME).ok()?;
        if self.count(langs).ok()? == 0 {
            return None;
        }
        let (p, n) = self.data(self.child(Self::entries(langs), false).ok()?).ok()?;
        Config::parse(crate::ptr::bytes(p, n as usize))
    }
}

/// Does the tree's key `key` (an ID, or the address of its counted name)
/// match the lookup's `want` (an ID, or a NUL-terminated name), names
/// compared case-insensitively?
fn key_matches(key: u64, want: u64) -> bool {
    if key >> 16 == 0 || want >> 16 == 0 {
        return key == want;
    }
    let key = GuestPtr::<ImageResourceDirStringU>::new(key);
    let n = usize::from(field!(key, ImageResourceDirStringU.length).read());
    let name = GuestSlice::new(field!(key, ImageResourceDirStringU.name_string).cast::<u16>(), n);
    let want = GuestPtr::<u16>::new(want);
    name.iter().enumerate().all(|(j, u)| rtl::case::upcase(u) == rtl::case::upcase(want.add(j).read()))
        && want.add(n).read() == 0
}

/// A resource type as `rtl::mui` compares it: an ID, or a name read into
/// `buf` (`None` when longer).
fn type_key(t: u64, buf: &mut [u16; 128]) -> Option<Key<'_>> {
    if t >> 16 == 0 {
        return Some(Key::Id(t as u32));
    }
    let t = GuestPtr::<u16>::new(t);
    for i in 0..buf.len() {
        let u = t.add(i).read();
        if u == 0 {
            return Some(Key::Name(&buf[..i]));
        }
        buf[i] = u;
    }
    None
}

// ------------------------------------------------------------ satellites

/// The satellites: (module, language, view or 0 when not found, view
/// size) per slot; module 0 is a free slot.
const SLOTS: usize = 64;
static SATELLITES: [[AtomicU64; 4]; SLOTS] = [const { [const { AtomicU64::new(0) }; 4] }; SLOTS];
/// Guards `SATELLITES` ([`sync::lock_recursive`]).
static LOCK: RecursiveLock = RecursiveLock::new();

fn lock() {
    sync::lock_recursive(GuestPtr::new(&raw const LOCK as u64));
}
fn unlock() {
    sync::unlock_recursive(GuestPtr::new(&raw const LOCK as u64));
}

const SECTION_QUERY: u32 = 0x1;
const SECTION_MAP_READ: u32 = 0x4;
const PAGE_READONLY: u32 = 0x2;
const SEC_COMMIT: u32 = 0x0800_0000;
const VIEW_UNMAP: u32 = 2;
const CURRENT_PROCESS: u64 = u64::MAX;

/// Map the file at the NUL-terminated DOS path `path` flat and read-only:
/// (view, size), or the status of the open or the mapping.
fn map_file(path: u64) -> Result<(u64, u64), u32> {
    let mut nt = NtPath::of_dos(path).map_err(NtStatus::to_raw)?;
    let mut attrs = nt.attributes();
    let (mut file, mut iosb) = (0u64, IoStatusBlock::default());
    let s = stubs::NtOpenFile(
        nt_types::narrow(addr_of(&mut file)),
        access::FILE_GENERIC_READ,
        nt_types::narrow(addr_of(&mut attrs)),
        nt_types::narrow(addr_of(&mut iosb)),
        share::READ | share::DELETE,
        options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_NON_DIRECTORY_FILE,
    );
    drop(nt);
    if s != 0 {
        return Err(s);
    }
    let mut section = 0u64;
    let s = stubs::NtCreateSection(
        nt_types::narrow(addr_of(&mut section)),
        SECTION_QUERY | SECTION_MAP_READ,
        0,
        0,
        PAGE_READONLY,
        SEC_COMMIT,
        nt_types::narrow(file),
    );
    stubs::NtClose(nt_types::narrow(file));
    if s != 0 {
        return Err(s);
    }
    let (mut view, mut size) = (0u64, 0u64);
    let s = stubs::NtMapViewOfSection(
        nt_types::narrow(section),
        nt_types::narrow(CURRENT_PROCESS),
        nt_types::narrow(addr_of(&mut view)),
        0,
        0,
        0,
        nt_types::narrow(addr_of(&mut size)),
        VIEW_UNMAP,
        0,
        PAGE_READONLY,
    );
    stubs::NtClose(nt_types::narrow(section));
    if s != 0 {
        return Err(s);
    }
    Ok((view, size))
}

/// `DllBase` of the LDR entry at `e`.
fn dll_base(e: u64) -> u64 {
    nt_types::wide(field!(GuestPtr::<LdrDataTableEntry>::new(e), LdrDataTableEntry.dll_base).read())
}

/// Is `module` a loaded module's base?
fn loaded(module: u64) -> bool {
    let mut e = 0u64;
    LdrFindEntryForAddress(nt_types::narrow(module), nt_types::narrow(addr_of(&mut e))) == 0 && dll_base(e) == module
}

/// Map `module`'s satellite for `lang` (not yet tried).
fn map_satellite(module: u64, lang: u16) -> Result<(u64, u64), u32> {
    let Some(l) = uilang::by_id(lang) else { return Err(MUI_FILE_NOT_FOUND) };
    let mut e = 0u64;
    if LdrFindEntryForAddress(nt_types::narrow(module), nt_types::narrow(addr_of(&mut e))) != 0 || dll_base(e) != module
    {
        return Err(MUI_FILE_NOT_FOUND);
    }
    let name = field!(GuestPtr::<LdrDataTableEntry>::new(e), LdrDataTableEntry.full_dll_name).read();
    let len = usize::from(name.length / 2);
    let mut path = [0u16; 520];
    if len > path.len() {
        return Err(MUI_FILE_NOT_FOUND);
    }
    GuestSlice::new(GuestPtr::from(name.buffer), len).read_into(&mut path[..len]);
    let mut out = [0u16; 600];
    let Some(n) = mui::satellite_path(&path[..len], l.name, &mut out[..599]) else {
        return Err(MUI_FILE_NOT_FOUND);
    };
    out[n] = 0;
    let (view, size) = map_file(addr_of(&mut out))?;
    if Tree::flat(view, size).is_err() {
        stubs::NtUnmapViewOfSection(nt_types::narrow(CURRENT_PROCESS), nt_types::narrow(view));
        return Err(MUI_INVALID_FILE);
    }
    Ok((view, size))
}

/// `module`'s satellite for `lang`: (view, size), or why there is none and
/// whether this call tried it first (`false`: remembered from before).
fn satellite(module: u64, lang: u16) -> Result<(u64, u64), (u32, bool)> {
    lock();
    let r = (|| {
        for s in SATELLITES.iter() {
            if s[0].load(Ordering::Relaxed) == module && s[1].load(Ordering::Relaxed) == u64::from(lang) {
                let view = s[2].load(Ordering::Relaxed);
                return if view != 0 {
                    Ok((view, s[3].load(Ordering::Relaxed)))
                } else {
                    Err((MUI_FILE_NOT_LOADED, false))
                };
            }
        }
        let r = map_satellite(module, lang);
        let Some(s) = SATELLITES.iter().find(|s| s[0].load(Ordering::Relaxed) == 0) else {
            // No slot to keep it in: not kept, and not loaded.
            if let Ok((view, _)) = r {
                stubs::NtUnmapViewOfSection(nt_types::narrow(CURRENT_PROCESS), nt_types::narrow(view));
            }
            return Err((MUI_FILE_NOT_LOADED, false));
        };
        let (view, size) = *r.as_ref().unwrap_or(&(0, 0));
        s[1].store(u64::from(lang), Ordering::Relaxed);
        s[2].store(view, Ordering::Relaxed);
        s[3].store(size, Ordering::Relaxed);
        s[0].store(module, Ordering::Relaxed);
        r.map_err(|st| (st, true))
    })();
    unlock();
    r
}

/// Forget the satellites of every module `drop` picks, unmapping them;
/// whether any was there.
fn forget(drop: impl Fn(u64) -> bool) -> bool {
    lock();
    let mut any = false;
    for s in SATELLITES.iter() {
        let m = s[0].load(Ordering::Relaxed);
        if m == 0 || !drop(m) {
            continue;
        }
        let view = s[2].load(Ordering::Relaxed);
        if view != 0 {
            stubs::NtUnmapViewOfSection(nt_types::narrow(CURRENT_PROCESS), nt_types::narrow(view));
        }
        for f in s.iter() {
            f.store(0, Ordering::Relaxed);
        }
        any = true;
    }
    unlock();
    any
}

/// After `LdrUnloadDll`: forget the satellites of modules no longer loaded
/// (a module reloaded at the same base starts afresh, r2 `cached-default`).
pub(crate) fn after_unload() {
    forget(|m| !loaded(m));
}

/// The satellite view of `module` holding `p`.
fn view_holding(module: u64, p: u64) -> Option<(u64, u64)> {
    lock();
    let r = SATELLITES.iter().find_map(|s| {
        let (view, size) = (s[2].load(Ordering::Relaxed), s[3].load(Ordering::Relaxed));
        (s[0].load(Ordering::Relaxed) == module && view != 0 && p >= view && p - view < size).then_some((view, size))
    });
    unlock();
    r
}

// ------------------------------------------------------------ lookups

/// A lookup's result: the entry or directory, the language key matched
/// (or [`NO_LANG`]), and the satellite it is in (view, size, language).
struct Found {
    p: u64,
    lang: u64,
    satellite: Option<(u64, u64, u16)>,
}

impl Found {
    /// The language a culture output names: the resource's, or for a
    /// directory the satellite's (none for the module's own).
    fn culture(&self) -> u16 {
        if self.lang != NO_LANG {
            if self.lang >> 16 == 0 { self.lang as u16 } else { 0 }
        } else {
            self.satellite.map_or(0, |s| s.2)
        }
    }

    fn data(&self, module: u64) -> Result<(u64, u32), u32> {
        match self.satellite {
            Some((view, size, _)) => Tree::flat(view, size)?.data(self.p),
            None => Tree::new(module)?.data(self.p),
        }
    }
}

/// The resource (or directory) at `info[..level]` of `module`, through its
/// satellites when its configuration keeps that type there.
fn find_mui(module: u64, info: u64, level: u32, directory: bool) -> Result<Found, u32> {
    let t = Tree::new(module)?;
    let keys = GuestPtr::<LdrResourceInfo>::new(info);
    if level >= 1
        && info != 0
        && let Some(cfg) = t.config()
        && cfg.is_ln()
    {
        let mut name = [0u16; 128];
        if let Some(key) = type_key(nt_types::wide(field!(keys, LdrResourceInfo.type_).read()), &mut name)
            && cfg.is_mui_type(key)
        {
            let want = if level == 3 { field!(keys, LdrResourceInfo.language).read() } else { 0 };
            let want = if want >> 16 == 0 { want as u16 } else { 0 };
            let main = cfg.is_main_type(key);
            if !(main && mui::is_neutral(want)) {
                let list = crate::uilang::resource_order();
                let mut first = None;
                for &l in mui::satellite_languages(want, list.as_slice()).as_slice() {
                    let e = match satellite(module, l) {
                        Ok((view, size)) => match Tree::flat(view, size).and_then(|s| s.lookup(info, level, directory))
                        {
                            Ok((p, k)) => return Ok(Found { p, lang: k, satellite: Some((view, size, l)) }),
                            Err(e) => e,
                        },
                        Err((s, true)) if s != MUI_INVALID_FILE => MUI_FILE_NOT_FOUND,
                        Err((s, _)) => s,
                    };
                    first.get_or_insert(e);
                }
                if !main {
                    return Err(first.unwrap_or(MUI_FILE_NOT_FOUND));
                }
            }
        }
    }
    let (p, lang) = t.lookup(info, level, directory)?;
    Ok(Found { p, lang, satellite: None })
}

fn find(base: u64, info: u64, level: u32, out: u64, directory: bool) -> u32 {
    if out == 0 {
        return INVALID;
    }
    match find_mui(base, info, level, directory) {
        Ok(f) => {
            write_ptr(out, f.p);
            0
        }
        Err(s) => s,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindResource_U(base: Ptr, info: Ptr, level: u32, out: Ptr) -> u32 {
    let base = nt_types::wide(base);
    let info = nt_types::wide(info);
    let out = nt_types::wide(out);
    find(base, info, level, out, false)
}
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindResourceDirectory_U(base: Ptr, info: Ptr, level: u32, out: Ptr) -> u32 {
    let base = nt_types::wide(base);
    let info = nt_types::wide(info);
    let out = nt_types::wide(out);
    find(base, info, level, out, true)
}
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindResourceEx_U(flags: u32, base: Ptr, info: Ptr, level: u32, out: Ptr) -> u32 {
    let base = nt_types::wide(base);
    let info = nt_types::wide(info);
    let out = nt_types::wide(out);
    if flags != 0 {
        return NtStatus::NOT_SUPPORTED.to_raw();
    }
    find(base, info, level, out, false)
}

/// The data of `entry`: in `base`'s own tree, or in the satellite view of
/// `base` that holds it.
fn access(base: u64, entry: u64) -> Result<(u64, u32), u32> {
    let t = Tree::new(base)?;
    if !t.contains(entry)
        && let Some((view, size)) = view_holding(base, entry)
    {
        return Tree::flat(view, size)?.data(entry);
    }
    t.data(entry)
}

#[unsafe(no_mangle)]
pub extern "system" fn LdrAccessResource(base: Ptr, entry: Ptr, out: Ptr, size: Ptr) -> u32 {
    let base = nt_types::wide(base);
    let entry = nt_types::wide(entry);
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    match access(base, entry) {
        Ok((p, n)) => {
            if out != 0 {
                write_ptr(out, p);
            }
            if size != 0 {
                write_u32(size, n);
            }
            0
        }
        Err(s) => s,
    }
}

/// `NTSTATUS LdrEnumResources(PVOID DllHandle, PLDR_RESOURCE_INFO
/// ResourceInfo, ULONG Level, PULONG ResourceCount, PLDR_ENUM_RESOURCE_ENTRY
/// Resources)` (phnt): each resource under the first `Level` keys, as an
/// [`LdrEnumResourceEntry`]. Named keys point to the tree's counted UTF-16.
#[unsafe(no_mangle)]
pub extern "system" fn LdrEnumResources(base: Ptr, info: Ptr, level: u32, count: Ptr, out: Ptr) -> u32 {
    let base = nt_types::wide(base);
    let info = nt_types::wide(info);
    let count = nt_types::wide(count);
    let out = nt_types::wide(out);
    if count == 0 || level > 3 || (level != 0 && info == 0) {
        return INVALID;
    }
    let tree = match Tree::new(base) {
        Ok(t) => t,
        Err(s) => return s,
    };
    let cap = read_u32(count);
    let keys = GuestPtr::<LdrResourceInfo>::new(info);
    let out = GuestPtr::<LdrEnumResourceEntry>::new(out);
    let mut found = 0u32;
    let result = (|| -> Result<(), u32> {
        for i in 0..tree.count(tree.root)? {
            let e = Tree::entries(tree.root).add(i as usize);
            let t = tree.key(e)?;
            if level > 0 && !key_matches(t, nt_types::wide(field!(keys, LdrResourceInfo.type_).read())) {
                continue;
            }
            let names = tree.child(e, true)?;
            for j in 0..tree.count(names)? {
                let e = Tree::entries(names).add(j as usize);
                let n = tree.key(e)?;
                if level > 1 && !key_matches(n, nt_types::wide(field!(keys, LdrResourceInfo.name).read())) {
                    continue;
                }
                let langs = tree.child(e, true)?;
                for k in 0..tree.count(langs)? {
                    let e = Tree::entries(langs).add(k as usize);
                    let l = tree.key(e)?;
                    if level > 2 && l != nt_types::wide(field!(keys, LdrResourceInfo.language).read()) {
                        continue;
                    }
                    let (data, size) = tree.data(tree.child(e, false)?)?;
                    if found < cap && !out.is_null() {
                        // 40 bytes with no padding: the bytes the fields
                        // were written as, `Reserved` 0.
                        out.add(found as usize).write(LdrEnumResourceEntry {
                            path: [nt_types::narrow(t), nt_types::narrow(n), nt_types::narrow(l)],
                            data: nt_types::narrow(data),
                            size,
                            reserved: 0,
                        });
                    }
                    found = found.checked_add(1).ok_or(BAD)?;
                }
            }
        }
        Ok(())
    })();
    write_u32(count, found);
    if let Err(s) = result {
        return s;
    }
    if found > cap || (found != 0 && out.is_null()) { NtStatus::INFO_LENGTH_MISMATCH.to_raw() } else { 0 }
}

/// MESSAGE_RESOURCE_DATA lookup (D181). The resource name is 1. Return the
/// entry including its length/flags, not a converted or terminated string.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindMessage(base: Ptr, kind: u32, language: u32, id: u32, out: Ptr) -> u32 {
    let base = nt_types::wide(base);
    let out = nt_types::wide(out);
    if out == 0 {
        return INVALID;
    }
    // The table's header (`NumberOfBlocks`) and an entry's (`Length` and
    // `Flags`): 4 bytes each.
    const DATA_HEADER: u64 = offset_of!(MessageResourceData, blocks) as u64;
    const ENTRY_HEADER: u64 = offset_of!(MessageResourceEntry, text) as u64;
    let result = (|| -> Result<u64, u32> {
        let mut info = LdrResourceInfo {
            type_: nt_types::narrow(u64::from(kind)),
            name: 1,
            language: nt_types::narrow(u64::from(language)),
        };
        let f = find_mui(base, addr_of(&mut info), 3, false)?;
        let (p, len) = f.data(base)?;
        if u64::from(len) < DATA_HEADER {
            return Err(BAD);
        }
        let table = GuestPtr::<MessageResourceData>::new(p);
        let count = field!(table, MessageResourceData.number_of_blocks).read();
        if u64::from(count) > (u64::from(len) - DATA_HEADER) / size_of::<MessageResourceBlock>() as u64 {
            return Err(BAD);
        }
        let blocks = field!(table, MessageResourceData.blocks).cast::<MessageResourceBlock>();
        for i in 0..count {
            let b = blocks.add(i as usize);
            let lo = field!(b, MessageResourceBlock.low_id).read();
            let hi = field!(b, MessageResourceBlock.high_id).read();
            if hi < lo {
                return Err(BAD);
            }
            if id < lo || id > hi {
                continue;
            }
            let mut offset = u64::from(field!(b, MessageResourceBlock.offset_to_entries).read());
            // Each entry before it takes at least its header.
            if (id - lo) as u64 > len as u64 / ENTRY_HEADER {
                return Err(BAD);
            }
            for current in lo..=id {
                if offset > len as u64 || len as u64 - offset < ENTRY_HEADER {
                    return Err(BAD);
                }
                let entry = GuestPtr::<MessageResourceEntry>::new(p + offset);
                let size = u64::from(field!(entry, MessageResourceEntry.length).read());
                if size < ENTRY_HEADER || size > len as u64 - offset {
                    return Err(BAD);
                }
                if current == id {
                    return Ok(p + offset);
                }
                offset += size;
            }
        }
        Err(0xC000_0109)
    })();
    match result {
        Ok(p) => {
            write_ptr(out, p);
            0
        }
        Err(s) => s,
    }
}

/// Write language `lang`'s name ("" for 0 or a LANGID without one) and its
/// NUL to `name` (when not NULL), its length with the NUL to `*len` (when
/// not NULL): `STATUS_BUFFER_TOO_SMALL` when `*len` units cannot hold it,
/// a minwine choice r2 does not exercise.
fn put_culture(lang: u16, name: u64, len: u64) -> u32 {
    let s = if lang == 0 { "" } else { uilang::by_id(lang).map_or("", |l| l.name) };
    let need = s.len() as u32 + 1;
    if name != 0 {
        if len != 0 && read_u32(len) < need {
            write_u32(len, need);
            return BUFFER_TOO_SMALL;
        }
        let name = GuestPtr::<u16>::new(name);
        for (i, b) in s.bytes().enumerate() {
            name.add(i).write(u16::from(b));
        }
        name.add(s.len()).write(0);
    }
    if len != 0 {
        write_u32(len, need);
    }
    0
}

/// `NTSTATUS RtlLoadString(PVOID DllHandle, ULONG StringId, PCWSTR
/// StringLanguage, ULONG Flags, PCWSTR *ReturnString, PUSHORT
/// ReturnStringLen, PWSTR ReturnLanguageName, PULONG ReturnLanguageLen)`
/// (phnt; D183, r2 `fallback-*-rtlls-*`): string `id` of RT_STRING block
/// `id / 16 + 1` in the language `StringLanguage` names (NULL: the
/// neutral order), satellites included. The string is a pointer to its
/// counted, unterminated units and their count; an empty one succeeds
/// with length 0. The language name output is the found resource's
/// language ("" and 1 for the neutral one). Nothing is written on
/// failure. A name not in minwine's table gives
/// `STATUS_RESOURCE_LANG_NOT_FOUND`, and nonzero flags
/// `STATUS_NOT_IMPLEMENTED`: neither is observed.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlLoadString(
    base: Ptr,
    id: u32,
    language: Ptr,
    flags: u32,
    string: Ptr,
    length: Ptr,
    language_name: Ptr,
    language_length: Ptr,
) -> u32 {
    let base = nt_types::wide(base);
    let language = nt_types::wide(language);
    let string = nt_types::wide(string);
    let length = nt_types::wide(length);
    let language_name = nt_types::wide(language_name);
    let language_length = nt_types::wide(language_length);
    if string == 0 {
        return INVALID;
    }
    if flags != 0 {
        return 0xC000_0002;
    }
    let lang = if language == 0 {
        0
    } else {
        let language = GuestPtr::<u16>::new(language);
        let mut units = [0u16; 86];
        let n = (0..units.len()).find(|&i| language.add(i).read() == 0).unwrap_or(units.len());
        for (i, u) in units.iter_mut().take(n).enumerate() {
            *u = language.add(i).read();
        }
        match uilang::by_name(&units[..n]) {
            Some(l) => l.id,
            None => return LANG,
        }
    };
    let result = (|| -> Result<(u64, u16, u16), u32> {
        let mut info = LdrResourceInfo {
            type_: 6,
            name: nt_types::narrow(u64::from(id / 16 + 1)),
            language: nt_types::narrow(u64::from(lang)),
        };
        let f = find_mui(base, addr_of(&mut info), 3, false)?;
        let (p, len) = f.data(base)?;
        let end = p + u64::from(len);
        let mut at = p;
        for k in 0..=id % 16 {
            if end - at < 2 {
                return Err(BAD);
            }
            let n = GuestPtr::<u16>::new(at).read();
            if (end - at - 2) / 2 < u64::from(n) {
                return Err(BAD);
            }
            if k == id % 16 {
                return Ok((at + 2, n, f.culture()));
            }
            at += 2 + 2 * u64::from(n);
        }
        Err(NAME)
    })();
    match result {
        Ok((p, n, culture)) => {
            let s = put_culture(culture, language_name, language_length);
            if s != 0 {
                return s;
            }
            write_ptr(string, p);
            if length != 0 {
                write_u16(length, n);
            }
            0
        }
        Err(s) => s,
    }
}

// ------------------------------------------------------------ LdrRes*

/// `LdrResFindResource`'s flag that reads the handle as a file mapped flat
/// (r2 `ldrres-gen-*-find-0x200`: the generated image read flat has no
/// tree where its file had one, `STATUS_RESOURCE_TYPE_NOT_FOUND`), and the
/// first flag it refuses (`find-0x400`: `STATUS_INVALID_PARAMETER`).
const RES_FLAT: u32 = 0x200;
const RES_INVALID: u32 = 0x400;

/// Look up `info[..level]` of `module` for the `LdrRes*` helpers.
fn res_lookup(module: u64, info: u64, level: u32, directory: bool, flags: u32) -> Result<Found, u32> {
    if flags >= RES_INVALID {
        return Err(INVALID);
    }
    if flags & RES_FLAT != 0 {
        let base = module & !3;
        let nt = RtlImageNtHeader(nt_types::narrow(base));
        if nt == 0 {
            return Err(BAD);
        }
        let t = Tree::flat(base, u64::from(headers(nt).size_of_image().infallible()))?;
        let (p, lang) = t.lookup(info, level, directory)?;
        return Ok(Found { p, lang, satellite: None });
    }
    find_mui(module, info, level, directory)
}

/// Write a found resource's outputs: its data and length, and its culture.
fn put_found(module: u64, f: &Found, buf: u64, len: u64, culture: u64, clen: u64) -> u32 {
    let (p, n) = match f.data(module) {
        Ok(d) => d,
        Err(s) => return s,
    };
    let s = put_culture(f.culture(), culture, clen);
    if s != 0 {
        return s;
    }
    if buf != 0 {
        write_ptr(buf, p);
    }
    if len != 0 {
        write_ptr(len, u64::from(n));
    }
    0
}

/// `NTSTATUS LdrResFindResource(PVOID DllHandle, PCWSTR Type, PCWSTR Name,
/// PCWSTR Language, PVOID *ResourceBuffer, PSIZE_T ResourceLength, PVOID
/// CultureName, PULONG CultureNameLength, ULONG Flags)` (phnt): the
/// resource of `Language` (a LANGID in the pointer) by the lookup's order,
/// its data, its length and its language's name (r2 `ldrres-gen-*-find-*`,
/// `satellite-*-ldrres-*`).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LdrResFindResource(
    module: Ptr,
    ty: Ptr,
    name: Ptr,
    language: Ptr,
    buf: Ptr,
    len: Ptr,
    culture: Ptr,
    clen: Ptr,
    flags: u32,
) -> u32 {
    let module = nt_types::wide(module);
    let ty = nt_types::wide(ty);
    let name = nt_types::wide(name);
    let language = nt_types::wide(language);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    let culture = nt_types::wide(culture);
    let clen = nt_types::wide(clen);
    let mut info = LdrResourceInfo {
        type_: nt_types::narrow(ty),
        name: nt_types::narrow(name),
        language: nt_types::narrow(language),
    };
    match res_lookup(module, addr_of(&mut info), 3, false, flags) {
        Ok(f) => put_found(module, &f, buf, len, culture, clen),
        Err(s) => s,
    }
}

/// `NTSTATUS LdrResSearchResource(PVOID DllHandle, PULONG_PTR
/// ResourcePath, ULONG ResourcePathCount, ULONG Flags, PVOID
/// *ResourceBuffer, PSIZE_T ResourceLength, PWSTR CultureName, PULONG
/// CultureNameLength)` (phnt): with flag 2 the directory at the path's
/// `Count` levels (its length is not written: r2 `search-2-0x2`), else the
/// resource at three.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LdrResSearchResource(
    module: Ptr,
    path: Ptr,
    count: u32,
    flags: u32,
    buf: Ptr,
    len: Ptr,
    culture: Ptr,
    clen: Ptr,
) -> u32 {
    let module = nt_types::wide(module);
    let path = nt_types::wide(path);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    let culture = nt_types::wide(culture);
    let clen = nt_types::wide(clen);
    if flags & 2 != 0 {
        return match res_lookup(module, path, count, true, flags & !2) {
            Ok(f) => {
                let s = put_culture(f.culture(), culture, clen);
                if s == 0 && buf != 0 {
                    write_ptr(buf, f.p);
                }
                s
            }
            Err(s) => s,
        };
    }
    if count != 3 {
        return INVALID;
    }
    match res_lookup(module, path, 3, false, flags) {
        Ok(f) => put_found(module, &f, buf, len, culture, clen),
        Err(s) => s,
    }
}

/// `NTSTATUS LdrResFindResourceDirectory(PVOID DllHandle, PCWSTR Type,
/// PCWSTR Name, PIMAGE_RESOURCE_DIRECTORY *ResourceDirectory, PVOID
/// CultureName, PULONG CultureNameLength, ULONG Flags)` (phnt): the
/// directory of the name's languages (r2 `ldrres-gen-*-dir`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrResFindResourceDirectory(
    module: Ptr,
    ty: Ptr,
    name: Ptr,
    dir: Ptr,
    culture: Ptr,
    clen: Ptr,
    flags: u32,
) -> u32 {
    let module = nt_types::wide(module);
    let ty = nt_types::wide(ty);
    let name = nt_types::wide(name);
    let dir = nt_types::wide(dir);
    let culture = nt_types::wide(culture);
    let clen = nt_types::wide(clen);
    let mut info = LdrResourceInfo { type_: nt_types::narrow(ty), name: nt_types::narrow(name), language: 0 };
    match res_lookup(module, addr_of(&mut info), 2, true, flags) {
        Ok(f) => {
            let s = put_culture(f.culture(), culture, clen);
            if s == 0 && dir != 0 {
                write_ptr(dir, f.p);
            }
            s
        }
        Err(s) => s,
    }
}

/// `NTSTATUS LdrResRelease(PVOID DllHandle, PCWSTR CultureNameOrId, ULONG
/// Flags)` (phnt): nothing to release; success (r2 `ldrres-gen-release-*`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrResRelease(_module: Ptr, _culture: Ptr, _flags: u32) -> u32 {
    let _module = nt_types::wide(_module);
    let _culture = nt_types::wide(_culture);
    0
}

/// `NTSTATUS LdrResGetRCConfig(PVOID DllHandle, SIZE_T Length,
/// PMUI_RC_CONFIG *Config, ULONG Flags, BOOLEAN AlternateResource)`
/// (phnt): a pointer to the module's `RT_MUI` data. A nonzero `Length`
/// without `AlternateResource` reads the handle as a file of `Length`
/// bytes mapped flat (r2 `rcconfig-1024-noalt`: the loaded image read so
/// is `STATUS_INVALID_IMAGE_FORMAT`); `AlternateResource` reads the module
/// itself, as 0 does (`rcconfig-*-alt`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrResGetRCConfig(module: Ptr, length: Ptr, config: Ptr, _flags: u32, alternate: u8) -> u32 {
    let module = nt_types::wide(module);
    let length = nt_types::wide(length);
    let config = nt_types::wide(config);
    let tree = if length != 0 && alternate == 0 { Tree::flat(module & !3, length) } else { Tree::new(module) };
    let result = (|| -> Result<u64, u32> {
        let t = tree?;
        let mut name = [u16::from(b'M'), u16::from(b'U'), u16::from(b'I'), 0];
        let names = t.find(t.root, addr_of(&mut name), true, TYPE)?;
        let langs = t.find(names, 1, true, NAME)?;
        if t.count(langs)? == 0 {
            return Err(LANG);
        }
        Ok(t.data(t.child(Tree::entries(langs), false)?)?.0)
    })();
    match result {
        Ok(p) => {
            if config != 0 {
                write_ptr(config, p);
            }
            0
        }
        Err(s) => s,
    }
}

/// `VOID LdrpResGetMappingSize(PVOID BaseAddress, PSIZE_T Size, ULONG
/// Flags, BOOLEAN GetFileSizeFromLoadAsDataTable)` (phnt): an image's
/// SizeOfImage (r2 `ldrres-gen-mapsize-*`: `eq-image=yes`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrpResGetMappingSize(base: Ptr, size: Ptr, _flags: u32, _from_table: u8) {
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    let nt = RtlImageNtHeader(nt_types::narrow(base & !3));
    if size != 0 {
        write_ptr(size, if nt == 0 { 0 } else { u64::from(headers(nt).size_of_image().infallible()) });
    }
}

/// `NTSTATUS LdrpResGetResourceDirectory(PVOID DllHandle, SIZE_T Size,
/// ULONG Flags, PIMAGE_RESOURCE_DIRECTORY *ResourceDirectory,
/// PIMAGE_NT_HEADERS *OutHeaders)` (phnt): the image's resource directory
/// and NT headers (r2 `ldrres-gen-resdir`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrpResGetResourceDirectory(
    module: Ptr,
    _size: Ptr,
    _flags: u32,
    dir: Ptr,
    headers: Ptr,
) -> u32 {
    let module = nt_types::wide(module);
    let _size = nt_types::wide(_size);
    let dir = nt_types::wide(dir);
    let headers = nt_types::wide(headers);
    match Tree::new(module) {
        Ok(t) => {
            if dir != 0 {
                write_ptr(dir, t.root);
            }
            if headers != 0 {
                write_ptr(headers, t.nt);
            }
            0
        }
        Err(s) => s,
    }
}

/// Load `module`'s satellite for the first of `langs` that has one.
fn load_alternate(module: u64, langs: &[u16], base: u64, size: u64) -> u32 {
    let mui = Tree::new(module).is_ok_and(|t| t.config().is_some());
    let mut first = None;
    for &l in langs {
        match satellite(module, l) {
            Ok((view, n)) => {
                if base != 0 {
                    write_ptr(base, view);
                }
                if size != 0 {
                    write_ptr(size, n);
                }
                return 0;
            }
            Err((s, true)) if mui && s != MUI_INVALID_FILE => {
                first.get_or_insert(MUI_FILE_NOT_FOUND);
            }
            Err((s, _)) => {
                first.get_or_insert(s);
            }
        }
    }
    if base != 0 {
        write_ptr(base, 0);
    }
    first.unwrap_or(MUI_FILE_NOT_FOUND)
}

/// `NTSTATUS LdrLoadAlternateResourceModule(PVOID DllHandle, PVOID
/// *BaseAddress, SIZE_T *Size, ULONG Flags)` (phnt): the satellite of the
/// first language of the thread's resolved list that has one (r2
/// `satellite-*-loadalt`). A failure writes a NULL base and the first
/// language's status: a file not found is the open's status for a module
/// without `RT_MUI` (`ldrres-gen-loadalt`: `STATUS_OBJECT_PATH_NOT_FOUND`)
/// and `STATUS_MUI_FILE_NOT_FOUND` for one with it; one tried before is
/// `STATUS_MUI_FILE_NOT_LOADED`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrLoadAlternateResourceModule(module: Ptr, base: Ptr, size: Ptr, _flags: u32) -> u32 {
    let module = nt_types::wide(module);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    let list = crate::uilang::resource_order();
    load_alternate(module, list.as_slice(), base, size)
}

/// `NTSTATUS LdrLoadAlternateResourceModuleEx(PVOID DllHandle, LANGID
/// LanguageId, PVOID *BaseAddress, SIZE_T *Size, ULONG Flags)` (phnt): the
/// satellite of `LanguageId`; 0 is `STATUS_INVALID_PARAMETER`, nothing
/// written (r2 `loadalt-0000`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrLoadAlternateResourceModuleEx(
    module: Ptr,
    lang: u16,
    base: Ptr,
    size: Ptr,
    _flags: u32,
) -> u32 {
    let module = nt_types::wide(module);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    if lang == 0 {
        return INVALID;
    }
    load_alternate(module, &[lang], base, size)
}

/// `BOOLEAN LdrUnloadAlternateResourceModule(PVOID DllHandle)` (phnt):
/// forget `module`'s satellites; TRUE (r2 `unloadalt ret=0x1`, with or
/// without one).
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnloadAlternateResourceModule(module: Ptr) -> u8 {
    let module = nt_types::wide(module);
    forget(|m| m == module);
    1
}

/// `BOOLEAN LdrUnloadAlternateResourceModuleEx(PVOID DllHandle, ULONG
/// Flags)` (phnt): forget `module`'s satellites; whether there were any
/// (r2 `unloadalt-ex ret=0x0` after the plain unload).
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnloadAlternateResourceModuleEx(module: Ptr, _flags: u32) -> u8 {
    let module = nt_types::wide(module);
    u8::from(forget(|m| m == module))
}

/// `BOOLEAN LdrFlushAlternateResourceModules(VOID)` (phnt): forget every
/// satellite; TRUE (r2 `flushalt ret=0x1`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrFlushAlternateResourceModules() -> u8 {
    forget(|_| true);
    1
}

// ------------------------------------------------------------ RtlGetFileMUIPath (D671)

const NO_MORE_FILES: u32 = 0x8000_0006;

/// Is there a file (not a directory) at the NUL-terminated DOS path `path`?
fn file_exists(path: u64) -> bool {
    let Ok(mut nt) = NtPath::of_dos(path) else { return false };
    let mut attrs = nt.attributes();
    // FILE_BASIC_INFORMATION: four times, then FileAttributes at 32.
    let mut info = [0u64; 5];
    let s = stubs::NtQueryAttributesFile(nt_types::narrow(addr_of(&mut attrs)), nt_types::narrow(addr_of(&mut info)));
    drop(nt);
    s == 0 && info[4] as u32 & 0x10 == 0
}

/// Is the file at `path`, mapped flat, language neutral by its `RT_MUI`
/// configuration? A file that cannot be mapped or parsed is not.
fn file_is_ln(path: u64) -> bool {
    let Ok((view, size)) = map_file(path) else { return false };
    let ln = match Tree::flat(view, size) {
        Ok(t) => t.config().is_some_and(|c| c.is_ln()),
        Err(_) => false,
    };
    // The tree and its configuration are gone: the view can go.
    stubs::NtUnmapViewOfSection(nt_types::narrow(CURRENT_PROCESS), nt_types::narrow(view));
    ln
}

/// The languages of a list `RtlGet*PreferredUILanguages` writes in the ID
/// form.
fn id_list(get: impl FnOnce(u64, u64, u64) -> u32) -> uilang::Ids {
    let mut buf = [0u16; uilang::MULTI_MAX];
    let (mut num, mut len) = (0u32, buf.len() as u32);
    let mut out = uilang::Ids::new();
    if get(addr_of(&mut num), addr_of(&mut buf), addr_of(&mut len)) != 0 {
        return out;
    }
    for item in buf[..(len as usize).min(buf.len())].split(|&u| u == 0) {
        if item.is_empty() {
            break;
        }
        if let Some(id) = uilang::parse_one(item, uilang::Form::Id) {
            out.push(id);
        }
    }
    out
}

/// The languages a search tries for `source`, into `out`; their count.
/// Every language of the table, in its order, for `PathSource::All`.
fn path_languages(source: mui::PathSource, out: &mut [u16; 128]) -> usize {
    let list = match source {
        mui::PathSource::Preferred => id_list(|n, b, l| {
            crate::uilang::RtlGetThreadPreferredUILanguages(
                mui::MUI_LANGUAGE_ID,
                nt_types::narrow(n),
                nt_types::narrow(b),
                nt_types::narrow(l),
            )
        }),
        mui::PathSource::Installed => id_list(|n, b, l| {
            crate::uilang::RtlGetSystemPreferredUILanguages(
                mui::MUI_LANGUAGE_ID,
                0,
                nt_types::narrow(n),
                nt_types::narrow(b),
                nt_types::narrow(l),
            )
        }),
        mui::PathSource::All => {
            let n = uilang::TABLE.len().min(out.len());
            for (slot, l) in out.iter_mut().zip(uilang::TABLE) {
                *slot = l.id;
            }
            return n;
        }
        mui::PathSource::Nothing => uilang::Ids::new(),
    };
    out[..list.len()].copy_from_slice(list.as_slice());
    list.len()
}

/// `NTSTATUS RtlGetFileMUIPath(ULONG Flags, PCWSTR FilePath, PWSTR
/// Language, PULONG LanguageLength, PWSTR FileMUIPath, PULONG
/// FileMUIPathLength, PULONGLONG Enumerator)` (phnt's declaration, D671):
/// the next satellite of a language-neutral file, as native run r1 of
/// `m9_rtlmuipath_probe` shows. The languages are
/// `rtl::mui::path_source`'s; for each in turn from the enumerator, the
/// satellite `<directory>\<language>\<file>.mui` is the first that exists.
/// - Both language forms in the flags: `STATUS_INVALID_PARAMETER`, nothing
///   written (as a NULL path, length or enumerator, which r1 does not
///   call).
/// - A file that is missing, cannot be read or is not language neutral,
///   and the end of the languages: `STATUS_NO_MORE_FILES` with only the
///   enumerator written.
/// - A found satellite writes its language (four hex digits with
///   `MUI_LANGUAGE_ID`, else its name) when the language buffer and its
///   length are given and the name fits; a NULL length or a short buffer
///   skips it, and the call still succeeds (r1 `nulllen`, `shortlang`).
///   The path is written when its buffer holds it, the enumerator then
///   moving on; a missing or short path buffer gets the size in units with
///   its NUL, the enumerator left as it was (r1 `sizeq`). Neither count is
///   written otherwise.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFileMUIPath(
    flags: u32,
    path: Ptr,
    lang: Ptr,
    lcch: Ptr,
    out: Ptr,
    pcch: Ptr,
    en: Ptr,
) -> u32 {
    let path = nt_types::wide(path);
    let lang = nt_types::wide(lang);
    let lcch = nt_types::wide(lcch);
    let out = nt_types::wide(out);
    let pcch = nt_types::wide(pcch);
    let en = nt_types::wide(en);
    if mui::path_flags_invalid(flags) || path == 0 || pcch == 0 || en == 0 {
        return INVALID;
    }
    let start = mui::enumerator::start(read_u64(en));
    let mut name = [0u16; 520];
    let mut n = None;
    let units = GuestPtr::<u16>::new(path);
    for (i, slot) in name.iter_mut().enumerate() {
        let u = units.add(i).read();
        if u == 0 {
            n = Some(i);
            break;
        }
        *slot = u;
    }
    let Some(n) = n else {
        write_u64(en, mui::enumerator::next(start));
        return NO_MORE_FILES;
    };
    let mut langs = [0u16; 128];
    let count = if file_is_ln(path) { path_languages(mui::path_source(flags), &mut langs) } else { 0 };
    let mut sat = [0u16; 600];
    for (i, &id) in langs[..count].iter().enumerate().skip(start) {
        let Some(l) = uilang::by_id(id) else { continue };
        let Some(k) = mui::satellite_path(&name[..n], l.name, &mut sat[..599]) else { continue };
        sat[k] = 0;
        if !file_exists(addr_of(&mut sat[0])) {
            continue;
        }
        if lang != 0 && lcch != 0 {
            let mut one = [0u16; 16];
            let form = if flags & mui::MUI_LANGUAGE_ID != 0 { uilang::Form::Id } else { uilang::Form::Name };
            let m = uilang::write_one(id, form, &mut one);
            if read_u32(lcch) > m as u32 {
                let lang = GuestPtr::<u16>::new(lang);
                for (j, &u) in one[..m].iter().enumerate() {
                    lang.add(j).write(u);
                }
                lang.add(m).write(0);
            }
        }
        if out == 0 || read_u32(pcch) < k as u32 + 1 {
            write_u32(pcch, k as u32 + 1);
            return 0;
        }
        let out = GuestPtr::<u16>::new(out);
        for (j, &u) in sat[..=k].iter().enumerate() {
            out.add(j).write(u);
        }
        write_u64(en, mui::enumerator::next(i + 1));
        return 0;
    }
    write_u64(en, mui::enumerator::next(count.max(start)));
    NO_MORE_FILES
}
