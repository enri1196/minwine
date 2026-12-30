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
//!   module (r1's kernelbase.dll `"MUI"` lines). A satellite that is let go of
//!   while a lookup reads it is unmapped after the lookup (D1428).
//! - **The `LdrRes*` helpers** have phnt's declarations (D666 item 6) and
//!   r2's behaviour on the generated image (`ldrres-gen-*`).

use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use guest_common::field;
use guest_common::handle::{HModule, Handle};
use nt_types::abi::{
    BuffPtr, FileBasicInformation, IoStatusBlock, LdrDataTableEntry, LdrEnumResourceEntry, LdrResourceInfo,
    MemoryBasicInformation,
};
use nt_types::file::{access, options, share};
use nt_types::memory::{MEM_COMMIT, PAGE_READONLY};
use nt_types::{NtStatus, Ptr};
use pe_core::image::{
    Format, IMAGE_DIRECTORY_ENTRY_RESOURCE, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, IMAGE_RESOURCE_DATA_IS_DIRECTORY,
    IMAGE_RESOURCE_NAME_IS_STRING, ImageDataDirectory, ImageDosHeader, ImageHeaders, ImageResourceDataEntry,
    ImageResourceDirStringU, ImageResourceDirectory, ImageResourceDirectoryEntry, ImageSectionHeader, Infallibly,
    OPTIONAL_HEADER,
};
use rtl::message_table;
use rtl::mui::{self, Config, Step};
use rtl::uilang;

use crate::image::{NtHeaders, RtlImageNtHeader, headers, is_flat, module_entry, untagged};
use crate::ownhandle::OwnedHandle;
use crate::path::NtPath;
use crate::pathextra::status;
use crate::ptr::{self, GuestImage, GuestPtr, GuestSlice};
use crate::shared_list::SharedList;
use crate::stubs;
use crate::text::counted;

const NO_DATA: NtStatus = NtStatus(0xC000_0089);
const NO_TYPE: NtStatus = NtStatus(0xC000_008A);
const NO_NAME: NtStatus = NtStatus(0xC000_008B);
const NO_LANGUAGE: NtStatus = NtStatus(0xC000_0204);
const MESSAGE_NOT_FOUND: NtStatus = NtStatus(0xC000_0109);
const MUI_FILE_NOT_FOUND: NtStatus = NtStatus(0xC00B_0001);
const MUI_INVALID_FILE: NtStatus = NtStatus(0xC00B_0002);
const MUI_FILE_NOT_LOADED: NtStatus = NtStatus(0xC00B_0006);

/// `RT_STRING`, `RT_VERSION`.
const STRING: KeyArg = KeyArg::id(6);
const VERSION: KeyArg = KeyArg::id(16);

// ------------------------------------------------------------ keys

/// A type, a name or a language that a caller asks for: an ID, or the address of a
/// NUL-terminated text, which no address below 64 KiB is (`IS_INTRESOURCE`).
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct KeyArg(IdOrName);

/// A number below 0x10000, or the address of a name.
type IdOrName = Ptr; // raw-address: an id or a name

impl KeyArg {
    const fn id(id: u32) -> KeyArg {
        KeyArg(id as IdOrName)
    }

    fn as_id(self) -> Option<u16> {
        u16::try_from(self.0).ok()
    }

    fn text(self) -> GuestPtr<u16> {
        GuestPtr::new(nt_types::wide(self.0)) // raw-address: an id or a name
    }
}

/// The keys of a lookup from the type on: an `LDR_RESOURCE_INFO`'s fields, or
/// `LdrResSearchResource`'s path.
type Path = GuestSlice<KeyArg>;

/// The first `level` keys of `info`.
fn path_of(info: GuestPtr<LdrResourceInfo>, level: u32) -> Path {
    GuestSlice::new(info.cast(), level as usize)
}

/// The key of an entry of a tree.
#[derive(Clone, Copy)]
enum Key {
    Id(u32),
    Name(GuestPtr<ImageResourceDirStringU>),
}

impl Key {
    /// Is it `want`, names compared case-insensitively? The text ends at its NUL: a name with
    /// one inside is no text's.
    fn matches(self, want: KeyArg) -> bool {
        match (self, want.as_id()) {
            (Key::Id(id), Some(want)) => id == u32::from(want),
            (Key::Name(name), None) => {
                let units = GuestSlice::new(
                    field!(name, ImageResourceDirStringU.name_string).cast::<u16>(),
                    field!(name, ImageResourceDirStringU.length).read().into(),
                );
                let want = want.text();
                let is = |(i, unit)| {
                    let own = want.add(i).read();
                    own != 0 && rtl::case::upcase(unit) == rtl::case::upcase(own)
                };
                units.iter().enumerate().all(is) && want.add(units.len()).read() == 0
            }
            _ => false,
        }
    }

    /// The LANGID that it is, 0 if it is none.
    fn language(self) -> u16 {
        match self {
            Key::Id(id) => u16::try_from(id).unwrap_or(0),
            Key::Name(_) => 0,
        }
    }

    /// As `LdrEnumResources` tells it.
    fn number(self) -> IdOrName {
        match self {
            Key::Id(id) => id as IdOrName,
            Key::Name(name) => name.arg(),
        }
    }
}

/// A resource type as `rtl::mui` compares it: an ID, or a name read into
/// `buf` (`None` when longer).
fn type_key(t: KeyArg, buf: &mut [u16; 128]) -> Option<mui::Key<'_>> {
    if let Some(id) = t.as_id() {
        return Some(mui::Key::Id(id.into()));
    }
    for i in 0..buf.len() {
        let u = t.text().add(i).read();
        if u == 0 {
            return Some(mui::Key::Name(&buf[..i]));
        }
        buf[i] = u;
    }
    None
}

// ------------------------------------------------------------ trees

type Directory = GuestPtr<ImageResourceDirectory>;
type Entry = GuestPtr<ImageResourceDirectoryEntry>;

/// What an entry of a directory leads to.
trait Node {
    const DIRECTORY: bool;
}
impl Node for ImageResourceDirectory {
    const DIRECTORY: bool = true;
}
impl Node for ImageResourceDataEntry {
    const DIRECTORY: bool = false;
}

struct Tree {
    base: GuestPtr<u8>,
    nt: GuestPtr<NtHeaders>,
    /// A file mapped flat, whose RVAs go by its section table.
    flat: bool,
    /// `SizeOfImage`, or the bytes of a flat mapping.
    size: u64,
    root: GuestPtr<u8>,
    len: u64,
}

/// The RVA and the size of the resource directory in the NT headers at `nt`; 0 and 0 when
/// they have no such entry.
fn resource_directory(nt: GuestPtr<NtHeaders>) -> Result<(u64, u64), NtStatus> {
    let h = headers(nt);
    let format = Format::of(h.magic().infallible()).ok_or(NtStatus::INVALID_IMAGE_FORMAT)?;
    if h.number_of_rva_and_sizes(format).infallible() <= IMAGE_DIRECTORY_ENTRY_RESOURCE {
        return Ok((0, 0));
    }
    let d = h.data_directory(format, IMAGE_DIRECTORY_ENTRY_RESOURCE).infallible();
    Ok((d.virtual_address.into(), d.size.into()))
}

