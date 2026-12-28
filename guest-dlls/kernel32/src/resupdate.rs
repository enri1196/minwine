//! Resource updates (M9 Task 41 slice 4, D666 item 4, D667 item 5, D668
//! item 1): `BeginUpdateResourceA/W`, `UpdateResourceA/W` and
//! `EndUpdateResourceA/W`, kernel32's own code on 26100 (r1 `exports`).
//! Every answer is native run r2 of `m9_resupdate_probe`'s.
//!
//! The handle names an [`Update`] in [`UPDATES`]: the full path, the file's
//! bytes as Begin read them (zero past the end up to a page, as a mapped view
//! reads) and the table of type, name and language to data. Nothing touches the
//! file before `EndUpdateResource`. A commit writes the whole new image to a
//! temporary file in the same directory, flushes it and renames it over the
//! original (D292's rename rules: a target loaded as an image refuses with
//! ERROR_ACCESS_DENIED, r2 `loaded`); a failure at any step removes the
//! temporary file and leaves the original as it was. The writer is `pe_core`'s
//! (D682 item 5).

use pe_core::resource_write::{self, ImageError, Key};

use crate::error::*;
use crate::imports::{self, RwLock};
use crate::owned::{CREATE_ALWAYS, File, GENERIC_READ, GENERIC_WRITE, OPEN_EXISTING, SHARE_ALL};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::slots::{Gone, Slots};
use crate::text::{Bytes, Char, Text, Units, copied, copy_in, empty, touch, touch_data, zeroed};

const BAD_EXE_FORMAT: Win32 = Win32(193);
const FILE_INVALID: Win32 = Win32(1006);
const INTERNAL_ERROR: Win32 = Win32(1359);
const WRITE_PROTECT: Win32 = Win32(19);

/// The largest file Begin reads.
const MAX_FILE: u64 = 1 << 30;
/// The page size Begin's view is rounded to.
const PAGE: usize = 0x1000;
/// The bytes of a file that one call reads or writes.
const PART: usize = 1 << 24;

guest_common::handle_types! {
    /// An update of a file's resources, as `BeginUpdateResource` gives it.
    UpdateHandle;
}

/// Held while the records of an update are changed, and while one is ended, so
/// that no other call finds an update that is out of [`UPDATES`]. Not much waits
/// for it: the records are copied and nothing of the program's is touched.
static CHANGING: RwLock<()> = RwLock::new(());

static UPDATES: Slots<Update, UpdateHandle> = Slots::new(Slots::<Update, UpdateHandle>::MANY);

/// What is kept between Begin and End.
struct Update {
    path: Text,
    /// The file's bytes, zero past its end up to a page.
    view: Bytes,
    records: Records,
}

/// `resource_write`'s table of type, name and language to data.
struct Records(Bytes);

impl Records {
    fn new() -> Records {
        Records(empty())
    }

    /// Append a record; none when out of memory or a name is too long to store.
    fn append(&mut self, ty: &Key<'_>, name: &Key<'_>, lang: u16, data: &[u8]) -> R<()> {
        let n = resource_write::record_len(ty, name, data.len()).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let at = self.0.len();
        self.0.try_reserve(n).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        self.0.resize(at + n, 0);
        resource_write::put_record(&mut self.0[at..], ty, name, lang, data);
        Ok(())
    }

