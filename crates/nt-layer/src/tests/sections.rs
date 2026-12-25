//! D170 handler tests: `NtCreateSection`, `NtOpenSection`, the section
//! checks of `NtMapViewOfSection`, section handles under duplicate, query,
//! close and the other calls, and the mapped-file truncation rule. As in
//! the other tests, calls go through the real decoder and copy-out over
//! `VecMemory`. View aliasing itself is proven by the native tests of
//! `sys::mm` and the runtime, not here: a byte array cannot share pages.

use nt_types::abi::{
    ObjectBasicInformation, ObjectTypeInformation, Plain, SectionBasicInformation, SectionImageInformation,
};
use nt_types::file::{OBJ_CASE_INSENSITIVE, duplicate as dup, info_class as ic, object_class as oc};
use nt_types::memory::*;
use nt_types::section::{self as s, sec};
use nt_types::sync::OBJ_OPENIF;

use super::*;

const SIZE: u64 = BUF + 0xA000; // a LARGE_INTEGER MaximumSize
const EOF: u64 = BUF + 0xA100; // a FILE_END_OF_FILE_INFORMATION
const QBUF: u64 = BUF + 0xB000; // query output
const NAME_1: &str = r"\BaseNamedObjects\minwine-section";

impl T {
    /// OBJECT_ATTRIBUTES at OA naming `name`, with `attributes`.
    fn sec_name(&self, name: &str, attributes: u32) -> u64 {
        self.set_name(0, name);
        self.m
            .write_pod(field!(GuestPtr::<ObjectAttributes>::new(OA), ObjectAttributes.attributes), &attributes)
            .unwrap();
        OA
    }

    fn section_raw(&mut self, access: u32, oa: u64, size: u64, prot: u32, attrs: u32, file: Handle) -> RawCall {
        RawCall::new(Sysno::NtCreateSection, &[OUT, access as u64, oa, size, prot as u64, attrs as u64, file.0])
    }

    fn section(&mut self, oa: u64, size: Option<i64>, prot: u32, file: Handle) -> (NtStatus, Handle) {
        self.section_with(s::ALL_ACCESS, oa, size, prot, sec::COMMIT, file)
    }

