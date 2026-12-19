//! M11 (D984): `\KnownDlls` through the decoder over mock guest memory, as
//! native run 50474286286 of `m11_knowndlls_probe` shows it on Windows
//! 26100: the directory and its entries, `KnownDllPath`, the sections'
//! names, case and access, and the bad arguments. Statuses the run did not
//! show are marked "inferred" (D984 lists them).

use nt_types::abi::UnicodeString;
use nt_types::file::object_class as oc;
use nt_types::section::{self as s, sec};
use nt_types::sync::{directory as dir, symbolic_link as link};

use super::sections::{install_parser, tiny_image};
use super::*;

const CONTEXT: u64 = BUF + 0xA000; // NtQueryDirectoryObject's Context
const RETLEN: u64 = BUF + 0xA008; // and its ReturnLength
const TARGET: u64 = BUF + 0xA100; // NtQuerySymbolicLinkObject's UNICODE_STRING
const TEXT: u64 = BUF + 0xA200; // and its buffer
const QBUF: u64 = BUF + 0xB000; // NtQueryObject's and NtQuerySection's buffer
const QD: u32 = dir::QUERY | dir::TRAVERSE;
const SEC: u32 = s::MAP_READ | s::MAP_EXECUTE | s::QUERY;

/// A layer whose System32 holds images for `names` (minwine's own DLLs
/// stand in), other names absent.
fn layer(name: &str, names: &[&str]) -> T {
    install_parser();
    let t = T::new(name);
    for n in names {
        std::fs::write(t._dirs.path(&format!("system32/{n}")), tiny_image(0x8664, false, 0x1_8000_0000, 0x2022))
            .unwrap();
    }
    t
}

impl T {
    /// OBJECT_ATTRIBUTES at OA for `name` relative to `root`, with
    /// `attributes`.
    fn kd_name(&self, root: Handle, name: &str, attributes: u32) -> u64 {
        self.set_name(root.0, name);
        let oa = GuestPtr::<ObjectAttributes>::new(OA);
        self.m.write_pod(field!(oa, ObjectAttributes.attributes), &attributes).unwrap();
        OA
    }