/// The bytes mapped alike from `base`, a view's first page: all of a flat view,
/// whole pages.
fn extent(base: GuestPtr<u8>) -> Option<GuestSlice<u8>> {
    let mut info = MemoryBasicInformation::default();
    let status = stubs::NtQueryVirtualMemory(
        Handle::CURRENT_PROCESS,
        base.cast(),
        0,
        GuestPtr::of(&mut info).cast(),
        size_of::<MemoryBasicInformation>(),
        GuestPtr::null(),
    );
    (status == NtStatus::SUCCESS && info.allocation_base == base.arg() && info.state == MEM_COMMIT)
        .then(|| GuestSlice::new(base, info.region_size as usize))
}

/// Where the bytes of the image `module` are.
fn start_of(module: HModule) -> GuestPtr<u8> {
    crate::image::at(untagged(module), 0)
}

impl Tree {
    /// The tree of a module handle: a loaded image's, or a file's that
    /// `LoadLibraryEx` mapped for its resources (D1119): flat with bit 0
    /// set, as an image with bit 1.
    fn new(module: HModule) -> Result<Tree, NtStatus> {
        let base = start_of(module);
        let kinds = module.wide() & 3; // raw-address: bits of the handle that are none of the address
        if base.is_null() || kinds == 3 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        if is_flat(module) {
            return Tree::flat(extent(base).ok_or(NtStatus::INVALID_PARAMETER)?);
        }
        let nt = RtlImageNtHeader(untagged(module));
        if nt.is_null() {
            return Err(NtStatus::INVALID_IMAGE_FORMAT);
        }
        let size = u64::from(headers(nt).size_of_image().infallible());
        let (rva, len) = resource_directory(nt)?;
        if rva == 0 || len == 0 {
            return Err(NO_DATA);
        }
        let mut tree = Tree { base, nt, flat: false, size, root: base, len };
        tree.root = tree.bytes(rva, len)?.ptr();
        Ok(tree)
    }

    /// The tree of a file mapped flat.
    fn flat(file: GuestSlice<u8>) -> Result<Tree, NtStatus> {
        const BAD: NtStatus = NtStatus::INVALID_IMAGE_FORMAT;
        let (base, len) = (file.ptr(), file.len() as u64);
        let at = base.addr(); // raw-address: pe_core's view has numbers
        if len < size_of::<ImageDosHeader>() as u64
            || ImageHeaders::dos_magic(&GuestImage, at).infallible() != IMAGE_DOS_SIGNATURE
        {
            return Err(BAD);
        }
        let lfanew = u64::from(ImageHeaders::e_lfanew(&GuestImage, at).infallible());
        // The signature, the file header and the optional header's Magic.
        if lfanew > len || len - lfanew < OPTIONAL_HEADER as u64 + 2 {
            return Err(BAD);
        }
        let nt = base.add(lfanew as usize).cast();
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
        let format = Format::of(h.magic().infallible()).ok_or(BAD)?;
        // The directories up to the resource directory's.
        let through_resources =
            format.data_directory() + (IMAGE_DIRECTORY_ENTRY_RESOURCE as usize + 1) * size_of::<ImageDataDirectory>();
        if usize::from(opt_size) < through_resources {
            return Err(BAD);
        }
        let (rva, size) = resource_directory(nt)?;
        if rva == 0 || size == 0 {
            return Err(NO_DATA);
        }
        let mut tree = Tree { base, nt, flat: true, size: len, root: base, len: size };
        tree.root = tree.bytes(rva, size)?.ptr();
        Ok(tree)
    }

    /// The `n` bytes at `rva`.
    fn bytes(&self, rva: u64, n: u64) -> Result<GuestSlice<u8>, NtStatus> {
        let within = |at: u64, size: u64| at <= size && n <= size - at;
        let at = if self.flat {
            let h = headers(self.nt);
            let first = h.section_table(h.size_of_optional_header().infallible());
            let mut sections = (0..u64::from(h.number_of_sections().infallible()).min(96)).map(|i| h.section(first, i));
            sections.find_map(|s| {
                let offset = rva.checked_sub(s.virtual_address().infallible().into())?;
                within(offset, s.size_of_raw_data().infallible().into())
                    .then(|| u64::from(s.pointer_to_raw_data().infallible()) + offset)
            })
        } else {
            Some(rva)
        };
        let at = at.filter(|&at| within(at, self.size)).ok_or(NtStatus::INVALID_IMAGE_FORMAT)?;
        Ok(GuestSlice::new(self.base.add(at as usize), n as usize))
    }

    fn root(&self) -> Directory {
        self.root.cast()
    }

    /// Are the `len` bytes at `p` in the tree?
    fn has<T>(&self, p: GuestPtr<T>, len: u64) -> bool {
        let offset = p.addr().wrapping_sub(self.root.addr()); // raw-address: the program's pointer may be anywhere
        offset <= self.len && len <= self.len - offset
    }

    fn check<T>(&self, p: GuestPtr<T>, len: usize) -> Result<(), NtStatus> {
        if self.has(p, len as u64) { Ok(()) } else { Err(NtStatus::INVALID_IMAGE_FORMAT) }
    }

    /// The entries of `directory`, which follow its header.
    fn entries(&self, directory: Directory) -> Result<impl Iterator<Item = Entry> + use<>, NtStatus> {
        self.check(directory, size_of::<ImageResourceDirectory>())?;
        let count = usize::from(field!(directory, ImageResourceDirectory.number_of_named_entries).read())
            + usize::from(field!(directory, ImageResourceDirectory.number_of_id_entries).read());
        let first: Entry = directory.add(1).cast();
        self.check(first, size_of::<ImageResourceDirectoryEntry>() * count)?;
        Ok((0..count).map(move |i| first.add(i)))
    }

    fn key(&self, e: Entry) -> Result<Key, NtStatus> {
        let key = field!(e, ImageResourceDirectoryEntry.name).read();
        if key & IMAGE_RESOURCE_NAME_IS_STRING == 0 {
            return Ok(Key::Id(key));
        }
        let name: GuestPtr<ImageResourceDirStringU> =
            self.root.add((key & !IMAGE_RESOURCE_NAME_IS_STRING) as usize).cast();
        self.check(name, offset_of!(ImageResourceDirStringU, name_string))?;
        let units = usize::from(field!(name, ImageResourceDirStringU.length).read());
        self.check(field!(name, ImageResourceDirStringU.name_string), 2 * units)?;
        Ok(Key::Name(name))
    }

    /// What `e` leads to, which has to be a `T`.
    fn child<T: Node>(&self, e: Entry) -> Result<GuestPtr<T>, NtStatus> {
        let to = field!(e, ImageResourceDirectoryEntry.offset_to_data).read();
        if (to & IMAGE_RESOURCE_DATA_IS_DIRECTORY != 0) != T::DIRECTORY {
            return Err(NtStatus::INVALID_IMAGE_FORMAT);
        }
        let child = self.root.add((to & !IMAGE_RESOURCE_DATA_IS_DIRECTORY) as usize).cast();
        self.check(child, size_of::<T>())?;
        Ok(child)
    }

