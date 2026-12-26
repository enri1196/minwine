//! Volumes and mounted folders (M11, D1304): kernel32's own functions over
//! kernelbase's and ntdll's. What they change is the prefix's: a label, or a
//! folder of C: where a volume of minwine's is mounted. The host's labels and
//! mounts are not touched.

use alloc::vec::Vec;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{IoStatusBlock, ObjectAttributes};
use nt_types::file::{access as acc, fs_class, fsctl, options as opt, reparse, share};
use nt_types::volume::op;
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};
use rtl::volume::{self as vol, MountPoint};

use crate::imports::{self, HeapBlock, ProcessHeap};
use crate::nt::{NtPath, bool_of, err, fail};

const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const OBJ_CASE_INSENSITIVE: u32 = 0x40;
/// `CP_ACP`.
const ACP: u32 = 0;

type Units = Vec<u16, ProcessHeap>;

/// `n` zeros on the process heap.
fn zeros(n: usize) -> Option<Units> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

/// Call `f` with the ANSI string at `s` as UTF-16.
fn with(s: Ptr, f: impl FnOnce(Ptr) -> u32) -> u32 {
    match crate::wide(wide(s)) {
        Ok(w) => f(narrow(w.as_ref().map_or(0, HeapBlock::addr))),
        Err(()) => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// Store the units `text`, NULs included, in the ANSI code page in the `size`
/// bytes at `out` when they fit: the bytes they take.
fn to_ansi(text: &[u16], out: u64, size: u32) -> u32 {
    let (at, n) = (text.as_ptr() as u64, text.len() as i32);
    let need = imports::WideCharToMultiByte(ACP, 0, at, n, 0, 0, 0, 0);
    if need > 0 && need as u32 <= size && out != 0 {
        imports::WideCharToMultiByte(ACP, 0, at, n, out, need, 0, 0);
    }
    need as u32
}

/// Is the process's token elevated (`TokenElevation`)?
fn elevated() -> bool {
    const TOKEN_QUERY: u32 = 8;
    const TOKEN_ELEVATION: u32 = 20;
    const CURRENT_PROCESS: u64 = u64::MAX;
    let (mut token, mut elevated, mut n) = (0u64, 0u32, 0u32);
    if imports::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, addr_of(&mut token)) != 0 {
        return false;
    }
    let s = imports::NtQueryInformationToken(token, TOKEN_ELEVATION, addr_of(&mut elevated), 4, addr_of(&mut n));
    imports::NtClose(token);
    s == 0 && elevated != 0
}

/// Open the directory at the DOS path `path`, or its status.
fn open(path: u64, access: u32, options: u32) -> Result<u64, u32> {
    let mut path = NtPath::new(path)?;
    let mut oa = ObjectAttributes::new(addr_of(&mut path.us), OBJ_CASE_INSENSITIVE);
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    let options =
        options | opt::FILE_DIRECTORY_FILE | opt::FILE_OPEN_FOR_BACKUP_INTENT | opt::FILE_SYNCHRONOUS_IO_NONALERT;
    let access = access | acc::SYNCHRONIZE;
    let s = imports::NtOpenFile(addr_of(&mut h), access, addr_of(&mut oa), addr_of(&mut iosb), share::VALID, options);
    if s != 0 { Err(s) } else { Ok(h) }
}

/// `BOOL DefineDosDeviceA(DWORD dwFlags, LPCSTR lpDeviceName, LPCSTR
/// lpTargetPath)`
#[unsafe(no_mangle)]
pub extern "system" fn DefineDosDeviceA(flags: u32, name: Ptr, target: Ptr) -> u32 {
    with(name, |n| with(target, |t| imports::DefineDosDeviceW(flags, wide(n), wide(t))))
}

/// `BOOL DeleteVolumeMountPointA(LPCSTR lpszVolumeMountPoint)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteVolumeMountPointA(mount: Ptr) -> u32 {
    with(mount, |m| imports::DeleteVolumeMountPointW(wide(m)))
}