    fn section_with(
        &mut self,
        access: u32,
        oa: u64,
        size: Option<i64>,
        prot: u32,
        attrs: u32,
        file: Handle,
    ) -> (NtStatus, Handle) {
        let sp = match size {
            Some(v) => {
                self.m.write_u64(SIZE, v as u64).unwrap();
                SIZE
            }
            None => 0,
        };
        self.m.write_u64(OUT, 0).unwrap();
        let c = self.section_raw(access, oa, sp, prot, attrs, file);
        let st = self.call(c);
        (st, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn open_section(&mut self, access: u32, oa: u64) -> (NtStatus, Handle) {
        self.m.write_u64(OUT, 0).unwrap();
        let st = self.call(RawCall::new(Sysno::NtOpenSection, &[OUT, access as u64, oa]));
        (st, Handle(self.m.read_u64(OUT).unwrap()))
    }

    /// A file in C:\work with `data`, opened with `access`.
    fn mapped_file(&mut self, name: &str, data: &[u8], access: u32) -> Handle {
        std::fs::write(self._dirs.path(&format!("work/{name}")), data).unwrap();
        self.open(&format!(r"\??\C:\work\{name}"), access)
    }

    fn file_len(&self, name: &str) -> u64 {
        std::fs::metadata(self._dirs.path(&format!("work/{name}"))).unwrap().len()
    }

    fn set_size(&mut self, h: Handle, class: u32, size: u64) -> NtStatus {
        self.m.write_u64(EOF, size).unwrap();
        self.call(RawCall::new(Sysno::NtSetInformationFile, &[h.0, IOSB, EOF, 8, class as u64]))
    }

    fn grant(&self, h: Handle, protect: u32) -> Result<crate::sections::ViewGrant, NtStatus> {
        self.b.view_grant(h, s::VIEW_SHARE, 0, protect)
    }

    fn core_of(&self, h: Handle) -> Arc<crate::sections::SectionCore> {
        match &self.b.handles.get(h).unwrap().object {
            Object::Section(s) => s.core.clone(),
            other => panic!("not a section: {other:?}"),
        }
    }

    fn granted(&self, h: Handle) -> u32 {
        self.b.handles.get(h).unwrap().access.0
    }
}

/// The image parser the runtime installs (`runtime::image_section`): the
/// loader's PE code, through a dev-dependency (the NT layer itself does not
/// parse PE, D90).
fn parse_image(bytes: &[u8], no_execute: bool) -> Result<crate::sections::ImageLayout, NtStatus> {
    let s = pe::section_image(bytes, no_execute).map_err(|e| match e {
        pe::ImageFileError::Empty => NtStatus::MAPPED_FILE_SIZE_ZERO,
        pe::ImageFileError::NotPe => NtStatus::INVALID_IMAGE_NOT_MZ,
        pe::ImageFileError::Bad(_) => NtStatus::INVALID_IMAGE_FORMAT,
    })?;
    Ok(crate::sections::ImageLayout {
        size: s.size,
        copies: s.layout,
        section: crate::sections::ImageSection {
            pages: s.pages,
            preferred_base: s.preferred_base,
            relocs_stripped: s.relocs_stripped,
            machine: s.machine,
            no_execute,
            info: s.info,
        },
    })
}

pub(super) fn install_parser() {
    crate::sections::install_image_parser(parse_image);
}

fn ok(r: (NtStatus, Handle)) -> Handle {
    assert_eq!(r.0, NtStatus::SUCCESS);
    r.1
}

const PROTECTIONS: [u32; 7] = [
    PAGE_READONLY,
    PAGE_READWRITE,
    PAGE_WRITECOPY,
    PAGE_EXECUTE,
    PAGE_EXECUTE_READ,
    PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY,
];

#[test]
fn file_and_pagefile_sections() {
    let mut t = T::new("sec-create");
    let f = t.mapped_file("a", &[7u8; 5000], RW);
    let h = ok(t.section(0, None, PAGE_READONLY, f));
    let core = t.core_of(h);
    assert_eq!((core.size(), core.protection, core.file), (5000, PAGE_READONLY, true), "absent size: the file's");
    assert_eq!(t.granted(h), s::ALL_ACCESS);
    let h0 = ok(t.section(0, Some(0), PAGE_READWRITE, f));
    assert_eq!(t.core_of(h0).size(), 5000, "size 0: the file's");
    let small = ok(t.section(0, Some(100), PAGE_READONLY, f));
    assert_eq!(t.core_of(small).size(), 100, "a smaller section of a larger file");
    // A pagefile section has its own size and zeros.
    let p = ok(t.section(0, Some(0x1_2345), PAGE_READWRITE, Handle::NULL));
    let core = t.core_of(p);
    assert_eq!((core.size(), core.file), (0x1_2345, false));
    assert!(core.backing.is_anonymous());
    assert_eq!(core.backing.stat().unwrap().0, 0x1_2345);
    // The handle is a table integer, never a descriptor.
    assert_eq!(p.0 % 4, 0);
    assert!(t.b.handles.get(p).is_ok());
    // Closing the file handle leaves the sections alive.
    assert_eq!(t.close(f), NtStatus::SUCCESS);
    assert_eq!(t.core_of(h).backing.stat().unwrap().0, 5000);
    for x in [h, h0, small, p] {
        assert_eq!(t.close(x), NtStatus::SUCCESS);
    }
    assert_eq!(t.b.handles().len(), 3, "only the std handles remain");
}

#[test]
fn create_attribute_protection_and_size_statuses() {
    install_parser();
    let mut t = T::new("sec-statuses");
    let f = t.mapped_file("a", b"0123456789", RW | acc::GENERIC_EXECUTE);
    let ro = t.mapped_file("ro", b"0123456789", acc::GENERIC_READ);
    let empty = t.mapped_file("e", b"", RW);
    let c = |t: &mut T, attrs, prot, size, file| t.section_with(s::ALL_ACCESS, 0, size, prot, attrs, file).0;
    // Attributes.
    for bad in [0, 0x1, sec::COMMIT | sec::RESERVE] {
        assert_eq!(c(&mut t, bad, PAGE_READONLY, None, f), NtStatus::INVALID_PARAMETER_6, "{bad:#x}");
    }
    assert_eq!(c(&mut t, sec::COMMIT | 1, PAGE_READONLY, None, f), NtStatus::SUCCESS);
    assert_eq!(c(&mut t, sec::COMMIT | sec::LARGE_PAGES, PAGE_READONLY, None, f), NtStatus::PRIVILEGE_NOT_HELD);
    for moved in [sec::RESERVE, sec::NOCACHE | sec::COMMIT, sec::WRITECOMBINE | sec::COMMIT] {
        assert_eq!(c(&mut t, moved, PAGE_READONLY, None, f), NtStatus::NOT_SUPPORTED, "{moved:#x}");
    }
    // Image sections (D445): no other attribute with SEC_IMAGE; this file
    // is not an image.
    for bad in [sec::IMAGE | sec::COMMIT, sec::IMAGE | sec::RESERVE, sec::IMAGE_NO_EXECUTE | sec::COMMIT] {
        assert_eq!(c(&mut t, bad, PAGE_READONLY, None, f), NtStatus::INVALID_PARAMETER_6, "{bad:#x}");
    }
    assert_eq!(c(&mut t, sec::IMAGE, PAGE_READONLY, None, f), NtStatus::INVALID_IMAGE_NOT_MZ);
    // Protection: exactly one of the seven.
    for bad in [
        0,
        PAGE_NOACCESS,
        PAGE_READONLY | PAGE_GUARD,
        PAGE_READWRITE | PAGE_NOCACHE,
        PAGE_READONLY | PAGE_READWRITE,
        0x100_0000,
    ] {
        assert_eq!(c(&mut t, sec::COMMIT, bad, None, f), NtStatus::INVALID_PAGE_PROTECTION, "{bad:#x}");
    }
    for p in PROTECTIONS {
        assert_eq!(c(&mut t, sec::COMMIT, p, None, f), NtStatus::SUCCESS, "{p:#x} on a read-write file");
    }
    // File handle: bad, stale, pseudo, wrong type, not a data file.
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, None, Handle(0x4000)), NtStatus::INVALID_HANDLE);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, None, Handle(u64::MAX - 7)), NtStatus::INVALID_HANDLE);
    for pseudo in [Handle::CURRENT_PROCESS, Handle::CURRENT_THREAD] {
        assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, None, pseudo), NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let pagefile = ok(t.section(0, Some(10), PAGE_READWRITE, Handle::NULL));
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, None, pagefile), NtStatus::OBJECT_TYPE_MISMATCH, "a section");
    let ev = {
        t.m.write_u64(OUT, 0).unwrap();
        assert_eq!(t.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, 0, 0, 0])), NtStatus::SUCCESS);
        Handle(t.m.read_u64(OUT).unwrap())
    };
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, None, ev), NtStatus::OBJECT_TYPE_MISMATCH, "an event");
    for not_data in [STD_INPUT, STD_OUTPUT] {
        assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, None, not_data), NtStatus::INVALID_FILE_FOR_SECTION);
    }
    let dir = {
        let (st, h) = t.create(
            0,
            r"\??\C:\work",
            acc::GENERIC_READ | acc::SYNCHRONIZE,
            disp::FILE_OPEN,
            SYNC | opt::FILE_DIRECTORY_FILE,
        );
        assert_eq!(st, NtStatus::SUCCESS);
        h
    };
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, None, dir), NtStatus::INVALID_FILE_FOR_SECTION, "a directory");
    let null = t.open(r"\Device\Null", acc::GENERIC_READ);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, None, null), NtStatus::INVALID_FILE_FOR_SECTION, "NUL");
    let stale = t.mapped_file("stale", b"x", RW);
    assert_eq!(t.close(stale), NtStatus::SUCCESS);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, None, stale), NtStatus::INVALID_HANDLE, "stale");
    // File access for the protection.
    for p in [PAGE_READONLY, PAGE_WRITECOPY] {
        assert_eq!(c(&mut t, sec::COMMIT, p, None, ro), NtStatus::SUCCESS, "{p:#x} needs read only");
    }
    for p in [PAGE_READWRITE, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY] {
        assert_eq!(c(&mut t, sec::COMMIT, p, None, ro), NtStatus::ACCESS_DENIED, "{p:#x} on a read-only handle");
    }
    let x = t.mapped_file("x", b"0123", acc::GENERIC_READ | acc::GENERIC_EXECUTE);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_EXECUTE_READ, None, x), NtStatus::SUCCESS);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_EXECUTE_READWRITE, None, x), NtStatus::ACCESS_DENIED);
    let wo = t.mapped_file("wo", b"0123", acc::GENERIC_WRITE);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READWRITE, None, wo), NtStatus::ACCESS_DENIED, "writes need read too");
    let xo = t.mapped_file("xo", b"0123", acc::FILE_EXECUTE);
    assert_eq!(
        c(&mut t, sec::COMMIT, PAGE_EXECUTE, None, xo),
        NtStatus::SUCCESS,
        "execute-only file rights (Windows Y.file_access)"
    );
    // Sizes.
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READWRITE, None, empty), NtStatus::MAPPED_FILE_SIZE_ZERO);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READWRITE, Some(0), empty), NtStatus::MAPPED_FILE_SIZE_ZERO);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, Some(11), f), NtStatus::SECTION_TOO_BIG, "not writable");
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_WRITECOPY, Some(11), f), NtStatus::SECTION_TOO_BIG, "copy-on-write");
    assert_eq!(t.file_len("a"), 10);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READWRITE, Some(-1), f), NtStatus::SECTION_TOO_BIG, "negative");
    assert_eq!(t.file_len("a"), 10, "a failed extension leaves the file");
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READWRITE, Some(0x3000), f), NtStatus::SUCCESS);
    assert_eq!(t.file_len("a"), 0x3000, "a writable section extends the file");
    let data = std::fs::read(t._dirs.path("work/a")).unwrap();
    assert!(data[..10] == *b"0123456789" && data[10..].iter().all(|&b| b == 0), "zero-filled");
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_EXECUTE_READWRITE, Some(0x3001), f), NtStatus::SUCCESS);
    // Pagefile sizes.
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READWRITE, None, Handle::NULL), NtStatus::INVALID_PARAMETER_4);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READWRITE, Some(0), Handle::NULL), NtStatus::INVALID_PARAMETER_4);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READWRITE, Some(-1), Handle::NULL), NtStatus::SECTION_TOO_BIG);
    let too_big = s::MAX_PAGEFILE_SIZE as i64 + 1;
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READWRITE, Some(too_big), Handle::NULL), NtStatus::SECTION_TOO_BIG);
    assert_eq!(c(&mut t, sec::COMMIT, PAGE_READONLY, Some(1), Handle::NULL), NtStatus::SUCCESS);
}