    /// The entry of `directory` for `want`, or `missing`.
    fn find(&self, directory: Directory, want: KeyArg, missing: NtStatus) -> Result<Entry, NtStatus> {
        for e in self.entries(directory)? {
            if self.key(e)?.matches(want) {
                return Ok(e);
            }
        }
        Err(missing)
    }

    /// The entry of the directory of languages `directory` for `want`, in
    /// `rtl::mui::order`'s order, and its language.
    fn language(&self, directory: Directory, want: u16) -> Result<(Entry, u16), NtStatus> {
        let of = |l: u16| match self.find(directory, KeyArg::id(l.into()), NO_LANGUAGE) {
            Ok(e) => Some(Ok((e, l))),
            Err(NO_LANGUAGE) => None,
            Err(e) => Some(Err(e)),
        };
        if let Some(found) = of(want) {
            return found;
        }
        let list = crate::uilang::resource_order();
        for step in mui::order(want, list.as_slice()).as_slice().iter().skip(1) {
            let found = match *step {
                Step::Lang(l) => of(l),
                Step::First => self.entries(directory)?.next().map(|e| Ok((e, self.key(e)?.language()))),
            };
            if let Some(found) = found {
                return found;
            }
        }
        Err(NO_LANGUAGE)
    }

    /// The data entry or the directory that `path` leads to, and the language of the
    /// entry, for one that has a language.
    fn lookup<T: Node>(&self, path: Path) -> Result<(GuestPtr<T>, Option<u16>), NtStatus> {
        if path.len() > 3 || path.is_null() && !path.is_empty() || !T::DIRECTORY && path.len() != 3 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let mut directory = self.root();
        for (missing, depth) in [NO_TYPE, NO_NAME, NO_LANGUAGE].into_iter().zip(0..path.len()) {
            let want = path.get(depth);
            let (e, language) = match want.as_id() {
                Some(id) if depth == 2 => self.language(directory, id).map(|(e, l)| (e, Some(l)))?,
                // A name is no LANGID.
                _ => (self.find(directory, want, missing)?, (depth == 2).then_some(0)),
            };
            if depth + 1 == path.len() {
                return Ok((self.child(e)?, language));
            }
            directory = self.child(e)?;
        }
        // No key: the root, of a caller that wants a directory.
        Ok((directory.cast(), None))
    }

    fn data(&self, entry: GuestPtr<ImageResourceDataEntry>) -> Result<GuestSlice<u8>, NtStatus> {
        self.check(entry, size_of::<ImageResourceDataEntry>())?;
        let rva = field!(entry, ImageResourceDataEntry.offset_to_data).read();
        self.bytes(rva.into(), field!(entry, ImageResourceDataEntry.size).read().into())
    }

    /// The data of `ty`, ID 1, in its first language.
    fn first_of(&self, ty: KeyArg) -> Result<GuestSlice<u8>, NtStatus> {
        let names = self.child(self.find(self.root(), ty, NO_TYPE)?)?;
        let languages = self.child(self.find(names, KeyArg::id(1), NO_NAME)?)?;
        let first = self.entries(languages)?.next().ok_or(NO_LANGUAGE)?;
        self.data(self.child(first)?)
    }

    /// The data of type `"MUI"`: the `RT_MUI` configuration.
    fn configuration(&self) -> Result<GuestSlice<u8>, NtStatus> {
        let mut name = [u16::from(b'M'), u16::from(b'U'), u16::from(b'I'), 0];
        self.first_of(KeyArg(GuestPtr::of(&mut name).arg()))
    }

    /// It, borrowed for as long as the tree (D683). A tree's
    /// memory outlives it: a module's image stays loaded while the call
    /// that made the tree runs, and a flat view is unmapped only after its
    /// tree is gone ([`file_is_ln`]).
    fn config(&self) -> Option<Config<'_>> {
        Config::parse(borrowed(self.configuration().ok()?))
    }
}

/// `data` of an image, for as long as the caller has the image.
fn borrowed<'a>(data: GuestSlice<u8>) -> &'a [u8] {
    ptr::bytes(data.ptr().addr(), data.len()) // raw-address: `ptr::bytes` has numbers
}

// ------------------------------------------------------------ files

/// A file mapped flat and read-only, unmapped on drop.
pub(crate) struct View(GuestSlice<u8>);

impl View {
    /// Of the file at the DOS path `path`, or the status of the open or the mapping.
    pub(crate) fn of_path(path: GuestPtr<u16>) -> Result<View, NtStatus> {
        let mut nt = NtPath::of_dos(path)?;
        let (mut attributes, mut iosb) = (nt.attributes(), IoStatusBlock::default());
        let file = OwnedHandle::made(|out| {
            stubs::NtOpenFile(
                out,
                access::FILE_GENERIC_READ,
                GuestPtr::of(&mut attributes),
                GuestPtr::of(&mut iosb),
                share::READ | share::DELETE,
                options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_NON_DIRECTORY_FILE,
            )
        })?;
        View::of_file(file.get())
    }

    pub(crate) fn of_file(file: Handle) -> Result<View, NtStatus> {
        /// `SECTION_QUERY`, `SECTION_MAP_READ`.
        const ACCESS: u32 = 0x1 | 0x4;
        const SEC_COMMIT: u32 = 0x0800_0000;
        const VIEW_UNMAP: u32 = 2;
        let section = OwnedHandle::made(|out| {
            stubs::NtCreateSection(out, ACCESS, GuestPtr::null(), GuestPtr::null(), PAGE_READONLY, SEC_COMMIT, file)
        })?;
        let (mut start, mut size) = (GuestPtr::null(), 0usize);
        let status = stubs::NtMapViewOfSection(
            section.get(),
            Handle::CURRENT_PROCESS,
            GuestPtr::of(&mut start),
            0,
            0,
            GuestPtr::null(),
            GuestPtr::of(&mut size),
            VIEW_UNMAP,
            0,
            PAGE_READONLY,
        );
        match status {
            NtStatus::SUCCESS => Ok(View(GuestSlice::new(start.cast(), size))),
            status => Err(status),
        }
    }

    /// Its bytes: whole pages, those behind the end of the file 0.
    pub(crate) fn bytes(&self) -> GuestSlice<u8> {
        self.0
    }

    /// The image that it may be.
    pub(crate) fn module(&self) -> HModule {
        HModule::from_wide(self.0.ptr().addr()) // raw-address: a module's handle is its address
    }
}

impl Drop for View {
    fn drop(&mut self) {
        stubs::NtUnmapViewOfSection(Handle::CURRENT_PROCESS, self.0.ptr().cast());
    }
}

// ------------------------------------------------------------ satellites

