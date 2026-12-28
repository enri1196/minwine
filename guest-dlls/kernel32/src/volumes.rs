//! Volumes and mounted folders (M11, D1304): kernel32's own functions over
//! kernelbase's and ntdll's. What they change is the prefix's: a label, or a
//! folder of C: where a volume of minwine's is mounted. The host's labels and
//! mounts are not touched.

use nt_types::NtStatus;
use nt_types::abi::IoStatusBlock;
use nt_types::file::{access as acc, fs_class, fsctl, options as opt, reparse};
use nt_types::volume::op;
use rtl::volume::{self as vol, MountPoint};

use crate::error::*;
use crate::handle::Handle;
use crate::imports::{self, ProcessHeap};
use crate::nt::{self, CURRENT_PROCESS};
use crate::owned::Owned;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::slots::Slots;
use crate::text::{self, ACP, Char, Text, Units, copied, empty, narrowed, ptr_of, zeroed};
use crate::touch;

guest_common::handle_types! {
    /// A search of the volumes, as `FindFirstVolume` gives it.
    VolumeSearch;
    /// A search of a volume's mounted folders, as `FindFirstVolumeMountPoint`
    /// gives it.
    FolderSearch;
}

impl VolumeSearch {
    /// `INVALID_HANDLE_VALUE`.
    const INVALID: VolumeSearch = VolumeSearch::from_wide(u64::MAX);
}

impl FolderSearch {
    /// `INVALID_HANDLE_VALUE`.
    const INVALID: FolderSearch = FolderSearch::from_wide(u64::MAX);
}

/// Is the process's token elevated (`TokenElevation`)?
fn elevated() -> bool {
    const TOKEN_QUERY: u32 = 8;
    const TOKEN_ELEVATION: u32 = 20;
    let (mut token, mut elevated, mut n) = (Handle::NULL, 0u32, 0u32);
    if !imports::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, GuestPtr::of(&mut token)).is_success() {
        return false;
    }
    let Ok(token) = Owned::new(token) else { return false };
    let to = GuestPtr::of(&mut elevated).cast();
    let status = imports::NtQueryInformationToken(token.handle(), TOKEN_ELEVATION, to, 4, GuestPtr::of(&mut n));
    status.is_success() && elevated != 0
}

/// `BOOL DefineDosDeviceA(DWORD dwFlags, LPCSTR lpDeviceName, LPCSTR
/// lpTargetPath)`
#[unsafe(no_mangle)]
pub extern "system" fn DefineDosDeviceA(flags: u32, name: GuestPtr<u8>, target: GuestPtr<u8>) -> u32 {
    touch!(name, target);
    let define = || {
        let (name, target) = (Text::optional(name)?, Text::optional(target)?);
        done(imports::DefineDosDeviceW(flags, ptr_of(&name), ptr_of(&target)))
    };
    boolean(define())
}

/// `BOOL DeleteVolumeMountPointA(LPCSTR lpszVolumeMountPoint)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteVolumeMountPointA(mount: GuestPtr<u8>) -> u32 {
    let mount = Text::optional(mount);
    boolean(mount.and_then(|mount| done(imports::DeleteVolumeMountPointW(ptr_of(&mount)))))
}

/// The volume's GUID path that `f` stores, copied to the program's `room`. The
/// path is ASCII.
fn guid_path<V>(room: GuestSlice<u8>, f: impl FnOnce(GuestPtr<u16>, u32) -> R<V>) -> R<V> {
    let mut path = [0u16; vol::GUID_PATH_LEN + 1];
    // As much room as the caller has, so that kernelbase judges it.
    let at = if room.is_null() { GuestPtr::null() } else { ptr::start_of_mut(&mut path) };
    text::touch_room(room);
    let value = f(at, room.len().min(path.len()) as u32)?;
    path.iter().enumerate().for_each(|(i, &c)| room.ptr().add(i).write(c as u8));
    Ok(value)
}

/// `HANDLE FindFirstVolumeA(LPSTR lpszVolumeName, DWORD cchBufferLength)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstVolumeA(out: GuestPtr<u8>, size: u32) -> VolumeSearch {
    let search = guid_path(GuestSlice::new(out, size as usize), |at, n| {
        let search = imports::FindFirstVolumeW(at, n);
        if search == VolumeSearch::INVALID { Err(last()) } else { Ok(search) }
    });
    or(search, VolumeSearch::INVALID)
}