    /// Put `new`'s record in, and take out the one it replaces: a failure changes
    /// nothing.
    fn replace(&mut self, new: &Records, ty: &Key<'_>, name: &Key<'_>, lang: u16) -> R<()> {
        let before = self.0.len();
        self.0.try_reserve(new.0.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        self.0.extend_from_slice(&new.0);
        resource_write::kill(&mut self.0[..before], ty, name, lang);
        Ok(())
    }

    /// Take a record out; one that is not there is `ERROR_INVALID_PARAMETER`.
    fn delete(&mut self, ty: &Key<'_>, name: &Key<'_>, lang: u16) -> R<()> {
        let gone = resource_write::kill(&mut self.0, ty, name, lang);
        if gone == 0 { Err(Win32::INVALID_PARAMETER) } else { Ok(()) }
    }
}

/// The file's bytes into a buffer rounded up to a page, zero past the
/// end; with the file's length.
fn read_file(path: &Text) -> R<(Bytes, usize)> {
    let file = File::open(path.ptr(), GENERIC_READ, SHARE_ALL, OPEN_EXISTING)?;
    let size = match file.size()? {
        // An empty file cannot be mapped (r2 `empty`: 1006).
        0 => return Err(FILE_INVALID),
        size if size > MAX_FILE => return Err(Win32::NOT_ENOUGH_MEMORY),
        size => size as usize,
    };
    let mut view: Bytes = zeroed(size.next_multiple_of(PAGE))?;
    let mut at = 0;
    while at < size {
        match file.read(&mut view[at..size.min(at + PART)])? {
            0 => return Err(FILE_INVALID),
            got => at += got,
        }
    }
    Ok((view, size))
}

/// The full path of `name`. The directory it is found from may be another one
/// from call to call, so each asks for all of it.
fn full_path(name: &Text) -> R<Text> {
    let mut room = 260;
    loop {
        let mut path: Units = zeroed(room)?;
        let at = ptr::start_of_mut(&mut path);
        let n = imports::GetFullPathNameW(name.ptr(), room as u32, at, GuestPtr::null()) as usize;
        done(n as u32)?;
        if n < room {
            path.truncate(n);
            return Ok(Text::ended(path));
        }
        room = n + 1;
    }
}

/// `BeginUpdateResource`, in either character.
fn begin<T: Char>(name: GuestPtr<T>, delete_existing: bool) -> R<UpdateHandle> {
    const FILE_ATTRIBUTE_READONLY: u32 = 1;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    let path = full_path(&Text::new(given(name)?)?)?;
    let saved = last();
    // A read-only file and a directory: ERROR_WRITE_PROTECT (r2 `readonly`,
    // `dirpath`); a missing file its open's error (r2 `missing`: 2).
    let attributes = imports::GetFileAttributesW(path.ptr());
    if attributes == u32::MAX {
        return Err(last());
    }
    if attributes & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_DIRECTORY) != 0 {
        return Err(WRITE_PROTECT);
    }
    let (view, size) = read_file(&path)?;
    resource_write::check_image(&view).map_err(|_| BAD_EXE_FORMAT)?;
    let mut records = Records::new();
    if !delete_existing {
        let mut kept = Ok(());
        let _ = resource_write::existing(&view[..size], |ty, name, lang, data| {
            if kept.is_ok() {
                kept = records.append(&ty, &name, lang, data);
            }
        });
        kept?;
    }
    let update = UPDATES.insert(Update { path, view, records }).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    // Success leaves the last error as it was (r2 `begin ok 0`).
    imports::SetLastError(saved);
    Ok(update)
}

/// `HANDLE BeginUpdateResourceW(LPCWSTR pFileName, BOOL bDeleteExistingResources)`
#[unsafe(no_mangle)]
pub extern "system" fn BeginUpdateResourceW(name: GuestPtr<u16>, delete_existing: u32) -> UpdateHandle {
    or(begin(name, delete_existing != 0), UpdateHandle::NULL)
}

/// `HANDLE BeginUpdateResourceA(LPCSTR pFileName, BOOL bDeleteExistingResources)`
#[unsafe(no_mangle)]
pub extern "system" fn BeginUpdateResourceA(name: GuestPtr<u8>, delete_existing: u32) -> UpdateHandle {
    or(begin(name, delete_existing != 0), UpdateHandle::NULL)
}