    fn kd_open(&mut self, nr: Sysno, access: u32, oa: u64) -> (NtStatus, Handle) {
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(RawCall::new(nr, &[OUT, access as u64, oa]));
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn kd_open_dir(&mut self, name: &str, access: u32) -> (NtStatus, Handle) {
        let oa = self.kd_name(Handle::NULL, name, nt_types::file::OBJ_CASE_INSENSITIVE);
        self.kd_open(Sysno::NtOpenDirectoryObject, access, oa)
    }

    fn kd_open_section(&mut self, root: Handle, name: &str, access: u32, attributes: u32) -> (NtStatus, Handle) {
        let oa = self.kd_name(root, name, attributes);
        self.kd_open(Sysno::NtOpenSection, access, oa)
    }

    fn kd_query_dir(&mut self, h: Handle, len: u32, single: bool, restart: bool) -> NtStatus {
        self.m.write_u64(RETLEN, 0xFFFF_FFFF).unwrap();
        let args = [h.0, BUF, len as u64, single as u64, restart as u64, CONTEXT, RETLEN];
        self.call(RawCall::new(Sysno::NtQueryDirectoryObject, &args))
    }

    fn kd_string(&self, at: u64) -> String {
        let u = self.m.read_pod(GuestPtr::<UnicodeString>::new(at)).unwrap();
        let bytes = self.m.read_vec(u.buffer.addr(), usize::from(u.length)).unwrap();
        String::from_utf16_lossy(&bytes.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
    }

    /// The entries the last query put in BUF: (name, type), up to the
    /// zeroed one.
    fn kd_entries(&self) -> Vec<(String, String)> {
        let mut v = Vec::new();
        for i in 0.. {
            let at = BUF + 32 * i;
            if self.m.read_vec(at, 32).unwrap().iter().all(|&b| b == 0) {
                break;
            }
            v.push((self.kd_string(at), self.kd_string(at + 16)));
        }
        v
    }

    fn kd_object(&mut self, h: Handle, class: u32) -> String {
        let s = self.call(RawCall::new(Sysno::NtQueryObject, &[h.0, class as u64, QBUF, 0x1000, 0]));
        assert_eq!(s, NtStatus::SUCCESS);
        self.kd_string(QBUF)
    }
}

fn kd_core(t: &T, h: Handle) -> Arc<crate::sections::SectionCore> {
    match &t.b.handles.get(h).unwrap().object {
        Object::Section(s) => s.core.clone(),
        other => panic!("not a section: {other:?}"),
    }
}

#[test]
fn the_directory_lists_the_dlls_system32_holds_and_the_link() {
    let mut t = layer("kd-list", &["kernel32.dll", "ntdll.dll", "user32.dll"]);
    let (s, d) = t.kd_open_dir(r"\KnownDlls", QD);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.kd_object(d, oc::TYPE), "Directory");
    assert_eq!(t.kd_object(d, oc::NAME), r"\KnownDlls");
    // One entry a call, as the probe asks; then STATUS_NO_MORE_ENTRIES
    // (observed).
    let mut seen = Vec::new();
    let mut first = true;
    loop {
        let s = t.kd_query_dir(d, 0x8000, true, first);
        first = false;
        if s == NtStatus::NO_MORE_ENTRIES {
            break;
        }
        assert_eq!(s, NtStatus::SUCCESS);
        let e = t.kd_entries();
        assert_eq!(e.len(), 1);
        seen.push(e[0].clone());
        assert_eq!(t.m.read_u32(CONTEXT).unwrap() as usize, seen.len());
    }
    let pairs: Vec<(&str, &str)> = seen.iter().map(|(n, ty)| (n.as_str(), ty.as_str())).collect();
    assert_eq!(
        pairs,
        [
            ("kernel32.dll", "Section"),
            ("KnownDllPath", "SymbolicLink"),
            ("ntdll.dll", "Section"),
            ("user32.dll", "Section")
        ]
    );
    // All at once: SUCCESS and the whole length (layout inferred).
    assert_eq!(t.kd_query_dir(d, 0x8000, false, true), NtStatus::SUCCESS);
    assert_eq!(t.kd_entries().len(), 4);
    let whole = t.m.read_u32(RETLEN).unwrap();
    assert_eq!(t.m.read_u32(CONTEXT).unwrap(), 4);
    // A buffer for some: STATUS_MORE_ENTRIES (inferred), the context after
    // them.
    assert_eq!(t.kd_query_dir(d, whole - 1, false, true), NtStatus::MORE_ENTRIES);
    assert_eq!(t.m.read_u32(CONTEXT).unwrap(), 3);
    assert_eq!(t.kd_query_dir(d, 0x8000, false, false), NtStatus::SUCCESS);
    assert_eq!(t.kd_entries(), [("user32.dll".to_string(), "Section".to_string())]);
    // Nothing fits: STATUS_BUFFER_TOO_SMALL and the first entry's size
    // (inferred).
    assert_eq!(t.kd_query_dir(d, 0, true, true), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.m.read_u32(RETLEN).unwrap(), 64 + 2 * 13 + 2 * 8);
    // \KnownDlls32 opens (observed) and is empty.
    let (s, d32) = t.kd_open_dir(r"\KnownDlls32", QD);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.kd_query_dir(d32, 0x8000, true, true), NtStatus::NO_MORE_ENTRIES);
}