/// `BOOL FindNextVolumeA(HANDLE hFindVolume, LPSTR lpszVolumeName, DWORD
/// cchBufferLength)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextVolumeA(search: VolumeSearch, out: GuestPtr<u8>, size: u32) -> u32 {
    let room = GuestSlice::new(out, size as usize);
    boolean(guid_path(room, |at, n| done(imports::FindNextVolumeW(search, at, n))))
}

/// `BOOL GetVolumeNameForVolumeMountPointA(LPCSTR lpszVolumeMountPoint, LPSTR
/// lpszVolumeName, DWORD cchBufferLength)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeNameForVolumeMountPointA(mount: GuestPtr<u8>, out: GuestPtr<u8>, size: u32) -> u32 {
    boolean(guid_path(GuestSlice::new(out, size as usize), |at, n| {
        let mount = Text::optional(mount)?;
        done(imports::GetVolumeNameForVolumeMountPointW(ptr_of(&mount), at, n))
    }))
}

/// The folders and letters of the volume `name`, each with a NUL, and one NUL
/// more, in the ANSI code page.
fn path_names(name: GuestPtr<u8>) -> R<text::Bytes> {
    let name = Text::optional(name)?;
    let mut need = 64u32;
    loop {
        let room = need;
        let mut list: Units = zeroed(room as usize)?;
        let at = ptr::start_of_mut(&mut list);
        let got = imports::GetVolumePathNamesForVolumeNameW(ptr_of(&name), at, room, GuestPtr::of(&mut need));
        match done(got) {
            Ok(()) => return narrowed(ACP, &list[..need as usize]),
            Err(Win32::MORE_DATA) if need > room => {}
            Err(e) => return Err(e),
        }
    }
}

/// `BOOL GetVolumePathNamesForVolumeNameA(LPCSTR lpszVolumeName, LPCH
/// lpszVolumePathNames, DWORD cchBufferLength, PDWORD lpcchReturnLength)`: as
/// the wide one; the lengths are in bytes. When not all fits, the whole strings
/// that do are stored.
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNamesForVolumeNameA(
    name: GuestPtr<u8>,
    out: GuestPtr<u8>,
    size: u32,
    ret: GuestPtr<u32>,
) -> u32 {
    let room = if out.is_null() { 0 } else { size as usize };
    text::touch_room(GuestSlice::new(out, room));
    if !ret.is_null() {
        ret.probe_write();
    }
    boolean(path_names(name).and_then(|list| {
        if !ret.is_null() {
            ret.write(list.len() as u32);
        }
        let whole = |fits: usize| list[..fits].iter().rposition(|&c| c == 0).map_or(0, |nul| nul + 1);
        let fits = if list.len() <= room { list.len() } else { whole(room) };
        text::put(out, &list[..fits]);
        if !out.is_null() && fits == list.len() { Ok(()) } else { Err(Win32::MORE_DATA) }
    }))
}

/// `SetVolumeMountPoint`, once both names are copied.
fn mount(folder: &Text, volume: &Text) -> R<()> {
    let units = folder.units().iter().copied();
    let volume = volume.units().iter().copied();
    if vol::mount_point(units) == MountPoint::NoTrailingBackslash {
        return Err(Win32::INVALID_NAME);
    }
    let Some(drive) = vol::drive_of_guid_path(volume.clone()) else {
        return Err(if vol::is_guid_path_form(volume) { Win32::FILE_NOT_FOUND } else { Win32::INVALID_NAME });
    };
    if !elevated() {
        return Err(Win32::ACCESS_DENIED);
    }
    let units = folder.units();
    let units = units.strip_prefix(&[0x5c, 0x5c, 0x3f, 0x5c]).unwrap_or(units);
    if matches!(*units, [_, c, _] if c == u16::from(b':')) {
        guest_common::log::log(&[b"SetVolumeMountPoint: the volumes keep the letters C: and Z:"]);
        return Err(Win32::INVALID_PARAMETER);
    }
    let access = acc::FILE_READ_ATTRIBUTES | acc::FILE_WRITE_ATTRIBUTES;
    let folder =
        nt::directory(folder.ptr(), access, opt::FILE_OPEN_REPARSE_POINT).map_err(imports::RtlNtStatusToDosError)?;
    // FILE_ATTRIBUTE_TAG_INFORMATION: the attributes and the tag.
    let mut found = [0u32; 2];
    let mut iosb = IoStatusBlock::default();
    let status = imports::NtQueryInformationFile(
        crate::handle::FileHandle::of(folder.handle()),
        GuestPtr::of(&mut iosb),
        GuestPtr::of(&mut found).cast(),
        size_of_val(&found) as u32,
        nt_types::file::info_class::FILE_ATTRIBUTE_TAG_INFORMATION,
    );
    if status == NtStatus::SUCCESS && found[1] != 0 {
        return Err(DIR_NOT_EMPTY);
    }
    let status = mount_in(&folder, drive)?;
    if status == NtStatus::NOT_SUPPORTED {
        guest_common::log::log(&[b"SetVolumeMountPoint: only a folder of C: can be a mounted folder"]);
    }
    check(status)
}

