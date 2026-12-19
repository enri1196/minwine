//! The `\KnownDlls` object directory (D984): `NtOpenDirectoryObject`,
//! `NtQueryDirectoryObject`, `NtOpenSymbolicLinkObject`,
//! `NtQuerySymbolicLinkObject`, and the image sections `NtOpenSection`
//! finds there.
//!
//! - Native run 50474286286 (Windows 26100) lists 43 sections and the
//!   symbolic link `KnownDllPath` (to `C:\Windows\System32`) in
//!   `\KnownDlls`, and opens `\KnownDlls32`. [`NAMES`] is that list, in the
//!   run's spelling. A name is in minwine's directory when the file it
//!   names is in the prefix's `C:\Windows\System32` (minwine's own guest
//!   DLLs, never a Windows file): looked up once per process, as Windows
//!   makes the directory once per boot.
//! - A section is made at its first open, from the System32 file, as
//!   `NtCreateSection(SEC_IMAGE)` makes one (D445), and kept for the life
//!   of the process: Windows' known-DLL sections are permanent objects.
//!   Each open hands out a handle to the same section.
//! - `\KnownDlls32` is empty: minwine has no 32-bit guests (plan §1).
//!   Other object directories and links are not modelled: opening one is
//!   `STATUS_NOT_IMPLEMENTED` (fail visibly).

use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::sync::{Arc, OnceLock};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, ObjectAttributes, Output};
use nt_types::abi::UnicodeString;
use nt_types::file::{OBJ_CASE_INSENSITIVE, OBJ_VALID_ATTRIBUTES, access as acc};
use nt_types::section as s;
use nt_types::sync::{directory, symbolic_link};
use nt_types::{Handle, NtStatus};

use crate::handles::FileObject;
use crate::sections::SectionObject;
use crate::waits::new_entry;
use crate::{Handled, NtLayer, Object, vfs};

/// The entries of `\KnownDlls` on Windows 26100 (run 50474286286), in its
/// spelling; [`LINK`] is the one symbolic link among them.
pub const NAMES: [&str; 44] = [
    "advapi32.dll",
    "bcryptPrimitives.dll",
    "clbcatq.dll",
    "combase.dll",
    "COMCTL32.dll",
    "COMDLG32.dll",
    "coml2.dll",
    "CRYPT32.dll",
    "difxapi.dll",
    "gdi32.dll",
    "gdi32full.dll",
    "gdiplus.dll",
    "IMAGEHLP.dll",
    "IMM32.dll",
    "kernel32.dll",
    "kernelbase.dll",
    LINK,
    "MSCTF.dll",
    "msvcp_win.dll",
    "MSVCRT.dll",
    "NORMALIZ.dll",
    "NSI.dll",
    "ntdll.dll",
    "ole32.dll",
    "OLEAUT32.dll",
    "PSAPI.DLL",
    "rpcrt4.dll",
    "sechost.dll",
    "Setupapi.dll",
    "SHCORE.dll",
    "SHELL32.dll",
    "SHLWAPI.dll",
    "ucrtbase.dll",
    "user32.dll",
    "win32u.dll",
    "WINTRUST.dll",
    "wintypes.dll",
    "WLDAP32.dll",
    "wow64.dll",
    "wow64base.dll",
    "wow64con.dll",
    "wow64cpu.dll",
    "wow64win.dll",
    "WS2_32.dll",
];

/// `\KnownDlls\KnownDllPath`.
pub const LINK: &str = "KnownDllPath";
/// Where `KnownDllPath` leads, as run 50474286286 returns it (its
/// `ReturnedLength` 40 counts the NUL).
pub const LINK_TARGET: &str = r"C:\Windows\System32";

/// The object directories this module serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    KnownDlls,
    KnownDlls32,
}

impl Dir {
    pub fn name(self) -> &'static str {
        match self {
            Dir::KnownDlls => r"\KnownDlls",
            Dir::KnownDlls32 => r"\KnownDlls32",
        }
    }
}

/// A handle's object of the namespace: a directory or the link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NsObject {
    Directory(Dir),
    /// `\KnownDlls\KnownDllPath`.
    Link,
}