/// The volume's GUID path `f` stores, copied to the `size` bytes at `out`:
/// false, with the error, when there is no room or no path. The path is ASCII.
fn guid_path(out: Ptr, size: u32, f: impl FnOnce(u64, u32) -> bool) -> bool {
    let mut path = [0u16; vol::GUID_PATH_LEN + 1];
    // As much room as the caller has, so that kernelbase judges it.
    let at = if out == narrow(0) { 0 } else { addr_of(&mut path) };
    if !f(at, size.min(path.len() as u32)) {
        return false;
    }
    let out = GuestPtr::<u8>::new(wide(out));
    path.iter().enumerate().for_each(|(i, &c)| out.add(i).write(c as u8));
    true
}

/// `HANDLE FindFirstVolumeA(LPSTR lpszVolumeName, DWORD cchBufferLength)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstVolumeA(out: Ptr, size: u32) -> u64 {
    let mut h = INVALID_HANDLE_VALUE;
    guid_path(out, size, |at, n| {
        h = imports::FindFirstVolumeW(at, n);
        h != INVALID_HANDLE_VALUE
    });
    h
}

/// `BOOL FindNextVolumeA(HANDLE hFindVolume, LPSTR lpszVolumeName, DWORD
/// cchBufferLength)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextVolumeA(h: SPtr, out: Ptr, size: u32) -> u32 {
    guid_path(out, size, |at, n| imports::FindNextVolumeW(wide_s(h), at, n) != 0).into()
}

/// `BOOL GetVolumeNameForVolumeMountPointA(LPCSTR lpszVolumeMountPoint, LPSTR
/// lpszVolumeName, DWORD cchBufferLength)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeNameForVolumeMountPointA(mount: Ptr, out: Ptr, size: u32) -> u32 {
    with(mount, |m| {
        guid_path(out, size, |at, n| imports::GetVolumeNameForVolumeMountPointW(wide(m), at, n) != 0).into()
    })
}

/// `BOOL GetVolumePathNamesForVolumeNameA(LPCSTR lpszVolumeName, LPCH
/// lpszVolumePathNames, DWORD cchBufferLength, PDWORD lpcchReturnLength)`: as
/// the wide one; the lengths are in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNamesForVolumeNameA(name: Ptr, out: Ptr, size: u32, ret: Ptr) -> u32 {
    const MORE_DATA: u32 = 234;
    with(name, |name| {
        let mut need = 64u32;
        let list = loop {
            let Some(mut v) = zeros(need as usize) else { return fail(err::NOT_ENOUGH_MEMORY) };
            let room = need;
            let at = v.as_mut_ptr() as u64;
            if imports::GetVolumePathNamesForVolumeNameW(wide(name), at, room, addr_of(&mut need)) != 0 {
                v.truncate(need as usize);
                break v;
            }
            if imports::GetLastError() != MORE_DATA || need <= room {
                return 0;
            }
        };
        let (out, ret) = (wide(out), GuestPtr::<u32>::new(wide(ret)));
        let total = to_ansi(&list, 0, 0);
        if !ret.is_null() {
            ret.write(total);
        }
        if out != 0 && size >= total {
            to_ansi(&list, out, size);
            return 1;
        }
        // The whole strings that fit.
        let mut left = if out == 0 { 0 } else { size };
        let mut at = GuestPtr::<u8>::new(out);
        for s in list.split_inclusive(|&c| c == 0) {
            let n = to_ansi(s, at.addr(), left);
            if n > left {
                break;
            }
            left -= n;
            at = at.add(n as usize);
        }
        fail(MORE_DATA)
    })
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
pub extern "system" fn SetVolumeMountPointW(mount: Ptr, volume: Ptr) -> u32 {
    let (mount, volume) = (wide(mount), wide(volume));
    if mount == 0 || volume == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let units = ptr::units(mount, ptr::wcslen(mount));
    let volume = ptr::units(volume, ptr::wcslen(volume)).iter().copied();
    if vol::mount_point(units.iter().copied()) == MountPoint::NoTrailingBackslash {
        return fail(err::INVALID_NAME);
    }
    let Some(drive) = vol::drive_of_guid_path(volume.clone()) else {
        return fail(if vol::is_guid_path_form(volume) { err::FILE_NOT_FOUND } else { err::INVALID_NAME });
    };
    if !elevated() {
        return fail(err::ACCESS_DENIED);
    }
    let units = units.strip_prefix(&[0x5c, 0x5c, 0x3f, 0x5c]).unwrap_or(units);
    if matches!(*units, [_, c, _] if c == u16::from(b':')) {
        guest_common::log::log(&[b"SetVolumeMountPoint: the volumes keep the letters C: and Z:"]);
        return fail(err::INVALID_PARAMETER);
    }
    let access = acc::FILE_READ_ATTRIBUTES | acc::FILE_WRITE_ATTRIBUTES;
    let h = match open(mount, access, opt::FILE_OPEN_REPARSE_POINT) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let mut tag = [0u32; 2];
    let mut iosb = IoStatusBlock::default();
    let (at, n) = (addr_of(&mut tag), size_of_val(&tag) as u32);
    let class = nt_types::file::info_class::FILE_ATTRIBUTE_TAG_INFORMATION;
    if imports::NtQueryInformationFile(h, addr_of(&mut iosb), at, n, class) == 0 && tag[1] != 0 {
        imports::NtClose(h);
        return fail(err::DIR_NOT_EMPTY);
    }
    let s = mount_in(h, drive);
    imports::NtClose(h);
    if s == NtStatus::NOT_SUPPORTED.to_raw() {
        guest_common::log::log(&[b"SetVolumeMountPoint: only a folder of C: can be a mounted folder"]);
    }
    bool_of(s)
}

