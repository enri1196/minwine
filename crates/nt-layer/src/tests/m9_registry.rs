//! The registry calls (M9 Task 19, D305 to D307) against `VecMemory`: the
//! rules native runs r3 to r6 measured, argument errors included. Each test
//! has its own prefix, so its own store (D304).

use std::path::PathBuf;

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, VecMemory, field};
use nt_abi::Limits;
use nt_types::abi::{BuffPtr, KeyValueEntry, ObjectAttributes, UnicodeString};
use nt_types::registry::{access as ka, key_class as kc, notify as nf, options as ko, value_class as vc};
use nt_types::{Handle, NtStatus, RawCall, Sysno};

use super::information;
use crate::pending::{CopyFault, CopyOut};
use crate::{CallCtx, NtLayer, Roots, Streams, SystemInfo, Vfs};

const CTX: CallCtx = CallCtx { pid: 8, tid: 12 };

const OUT: u64 = 0x1_0000;
const DISP: u64 = 0x1_0008;
const RLEN: u64 = 0x1_0010;
const IOSB: u64 = 0x1_0020;
const OA: u64 = 0x1_0100;
const NAME: u64 = 0x1_0200;
const VNAME: u64 = 0x4_0000;
const DATA: u64 = 0x2_0000;
const BUF: u64 = 0x3_0000;

struct Mem<'a>(&'a VecMemory);

impl CopyOut for Mem<'_> {
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), CopyFault> {
        self.0.write(addr, data).map_err(|_| CopyFault)
    }
}

/// A prefix (with `drive_c`) of its own, removed on drop.
struct Prefix(PathBuf);

impl Prefix {
    fn new(name: &str) -> Prefix {
        let p = std::env::temp_dir().join(format!("minwine-reg-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("drive_c")).unwrap();
        Prefix(p)
    }

    fn layer(&self) -> NtLayer {
        let vfs = Vfs::new(&Roots { drive_c: &self.0.join("drive_c"), system32: None, work: None }).unwrap();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 })
    }
}