/// A type or name argument: an ID (`IS_INTRESOURCE`), or its upper-cased
/// string, as the little-endian bytes a key holds (r2 `names`: "MiXed" is stored
/// as "MIXED", "#123" stays a name).
enum KeyArg {
    Id(u16),
    Name(Bytes),
}

/// The ID that a type or name argument is, `None` for a string.
fn id<T>(key: GuestPtr<T>) -> Option<u16> {
    u16::try_from(key.addr()).ok()
}

impl KeyArg {
    fn new<T: Char>(key: GuestPtr<T>) -> R<KeyArg> {
        if let Some(id) = id(key) {
            return Ok(KeyArg::Id(id));
        }
        let text = Text::new(key)?;
        let mut name = copied(&[], 2 * text.units().len())?;
        for &unit in text.units() {
            name.extend_from_slice(&imports::RtlUpcaseUnicodeChar(unit).to_le_bytes());
        }
        Ok(KeyArg::Name(name))
    }

    fn key(&self) -> Key<'_> {
        match self {
            KeyArg::Id(id) => Key::Id(*id),
            KeyArg::Name(name) => Key::Name(name),
        }
    }
}

/// `UpdateResource`, in either character. The new record is made of the program's
/// bytes before the update is taken out: reading them may fault or take long. The
/// handle names the same update then, or none.
fn update<T: Char>(update: UpdateHandle, ty: GuestPtr<T>, name: GuestPtr<T>, lang: u16, data: GuestSlice<u8>) -> R<()> {
    // One that another thread changes just now is there.
    if UPDATES.with(update, |_| ()) == Err(Gone::Closed) || data.is_null() != data.is_empty() {
        return Err(Win32::INVALID_PARAMETER);
    }
    [ty, name].into_iter().filter(|&key| id(key).is_none()).for_each(touch);
    touch_data(data);
    let (ty, name) = (KeyArg::new(ty)?, KeyArg::new(name)?);
    let (ty, name) = (ty.key(), name.key());
    let mut new = Records::new();
    if !data.is_null() {
        new.append(&ty, &name, lang, &copy_in(data, 0)?)?;
    }
    let _changing = CHANGING.write();
    // Ended by another thread since the check above.
    let mut update = UPDATES.lend(update).map_err(|_| Win32::INVALID_PARAMETER)?;
    if data.is_null() {
        update.records.delete(&ty, &name, lang)
    } else {
        update.records.replace(&new, &ty, &name, lang)
    }
}

/// `BOOL UpdateResourceW(HANDLE hUpdate, LPCWSTR lpType, LPCWSTR lpName,
/// WORD wLanguage, LPVOID lpData, DWORD cb)`: NULL data with size 0
/// deletes; NULL data with a size, data with size 0, an unknown handle or
/// a deletion of a resource the table lacks give 87 (r2 `delete`,
/// `badhandle`). Replacing or adding appends the new record.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateResourceW(
    h: UpdateHandle,
    ty: GuestPtr<u16>,
    name: GuestPtr<u16>,
    lang: u16,
    data: GuestPtr<u8>,
    size: u32,
) -> u32 {
    boolean(update(h, ty, name, lang, GuestSlice::new(data, size as usize)))
}

/// `BOOL UpdateResourceA(HANDLE hUpdate, LPCSTR lpType, LPCSTR lpName,
/// WORD wLanguage, LPVOID lpData, DWORD cb)`: strings in the ANSI code
/// page (r2 `ansi`).
#[unsafe(no_mangle)]
pub extern "system" fn UpdateResourceA(
    h: UpdateHandle,
    ty: GuestPtr<u8>,
    name: GuestPtr<u8>,
    lang: u16,
    data: GuestPtr<u8>,
    size: u32,
) -> u32 {
    boolean(update(h, ty, name, lang, GuestSlice::new(data, size as usize)))
}