#[test]
fn directory_calls_refuse_bad_arguments() {
    let mut t = layer("kd-bad-dir", &["ntdll.dll"]);
    let (_, d) = t.kd_open_dir(r"\KnownDlls", QD);
    let q = |t: &mut T, h: Handle| t.kd_query_dir(h, 0x8000, true, true);
    // Bad, stale, pseudo and other-type handles.
    assert_eq!(q(&mut t, Handle(0x1234)), NtStatus::INVALID_HANDLE);
    assert_eq!(q(&mut t, Handle::NULL), NtStatus::INVALID_HANDLE);
    assert_eq!(q(&mut t, Handle::CURRENT_PROCESS), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(q(&mut t, STD_OUTPUT), NtStatus::OBJECT_TYPE_MISMATCH);
    let (_, l) = t.kd_open(Sysno::NtOpenSymbolicLinkObject, link::QUERY, OA);
    assert_eq!(l, Handle::NULL, "OA still names the directory");
    let (s, l) = {
        let oa = t.kd_name(Handle::NULL, r"\KnownDlls\KnownDllPath", nt_types::file::OBJ_CASE_INSENSITIVE);
        t.kd_open(Sysno::NtOpenSymbolicLinkObject, link::QUERY, oa)
    };
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(q(&mut t, l), NtStatus::OBJECT_TYPE_MISMATCH);
    let d2 = d;
    assert_eq!(t.close(d2), NtStatus::SUCCESS);
    assert_eq!(q(&mut t, d2), NtStatus::INVALID_HANDLE, "stale");
    // DIRECTORY_QUERY is needed (inferred).
    let (s, trav) = t.kd_open_dir(r"\KnownDlls", dir::TRAVERSE);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(q(&mut t, trav), NtStatus::ACCESS_DENIED);
    // Pointers: Context NULL, a misaligned buffer, a buffer past the
    // mapping.
    let (_, d) = t.kd_open_dir(r"\KnownDlls", QD);
    let raw = |h: Handle, buf: u64, len: u64, ctx: u64| {
        RawCall::new(Sysno::NtQueryDirectoryObject, &[h.0, buf, len, 1, 1, ctx, RETLEN])
    };
    assert_eq!(t.call(raw(d, BUF, 0x100, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(raw(d, BUF + 1, 0x100, CONTEXT)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(raw(d, RO, 0x100, CONTEXT)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(raw(d, BUF, 0x100, CONTEXT + 1)), NtStatus::DATATYPE_MISALIGNMENT);
    // Opens: the access (zero and the create rights refused, inferred).
    assert_eq!(t.kd_open_dir(r"\KnownDlls", 0).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.kd_open_dir(r"\KnownDlls", dir::CREATE_OBJECT).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.kd_open_dir(r"\KnownDlls", dir::ALL_ACCESS).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.kd_open_dir(r"\KnownDlls", acc::GENERIC_READ).0, NtStatus::SUCCESS);
    let (s, m) = t.kd_open_dir(r"\KnownDlls", acc::MAXIMUM_ALLOWED);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.b.handles.get(m).unwrap().access.0, QD | acc::READ_CONTROL);
    // Names: not absolute, another type, not modelled, an attribute out of
    // range.
    assert_eq!(t.kd_open_dir("KnownDlls", QD).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    assert_eq!(t.kd_open_dir(r"\KnownDlls\ntdll.dll", QD).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.kd_open_dir(r"\KnownDlls\KnownDllPath", QD).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.kd_open_dir(r"\KnownDlls\nothing", QD).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.kd_open_dir(r"\BaseNamedObjects", QD).0, NtStatus::NOT_IMPLEMENTED);
    let oa = t.kd_name(Handle::NULL, r"\KnownDlls", 0x8000_0000);
    assert_eq!(t.kd_open(Sysno::NtOpenDirectoryObject, QD, oa).0, NtStatus::INVALID_PARAMETER);
    // The handle pointer.
    let oa = t.kd_name(Handle::NULL, r"\KnownDlls", 0);
    let c = RawCall::new(Sysno::NtOpenDirectoryObject, &[0, QD as u64, oa]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtOpenDirectoryObject, &[OUT + 4, QD as u64, oa]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
    // Relative to a handle that is no directory.
    let oa = t.kd_name(STD_OUTPUT, "x", 0);
    assert_eq!(t.kd_open(Sysno::NtOpenDirectoryObject, QD, oa).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let oa = t.kd_name(Handle(0x1234), "x", 0);
    assert_eq!(t.kd_open(Sysno::NtOpenDirectoryObject, QD, oa).0, NtStatus::INVALID_HANDLE);
}

#[test]
fn known_dll_path_leads_to_system32() {
    let mut t = layer("kd-link", &[]);
    let oa = t.kd_name(Handle::NULL, r"\KnownDlls\KnownDllPath", nt_types::file::OBJ_CASE_INSENSITIVE);
    let (s, l) = t.kd_open(Sysno::NtOpenSymbolicLinkObject, link::QUERY, oa);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.kd_object(l, oc::TYPE), "SymbolicLink");
    assert_eq!(t.kd_object(l, oc::NAME), r"\KnownDlls\KnownDllPath");
    let query = |t: &mut T, h: Handle, max: u16| {
        let us = UnicodeString { length: 0, maximum_length: max, buffer: BuffPtr::new(TEXT) };
        t.m.write_pod(GuestPtr::new(TARGET), &us).unwrap();
        t.m.write_u64(RETLEN, 0).unwrap();
        t.call(RawCall::new(Sysno::NtQuerySymbolicLinkObject, &[h.0, TARGET, RETLEN]))
    };
    // Observed: the target, ReturnedLength 40 with the NUL.
    assert_eq!(query(&mut t, l, 520), NtStatus::SUCCESS);
    assert_eq!(t.kd_string(TARGET), r"C:\Windows\System32");
    assert_eq!(t.m.read_u32(RETLEN).unwrap(), 40);
    assert_eq!(t.m.read_vec(TEXT + 38, 2).unwrap(), [0, 0]);
    // A buffer without room for the NUL (inferred).
    assert_eq!(query(&mut t, l, 38), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.m.read_u32(RETLEN).unwrap(), 40);
    // The ReturnedLength pointer is optional.
    let us = UnicodeString { length: 0, maximum_length: 64, buffer: BuffPtr::new(TEXT) };
    t.m.write_pod(GuestPtr::new(TARGET), &us).unwrap();
    assert_eq!(t.call(RawCall::new(Sysno::NtQuerySymbolicLinkObject, &[l.0, TARGET, 0])), NtStatus::SUCCESS);
    // Bad arguments: the target NULL or past the mapping, a buffer past
    // the mapping, the handle.
    assert_eq!(t.call(RawCall::new(Sysno::NtQuerySymbolicLinkObject, &[l.0, 0, RETLEN])), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(RawCall::new(Sysno::NtQuerySymbolicLinkObject, &[l.0, RO, RETLEN])), NtStatus::ACCESS_VIOLATION);
    let us = UnicodeString { length: 0, maximum_length: 64, buffer: BuffPtr::new(RO) };
    t.m.write_pod(GuestPtr::new(TARGET), &us).unwrap();
    assert_eq!(
        t.call(RawCall::new(Sysno::NtQuerySymbolicLinkObject, &[l.0, TARGET, RETLEN])),
        NtStatus::ACCESS_VIOLATION
    );
    assert_eq!(query(&mut t, Handle(0x1234), 520), NtStatus::INVALID_HANDLE);
    assert_eq!(query(&mut t, Handle::CURRENT_THREAD, 520), NtStatus::OBJECT_TYPE_MISMATCH);
    let (_, d) = t.kd_open_dir(r"\KnownDlls", QD);
    assert_eq!(query(&mut t, d, 520), NtStatus::OBJECT_TYPE_MISMATCH);
    // SYMBOLIC_LINK_QUERY is needed (inferred); zero access is refused.
    let oa = t.kd_name(Handle::NULL, r"\KnownDlls\KnownDllPath", nt_types::file::OBJ_CASE_INSENSITIVE);
    let (s, rc) = t.kd_open(Sysno::NtOpenSymbolicLinkObject, acc::READ_CONTROL, oa);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(query(&mut t, rc, 520), NtStatus::ACCESS_DENIED);
    assert_eq!(t.kd_open(Sysno::NtOpenSymbolicLinkObject, 0, oa).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.kd_open(Sysno::NtOpenSymbolicLinkObject, link::ALL_ACCESS, oa).0, NtStatus::ACCESS_DENIED);
    // The link is no section and no directory; the directory no link.
    assert_eq!(t.kd_open(Sysno::NtOpenSection, SEC, oa).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let oa = t.kd_name(Handle::NULL, r"\KnownDlls", nt_types::file::OBJ_CASE_INSENSITIVE);
    assert_eq!(t.kd_open(Sysno::NtOpenSymbolicLinkObject, link::QUERY, oa).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // Relative to the directory.
    let oa = t.kd_name(d, "KnownDllPath", 0);
    assert_eq!(t.kd_open(Sysno::NtOpenSymbolicLinkObject, link::QUERY, oa).0, NtStatus::SUCCESS);
}

#[test]
fn known_dll_sections_open_by_name_case_and_access() {
    let mut t = layer("kd-sections", &["ntdll.dll", "kernel32.dll"]);
    let ci = nt_types::file::OBJ_CASE_INSENSITIVE;
    let open = |t: &mut T, name: &str, access: u32, attributes: u32| {
        let (s, h) = t.kd_open_section(Handle::NULL, name, access, attributes);
        if s.is_success() {
            t.close(h);
        }
        s
    };
    // Observed: the names, then the case rule.
    assert_eq!(open(&mut t, r"\KnownDlls\ntdll.dll", SEC, ci), NtStatus::SUCCESS);
    assert_eq!(open(&mut t, r"\KnownDlls\kernel32.dll", SEC, ci), NtStatus::SUCCESS);
    assert_eq!(open(&mut t, r"\KnownDlls\version.dll", SEC, ci), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(open(&mut t, r"\KnownDlls\NTDLL.DLL", SEC, 0), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(open(&mut t, r"\KnownDlls\ntdll.dll", SEC, 0), NtStatus::SUCCESS);
    assert_eq!(open(&mut t, r"\KnownDlls\ntdll", SEC, ci), NtStatus::OBJECT_NAME_NOT_FOUND);
    // A listed name whose file minwine lacks is not in the directory.
    assert_eq!(open(&mut t, r"\KnownDlls\gdi32.dll", SEC, ci), NtStatus::OBJECT_NAME_NOT_FOUND);
    // Observed: each mapping right alone, not SECTION_ALL_ACCESS, not zero.
    for a in [s::MAP_READ, s::MAP_EXECUTE, s::QUERY, s::MAP_WRITE] {
        assert_eq!(open(&mut t, r"\KnownDlls\ntdll.dll", a, ci), NtStatus::SUCCESS, "{a:#x}");
    }
    assert_eq!(open(&mut t, r"\KnownDlls\ntdll.dll", s::ALL_ACCESS, ci), NtStatus::ACCESS_DENIED);
    assert_eq!(open(&mut t, r"\KnownDlls\ntdll.dll", 0, ci), NtStatus::ACCESS_DENIED);
    // Inferred: SECTION_EXTEND_SIZE refused, MAXIMUM_ALLOWED the allowed
    // rights.
    assert_eq!(open(&mut t, r"\KnownDlls\ntdll.dll", s::EXTEND_SIZE, ci), NtStatus::ACCESS_DENIED);
    let (st, m) = t.kd_open_section(Handle::NULL, r"\KnownDlls\ntdll.dll", acc::MAXIMUM_ALLOWED, ci);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.b.handles.get(m).unwrap().access.0, SEC | s::MAP_WRITE | acc::READ_CONTROL);
    // One section for every open: the process keeps it.
    let (_, a) = t.kd_open_section(Handle::NULL, r"\KnownDlls\ntdll.dll", SEC, ci);
    let (_, b) = t.kd_open_section(Handle::NULL, r"\KnownDlls\ntdll.dll", SEC, ci);
    assert!(Arc::ptr_eq(&kd_core(&t, a), &kd_core(&t, b)));
    t.close(a);
    t.close(b);
    t.close(m);
    let (_, c) = t.kd_open_section(Handle::NULL, r"\KnownDlls\ntdll.dll", SEC, ci);
    let core = kd_core(&t, c);
    assert!(core.image.is_some());
    assert_eq!(t.kd_object(c, oc::TYPE), "Section");
    assert_eq!(t.kd_object(c, oc::NAME), r"\KnownDlls\ntdll.dll");
    // Observed: SectionBasicInformation's attributes, the image's size.
    let st = t.call(RawCall::new(Sysno::NtQuerySection, &[c.0, s::class::BASIC as u64, QBUF, 0x100, 0]));
    assert_eq!(st, NtStatus::SUCCESS);
    let basic = t.m.read_pod(GuestPtr::<nt_types::abi::SectionBasicInformation>::new(QBUF)).unwrap();
    assert_eq!(basic.allocation_attributes, sec::FILE | sec::IMAGE);
    assert_eq!(basic.allocation_attributes, 0x0180_0000);
    assert_eq!(basic.maximum_size, 0x4000);
    // A view: whole, copy-on-write.
    let g = t.b.view_grant(c, s::VIEW_SHARE, 0, nt_types::memory::PAGE_READONLY).unwrap();
    assert!(g.image.is_some() && !g.shared);
    // Relative to the directory's handle; the handle needs traversal
    // (inferred).
    let (_, d) = t.kd_open_dir(r"\KnownDlls", QD);
    assert_eq!(t.kd_open_section(d, "ntdll.dll", SEC, ci).0, NtStatus::SUCCESS);
    assert_eq!(t.kd_open_section(d, "version.dll", SEC, ci).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.kd_open_section(d, r"\ntdll.dll", SEC, ci).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    let (_, q) = t.kd_open_dir(r"\KnownDlls", dir::QUERY);
    assert_eq!(t.kd_open_section(q, "ntdll.dll", SEC, ci).0, NtStatus::ACCESS_DENIED);
    // The directory itself, an empty leaf, a path below a leaf
    // (inferred).
    assert_eq!(t.kd_open_section(Handle::NULL, r"\KnownDlls", SEC, ci).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.kd_open_section(Handle::NULL, r"\KnownDlls\", SEC, ci).0, NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.kd_open_section(Handle::NULL, r"\KnownDlls\ntdll.dll\x", SEC, ci).0, NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.kd_open_section(Handle::NULL, r"\KnownDlls32\ntdll.dll", SEC, ci).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    // The other names keep their rules.
    assert_eq!(t.kd_open_section(Handle::NULL, r"\Other\x", SEC, ci).0, NtStatus::OBJECT_PATH_NOT_FOUND);
}

#[test]
fn a_known_dll_that_is_no_image_fails_each_open() {
    let mut t = layer("kd-noimage", &[]);
    std::fs::write(t._dirs.path("system32/kernelbase.dll"), b"twelve bytes").unwrap();
    let ci = nt_types::file::OBJ_CASE_INSENSITIVE;
    for _ in 0..2 {
        let s = t.kd_open_section(Handle::NULL, r"\KnownDlls\kernelbase.dll", SEC, ci).0;
        assert_eq!(s, NtStatus::INVALID_IMAGE_NOT_MZ);
    }
    // ntdll.dll is the harness's "MZ ntdll": no image either.
    let s = t.kd_open_section(Handle::NULL, r"\KnownDlls\ntdll.dll", SEC, ci).0;
    assert_eq!(s, NtStatus::INVALID_IMAGE_NOT_MZ);
}
