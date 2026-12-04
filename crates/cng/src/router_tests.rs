//! The router's logic (D641) over a stand-in provider: a table laid out as
//! `bcrypt_provider.h`'s in a word map, and entries that are numbers the
//! stand-in answers for.

use crate::class;
use crate::hash::{HashAlg, Kind as HashKind};
use crate::router::{
    self, HASH_MULTI_MAJOR, Kind, Modules, Op, Peer, Provider, Retained, Routed, entries, entry_offset, layout, slot,
};
use crate::status::*;
use std::collections::HashMap;
use std::format;
use std::string::String;
use std::vec::Vec;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// A stand-in image: tables in a word map, entries numbered 0x1000 + slot,
/// and what the calls received.
struct Stand {
    mem: HashMap<u64, u64>,
    interface_status: u32,
    table: u64,
    open_status: u32,
    property_status: u32,
    calls: Vec<String>,
}

const TABLE: u64 = 0x10_0000;

impl Stand {
    /// A table of `iface` at `major.minor`, every entry of the version set.
    fn new(iface: u32, major: u16, minor: u16) -> Stand {
        let mut mem = HashMap::new();
        mem.insert(TABLE, u64::from(major) | (u64::from(minor) << 16));
        for i in 0..entries(iface, major) {
            mem.insert(TABLE + entry_offset(i), 0x1000 + i as u64);
        }
        Stand {
            mem,
            interface_status: SUCCESS,
            table: TABLE,
            open_status: SUCCESS,
            property_status: SUCCESS,
            calls: Vec::new(),
        }
    }
}

impl Provider for Stand {
    fn read(&mut self, addr: u64) -> u64 {
        self.mem.get(&addr).copied().unwrap_or(0)
    }
    fn get_interface(&mut self, f: u64, iface: u32, provider: &[u16], alg: &[u16]) -> (u32, u64) {
        self.calls.push(format!(
            "get {f:#x} {iface} {} {}",
            String::from_utf16_lossy(provider),
            String::from_utf16_lossy(alg)
        ));
        (self.interface_status, self.table)
    }
    fn open(&mut self, f: u64, alg: &[u16], flags: u32) -> (u32, u64) {
        self.calls.push(format!("open {f:#x} {} {flags:#x}", String::from_utf16_lossy(alg)));
        (self.open_status, 0x7777)
    }
    fn property(&mut self, f: u64, h: u64, name: &str) -> u32 {
        self.calls.push(format!("property {f:#x} {h:#x} {name}"));
        self.property_status
    }
    fn close(&mut self, f: u64, h: u64) {
        self.calls.push(format!("close {f:#x} {h:#x}"));
    }
}

fn open(s: &mut Stand, iface: u32) -> Result<Routed, u32> {
    open_staged(s, iface).map_err(|f| f.status)
}

fn open_staged(s: &mut Stand, iface: u32) -> Result<Routed, router::Failure> {
    router::open(s, 0x55, iface, &w("Minwine Router Provider"), &w("MinwineToyHash"), 0x20)
}

#[test]
fn layouts_follow_bcrypt_provider_h() {
    let counts: Vec<usize> = (1..=8).map(|i| layout(i).len()).collect();
    assert_eq!(counts, [11, 11, 13, 12, 11, 5, 10, 0]);
    assert_eq!(entries(class::HASH, 1), 9);
    assert_eq!(entries(class::HASH, HASH_MULTI_MAJOR), 11);
    assert_eq!(entries(class::CIPHER, 1), 11);
    // Every table starts with the four provider-level entries.
    for i in 1..=7 {
        assert_eq!(&layout(i)[..4], &[Op::Open, Op::GetProperty, Op::SetProperty, Op::Close]);
    }
    assert_eq!(slot(class::HASH, 1, Op::CreateMultiHash), None);
    assert_eq!(slot(class::HASH, 2, Op::ProcessMultiOperations), Some(10));
    assert_eq!(slot(class::SIGNATURE, 1, Op::Encrypt), None);
    assert_eq!(slot(class::ASYMMETRIC_ENCRYPTION, 1, Op::VerifySignature), Some(12));
    assert_eq!(slot(class::SECRET_AGREEMENT, 1, Op::DestroySecret), Some(6));
    assert_eq!(slot(class::KEY_DERIVATION, 1, Op::KeyDerivation), Some(6));
    assert_eq!(slot(class::RNG, 1, Op::GenRandom), Some(4));
    assert_eq!(entry_offset(0), 8);
    assert_eq!(entry_offset(10), 88);
}