/// Make the open folder `h` a mounted folder of `drive`'s volume.
fn mount_in(h: u64, drive: u8) -> u32 {
    let path = vol::guid_path(drive);
    // The tag, the length of what follows the 8 bytes of the header, and
    // where the two names are: `\??\Volume{...}\` with a NUL, and none.
    let n = 2 * path.len() as u16;
    let tag = reparse::TAG_MOUNT_POINT;
    let head = [tag as u16, (tag >> 16) as u16, 8 + n + 4, 0, 0, n, n + 2, 0];
    let Some(mut b) = zeros(head.len() + path.len() + 2) else { return NtStatus::NO_MEMORY.to_raw() };
    b[..head.len()].copy_from_slice(&head);
    b[head.len()..][..path.len()].copy_from_slice(&path);
    b[head.len() + 1] = b'?'.into();
    let mut iosb = IoStatusBlock::default();
    let (at, n) = (b.as_mut_ptr() as u64, 2 * b.len() as u32);
    imports::NtFsControlFile(h, 0, 0, 0, addr_of(&mut iosb), fsctl::SET_REPARSE_POINT, at, n, 0, 0)
}

/// `BOOL SetVolumeMountPointA(LPCSTR lpszVolumeMountPoint, LPCSTR
/// lpszVolumeName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetVolumeMountPointA(mount: Ptr, volume: Ptr) -> u32 {
    with(mount, |m| with(volume, |v| SetVolumeMountPointW(m, v)))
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
pub extern "system" fn SetVolumeLabelW(root: Ptr, label: Ptr) -> u32 {
    const NOT_A_REPARSE_POINT: u32 = 4390;
    let mut current = [0u16; 4];
    let root = match wide(root) {
        0 => {
            let Some(mut path) = zeros(0x8000) else { return fail(err::NOT_ENOUGH_MEMORY) };
            let at = path.as_mut_ptr() as u64;
            let n = imports::GetCurrentDirectoryW(0x8000, at);
            if n == 0 || imports::GetVolumePathNameW(at, at, 0x8000) == 0 {
                return 0;
            }
            current.copy_from_slice(&path[..4]);
            // A folder a volume is mounted in is longer: its volume is found
            // by its own path.
            if current[3] != 0 {
                return label_at(at, wide(label));
            }
            addr_of(&mut current)
        }
        r => r,
    };
    if label_at(root, wide(label)) != 0 {
        return 1;
    }
    if imports::GetLastError() == NOT_A_REPARSE_POINT { fail(err::DIR_NOT_ROOT) } else { 0 }
}