/// What was found out about a language of a module.
struct Satellite {
    module: HModule,
    language: u16,
    /// `None`: there is no such file, which is remembered.
    view: Option<View>,
    /// The lookups that read the view now. This and the next field are changed under the
    /// list's lock alone.
    readers: AtomicU32,
    /// No lookup finds it any more, and the last of the readers unmaps it.
    forgotten: AtomicBool,
}

static SATELLITES: SharedList<Satellite> = SharedList::new();

/// A satellite's view for one lookup, during which it stays mapped.
struct Lent {
    cookie: u64,
    view: GuestSlice<u8>,
}

impl Satellite {
    fn lend(&self, cookie: u64) -> Option<Lent> {
        let view = self.view.as_ref()?.bytes();
        self.readers.fetch_add(1, Ordering::Relaxed);
        Some(Lent { cookie, view })
    }

    /// Can it go now?
    fn is_done(&self) -> bool {
        self.forgotten.load(Ordering::Relaxed) && self.readers.load(Ordering::Relaxed) == 0
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        // What is taken out is unmapped here, without the list's lock.
        drop(SATELLITES.take(|cookie, s| {
            cookie == self.cookie && {
                s.readers.fetch_sub(1, Ordering::Relaxed);
                s.is_done()
            }
        }));
    }
}

/// Map `module`'s satellite for `language`.
fn map_satellite(module: HModule, language: u16) -> Result<View, NtStatus> {
    let language = uilang::by_id(language).ok_or(MUI_FILE_NOT_FOUND)?;
    let e = module_entry(module).ok_or(MUI_FILE_NOT_FOUND)?;
    let name = counted(field!(e, LdrDataTableEntry.full_dll_name).read());
    let mut path = [0u16; 520];
    let path = path.get_mut(..name.len()).ok_or(MUI_FILE_NOT_FOUND)?;
    name.read_into(path);
    let mut out = [0u16; 600];
    let n = mui::satellite_path(path, language.name, &mut out[..599]).ok_or(MUI_FILE_NOT_FOUND)?;
    out[n] = 0;
    let view = View::of_path(GuestPtr::from(BuffPtr::of(&out)))?;
    if Tree::flat(view.bytes()).is_err() {
        return Err(MUI_INVALID_FILE);
    }
    Ok(view)
}

/// `module`'s satellite for `language`, or why there is none and
/// whether this call tried it first (`false`: remembered from before).
fn satellite(module: HModule, language: u16) -> Result<Lent, (NtStatus, bool)> {
    let known = || {
        SATELLITES.find(|cookie, s| {
            let is = s.module == module && s.language == language && !s.forgotten.load(Ordering::Relaxed);
            is.then(|| s.lend(cookie))
        })
    };
    let mut own = None;
    loop {
        if let Some(known) = known() {
            let lent = known.ok_or((MUI_FILE_NOT_LOADED, false))?;
            // Another thread's was first: it is everybody's, and this one's goes.
            if let Some(own) = own.filter(|own| *own != lent.cookie) {
                drop(SATELLITES.take(|cookie, s| cookie == own && s.readers.load(Ordering::Relaxed) == 0));
            }
            return Ok(lent);
        }
        let mapped = map_satellite(module, language);
        let missing = mapped.as_ref().err().copied();
        own = SATELLITES.add(Satellite {
            module,
            language,
            view: mapped.ok(),
            readers: AtomicU32::new(0),
            forgotten: AtomicBool::new(false),
        });
        if let Some(status) = missing {
            return Err((status, true));
        }
        if own.is_none() {
            return Err((NtStatus::NO_MEMORY, false));
        }
    }
}

/// Forget the satellites of `module`, or of every one; whether there was any.
fn forget(module: Option<HModule>) -> bool {
    let mut any = false;
    // Those that a lookup reads stay in the list until it is done.
    while SATELLITES
        .take(|_, s| {
            module.is_none_or(|module| s.module == module) && {
                any |= !s.forgotten.swap(true, Ordering::Relaxed);
                s.is_done()
            }
        })
        .is_some()
    {}
    any
}

/// `module` is being unloaded, and what comes to its place starts afresh (r2
/// `cached-default`).
pub(crate) fn module_goes(module: HModule) {
    forget(Some(module));
}

/// The satellite of `module` that holds `p`.
fn satellite_with<T>(module: HModule, p: GuestPtr<T>) -> Option<Lent> {
    let holds = |view: &View| p.addr().checked_sub(view.0.ptr().addr()).is_some_and(|at| at < view.0.len() as u64); // raw-address: the program's pointer may be anywhere
    SATELLITES
        .find(|cookie, s| (s.module == module && s.view.as_ref().is_some_and(holds)).then(|| s.lend(cookie)))
        .flatten()
}

// ------------------------------------------------------------ lookups

/// A lookup's result: the data entry or the directory, its language if it is at that level,
/// and the satellite it is in with the satellite's language.
struct Found<T> {
    at: GuestPtr<T>,
    language: Option<u16>,
    satellite: Option<(Lent, u16)>,
}

impl<T> Found<T> {
    /// The language a culture output names: the resource's, or for a
    /// directory the satellite's (none for the module's own).
    fn culture(&self) -> u16 {
        self.language.or(self.satellite.as_ref().map(|s| s.1)).unwrap_or(0)
    }
}

impl Found<ImageResourceDataEntry> {
    fn data(&self, module: HModule) -> Result<GuestSlice<u8>, NtStatus> {
        match &self.satellite {
            Some((lent, _)) => Tree::flat(lent.view)?.data(self.at),
            None => Tree::new(module)?.data(self.at),
        }
    }
}

/// The resource or directory at `path` of `module`, through its
/// satellites when its configuration keeps that type there.
fn find_mui<T: Node>(module: HModule, path: Path) -> Result<Found<T>, NtStatus> {
    let tree = Tree::new(module)?;
    let asked = !path.is_null() && !path.is_empty();
    if asked && let Some(config) = tree.config().filter(Config::is_ln) {
        let mut name = [0u16; 128];
        if let Some(ty) = type_key(path.get(0), &mut name)
            && config.is_mui_type(ty)
        {
            let want = if path.len() == 3 { path.get(2).as_id().unwrap_or(0) } else { 0 };
            let main = config.is_main_type(ty);
            if !(main && mui::is_neutral(want)) {
                let list = crate::uilang::resource_order();
                let mut first = None;
                for &l in mui::satellite_languages(want, list.as_slice()).as_slice() {
                    let missing = match satellite(module, l) {
                        Ok(lent) => {
                            // The program's keys may be in bad memory.
                            let (lent, found) =
                                ptr::keeping(lent, |lent| Tree::flat(lent.view).and_then(|tree| tree.lookup(path)));
                            match found {
                                Ok((at, language)) => return Ok(Found { at, language, satellite: Some((lent, l)) }),
                                Err(status) => status,
                            }
                        }
                        Err((status, true)) if status != MUI_INVALID_FILE => MUI_FILE_NOT_FOUND,
                        Err((status, _)) => status,
                    };
                    first.get_or_insert(missing);
                }
                if !main {
                    return Err(first.unwrap_or(MUI_FILE_NOT_FOUND));
                }
            }
        }
    }
    let (at, language) = tree.lookup(path)?;
    Ok(Found { at, language, satellite: None })
}