#[test]
fn open_calls_the_export_then_the_tables_open() {
    let mut s = Stand::new(class::HASH, 2, 0);
    let r = open(&mut s, class::HASH).unwrap();
    assert_eq!(
        (r.kind, r.iface, r.major(), r.table, r.handle, r.parent),
        (Kind::Algorithm, class::HASH, 2, TABLE, 0x7777, 0)
    );
    assert_eq!(
        s.calls,
        [
            "get 0x55 2 Minwine Router Provider MinwineToyHash",
            "open 0x1000 MinwineToyHash 0x20",
            "property 0x1001 0x7777 HashBlockLength",
        ]
    );
    // A cipher table is asked nothing at open (D644 item 2).
    let mut s = Stand::new(class::CIPHER, 1, 0);
    assert!(open(&mut s, class::CIPHER).is_ok());
    assert_eq!(s.calls.len(), 2);
    let mut s = Stand::new(class::ASYMMETRIC_ENCRYPTION, 1, 0);
    assert!(open(&mut s, class::ASYMMETRIC_ENCRYPTION).is_ok());
    assert_eq!(s.calls[2], "property 0x1001 0x7777 PaddingSchemes");
}

/// A refused open-time property closes the handle and fails the open with
/// its status (r2 `hash-open-exact st=0xc00000bb`, then
/// `CloseAlgorithmProvider h=#4 flags=0x0`).
#[test]
fn a_refused_open_property_fails_the_open() {
    let mut s = Stand::new(class::HASH, 2, 0);
    s.property_status = NOT_SUPPORTED;
    assert_eq!(open_staged(&mut s, class::HASH).map_err(|f| f.stage), Err(router::Stage::Property));
    assert_eq!(s.calls[2..], ["property 0x1001 0x7777 HashBlockLength", "close 0x1003 0x7777"]);
}

#[test]
fn open_failures() {
    // The export's own failure, unchanged.
    let mut s = Stand::new(class::HASH, 2, 0);
    s.interface_status = 0xC000_000E;
    assert_eq!(open(&mut s, class::HASH), Err(0xC000_000E));
    // A NULL table is read like any other (D644 item 3: 26100 faults; the
    // stand-in's memory reads 0 there, a version-0 table).
    let mut s = Stand::new(class::HASH, 2, 0);
    s.table = 0;
    assert_eq!(open(&mut s, class::HASH), Err(NOT_SUPPORTED));
    assert_eq!(s.calls.len(), 1);
    // Major 0 is incompatible with the loader's 1.0; the minor is ignored.
    let mut s = Stand::new(class::HASH, 0, 9);
    assert_eq!(open(&mut s, class::HASH), Err(NOT_SUPPORTED));
    assert_eq!(s.calls.len(), 1);
    let mut s = Stand::new(class::HASH, 1, 7);
    assert!(open(&mut s, class::HASH).is_ok());
    // A NULL OpenAlgorithmProvider.
    let mut s = Stand::new(class::HASH, 2, 0);
    s.mem.insert(TABLE + entry_offset(0), 0);
    assert_eq!(open(&mut s, class::HASH), Err(NOT_SUPPORTED));
    // The provider's open failing, unchanged.
    let mut s = Stand::new(class::HASH, 2, 0);
    s.open_status = 0xC000_00A3;
    assert_eq!(open(&mut s, class::HASH), Err(0xC000_00A3));
    // KEM has no table.
    let mut s = Stand::new(class::HASH, 2, 0);
    assert_eq!(open(&mut s, class::KEY_ENCAPSULATION), Err(NOT_SUPPORTED));
    assert!(s.calls.is_empty());
}