/// Give the volume at the root `root` the label at `label`.
fn label_at(root: u64, label: u64) -> u32 {
    let mut path = [0u16; vol::GUID_PATH_LEN + 1];
    if imports::GetVolumeNameForVolumeMountPointW(root, addr_of(&mut path), path.len() as u32) == 0 {
        return 0;
    }
    if !elevated() {
        return fail(err::ACCESS_DENIED);
    }
    let n = if label == 0 { 0 } else { ptr::wcslen(label) };
    // One unit past the limit is enough for the refusal.
    let text = ptr::units(label, n.min(nt_types::volume::MAX_LABEL + 1));
    // FILE_FS_LABEL_INFORMATION: the bytes of the label, then the label.
    let mut info = [0u16; nt_types::volume::MAX_LABEL + 3];
    info[0] = 2 * text.len() as u16;
    info[2..][..text.len()].copy_from_slice(text);
    let h = match open(addr_of(&mut path), acc::FILE_WRITE_DATA, 0) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let mut iosb = IoStatusBlock::default();
    let n = 4 + 2 * text.len() as u32;
    let s = imports::NtSetVolumeInformationFile(h, addr_of(&mut iosb), addr_of(&mut info), n, fs_class::LABEL);
    imports::NtClose(h);
    bool_of(s)
}

/// `BOOL SetVolumeLabelA(LPCSTR lpRootPathName, LPCSTR lpVolumeName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetVolumeLabelA(root: Ptr, label: Ptr) -> u32 {
    with(root, |r| with(label, |l| SetVolumeLabelW(r, l)))
}

// ------------------------------------------------------ the mounted folders

/// Marks a live find handle.
const MAGIC: u64 = 0x504D_4E49_4D57_0001;

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// A mounted folder find handle: a process-heap block whose address is
    /// the handle, this header followed by the folders' names, each with a
    /// NUL, as units.
    #[repr(C)]
    struct FolderFind {
        /// [`MAGIC`] while the handle is live.
        magic: u64 = 0,
        /// Where the next name begins, and where they end, in units.
        next: u64 = 8,
        end: u64 = 16,
    }
}

fn find_of(h: u64) -> Option<GuestPtr<FolderFind>> {
    let find = GuestPtr::<FolderFind>::new(h);
    let live = h != 0 && h != INVALID_HANDLE_VALUE && h.is_multiple_of(8);
    (live && field!(find, FolderFind.magic).read() == MAGIC).then_some(find)
}

/// Hand the next name, with its NUL, to `put`, and go on when it is taken.
fn next_folder(find: GuestPtr<FolderFind>, put: impl FnOnce(&[u16]) -> bool) -> Result<(), u32> {
    let next = field!(find, FolderFind.next);
    let (at, end) = (next.read(), field!(find, FolderFind.end).read());
    if at >= end {
        return Err(err::NO_MORE_FILES);
    }
    let name = find.add(1).cast::<u16>().add(at as usize).addr();
    let name = ptr::units(name, ptr::wcslen(name) + 1);
    if !put(name) {
        return Err(err::FILENAME_EXCED_RANGE);
    }
    next.write(at + name.len() as u64);
    Ok(())
}

/// The folders of `drive`'s volume where a volume is mounted, from its root:
/// `work\mnt\`.
fn folders(drive: u8) -> Result<Units, u32> {
    let mut n = 256usize;
    let list = loop {
        let mut b = zeros(n).ok_or(err::NOT_ENOUGH_MEMORY)?;
        let (mut needed, at) = (0u32, b.as_mut_ptr() as u64);
        let s = imports::minwine_dos_devices(op::MOUNTS, 0, 0, at, 2 * n as u32, addr_of(&mut needed));
        let units = needed as usize / 2;
        if s == NtStatus::BUFFER_TOO_SMALL.to_raw() && units > n {
            n = units;
            continue;
        }
        if s != 0 {
            return Err(imports::RtlNtStatusToDosError(s));
        }
        b.truncate(units);
        break b;
    };
    let mut out = zeros(0).ok_or(err::NOT_ENOUGH_MEMORY)?;
    out.try_reserve(list.len()).map_err(|_| err::NOT_ENOUGH_MEMORY)?;
    // Pairs of a folder and the letter of what is mounted there.
    for f in list.split_inclusive(|&c| c == 0).take_while(|s| s.len() > 1).step_by(2) {
        if f[0] & !0x20 == u16::from(drive) {
            out.extend_from_slice(&f[3..]);
        }
    }
    Ok(out)
}