/// [`find_mui`] for the functions that Windows answers `STATUS_RESOURCE_DATA_NOT_FOUND` in
/// if the module is none (run A35).
fn find_in<T: Node>(module: HModule, path: Path) -> Result<Found<T>, NtStatus> {
    if RtlImageNtHeader(untagged(module)).is_null() {
        return Err(NO_DATA);
    }
    find_mui(module, path)
}

/// The level counts the keys: 3 for data, up to 2 for a directory, for there is none below
/// a language (run A35).
fn find<T: Node>(module: HModule, info: GuestPtr<LdrResourceInfo>, level: u32, out: GuestPtr<GuestPtr<T>>) -> NtStatus {
    if level > 3 || !T::DIRECTORY && level != 3 {
        return NtStatus::INVALID_PARAMETER_3;
    }
    if info.is_null() && level != 0 {
        return NtStatus::ACCESS_VIOLATION;
    }
    if T::DIRECTORY && level == 3 {
        // Below a language there is no directory, whatever the place is (runs A36 and A37).
        return find_in::<T>(module, path_of(info, 2)).err().unwrap_or(NO_LANGUAGE);
    }
    if out.is_null() {
        return NtStatus::ACCESS_VIOLATION;
    }
    status(find_in::<T>(module, path_of(info, level)).map(|found| found.at).map(|at| out.write(at)))
}

/// `NTSTATUS LdrFindResource_U(PVOID DllHandle, PLDR_RESOURCE_INFO ResourceInfo,
/// ULONG Level, PIMAGE_RESOURCE_DATA_ENTRY *ResourceDataEntry)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindResource_U(
    module: HModule,
    info: GuestPtr<LdrResourceInfo>,
    level: u32,
    out: GuestPtr<GuestPtr<ImageResourceDataEntry>>,
) -> NtStatus {
    find(module, info, level, out)
}

/// `NTSTATUS LdrFindResourceDirectory_U(PVOID DllHandle, PLDR_RESOURCE_INFO ResourceInfo,
/// ULONG Level, PIMAGE_RESOURCE_DIRECTORY *ResourceDirectory)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindResourceDirectory_U(
    module: HModule,
    info: GuestPtr<LdrResourceInfo>,
    level: u32,
    out: GuestPtr<Directory>,
) -> NtStatus {
    find(module, info, level, out)
}

/// `NTSTATUS LdrFindResourceEx_U(ULONG Flags, PVOID DllHandle, PLDR_RESOURCE_INFO
/// ResourceInfo, ULONG Level, PIMAGE_RESOURCE_DATA_ENTRY *ResourceDataEntry)`: what the
/// flags mean is not known.
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindResourceEx_U(
    flags: u32,
    module: HModule,
    info: GuestPtr<LdrResourceInfo>,
    level: u32,
    out: GuestPtr<GuestPtr<ImageResourceDataEntry>>,
) -> NtStatus {
    if flags != 0 {
        return NtStatus::NOT_SUPPORTED;
    }
    find(module, info, level, out)
}

/// The data of `entry`: in `module`'s own tree, or in the satellite of
/// `module` that holds it.
fn access(module: HModule, entry: GuestPtr<ImageResourceDataEntry>) -> Result<GuestSlice<u8>, NtStatus> {
    if entry.is_null() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let tree = Tree::new(module)?;
    if !tree.has(entry, 1)
        && let Some(lent) = satellite_with(module, entry)
    {
        return Tree::flat(lent.view)?.data(entry);
    }
    tree.data(entry)
}

/// `NTSTATUS LdrAccessResource(PVOID DllHandle, PIMAGE_RESOURCE_DATA_ENTRY
/// ResourceDataEntry, PVOID *ResourceBuffer, PULONG ResourceLength)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrAccessResource(
    module: HModule,
    entry: GuestPtr<ImageResourceDataEntry>,
    out: GuestPtr<GuestPtr<u8>>,
    size: GuestPtr<u32>,
) -> NtStatus {
    status(access(module, entry).map(|data| {
        if !out.is_null() {
            out.write(data.ptr());
        }
        if !size.is_null() {
            size.write(data.len() as u32);
        }
    }))
}

/// `NTSTATUS LdrEnumResources(PVOID DllHandle, PLDR_RESOURCE_INFO
/// ResourceInfo, ULONG Level, PULONG ResourceCount, PLDR_ENUM_RESOURCE_ENTRY
/// Resources)` (phnt): each resource under the first `Level` keys, as an
/// [`LdrEnumResourceEntry`]. Named keys point to the tree's counted UTF-16. The count is 0
/// until all are told (run A35).
#[unsafe(no_mangle)]
pub extern "system" fn LdrEnumResources(
    module: HModule,
    info: GuestPtr<LdrResourceInfo>,
    level: u32,
    count: GuestPtr<u32>,
    out: GuestPtr<LdrEnumResourceEntry>,
) -> NtStatus {
    if level > 3 || (level != 0 && info.is_null()) {
        return NtStatus::INVALID_PARAMETER;
    }
    let room = if out.is_null() { 0 } else { count.read_once() };
    count.write(0);
    let mut told = 0u32;
    let done = Tree::new(module).and_then(|tree| {
        each(&tree, path_of(info, level), |entry| {
            if told < room {
                out.add(told as usize).write(entry);
            }
            told = told.checked_add(1).ok_or(NtStatus::INVALID_IMAGE_FORMAT)?;
            Ok(())
        })
    });
    count.write(told);
    match done {
        Ok(()) if told > room => NtStatus::INFO_LENGTH_MISMATCH,
        done => status(done),
    }
}

/// Call `f` with each resource of `tree` under `path`.
fn each(
    tree: &Tree,
    path: Path,
    mut f: impl FnMut(LdrEnumResourceEntry) -> Result<(), NtStatus>,
) -> Result<(), NtStatus> {
    let is_asked = |key: Key, depth: usize| depth >= path.len() || key.matches(path.get(depth));
    for e in tree.entries(tree.root())? {
        let ty = tree.key(e)?;
        if !is_asked(ty, 0) {
            continue;
        }
        for e in tree.entries(tree.child(e)?)? {
            let name = tree.key(e)?;
            if !is_asked(name, 1) {
                continue;
            }
            for e in tree.entries(tree.child(e)?)? {
                let language = tree.key(e)?;
                if !is_asked(language, 2) {
                    continue;
                }
                let data = tree.data(tree.child(e)?)?;
                // The structure has no padding, and its `Reserved` is 0.
                f(LdrEnumResourceEntry {
                    path: [ty, name, language].map(Key::number),
                    data: data.ptr().arg(),
                    size: data.len() as u32,
                    reserved: 0,
                })?;
            }
        }
    }
    Ok(())
}