#[test]
fn entries_by_kind_and_version() {
    let mut s = Stand::new(class::HASH, 1, 0);
    let alg = open(&mut s, class::HASH).unwrap();
    let mem = s.mem.clone();
    let read = |a: u64| mem.get(&a).copied().unwrap_or(0);
    assert_eq!(alg.entry(Op::CreateHash, read), Ok(0x1004));
    // Version 1 has no multi-hash entries, whatever follows the table.
    assert_eq!(alg.entry(Op::CreateMultiHash, read), Err(NOT_SUPPORTED));
    // An algorithm handle is not a hash.
    assert_eq!(alg.entry(Op::HashData, read), Err(INVALID_HANDLE));
    let hash = alg.child(Op::CreateHash, 0x8888);
    assert_eq!((hash.kind, hash.handle, hash.parent), (Kind::Hash, 0x8888, 0x7777));
    assert_eq!(hash.entry(Op::FinishHash, read), Ok(0x1006));
    assert_eq!(hash.entry(Op::GetProperty, read), Ok(0x1001));
    assert_eq!(hash.entry(Op::CreateHash, read), Err(INVALID_HANDLE));
    let dup = hash.child(Op::DuplicateHash, 0x9999);
    assert_eq!((dup.kind, dup.parent), (Kind::Hash, 0x7777));
    // A NULL entry.
    let mut m2 = mem.clone();
    m2.insert(TABLE + entry_offset(5), 0);
    assert_eq!(hash.entry(Op::HashData, |a| m2.get(&a).copied().unwrap_or(0)), Err(NOT_SUPPORTED));
    // A signature key has no Encrypt.
    let mut s = Stand::new(class::SIGNATURE, 1, 0);
    let sig = open(&mut s, class::SIGNATURE).unwrap();
    let mem = s.mem.clone();
    let key = sig.child(Op::GenerateKeyPair, 0x4444);
    assert_eq!(key.kind, Kind::Key);
    assert_eq!(key.entry(Op::Encrypt, |a| mem.get(&a).copied().unwrap_or(0)), Err(NOT_SUPPORTED));
    assert_eq!(key.entry(Op::SignHash, |a| mem.get(&a).copied().unwrap_or(0)), Ok(0x1006));
    assert_eq!(key.child(Op::SecretAgreement, 1).kind, Kind::Secret);
}

#[test]
fn peers_unwrap_within_one_table_only() {
    let mut s = Stand::new(class::CIPHER, 1, 0);
    let alg = open(&mut s, class::CIPHER).unwrap();
    let a = Routed { module: 0x40_0000, ..alg }.child(Op::GenerateKey, 0x11);
    let b = Routed { module: 0x40_0000, ..alg }.child(Op::GenerateKey, 0x22);
    assert_eq!(a.peer(Peer::Null), Ok(0));
    assert_eq!(a.peer(Peer::Routed(b)), Ok(0x22));
    assert_eq!(a.peer(Peer::Other(0x5000)), Err(INVALID_PARAMETER));
    let other = Routed { table: TABLE + 0x100, ..b };
    assert_eq!(a.peer(Peer::Routed(other)), Err(INVALID_PARAMETER));
    // A secret agreement's public key: unwrapped within the table, else as
    // given (D644 item 6).
    assert_eq!(a.public(Peer::Routed(b), 0x9000), 0x22);
    assert_eq!(a.public(Peer::Other(0x5000), 0x5000), 0x5000);
    assert_eq!(a.public(Peer::Routed(other), 0x9000), 0x9000);
    assert_eq!(a.public(Peer::Null, 0), 0);
}