/// `BOOL EndUpdateResourceW(HANDLE hUpdate, BOOL fDiscard)`: NULL 87, an
/// unknown handle 6 (r2 `badhandle`); the handle is freed either way.
#[unsafe(no_mangle)]
pub extern "system" fn EndUpdateResourceW(h: UpdateHandle, discard: u32) -> u32 {
    let end = || {
        if h.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let ended = {
            let _changing = CHANGING.write();
            UPDATES.close(h)?
        };
        let update = ended.ok_or(Win32::INVALID_HANDLE)?;
        let saved = last();
        if discard == 0 {
            update.commit()?;
        }
        // Success leaves the last error as it was (r2 `end 1 0`).
        imports::SetLastError(saved);
        Ok(())
    };
    boolean(end())
}

/// `BOOL EndUpdateResourceA(HANDLE hUpdate, BOOL fDiscard)`
#[unsafe(no_mangle)]
pub extern "system" fn EndUpdateResourceA(h: UpdateHandle, discard: u32) -> u32 {
    EndUpdateResourceW(h, discard)
}

impl Update {
    fn commit(&self) -> R<()> {
        let records = &self.records.0;
        if resource_write::emptied_name(records) {
            return Err(INTERNAL_ERROR);
        }
        let mut order = zeroed(resource_write::live_count(records))?;
        resource_write::sort(records, &mut order);
        let tree = resource_write::tree_len(records, &order).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let plan = resource_write::plan(&self.view, tree).map_err(|e| match e {
            ImageError::NotPe => BAD_EXE_FORMAT,
            ImageError::Layout => INTERNAL_ERROR,
        })?;
        let mut out: Bytes = zeroed(plan.out_len())?;
        resource_write::write_image(&self.view, &plan, &mut out).map_err(|_| INTERNAL_ERROR)?;
        resource_write::write_tree(records, &order, plan.rva, &mut out[plan.raw as usize..]).ok_or(INTERNAL_ERROR)?;
        replace(&self.path, &out)
    }
}

/// A temporary file's name; the file is deleted when it drops, unless it became
/// another.
struct Temporary([u16; Temporary::ROOM]);

impl Temporary {
    /// `GetTempFileNameW`'s buffer: `MAX_PATH` units and room to spare.
    const ROOM: usize = 262;

    /// A new file beside `path`.
    fn beside(path: &Text) -> R<Temporary> {
        let units = path.units();
        let cut = units.iter().rposition(|&u| u == u16::from(b'\\')).unwrap_or(0);
        let directory = Text::ended(copied(&units[..cut], 1)?);
        let prefix = [u16::from(b'R'), u16::from(b'C'), u16::from(b'X'), 0];
        let mut name = [0; Temporary::ROOM];
        let to = ptr::start_of_mut(&mut name);
        done(imports::GetTempFileNameW(directory.ptr(), ptr::start_of(&prefix), 0, to))?;
        Ok(Temporary(name))
    }

    fn name(&self) -> GuestPtr<u16> {
        ptr::start_of(&self.0)
    }

    /// Give it the name `path`, in place of the file there.
    fn become_file(self, path: &Text) -> R<()> {
        const MOVEFILE_REPLACE_EXISTING: u32 = 1;
        const MOVEFILE_WRITE_THROUGH: u32 = 8;
        let flags = MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH;
        done(imports::MoveFileExW(self.name(), path.ptr(), flags))?;
        core::mem::forget(self);
        Ok(())
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        imports::DeleteFileW(self.name());
    }
}

/// Write `data` to a temporary file beside `path`, flush it and rename it over
/// `path`.
fn replace(path: &Text, data: &[u8]) -> R<()> {
    let temporary = Temporary::beside(path)?;
    let file = File::open(temporary.name(), GENERIC_WRITE, 0, CREATE_ALWAYS)?;
    data.chunks(PART).try_for_each(|part| file.write(part))?;
    done(imports::FlushFileBuffers(file.handle()))?;
    drop(file);
    temporary.become_file(path)
}