/// What `f` makes of the data of `ty`, `name` in `language` and of the culture it was found
/// in. A satellite that has it stays mapped meanwhile.
fn with_data<R>(
    module: HModule,
    path: [KeyArg; 3],
    f: impl FnOnce(GuestSlice<u8>, u16) -> Result<R, NtStatus>,
) -> Result<R, NtStatus> {
    let mut path = path;
    let found = find_in::<ImageResourceDataEntry>(module, GuestSlice::from(GuestPtr::of(&mut path)))?;
    f(found.data(module)?, found.culture())
}

/// `NTSTATUS RtlFindMessage(PVOID DllHandle, ULONG MessageTableId, ULONG
/// MessageLanguageId, ULONG MessageId, PMESSAGE_RESOURCE_ENTRY *MessageEntry)`: a
/// `MESSAGE_RESOURCE_DATA` lookup (D181). The resource name is 1. The
/// entry with its length and flags, not a converted or terminated text.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindMessage(
    module: HModule,
    table: u32,
    language: u32,
    id: u32,
    out: GuestPtr<GuestPtr<u8>>,
) -> NtStatus {
    let entry =
        with_data(
            module,
            [KeyArg::id(table), KeyArg::id(1), KeyArg::id(language)],
            |data, _| match message_table::find(borrowed(data), id) {
                Ok(at) => Ok(data.ptr().add(at)),
                Err(message_table::Error::Malformed) => Err(NtStatus::INVALID_IMAGE_FORMAT),
                Err(message_table::Error::NotFound) => Err(MESSAGE_NOT_FOUND),
            },
        );
    status(entry.map(|entry| out.write(entry)))
}

/// A name of a language and its length for a program: where the name goes, and where the
/// room for it is, in units, and then its length with the NUL. Either may be NULL.
#[derive(Clone, Copy)]
struct Culture {
    name: GuestPtr<u16>,
    len: GuestPtr<u32>,
}

impl Culture {
    /// Write `language`'s name, "" for 0 or a LANGID without one:
    /// `STATUS_BUFFER_TOO_SMALL` when there is no room for it (run A35).
    fn put(self, language: u16) -> Result<(), NtStatus> {
        let name = if language == 0 { "" } else { uilang::by_id(language).map_or("", |l| l.name) };
        let need = name.len() as u32 + 1;
        if !self.name.is_null() {
            if !self.len.is_null() && self.len.read() < need {
                self.len.write(need);
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            name.encode_utf16().chain([0]).enumerate().for_each(|(i, u)| self.name.add(i).write(u));
        }
        if !self.len.is_null() {
            self.len.write(need);
        }
        Ok(())
    }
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
/// failure. A name that is no language's and flags but 1 are
/// `STATUS_INVALID_PARAMETER` (run A35); what flag 1 asks for is not known.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlLoadString(
    module: HModule,
    id: u32,
    language: GuestPtr<u16>,
    flags: u32,
    string: GuestPtr<GuestPtr<u16>>,
    length: GuestPtr<u16>,
    language_name: GuestPtr<u16>,
    language_length: GuestPtr<u32>,
) -> NtStatus {
    const KNOWN: u32 = 1;
    if string.is_null() || flags & !KNOWN != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    let language = if language.is_null() {
        0
    } else {
        let mut units = [0u16; 86];
        let mut n = 0;
        while let Some(unit) = units.get_mut(n) {
            *unit = language.add(n).read();
            if *unit == 0 {
                break;
            }
            n += 1;
        }
        match uilang::by_name(&units[..n]) {
            Some(l) => l.id,
            None => return NtStatus::INVALID_PARAMETER,
        }
    };
    let path = [STRING, KeyArg::id(id / 16 + 1), KeyArg::id(language.into())];
    let text = with_data(module, path, |block, culture| Ok((text_of(block, id as usize % 16)?, culture)));
    status(text.and_then(|(text, culture)| {
        Culture { name: language_name, len: language_length }.put(culture)?;
        string.write(text.ptr());
        if !length.is_null() {
            length.write(text.len() as u16);
        }
        Ok(())
    }))
}

/// String `n` of the 16 of `block`, each a count and as many units.
fn text_of(block: GuestSlice<u8>, n: usize) -> Result<GuestSlice<u16>, NtStatus> {
    let mut left = GuestSlice::<u16>::new(block.ptr().cast(), block.len() / 2);
    for i in 0.. {
        let behind = left.len().checked_sub(1).ok_or(NtStatus::INVALID_IMAGE_FORMAT)?;
        let len = usize::from(left.get(0));
        let more = behind.checked_sub(len).ok_or(NtStatus::INVALID_IMAGE_FORMAT)?;
        let text = GuestSlice::new(left.ptr().add(1), len);
        if i == n {
            return Ok(text);
        }
        left = GuestSlice::new(text.ptr().add(len), more);
    }
    Err(NO_NAME)
}

/// `dwFileVersionMS` and `dwFileVersionLS` of `module`'s version resource; 0 without one.
pub(crate) fn file_version(module: HModule) -> [u32; 2] {
    /// The `VS_FIXEDFILEINFO` of a `VS_VERSIONINFO`, behind its header and its key, as 32-bit
    /// words, and where the version is in it.
    const FIXED: usize = 40 / 4;
    const SIGNATURE: u32 = 0xFEEF_04BD;
    const FILE_VERSION: usize = FIXED + 2;
    let Ok(data) = Tree::new(module).and_then(|tree| tree.first_of(VERSION)) else { return [0; 2] };
    let words = GuestSlice::<u32>::new(data.ptr().cast(), data.len() / 4);
    if words.len() <= FILE_VERSION + 1 || words.get(FIXED) != SIGNATURE {
        return [0; 2];
    }
    [words.get(FILE_VERSION), words.get(FILE_VERSION + 1)]
}

// ------------------------------------------------------------ LdrRes*

/// Look up `path` of `module` for the `LdrRes*` helpers.
fn res_lookup<T: Node>(module: HModule, path: Path, flags: u32) -> Result<Found<T>, NtStatus> {
    /// The flag that reads the handle as a file mapped flat
    /// (r2 `ldrres-gen-*-find-0x200`: the generated image read flat has no
    /// tree where its file had one, `STATUS_RESOURCE_TYPE_NOT_FOUND`), and the
    /// first flag refused (`find-0x400`: `STATUS_INVALID_PARAMETER`).
    const FLAT: u32 = 0x200;
    const INVALID: u32 = 0x400;
    if flags >= INVALID {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if flags & FLAT == 0 {
        return find_mui(module, path);
    }
    let nt = RtlImageNtHeader(untagged(module));
    if nt.is_null() {
        return Err(NtStatus::INVALID_IMAGE_FORMAT);
    }
    let size = headers(nt).size_of_image().infallible();
    let (at, language) = Tree::flat(GuestSlice::new(start_of(module), size as usize))?.lookup(path)?;
    Ok(Found { at, language, satellite: None })
}

/// Write a found resource's outputs: its data and length, and its culture. The satellite
/// it is in is given back before.
fn put_found(
    module: HModule,
    found: Result<Found<ImageResourceDataEntry>, NtStatus>,
    buffer: GuestPtr<GuestPtr<u8>>,
    length: GuestPtr<usize>,
    culture: Culture,
) -> NtStatus {
    let found = found.and_then(|found| Ok((found.data(module)?, found.culture())));
    status(found.and_then(|(data, language)| {
        culture.put(language)?;
        if !buffer.is_null() {
            buffer.write(data.ptr());
        }
        if !length.is_null() {
            length.write(data.len());
        }
        Ok(())
    }))
}

/// The same for a directory, whose length nobody is told (r2 `search-2-0x2`).
fn put_directory(
    found: Result<Found<ImageResourceDirectory>, NtStatus>,
    out: GuestPtr<Directory>,
    culture: Culture,
) -> NtStatus {
    let found = found.map(|found| (found.at, found.culture()));
    status(found.and_then(|(directory, language)| {
        culture.put(language)?;
        if !out.is_null() {
            out.write(directory);
        }
        Ok(())
    }))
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
    module: HModule,
    ty: KeyArg,
    name: KeyArg,
    language: KeyArg,
    buffer: GuestPtr<GuestPtr<u8>>,
    length: GuestPtr<usize>,
    culture_name: GuestPtr<u16>,
    culture_length: GuestPtr<u32>,
    flags: u32,
) -> NtStatus {
    let mut path = [ty, name, language];
    let found = res_lookup(module, GuestSlice::from(GuestPtr::of(&mut path)), flags);
    put_found(module, found, buffer, length, Culture { name: culture_name, len: culture_length })
}

/// `NTSTATUS LdrResSearchResource(PVOID DllHandle, PULONG_PTR
/// ResourcePath, ULONG ResourcePathCount, ULONG Flags, PVOID
/// *ResourceBuffer, PSIZE_T ResourceLength, PWSTR CultureName, PULONG
/// CultureNameLength)` (phnt): with flag 2 the directory at the path's
/// `Count` levels, else the resource at three.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LdrResSearchResource(
    module: HModule,
    path: GuestPtr<KeyArg>,
    count: u32,
    flags: u32,
    buffer: GuestPtr<GuestPtr<u8>>,
    length: GuestPtr<usize>,
    culture_name: GuestPtr<u16>,
    culture_length: GuestPtr<u32>,
) -> NtStatus {
    const DIRECTORY: u32 = 2;
    let path = GuestSlice::new(path, count as usize);
    let culture = Culture { name: culture_name, len: culture_length };
    if flags & DIRECTORY != 0 {
        return put_directory(res_lookup(module, path, flags & !DIRECTORY), buffer.cast(), culture);
    }
    if count != 3 {
        return NtStatus::INVALID_PARAMETER;
    }
    put_found(module, res_lookup(module, path, flags), buffer, length, culture)
}

/// `NTSTATUS LdrResFindResourceDirectory(PVOID DllHandle, PCWSTR Type,
/// PCWSTR Name, PIMAGE_RESOURCE_DIRECTORY *ResourceDirectory, PVOID
/// CultureName, PULONG CultureNameLength, ULONG Flags)` (phnt): the
/// directory of the name's languages (r2 `ldrres-gen-*-dir`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrResFindResourceDirectory(
    module: HModule,
    ty: KeyArg,
    name: KeyArg,
    out: GuestPtr<Directory>,
    culture_name: GuestPtr<u16>,
    culture_length: GuestPtr<u32>,
    flags: u32,
) -> NtStatus {
    let mut path = [ty, name];
    let found = res_lookup(module, GuestSlice::from(GuestPtr::of(&mut path)), flags);
    put_directory(found, out, Culture { name: culture_name, len: culture_length })
}