#[test]
fn object_buffers_keep_a_header() {
    // Keys (r2/r3 `obj=base+32/94`, `ext/94`, `value=126` over 64).
    assert_eq!(router::carve(class::CIPHER, 0x1000, 126), Ok((0x1020, 94)));
    assert_eq!(router::carve(class::CIPHER, 0x1000, 32), Ok((0x1020, 0)));
    assert_eq!(router::carve(class::CIPHER, 0x1000, 16), Err(BUFFER_TOO_SMALL));
    assert_eq!(router::own_block(class::CIPHER, 64), Some((126, 32, 94)));
    assert_eq!(router::caller_object_length(class::CIPHER, 64), 126);
    // Hashes (r3 `obj=base+48/122`, `ext/122`, `value=170` over 100).
    assert_eq!(router::carve(class::HASH, 0x1000, 170), Ok((0x1030, 122)));
    assert_eq!(router::carve(class::HASH, 0x1000, 16), Err(BUFFER_TOO_SMALL));
    assert_eq!(router::own_block(class::HASH, 100), Some((170, 48, 122)));
    assert_eq!(router::caller_object_length(class::HASH, 100), 170);
    assert_eq!(router::multi_length(64, 100, 2), Some(264));
}

/// The deferred close (D645 item 4: r3 `lifetime-close-alg` without a
/// record, `CloseAlgorithmProvider` after `DestroyHash`).
#[test]
fn an_algorithm_closes_after_its_last_object() {
    const CLOSED: u32 = router::Wrapper::CLOSED;
    assert!(router::close_now_on_close(0));
    assert!(!router::close_now_on_close(1));
    assert!(router::close_now_on_release(CLOSED | 1));
    assert!(!router::close_now_on_release(2));
    assert!(!router::close_now_on_release(1));
}