#[test]
fn create_and_open_pointers() {
    let mut t = T::new("sec-pointers");
    let f = t.mapped_file("a", b"abc", RW);
    let call = |t: &mut T, out: u64, oa: u64, size: u64| {
        t.call(RawCall::new(
            Sysno::NtCreateSection,
            &[out, s::ALL_ACCESS as u64, oa, size, PAGE_READONLY as u64, sec::COMMIT as u64, f.0],
        ))
    };
    assert_eq!(call(&mut t, 0, 0, 0), NtStatus::ACCESS_VIOLATION, "NULL handle out");
    assert_eq!(call(&mut t, OUT + 4, 0, 0), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(call(&mut t, OUT, 0, SIZE + 4), NtStatus::DATATYPE_MISALIGNMENT, "LARGE_INTEGER alignment");
    assert_eq!(call(&mut t, OUT, 0, RO), NtStatus::ACCESS_VIOLATION, "unreadable size");
    assert_eq!(call(&mut t, OUT, RO, 0), NtStatus::ACCESS_VIOLATION, "unreadable attributes");
    let mut wrong = RawCall::new(Sysno::NtCreateSection, &[OUT, 0, 0, 0, 2, sec::COMMIT as u64, f.0]);
    wrong.argc = 6;
    assert_eq!(t.call(wrong), NtStatus::INVALID_PARAMETER, "argc");
    // The handle out lies in unwritable memory: the new handle is closed.
    let before = t.b.handles().len();
    assert_eq!(call(&mut t, RO, 0, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.b.handles().len(), before, "the orphaned handle was closed");
    // A named create whose handle is lost leaves no name behind.
    let oa = t.sec_name(NAME_1, 0);
    assert_eq!(call(&mut t, RO, oa, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.open_section(s::MAP_READ, oa).0, NtStatus::OBJECT_NAME_NOT_FOUND, "dropped with its last handle");
    // Open.
    assert_eq!(t.call(RawCall::new(Sysno::NtOpenSection, &[0, 4, oa])), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(RawCall::new(Sysno::NtOpenSection, &[OUT + 1, 4, oa])), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(RawCall::new(Sysno::NtOpenSection, &[OUT, 4, 0])), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(RawCall::new(Sysno::NtOpenSection, &[OUT, 4, RO])), NtStatus::ACCESS_VIOLATION);
}

#[test]
fn named_sections_share_the_namespace() {
    let mut t = T::new("sec-names");
    let oa = t.sec_name(NAME_1, OBJ_CASE_INSENSITIVE);
    let a = ok(t.section(oa, Some(0x1000), PAGE_READWRITE, Handle::NULL));
    // Open by name, case-insensitively.
    let oa = t.sec_name(r"\BaseNamedObjects\MINWINE-SECTION", OBJ_CASE_INSENSITIVE);
    let b = ok(t.open_section(s::MAP_READ, oa));
    for denied in [0, s::MAP_EXECUTE_EXPLICIT, acc::SYNCHRONIZE, s::MAP_READ | acc::SYNCHRONIZE] {
        assert_eq!(t.open_section(denied, oa).0, NtStatus::ACCESS_DENIED, "direct NtOpenSection access {denied:#x}");
    }
    assert!(Arc::ptr_eq(&t.core_of(a), &t.core_of(b)));
    assert_eq!(t.granted(b), s::MAP_READ);
    // Create again: a collision without OBJ_OPENIF, the existing object
    // with it, the file and size ignored.
    let oa = t.sec_name(NAME_1, 0);
    assert_eq!(t.section(oa, Some(1), PAGE_READONLY, Handle::NULL).0, NtStatus::OBJECT_NAME_COLLISION);
    let oa = t.sec_name(NAME_1, OBJ_OPENIF);
    let (st, c) = t.section_with(acc::GENERIC_READ, oa, Some(1), PAGE_READONLY, sec::COMMIT, Handle(0x7777_0000));
    assert_eq!(st, NtStatus::OBJECT_NAME_EXISTS);
    assert!(Arc::ptr_eq(&t.core_of(a), &t.core_of(c)));
    assert_eq!(t.core_of(c).size(), 0x1000, "the existing object at its own size");
    assert_eq!(t.granted(c), s::MAPPING.read);
    // Another type under the name.
    let oa = t.sec_name(r"\BaseNamedObjects\minwine-event", 0);
    t.m.write_u64(OUT, 0).unwrap();
    assert_eq!(t.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, oa, 0, 0])), NtStatus::SUCCESS);
    let ev = Handle(t.m.read_u64(OUT).unwrap());
    let oa = t.sec_name(r"\BaseNamedObjects\minwine-event", OBJ_OPENIF);
    assert_eq!(t.section(oa, Some(1), PAGE_READONLY, Handle::NULL).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let oa = t.sec_name(r"\BaseNamedObjects\minwine-event", 0);
    assert_eq!(t.section(oa, Some(1), PAGE_READONLY, Handle::NULL).0, NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(t.open_section(s::MAP_READ, oa).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let oa = t.sec_name(NAME_1, OBJ_OPENIF);
    t.m.write_u64(OUT, 0).unwrap();
    assert_eq!(t.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, oa, 0, 0])), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(RawCall::new(Sysno::NtOpenEvent, &[OUT, 0x1F_0003, oa])), NtStatus::OBJECT_TYPE_MISMATCH);
    let oa = t.sec_name(NAME_1, 0);
    t.m.write_u64(OUT, 0).unwrap();
    assert_eq!(
        t.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, oa, 0, 0])),
        NtStatus::OBJECT_NAME_COLLISION
    );
    assert_eq!(t.close(ev), NtStatus::SUCCESS);
    // Bad names, as for events.
    for (name, st) in [
        (r"BaseNamedObjects\x", NtStatus::OBJECT_PATH_SYNTAX_BAD),
        (r"\BaseNamedObjects\", NtStatus::OBJECT_NAME_INVALID),
        (r"\BaseNamedObjects\a\b", NtStatus::OBJECT_PATH_NOT_FOUND),
        (r"\Elsewhere\x", NtStatus::OBJECT_PATH_NOT_FOUND),
    ] {
        let oa = t.sec_name(name, 0);
        assert_eq!(t.section(oa, Some(1), PAGE_READONLY, Handle::NULL).0, st, "create {name}");
        assert_eq!(t.open_section(s::MAP_READ, oa).0, st, "open {name}");
    }
    let oa = t.sec_name(r"\BaseNamedObjects\none", 0);
    assert_eq!(t.open_section(s::MAP_READ, oa).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    t.m.write_pod(GuestPtr::new(OA), &ObjectAttributes::new(0, 0)).unwrap();
    assert_eq!(t.open_section(s::MAP_READ, OA).0, NtStatus::OBJECT_PATH_SYNTAX_BAD, "open needs a name");
    // The name goes with the last handle, though a core is still held.
    let held = t.core_of(a);
    for h in [a, b, c] {
        assert_eq!(t.close(h), NtStatus::SUCCESS);
    }
    let oa = t.sec_name(NAME_1, 0);
    assert_eq!(t.open_section(s::MAP_READ, oa).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(held.size(), 0x1000);
    let fresh = ok(t.section(oa, Some(0x2000), PAGE_READWRITE, Handle::NULL));
    assert!(!Arc::ptr_eq(&held, &t.core_of(fresh)), "a new object under the old name");
}

#[test]
fn a_racing_creator_wins_the_name() {
    let mut t = T::new("sec-race");
    let oa = t.sec_name(NAME_1, OBJ_OPENIF);
    t.m.write_u64(SIZE, 0x1000).unwrap();
    let ours = nt_abi::decode(
        &t.section_raw(s::ALL_ACCESS, oa, SIZE, PAGE_READWRITE, sec::COMMIT, Handle::NULL),
        &t.m,
        &Limits::default(),
    )
    .unwrap();
    let Handled::Block(op) = t.b.dispatch(&CTX, ours) else { panic!("phase 2 runs without the lock") };
    let Unblocked::Finish(f) = op.run() else { panic!("phase 3 follows") };
    // Another thread creates the name meanwhile.
    let theirs = ok(t.section(oa, Some(0x5000), PAGE_READWRITE, Handle::NULL));
    let NtReply::Handle { status, handle, .. } = t.b.finish(&CTX, f) else { panic!("a handle") };
    assert_eq!(status, NtStatus::OBJECT_NAME_EXISTS);
    assert!(Arc::ptr_eq(&t.core_of(theirs), &t.core_of(handle)));
    assert_eq!(t.core_of(handle).size(), 0x5000, "ours was dropped");
}

#[test]
fn section_handles_duplicate_query_and_close() {
    let mut t = T::new("sec-objects");
    let oa = t.sec_name(NAME_1, 0);
    let h = ok(t.section_with(acc::GENERIC_READ, oa, Some(0x1000), PAGE_READWRITE, sec::COMMIT, Handle::NULL));
    assert_eq!(t.granted(h), acc::READ_CONTROL | s::QUERY | s::MAP_READ, "the section generic mapping");
    let dup = |t: &mut T, src: Handle, access: u32, options: u32| {
        t.m.write_u64(OUT, 0).unwrap();
        let c =
            RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, src.0, u64::MAX, OUT, access as u64, 0, options as u64]);
        (t.call(c), Handle(t.m.read_u64(OUT).unwrap()))
    };
    let same = ok(dup(&mut t, h, 0, dup::SAME_ACCESS));
    assert_eq!(t.granted(same), t.granted(h));
    let narrowed = ok(dup(&mut t, h, s::MAP_READ, 0));
    assert_eq!(t.granted(narrowed), s::MAP_READ);
    // GENERIC_READ maps with the section mapping, not the file one.
    let generic = ok(dup(&mut t, h, acc::GENERIC_READ, 0));
    assert_eq!(t.granted(generic), s::MAPPING.read);
    let wider = ok(dup(&mut t, h, s::MAP_WRITE, 0));
    assert_eq!(t.granted(wider), s::MAP_WRITE, "Windows permits widening section access");
    let generic_write = ok(dup(&mut t, h, acc::GENERIC_WRITE, 0));
    assert_eq!(t.granted(generic_write), s::MAPPING.write);
    let maximum = ok(dup(&mut t, h, acc::MAXIMUM_ALLOWED, 0));
    assert_eq!(t.granted(maximum), 0, "duplicate MAXIMUM_ALLOWED differs from create/open");
    assert!(Arc::ptr_eq(&t.core_of(same), &t.core_of(h)));
    // NtQueryObject: the type, the name, the basic information.
    let q = |t: &mut T, h: Handle, class: u32, len: u64| {
        t.call(RawCall::new(Sysno::NtQueryObject, &[h.0, class as u64, QBUF, len, OUT]))
    };
    assert_eq!(q(&mut t, h, oc::TYPE, 0x200), NtStatus::SUCCESS);
    let units: Vec<u16> =
        t.m.read_vec(QBUF + ObjectTypeInformation::SIZE as u64, 14)
            .unwrap()
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
    assert_eq!(String::from_utf16(&units).unwrap(), "Section");
    assert_eq!(q(&mut t, h, oc::NAME, 0x200), NtStatus::SUCCESS);
    let n = NAME_1.encode_utf16().count();
    let units: Vec<u16> =
        t.m.read_vec(QBUF + 16, n * 2).unwrap().chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(String::from_utf16(&units).unwrap(), NAME_1);
    assert_eq!(q(&mut t, h, oc::BASIC, ObjectBasicInformation::SIZE as u64), NtStatus::SUCCESS);
    let obi = t.m.read_pod(GuestPtr::<ObjectBasicInformation>::new(QBUF)).unwrap();
    assert_eq!(obi.granted_access, t.granted(h));
    let unnamed = ok(t.section(0, Some(1), PAGE_READONLY, Handle::NULL));
    assert_eq!(q(&mut t, unnamed, oc::NAME, 0x200), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(QBUF).unwrap() & 0xFFFF, 0, "an empty name");
    // Waits, I/O and the file information calls refuse a section.
    assert_eq!(t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, 0])), NtStatus::ACCESS_DENIED);
    let synchronized = ok(dup(&mut t, h, acc::SYNCHRONIZE, 0));
    assert_eq!(t.granted(synchronized), acc::SYNCHRONIZE);
    // D173 choice: a SYNCHRONIZE section is not waitable; not observed on Windows.
    assert_eq!(
        t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[synchronized.0, 0, 0])),
        NtStatus::OBJECT_TYPE_MISMATCH
    );
    assert_eq!(t.write(h, b"x", None), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.read(h, 1, None).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.query_file(h, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.set_size(h, ic::FILE_END_OF_FILE_INFORMATION, 0), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(RawCall::new(Sysno::NtFlushBuffersFile, &[h.0, IOSB])), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(RawCall::new(Sysno::NtCancelIoFileEx, &[h.0, 0, IOSB])), NtStatus::OBJECT_TYPE_MISMATCH);
    // Close drops the handle only; a stale one is invalid.
    let core = t.core_of(h);
    for x in [h, same, narrowed, generic, unnamed, wider, generic_write, maximum, synchronized] {
        assert_eq!(t.close(x), NtStatus::SUCCESS);
    }
    assert_eq!(t.close(h), NtStatus::INVALID_HANDLE);
    assert_eq!(core.size(), 0x1000, "the core outlives its handles while held");
}

