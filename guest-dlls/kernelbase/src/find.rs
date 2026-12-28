//! `FindFirstFile` and friends over `NtQueryDirectoryFile`, `FindFirstStreamW` and
//! `FindNextStreamW` over `FileStreamInformation`, and `FindFirstFileNameW` and
//! `FindNextFileNameW` over minwine's list of a file's names (D1304, D1444).
//!
//! The expression is translated as Windows does: `*.*` is `*`; `?` is
//! `DOS_QM`; `*` before a `.` is `DOS_STAR`; a `.` before `?`, `*` or the
//! end is `DOS_DOT`.
//!
//! The three kinds of search are in one table, as `FindClose` ends any of them. A
//! call takes its search out of the table while it works with it; another thread's
//! call for the same search waits, so each entry is told once. What is found is a
//! copy, which goes to the program when the search is back in the table.

use nt_types::NtStatus;
use nt_types::abi::{
    FileBothDirInformation, FileDirectoryInformation, FileFullDirInformation, FileStreamInformation, FileTime,
    IoStatusBlock, Win32FindStreamData,
};
use nt_types::file::{access as acc, attribute, fsctl, info_class as ic, options as opt};

use guest_common::field;
use guest_slots::{Gone, Lent, Slots};

use crate::answer::*;
use crate::handle::Handle;
use crate::imports::{HeapBlock, HeapImports};
use crate::io::Control;
use crate::nt::{self, IoContext, Standard, Timeout, imports as ntdll};
use crate::owned::File;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::*;

guest_common::handle_types! {
    /// What `FindClose` ends.
    SearchHandle;
}

impl SearchHandle {
    /// `INVALID_HANDLE_VALUE`.
    pub const INVALID: SearchHandle = SearchHandle::from_wide(u64::MAX);
}

/// A search, by what it finds.
enum Search {
    Files(Files),
    /// A DOS device, which is all that its search finds.
    Device,
    Streams(Streams),
    Names(Names),
}

type Searches = Slots<Search, SearchHandle, HeapImports>;
static SEARCHES: Searches = Slots::new(Searches::MANY);

/// Keep `search` for the program, until `FindClose`.
fn keep(search: Search) -> R<SearchHandle> {
    SEARCHES.insert(search).map_err(|_| Win32::NOT_ENOUGH_MEMORY)
}

/// Take the search `h` out of the table, after another thread that has it.
fn lend(h: SearchHandle) -> R<Lent<'static, Search, SearchHandle, HeapImports>> {
    // Mostly the other thread only copies an entry; a directory may take longer.
    let mut tries = 0;
    loop {
        match SEARCHES.lend(h) {
            Err(Gone::Lent) => {
                ntdll::NtDelayExecution(0, Timeout::new(u32::from(tries >= 32)).arg());
                tries += 1;
            }
            lent => return lent.map_err(Win32::from),
        }
    }
}

/// `BOOL FindClose(HANDLE hFindFile)`: a file, a stream or a file name find
/// handle.
#[unsafe(no_mangle)]
pub extern "system" fn FindClose(h: SearchHandle) -> u32 {
    boolean(SEARCHES.close(h).map(drop).map_err(Win32::from))
}

fn or_no_search(r: R<SearchHandle>) -> SearchHandle {
    or(r, SearchHandle::INVALID)
}

// ------------------------------------------------------------ files

/// The bytes of entries that one call of the directory gives.
const BUFFER: u32 = 64 * 1024;

/// The files of a directory with names of one form.
pub(crate) struct Files {
    directory: File,
    /// `FILE_BOTH_DIRECTORY_INFORMATION` or `FILE_FULL_DIRECTORY_INFORMATION`.
    class: u32,
    /// The directory's last answer, `length` bytes of [`BUFFER`]; the next entry is
    /// at `next`.
    entries: HeapBlock,
    length: usize,
    next: usize,
}

/// A Win32 expression as the NT one.
fn translate(p: &[u16]) -> R<Units> {
    const STAR: u16 = b'*' as u16;
    const QM: u16 = b'?' as u16;
    const DOT: u16 = b'.' as u16;
    let p = if p == [STAR, DOT, STAR] { &p[..1] } else { p };
    let mut out = with_room(p.len())?;
    out.extend(p.iter().enumerate().map(|(i, &c)| {
        let next = p.get(i + 1).copied();
        match c {
            QM => rtl::wildcard::DOS_QM,
            STAR if next == Some(DOT) => rtl::wildcard::DOS_STAR,
            DOT if matches!(next, Some(QM | STAR) | None) => rtl::wildcard::DOS_DOT,
            c => c,
        }
    }));
    Ok(out)
}