/// Make the open folder a mounted folder of `drive`'s volume.
fn mount_in(folder: &Owned, drive: u8) -> R<NtStatus> {
    let path = vol::guid_path(drive);
    // The tag, the length of what follows the 8 bytes of the header, and
    // where the two names are: `\??\Volume{...}\` with a NUL, and none.
    let n = 2 * path.len() as u16;
    let tag = reparse::TAG_MOUNT_POINT;
    let head = [tag as u16, (tag >> 16) as u16, 8 + n + 4, 0, 0, n, n + 2, 0];
    let mut b: Units = zeroed(head.len() + path.len() + 2)?;
    b[..head.len()].copy_from_slice(&head);
    b[head.len()..][..path.len()].copy_from_slice(&path);
    b[head.len() + 1] = b'?'.into();
    let input = GuestSlice::new(ptr::start_of(&b).cast(), 2 * b.len());
    let folder = crate::handle::FileHandle::of(folder.handle());
    Ok(nt::control(folder, fsctl::SET_REPARSE_POINT, input, GuestSlice::new(GuestPtr::null(), 0)))
}

/// `SetVolumeMountPoint`, in either character.
fn set_mount_point<T: Char>(folder: GuestPtr<T>, volume: GuestPtr<T>) -> R<()> {
    let (folder, volume) = (given(folder)?, given(volume)?);
    touch!(folder, volume);
    mount(&Text::new(folder)?, &Text::new(volume)?)
}

/// `BOOL SetVolumeMountPointW(LPCWSTR lpszVolumeMountPoint, LPCWSTR
/// lpszVolumeName)`: mount a volume in an empty folder of C:.
///
/// - A folder with something in it, or one that is a mounted folder, is
///   `ERROR_DIR_NOT_EMPTY` (Learn).
/// - It takes an administrator (Learn, "Assign a mount point folder path to a
///   drive"), else `ERROR_ACCESS_DENIED` (inferred).
/// - A drive letter is `ERROR_INVALID_PARAMETER` (inferred): both volumes have
///   one, and Learn's page of `DefineDosDevice` has it removed first.
/// - A folder of Z: is `ERROR_NOT_SUPPORTED`, minwine's: it would be on the
///   host.
/// - NULL names are `ERROR_INVALID_PARAMETER`, a mount point with no
///   backslash at the end or a name that is no volume's `ERROR_INVALID_NAME`, a
///   volume there is not `ERROR_FILE_NOT_FOUND` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetVolumeMountPointW(folder: GuestPtr<u16>, volume: GuestPtr<u16>) -> u32 {
    boolean(set_mount_point(folder, volume))
}

/// `BOOL SetVolumeMountPointA(LPCSTR lpszVolumeMountPoint, LPCSTR
/// lpszVolumeName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetVolumeMountPointA(folder: GuestPtr<u8>, volume: GuestPtr<u8>) -> u32 {
    boolean(set_mount_point(folder, volume))
}

/// `FILE_FS_LABEL_INFORMATION`: the bytes of the label, then the label, with room
/// for one unit past the limit, which is enough for the refusal.
#[repr(C)]
struct Label {
    bytes: u32,
    units: [u16; nt_types::volume::MAX_LABEL + 1],
}

impl Label {
    /// The program's label at `at`; NULL is an empty one.
    fn new<T: Char>(at: GuestPtr<T>) -> R<Label> {
        let label = Text::optional(at)?;
        let units = label.as_ref().map_or(&[][..], Text::units);
        let mut of = Label { bytes: 0, units: [0; _] };
        let n = units.len().min(of.units.len());
        of.units[..n].copy_from_slice(&units[..n]);
        of.bytes = 2 * n as u32;
        Ok(of)
    }