/// `NTSTATUS LdrResRelease(PVOID DllHandle, PCWSTR CultureNameOrId, ULONG
/// Flags)` (phnt): nothing to release; success (r2 `ldrres-gen-release-*`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrResRelease(_module: HModule, _culture: KeyArg, _flags: u32) -> NtStatus {
    NtStatus::SUCCESS
}

/// `NTSTATUS LdrResGetRCConfig(PVOID DllHandle, SIZE_T Length,
/// PMUI_RC_CONFIG *Config, ULONG Flags, BOOLEAN AlternateResource)`
/// (phnt): a pointer to the module's `RT_MUI` data. A nonzero `Length`
/// without `AlternateResource` reads the handle as a file of `Length`
/// bytes mapped flat (r2 `rcconfig-1024-noalt`: the loaded image read so
/// is `STATUS_INVALID_IMAGE_FORMAT`); `AlternateResource` reads the module
/// itself, as 0 does (`rcconfig-*-alt`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrResGetRCConfig(
    module: HModule,
    length: usize,
    config: GuestPtr<GuestPtr<u8>>,
    _flags: u32,
    alternate: u8,
) -> NtStatus {
    let tree = match start_of(module) {
        _ if length == 0 || alternate != 0 => Tree::new(module),
        base if base.is_null() => Err(NtStatus::INVALID_PARAMETER),
        base => Tree::flat(GuestSlice::new(base, length)),
    };
    status(tree.and_then(|tree| tree.configuration()).map(|data| {
        if !config.is_null() {
            config.write(data.ptr());
        }
    }))
}

/// `VOID LdrpResGetMappingSize(PVOID BaseAddress, PSIZE_T Size, ULONG
/// Flags, BOOLEAN GetFileSizeFromLoadAsDataTable)` (phnt): an image's
/// SizeOfImage (r2 `ldrres-gen-mapsize-*`: `eq-image=yes`); a data file's
/// view (D1119, inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LdrpResGetMappingSize(module: HModule, size: GuestPtr<usize>, _flags: u32, _from_table: u8) {
    if size.is_null() {
        return;
    }
    let nt = RtlImageNtHeader(untagged(module));
    size.write(if is_flat(module) {
        extent(start_of(module)).map_or(0, GuestSlice::len)
    } else if nt.is_null() {
        0
    } else {
        headers(nt).size_of_image().infallible() as usize
    });
}

/// `NTSTATUS LdrpResGetResourceDirectory(PVOID DllHandle, SIZE_T Size,
/// ULONG Flags, PIMAGE_RESOURCE_DIRECTORY *ResourceDirectory,
/// PIMAGE_NT_HEADERS *OutHeaders)` (phnt): the image's resource directory
/// and NT headers (r2 `ldrres-gen-resdir`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrpResGetResourceDirectory(
    module: HModule,
    _size: usize,
    _flags: u32,
    directory: GuestPtr<Directory>,
    headers: GuestPtr<GuestPtr<NtHeaders>>,
) -> NtStatus {
    status(Tree::new(module).map(|tree| {
        if !directory.is_null() {
            directory.write(tree.root());
        }
        if !headers.is_null() {
            headers.write(tree.nt);
        }
    }))
}