#[test]
fn view_access_and_protection_matrices() {
    let mut t = T::new("sec-views");
    let f = t.mapped_file("a", &[1u8; 0x3000], acc::GENERIC_READ | acc::GENERIC_WRITE | acc::GENERIC_EXECUTE);
    // Section protection against view protection (D170's table).
    let allowed: [(u32, &[u32]); 7] = [
        (PAGE_READONLY, &[PAGE_READONLY, PAGE_WRITECOPY]),
        (PAGE_WRITECOPY, &[PAGE_READONLY, PAGE_WRITECOPY]),
        (PAGE_READWRITE, &[PAGE_READONLY, PAGE_WRITECOPY, PAGE_READWRITE]),
        (PAGE_EXECUTE, &[PAGE_EXECUTE]),
        (PAGE_EXECUTE_READ, &[PAGE_READONLY, PAGE_WRITECOPY, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY]),
        (
            PAGE_EXECUTE_WRITECOPY,
            &[PAGE_READONLY, PAGE_WRITECOPY, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY],
        ),
        (PAGE_EXECUTE_READWRITE, &PROTECTIONS),
    ];
    for (section, views) in allowed {
        let h = ok(t.section(0, None, section, f));
        assert!(t.grant(h, PAGE_NOACCESS).is_ok(), "every section admits NOACCESS with READ access");
        for view in PROTECTIONS {
            let r = t.grant(h, view);
            if views.contains(&view) {
                let g = r.unwrap_or_else(|e| panic!("{section:#x} / {view:#x}: {e:?}"));
                assert_eq!((g.size, g.protection, g.shared), (0x3000, view, !crate::sections::write_copy(view)));
            } else {
                assert_eq!(r.unwrap_err(), NtStatus::SECTION_PROTECTION, "{section:#x} / {view:#x}");
            }
        }
        assert_eq!(t.close(h), NtStatus::SUCCESS);
    }
    // Handle access against view protection.
    let all = s::ALL_ACCESS | s::MAP_EXECUTE_EXPLICIT;
    let rwx = ok(t.section_with(all, 0, None, PAGE_EXECUTE_READWRITE, sec::COMMIT, f));
    let narrow = |t: &mut T, access: u32| {
        t.m.write_u64(OUT, 0).unwrap();
        let c = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, rwx.0, u64::MAX, OUT, access as u64, 0, 0]);
        assert_eq!(t.call(c), NtStatus::SUCCESS);
        Handle(t.m.read_u64(OUT).unwrap())
    };
    let cases: [(u32, &[u32]); 5] = [
        (s::MAP_READ, &[PAGE_READONLY, PAGE_WRITECOPY]),
        (s::MAP_WRITE, &[PAGE_READWRITE]),
        (s::MAP_EXECUTE, &[PAGE_EXECUTE]),
        (
            s::MAP_READ | s::MAP_EXECUTE,
            &[PAGE_READONLY, PAGE_WRITECOPY, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY],
        ),
        (s::MAP_WRITE | s::MAP_EXECUTE_EXPLICIT, &[PAGE_READWRITE]),
    ];
    for (access, views) in cases {
        let h = narrow(&mut t, access);
        for view in PROTECTIONS {
            let r = t.grant(h, view).map(|_| ());
            let want = if views.contains(&view) { Ok(()) } else { Err(NtStatus::ACCESS_DENIED) };
            assert_eq!(r, want, "access {access:#x} / {view:#x}");
        }
    }
    let q = narrow(&mut t, s::QUERY);
    assert_eq!(t.grant(q, PAGE_READONLY).unwrap_err(), NtStatus::ACCESS_DENIED);
    // The checks before them, in order.
    let g = |t: &T, h: Handle, inherit, alloc, prot| t.b.view_grant(h, inherit, alloc, prot).map(|_| ()).unwrap_err();
    assert_eq!(g(&t, Handle(0x4000), 0, 0x1, 0), NtStatus::INVALID_HANDLE, "the handle comes first");
    assert_eq!(g(&t, Handle::NULL, 1, 0, PAGE_READONLY), NtStatus::INVALID_HANDLE);
    assert_eq!(g(&t, Handle(u64::MAX - 9), 1, 0, PAGE_READONLY), NtStatus::INVALID_HANDLE);
    assert_eq!(g(&t, Handle::CURRENT_PROCESS, 1, 0, PAGE_READONLY), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(g(&t, Handle::CURRENT_THREAD, 1, 0, PAGE_READONLY), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(g(&t, f, 1, 0, PAGE_READONLY), NtStatus::OBJECT_TYPE_MISMATCH, "a file handle");
    for bad in [0, 3, u32::MAX] {
        assert_eq!(g(&t, rwx, bad, 0x1, 0), NtStatus::INVALID_PARAMETER);
    }
    assert!(t.b.view_grant(rwx, s::VIEW_UNMAP, MEM_TOP_DOWN, PAGE_READONLY).is_ok(), "top-down is a hint");
    // D974: preloader.dll's first try, which falls back to 0 only on
    // `STATUS_INVALID_PARAMETER_9`.
    let different_base = nt_types::memory::MEM_DIFFERENT_IMAGE_BASE_OK;
    let granted = t.b.view_grant(rwx, s::VIEW_SHARE, different_base, PAGE_READONLY);
    assert!(granted.is_ok_and(|g| g.different_base_ok), "a different base is OK, and recorded (D981)");
    let plain = t.b.view_grant(rwx, s::VIEW_SHARE, MEM_TOP_DOWN | 1, PAGE_READONLY);
    assert!(plain.is_ok_and(|g| !g.different_base_ok), "only the flag records it");
    assert_eq!(g(&t, rwx, 1, different_base | MEM_RESERVE, 0), NtStatus::INVALID_PARAMETER);
    for unsupported in [MEM_LARGE_PAGES, s::MEM_REPLACE_PLACEHOLDER] {
        assert_eq!(g(&t, rwx, 1, unsupported, 0), NtStatus::INVALID_PARAMETER);
    }
    for bad in [MEM_RESERVE, MEM_COMMIT] {
        assert_eq!(g(&t, rwx, 1, bad, 0), NtStatus::INVALID_PARAMETER);
    }
    assert!(t.b.view_grant(rwx, 1, 1, PAGE_READONLY).is_ok(), "allocation bit 0 ignored");
    for modifier in [PAGE_GUARD, PAGE_NOCACHE, PAGE_WRITECOMBINE] {
        assert_eq!(g(&t, rwx, 1, 0, PAGE_READONLY | modifier), NtStatus::NOT_SUPPORTED);
    }
    for bad in [0, PAGE_READONLY | PAGE_READWRITE, 0x800] {
        assert_eq!(g(&t, rwx, 1, 0, bad), NtStatus::INVALID_PAGE_PROTECTION, "{bad:#x}");
    }
    let stale = narrow(&mut t, s::MAP_READ);
    assert_eq!(t.close(stale), NtStatus::SUCCESS);
    assert_eq!(g(&t, stale, 1, 0, PAGE_READONLY), NtStatus::INVALID_HANDLE, "stale");
}

#[test]
fn a_mapped_file_cannot_shrink() {
    let mut t = T::new("sec-truncate");
    let f = t.mapped_file("a", &[3u8; 0x2000], RW);
    let h = ok(t.section(0, None, PAGE_READWRITE, f));
    let eof = ic::FILE_END_OF_FILE_INFORMATION;
    let alloc = ic::FILE_ALLOCATION_INFORMATION;
    // With a section handle.
    for (class, size) in [(eof, 0), (eof, 0x1000), (alloc, 0)] {
        assert_eq!(t.set_size(f, class, size), NtStatus::USER_MAPPED_FILE, "class {class} size {size:#x}");
    }
    assert_eq!(t.set_size(f, eof, 0x2000), NtStatus::SUCCESS, "unchanged EOF while mapped is allowed");
    assert_eq!(t.file_len("a"), 0x2000);
    assert_eq!(t.set_size(f, eof, 0x3000), NtStatus::SUCCESS, "growing is allowed");
    assert_eq!(t.file_len("a"), 0x3000);
    // Another open of the same file is refused too (the inode is mapped).
    let other = t.open(r"\??\C:\work\a", acc::GENERIC_WRITE);
    assert_eq!(t.set_size(other, eof, 0), NtStatus::USER_MAPPED_FILE);
    // With only a view (a held backing): the section handle is closed.
    let view = t.grant(h, PAGE_READONLY).unwrap().backing;
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.set_size(f, eof, 0x1000), NtStatus::USER_MAPPED_FILE);
    // After both go.
    drop(view);
    assert_eq!(t.set_size(f, eof, 0x1000), NtStatus::SUCCESS);
    assert_eq!(t.file_len("a"), 0x1000);
    // A pagefile section never marks a file.
    let p = ok(t.section(0, Some(0x1000), PAGE_READWRITE, Handle::NULL));
    assert_eq!(t.set_size(f, eof, 0), NtStatus::SUCCESS);
    assert_eq!(t.close(p), NtStatus::SUCCESS);
    // Delete is unchanged by a section.
    let g = t.mapped_file("b", b"data", RW | acc::DELETE);
    let s2 = ok(t.section(0, None, PAGE_READONLY, g));
    assert_eq!(t.close(g), NtStatus::SUCCESS, "the creating file handle closes");
    t.set_name(0, r"\??\C:\work\b");
    assert_eq!(
        t.call(RawCall::new(Sysno::NtDeleteFile, &[OA])),
        NtStatus::SUCCESS,
        "a data section does not block delete"
    );
    assert!(!t._dirs.path("work/b").exists());
    assert_eq!(t.core_of(s2).backing.stat().unwrap().0, 4, "the backing keeps the inode");
}