/// The longest expression. A longer one is `ERROR_INVALID_PARAMETER` below `\\?\`
/// (run B26), else its whole path is too long: `ERROR_PATH_NOT_FOUND` (run B25).
const LONGEST: usize = 255;
/// `\\?\`.
const EXTENDED: [u16; 4] = [0x5C, 0x5C, 0x3F, 0x5C];
/// `\\.\`.
const DEVICES: [u16; 4] = [0x5C, 0x5C, 0x2E, 0x5C];
/// `\??\`.
const OBJECTS: [u16; 4] = [0x5C, 0x3F, 0x3F, 0x5C];
/// `//?/`.
const SLASHES: [u16; 4] = [0x2F, 0x2F, 0x3F, 0x2F];

impl Files {
    /// The files of the pattern `name`, a directory and an expression, and the first.
    pub fn new(name: &[u16], class: u32) -> R<(Files, Entry)> {
        // A device by its name, which is no directory's file (runs B31 and B36).
        let device = name.strip_prefix(&EXTENDED).or_else(|| name.strip_prefix(&DEVICES));
        let other = name.strip_prefix(&OBJECTS).or_else(|| name.strip_prefix(&SLASHES));
        if device.is_some_and(|device| !device.contains(&0x5C))
            || other.is_some_and(|device| !device.contains(&0x5C) && !device.contains(&0x2F))
        {
            return Err(Win32::INVALID_NAME);
        }
        // The directory ends with the last separator.
        let separator = |&unit: &u16| matches!(unit, 0x5C | 0x2F | 0x3A);
        let (directory, expression) = name.split_at(name.iter().rposition(separator).map_or(0, |i| i + 1));
        if expression.is_empty() {
            return Err(Win32::FILE_NOT_FOUND);
        }
        if expression.len() > LONGEST {
            let extended = name.starts_with(&EXTENDED);
            return Err(if extended { Win32::INVALID_PARAMETER } else { Win32::PATH_NOT_FOUND });
        }
        let expression = translate(expression)?;
        let here = [u16::from(b'.')];
        let directory = if directory.is_empty() { &here } else { directory };
        let directory = Text::counted(GuestSlice::new(ptr::start_of(directory), directory.len()))?;
        let options = opt::FILE_DIRECTORY_FILE | opt::FILE_OPEN_FOR_BACKUP_INTENT;
        let directory =
            nt::open(directory.ptr(), acc::FILE_LIST_DIRECTORY, options).map_err(|status| match status {
                // The directory is part of the path: a missing one is a missing
                // path, as on Windows.
                NtStatus::OBJECT_NAME_NOT_FOUND => Win32::PATH_NOT_FOUND,
                status => of_status(status),
            })?;
        let entries = HeapBlock::new(BUFFER.into()).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let mut files = Files { directory, class, entries, length: 0, next: 0 };
        let first = files.refill(Some(&expression)).map(|()| files.take());
        match first {
            Ok(first) => Ok((files, first)),
            Err(NtStatus::NO_SUCH_FILE | NtStatus::NO_MORE_FILES) => Err(Win32::FILE_NOT_FOUND),
            Err(status) => Err(of_status(status)),
        }
    }

    /// The next file.
    pub fn next(&mut self) -> R<Entry> {
        if self.next >= self.length {
            self.refill(None).map_err(of_status)?;
        }
        Ok(self.take())
    }

    /// Ask the directory for more entries: from its beginning, those of `expression`,
    /// or what comes next.
    fn refill(&mut self, expression: Option<&[u16]>) -> N<()> {
        let mut name = expression.map(nt::string).transpose()?;
        let mut iosb = IoStatusBlock::default();
        let status = ntdll::NtQueryDirectoryFile(
            self.directory.handle(),
            Handle::NULL,
            FnPtr::null(),
            IoContext::NONE,
            GuestPtr::of(&mut iosb),
            GuestPtr::new(self.entries.addr()),
            BUFFER,
            self.class,
            0,
            name.as_mut().map_or(GuestPtr::null(), GuestPtr::of),
            expression.is_some().into(),
        );
        if status != NtStatus::SUCCESS {
            return Err(status);
        }
        (self.next, self.length) = (0, nt_types::wide(iosb.information) as usize);
        Ok(())
    }