    /// Give it to the volume at the root `root`.
    fn give(&mut self, root: GuestPtr<u16>) -> R<()> {
        let mut path = [0u16; vol::GUID_PATH_LEN + 1];
        let room = path.len() as u32;
        let path = ptr::start_of_mut(&mut path);
        done(imports::GetVolumeNameForVolumeMountPointW(root, path, room))?;
        if !elevated() {
            return Err(Win32::ACCESS_DENIED);
        }
        let volume = nt::directory(path, acc::FILE_WRITE_DATA, 0).map_err(imports::RtlNtStatusToDosError)?;
        let mut iosb = IoStatusBlock::default();
        let size = size_of::<u32>() as u32 + self.bytes;
        check(imports::NtSetVolumeInformationFile(
            crate::handle::FileHandle::of(volume.handle()),
            GuestPtr::of(&mut iosb),
            GuestPtr::of(self).cast(),
            size,
            fs_class::LABEL,
        ))
    }
}

/// The root of the current directory's volume. A folder a volume is mounted in is
/// longer than a drive's: its volume is found by its own path.
fn current_root() -> R<Text> {
    const LONGEST: u32 = 0x8000;
    let mut path: Units = zeroed(LONGEST as usize)?;
    let at = ptr::start_of_mut(&mut path);
    done(imports::GetCurrentDirectoryW(LONGEST, at))?;
    done(imports::GetVolumePathNameW(at, at, LONGEST))?;
    path.truncate(u16::length(at));
    copied(&path, 1).map(Text::ended)
}

/// `SetVolumeLabel`, in either character.
fn set_label<T: Char>(root: GuestPtr<T>, label: GuestPtr<T>) -> R<()> {
    const NOT_A_REPARSE_POINT: Win32 = Win32(4390);
    touch!(root, label);
    let mut label = Label::new(label)?;
    let Some(root) = Text::optional(root)? else { return label.give(current_root()?.ptr()) };
    label.give(root.ptr()).map_err(|e| if e == NOT_A_REPARSE_POINT { DIR_NOT_ROOT } else { e })
}

/// `BOOL SetVolumeLabelW(LPCWSTR lpRootPathName, LPCWSTR lpVolumeName)`: the
/// label the prefix keeps for the volume; NULL deletes it, and no root is the
/// current directory's (Learn).
///
/// - More than 32 characters are `ERROR_LABEL_TOO_LONG` (Learn has the
///   limit; the code is inferred from its name).
/// - It takes an administrator, else `ERROR_ACCESS_DENIED` (inferred).
/// - A root with no backslash at the end is `ERROR_INVALID_NAME`, a path that
///   is no root `ERROR_DIR_NOT_ROOT` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetVolumeLabelW(root: GuestPtr<u16>, label: GuestPtr<u16>) -> u32 {
    boolean(set_label(root, label))
}

/// `BOOL SetVolumeLabelA(LPCSTR lpRootPathName, LPCSTR lpVolumeName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetVolumeLabelA(root: GuestPtr<u8>, label: GuestPtr<u8>) -> u32 {
    boolean(set_label(root, label))
}

// ------------------------------------------------------ the mounted folders

/// A search of mounted folders: their names, each with a NUL, and where the next
/// one begins.
struct Folders {
    names: Units,
    next: usize,
}

static SEARCHES: Slots<Folders, FolderSearch> = Slots::new(Slots::<Folders, FolderSearch>::MANY);

/// The name of `names` that begins at `at`, with its NUL.
fn name_at(names: &[u16], at: usize) -> R<&[u16]> {
    names.get(at..).and_then(|rest| rest.split_inclusive(|&c| c == 0).next()).ok_or(NO_MORE_FILES)
}

/// `name` in the program's character, if it fits in `room`.
fn fitting<T: Char>(name: &[u16], room: GuestSlice<T>) -> R<alloc::vec::Vec<T, ProcessHeap>> {
    let name = T::of(name)?;
    if room.is_null() || name.len() > room.len() { Err(FILENAME_EXCED_RANGE) } else { Ok(name) }
}

/// The folders of `drive`'s volume where a volume is mounted, from its root:
/// `work\mnt\`.
fn folders(drive: u8) -> R<Units> {
    let mut n = 256;
    let list = loop {
        let mut b: Units = zeroed(n)?;
        let mut needed = 0u32;
        let to = GuestSlice::new(ptr::start_of_mut(&mut b), n);
        let null = GuestPtr::null();
        let status = imports::minwine_dos_devices(
            op::MOUNTS,
            null,
            null,
            to.ptr().cast(),
            to.byte_len() as u32,
            GuestPtr::of(&mut needed),
        );
        let units = needed as usize / 2;
        if status == NtStatus::BUFFER_TOO_SMALL && units > n {
            n = units;
            continue;
        }
        check(status)?;
        b.truncate(units);
        break b;
    };
    let mut out: Units = copied(&[], list.len())?;
    // Pairs of a folder and the letter of what is mounted there.
    for f in list.split_inclusive(|&c| c == 0).take_while(|s| s.len() > 1).step_by(2) {
        if f[0] & !0x20 == u16::from(drive) {
            out.extend_from_slice(&f[3..]);
        }
    }
    Ok(out)
}