#[test]
fn file_position_is_untouched() {
    let mut t = T::new("sec-position");
    let f = t.mapped_file("a", &[5u8; 100], RW);
    assert_eq!(t.set_position(f, 42), NtStatus::SUCCESS);
    let h = ok(t.section(0, Some(0x2000), PAGE_READWRITE, f));
    assert_eq!(t.file_len("a"), 0x2000, "extended");
    assert_eq!(t.query_file(f, ic::FILE_POSITION_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u64(BUF).unwrap(), 42, "the position is unchanged by creation and extension");
    t.core_of(h).backing.sync_range(0, 0x2000).unwrap();
    assert_eq!(t.query_file(f, ic::FILE_POSITION_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u64(BUF).unwrap(), 42, "and by flush");
}

// ------------------------------------------------------------ image sections (D445)

/// A minimal image: headers 0x200 bytes, `.text` (RX) at 0x1000 and
/// `.data` (RW, 0x1800 bytes, 4 raw) at 0x2000; PE32 when `pe32`.
pub(super) fn tiny_image(machine: u16, pe32: bool, base: u64, characteristics: u16) -> Vec<u8> {
    let mut f = vec![0u8; 0x600];
    let p16 = |f: &mut Vec<u8>, o: usize, v: u16| f[o..o + 2].copy_from_slice(&v.to_le_bytes());
    let p32 = |f: &mut Vec<u8>, o: usize, v: u32| f[o..o + 4].copy_from_slice(&v.to_le_bytes());
    f[0..2].copy_from_slice(b"MZ");
    p32(&mut f, 0x3C, 0x40);
    f[0x40..0x44].copy_from_slice(b"PE\0\0");
    let opt_size = if pe32 { 224 } else { 240 };
    p16(&mut f, 0x44, machine);
    p16(&mut f, 0x46, 2);
    p16(&mut f, 0x54, opt_size as u16);
    p16(&mut f, 0x56, characteristics);
    let o = 0x58;
    p16(&mut f, o, if pe32 { 0x10b } else { 0x20b });
    p32(&mut f, o + 4, 0x200); // SizeOfCode
    p32(&mut f, o + 16, 0x1000); // entry
    if pe32 {
        p32(&mut f, o + 28, base as u32);
    } else {
        f[o + 24..o + 32].copy_from_slice(&base.to_le_bytes());
    }
    p32(&mut f, o + 32, 0x1000);
    p32(&mut f, o + 36, 0x200);
    p16(&mut f, o + 40, 6); // OS version 6.1
    p16(&mut f, o + 42, 1);
    p16(&mut f, o + 48, 6); // subsystem version 6.2
    p16(&mut f, o + 50, 2);
    p32(&mut f, o + 56, 0x4000);
    p32(&mut f, o + 60, 0x200);
    p32(&mut f, o + 64, 0x1234); // CheckSum
    p16(&mut f, o + 68, 2); // GUI
    p16(&mut f, o + 70, 0x0160);
    if pe32 {
        p32(&mut f, o + 72, 0x10_0000);
        p32(&mut f, o + 76, 0x2000);
        p32(&mut f, o + 92, 16);
    } else {
        f[o + 72..o + 80].copy_from_slice(&0x10_0000u64.to_le_bytes());
        f[o + 80..o + 88].copy_from_slice(&0x2000u64.to_le_bytes());
        p32(&mut f, o + 108, 16);
    }
    let t = o + opt_size;
    for (i, (name, rva, vsize, raw, chars)) in [
        (b".text\0\0\0", 0x1000u32, 0x10u32, 0x200u32, 0x6000_0020u32),
        (b".data\0\0\0", 0x2000, 0x1800, 0x400, 0xC000_0040),
    ]
    .into_iter()
    .enumerate()
    {
        let h = t + 40 * i;
        f[h..h + 8].copy_from_slice(name);
        p32(&mut f, h + 8, vsize);
        p32(&mut f, h + 12, rva);
        p32(&mut f, h + 16, 0x200);
        p32(&mut f, h + 20, raw);
        p32(&mut f, h + 36, chars);
    }
    f[0x200..0x210].fill(0xC3);
    f[0x400..0x404].copy_from_slice(b"DATA");
    f
}

const RO_FILE: u32 = acc::GENERIC_READ;

#[test]
fn image_sections_lay_out_the_image_with_its_protections() {
    install_parser();
    let mut t = T::new("sec-image");
    let f = t.mapped_file("a.dll", &tiny_image(0x8664, false, 0x1_8000_0000, 0x2022), RO_FILE);
    let h = ok(t.section_with(s::ALL_ACCESS, 0, Some(1), PAGE_READONLY, sec::IMAGE, f));
    let core = t.core_of(h);
    assert_eq!(core.size(), 0x4000, "SizeOfImage; MaximumSize is ignored");
    let image = core.image.as_ref().expect("an image section");
    assert_eq!(image.pages, vec![PAGE_READONLY, PAGE_EXECUTE_READ, PAGE_WRITECOPY, PAGE_WRITECOPY]);
    assert_eq!((image.preferred_base, image.machine, image.relocs_stripped), (0x1_8000_0000, 0x8664, false));
    // The memfd holds the laid-out image, never the file.
    let mut laid = vec![0u8; 0x4000];
    {
        use std::os::unix::fs::FileExt;
        let fd = core.backing.descriptor().try_clone_to_owned().unwrap();
        std::fs::File::from(fd).read_exact_at(&mut laid, 0).unwrap();
    }
    assert_eq!(&laid[..2], b"MZ");
    assert_eq!(&laid[0x1000..0x1010], &[0xC3; 0x10]);
    assert!(laid[0x1010..0x2000].iter().all(|&b| b == 0), "raw padding past VirtualSize is not copied");
    assert_eq!(&laid[0x2000..0x2004], b"DATA");
    assert!(laid[0x2004..].iter().all(|&b| b == 0));
    // Views: whole and copy-on-write whatever the protection asked.
    let g = t.grant(h, PAGE_READONLY).unwrap();
    assert!(!g.shared && g.image.is_some());
    assert_eq!(t.grant(h, PAGE_EXECUTE_WRITECOPY).map(|g| g.shared), Ok(false), "no effect on an image view");
    // SEC_IMAGE_NO_EXECUTE: PAGE_READONLY only, execute dropped.
    let ne = ok(t.section_with(s::ALL_ACCESS, 0, None, PAGE_READONLY, sec::IMAGE_NO_EXECUTE, f));
    let image = t.core_of(ne).image.clone().unwrap();
    assert_eq!(image.pages, vec![PAGE_READONLY, PAGE_READONLY, PAGE_WRITECOPY, PAGE_WRITECOPY]);
    assert_eq!(t.grant(ne, PAGE_WRITECOPY).err(), Some(NtStatus::SECTION_PROTECTION));
    assert!(t.grant(ne, PAGE_READONLY).is_ok());
    assert_eq!(
        t.section_with(s::ALL_ACCESS, 0, None, PAGE_EXECUTE_READ, sec::IMAGE_NO_EXECUTE, f).0,
        NtStatus::INVALID_PAGE_PROTECTION
    );
    // The file access the protection needs, as for data sections.
    assert_eq!(t.section_with(s::ALL_ACCESS, 0, None, PAGE_EXECUTE_READ, sec::IMAGE, f).0, NtStatus::ACCESS_DENIED);
    // A handle's access still bounds the view.
    let read_only = ok(t.section_with(s::QUERY | s::MAP_READ, 0, None, PAGE_READONLY, sec::IMAGE, f));
    assert_eq!(t.grant(read_only, PAGE_READWRITE).err(), Some(NtStatus::ACCESS_DENIED));
    assert_eq!(t.grant(read_only, PAGE_EXECUTE_READ).err(), Some(NtStatus::ACCESS_DENIED));
}

#[test]
fn image_section_statuses_follow_the_memory_manager() {
    install_parser();
    let mut t = T::new("sec-image-statuses");
    let c = |t: &mut T, file| t.section_with(s::ALL_ACCESS, 0, None, PAGE_READONLY, sec::IMAGE, file).0;
    let empty = t.mapped_file("e", b"", RO_FILE);
    assert_eq!(c(&mut t, empty), NtStatus::MAPPED_FILE_SIZE_ZERO);
    let text = t.mapped_file("t", b"twelve bytes", RO_FILE);
    assert_eq!(c(&mut t, text), NtStatus::INVALID_IMAGE_NOT_MZ);
    let mut no_sig = tiny_image(0x8664, false, 0x1_8000_0000, 0x2022);
    no_sig[0x40..0x44].copy_from_slice(b"NE\0\0");
    let no_sig = t.mapped_file("n", &no_sig, RO_FILE);
    assert_eq!(c(&mut t, no_sig), NtStatus::INVALID_IMAGE_NOT_MZ);
    let mut bad = tiny_image(0x8664, false, 0x1_8000_0000, 0x2022);
    bad[0x58 + 56..0x58 + 60].copy_from_slice(&0x3000u32.to_le_bytes()); // .data past SizeOfImage
    let bad = t.mapped_file("b", &bad, RO_FILE);
    assert_eq!(c(&mut t, bad), NtStatus::INVALID_IMAGE_FORMAT);
    let ia64 = t.mapped_file("ia64", &tiny_image(0x200, false, 0x1_8000_0000, 0x2022), RO_FILE);
    assert_eq!(c(&mut t, ia64), NtStatus::INVALID_IMAGE_FORMAT);
    assert_eq!(c(&mut t, Handle::NULL), NtStatus::INVALID_FILE_FOR_SECTION, "an image needs its file");
    // An x86 image is a valid image section.
    let x86 = t.mapped_file("x86.dll", &tiny_image(0x14c, true, 0x1000_0000, 0x2102), RO_FILE);
    assert_eq!(c(&mut t, x86), NtStatus::SUCCESS);
    // D840: a valid image in a file of 4 GiB (an overlay after it) is
    // STATUS_INVALID_FILE_FOR_SECTION (native run 48995863837, overlay-4g).
    let over = t.mapped_file("over.dll", &tiny_image(0x8664, false, 0x1_8000_0000, 0x2022), RO_FILE);
    std::fs::OpenOptions::new()
        .write(true)
        .open(t._dirs.path("work/over.dll"))
        .unwrap()
        .set_len(crate::sections::MAX_IMAGE_FILE + 1)
        .unwrap();
    assert_eq!(c(&mut t, over), NtStatus::INVALID_FILE_FOR_SECTION);
}

impl T {
    fn query_section(&mut self, h: Handle, class: u32, len: u64) -> (NtStatus, Vec<u8>, u64) {
        self.m.write_u64(OUT, 0).unwrap();
        let st = self.call(RawCall::new(Sysno::NtQuerySection, &[h.0, class as u64, QBUF, len, OUT]));
        let n = if st.is_success() { self.m.read_u64(OUT).unwrap() } else { 0 };
        (st, self.m.read_vec(QBUF, n as usize).unwrap(), n)
    }
}

#[test]
fn nt_query_section_reports_basic_and_image_information() {
    install_parser();
    use s::class as c;
    let mut t = T::new("sec-query");
    let f = t.mapped_file("x86.dll", &tiny_image(0x14c, true, 0x1000_0000, 0x2102), RO_FILE);
    let h = ok(t.section_with(s::ALL_ACCESS, 0, None, PAGE_READONLY, sec::IMAGE, f));
    let (st, basic, n) = t.query_section(h, c::BASIC, 24);
    assert_eq!((st, n), (NtStatus::SUCCESS, 24));
    let basic = SectionBasicInformation::read_from(&basic).unwrap();
    assert_eq!(basic.base_address, 0);
    assert_eq!(basic.allocation_attributes, sec::FILE | sec::IMAGE);
    assert_eq!(basic.maximum_size, 0x4000);
    let (st, info, n) = t.query_section(h, c::IMAGE, 0x40);
    assert_eq!((st, n), (NtStatus::SUCCESS, 0x40));
    let info = SectionImageInformation::read_from(&info).unwrap();
    assert_eq!(info.transfer_address, 0x1000_1000);
    assert_eq!(info.maximum_stack_size, 0x10_0000);
    assert_eq!(info.committed_stack_size, 0x2000);
    assert_eq!(info.sub_system_type, 2);
    assert_eq!((info.sub_system_minor_version, info.sub_system_major_version), (2, 6), "minor, then major");
    assert_eq!((info.major_operating_system_version, info.minor_operating_system_version), (6, 1));
    assert_eq!(info.image_characteristics, 0x2102);
    assert_eq!(info.dll_characteristics, 0x0160);
    assert_eq!(info.machine, 0x14c);
    assert_eq!(info.image_contains_code, 1);
    assert_eq!(info.image_flags, 0);
    assert_eq!(info.image_file_size, 0x600);
    assert_eq!(info.check_sum, 0x1234);
    let (st, base, _) = t.query_section(h, c::ORIGINAL_BASE, 8);
    assert_eq!((st, u64::from_le_bytes(base[..8].try_into().unwrap())), (NtStatus::SUCCESS, 0x1000_0000));
    // Lengths, classes, handles.
    assert_eq!(t.query_section(h, c::BASIC, 23).0, NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_section(h, c::IMAGE, 0x3F).0, NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_section(h, c::RELOCATION, 64).0, NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.query_section(h, 99, 64).0, NtStatus::INVALID_INFO_CLASS);
    let no_query = ok(t.section_with(s::MAP_READ, 0, None, PAGE_READONLY, sec::IMAGE, f));
    assert_eq!(t.query_section(no_query, c::BASIC, 24).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.query_section(f, c::BASIC, 24).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // A data section: basic only.
    let d = t.mapped_file("d", &[1u8; 100], RW);
    let data = ok(t.section(0, None, PAGE_READONLY, d));
    let (st, basic, _) = t.query_section(data, c::BASIC, 24);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(u32::from_le_bytes(basic[8..12].try_into().unwrap()), sec::FILE | sec::COMMIT);
    assert_eq!(u64::from_le_bytes(basic[16..24].try_into().unwrap()), 100);
    assert_eq!(t.query_section(data, c::IMAGE, 64).0, NtStatus::SECTION_NOT_IMAGE);
    let pf = ok(t.section(0, Some(10), PAGE_READWRITE, Handle::NULL));
    let (_, basic, _) = t.query_section(pf, c::BASIC, 24);
    assert_eq!(u32::from_le_bytes(basic[8..12].try_into().unwrap()), sec::COMMIT);
}

#[test]
fn a_mapped_image_refuses_writes_deletes_and_truncation() {
    install_parser();
    let mut t = T::new("sec-image-share");
    let image = tiny_image(0x8664, false, 0x1_8000_0000, 0x2022);
    let f = t.mapped_file("a.dll", &image, acc::GENERIC_READ);
    let w = t.open(r"\??\C:\work\a.dll", acc::GENERIC_READ | acc::GENERIC_WRITE);
    let h = ok(t.section_with(s::ALL_ACCESS, 0, None, PAGE_READONLY, sec::IMAGE, f));
    let open = |t: &mut T, access: u32, options: u32| {
        t.create(0, r"\??\C:\work\a.dll", access | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC | options).0
    };
    assert_eq!(open(&mut t, acc::GENERIC_WRITE, 0), NtStatus::SHARING_VIOLATION, "MmFlushForWrite");
    assert_eq!(open(&mut t, acc::FILE_WRITE_DATA, 0), NtStatus::SHARING_VIOLATION);
    assert_eq!(open(&mut t, acc::DELETE, opt::FILE_DELETE_ON_CLOSE), NtStatus::CANNOT_DELETE, "MmFlushForDelete");
    assert_eq!(open(&mut t, acc::GENERIC_READ, 0), NtStatus::SUCCESS, "reading is fine");
    assert_eq!(open(&mut t, acc::FILE_APPEND_DATA, 0), NtStatus::SUCCESS, "only FILE_WRITE_DATA is checked");
    // A delete disposition: classic, POSIX, POSIX with the image check.
    let d = t.open(r"\??\C:\work\a.dll", acc::DELETE);
    let dispose = |t: &mut T, flags: u32| {
        t.m.write_u32(EOF, flags).unwrap();
        t.call(RawCall::new(
            Sysno::NtSetInformationFile,
            &[d.0, IOSB, EOF, 4, ic::FILE_DISPOSITION_INFORMATION_EX as u64],
        ))
    };
    use nt_types::file::disposition_ex as dx;
    assert_eq!(dispose(&mut t, dx::DELETE), NtStatus::CANNOT_DELETE);
    assert_eq!(
        dispose(&mut t, dx::DELETE | dx::POSIX_SEMANTICS | dx::FORCE_IMAGE_SECTION_CHECK),
        NtStatus::CANNOT_DELETE
    );
    // Truncation through a handle opened before the section.
    assert_eq!(t.set_size(w, ic::FILE_END_OF_FILE_INFORMATION, 0x100), NtStatus::USER_MAPPED_FILE);
    // A view keeps it mapped after the section handle closes.
    let view = t.grant(h, PAGE_READONLY).unwrap();
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(open(&mut t, acc::GENERIC_WRITE, 0), NtStatus::SHARING_VIOLATION, "a view outlives the handle");
    drop(view);
    assert_eq!(open(&mut t, acc::GENERIC_WRITE, 0), NtStatus::SUCCESS, "nothing maps it any more");
    assert_eq!(dispose(&mut t, dx::DELETE), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(t._dirs.path("work/a.dll")).unwrap(), image, "never written");
}

// ----- named sections across a family (D532) -----

impl T {
    /// The files in the test's `run/sections/` directory.
    fn section_files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self._dirs.path(".sections"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}

#[test]
fn a_named_pagefile_section_has_a_file_until_its_last_handle_closes() {
    let mut t = T::new("sec-file");
    let unnamed = ok(t.section(0, Some(0x2000), PAGE_READWRITE, Handle::NULL));
    assert!(t.section_files().is_empty(), "an unnamed section keeps a memfd");
    let oa = t.sec_name(NAME_1, 0);
    let named = ok(t.section(oa, Some(0x3000), PAGE_READWRITE, Handle::NULL));
    let files = t.section_files();
    assert_eq!(files.len(), 1);
    let len = std::fs::metadata(t._dirs.path(&format!(".sections/{}", files[0]))).unwrap().len();
    assert_eq!(len, 0x3000);
    assert!(!t.core_of(named).file, "still a pagefile section");
    let oa = t.sec_name(NAME_1, 0);
    let again = ok(t.open_section(s::MAP_READ, oa));
    assert_eq!(t.close(named), NtStatus::SUCCESS);
    assert_eq!(t.section_files().len(), 1, "a handle is still open");
    assert_eq!(t.close(again), NtStatus::SUCCESS);
    assert!(t.section_files().is_empty(), "the last handle unlinks it");
    assert_eq!(t.close(unnamed), NtStatus::SUCCESS);
}

/// The family section named `name`, as the catalog holds it.
fn catalog_section(fam: &crate::family::Family, name: &str) -> Option<crate::family::SectionInfo> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let g = fam.lock();
    let id = fam.lookup_name(&g, &units, false)?;
    fam.section(&g, id)
}

#[test]
fn a_named_section_enters_the_family_catalog_when_made_and_when_promoted() {
    let mut t = T::new("sec-catalog");
    // Made before the family: promoted with it.
    let oa = t.sec_name(NAME_1, 0);
    let before = ok(t.section(oa, Some(0x2000), PAGE_READWRITE, Handle::NULL));
    let fam = t.b.family().unwrap();
    let info = catalog_section(&fam, NAME_1).expect("promoted");
    assert_eq!((info.size, info.protection), (0x2000, PAGE_READWRITE));
    assert_eq!(t.section_files(), vec![crate::family::section_file_name(info.file_id)]);
    // Made in a family member: entered at once.
    let name_2 = r"\BaseNamedObjects\minwine-section-2";
    let oa = t.sec_name(name_2, 0);
    let after = ok(t.section(oa, Some(0x1000), PAGE_READONLY, Handle::NULL));
    assert_eq!(catalog_section(&fam, name_2).map(|i| i.protection), Some(PAGE_READONLY));
    assert_eq!(t.section_files().len(), 2);
    let in_use = fam.objects_in_use();
    // The last handle drops this member's reference; the family unlinks.
    assert_eq!(t.close(before), NtStatus::SUCCESS);
    assert_eq!(t.close(after), NtStatus::SUCCESS);
    assert!(t.section_files().is_empty());
    assert_eq!(fam.objects_in_use(), in_use - 2);
    assert!(catalog_section(&fam, NAME_1).is_none());
}

#[test]
fn another_members_section_is_opened_by_name_and_outlives_this_members_handles() {
    let mut t = T::new("sec-member");
    let fam = t.b.family().unwrap();
    // Another member, simulated by a second mapping of the arena with its
    // own liveness lock, makes a section and its file.
    let i = fam.reserve_member(0x1000).unwrap();
    let other = crate::family::Family::attach(fam.fd().try_clone_to_owned().unwrap(), i).unwrap();
    fam.release_reservation(i);
    let dir = std::fs::File::open(t._dirs.path(".sections")).unwrap();
    other.set_sections_dir(std::os::fd::OwnedFd::from(dir));
    let file_id = 0x0000_0001_0000_0001;
    let path = t._dirs.path(&format!(".sections/{}", crate::family::section_file_name(file_id)));
    std::fs::write(&path, vec![0x5Au8; 0x2000]).unwrap();
    {
        let units: Vec<u16> = NAME_1.encode_utf16().collect();
        let g = other.lock();
        let info = crate::family::SectionInfo { file_id, size: 0x2000, protection: PAGE_READWRITE };
        let id = other.create_section(&g, info).unwrap();
        other.insert_name(&g, &units, id).unwrap();
    }
    // Opened here by name: the same file, as a pagefile section.
    let oa = t.sec_name(NAME_1, 0);
    let h = ok(t.open_section(s::MAP_READ | s::MAP_WRITE, oa));
    let core = t.core_of(h);
    assert_eq!((core.size(), core.protection, core.file), (0x2000, PAGE_READWRITE, false));
    assert_eq!(t.grant(h, PAGE_READWRITE).unwrap().size, 0x2000);
    // A create of the name: a collision, or the same section with OPENIF.
    let oa = t.sec_name(NAME_1, 0);
    assert_eq!(t.section(oa, Some(0x1000), PAGE_READWRITE, Handle::NULL).0, NtStatus::OBJECT_NAME_COLLISION);
    let oa = t.sec_name(NAME_1, OBJ_OPENIF);
    let (st, h2) = t.section(oa, Some(0x1000), PAGE_READWRITE, Handle::NULL);
    assert_eq!(st, NtStatus::OBJECT_NAME_EXISTS);
    assert!(Arc::ptr_eq(&t.core_of(h2), &core), "the same section");
    drop(core);
    // This member's handles go: the other member still holds the file.
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.close(h2), NtStatus::SUCCESS);
    assert!(path.exists());
    // The other member goes too: its reference is swept, the file unlinked.
    drop(other);
    fam.sweep();
    assert!(!path.exists());
    // A name of another type is a type mismatch.
    let units: Vec<u16> = r"\BaseNamedObjects\an-event".encode_utf16().collect();
    let i = fam.reserve_member(0x2000).unwrap();
    let other = crate::family::Family::attach(fam.fd().try_clone_to_owned().unwrap(), i).unwrap();
    fam.release_reservation(i);
    {
        let g = other.lock();
        let id = other.create_object(&g, crate::family::ObjState::Event { manual: true, signaled: false }).unwrap();
        other.insert_name(&g, &units, id).unwrap();
    }
    let oa = t.sec_name(r"\BaseNamedObjects\an-event", 0);
    assert_eq!(t.open_section(s::MAP_READ, oa).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // To create, it is a name that is taken (D1300).
    for (attributes, want) in [(0, NtStatus::OBJECT_NAME_COLLISION), (OBJ_OPENIF, NtStatus::OBJECT_TYPE_MISMATCH)] {
        let oa = t.sec_name(r"\BaseNamedObjects\an-event", attributes);
        assert_eq!(t.section(oa, Some(0x1000), PAGE_READWRITE, Handle::NULL).0, want);
    }
}

/// D981: an image view's success status. Native runs 50464881772 and
/// 50465955894 of m11_mapdll_probe: with `MEM_DIFFERENT_IMAGE_BASE_OK`, a
/// view at a requested base away from the preferred one is 0x40000036 and
/// one at the preferred base (`nobase`) 0; without the flag (`map.plain`)
/// 0 at the preferred base, and `STATUS_IMAGE_NOT_AT_BASE` elsewhere (D445).
#[test]
fn image_view_status_follows_the_different_base_flag() {
    use crate::sections::image_view_status;
    const AMD64: u16 = 0x8664;
    let (preferred, elsewhere) = (0x1_8000_0000, 0x3FF7_0000_0000);
    assert_eq!(NtStatus::IMAGE_AT_DIFFERENT_BASE.to_raw(), 0x4000_0036);
    assert_eq!(image_view_status(AMD64, AMD64, elsewhere, preferred, true), NtStatus::IMAGE_AT_DIFFERENT_BASE);
    assert_eq!(image_view_status(AMD64, AMD64, preferred, preferred, true), NtStatus::SUCCESS);
    assert_eq!(image_view_status(AMD64, AMD64, preferred, preferred, false), NtStatus::SUCCESS);
    assert_eq!(image_view_status(AMD64, AMD64, elsewhere, preferred, false), NtStatus::IMAGE_NOT_AT_BASE);
    for flag in [false, true] {
        assert_eq!(image_view_status(0x14C, AMD64, elsewhere, preferred, flag), NtStatus::IMAGE_MACHINE_TYPE_MISMATCH);
        assert_eq!(image_view_status(0x14C, AMD64, preferred, preferred, flag), NtStatus::IMAGE_MACHINE_TYPE_MISMATCH);
    }
    assert!(NtStatus::IMAGE_AT_DIFFERENT_BASE.is_success(), "an informational status");
}