    /// The entry at `next`, which there is.
    fn take(&mut self) -> Entry {
        let at = GuestPtr::<u8>::new(self.entries.addr()).add(self.next);
        // Both classes start with these members; the name follows the class's own.
        let e = at.cast::<FileDirectoryInformation>().read();
        let fixed = if self.class == ic::FILE_BOTH_DIRECTORY_INFORMATION {
            size_of::<FileBothDirInformation>()
        } else {
            size_of::<FileFullDirInformation>()
        };
        // A reparse point's tag, which both classes carry in `EaSize` (run
        // 48995863837 `find reserved0=0xa000000c`, D833).
        let tag = field!(at.cast::<FileFullDirInformation>(), FileFullDirInformation.ea_size);
        let tag = if e.file_attributes & attribute::REPARSE_POINT != 0 { tag.read() } else { 0 };
        let time = |ticks: i64| FileTime::from_ticks(ticks as u64);
        let mut entry = Entry {
            head: FindHead {
                attributes: e.file_attributes,
                created: time(e.creation_time),
                accessed: time(e.last_access_time),
                written: time(e.last_write_time),
                size_high: (e.end_of_file >> 32) as u32,
                size_low: e.end_of_file as u32,
                tag,
                reserved: 0,
            },
            name: [0; NAME],
            length: (e.file_name_length as usize / 2).min(NAME - 1),
        };
        GuestSlice::new(at.add(fixed).cast::<u16>(), entry.length).read_into(&mut entry.name[..entry.length]);
        self.next = match e.next_entry_offset {
            0 => self.length,
            step => self.next + step as usize,
        };
        entry
    }
}

/// The room for a name in the program's structures.
const NAME: usize = 260;
const ALTERNATE: usize = 14;

/// `WIN32_FIND_DATA` before the names.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct FindHead {
    attributes: u32,
    created: FileTime,
    accessed: FileTime,
    written: FileTime,
    size_high: u32,
    size_low: u32,
    /// `dwReserved0`: the tag of a reparse point.
    tag: u32,
    reserved: u32,
}

/// `WIN32_FIND_DATAA` and `WIN32_FIND_DATAW`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct FindData<T> {
    head: FindHead,
    name: [T; NAME],
    alternate: [T; ALTERNATE],
}

const _: () = assert!(size_of::<FindData<u16>>() == 592 && size_of::<FindData<u8>>() == 320);

/// A file that a search has found.
pub(crate) struct Entry {
    head: FindHead,
    name: [u16; NAME],
    length: usize,
}

impl Entry {
    /// The DOS device that `path` names, if it names one: `nul`, `C:\folder\nul` or `con`
    /// (run B31).
    fn of_device(path: &Text) -> Option<Entry> {
        let found = ntdll::RtlIsDosDeviceName_U(path.ptr());
        let (at, length) = ((found >> 16) as usize / 2, (found & 0xFFFF) as usize / 2);
        let device = path.units().get(at..at + length).filter(|name| !name.is_empty())?;
        let head = FindHead { attributes: attribute::ARCHIVE, ..FindHead::default() };
        let mut entry = Entry { head, name: [0; NAME], length };
        entry.name.get_mut(..length)?.copy_from_slice(device);
        Some(entry)
    }

    pub fn name(&self) -> &[u16] {
        &self.name[..self.length]
    }
}

impl<T: Char> FindData<T> {
    /// Fault now if the structure cannot be written.
    fn touch(at: GuestPtr<FindData<T>>) {
        at.cast::<FindHead>().probe_write();
        FindData::alternate(at).probe_write();
    }

    fn name(at: GuestPtr<FindData<T>>) -> GuestPtr<T> {
        at.cast::<FindHead>().add(1).cast()
    }

    fn alternate(at: GuestPtr<FindData<T>>) -> GuestPtr<[T; ALTERNATE]> {
        FindData::name(at).add(NAME).cast()
    }