/// Begin a search of the volume at the path `root` and hand the first folder
/// to `put`.
fn first_folder(root: u64, put: impl FnOnce(&[u16]) -> bool) -> Result<u64, u32> {
    if root == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    let units = ptr::units(root, ptr::wcslen(root)).iter().copied();
    let drive = match vol::mount_point(units.clone()) {
        MountPoint::Volume(d) => d,
        MountPoint::Other if vol::is_guid_path_form(units) => return Err(err::FILE_NOT_FOUND),
        _ => return Err(err::INVALID_NAME),
    };
    if !elevated() {
        return Err(err::ACCESS_DENIED);
    }
    let names = folders(drive)?;
    let head = size_of::<FolderFind>() as u64;
    let block = HeapBlock::new(head + 2 * names.len() as u64).ok_or(err::NOT_ENOUGH_MEMORY)?;
    let find = GuestPtr::<FolderFind>::new(block.addr());
    field!(find, FolderFind.magic).write(MAGIC);
    field!(find, FolderFind.next).write(0);
    field!(find, FolderFind.end).write(names.len() as u64);
    ptr::copy(find.add(1).addr(), names.as_ptr() as u64, 2 * names.len() as u64);
    next_folder(find, put)?;
    // The handle, until `FindVolumeMountPointClose`.
    Ok(block.into_raw())
}

fn store(name: &[u16], out: Ptr, size: u32) -> bool {
    let fits = wide(out) != 0 && name.len() <= size as usize;
    if fits {
        ptr::copy(wide(out), name.as_ptr() as u64, 2 * name.len() as u64);
    }
    fits
}

fn handle(found: Result<u64, u32>) -> u64 {
    found.unwrap_or_else(|e| {
        fail(e);
        INVALID_HANDLE_VALUE
    })
}

/// `HANDLE FindFirstVolumeMountPointW(LPCWSTR lpszRootPathName, LPWSTR
/// lpszVolumeMountPoint, DWORD cchBufferLength)`: the mounted folders of a
/// volume, each from the volume's root (`work\mnt\`). The codes are inferred:
/// a program that is not run as an administrator `ERROR_ACCESS_DENIED`, a
/// volume with none `ERROR_NO_MORE_FILES`, a short buffer
/// `ERROR_FILENAME_EXCED_RANGE`.
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstVolumeMountPointW(root: Ptr, out: Ptr, size: u32) -> u64 {
    handle(first_folder(wide(root), |n| store(n, out, size)))
}

/// `HANDLE FindFirstVolumeMountPointA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstVolumeMountPointA(root: Ptr, out: Ptr, size: u32) -> u64 {
    match crate::wide(wide(root)) {
        Ok(r) => handle(first_folder(r.as_ref().map_or(0, HeapBlock::addr), |n| store_ansi(n, out, size))),
        Err(()) => handle(Err(err::NOT_ENOUGH_MEMORY)),
    }
}

fn store_ansi(name: &[u16], out: Ptr, size: u32) -> bool {
    wide(out) != 0 && to_ansi(name, wide(out), size) <= size
}

/// The next folder of the search `h`.
fn next(h: SPtr, put: impl FnOnce(&[u16]) -> bool) -> u32 {
    match find_of(wide_s(h)).ok_or(err::INVALID_HANDLE).and_then(|f| next_folder(f, put)) {
        Ok(()) => 1,
        Err(e) => fail(e),
    }
}

/// `BOOL FindNextVolumeMountPointW(HANDLE hFindVolumeMountPoint, LPWSTR
/// lpszVolumeMountPoint, DWORD cchBufferLength)`: `ERROR_NO_MORE_FILES` after
/// the last (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn FindNextVolumeMountPointW(h: SPtr, out: Ptr, size: u32) -> u32 {
    next(h, |n| store(n, out, size))
}

/// `BOOL FindNextVolumeMountPointA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextVolumeMountPointA(h: SPtr, out: Ptr, size: u32) -> u32 {
    next(h, |n| store_ansi(n, out, size))
}

/// `BOOL FindVolumeMountPointClose(HANDLE hFindVolumeMountPoint)`
#[unsafe(no_mangle)]
pub extern "system" fn FindVolumeMountPointClose(h: SPtr) -> u32 {
    let Some(find) = find_of(wide_s(h)) else { return fail(err::INVALID_HANDLE) };
    field!(find, FolderFind.magic).write(0);
    drop(HeapBlock::from_raw(find.addr()));
    1
}