/// Load `module`'s satellite for the first of `languages` that has one.
fn load_alternate(module: HModule, languages: &[u16], base: GuestPtr<GuestPtr<u8>>, size: GuestPtr<usize>) -> NtStatus {
    let mui = Tree::new(module).is_ok_and(|t| t.config().is_some());
    let mut first = None;
    for &l in languages {
        match satellite(module, l).map(|lent| lent.view) {
            Ok(view) => {
                if !base.is_null() {
                    base.write(view.ptr());
                }
                if !size.is_null() {
                    size.write(view.len());
                }
                return NtStatus::SUCCESS;
            }
            Err((status, true)) if mui && status != MUI_INVALID_FILE => first.get_or_insert(MUI_FILE_NOT_FOUND),
            Err((status, _)) => first.get_or_insert(status),
        };
    }
    if !base.is_null() {
        base.write(GuestPtr::null());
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
pub extern "system" fn LdrLoadAlternateResourceModule(
    module: HModule,
    base: GuestPtr<GuestPtr<u8>>,
    size: GuestPtr<usize>,
    _flags: u32,
) -> NtStatus {
    load_alternate(module, crate::uilang::resource_order().as_slice(), base, size)
}

/// `NTSTATUS LdrLoadAlternateResourceModuleEx(PVOID DllHandle, LANGID
/// LanguageId, PVOID *BaseAddress, SIZE_T *Size, ULONG Flags)` (phnt): the
/// satellite of `LanguageId`; 0 is `STATUS_INVALID_PARAMETER`, nothing
/// written (r2 `loadalt-0000`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrLoadAlternateResourceModuleEx(
    module: HModule,
    language: u16,
    base: GuestPtr<GuestPtr<u8>>,
    size: GuestPtr<usize>,
    _flags: u32,
) -> NtStatus {
    if language == 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    load_alternate(module, &[language], base, size)
}

/// `BOOLEAN LdrUnloadAlternateResourceModule(PVOID DllHandle)` (phnt):
/// forget `module`'s satellites; TRUE (r2 `unloadalt ret=0x1`, with or
/// without one).
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnloadAlternateResourceModule(module: HModule) -> u8 {
    forget(Some(module));
    1
}

/// `BOOLEAN LdrUnloadAlternateResourceModuleEx(PVOID DllHandle, ULONG
/// Flags)` (phnt): forget `module`'s satellites; whether there were any
/// (r2 `unloadalt-ex ret=0x0` after the plain unload).
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnloadAlternateResourceModuleEx(module: HModule, _flags: u32) -> u8 {
    forget(Some(module)).into()
}

/// `BOOLEAN LdrFlushAlternateResourceModules(VOID)` (phnt): forget every
/// satellite; TRUE (r2 `flushalt ret=0x1`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrFlushAlternateResourceModules() -> u8 {
    forget(None);
    1
}

// ------------------------------------------------------------ RtlGetFileMUIPath (D671)

/// Is there a file (not a directory) at the NUL-terminated DOS path `path`?
fn file_exists(path: GuestPtr<u16>) -> bool {
    let Ok(mut nt) = NtPath::of_dos(path) else { return false };
    let mut attributes = nt.attributes();
    /// `FILE_ATTRIBUTE_DIRECTORY`.
    const DIRECTORY: u32 = 0x10;
    let mut info = FileBasicInformation::default();
    let status = stubs::NtQueryAttributesFile(GuestPtr::of(&mut attributes), GuestPtr::of(&mut info));
    status == NtStatus::SUCCESS && info.file_attributes & DIRECTORY == 0
}

/// Is the file at `path`, mapped flat, language neutral by its `RT_MUI`
/// configuration? A file that cannot be mapped or parsed is not.
fn file_is_ln(path: GuestPtr<u16>) -> bool {
    let Ok(view) = View::of_path(path) else { return false };
    Tree::flat(view.bytes()).is_ok_and(|t| t.config().is_some_and(|c| c.is_ln()))
}

/// The languages of a list `RtlGet*PreferredUILanguages` writes in the ID
/// form.
fn id_list(get: impl FnOnce(GuestPtr<u32>, GuestPtr<u16>, GuestPtr<u32>) -> NtStatus) -> uilang::Ids {
    let mut buf = [0u16; uilang::MULTI_MAX];
    let (mut num, mut len) = (0u32, buf.len() as u32);
    let mut out = uilang::Ids::new();
    let text = GuestPtr::of(&mut buf).cast();
    if get(GuestPtr::of(&mut num), text, GuestPtr::of(&mut len)) != NtStatus::SUCCESS {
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
        mui::PathSource::Preferred => {
            id_list(|n, b, l| crate::uilang::RtlGetThreadPreferredUILanguages(mui::MUI_LANGUAGE_ID, n, b, l))
        }
        mui::PathSource::Installed => id_list(|n, b, l| {
            crate::uilang::RtlGetSystemPreferredUILanguages(mui::MUI_LANGUAGE_ID, GuestPtr::null(), n, b, l)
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
    path: GuestPtr<u16>,
    language: GuestPtr<u16>,
    language_room: GuestPtr<u32>,
    out: GuestPtr<u16>,
    room: GuestPtr<u32>,
    enumerator: GuestPtr<u64>,
) -> NtStatus {
    if mui::path_flags_invalid(flags) || path.is_null() || room.is_null() || enumerator.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let start = mui::enumerator::start(enumerator.read());
    let end = |at: usize| {
        enumerator.write(mui::enumerator::next(at));
        NtStatus::NO_MORE_FILES
    };
    let mut copy = [0u16; 520];
    let mut n = 0;
    loop {
        let Some(unit) = copy.get_mut(n) else { return end(start) };
        *unit = path.add(n).read();
        if *unit == 0 {
            break;
        }
        n += 1;
    }
    let mut langs = [0u16; 128];
    // The copy, for the program may change its own.
    let neutral = file_is_ln(GuestPtr::from(BuffPtr::of(&copy)));
    let count = if neutral { path_languages(mui::path_source(flags), &mut langs) } else { 0 };
    let mut sat = [0u16; 600];
    for (i, &id) in langs[..count].iter().enumerate().skip(start) {
        let Some(l) = uilang::by_id(id) else { continue };
        let Some(k) = mui::satellite_path(&copy[..n], l.name, &mut sat[..599]) else { continue };
        sat[k] = 0;
        if !file_exists(GuestPtr::from(BuffPtr::of(&sat))) {
            continue;
        }
        if !language.is_null() && !language_room.is_null() {
            let mut one = [0u16; 16];
            let form = if flags & mui::MUI_LANGUAGE_ID != 0 { uilang::Form::Id } else { uilang::Form::Name };
            let m = uilang::write_one(id, form, &mut one);
            if language_room.read() > m as u32 {
                GuestSlice::new(language, m).copy_from(&one[..m]);
                language.add(m).write(0);
            }
        }
        let need = k as u32 + 1;
        if out.is_null() || room.read() < need {
            room.write(need);
            return NtStatus::SUCCESS;
        }
        GuestSlice::new(out, k + 1).copy_from(&sat[..=k]);
        enumerator.write(mui::enumerator::next(i + 1));
        return NtStatus::SUCCESS;
    }
    end(count.max(start))
}