    /// Write `entry` at `at`. The characters behind the name's NUL stay as they are.
    fn put(at: GuestPtr<FindData<T>>, entry: &Entry) -> R<()> {
        // Only a name in UTF-8 may have more characters than there is room for.
        if T::count(entry.name()) >= NAME {
            return Err(Win32::MORE_DATA);
        }
        at.cast().write(entry.head);
        answer(entry.name(), GuestSlice::new(FindData::name(at), NAME))?;
        // No 8.3 names.
        FindData::alternate(at).write([T::default(); ALTERNATE]);
        Ok(())
    }
}

/// `FindFirstFileEx`. The flags are not looked at.
fn first_file<T: Char>(
    name: GuestPtr<T>,
    level: u32,
    data: GuestPtr<FindData<T>>,
    kind: u32,
    filter: GuestPtr<u8>,
) -> R<SearchHandle> {
    if level > 1 || kind > 1 || !filter.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    named(name)?;
    FindData::touch(data);
    let class = if level == 1 { ic::FILE_FULL_DIRECTORY_INFORMATION } else { ic::FILE_BOTH_DIRECTORY_INFORMATION };
    let name = Text::new(name)?;
    let (search, first) = match Files::new(name.units(), class) {
        Ok((files, first)) => (Search::Files(files), first),
        Err(Win32::FILE_NOT_FOUND) => (Search::Device, Entry::of_device(&name).ok_or(Win32::FILE_NOT_FOUND)?),
        Err(e) => return Err(e),
    };
    FindData::put(data, &first)?;
    keep(search)
}

/// `HANDLE FindFirstFileExW(LPCWSTR lpFileName, FINDEX_INFO_LEVELS fInfoLevelId,
/// LPVOID lpFindFileData, FINDEX_SEARCH_OPS fSearchOp, LPVOID lpSearchFilter,
/// DWORD dwAdditionalFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileExW(
    name: GuestPtr<u16>,
    level: u32,
    data: GuestPtr<FindData<u16>>,
    kind: u32,
    filter: GuestPtr<u8>,
    _flags: u32,
) -> SearchHandle {
    or_no_search(first_file(name, level, data, kind, filter))
}

/// `HANDLE FindFirstFileExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileExA(
    name: GuestPtr<u8>,
    level: u32,
    data: GuestPtr<FindData<u8>>,
    kind: u32,
    filter: GuestPtr<u8>,
    _flags: u32,
) -> SearchHandle {
    or_no_search(first_file(name, level, data, kind, filter))
}

/// `HANDLE FindFirstFileW(LPCWSTR lpFileName, LPWIN32_FIND_DATAW lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileW(name: GuestPtr<u16>, data: GuestPtr<FindData<u16>>) -> SearchHandle {
    or_no_search(first_file(name, 0, data, 0, GuestPtr::null()))
}

/// `HANDLE FindFirstFileA(LPCSTR lpFileName, LPWIN32_FIND_DATAA lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileA(name: GuestPtr<u8>, data: GuestPtr<FindData<u8>>) -> SearchHandle {
    or_no_search(first_file(name, 0, data, 0, GuestPtr::null()))
}

fn next_file<T: Char>(h: SearchHandle, data: GuestPtr<FindData<T>>) -> R<()> {
    let next = match &mut *lend(h)? {
        Search::Files(files) => files.next(),
        Search::Device => Err(of_status(NtStatus::NO_MORE_FILES)),
        _ => Err(Win32::INVALID_HANDLE),
    };
    FindData::put(data, &next?)
}

/// `BOOL FindNextFileW(HANDLE hFindFile, LPWIN32_FIND_DATAW lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextFileW(h: SearchHandle, data: GuestPtr<FindData<u16>>) -> u32 {
    boolean(next_file(h, data))
}

/// `BOOL FindNextFileA(HANDLE hFindFile, LPWIN32_FIND_DATAA lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextFileA(h: SearchHandle, data: GuestPtr<FindData<u8>>) -> u32 {
    boolean(next_file(h, data))
}

// ------------------------------------------------------------ streams

/// The largest answer asked for.
const ANSWER_MAX: usize = 1 << 20;

/// What `ask` answers in a buffer of ours, which is made larger until it fits.
fn grown(ask: impl Fn(GuestSlice<u8>) -> (NtStatus, u32)) -> R<Bytes> {
    let mut size = 4096;
    loop {
        let mut bytes = zeroed(size)?;
        match ask(GuestSlice::new(ptr::start_of_mut(&mut bytes), size)) {
            (NtStatus::SUCCESS, length) => {
                bytes.truncate(length as usize);
                return Ok(bytes);
            }
            (NtStatus::BUFFER_OVERFLOW, _) if size < ANSWER_MAX => size *= 2,
            (status, _) => return Err(of_status(status)),
        }
    }
}