/// Begin a search of the volume at the path `root` and write the first folder
/// into `room`.
fn first_folder<T: Char>(root: GuestPtr<T>, room: GuestSlice<T>) -> R<FolderSearch> {
    let root = given(root)?;
    touch!(root);
    text::touch_room(room);
    let root = Text::new(root)?;
    let units = root.units().iter().copied();
    let drive = match vol::mount_point(units.clone()) {
        MountPoint::Volume(d) => d,
        MountPoint::Other if vol::is_guid_path_form(units) => return Err(Win32::FILE_NOT_FOUND),
        _ => return Err(Win32::INVALID_NAME),
    };
    if !elevated() {
        return Err(Win32::ACCESS_DENIED);
    }
    let names = folders(drive)?;
    let first = name_at(&names, 0)?;
    let (next, name) = (first.len(), fitting(first, room)?);
    let search = SEARCHES.insert(Folders { names, next }).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    text::put(room.ptr(), &name);
    Ok(search)
}

/// `HANDLE FindFirstVolumeMountPointW(LPCWSTR lpszRootPathName, LPWSTR
/// lpszVolumeMountPoint, DWORD cchBufferLength)`: the mounted folders of a
/// volume, each from the volume's root (`work\mnt\`). The codes are inferred:
/// a program that is not run as an administrator `ERROR_ACCESS_DENIED`, a
/// volume with none `ERROR_NO_MORE_FILES`, a short buffer
/// `ERROR_FILENAME_EXCED_RANGE`.
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstVolumeMountPointW(root: GuestPtr<u16>, out: GuestPtr<u16>, size: u32) -> FolderSearch {
    or(first_folder(root, GuestSlice::new(out, size as usize)), FolderSearch::INVALID)
}

/// `HANDLE FindFirstVolumeMountPointA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstVolumeMountPointA(root: GuestPtr<u8>, out: GuestPtr<u8>, size: u32) -> FolderSearch {
    or(first_folder(root, GuestSlice::new(out, size as usize)), FolderSearch::INVALID)
}

/// The next folder of a search into `room`. A name that does not fit is given
/// again, and each to one thread.
fn next_folder<T: Char>(search: FolderSearch, room: GuestSlice<T>) -> R<()> {
    text::touch_room(room);
    let mut next: Units = empty();
    let name = loop {
        // Copied into memory that there is already: the table is locked.
        let (at, len) = SEARCHES.with(search, |folders| {
            let name = name_at(&folders.names, folders.next)?;
            next.clear();
            if name.len() <= next.capacity() {
                next.extend_from_slice(name);
            }
            R::Ok((folders.next, name.len()))
        })??;
        if next.is_empty() {
            next = copied(&[], len)?;
            continue;
        }
        let name = fitting(&next, room)?;
        // Unless another thread has had this one meanwhile.
        let ours = SEARCHES.with(search, |folders| {
            let ours = folders.next == at;
            folders.next += if ours { next.len() } else { 0 };
            ours
        });
        if ours? {
            break name;
        }
    };
    text::put(room.ptr(), &name);
    Ok(())
}

/// `BOOL FindNextVolumeMountPointW(HANDLE hFindVolumeMountPoint, LPWSTR
/// lpszVolumeMountPoint, DWORD cchBufferLength)`: `ERROR_NO_MORE_FILES` after
/// the last (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn FindNextVolumeMountPointW(search: FolderSearch, out: GuestPtr<u16>, size: u32) -> u32 {
    boolean(next_folder(search, GuestSlice::new(out, size as usize)))
}

/// `BOOL FindNextVolumeMountPointA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextVolumeMountPointA(search: FolderSearch, out: GuestPtr<u8>, size: u32) -> u32 {
    boolean(next_folder(search, GuestSlice::new(out, size as usize)))
}

/// `BOOL FindVolumeMountPointClose(HANDLE hFindVolumeMountPoint)`
#[unsafe(no_mangle)]
pub extern "system" fn FindVolumeMountPointClose(search: FolderSearch) -> u32 {
    boolean(SEARCHES.close(search).map(drop).map_err(Win32::from))
}