#[test]
fn modules_are_kept_for_the_process() {
    let mut m: Modules<2> = Modules::new();
    assert_eq!(m.keep(0xA), Ok(Retained::New));
    assert_eq!(m.keep(0xA), Ok(Retained::Existing));
    assert_eq!(m.keep(0xB), Ok(Retained::New));
    assert_eq!(m.keep(0xC), Err(NO_MEMORY));
    assert!(m.kept(0xA) && m.kept(0xB) && !m.kept(0xC));
    m.forget(0xA);
    assert!(!m.kept(0xA));
    assert_eq!(m.keep(0xC), Ok(Retained::New));
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn pbkdf2_over_a_provider_prf_matches_rfc_6070() {
    let prf = |parts: &[&[u8]], out: &mut [u8]| {
        crate::kdf::with_mac(HashKind::Hmac(HashAlg::Sha1), b"password", |m| m.mac(parts, out));
        Ok(())
    };
    for (rounds, expect) in
        [(1, "0c60c80f961f0e71f3a9b524af6012062fe037a6"), (2, "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957")]
    {
        let mut out = [0u8; 20];
        router::pbkdf2(20, b"salt", rounds, &mut out, prf).unwrap();
        assert_eq!(out.to_vec(), unhex(expect));
    }
    // Two blocks, the second cut, as the crate computes them.
    let mut out = [0u8; 25];
    router::pbkdf2(20, b"salt", 3, &mut out, prf).unwrap();
    let mut want = [0u8; 25];
    crate::kdf::pbkdf2(crate::kdf::Prf::Hmac(HashAlg::Sha1), b"password", b"salt", 3, &mut want);
    assert_eq!(out, want);
    // A failing PRF stops it.
    assert_eq!(router::pbkdf2(20, b"salt", 1, &mut out, |_, _| Err(0xC000_0008)), Err(0xC000_0008));
}

/// `cng::config::open::open_registered` with the router plugged in: a
/// stand-in loader whose `route` is the router's open over [`Stand`].
struct Loads {
    stand: Stand,
    exports: bool,
    loaded: i32,
    routed: Vec<String>,
}

impl crate::config::open::Loader for Loads {
    fn load(&mut self, _image: &[u16]) -> Result<u64, u32> {
        self.loaded += 1;
        Ok(0x40_0000)
    }
    fn export(&mut self, _module: u64, name: &str) -> Option<u64> {
        self.routed.push(name.into());
        self.exports.then_some(0x55)
    }
    fn unload(&mut self, _module: u64) {
        self.loaded -= 1;
    }
    fn chosen(&mut self, _alg: &[u16]) -> Option<crate::config::W> {
        None
    }
    fn choose(&mut self, _alg: &[u16], _provider: &[u16]) {}
    fn route(
        &mut self,
        module: u64,
        f: u64,
        iface: u32,
        provider: &[u16],
        alg: &[u16],
    ) -> crate::config::open::Outcome {
        crate::config::open::Outcome::of(match router::open(&mut self.stand, f, iface, provider, alg, 0) {
            Ok(r) => {
                assert_eq!(r.module, 0);
                let _ = module;
                SUCCESS
            }
            Err(e) => e.status,
        })
    }
}

#[test]
fn open_registered_keeps_a_module_with_the_export() {
    use crate::config::{Image, Interface, Registration};
    let reg = Registration {
        aliases: Vec::new(),
        um: Some(Image {
            image: w("m9_bcrypt_testprov.dll"),
            interfaces: std::vec![Interface { id: 2, flags: 0, functions: std::vec![w("MinwineToyHash")] }],
        }),
        km: None,
    };
    let open = |l: &mut Loads| {
        crate::config::open::open_registered(l, &w("Minwine Router Provider"), &reg, &w("MinwineToyHash"), Some(2))
    };
    let new = |exports| Loads { stand: Stand::new(class::HASH, 2, 0), exports, loaded: 0, routed: Vec::new() };
    let mut l = new(true);
    assert_eq!(open(&mut l).status, SUCCESS);
    assert_eq!(l.loaded, 1);
    assert_eq!(l.routed, ["GetHashInterface"]);
    assert_eq!(l.stand.calls[0], "get 0x55 2 Minwine Router Provider MinwineToyHash");
    // The provider's open failing: its status, the module still the
    // router's (D644 item 4: r2 `image-unregister-bare loaded=yes`).
    let mut l = new(true);
    l.stand.open_status = 0xC000_00A3;
    assert_eq!(open(&mut l).status, 0xC000_00A3);
    assert_eq!(l.loaded, 1);
    // No export: STATUS_ENTRYPOINT_NOT_FOUND, unloaded.
    let mut l = new(false);
    assert_eq!(open(&mut l).status, 0xC000_0139);
    assert_eq!(l.loaded, 0);
}

/// `ParameterSetNameList` on a Composite-ML-DSA algorithm handle (D640 item
/// 6) against config probe runs r1 and r2: the 216 bytes as filed, the
/// pointers rebuilt from the address the runs' buffer had.
#[test]
fn composite_ml_dsa_parameter_set_name_list_as_filed() {
    const RUNS: [&str; 2] = [
        include_str!(
            "../../../docs/m9-evidence/task39-bcrypt-config-r1-windows/m9_bcrypt_config_probe/m9_bcrypt_config_probe-stdout.txt"
        ),
        include_str!(
            "../../../docs/m9-evidence/task39-bcrypt-config-r2-windows/m9_bcrypt_config_probe/m9_bcrypt_config_probe-stdout.txt"
        ),
    ];
    let name: Vec<u16> = crate::state::PARAMETER_SET_NAME_LIST.encode_utf16().collect();
    let read = |i: usize| name.get(i).copied().unwrap_or(0);
    let alg = |n: &str| crate::tables::ALGS.iter().position(|a| a.name == n).unwrap();
    for run in RUNS {
        let line = run.lines().find(|l| l.starts_with("observe props-alg-Composite-ML-DSA ")).unwrap();
        let tok = line.split(' ').find_map(|t| t.strip_prefix("ParameterSetNameList=len:216:")).unwrap();
        let want = unhex(tok.split(':').next().unwrap());
        assert_eq!(want.len(), 216);
        // The list's own pointer to its array is the buffer's address + 16.
        let base = u64::from_le_bytes(want[8..16].try_into().unwrap()) - 16;
        let s = crate::state::State::open(alg("Composite-ML-DSA"), 0);
        let size = crate::state::get(&s, 0, read, false, false, true, 0, 0);
        assert_eq!((size.status, size.size), (SUCCESS, Some(216)));
        let short = crate::state::get(&s, 0, read, false, false, false, 215, 0);
        assert_eq!(short.status, BUFFER_TOO_SMALL);
        let g = crate::state::get(&s, 0, read, false, false, false, 216, 0);
        assert_eq!((g.status, g.size), (SUCCESS, Some(216)));
        let mut out = std::vec![0u8; 216];
        g.answer.unwrap().write(base, &mut out);
        assert_eq!(out, want);
    }
    // Composite-ML-KEM's handle answers it as an unknown name (r2
    // `props-alg-Composite-ML-KEM ParameterSetNameList=st:0xc00000bb`).
    let s = crate::state::State::open(alg("Composite-ML-KEM"), 0);
    assert_eq!(crate::state::get(&s, 0, read, false, false, true, 0, 0).status, NOT_SUPPORTED);
}

/// A registration's image is its file name, loaded from System32 (D643).
#[test]
fn a_provider_image_is_its_file_name() {
    let f = |s: &str| String::from_utf16_lossy(crate::config::open::file_name(&w(s)));
    assert_eq!(f("minwine_m9_bcrypt_testprov.dll"), "minwine_m9_bcrypt_testprov.dll");
    assert_eq!(f(r"C:\Windows\System32\version.dll"), "version.dll");
    assert_eq!(f(r"C:\MinwineNoSuchDirectory\x.dll"), "x.dll");
    assert_eq!(f("D:/a/b/m9_bcrypt_testprov.dll"), "m9_bcrypt_testprov.dll");
    assert_eq!(f(r"dir\"), "");
}

/// Registered algorithms follow the last built-in of their class, in
/// registration order, flags 0 (D647 item 4: router probe r4
/// `enumalg-registered-all`).
#[test]
fn registered_algorithms_follow_their_class() {
    let cipher = w("MinwineToyCipher");
    let cipher2 = w("MinwineEnumCipher");
    let hash = w("MinwineToyHash");
    let extra: Vec<(&[u16], u32)> = std::vec![(&cipher, 1), (&hash, 2), (&cipher2, 1)];
    let names: Vec<(String, u32, u32)> =
        crate::open::enum_order(0, &extra).into_iter().map(|(n, c, f)| (String::from_utf16_lossy(&n), c, f)).collect();
    let at = |n: &str| names.iter().position(|(x, _, _)| x == n).unwrap();
    assert_eq!(at("MinwineToyCipher"), at("CHACHA20_POLY1305") + 1);
    assert_eq!(at("MinwineEnumCipher"), at("MinwineToyCipher") + 1);
    assert_eq!(at("SHA256"), at("MinwineEnumCipher") + 1);
    assert_eq!(names[at("MinwineToyHash")].2, 0);
    assert_eq!(names.len(), crate::open::enumerated(0).count() + 3);
    // The hash list alone: the hash after the hashes, the ciphers left out.
    let hashes = crate::open::enum_order(2, &[(&hash, 2)]);
    assert_eq!(String::from_utf16_lossy(&hashes.last().unwrap().0), "MinwineToyHash");
    assert_eq!(crate::open::enum_order(0, &[]).len(), crate::open::enumerated(0).count());
}