/// The streams of a file: its `FILE_STREAM_INFORMATION`, and where the next is.
struct Streams {
    entries: Bytes,
    next: usize,
}

/// A stream that a search has found.
struct Stream {
    size: i64,
    name: Units,
}

impl Streams {
    /// `ERROR_HANDLE_EOF` after the last.
    fn next(&mut self) -> R<Stream> {
        if self.next >= self.entries.len() {
            return Err(HANDLE_EOF);
        }
        let entry = ptr::start_of(&self.entries).add(self.next).cast::<FileStreamInformation>();
        let e = entry.read();
        // The name follows the fixed part.
        let name = GuestSlice::new(entry.add(1).cast::<u16>(), e.stream_name_length as usize / 2);
        let found = Stream { size: e.stream_size, name: copy_in(name, 0)? };
        self.next = match e.next_entry_offset {
            0 => self.entries.len(),
            step => self.next + step as usize,
        };
        Ok(found)
    }
}

impl Stream {
    /// Write it at `data`. The units behind the name's NUL stay as they are.
    fn put(&self, data: GuestPtr<Win32FindStreamData>) {
        field!(data, Win32FindStreamData.stream_size).write(self.size);
        let name = GuestSlice::from(field!(data, Win32FindStreamData.stream_name));
        let length = self.name.len().min(name.len() - 1);
        put(name.ptr(), &self.name[..length]);
        name.set(length, 0);
    }
}

fn first_stream(name: GuestPtr<u16>, data: GuestPtr<Win32FindStreamData>) -> R<SearchHandle> {
    // Also for NULL: the search would be lost.
    data.probe_write();
    named(name)?;
    let file = nt::open(name, acc::FILE_READ_ATTRIBUTES, opt::FILE_OPEN_FOR_BACKUP_INTENT).map_err(of_status)?;
    let entries = grown(|to| {
        let (mut iosb, class) = (IoStatusBlock::default(), ic::FILE_STREAM_INFORMATION);
        let (h, at, room) = (file.handle(), GuestPtr::of(&mut iosb), to.len() as u32);
        let status = ntdll::NtQueryInformationFile(h, at, to.ptr(), room, class);
        (status, nt_types::wide(at.read().information) as u32)
    })?;
    let mut streams = Streams { entries, next: 0 };
    let first = streams.next()?;
    let h = keep(Search::Streams(streams))?;
    first.put(data);
    Ok(h)
}

/// `HANDLE FindFirstStreamW(LPCWSTR lpFileName, STREAM_INFO_LEVELS InfoLevel,
/// LPVOID lpFindStreamData, DWORD dwFlags)`. A file's streams, the unnamed
/// `::$DATA` first; a file system with no alternate data streams (ours)
/// has only that one. A directory has none: `ERROR_HANDLE_EOF`.
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstStreamW(
    name: GuestPtr<u16>,
    level: u32,
    data: GuestPtr<Win32FindStreamData>,
    flags: u32,
) -> SearchHandle {
    // FindStreamInfoStandard is the only level; the flags are reserved.
    let refused = level != 0 || flags != 0;
    or_no_search(if refused { Err(Win32::INVALID_PARAMETER) } else { first_stream(name, data) })
}

/// `BOOL FindNextStreamW(HANDLE hFindStream, LPVOID lpFindStreamData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextStreamW(h: SearchHandle, data: GuestPtr<Win32FindStreamData>) -> u32 {
    let next = lend(h).and_then(|mut search| match &mut *search {
        Search::Streams(streams) => streams.next(),
        _ => Err(Win32::INVALID_HANDLE),
    });
    boolean(next.map(|stream| stream.put(data)))
}

// ------------------------------------------------------------ hard links

/// The names of a file, each with a NUL, and where the next begins.
struct Names {
    units: Units,
    next: usize,
}

/// What a name comes to: itself, or how many units it needs when there are fewer.
enum Told {
    Name(Units),
    More(usize),
}