impl NsObject {
    /// `NtQueryObject`'s type name ("SymbolicLink" observed in run
    /// 50474286286's listing; "Directory" is the type's documented name).
    pub fn type_name(self) -> &'static str {
        match self {
            NsObject::Directory(_) => "Directory",
            NsObject::Link => "SymbolicLink",
        }
    }

    /// The full NT name.
    pub fn name(self) -> String {
        match self {
            NsObject::Directory(d) => d.name().to_string(),
            NsObject::Link => format!(r"{}\{LINK}", Dir::KnownDlls.name()),
        }
    }

    /// The generic mapping of its type.
    pub fn mapping(self) -> &'static nt_types::sync::Mapping {
        match self {
            NsObject::Directory(_) => &directory::MAPPING,
            NsObject::Link => &symbolic_link::MAPPING,
        }
    }
}

/// What a name of this module's namespace names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolved {
    Object(NsObject),
    /// The known DLL `NAMES[i]`.
    Section(usize),
}

/// The process's known-DLL state.
#[derive(Debug, Default)]
pub struct KnownDlls {
    /// Which of [`NAMES`] are in the directory, looked up once.
    present: OnceLock<Vec<bool>>,
    /// The sections made so far, by index in [`NAMES`].
    sections: HashMap<usize, Arc<SectionObject>>,
}

impl KnownDlls {
    /// The section `NAMES[i]` made earlier, if any.
    pub(crate) fn section(&self, i: usize) -> Option<Arc<SectionObject>> {
        self.sections.get(&i).cloned()
    }

    /// Keep `object` as `NAMES[i]`'s section, unless another open made it
    /// first: the one kept.
    pub(crate) fn keep(&mut self, i: usize, object: SectionObject) -> Arc<SectionObject> {
        self.sections.entry(i).or_insert_with(|| Arc::new(object)).clone()
    }
}

/// The System32 path of `name`.
fn system32_path(name: &str) -> Result<crate::NtPath, NtStatus> {
    vfs::normalize_absolute(&format!(r"\??\C:\Windows\System32\{name}"))
}

/// Which of [`NAMES`] are in this process's `\KnownDlls`: the link, and
/// each name whose System32 file exists.
fn present(b: &NtLayer) -> &[bool] {
    b.known_dlls.present.get_or_init(|| {
        NAMES
            .iter()
            .map(|&n| n == LINK || system32_path(n).and_then(|p| b.vfs.stat(&p)).is_ok_and(|m| m.is_file()))
            .collect()
    })
}

/// `a` and `b` as names compare: exactly, or by upcased UTF-16 units.
fn same(a: &str, b: &str, case_insensitive: bool) -> bool {
    if !case_insensitive {
        return a == b;
    }
    a.encode_utf16().map(rtl::case::upcase).eq(b.encode_utf16().map(rtl::case::upcase))
}