impl Drop for Prefix {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct R {
    b: NtLayer,
    m: VecMemory,
}

fn u(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn sz(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

impl R {
    fn new(p: &Prefix) -> R {
        let m = VecMemory::new();
        m.map(OUT, 0x100).map(OA, 0x100).map(NAME, 0x2000).map(VNAME, 0x1_0000).map(DATA, 0x1_0000).map(BUF, 0x1_0000);
        R { b: p.layer(), m }
    }

    fn call(&mut self, nr: Sysno, args: &[u64]) -> NtStatus {
        let req = match nt_abi::decode(&RawCall::new(nr, args), &self.m, &Limits::default()) {
            Ok(r) => r,
            Err(s) => return s,
        };
        let reply = self.b.handle(&CTX, req);
        let c = nt_abi::complete(&reply, &self.m);
        if let Some(h) = c.orphan {
            self.b.close_orphan(h);
        }
        self.b.publish_registry(&mut Mem(&self.m));
        c.status
    }

    /// A `UNICODE_STRING` at `at` (its text 16 bytes after).
    fn ustr(&self, at: u64, units: &[u16]) {
        let bytes: Vec<u8> = units.iter().flat_map(|c| c.to_le_bytes()).collect();
        let text = GuestPtr::<UnicodeString>::new(at).add(1).addr();
        let n = bytes.len() as u16;
        let us = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(text) };
        self.m.write_pod(GuestPtr::new(at), &us).unwrap();
        self.m.write(text, &bytes).unwrap();
    }

    fn oa(&self, root: Handle, name: &str) {
        self.oa_at(OA, NAME, root, name);
    }

    fn create(&mut self, root: Handle, name: &str, access: u32, options: u32) -> (NtStatus, Handle, u32) {
        self.oa(root, name);
        self.m.write_u64(OUT, 0).unwrap();
        self.m.write_u32(DISP, 0).unwrap();
        let s = self.call(Sysno::NtCreateKey, &[OUT, access as u64, OA, 0, 0, options as u64, DISP]);
        (s, Handle(self.m.read_u64(OUT).unwrap()), self.m.read_u32(DISP).unwrap())
    }

    fn mk(&mut self, root: Handle, name: &str) -> Handle {
        let (s, h, _) = self.create(root, name, ka::ALL, 0);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        h
    }

    fn open(&mut self, root: Handle, name: &str, access: u32, options: u32) -> (NtStatus, Handle) {
        self.oa(root, name);
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(Sysno::NtOpenKeyEx, &[OUT, access as u64, OA, options as u64]);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn set(&mut self, h: Handle, name: &str, ty: u32, data: &[u8]) -> NtStatus {
        self.ustr(VNAME, &u(name));
        self.m.write(DATA, data).unwrap();
        self.call(Sysno::NtSetValueKey, &[h.0, VNAME, 0, ty as u64, DATA, data.len() as u64])
    }

    fn query_value(&mut self, h: Handle, name: &str, class: u32, len: u32) -> (NtStatus, Vec<u8>, u32) {
        self.ustr(VNAME, &u(name));
        self.m.write(BUF, &[0xCC; 256]).unwrap();
        self.m.write_u32(RLEN, 0xDEAD).unwrap();
        let s = self.call(Sysno::NtQueryValueKey, &[h.0, VNAME, class as u64, BUF, len as u64, RLEN]);
        (s, self.m.read_vec(BUF, len.min(256) as usize).unwrap(), self.m.read_u32(RLEN).unwrap())
    }

    fn query_key(&mut self, h: Handle, class: u32, len: u32) -> (NtStatus, Vec<u8>, u32) {
        self.m.write_u32(RLEN, 0xDEAD).unwrap();
        let s = self.call(Sysno::NtQueryKey, &[h.0, class as u64, BUF, len as u64, RLEN]);
        let rl = self.m.read_u32(RLEN).unwrap();
        (s, self.m.read_vec(BUF, (len.min(rl)) as usize).unwrap(), rl)
    }

    fn name_of(&mut self, h: Handle) -> String {
        let (s, b, _) = self.query_key(h, kc::NAME, 4096);
        assert_eq!(s, NtStatus::SUCCESS);
        let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        String::from_utf16_lossy(&b[4..4 + n].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
    }

    fn enum_names(&mut self, h: Handle) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0.. {
            let s = self.call(Sysno::NtEnumerateKey, &[h.0, i, kc::BASIC as u64, BUF, 4096, RLEN]);
            if s == NtStatus::NO_MORE_ENTRIES {
                break;
            }
            assert_eq!(s, NtStatus::SUCCESS);
            let b = self.m.read_vec(BUF, 4096).unwrap();
            let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
            out.push(String::from_utf16_lossy(
                &b[16..16 + n].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>(),
            ));
        }
        out
    }

    fn close(&mut self, h: Handle) -> NtStatus {
        self.call(Sysno::NtClose, &[h.0])
    }
}

fn machine(r: &mut R) -> Handle {
    let (s, h) = r.open(Handle::NULL, r"\Registry\Machine", ka::ALL, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    h
}

#[test]
fn names_paths_and_argument_errors() {
    let p = Prefix::new("names");
    let mut r = R::new(&p);
    let (s, k, d) = r.create(Handle::NULL, r"\Registry\Machine\SOFTWARE\Test", ka::ALL, 0);
    assert_eq!((s, d), (NtStatus::SUCCESS, 1));
    assert_eq!(r.name_of(k), r"\REGISTRY\MACHINE\SOFTWARE\Test");
    let (s, again, d) = r.create(Handle::NULL, r"\registry\MACHINE\software\TEST", ka::READ, 0);
    assert_eq!((s, d), (NtStatus::SUCCESS, 2), "case-insensitive; opened");
    assert_eq!(r.name_of(again), r"\REGISTRY\MACHINE\SOFTWARE\Test", "the spelling kept");
    // Empty components and a trailing separator are skipped (r3).
    let (s, sub, _) = r.create(k, r"a\\b", ka::ALL, 0);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND, "a is missing: only the last component is created");
    let a = r.mk(k, "a");
    let (s, sub2, _) = r.create(k, r"a\\b\", ka::ALL, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(sub2), r"\REGISTRY\MACHINE\SOFTWARE\Test\a\b");
    let _ = (sub, a);
    // `.` and `..` are names.
    let dot = r.mk(k, "..");
    assert_eq!(r.name_of(dot), r"\REGISTRY\MACHINE\SOFTWARE\Test\..");
    // Absolute and relative syntax.
    assert_eq!(r.open(Handle::NULL, "Registry\\Machine", ka::READ, 0).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    assert_eq!(r.open(k, r"\a", ka::READ, 0).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    assert_eq!(r.open(Handle::NULL, r"\??\HKLM", ka::READ, 0).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(r.open(Handle::NULL, r"\Registry\Nonexistent", ka::READ, 0).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let (s, root) = r.open(Handle::NULL, r"\Registry", ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(root), r"\REGISTRY");
    assert_eq!(r.enum_names(root), ["A", "MACHINE", "USER"]);
    // Name lengths (r3: 256 units, 257 refused).
    assert_eq!(r.create(k, &"k".repeat(256), ka::ALL, 0).0, NtStatus::SUCCESS);
    assert_eq!(r.create(k, &"k".repeat(257), ka::ALL, 0).0, NtStatus::INVALID_PARAMETER);
    // OBJECT_ATTRIBUTES errors.
    assert_eq!(r.call(Sysno::NtCreateKey, &[OUT, ka::ALL as u64, 0, 0, 0, 0, 0]), NtStatus::ACCESS_VIOLATION);
    r.oa(Handle::NULL, "x");
    r.m.write_pod(field!(GuestPtr::<ObjectAttributes>::new(OA), ObjectAttributes.object_name), &0).unwrap();
    assert_eq!(r.call(Sysno::NtOpenKey, &[OUT, ka::READ as u64, OA]), NtStatus::ACCESS_VIOLATION);
    r.oa(k, "x");
    r.m.write(NAME, &3u16.to_le_bytes()).unwrap();
    assert_eq!(r.call(Sysno::NtOpenKey, &[OUT, ka::READ as u64, OA]), NtStatus::OBJECT_NAME_INVALID);
    r.oa(k, "x");
    r.m.write_pod(field!(GuestPtr::<ObjectAttributes>::new(OA), ObjectAttributes.length), &0).unwrap();
    assert_eq!(r.call(Sysno::NtOpenKey, &[OUT, ka::READ as u64, OA]), NtStatus::INVALID_PARAMETER);
    r.oa(k, "a");
    r.m.write_pod(field!(GuestPtr::<ObjectAttributes>::new(OA), ObjectAttributes.attributes), &0x8000_0040).unwrap();
    assert_eq!(r.call(Sysno::NtOpenKey, &[OUT, ka::READ as u64, OA]), NtStatus::INVALID_PARAMETER);
    r.oa(Handle(0x1234), "a");
    assert_eq!(r.call(Sysno::NtOpenKey, &[OUT, ka::READ as u64, OA]), NtStatus::INVALID_HANDLE);
    r.oa(k, "a");
    assert_eq!(r.call(Sysno::NtOpenKey, &[0, ka::READ as u64, OA]), NtStatus::ACCESS_VIOLATION);
    // Options and access.
    assert_eq!(r.create(k, "o", ka::ALL, 0x20).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(r.open(k, "a", ka::READ, ko::VOLATILE).0, NtStatus::INVALID_PARAMETER_4);
    assert_eq!(r.open(k, "a", 0, 0).0, NtStatus::ACCESS_DENIED, "zero access (r3)");
    assert_eq!(r.open(k, "a", ka::READ | 0x0010_0000, 0).0, NtStatus::ACCESS_DENIED, "SYNCHRONIZE (r4)");
    assert_eq!(r.open(k, "a", ka::READ | ka::WOW64_32KEY | ka::WOW64_64KEY, 0).0, NtStatus::INVALID_PARAMETER);
    r.oa(k, "t");
    assert_eq!(
        r.call(Sysno::NtCreateKeyTransacted, &[OUT, ka::ALL as u64, OA, 0, 0, 0, DISP, 0]),
        NtStatus::INVALID_TRANSACTION
    );
    assert_eq!(
        r.call(Sysno::NtCreateKeyTransacted, &[OUT, ka::ALL as u64, OA, 0, 0, 0, DISP, 0x44]),
        NtStatus::INVALID_HANDLE
    );
    // Depth: the full path is at most 512 components (r3).
    let mut cur = r.mk(k, "deep");
    let mut made = 0;
    loop {
        let (s, h, _) = r.create(cur, "d", ka::ALL, 0);
        if s != NtStatus::SUCCESS {
            assert_eq!(s, NtStatus::INVALID_PARAMETER);
            break;
        }
        cur = h;
        made += 1;
    }
    // REGISTRY, MACHINE, SOFTWARE, Test, deep: 5 components, then 507.
    assert_eq!(made, 507);
}

#[test]
fn values_and_information_classes() {
    let p = Prefix::new("values");
    let mut r = R::new(&p);
    let m = machine(&mut r);
    let k = r.mk(m, r"SOFTWARE\buf");
    assert_eq!(r.set(k, "sz", 1, &sz("hello")), NtStatus::SUCCESS);
    // As r3 printed them (`buf-ntqueryvalue`).
    let (s, b, rl) = r.query_value(k, "sz", vc::BASIC, 12);
    assert_eq!((s, rl), (NtStatus::BUFFER_OVERFLOW, 16));
    assert_eq!(&b[..12], [0, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0, 0]);
    let (s, b, rl) = r.query_value(k, "sz", vc::BASIC, 8);
    assert_eq!((s, rl, b[0]), (NtStatus::BUFFER_TOO_SMALL, 16, 0xCC), "nothing copied");
    let (s, b, rl) = r.query_value(k, "sz", vc::PARTIAL, 1000);
    assert_eq!((s, rl), (NtStatus::SUCCESS, 24));
    assert_eq!(&b[12..24], &sz("hello")[..]);
    assert_eq!(r.query_value(k, "SZ", vc::FULL, 20).0, NtStatus::BUFFER_OVERFLOW, "case-insensitive");
    assert_eq!(r.query_value(k, "absent", vc::BASIC, 100).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(r.query_value(k, "sz", 5, 100).0, NtStatus::INVALID_PARAMETER);
    // Argument errors.
    r.ustr(VNAME, &u("sz"));
    assert_eq!(r.call(Sysno::NtQueryValueKey, &[k.0, VNAME, 2, BUF + 1, 64, RLEN]), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(r.call(Sysno::NtQueryValueKey, &[k.0, VNAME, 2, BUF, 64, 0]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(r.call(Sysno::NtQueryValueKey, &[k.0, 0, 2, BUF, 64, RLEN]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(r.call(Sysno::NtSetValueKey, &[k.0, VNAME, 0, 4, 0, 4]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(r.call(Sysno::NtSetValueKey, &[k.0, VNAME, 0, 4, 0, 0]), NtStatus::SUCCESS, "no data, size 0");
    assert_eq!(r.set(k, &"v".repeat(16_384), 4, &[1, 0, 0, 0]), NtStatus::INVALID_PARAMETER);
    assert_eq!(r.set(k, &"v".repeat(16_383), 4, &[1, 0, 0, 0]), NtStatus::SUCCESS);
    // Key classes (r3 `buf-ntquerykey`): sizes and statuses.
    let (s, _, rl) = r.query_key(k, kc::BASIC, 16);
    assert_eq!((s, rl), (NtStatus::BUFFER_OVERFLOW, 22));
    assert_eq!(r.query_key(k, kc::FULL, 24).0, NtStatus::BUFFER_TOO_SMALL);
    let (s, b, _) = r.query_key(k, kc::FULL, 100);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(u32::from_le_bytes(b[32..36].try_into().unwrap()), 2, "two values");
    assert_eq!(u32::from_le_bytes(b[36..40].try_into().unwrap()), 16_383 * 2, "the longest name, in bytes");
    assert_eq!(r.query_key(k, kc::FLAGS, 4).0, NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(r.query_key(k, 9, 100).0, NtStatus::INVALID_PARAMETER);
    // Enumeration.
    assert_eq!(r.call(Sysno::NtEnumerateValueKey, &[k.0, 5, 0, BUF, 100, RLEN]), NtStatus::NO_MORE_ENTRIES);
    assert_eq!(r.call(Sysno::NtEnumerateKey, &[k.0, 0, 0, BUF, 100, RLEN]), NtStatus::NO_MORE_ENTRIES);
    assert_eq!(r.call(Sysno::NtEnumerateKey, &[k.0, 0, kc::NAME as u64, BUF, 100, RLEN]), NtStatus::INVALID_PARAMETER);
    // Deleting values.
    r.ustr(VNAME, &u("SZ"));
    assert_eq!(r.call(Sysno::NtDeleteValueKey, &[k.0, VNAME]), NtStatus::SUCCESS);
    assert_eq!(r.call(Sysno::NtDeleteValueKey, &[k.0, VNAME]), NtStatus::OBJECT_NAME_NOT_FOUND);
    // NtQueryMultipleValueKey: packed, the entries written (r3).
    r.set(k, "m1", 1, &sz("one"));
    r.set(k, "m2", 4, &2u32.to_le_bytes());
    let entries = GuestPtr::<KeyValueEntry>::new(BUF + 0x1000);
    r.ustr(VNAME, &u("m1"));
    r.ustr(VNAME + 0x100, &u("m2"));
    r.m.write_pod(field!(entries, KeyValueEntry.value_name), &VNAME).unwrap();
    r.m.write_pod(field!(entries.add(1), KeyValueEntry.value_name), &(VNAME + 0x100)).unwrap();
    r.m.write_u32(RLEN, 64).unwrap();
    let c = [k.0, entries.addr(), 2, BUF, RLEN, DISP];
    assert_eq!(r.call(Sysno::NtQueryMultipleValueKey, &c), NtStatus::SUCCESS);
    assert_eq!((r.m.read_u32(RLEN).unwrap(), r.m.read_u32(DISP).unwrap()), (12, 12));
    let e = r.m.read_pod(entries).unwrap();
    assert_eq!((e.data_length, e.data_offset, e.type_), (8, 0, 1));
    let e = r.m.read_pod(entries.add(1)).unwrap();
    assert_eq!((e.data_length, e.data_offset, e.type_), (4, 8, 4));
    r.m.write_u32(RLEN, 4).unwrap();
    assert_eq!(r.call(Sysno::NtQueryMultipleValueKey, &c), NtStatus::BUFFER_OVERFLOW);
}

#[test]
fn access_deleted_keys_rename_and_volatility() {
    let p = Prefix::new("access");
    let mut r = R::new(&p);
    let m = machine(&mut r);
    let k = r.mk(m, r"SOFTWARE\acc");
    r.set(k, "x", 4, &[1, 0, 0, 0]);
    let (_, q) = r.open(k, "", ka::QUERY_VALUE, 0);
    assert_eq!(r.set(q, "y", 4, &[1, 0, 0, 0]), NtStatus::ACCESS_DENIED);
    assert_eq!(r.query_value(q, "x", 2, 64).0, NtStatus::SUCCESS);
    let (_, w) = r.open(k, "", ka::SET_VALUE, 0);
    assert_eq!(r.query_key(w, kc::BASIC, 100).0, NtStatus::ACCESS_DENIED);
    assert_eq!(r.query_key(w, kc::NAME, 100).0, NtStatus::SUCCESS, "names need no access (r3)");
    // Relative opens need no access on the root (r3).
    let (_, n) = r.open(k, "", ka::NOTIFY, 0);
    assert_eq!(r.create(n, "child", ka::ALL, 0).0, NtStatus::SUCCESS);
    // A duplicate cannot add rights (r3).
    assert_eq!(
        r.call(
            Sysno::NtDuplicateObject,
            &[Handle::CURRENT_PROCESS.0, q.0, Handle::CURRENT_PROCESS.0, OUT, ka::SET_VALUE as u64, 0, 0]
        ),
        NtStatus::ACCESS_DENIED
    );
    // Waiting on a key (r3, r4).
    assert_eq!(r.call(Sysno::NtWaitForSingleObject, &[k.0, 0, 0]), NtStatus::ACCESS_DENIED);
    // Deleting.
    let (_, del) = r.open(k, "", ka::ALL, 0);
    assert_eq!(r.call(Sysno::NtDeleteKey, &[del.0]), NtStatus::CANNOT_DELETE, "a subkey");
    let (_, c) = r.open(k, "child", ka::ALL, 0);
    assert_eq!(r.call(Sysno::NtDeleteKey, &[c.0]), NtStatus::SUCCESS);
    assert_eq!(r.call(Sysno::NtDeleteKey, &[c.0]), NtStatus::SUCCESS, "again (r3)");
    assert_eq!(r.set(c, "v", 4, &[0; 4]), NtStatus::KEY_DELETED);
    assert_eq!(r.query_key(c, kc::BASIC, 100).0, NtStatus::KEY_DELETED);
    assert_eq!(r.create(c, "x", ka::ALL, 0).0, NtStatus::KEY_DELETED);
    let (_, q2) = r.open(Handle::NULL, r"\Registry\Machine", ka::READ, 0);
    assert_eq!(r.call(Sysno::NtDeleteKey, &[q2.0]), NtStatus::ACCESS_DENIED, "no DELETE");
    assert_eq!(r.call(Sysno::NtDeleteKey, &[m.0]), NtStatus::ACCESS_DENIED, "a hive root");
    // Rename (r3): collisions, even another spelling, are STATUS_CANNOT_DELETE.
    let r1 = r.mk(k, "ren1");
    let _r2 = r.mk(k, "ren2");
    r.ustr(VNAME, &u("REN2"));
    assert_eq!(r.call(Sysno::NtRenameKey, &[r1.0, VNAME]), NtStatus::CANNOT_DELETE);
    r.ustr(VNAME, &u("REN1"));
    assert_eq!(r.call(Sysno::NtRenameKey, &[r1.0, VNAME]), NtStatus::CANNOT_DELETE);
    r.ustr(VNAME, &u(r"a\b"));
    assert_eq!(r.call(Sysno::NtRenameKey, &[r1.0, VNAME]), NtStatus::INVALID_PARAMETER);
    r.ustr(VNAME, &u("ren3"));
    assert_eq!(r.call(Sysno::NtRenameKey, &[q.0, VNAME]), NtStatus::ACCESS_DENIED);
    assert_eq!(r.call(Sysno::NtRenameKey, &[r1.0, VNAME]), NtStatus::SUCCESS);
    assert_eq!(r.name_of(r1), r"\REGISTRY\MACHINE\SOFTWARE\acc\ren3");
    // Volatility and enumeration order (r3, r4).
    let o = r.mk(k, "order");
    for (n, opt) in [("b", ko::VOLATILE), ("a", 0), ("c", 0), ("a2", ko::VOLATILE), ("B1", 0), ("0", ko::VOLATILE)] {
        assert_eq!(r.create(o, n, ka::ALL, opt).0, NtStatus::SUCCESS);
    }
    assert_eq!(r.enum_names(o), ["a", "B1", "c", "0", "a2", "b"]);
    let (_, v) = r.open(o, "b", ka::ALL, 0);
    assert_eq!(r.create(v, "p", ka::ALL, 0).0, NtStatus::CHILD_MUST_BE_VOLATILE);
    let (s, _, d) = r.create(o, "a", ka::ALL, ko::VOLATILE);
    assert_eq!((s, d), (NtStatus::SUCCESS, 2), "an existing key keeps its kind");
    let (_, b, _) = r.query_key(v, kc::FLAGS, 12);
    assert_eq!(b, [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    // NtSetInformationKey (r3).
    assert_eq!(r.call(Sysno::NtSetInformationKey, &[o.0, 0, DATA, 4]), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(r.call(Sysno::NtSetInformationKey, &[o.0, 6, DATA, 4]), NtStatus::INVALID_INFO_CLASS);
    r.m.write_u32(DATA, 0x2).unwrap();
    assert_eq!(r.call(Sysno::NtSetInformationKey, &[o.0, 5, DATA, 4]), NtStatus::SUCCESS);
    let (_, b, _) = r.query_key(o, kc::HANDLE_TAGS, 4);
    assert_eq!(b, [2, 0, 0, 0]);
    // The single values (KEY_WRITE_TIME_INFORMATION's LARGE_INTEGER, the
    // ULONG flags), each read from the start of the buffer and answered by
    // NtQueryKey: the time in KEY_BASIC_INFORMATION at 0, the user and
    // control flags in KEY_FLAGS_INFORMATION at 0 and 8.
    r.m.write(DATA, &0x01D9_0A0B_0C0D_0E0Fu64.to_le_bytes()).unwrap();
    assert_eq!(r.call(Sysno::NtSetInformationKey, &[o.0, 0, DATA, 8]), NtStatus::SUCCESS);
    let (_, b, _) = r.query_key(o, kc::BASIC, 16);
    assert_eq!(b[..8], [0x0F, 0x0E, 0x0D, 0x0C, 0x0B, 0x0A, 0xD9, 0x01]);
    r.m.write(DATA, &[0x05, 0x01, 0x00, 0x00]).unwrap();
    assert_eq!(r.call(Sysno::NtSetInformationKey, &[o.0, 1, DATA, 4]), NtStatus::SUCCESS);
    r.m.write(DATA, &[0x03, 0x00, 0x00, 0x00]).unwrap();
    assert_eq!(r.call(Sysno::NtSetInformationKey, &[o.0, 2, DATA, 4]), NtStatus::SUCCESS);
    let (_, b, _) = r.query_key(o, kc::FLAGS, 12);
    assert_eq!(b, [0x05, 0x01, 0, 0, 0, 0, 0, 0, 0x03, 0, 0, 0]);
    assert_eq!(r.call(Sysno::NtSetInformationKey, &[q.0, 1, DATA, 4]), NtStatus::ACCESS_DENIED);
}

#[test]
fn links_trust_and_the_32_bit_view() {
    let p = Prefix::new("links");
    let mut r = R::new(&p);
    // A seeded machine link (D304): CurrentControlSet.
    let (s, ccs) = r.open(Handle::NULL, r"\Registry\Machine\SYSTEM\CurrentControlSet", ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(ccs), r"\REGISTRY\MACHINE\SYSTEM\ControlSet001");
    let (s, l) = r.open(Handle::NULL, r"\Registry\Machine\SYSTEM\CurrentControlSet", ka::READ, ko::OPEN_LINK);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(l), r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet");
    // A user hive's link into the machine hive is refused (r3).
    let sid = r.b.registry.sid().unwrap();
    let (s, hkcu) = r.open(Handle::NULL, &format!(r"\Registry\User\{sid}\Software"), ka::ALL, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, link, _) = r.create(hkcu, "lnk", ka::ALL | ka::CREATE_LINK, ko::CREATE_LINK);
    assert_eq!(s, NtStatus::SUCCESS);
    let target: Vec<u8> = u(r"\Registry\Machine\SOFTWARE").iter().flat_map(|c| c.to_le_bytes()).collect();
    assert_eq!(r.set(link, "other", 1, &sz("x")), NtStatus::ACCESS_DENIED, "a link takes only its target");
    assert_eq!(r.set(link, "SymbolicLinkValue", 1, &sz("x")), NtStatus::ACCESS_DENIED, "as REG_LINK");
    assert_eq!(r.set(link, "SymbolicLinkValue", 6, &target), NtStatus::SUCCESS);
    assert_eq!(r.open(hkcu, "lnk", ka::READ, 0).0, NtStatus::ACCESS_DENIED);
    assert_eq!(r.open(hkcu, "lnk", ka::READ, ko::OPEN_LINK).0, NtStatus::SUCCESS);
    // The user's Classes link reaches the classes hive.
    let (s, cls) = r.open(hkcu, "Classes", ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(cls), format!(r"\REGISTRY\USER\{sid}_Classes"));
    // The 32-bit view (r3).
    let (s, k, _) = r.create(Handle::NULL, r"\Registry\Machine\SOFTWARE\Probe32", ka::ALL | ka::WOW64_32KEY, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(k), r"\REGISTRY\MACHINE\SOFTWARE\Wow6432Node\Probe32");
    let (s, sw) = r.open(Handle::NULL, r"\Registry\Machine\SOFTWARE", ka::READ | ka::WOW64_32KEY, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(sw), r"\REGISTRY\MACHINE\SOFTWARE\Wow6432Node");
    let (s, rel) = r.open(sw, "Probe32", ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS, "relative opens keep the view");
    assert_eq!(r.name_of(rel), r"\REGISTRY\MACHINE\SOFTWARE\Wow6432Node\Probe32");
    let (s, shared) = r.open(sw, "Classes", ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(shared), r"\REGISTRY\MACHINE\SOFTWARE\Classes", "shared");
    let (s, _, _) = r.create(Handle::NULL, r"\Registry\Machine\SOFTWARE\Classes\CLSID", ka::ALL, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, _, _) = r.create(Handle::NULL, r"\Registry\Machine\SOFTWARE\Classes\Wow6432Node\CLSID", ka::ALL, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, clsid) = r.open(Handle::NULL, r"\Registry\Machine\SOFTWARE\Classes\CLSID", ka::READ | ka::WOW64_32KEY, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(clsid), r"\REGISTRY\MACHINE\SOFTWARE\Classes\Wow6432Node\CLSID");
    // Through a root opened in the 32-bit view, as 32-bit code opens one
    // (D1128): KEY_WOW64_64KEY names the 64-bit view.
    let (s, _, _) = r.create(Handle::NULL, r"\Registry\Machine\SOFTWARE\Probe64", ka::ALL, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, hklm32) = r.open(Handle::NULL, r"\Registry\Machine", ka::READ | ka::WOW64_32KEY, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.open(hklm32, r"SOFTWARE\Probe64", ka::READ, 0).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let (s, k64) = r.open(hklm32, r"SOFTWARE\Probe64", ka::READ | ka::WOW64_64KEY, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(k64), r"\REGISTRY\MACHINE\SOFTWARE\Probe64");
    let (s, rel64) = r.open(k64, "", ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(rel64), r"\REGISTRY\MACHINE\SOFTWARE\Probe64", "a 64-bit open keeps no 32-bit view");
}

#[test]
fn notification_requests_complete_queue_and_clean_up() {
    let p = Prefix::new("notify");
    let mut r = R::new(&p);
    let m = machine(&mut r);
    let k = r.mk(m, r"SOFTWARE\watch");
    let sub = r.mk(k, "sub");
    let arm = |r: &mut R, h: Handle, filter: u32, tree: bool| {
        r.m.write(IOSB, &[0xCC; 16]).unwrap();
        r.call(Sysno::NtNotifyChangeKey, &[h.0, 0, 0, 0, IOSB, filter as u64, tree as u64, 0, 0, 1])
    };
    let iosb = |r: &R| (r.m.read_u32(IOSB).unwrap(), r.m.read_pod(information(IOSB)).unwrap());
    // Pending: STATUS_PENDING in the IOSB, information 0 (r3).
    assert_eq!(arm(&mut r, k, nf::LAST_SET, false), NtStatus::PENDING);
    assert_eq!(iosb(&r), (NtStatus::PENDING.0, 0));
    // A subkey's create does not complete LAST_SET (r4); a value does.
    r.mk(k, "newsub");
    assert_eq!(iosb(&r).0, NtStatus::PENDING.0);
    r.set(k, "x", 4, &[1, 0, 0, 0]);
    assert_eq!(iosb(&r), (NtStatus::NOTIFY_ENUM_DIR.0, 0), "completed before the setting call returned");
    // Queued: a change while none is armed completes the next request at
    // once, whatever its filter (r4).
    r.set(k, "y", 4, &[1, 0, 0, 0]);
    assert_eq!(arm(&mut r, k, nf::NAME, false), NtStatus::SUCCESS);
    assert_eq!(iosb(&r).0, NtStatus::NOTIFY_ENUM_DIR.0);
    // An identical re-set is no change (D305).
    assert_eq!(arm(&mut r, k, nf::LAST_SET, false), NtStatus::PENDING);
    r.set(k, "x", 4, &[1, 0, 0, 0]);
    assert_eq!(iosb(&r).0, NtStatus::PENDING.0);
    // A subtree watch sees a subkey's value.
    let (_, k2) = r.open(m, r"SOFTWARE\watch", ka::NOTIFY, 0);
    let iosb2 = IOSB + 0x40;
    assert_eq!(
        r.call(Sysno::NtNotifyChangeKey, &[k2.0, 0, 0, 0, iosb2, nf::LAST_SET as u64, 1, 0, 0, 1]),
        NtStatus::PENDING
    );
    r.set(sub, "deep", 4, &[1, 0, 0, 0]);
    assert_eq!(r.m.read_u32(iosb2).unwrap(), NtStatus::NOTIFY_ENUM_DIR.0);
    // The close of the handle with a request armed: STATUS_NOTIFY_CLEANUP.
    assert_eq!(r.close(k), NtStatus::SUCCESS);
    assert_eq!(iosb(&r).0, NtStatus::NOTIFY_CLEANUP.0);
    // Argument errors.
    assert_eq!(arm(&mut r, k2, 0x100, false), NtStatus::INVALID_PARAMETER);
    assert_eq!(arm(&mut r, k2, nf::THREAD_AGNOSTIC | nf::NAME, false), NtStatus::INVALID_PARAMETER);
    assert_eq!(
        r.call(Sysno::NtNotifyChangeKey, &[k2.0, 0, 0, 0, 0, nf::NAME as u64, 0, 0, 0, 1]),
        NtStatus::ACCESS_VIOLATION
    );
    let (_, q) = r.open(m, r"SOFTWARE\watch", ka::QUERY_VALUE, 0);
    assert_eq!(arm(&mut r, q, nf::NAME, false), NtStatus::ACCESS_DENIED);
    // NtNotifyChangeMultipleKeys: the subordinate must be in another hive (r4).
    r.oa(Handle::NULL, r"\Registry\Machine\SOFTWARE\watch\sub");
    assert_eq!(
        r.call(Sysno::NtNotifyChangeMultipleKeys, &[k2.0, 1, OA, 0, 0, 0, IOSB, 4, 0, 0, 0, 1]),
        NtStatus::INVALID_PARAMETER
    );
    assert_eq!(
        r.call(Sysno::NtNotifyChangeMultipleKeys, &[k2.0, 2, OA, 0, 0, 0, IOSB, 4, 0, 0, 0, 1]),
        NtStatus::INVALID_PARAMETER
    );
}

#[test]
fn another_process_s_commits_are_seen_and_complete_requests() {
    let p = Prefix::new("two");
    let mut a = R::new(&p);
    let mut b = R::new(&p);
    let ma = machine(&mut a);
    let ka_ = a.mk(ma, r"SOFTWARE\shared");
    let mb = machine(&mut b);
    let (s, kb) = b.open(mb, r"SOFTWARE\shared", ka::ALL, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    b.m.write(IOSB, &[0xCC; 16]).unwrap();
    assert_eq!(
        b.call(Sysno::NtNotifyChangeKey, &[kb.0, 0, 0, 0, IOSB, nf::LAST_SET as u64, 0, 0, 0, 1]),
        NtStatus::PENDING
    );
    assert_eq!(a.set(ka_, "v", 1, &sz("from a")), NtStatus::SUCCESS);
    // The watcher thread's step (D306).
    b.b.poll_registry();
    b.b.publish_registry(&mut Mem(&b.m));
    assert_eq!(b.m.read_u32(IOSB).unwrap(), NtStatus::NOTIFY_ENUM_DIR.0);
    let (s, data, _) = b.query_value(kb, "v", vc::PARTIAL, 64);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(&data[12..12 + 14], &sz("from a")[..]);
}

#[test]
fn security_descriptors() {
    let p = Prefix::new("security");
    let mut r = R::new(&p);
    let sid = r.b.registry.sid().unwrap();
    let (s, k) = r.open(Handle::NULL, &format!(r"\Registry\User\{sid}\Software"), ka::ALL, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let k = r.mk(k, "sec");
    let q = |r: &mut R, h: Handle, info: u32, len: u32| {
        let s = r.call(Sysno::MinwineQueryKeySecurity, &[h.0, info as u64, BUF, len as u64, RLEN]);
        (s, r.m.read_u32(RLEN).unwrap())
    };
    // r3: owner 36, group 48, DACL 128, all three 172.
    assert_eq!(q(&mut r, k, 1, 4096), (NtStatus::SUCCESS, 36));
    assert_eq!(q(&mut r, k, 2, 4096), (NtStatus::SUCCESS, 48));
    assert_eq!(q(&mut r, k, 4, 4096), (NtStatus::SUCCESS, 128));
    assert_eq!(q(&mut r, k, 7, 4096), (NtStatus::SUCCESS, 172));
    assert_eq!(q(&mut r, k, 7, 4), (NtStatus::BUFFER_TOO_SMALL, 172));
    assert_eq!(q(&mut r, k, 8, 4096).0, NtStatus::ACCESS_DENIED, "a SACL needs a privilege not held");
    let (_, ro) = r.open(k, "", ka::QUERY_VALUE, 0);
    assert_eq!(q(&mut r, ro, 4, 4096).0, NtStatus::ACCESS_DENIED, "READ_CONTROL");
    // Set a DACL: Everyone OICI all, BA read; a child inherits the CI entry.
    use crate::registry::security::{acl, build, sid as bsid};
    let d = acl(&[(0x3, 0xF003F, bsid("S-1-1-0").unwrap()), (0, 0x20019, bsid("S-1-5-32-544").unwrap())]);
    let sd = build(0, None, None, None, Some(&d));
    r.m.write(DATA, &sd).unwrap();
    assert_eq!(r.call(Sysno::MinwineSetKeySecurity, &[k.0, 4, DATA]), NtStatus::SUCCESS);
    assert_eq!(q(&mut r, k, 4, 4096), (NtStatus::SUCCESS, 20 + 8 + 20 + 24));
    let c = r.mk(k, "child");
    assert_eq!(q(&mut r, c, 4, 4096), (NtStatus::SUCCESS, 20 + 8 + 20));
    assert_eq!(r.call(Sysno::MinwineSetKeySecurity, &[k.0, 1, DATA]), NtStatus::INVALID_PARAMETER, "no owner in it");
    assert_eq!(r.call(Sysno::MinwineSetKeySecurity, &[k.0, 0, DATA]), NtStatus::SUCCESS);
}

impl R {
    /// An `OBJECT_ATTRIBUTES` at `at`, its name at `name_at`.
    fn oa_at(&self, at: u64, name_at: u64, root: Handle, name: &str) {
        let oa = ObjectAttributes { root_directory: root.0, ..ObjectAttributes::new(name_at, 0x40) };
        self.m.write_pod(GuestPtr::new(at), &oa).unwrap();
        self.ustr(name_at, &u(name));
    }

    /// A file of the prefix's C: drive, opened for reading and writing.
    fn file(&mut self, name: &str, disposition: u32) -> (NtStatus, Handle) {
        self.oa(Handle::NULL, &format!(r"\??\C:\{name}"));
        self.m.write_u64(OUT, 0).unwrap();
        let s =
            self.call(Sysno::NtCreateFile, &[OUT, 0xC010_0000, OA, IOSB, 0, 0x80, 0, disposition as u64, 0x60, 0, 0]);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    /// `NtLoadKeyEx(target, file, flags, ..., access, root)`.
    fn load(&mut self, target: &str, file: &str, flags: u32, root_out: bool) -> (NtStatus, Handle) {
        self.oa_at(OA, NAME, Handle::NULL, target);
        self.oa_at(OA + 0x80, NAME + 0x1000, Handle::NULL, &format!(r"\??\C:\{file}"));
        self.m.write_u64(OUT, 0).unwrap();
        let out = if root_out { OUT } else { 0 };
        let s = self.call(Sysno::NtLoadKeyEx, &[OA, OA + 0x80, flags as u64, 0, 0, ka::ALL as u64, out, 0]);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn unload(&mut self, target: &str) -> NtStatus {
        self.oa(Handle::NULL, target);
        self.call(Sysno::NtUnloadKey, &[OA])
    }
}

#[test]
fn hive_files_save_load_unload_and_restore() {
    let p = Prefix::new("hivefile");
    let mut r = R::new(&p);
    let m = machine(&mut r);
    let k = r.mk(m, r"SOFTWARE\tosave");
    r.set(k, "s", 1, &sz("saved"));
    r.set(k, "big", 3, &vec![7u8; 20_000]);
    let sub = r.mk(k, "sub");
    r.set(sub, "n", 4, &5u32.to_le_bytes());
    // Save (r4): a format other than 1 or 2 is refused.
    let (s, f) = r.file("h.dat", 5);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.call(Sysno::NtSaveKeyEx, &[k.0, f.0, 3]), NtStatus::INVALID_PARAMETER);
    assert_eq!(r.call(Sysno::NtSaveKeyEx, &[k.0, f.0, 2]), NtStatus::SUCCESS);
    assert_eq!(r.call(Sysno::NtSaveKeyEx, &[k.0, k.0, 2]), NtStatus::OBJECT_TYPE_MISMATCH);
    r.close(f);
    let bytes = std::fs::read(p.0.join("drive_c/h.dat")).unwrap();
    assert_eq!(&bytes[..4], b"regf");
    assert_eq!(u32::from_le_bytes(bytes[0x18..0x1C].try_into().unwrap()), 5, "the latest format");
    // Load: only directly below MACHINE or USER (r6).
    assert_eq!(r.load(r"\Registry\Machine\SOFTWARE\x", "h.dat", 0, false).0, NtStatus::ACCESS_DENIED);
    assert_eq!(r.load(r"\Registry\Machine\SOFTWARE", "h.dat", 0, false).0, NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(r.load(r"\Registry\Machine\Loaded", "h.dat", 0, false).0, NtStatus::SUCCESS);
    let (s, l) = r.open(Handle::NULL, r"\Registry\Machine\Loaded\sub", ka::ALL, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(l), r"\REGISTRY\MACHINE\Loaded\sub");
    let (s, d, _) = r.query_value(l, "n", vc::PARTIAL, 64);
    assert_eq!((s, &d[12..16]), (NtStatus::SUCCESS, &5u32.to_le_bytes()[..]));
    let (_, root) = r.open(Handle::NULL, r"\Registry\Machine\Loaded", ka::ALL, 0);
    let (s, d, _) = r.query_value(root, "big", vc::PARTIAL, 64);
    assert_eq!((s, d[12]), (NtStatus::BUFFER_OVERFLOW, 7), "big data, partly copied");
    assert_eq!(r.enum_names(m).iter().filter(|n| *n == "Loaded").count(), 1, "a mount enumerates (HKLM\\BCD00000000)");
    // Open subkeys: the handles in the hive, plus one (r6).
    r.oa(Handle::NULL, r"\Registry\Machine\Loaded");
    assert_eq!(r.call(Sysno::NtQueryOpenSubKeys, &[OA, DISP]), NtStatus::SUCCESS);
    assert_eq!(r.m.read_u32(DISP).unwrap(), 3);
    // NtQueryOpenSubKeysEx: KEY_OPEN_SUBKEYS_INFORMATION, `Count` at 0 (the
    // handles, without the root's own reference), then a KEY_PID_ARRAY of
    // 24 bytes per key from 8 (`ProcessId` at 0, `KeyName` at 8: lengths at
    // 8 and 10, `Buffer` at 16) and the names after the array. The holes at
    // 4 and at 12 in each entry are written as zero.
    let ex = |r: &mut R, len: u64| {
        r.m.write(BUF, &[0xCC; 256]).unwrap();
        r.m.write_u32(RLEN, 0xDEAD).unwrap();
        r.call(Sysno::NtQueryOpenSubKeysEx, &[OA, len, BUF, RLEN])
    };
    let names = [r"\REGISTRY\MACHINE\Loaded", r"\REGISTRY\MACHINE\Loaded\sub"];
    let total = 8 + 2 * 24 + 2 * (names[0].len() + names[1].len()) as u32;
    assert_eq!(ex(&mut r, 8), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(r.m.read_u32(RLEN).unwrap(), total);
    assert_eq!(ex(&mut r, 256), NtStatus::SUCCESS);
    assert_eq!(r.m.read_u32(RLEN).unwrap(), total);
    let d = r.m.read_vec(BUF, total as usize).unwrap();
    assert_eq!(d[..8], [2, 0, 0, 0, 0, 0, 0, 0]);
    let mut seen = Vec::new();
    for e in [8, 32] {
        assert_eq!(d[e..e + 8], u64::from(CTX.pid).to_le_bytes());
        let n = u16::from_le_bytes([d[e + 8], d[e + 9]]);
        assert_eq!(u16::from_le_bytes([d[e + 10], d[e + 11]]), n, "MaximumLength is Length");
        assert_eq!(d[e + 12..e + 16], [0, 0, 0, 0]);
        let at = u64::from_le_bytes(d[e + 16..e + 24].try_into().unwrap()) - BUF;
        let text = &d[at as usize..at as usize + n as usize];
        seen.push(String::from_utf16_lossy(
            &text.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>(),
        ));
    }
    seen.sort();
    assert_eq!(seen, names);
    assert_eq!(r.m.read_vec(BUF + u64::from(total), 2).unwrap(), [0xCC, 0xCC], "nothing past the names");
    // Unload: refused while a handle is open (r6), then written back.
    r.set(l, "after", 1, &sz("load"));
    assert_eq!(r.unload(r"\Registry\Machine\Loaded"), NtStatus::CANNOT_DELETE, "r7");
    assert_eq!(r.unload(r"\Registry\Machine\SOFTWARE"), NtStatus::ACCESS_DENIED);
    assert_eq!(r.unload(r"\Registry\Machine\Nothing"), NtStatus::INVALID_PARAMETER);
    r.close(l);
    r.close(root);
    assert_eq!(r.unload(r"\Registry\Machine\Loaded"), NtStatus::SUCCESS);
    assert_eq!(r.open(Handle::NULL, r"\Registry\Machine\Loaded", ka::READ, 0).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let back = registry::regf::read(&std::fs::read(p.0.join("drive_c/h.dat")).unwrap()).unwrap();
    let t = &back.tree;
    let s_id = t.lookup(registry::ROOT, &[&u("sub")]).unwrap();
    assert!(t.key(s_id).unwrap().value(&u("after")).is_some(), "the change was written back");
    // Restore into another key: its contents replaced.
    let dst = r.mk(m, r"SOFTWARE\restored");
    r.set(dst, "old", 4, &[0; 4]);
    r.mk(dst, "gone");
    let (_, f) = r.file("h.dat", 1);
    let (_, ro) = r.open(dst, "", ka::READ, 0);
    assert_eq!(r.call(Sysno::NtRestoreKey, &[ro.0, f.0, 0]), NtStatus::ACCESS_DENIED);
    assert_eq!(r.call(Sysno::NtRestoreKey, &[dst.0, f.0, 1]), NtStatus::INVALID_PARAMETER, "volatile, not a root");
    assert_eq!(r.call(Sysno::NtRestoreKey, &[dst.0, f.0, 0]), NtStatus::SUCCESS);
    assert_eq!(r.enum_names(dst), ["sub"]);
    assert_eq!(r.query_value(dst, "old", vc::BASIC, 64).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(r.query_value(dst, "s", vc::BASIC, 64).0, NtStatus::SUCCESS);
    // Compress: a hive's root only (r6).
    assert_eq!(r.call(Sysno::NtCompressKey, &[m.0]), NtStatus::SUCCESS);
    assert_eq!(r.call(Sysno::NtCompressKey, &[dst.0]), NtStatus::INVALID_PARAMETER);
    r.m.write_u64(DATA, dst.0).unwrap();
    assert_eq!(r.call(Sysno::NtCompactKeys, &[1, DATA]), NtStatus::SUCCESS);
}

#[test]
fn application_hives() {
    let p = Prefix::new("apphive");
    let mut r = R::new(&p);
    let app = r"\Registry\A\{5D0A6C2B-1F0E-4C3A-9B7E-0123456789AB}";
    // A missing file is created as an empty hive (r4).
    assert_eq!(r.load(app, "app.dat", 0x10, true).0, NtStatus::SUCCESS);
    let (_, h) = r.load(app, "app.dat", 0x10, true);
    assert_ne!(h, Handle::NULL, "a second load shares the hive");
    let (s, root) = r.load(app, "app.dat", 0x10, true);
    assert_eq!(s, NtStatus::SUCCESS);
    let k = r.mk(root, "made");
    r.set(k, "v", 4, &9u32.to_le_bytes());
    assert_eq!(r.load(app, "app.dat", 0x30, true).0, NtStatus::SHARING_VIOLATION, "process-private");
    // Not a hive file: STATUS_REGISTRY_IO_FAILED (r4).
    std::fs::write(p.0.join("drive_c/win.ini"), b"[fonts]\r\n").unwrap();
    assert_eq!(r.load(r"\Registry\A\x", "win.ini", 0x10, true).0, NtStatus::REGISTRY_IO_FAILED);
    // The hive goes when its last handle closes, written back.
    let open: Vec<Handle> =
        r.b.handles
            .values()
            .into_iter()
            .filter(|h| matches!(r.b.handles.get(*h).map(|e| &e.object), Ok(crate::handles::Object::Key(_))))
            .collect();
    for h in open {
        r.close(h);
    }
    assert!(r.b.registry.mounts.iter().all(Option::is_none), "unloaded");
    let back = registry::regf::read(&std::fs::read(p.0.join("drive_c/app.dat")).unwrap()).unwrap();
    let id = back.tree.lookup(registry::ROOT, &[&u("made")]).unwrap();
    assert!(back.tree.key(id).unwrap().value(&u("v")).is_some());
}

/// D825: a device's `Device Parameters` key lives in memory: opened by its
/// full name or below the machine key, through `CurrentControlSet` or a
/// `ControlSetNNN`, in any case; its `EDID` reads back; it cannot be
/// changed; nothing of it reaches the prefix's store.
#[test]
fn device_parameters_keys_are_in_memory_and_read_only() {
    let p = Prefix::new("devices");
    let mut r = R::new(&p);
    let edid: Vec<u8> = (0u8..128).collect();
    let key = crate::registry::DeviceKey {
        path: r"Enum\DISPLAY\MWX1234\4&10027a11&0&UID4352\Device Parameters".into(),
        values: vec![("EDID".into(), 3, edid.clone())],
    };
    r.b.set_device_keys(move |_| vec![key]);
    let name =
        r"\Registry\Machine\SYSTEM\CurrentControlSet\Enum\DISPLAY\MWX1234\4&10027a11&0&UID4352\Device Parameters";
    let (s, k) = r.open(Handle::NULL, name, ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(
        r.name_of(k),
        r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet\Enum\DISPLAY\MWX1234\4&10027a11&0&UID4352\Device Parameters"
    );
    let (s, b, rl) = r.query_value(k, "edid", vc::PARTIAL, 256);
    assert_eq!((s, rl), (NtStatus::SUCCESS, 12 + 128));
    assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 3, "REG_BINARY");
    assert_eq!(&b[12..140], &edid[..]);
    let (s, _, _) = r.query_value(k, "Other", vc::PARTIAL, 256);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(r.set(k, "EDID", 3, &[1, 2]), NtStatus::ACCESS_DENIED, "read-only");
    let m = machine(&mut r);
    let (s, k2) =
        r.open(m, r"system\ControlSet001\enum\display\mwx1234\4&10027a11&0&UID4352\device parameters", ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS, "relative, another control set and case");
    assert_eq!(r.query_value(k2, "EDID", vc::PARTIAL, 256).0, NtStatus::SUCCESS);
    let (s, _) =
        r.open(m, r"SYSTEM\CurrentControlSet\Enum\DISPLAY\MWX1234\4&10027a11&0&UID4353\Device Parameters", ka::READ, 0);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND, "another instance");
    // The store has no such key.
    let (s, _) = r.open(m, r"SYSTEM\CurrentControlSet\Enum\DISPLAY", ka::READ, 0);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND);
}

/// `Registry::machine_values` (D846's prefix override): a prefix key's
/// values in creation order, none for an absent key.
#[test]
fn machine_values_read_a_prefix_key() {
    let p = Prefix::new("machine-values");
    let mut r = R::new(&p);
    let m = machine(&mut r);
    let mut path = String::from("SOFTWARE");
    let mut k = Handle::NULL;
    for c in ["minwine", "DisplayDriver", "VEN_1002"] {
        path = format!(r"{path}\{c}");
        let (s, h, _) = r.create(m, &path, ka::ALL, 0);
        assert_eq!(s, NtStatus::SUCCESS, "{path}");
        k = h;
    }
    assert_eq!(r.set(k, "RadeonSoftwareVersion", 1, &sz("26.12.1")), NtStatus::SUCCESS);
    assert_eq!(r.set(k, "DriverVersion", 1, &sz("32.0.1")), NtStatus::SUCCESS);
    let v = r.b.registry.machine_values(&["SOFTWARE", "minwine", "DisplayDriver", "ven_1002"]);
    assert_eq!(
        v,
        [("RadeonSoftwareVersion".to_string(), 1, sz("26.12.1")), ("DriverVersion".to_string(), 1, sz("32.0.1"))]
    );
    assert!(r.b.registry.machine_values(&["SOFTWARE", "minwine", "DisplayDriver", "VEN_10DE"]).is_empty());
    assert!(r.b.registry.machine_values(&["SOFTWARE", "minwine", "DisplayDriver", "VEN_1002", "Absent"]).is_empty());
}

/// A display adapter's class key (D845) is a device key too: served from
/// memory under `Control\Class`, read-only, in any control set and case.
#[test]
fn display_class_keys_are_in_memory_and_read_only() {
    let p = Prefix::new("class-keys");
    let mut r = R::new(&p);
    let class = r"Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let keys = vec![
        crate::registry::DeviceKey {
            path: format!(r"{class}\0000"),
            values: vec![
                ("DriverVersion".into(), 1, sz("32.0.32029.2010")),
                ("HardwareInformation.qwMemorySize".into(), 11, 16u64.to_le_bytes().to_vec()),
            ],
        },
        crate::registry::DeviceKey { path: format!(r"{class}\0001"), values: vec![("DriverDesc".into(), 1, sz("B"))] },
    ];
    r.b.set_device_keys(move |_| keys);
    let name = format!(r"\Registry\Machine\SYSTEM\CurrentControlSet\{class}\0000");
    let (s, k) = r.open(Handle::NULL, &name, ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.name_of(k), format!(r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet\{class}\0000"));
    let (s, b, rl) = r.query_value(k, "driverversion", vc::PARTIAL, 256);
    assert_eq!((s, rl), (NtStatus::SUCCESS, 12 + 32));
    assert_eq!(&b[12..12 + 32], &sz("32.0.32029.2010")[..]);
    let (s, b, _) = r.query_value(k, "HardwareInformation.qwMemorySize", vc::PARTIAL, 256);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 11, "REG_QWORD");
    // A buffer too small for the data: the fixed part and the length.
    let (s, _, rl) = r.query_value(k, "DriverVersion", vc::PARTIAL, 12);
    assert_eq!((s, rl), (NtStatus::BUFFER_OVERFLOW, 12 + 32));
    assert_eq!(r.query_value(k, "DriverDesc", vc::PARTIAL, 256).0, NtStatus::OBJECT_NAME_NOT_FOUND, "the other key's");
    assert_eq!(r.set(k, "DriverVersion", 1, &sz("1")), NtStatus::ACCESS_DENIED, "read-only");
    let m = machine(&mut r);
    let (s, k1) = r.open(m, &format!(r"system\controlset001\{}\0001", class.to_lowercase()), ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS, "relative, another control set and case");
    assert_eq!(r.query_value(k1, "DriverDesc", vc::PARTIAL, 256).0, NtStatus::SUCCESS);
    for bad in [
        format!(r"SYSTEM\CurrentControlSet\{class}\0002"),
        format!(r"SYSTEM\ControlSet1\{class}\0000"),
        format!(r"SOFTWARE\{class}\0000"),
    ] {
        assert_eq!(r.open(m, &bad, ka::READ, 0).0, NtStatus::OBJECT_NAME_NOT_FOUND, "{bad}");
    }
    // A create of an existing in-memory key opens it; it cannot be
    // written.
    let (s, k2, disposition) = r.create(m, &format!(r"SYSTEM\CurrentControlSet\{class}\0001"), ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(disposition, 2, "REG_OPENED_EXISTING_KEY");
    assert_eq!(r.set(k2, "DriverDesc", 1, &sz("C")), NtStatus::ACCESS_DENIED);
    assert_eq!(r.close(k), NtStatus::SUCCESS);
    assert_eq!(r.query_value(k, "DriverVersion", vc::PARTIAL, 256).0, NtStatus::INVALID_HANDLE, "a stale handle");
}

#[test]
fn ngx_core_service_key_is_in_memory_and_read_only() {
    let p = Prefix::new("ngx-core-key");
    let mut r = R::new(&p);
    let key = crate::registry::DeviceKey {
        path: r"Services\nvlddmkm\NGXCore".into(),
        values: vec![
            ("FullPath".into(), 1, sz(r"C:\Windows\System32")),
            ("NGXPath".into(), 1, sz(r"C:\Windows\System32")),
        ],
    };
    r.b.set_device_keys(move |_| vec![key]);
    let name = r"\Registry\Machine\SYSTEM\CurrentControlSet\Services\nvlddmkm\NGXCore";
    let (s, k) = r.open(Handle::NULL, name, ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, b, rl) = r.query_value(k, "fullpath", vc::PARTIAL, 256);
    assert_eq!(s, NtStatus::SUCCESS);
    let want = sz(r"C:\Windows\System32");
    assert_eq!((rl as usize, &b[12..12 + want.len()]), (12 + want.len(), &want[..]));
    let (s, b, _) = r.query_value(k, "NGXPath", vc::PARTIAL, 256);
    assert_eq!((s, &b[12..12 + want.len()]), (NtStatus::SUCCESS, &want[..]));
    assert_eq!(r.set(k, "FullPath", 1, &sz(r"C:\Temp")), NtStatus::ACCESS_DENIED, "read-only");
    let other = r"\Registry\Machine\SYSTEM\CurrentControlSet\Services\other\NGXCore";
    assert_eq!(r.open(Handle::NULL, other, ka::READ, 0).0, NtStatus::OBJECT_NAME_NOT_FOUND);
}

/// The device keys are computed at the first open of a name that can be one
/// (D1062): opens of other keys, and of the same names elsewhere, compute
/// nothing and do not open the prefix's store for it; the computation may
/// read the prefix; it runs once.
#[test]
fn device_keys_are_computed_at_the_first_open_that_can_name_one() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    let p = Prefix::new("device-keys-lazy");
    let mut r = R::new(&p);
    let class = r"Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let runs = Arc::new(AtomicU32::new(0));
    let (count, path) = (runs.clone(), format!(r"{class}\0000"));
    r.b.set_device_keys(move |registry| {
        count.fetch_add(1, Ordering::Relaxed);
        let mut values = vec![("DriverDesc".to_string(), 1, sz("A"))];
        values.extend(registry.machine_values(&["SOFTWARE", "minwine", "DisplayDriver", "VEN_1002"]));
        vec![crate::registry::DeviceKey { path, values }]
    });
    assert!(r.b.registry.opened_store().is_none(), "installing the keys reads nothing");
    let m = machine(&mut r);
    let mut path = String::from("SOFTWARE");
    let mut k = Handle::NULL;
    for c in ["minwine", "DisplayDriver", "VEN_1002"] {
        path = format!(r"{path}\{c}");
        k = r.create(m, &path, ka::ALL, 0).1;
    }
    assert_eq!(r.set(k, "Extra", 4, &7u32.to_le_bytes()), NtStatus::SUCCESS);
    for other in [
        r"SYSTEM\CurrentControlSet".to_string(),
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}\0000".into(),
        format!(r"SYSTEM\CurrentControlSet\{class}"),
        format!(r"SYSTEM\CurrentControlSet\{class}\Properties"),
        format!(r"SOFTWARE\{class}\0000"),
        r"SYSTEM\CurrentControlSet\Enum\USB\A\B\Device Parameters".into(),
        r"SYSTEM\CurrentControlSet\Enum\DISPLAY\Device Parameters".into(),
        r"SOFTWARE\0000".into(),
    ] {
        r.open(m, &other, ka::READ, 0);
        assert_eq!(runs.load(Ordering::Relaxed), 0, "{other}");
    }
    // A device name computes them, found or not.
    let (s, _) = r.open(m, &format!(r"SYSTEM\CurrentControlSet\{class}\0001"), ka::READ, 0);
    assert_eq!((s, runs.load(Ordering::Relaxed)), (NtStatus::OBJECT_NAME_NOT_FOUND, 1));
    let (s, k) = r.open(m, &format!(r"system\ControlSet001\{}\0000", class.to_uppercase()), ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(r.query_value(k, "DriverDesc", vc::PARTIAL, 256).0, NtStatus::SUCCESS);
    assert_eq!(r.query_value(k, "extra", vc::PARTIAL, 256).0, NtStatus::SUCCESS, "the prefix's value");
    assert_eq!(runs.load(Ordering::Relaxed), 1);
}

/// A device name as the first registry call of a process: the computation
/// opens the prefix's store itself.
#[test]
fn a_device_key_can_be_the_first_registry_use() {
    let p = Prefix::new("device-keys-first");
    let mut r = R::new(&p);
    r.b.set_device_keys(|registry| {
        let system = registry.machine_values(&["SYSTEM"]);
        let path = r"Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000".to_string();
        vec![crate::registry::DeviceKey { path, values: system }]
    });
    let name = r"\Registry\Machine\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000";
    assert_eq!(r.open(Handle::NULL, name, ka::READ, 0).0, NtStatus::SUCCESS);
    assert!(r.b.registry.opened_store().is_some());
}

/// `NtQuerySecurityObject` and `NtSetSecurityObject` on files and
/// directories (D844): the inherited default, a set DACL stored with the
/// file and passed down to new children (generic rights mapped, split for
/// a directory), the owner rule, the access each part needs, and the
/// argument errors.
#[test]
fn file_security_descriptors() {
    use crate::registry::security::{acl, build, parts, sid as bsid};
    use nt_types::file::{access as fa, disposition as fd, options as fo};
    let p = Prefix::new("filesec");
    let mut r = R::new(&p);
    let user = bsid(&r.b.registry.sid().unwrap()).unwrap();
    const RC: u32 = 0x2_0000;
    const WD: u32 = 0x4_0000;
    const WO: u32 = 0x8_0000;
    let create = |r: &mut R, name: &str, access: u32, dir: bool| -> Handle {
        r.oa(Handle::NULL, name);
        r.m.write_u64(OUT, 0).unwrap();
        let kind = if dir { fo::FILE_DIRECTORY_FILE } else { fo::FILE_NON_DIRECTORY_FILE };
        let options = (kind | fo::FILE_SYNCHRONOUS_IO_NONALERT) as u64;
        let a = (access | fa::SYNCHRONIZE) as u64;
        let s = r.call(Sysno::NtCreateFile, &[OUT, a, OA, IOSB, 0, 0x80, 7, fd::FILE_OPEN_IF as u64, options, 0, 0]);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        Handle(r.m.read_u64(OUT).unwrap())
    };
    let q = |r: &mut R, h: Handle, info: u32, len: u32| -> (NtStatus, u32, Vec<u8>) {
        r.m.write_u32(RLEN, 0).unwrap();
        let s = r.call(Sysno::NtQuerySecurityObject, &[h.0, info as u64, BUF, len as u64, RLEN]);
        let n = r.m.read_u32(RLEN).unwrap();
        let sd = if s == NtStatus::SUCCESS { r.m.read_vec(BUF, n as usize).unwrap() } else { Vec::new() };
        (s, n, sd)
    };
    // (type, flags, mask, sid) of a descriptor's DACL.
    let aces = |sd: &[u8]| -> Vec<(u8, u8, u32, Vec<u8>)> {
        let d = parts(sd).unwrap().4.unwrap();
        let mut at = 8;
        (0..u16::from_le_bytes([d[4], d[5]]))
            .map(|_| {
                let size = u16::from_le_bytes([d[at + 2], d[at + 3]]) as usize;
                let e = (
                    d[at],
                    d[at + 1],
                    u32::from_le_bytes(d[at + 4..at + 8].try_into().unwrap()),
                    d[at + 8..at + size].to_vec(),
                );
                at += size;
                e
            })
            .collect()
    };
    let dir = create(&mut r, r"\??\C:\sec", RC | WD | WO, true);
    // The default: the user's, with the profile's three entries inherited.
    let (s, n, sd) = q(&mut r, dir, 7, 4096);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(n as usize, sd.len());
    let (control, owner, group, sacl, _) = parts(&sd).unwrap();
    assert_eq!((control, owner.as_deref(), sacl), (0x8404, Some(&user[..]), None));
    assert!(group.is_some());
    let a = aces(&sd);
    assert_eq!(a.iter().map(|e| (e.0, e.1, e.2)).collect::<Vec<_>>(), [(0, 0x13, 0x1F_01FF); 3]);
    assert_eq!(a[2].3, user);
    assert_eq!(q(&mut r, dir, 4, 8).0, NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(q(&mut r, dir, 4, 8).1, 20 + 8 + 20 + 24 + 36, "the size needed: SYSTEM 20, BA 24, user 36");
    assert_eq!(q(&mut r, dir, 8, 4096).0, NtStatus::ACCESS_DENIED, "a SACL needs ACCESS_SYSTEM_SECURITY");
    let ro = create(&mut r, r"\??\C:\sec", fa::FILE_READ_ATTRIBUTES, true);
    assert_eq!(q(&mut r, ro, 4, 4096).0, NtStatus::ACCESS_DENIED, "READ_CONTROL");
    let f = create(&mut r, r"\??\C:\sec\plain.txt", RC, false);
    assert_eq!(aces(&q(&mut r, f, 4, 4096).2).iter().map(|e| e.1).collect::<Vec<_>>(), [0x10; 3], "a file's");
    // Set a protected DACL: Everyone, GENERIC_ALL, OICI.
    let everyone = bsid("S-1-1-0").unwrap();
    let d = acl(&[(3, 0x1000_0000, everyone.clone())]);
    r.m.write(DATA, &build(0, None, None, None, Some(&d))).unwrap();
    let set = |r: &mut R, h: Handle, info: u32| r.call(Sysno::NtSetSecurityObject, &[h.0, info as u64, DATA]);
    assert_eq!(set(&mut r, ro, 4), NtStatus::ACCESS_DENIED, "WRITE_DAC");
    match set(&mut r, dir, 0x8000_0004) {
        NtStatus::SUCCESS => {}
        NtStatus::NOT_SUPPORTED => return, // no user xattrs on this host filesystem
        s => panic!("set: {s:?}"),
    }
    let (_, _, sd) = q(&mut r, dir, 5, 4096);
    assert_eq!(u16::from_le_bytes([sd[2], sd[3]]) & 0x1400, 0x1000, "protected, not auto-inherited");
    assert_eq!(aces(&sd), [(0, 3, 0x1000_0000, everyone.clone())]);
    assert_eq!(parts(&sd).unwrap().1.as_deref(), Some(&user[..]), "the owner kept");
    // Another handle, and new children, see it.
    let again = create(&mut r, r"\??\C:\sec", RC, true);
    assert_eq!(aces(&q(&mut r, again, 4, 4096).2).len(), 1);
    let child = create(&mut r, r"\??\C:\sec\new.txt", RC, false);
    assert_eq!(aces(&q(&mut r, child, 4, 4096).2), [(0, 0x10, 0x1F_01FF, everyone.clone())]);
    let sub = create(&mut r, r"\??\C:\sec\sub", RC, true);
    let a = aces(&q(&mut r, sub, 4, 4096).2);
    assert_eq!(a.iter().map(|e| (e.1, e.2)).collect::<Vec<_>>(), [(0x10, 0x1F_01FF), (0x1B, 0x1000_0000)]);
    // A DACL past the room a filesystem gives xattrs (ext4's 4 KiB, btrfs's
    // 16 KiB): kept in the prefix by its hash, read back whole (D937).
    let big = acl(&(0..2000u32).map(|i| (3, i + 1, everyone.clone())).collect::<Vec<_>>());
    r.m.write(DATA, &build(0, None, None, None, Some(&big))).unwrap();
    assert_eq!(set(&mut r, dir, 0x8000_0004), NtStatus::SUCCESS, "a 40 KiB DACL");
    let (s, n, sd) = q(&mut r, dir, 4, 0x1_0000);
    assert_eq!((s, n as usize), (NtStatus::SUCCESS, 20 + big.len()));
    let a = aces(&sd);
    assert_eq!((a.len(), a[1999].2), (2000, 2000));
    let again = create(&mut r, r"\??\C:\sec", RC, true);
    assert_eq!(q(&mut r, again, 4, 0x1_0000).2, sd, "another handle reads it too");
    let child = create(&mut r, r"\??\C:\sec\big.txt", RC, false);
    assert_eq!(aces(&q(&mut r, child, 4, 0x1_0000).2).len(), 2000, "and a new child inherits it");
    // The owner: the user, not Administrators.
    r.m.write(DATA, &build(0, Some(&bsid("S-1-5-32-544").unwrap()), None, None, None)).unwrap();
    assert_eq!(set(&mut r, dir, 1), NtStatus::INVALID_OWNER);
    r.m.write(DATA, &build(0, Some(&user), None, None, None)).unwrap();
    assert_eq!(set(&mut r, dir, 1), NtStatus::SUCCESS);
    assert_eq!(set(&mut r, dir, 2), NtStatus::INVALID_PARAMETER, "no group in it");
    assert_eq!(set(&mut r, dir, 0), NtStatus::SUCCESS, "nothing to set");
    assert_eq!(set(&mut r, dir, 8), NtStatus::ACCESS_DENIED, "a SACL");
    // Bad arguments.
    assert_eq!(r.call(Sysno::NtSetSecurityObject, &[dir.0, 4, 0]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(q(&mut r, Handle(0x1234), 4, 4096).0, NtStatus::INVALID_HANDLE);
    assert_eq!(q(&mut r, Handle(u64::MAX), 4, 4096).0, NtStatus::OBJECT_TYPE_MISMATCH, "the process pseudo-handle");
    assert_eq!(r.call(Sysno::NtQuerySecurityObject, &[dir.0, 4, BUF, 4096, 0]), NtStatus::ACCESS_VIOLATION);
    // A key through the same call.
    let sid = r.b.registry.sid().unwrap();
    let (s, k) = r.open(Handle::NULL, &format!(r"\Registry\User\{sid}\Software"), ka::READ, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(q(&mut r, k, 1, 4096).1, 36, "a key's owner, as MinwineQueryKeySecurity");
    let _ = std::fs::remove_dir_all(p.0.join("drive_c/sec"));
}