impl Names {
    /// The names of the open file `file`.
    fn of(file: &File) -> R<Names> {
        let bytes =
            grown(|output| Control { output, ..Control::new(file.handle(), fsctl::MINWINE_LINK_NAMES) }.wait())?;
        let units = copy_in(GuestSlice::new(ptr::start_of(&bytes).cast(), bytes.len() / 2), 0)?;
        let names = units.iter().filter(|&&unit| unit == 0).count();
        let standard = file.query::<Standard>(ic::FILE_STANDARD_INFORMATION);
        // A directory has links of its own kind.
        if standard.is_ok_and(|standard| standard.flags[1] == 0 && standard.links as usize > names) {
            guest_common::log::log(&[b"FindFirstFileName: the file has more names than were found"]);
        }
        Ok(Names { units, next: 0 })
    }

    /// The next name with its NUL, for `room` units: `ERROR_HANDLE_EOF` after the
    /// last. One that has no room is the next one again.
    fn next(&mut self, room: usize) -> R<Told> {
        let rest = &self.units[self.next..];
        let end = rest.iter().position(|&unit| unit == 0).ok_or(HANDLE_EOF)?;
        let name = &rest[..=end];
        if name.len() > room {
            return Ok(Told::More(name.len()));
        }
        let told = copy_in(GuestSlice::new(ptr::start_of(name), name.len()), 0)?;
        self.next += name.len();
        Ok(Told::Name(told))
    }
}

/// Where a name goes: `*size` units at `out`.
#[derive(Clone, Copy)]
struct NameRoom {
    size: GuestPtr<u32>,
    out: GuestPtr<u16>,
}

impl NameRoom {
    /// The units there are; both pointers can be written then.
    fn units(self) -> R<usize> {
        let units = given(self.size)?.read() as usize;
        if units != 0 {
            given(self.out)?;
        }
        touch_out(self.size);
        touch_room(GuestSlice::new(self.out, units));
        Ok(units)
    }

    /// Write the name; `*size` becomes the units it takes with its NUL (Learn, when
    /// they are too few; on success it is inferred).
    fn put(self, told: Told) -> R<()> {
        match told {
            Told::Name(name) => {
                self.size.write(name.len() as u32);
                put(self.out, &name);
                Ok(())
            }
            Told::More(units) => {
                self.size.write(units as u32);
                Err(Win32::MORE_DATA)
            }
        }
    }
}

fn first_name(name: GuestPtr<u16>, flags: u32, room: NameRoom) -> R<SearchHandle> {
    if flags != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    named(name)?;
    let units = room.units()?;
    let options = opt::FILE_OPEN_FOR_BACKUP_INTENT | opt::FILE_OPEN_REPARSE_POINT;
    let mut names = Names::of(&nt::open(name, acc::FILE_READ_ATTRIBUTES, options).map_err(of_status)?)?;
    let first = names.next(units)?;
    if let Told::More(_) = first {
        return room.put(first).map(|()| SearchHandle::INVALID);
    }
    let h = keep(Search::Names(names))?;
    room.put(first).map(|()| h)
}

/// `HANDLE FindFirstFileNameW(LPCWSTR lpFileName, DWORD dwFlags, LPDWORD
/// StringLength, PWSTR LinkName)` (D1304): the names of a file, each from the
/// root of its volume (`\dir\file`), the one it is opened by first. The names
/// are looked for in the prefix's drive; of a file of Z: only those in its
/// directory are found. Flags are `ERROR_INVALID_PARAMETER`, as NULL pointers
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileNameW(
    name: GuestPtr<u16>,
    flags: u32,
    size: GuestPtr<u32>,
    out: GuestPtr<u16>,
) -> SearchHandle {
    or_no_search(first_name(name, flags, NameRoom { size, out }))
}

/// `BOOL FindNextFileNameW(HANDLE hFindStream, LPDWORD StringLength, PWSTR
/// LinkName)`: `ERROR_HANDLE_EOF` after the last (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn FindNextFileNameW(h: SearchHandle, size: GuestPtr<u32>, out: GuestPtr<u16>) -> u32 {
    let room = NameRoom { size, out };
    let next = || {
        let units = room.units()?;
        let told = match &mut *lend(h)? {
            Search::Names(names) => names.next(units)?,
            _ => return Err(Win32::INVALID_HANDLE),
        };
        room.put(told)
    };
    boolean(next())
}