/// `leaf` in `dir` (D984): an empty leaf is `STATUS_OBJECT_NAME_INVALID`, a
/// path below it `STATUS_OBJECT_PATH_NOT_FOUND` (both inferred: no object
/// in either directory is a directory), a name it lacks
/// `STATUS_OBJECT_NAME_NOT_FOUND` (observed: `version.dll`, `ntdll`, and
/// `NTDLL.DLL` without `OBJ_CASE_INSENSITIVE`).
fn lookup(b: &NtLayer, dir: Dir, leaf: &str, case_insensitive: bool) -> Result<Resolved, NtStatus> {
    if leaf.is_empty() {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    if leaf.contains('\\') {
        return Err(NtStatus::OBJECT_PATH_NOT_FOUND);
    }
    if dir == Dir::KnownDlls32 {
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    }
    let present = present(b);
    let i = NAMES
        .iter()
        .enumerate()
        .position(|(i, n)| present[i] && same(n, leaf, case_insensitive))
        .ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    Ok(if NAMES[i] == LINK { Resolved::Object(NsObject::Link) } else { Resolved::Section(i) })
}

/// What `oa` names in this module's namespace: `None` for a name outside
/// it, which the caller handles as before. The directory part of an
/// absolute name compares without case, as minwine's other object
/// directories do (inferred).
pub(crate) fn resolve(b: &NtLayer, oa: &ObjectAttributes) -> Result<Option<Resolved>, NtStatus> {
    let ci = oa.attributes & OBJ_CASE_INSENSITIVE != 0;
    if oa.root != Handle::NULL {
        if oa.root.is_pseudo() {
            return Ok(None);
        }
        let Ok(e) = b.handles.get(oa.root) else { return Ok(None) };
        let Object::Namespace(NsObject::Directory(dir)) = e.object else { return Ok(None) };
        if oa.attributes & !OBJ_VALID_ATTRIBUTES != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        // Relative to a directory: the handle must allow traversal
        // (inferred, DIRECTORY_TRAVERSE's purpose).
        if e.access.0 & directory::TRAVERSE == 0 {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let name = vfs::utf16_name(oa.name.as_deref().unwrap_or(&[]))?;
        if name.is_empty() {
            return Ok(Some(Resolved::Object(NsObject::Directory(dir))));
        }
        if name.starts_with('\\') {
            return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
        }
        return lookup(b, dir, &name, ci).map(Some);
    }
    let Some(units) = oa.name.as_deref() else { return Ok(None) };
    let Ok(name) = vfs::utf16_name(units) else { return Ok(None) };
    for dir in [Dir::KnownDlls32, Dir::KnownDlls] {
        let d = dir.name();
        if !name.get(..d.len()).is_some_and(|h| h.eq_ignore_ascii_case(d)) {
            continue;
        }
        let rest = &name[d.len()..];
        let leaf = rest.strip_prefix('\\');
        if !rest.is_empty() && leaf.is_none() {
            continue;
        }
        if oa.attributes & !OBJ_VALID_ATTRIBUTES != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        return match leaf {
            None => Ok(Some(Resolved::Object(NsObject::Directory(dir)))),
            Some(leaf) => lookup(b, dir, leaf, ci).map(Some),
        };
    }
    Ok(None)
}

/// The access a handle to `object` gets for `access`, or
/// `STATUS_ACCESS_DENIED`. Native run 50474286286 grants each of the
/// section's `SECTION_MAP_READ`, `SECTION_MAP_EXECUTE`, `SECTION_QUERY` and
/// `SECTION_MAP_WRITE` and refuses `SECTION_ALL_ACCESS` and zero. Which
/// right of `SECTION_ALL_ACCESS` the DACL refuses, the directory's and the
/// link's rights, and `MAXIMUM_ALLOWED` granting what is allowed, are
/// inferred: the read-side rights and `READ_CONTROL` are allowed.
fn grant(allowed: u32, mapping: &nt_types::sync::Mapping, access: u32) -> Result<u32, NtStatus> {
    let max = access & acc::MAXIMUM_ALLOWED != 0;
    let want = mapping.map(access & !acc::MAXIMUM_ALLOWED);
    if want & !allowed != 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let granted = if max { want | allowed } else { want };
    if granted == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(granted)
}

/// The rights a known-DLL section's handle may have.
const SECTION_ALLOWED: u32 = acc::READ_CONTROL | s::QUERY | s::MAP_READ | s::MAP_EXECUTE | s::MAP_WRITE;
const DIRECTORY_ALLOWED: u32 = acc::READ_CONTROL | directory::QUERY | directory::TRAVERSE;
const LINK_ALLOWED: u32 = acc::READ_CONTROL | symbolic_link::QUERY;

/// `NtOpenDirectoryObject` (`link` false) and `NtOpenSymbolicLinkObject`
/// (`link` true).
pub(crate) fn open(
    b: &mut NtLayer,
    link: bool,
    handle_out: GuestPtr<Handle>,
    access: u32,
    oa: &ObjectAttributes,
) -> Result<NtReply, NtStatus> {
    let resolved = match resolve(b, oa)? {
        Some(r) => r,
        None => {
            if oa.attributes & !OBJ_VALID_ATTRIBUTES != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if oa.root != Handle::NULL {
                // Relative to a handle that is no directory of this module.
                if !oa.root.is_pseudo() {
                    b.handles.get(oa.root)?;
                }
                return Err(NtStatus::OBJECT_TYPE_MISMATCH);
            }
            let name = oa.name.as_deref().map(vfs::utf16_name).transpose()?.unwrap_or_default();
            if !name.starts_with('\\') {
                return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
            }
            // Another directory or link of the object namespace: not
            // modelled (D984), fail visibly.
            return Err(NtStatus::NOT_IMPLEMENTED);
        }
    };
    let object = match (resolved, link) {
        (Resolved::Object(o @ NsObject::Directory(_)), false) | (Resolved::Object(o @ NsObject::Link), true) => o,
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    let allowed = if link { LINK_ALLOWED } else { DIRECTORY_ALLOWED };
    let granted = grant(allowed, object.mapping(), access)?;
    let handle = b.handles.insert_entry(new_entry(Object::Namespace(object), granted, oa.attributes))?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The object of `h` as `want` needs it, with `right`.
fn object_of(b: &NtLayer, h: Handle, link: bool, right: u32) -> Result<NsObject, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let o = match e.object {
        Object::Namespace(o @ NsObject::Link) if link => o,
        Object::Namespace(o @ NsObject::Directory(_)) if !link => o,
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    if e.access.0 & right == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(o)
}

/// `NtQuerySymbolicLinkObject`: the target, with its NUL when
/// `MaximumLength` holds it; `ReturnedLength` counts the NUL (observed:
/// 40 for the 19 characters). A `MaximumLength` short of that is
/// `STATUS_BUFFER_TOO_SMALL` with `ReturnedLength` (inferred).
pub(crate) fn query_link(
    b: &NtLayer,
    link: Handle,
    target: GuestPtr<UnicodeString>,
    maximum_length: u16,
    buffer: u64,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    object_of(b, link, true, symbolic_link::QUERY)?;
    let units: Vec<u16> = LINK_TARGET.encode_utf16().collect();
    let length = 2 * units.len();
    let needed = length + 2;
    let mut outputs = Vec::new();
    if usize::from(maximum_length) < needed {
        if let Some(rl) = return_length {
            outputs.push(Output::u32(rl, needed as u32));
        }
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    let mut text = crate::objects::utf16_le(&units);
    text.extend([0, 0]);
    outputs.push(Output::new(buffer, text));
    outputs.push(Output::new(target.addr(), (length as u16).to_le_bytes().to_vec()));
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, needed as u32));
    }
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// The entries of `dir`: (name, type name), in [`NAMES`]' order.
fn entries(b: &NtLayer, dir: Dir) -> Vec<(&'static str, &'static str)> {
    if dir == Dir::KnownDlls32 {
        return Vec::new();
    }
    let present = present(b);
    NAMES
        .iter()
        .enumerate()
        .filter(|(i, _)| present[*i])
        .map(|(_, &n)| (n, if n == LINK { "SymbolicLink" } else { "Section" }))
        .collect()
}

/// The arguments of `NtQueryDirectoryObject`.
#[derive(Debug)]
pub(crate) struct QueryDirectory {
    pub directory: Handle,
    pub buffer: u64,
    pub length: u32,
    pub single: bool,
    pub restart: bool,
    pub context_ptr: GuestPtr<u32>,
    pub context: u32,
    pub return_length: Option<GuestPtr<u32>>,
}

/// `NtQueryDirectoryObject` (D984). The buffer's layout, inferred from the
/// documented `OBJECT_DIRECTORY_INFORMATION` (only the first entry's two
/// strings are observed): the entries, then a zeroed one, then each
/// entry's name and type name with their NULs, which the entries point to.
/// `Context` is the index of the next entry; `RestartScan` starts at 0.
/// No entry left is `STATUS_NO_MORE_ENTRIES` (observed); the first entry
/// too big for the buffer `STATUS_BUFFER_TOO_SMALL` with `ReturnLength`
/// its size, and entries left over after a full buffer
/// `STATUS_MORE_ENTRIES` (both inferred).
pub(crate) fn query_directory(b: &NtLayer, q: QueryDirectory) -> Result<NtReply, NtStatus> {
    let NsObject::Directory(dir) = object_of(b, q.directory, false, directory::QUERY)? else {
        unreachable!("a directory")
    };
    let all = entries(b, dir);
    let start = if q.restart { 0 } else { q.context as usize };
    let Some(rest) = all.get(start..).filter(|r| !r.is_empty()) else {
        return Ok(NtReply::Status(NtStatus::NO_MORE_ENTRIES));
    };
    let max = if q.single { 1 } else { rest.len() };
    let text = |s: &str| 2 * (s.encode_utf16().count() + 1);
    let size_of = |n: usize| -> usize {
        (n + 1) * directory::ENTRY_SIZE + rest[..n].iter().map(|(a, t)| text(a) + text(t)).sum::<usize>()
    };
    let mut n = 0;
    while n < max && size_of(n + 1) <= q.length as usize {
        n += 1;
    }
    if n == 0 {
        let outputs = q.return_length.map(|rl| Output::u32(rl, size_of(1) as u32)).into_iter().collect();
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    let mut head = Vec::with_capacity((n + 1) * directory::ENTRY_SIZE);
    let mut strings = Vec::new();
    let mut at = q.buffer + ((n + 1) * directory::ENTRY_SIZE) as u64;
    for (name, ty) in &rest[..n] {
        for s in [name, ty] {
            let units: Vec<u16> = s.encode_utf16().collect();
            head.extend(guest_mem::to_bytes(&crate::objects::self_relative(units.len(), at, 2, false)));
            strings.extend(crate::objects::utf16_le(&units));
            strings.extend([0, 0]);
            at += 2 * (units.len() as u64 + 1);
        }
    }
    head.resize((n + 1) * directory::ENTRY_SIZE, 0);
    head.extend(strings);
    let total = head.len() as u32;
    let status = if n < rest.len() && !q.single { NtStatus::MORE_ENTRIES } else { NtStatus::SUCCESS };
    let mut outputs = vec![Output::new(q.buffer, head), Output::u32(q.context_ptr, (start + n) as u32)];
    if let Some(rl) = q.return_length {
        outputs.push(Output::u32(rl, total));
    }
    Ok(NtReply::Out { status, outputs })
}

/// `NtOpenSection` of a name in this module's namespace: a handle to the
/// known DLL's section, made at the first open (D984).
pub(crate) fn open_section(
    b: &mut NtLayer,
    resolved: Resolved,
    handle_out: GuestPtr<Handle>,
    access: u32,
    attributes: u32,
) -> Result<Handled, NtStatus> {
    let Resolved::Section(i) = resolved else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let granted = grant(SECTION_ALLOWED, &s::MAPPING, access)?;
    if let Some(object) = b.known_dlls.section(i) {
        let handle = b.handles.insert_entry(new_entry(Object::Section(object), granted, attributes))?;
        return Ok(Handled::Reply(NtReply::Handle {
            status: NtStatus::SUCCESS,
            handle,
            handle_out,
            extra: Vec::new(),
        }));
    }
    // The file, opened as the loader opens an image: read and execute,
    // sharing read and delete. Its record in the prefix's share catalog
    // gives way to the image's (D445) when the section is made.
    let path = system32_path(NAMES[i])?;
    let mode = vfs::OpenMode {
        disposition: nt_types::file::disposition::FILE_OPEN,
        directory: false,
        non_directory: true,
        read: true,
        write: false,
        keep_name: false,
    };
    let opened = b.vfs.open(&path, &mode)?;
    let cat = b.catalog()?;
    let id = (opened.meta.dev(), opened.meta.ino());
    let file_access = acc::FILE_READ_DATA | acc::FILE_EXECUTE | acc::SYNCHRONIZE;
    let share = nt_types::file::share::READ | nt_types::file::share::DELETE;
    let rec = cat.open(id, file_access, share, None).map_err(|r| match r {
        crate::share::Refused::Status(s) => s,
        crate::share::Refused::Gone => NtStatus::OBJECT_NAME_NOT_FOUND,
    })?;
    let mut file = FileObject::new(opened.file, path, false, 0, None);
    file.opened_access = file_access;
    file.share_access = share;
    file.io = b.io_locks.for_key(id);
    file.share = Some(rec);
    file.ranges.know(id.0, id.1);
    let name = format!(r"{}\{}", Dir::KnownDlls.name(), NAMES[i]);
    Ok(Handled::Block(crate::Blocking::Section(crate::sections::known_op(
        b,
        i,
        Arc::new(file),
        (cat, id),
        name,
        granted,
        attributes,
        handle_out,
    ))))
}
