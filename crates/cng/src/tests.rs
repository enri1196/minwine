//! Host tests: every record of `docs/m9-cng-matrix.tsv` (D574 item 3) as
//! this crate answers it (D576 item 1). Property values are written as
//! `bcrypt.dll` writes them and decoded back as `m9_bcrypt_probe` prints
//! them, so no expected value is typed here.

use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use crate::curves::{self, MODELLED};
use crate::open::{self, flags};
use crate::prop::{Answer, Prop};
use crate::pseudo::{self, Kind};
use crate::state::{self, Change, Setter, State};
use crate::status::*;
use crate::tables::{self, ALGS};
use crate::{fips, random, tag};

const MATRIX: &str = include_str!("../../../docs/m9-cng-matrix.tsv");

/// An object handle's value in these tests (16-aligned, as the heap's).
const HANDLE: u64 = 0x0000_0123_4560;
/// The guest address of a property buffer.
const BASE: u64 = 0x0000_7000_0000;

fn records(kind: &str) -> Vec<Vec<&'static str>> {
    MATRIX
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|f| f[0] == kind)
        .collect()
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// A probe key's `\uXXXX` escapes undone.
fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("\\u") {
        out.push_str(&rest[..i]);
        let code = u32::from_str_radix(&rest[i + 2..i + 6], 16).unwrap();
        out.push(char::from_u32(code).unwrap());
        rest = &rest[i + 6..];
    }
    out.push_str(rest);
    out
}

fn num(s: &str) -> u64 {
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).unwrap(),
        None => s.parse().unwrap(),
    }
}

/// `key=` among `fields`.
fn val<'a>(fields: &[&'a str], key: &str) -> Option<&'a str> {
    fields.iter().find_map(|f| f.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
}

fn find(name: &str) -> Result<usize, u32> {
    let u = units(name);
    open::find_algorithm(|i| u.get(i).copied().unwrap_or(0))
}

fn alg(name: &str) -> usize {
    tables::alg_index(name).unwrap_or_else(|| panic!("no algorithm {name}"))
}

fn st(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(SUCCESS)
}

fn hex(v: u64) -> String {
    format!("{v:#x}")
}

// ------------------------------------------------------------ the probe's decoder

fn u32at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn u64at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

fn wstr(b: &[u8], o: usize) -> String {
    let mut s = String::new();
    let mut i = o;
    while i + 1 < b.len() && (b[i] != 0 || b[i + 1] != 0) {
        let u = u16::from_le_bytes([b[i], b[i + 1]]);
        if (0x20..0x7F).contains(&u) {
            s.push(u as u8 as char);
        } else {
            s.push_str(&format!("\\u{u:04x}"));
        }
        i += 2;
    }
    s
}

/// What `put_value` of `m9_bcrypt_probe.c` prints for `prop`'s bytes `b`
/// seen at `base`, from handle `h`.
fn decode(prop: Prop, b: &[u8], base: u64, h: u64) -> String {
    let cb = b.len();
    match prop {
        Prop::AlgorithmName | Prop::ChainingMode | Prop::ECCCurveName | Prop::ParameterSetName => {
            let z = (0..cb / 2).find(|&i| b[2 * i] == 0 && b[2 * i + 1] == 0);
            let s = wstr(&b[..2 * z.unwrap_or(cb / 2)], 0);
            match z {
                Some(z) => format!("{s} nul={z}"),
                None => format!("{s} nul=none"),
            }
        }
        Prop::ProviderHandle => {
            let v = u64at(b, 0);
            (if v == 0 {
                "null"
            } else if v == h {
                "same-as-handle"
            } else {
                "other"
            })
            .to_string()
        }
        Prop::KeyLengths | Prop::AuthTagLength => format!("{},{},{}", u32at(b, 0), u32at(b, 4), u32at(b, 8)),
        Prop::MultiObjectLength => format!("{},{}", u32at(b, 0), u32at(b, 4)),
        Prop::BlockSizeList => {
            if cb == 0 {
                "-".into()
            } else {
                (0..cb / 4).map(|i| u32at(b, 4 * i).to_string()).collect::<Vec<_>>().join(",")
            }
        }
        Prop::ECCCurveNameList | Prop::HashOIDList => {
            let oids = prop == Prop::HashOIDList;
            let n = u32at(b, 0) as u64;
            let arr = u64at(b, 8);
            let mut s = format!("count:{n} arr-off:{}", arr as i64 - base as i64);
            let stride = if oids { 16 } else { 8 };
            for i in 0..n.min(if oids { 16 } else { 64 }) {
                let at = arr + stride * i;
                if at < base || at + stride > base + cb as u64 {
                    s.push_str(" outside");
                    break;
                }
                let o = (at - base) as usize;
                if oids {
                    let len = u32at(b, o) as u64;
                    let p = u64at(b, o + 8);
                    if p < base || p + len > base + cb as u64 {
                        s.push_str(" outside");
                        break;
                    }
                    let start = (p - base) as usize;
                    let hexs: String = b[start..start + len as usize].iter().map(|x| format!("{x:02x}")).collect();
                    s.push_str(&format!(" {hexs}@{}", p - base));
                } else {
                    let p = u64at(b, o);
                    if p < base || p >= base + cb as u64 {
                        s.push_str(" outside");
                        break;
                    }
                    s.push_str(&format!(" {}@{}", wstr(b, (p - base) as usize), p - base));
                }
            }
            s
        }
        Prop::ECCParameters => {
            if cb <= 96 {
                b.iter().map(|x| format!("{x:02x}")).collect()
            } else {
                format!("len={cb} fnv={:#x}", curves::fnv(b))
            }
        }
        _ => u32at(b, 0).to_string(),
    }
}

fn written(a: &Answer, h: u64) -> (u32, Vec<u8>) {
    let n = a.size();
    let mut b = std::vec![0xCCu8; n as usize];
    a.write(BASE, &mut b);
    let _ = h;
    (n, b)
}

// ------------------------------------------------------------ records

#[test]
fn alg_records_are_the_table() {
    let r = records("alg");
    assert_eq!(r.len(), ALGS.len());
    for f in r {
        let a = ALGS[num(f[1]) as usize];
        assert_eq!((a.name, a.class as u64, a.flags as u64), (f[2], num(f[3]), num(f[4])), "{f:?}");
    }
}

#[test]
fn enum_records_list_each_mask_in_table_order() {
    let r = records("enum");
    assert_eq!(r.len(), 15);
    for f in r {
        let mask = num(f[1]) as u32;
        let s = num(f[2]) as u32;
        assert_eq!(st(open::enum_check(mask, 0, false, false)), s, "{f:?}");
        if s == SUCCESS {
            let names: Vec<&str> = open::enumerated(mask).map(|i| ALGS[i].name).collect();
            assert_eq!(names.len() as u64, num(f[3]), "{f:?}");
            assert_eq!(names.join(","), f[4], "{f:?}");
        }
    }
}

#[test]
fn enumeration_blocks_hold_identifiers_then_names() {
    let size = open::enum_size(0xFF);
    let mut b = std::vec![0u8; size];
    let n = open::enum_write(0xFF, BASE, &mut b) as usize;
    assert_eq!(n, ALGS.len());
    let mut next = 16 * n;
    for (k, a) in ALGS.iter().enumerate() {
        assert_eq!(u64at(&b, 16 * k), BASE + next as u64);
        assert_eq!((u32at(&b, 16 * k + 8), u32at(&b, 16 * k + 12)), (a.class, a.flags));
        assert_eq!(wstr(&b, next), a.name);
        next += 2 * (a.name.len() + 1);
    }
    assert_eq!(next, size, "nothing between or after the names");
}

#[test]
fn enum_case_records() {
    for f in records("enum-case") {
        let s = num(val(&f, "st").unwrap()) as u32;
        let got = match f[1] {
            "enum-mask0x7f-0x1" => open::enum_check(0x7F, 1, false, false),
            "enum-mask0x7f-0x80000000" => open::enum_check(0x7F, 0x8000_0000, false, false),
            "enum-null-count" => open::enum_check(0, 0, true, false),
            "enum-null-list" => open::enum_check(0, 0, false, true),
            k => panic!("unknown enum-case {k}"),
        };
        assert_eq!(st(got), s, "{f:?}");
    }
}

#[test]
fn provider_records() {
    for f in records("provider") {
        let u = units(f[1]);
        assert_eq!(open::provider_algorithm(|i| u.get(i).copied().unwrap_or(0)), Ok(alg(f[1])));
        assert_eq!((f[2], f[3], f[4]), ("0x0", "1", tables::PROVIDER), "{f:?}");
    }
    let mut b = std::vec![0u8; open::providers_size()];
    assert_eq!(open::providers_write(BASE, &mut b), 1);
    assert_eq!((u64at(&b, 0), wstr(&b, 8)), (BASE + 8, tables::PROVIDER.to_string()));
}

#[test]
fn provider_case_records() {
    let by_name = |n: &str| {
        let u = units(n);
        st(open::provider_algorithm(|i| u.get(i).copied().unwrap_or(0)).map(|_| ()))
    };
    for f in records("provider-case") {
        let s = num(val(&f, "st").unwrap()) as u32;
        let got = match f[1] {
            "providers-lower-aes" => {
                assert_eq!(val(&f, "heapsize").map(num), Some(open::providers_size() as u64));
                assert_eq!(val(&f, "off"), Some("8"));
                assert_eq!(val(&f, "name"), Some(tables::PROVIDER));
                by_name("aes")
            }
            "providers-unknown-NOPE" => by_name("NOPE"),
            "providers-empty-(empty)" => by_name(""),
            "providers-null" => st(open::providers_check(true, 0, false, false)),
            "providers-flags1-AES" => st(open::providers_check(false, 1, false, false)),
            "providers-flags80000000-AES" => st(open::providers_check(false, 0x8000_0000, false, false)),
            "providers-null-count" => st(open::providers_check(false, 0, true, false)),
            "providers-null-list" => st(open::providers_check(false, 0, false, true)),
            k => panic!("unknown provider-case {k}"),
        };
        assert_eq!(got, s, "{f:?}");
    }
}

#[test]
fn open_records_providers_and_flags() {
    let prov = |p: &str| {
        let u = units(p);
        open::provider_ok(|i| u.get(i).copied().unwrap_or(0))
    };
    let r = records("open");
    assert_eq!(r.len(), ALGS.len());
    for f in r {
        let a = find(f[1]).unwrap_or_else(|e| panic!("{} opens: {e:#x}", f[1]));
        for case in &f[2..] {
            let (k, v) = case.split_once('=').unwrap();
            if k == "out" {
                continue;
            }
            let want = num(v) as u32;
            let got = match k {
                "null" | "empty" => {
                    assert!(k == "null" || prov(""));
                    SUCCESS
                }
                "prim" => u32::from(!prov(tables::PROVIDER)) * NOT_FOUND,
                "prim-lower" => u32::from(!prov(&tables::PROVIDER.to_lowercase())) * NOT_FOUND,
                "pcp" => u32::from(!prov("Microsoft Platform Crypto Provider")) * NOT_FOUND,
                "unknown" => u32::from(!prov("No Such Provider")) * NOT_FOUND,
                _ => {
                    let fl = u32::from_str_radix(k.strip_prefix('f').unwrap(), 16).unwrap();
                    st(open::check_flags(a, fl))
                }
            };
            assert_eq!(got, want, "{} {case}", f[1]);
        }
    }
}

#[test]
fn open_case_records() {
    for f in records("open-case") {
        let s = val(&f, "st").map(|v| num(v) as u32);
        match f[1] {
            "open-handles" => continue,
            "open-null-alg" => assert_eq!(Some(st(open::open_args(false, true))), s),
            "open-null-out" => assert_eq!(Some(st(open::open_args(true, false))), s),
            k => {
                let name = unesc(k.strip_prefix("open-name-").unwrap());
                let name = if name == "(empty)" { String::new() } else { name };
                let got = find(&name);
                assert_eq!(st(got.map(|_| ())), s.unwrap(), "{f:?}");
                if let Ok(a) = got {
                    let s = State::open(a, 0);
                    let ans = s.property(Prop::AlgorithmName, HANDLE).unwrap();
                    let (_, b) = written(&ans, HANDLE);
                    let v = decode(Prop::AlgorithmName, &b, BASE, HANDLE);
                    assert_eq!(format!("name={} nul={}", val(&f, "name").unwrap(), val(&f, "nul").unwrap()), {
                        let (n, z) = v.split_once(" nul=").unwrap();
                        format!("name={n} nul={z}")
                    });
                }
            }
        }
    }
}

/// The variant of a `prop` record as open flags.
fn variant_flags(v: &str) -> u32 {
    match v {
        "alg" => 0,
        "hmac" => flags::HMAC,
        "reusable" => flags::REUSABLE,
        _ => panic!("variant {v}"),
    }
}

/// `BCryptGetProperty` of `name` on `s` through [`state::get`]: the status
/// and `*pcbResult` as the probe prints it (`untouched` or the number).
fn get(s: &State, name: &str, output_null: bool, cb_output: u32, flags: u32) -> (u32, String) {
    let u = units(name);
    let g = state::get(s, HANDLE, |i| u.get(i).copied().unwrap_or(0), false, false, output_null, cb_output, flags);
    (g.status, g.size.map_or("untouched".into(), |n| n.to_string()))
}

#[test]
fn prop_records_write_what_the_probe_read() {
    let r = records("prop");
    assert_eq!(r.len(), 555);
    for f in r {
        let s = State::open(alg(f[2]), variant_flags(f[1]));
        let prop = Prop::from_name(f[3]).unwrap();
        let ans = s.property(prop, HANDLE).unwrap_or_else(|e| panic!("{f:?}: {e:#x}"));
        let size = num(f[4]) as u32;
        assert_eq!(ans.size(), size, "{f:?}");
        // The four answers of D574 item 3, the short size as recorded.
        let short = f.get(6).map_or(size, |v| num(v.strip_prefix("short=").unwrap()) as u32);
        let n = |v: u32| v.to_string();
        assert_eq!(get(&s, f[3], true, 0, 0), (SUCCESS, n(size)), "{f:?}");
        assert_eq!(get(&s, f[3], false, size, 0), (SUCCESS, n(size)), "{f:?}");
        assert_eq!(get(&s, f[3], false, size + 1, 0), (SUCCESS, n(size)), "{f:?}");
        assert_eq!(get(&s, f[3], false, size - 1, 0), (BUFFER_TOO_SMALL, n(short)), "{f:?}");
        let (_, b) = written(&ans, HANDLE);
        assert_eq!(decode(prop, &b, BASE, HANDLE), f[5], "{f:?}");
    }
}

#[test]
fn prop_status_records_refuse() {
    for f in records("prop-status") {
        let s = State::open(alg(f[2]), variant_flags(f[1]));
        assert_eq!(s.writes_zero_size(), f[5] == "0", "{f:?}");
        for p in f[4].split(',') {
            let prop = Prop::from_name(p).unwrap();
            assert_eq!(s.property(prop, HANDLE).err(), Some(num(f[3]) as u32), "{} {p}", f[2]);
            assert_eq!(get(&s, p, true, 0, 0), (num(f[3]) as u32, f[5].to_string()), "{} {p}", f[2]);
        }
    }
}

#[test]
fn every_property_of_every_open_is_recorded() {
    for (a, _) in ALGS.iter().enumerate() {
        for hmac in [false, true] {
            if hmac && !open::has_hmac(a) {
                continue;
            }
            for p in Prop::ALL {
                assert!(
                    tables::row(hmac, a, p).is_some() || tables::refusal(hmac, a, p).is_some(),
                    "{} hmac={hmac} {}",
                    ALGS[a].name,
                    p.name()
                );
            }
        }
    }
}

#[test]
fn prop_case_records() {
    for f in records("prop-case") {
        let k = f[1];
        let s = num(val(&f, "st").unwrap().trim_start_matches("exc:")) as u32;
        let cb = val(&f, "cb");
        if let Some(rest) = k.strip_prefix("props-neg-name-") {
            // props-neg-name-<ALG>-<name>: the algorithm is the longest
            // listed name the key starts with.
            let a =
                ALGS.iter().filter(|a| rest.starts_with(&format!("{}-", a.name))).max_by_key(|a| a.name.len()).unwrap();
            let name = unesc(&rest[a.name.len() + 1..]);
            let name = if name == "(empty)" { String::new() } else { name };
            let s0 = State::open(alg(a.name), 0);
            assert_eq!(get(&s0, &name, false, 16, 0), (s, cb.unwrap().to_string()), "{f:?}");
        } else if let Some(rest) = k.strip_prefix("props-neg-flags-") {
            let (a, fl) = rest.rsplit_once('-').unwrap();
            let s0 = State::open(alg(a), 0);
            assert_eq!(get(&s0, "ObjectLength", false, 4, num(fl) as u32), (s, cb.unwrap().to_string()), "{f:?}");
        } else if let Some(a) = k.strip_prefix("props-neg-null-cb-") {
            let g = state::get(&State::open(alg(a), 0), HANDLE, |_| 0x4F, false, true, false, 4, 0);
            assert_eq!((g.status, g.size), (s, None), "{f:?}");
        } else if let Some(a) = k.strip_prefix("props-neg-null-name-") {
            let g = state::get(&State::open(alg(a), 0), HANDLE, |_| panic!("read"), true, false, false, 4, 0);
            assert_eq!(g.status, s, "{f:?}");
        } else if let Some(a) = k.strip_prefix("props-neg-null-buf-len4-").or(k.strip_prefix("props-neg-buf-len0-")) {
            let null = k.contains("null-buf");
            let s0 = State::open(alg(a), 0);
            assert_eq!(
                get(&s0, "ObjectLength", null, if null { 4 } else { 0 }, 0),
                (s, cb.unwrap().to_string()),
                "{f:?}"
            );
        } else {
            match k {
                "props-neg-null-handle" => assert_eq!(pseudo::classify(0), Kind::Null),
                "props-neg-zeroed-block" => assert_eq!(pseudo::object_state(0, [0; 5], 0), None),
                "props-neg-filled-block" => {
                    assert_eq!(pseudo::object_state(0x4141_4141, [0x4141_4141; 5], 0x4141_4141_4141_4141), None)
                }
                "props-neg-unmapped" => assert_eq!(s, ACCESS_VIOLATION),
                _ => panic!("unknown prop-case {k}"),
            }
            if k != "props-neg-unmapped" {
                assert_eq!(s, INVALID_HANDLE);
            }
        }
    }
}

#[test]
fn pseudo_records() {
    let r = records("pseudo");
    let honoured = r.iter().filter(|f| f[2] == "name-st=0x0").count();
    assert_eq!(honoured, pseudo::PSEUDO.len());
    for f in r {
        let v = num(f[1]);
        let name_st = val(&f, "name-st").unwrap();
        match pseudo::classify(v) {
            Kind::Pseudo(s) => {
                assert_eq!(name_st, "0x0", "{v:#x}");
                let (_, b) = written(&s.property(Prop::AlgorithmName, 0xDEAD_0000).unwrap(), 0);
                let name = decode(Prop::AlgorithmName, &b, BASE, 0);
                assert_eq!(name, format!("{} nul={}", val(&f, "name").unwrap(), val(&f, "nul").unwrap()), "{v:#x}");
                let objlen = match s.property(Prop::ObjectLength, 0) {
                    Ok(Answer::Dword(n)) => n.to_string(),
                    Ok(a) => panic!("{a:?}"),
                    Err(e) => hex(e as u64),
                };
                assert_eq!(Some(objlen.as_str()), val(&f, "objlen"), "{v:#x}");
                // ProviderHandle is the provider object, not the value.
                let (_, b) = written(&s.property(Prop::ProviderHandle, 0xDEAD_0000).unwrap(), 0);
                assert_eq!(decode(Prop::ProviderHandle, &b, BASE, v), val(&f, "prov").unwrap());
                let close = hex(pseudo::close_status(Kind::Pseudo(s)).unwrap() as u64);
                assert_eq!(Some(close.as_str()), val(&f, "close"));
                assert_eq!(Some(close.as_str()), val(&f, "close-f1"));
                assert_eq!(val(&f, "after-close"), Some("0x0"));
            }
            Kind::Unknown => {
                assert_eq!((name_st, val(&f, "objlen")), ("0xc0000008", Some("0xc0000008")), "{v:#x}");
                assert_eq!(pseudo::close_status(Kind::Unknown), Some(INVALID_HANDLE));
            }
            Kind::Pointer => assert_eq!(name_st, "exc:0xc0000005", "{v:#x}"),
            Kind::Null => panic!("pseudo 0"),
        }
    }
    // Nothing dropped (D588): CHACHA20_POLY1305's value is honoured.
    assert!(matches!(pseudo::classify(0x3A1), Kind::Pseudo(_)));
}

#[test]
fn pseudo_wide_records() {
    for f in records("pseudo-wide") {
        assert_eq!(f[1], "summary", "only the summary: every value was STATUS_INVALID_HANDLE");
        let (first, last, step) =
            (num(val(&f, "first").unwrap()), num(val(&f, "last").unwrap()), num(val(&f, "step").unwrap()));
        let values: Vec<u64> = (0..).map(|i| first + i * step).take_while(|&v| v <= last).collect();
        assert_eq!(values.len() as u64, num(val(&f, "values").unwrap()));
        let invalid = values.iter().filter(|&&v| pseudo::classify(v) == Kind::Unknown).count() as u64;
        assert_eq!(invalid, num(val(&f, "invalid-handle").unwrap()));
    }
}

#[test]
fn refuse_records() {
    let r = records("refuse");
    assert!(!r.is_empty());
    for f in r {
        let k = f[1];
        if let Some(v) = k.strip_prefix("pseudo-") {
            let Kind::Pseudo(s) = pseudo::classify(num(v)) else { panic!("{k}") };
            let show = |(st, cb): (u32, String)| format!("{}:{cb}", hex(st as u64));
            assert_eq!(Some(show(get(&s, "ObjectLength", true, 0, 0)).as_str()), val(&f, "null"), "{f:?}");
            assert_eq!(Some(show(get(&s, "ObjectLength", false, 4, 0)).as_str()), val(&f, "buf4"), "{f:?}");
            continue;
        }
        let a = ALGS.iter().filter(|a| k.starts_with(&format!("{}-", a.name))).max_by_key(|a| a.name.len()).unwrap();
        let name = &k[a.name.len() + 1..];
        let s = State::open(alg(a.name), 0);
        let show = |(st, cb): (u32, String)| format!("{}:{cb}", hex(st as u64));
        assert_eq!(Some(show(get(&s, name, true, 0, 0)).as_str()), val(&f, "null"), "{f:?}");
        assert_eq!(Some(show(get(&s, name, false, 4, 0)).as_str()), val(&f, "buf4"), "{f:?}");
        assert_eq!(Some(show(get(&s, name, false, 0, 0)).as_str()), val(&f, "buf0"), "{f:?}");
        // The 4-byte buffer is written only on success (AES's and SHA3-256's
        // ObjectLength: "some", the value's bytes differing from the fill).
        let ok = get(&s, name, false, 4, 0).0 == SUCCESS;
        assert_eq!(val(&f, "buf4-written"), Some(if ok { "some" } else { "none" }), "{f:?}");
    }
}

/// D578, D589 item 9: the records Windows writes past the value for are the
/// seven key derivation algorithms' `AlgorithmName`; every other successful
/// property writes only its value. minwine writes only the value for all.
#[test]
fn bigbuf_records() {
    let r = records("bigbuf");
    let summary = r.iter().find(|f| f[1] == "summary").expect("summary");
    let unclean: Vec<&Vec<&str>> = r.iter().filter(|f| f[1] != "summary").collect();
    let (all, clean) = (num(val(summary, "records").unwrap()), num(val(summary, "clean").unwrap()));
    for f in &unclean {
        let (variant, rest) = f[1].split_once('-').unwrap();
        let (a, p) = rest.rsplit_once('-').unwrap();
        let s = State::open(alg(a), variant_flags(variant));
        let prop = Prop::from_name(p).unwrap();
        let size = num(val(f, "size").unwrap());
        assert_eq!(s.property(prop, HANDLE).map(|a| a.size() as u64), Ok(size), "{f:?}");
        assert_eq!((variant, prop, ALGS[alg(a)].class), ("alg", Prop::AlgorithmName, crate::class::KEY_DERIVATION));
        for e in ["e16", "e64", "e256", "e1024"] {
            let v: Vec<&str> = val(f, e).unwrap().split(':').collect();
            // Success with the size, and nothing past the buffer's end.
            assert_eq!((v[0], num(v[1]), v[3]), ("0x0", size, "0"), "{f:?} {e}");
            assert!(num(v[2]) > 0, "{f:?} {e}");
        }
    }
    assert_eq!(all - clean, unclean.len() as u64, "every unclean record is listed");
}

/// One `setprop` record's reads after the change (`read=`, `block=`, ...).
fn reads(s: &State, f: &[&str]) {
    let show = |p: Prop| match s.property(p, HANDLE) {
        Ok(a) => {
            let (_, b) = written(&a, HANDLE);
            decode(p, &b, BASE, HANDLE)
        }
        Err(e) => hex(e as u64),
    };
    let mut i = 2;
    while i < f.len() {
        let (k, v) = f[i].split_once('=').unwrap();
        let got = match k {
            "read" if f[1].starts_with("msgblock") => show(Prop::MessageBlockLength),
            "read" if f[1].starts_with("effkeylen") => show(Prop::EffectiveKeyLength),
            "read" if s.class() == crate::class::CIPHER => show(Prop::ChainingMode),
            "read" => show(Prop::ECCCurveName),
            "block" => show(Prop::BlockLength),
            "tag" => show(Prop::AuthTagLength),
            "keys" => show(Prop::KeyLengths),
            "keylen" => show(Prop::KeyLength),
            "objlen" => show(Prop::ObjectLength),
            "params" => {
                let got = s.property(Prop::ECCParameters, HANDLE).map(|a| a.size());
                let curve = curves::decode(s.curve).map(|(c, _)| MODELLED[c]);
                if curve.is_some_and(|c| c.params.is_none()) {
                    // D576 item 2: only the size was observed.
                    assert_eq!(got, Err(NOT_IMPLEMENTED), "{f:?}");
                    i += if f.get(i + 1).is_some_and(|n| n.starts_with("params-cb=")) { 2 } else { 1 };
                    continue;
                }
                match got {
                    Ok(n) => {
                        assert_eq!(f.get(i + 1).copied(), Some(format!("params-cb={n}").as_str()), "{f:?}");
                        i += 1;
                        "0x0".into()
                    }
                    Err(e) => hex(e as u64),
                }
            }
            _ => {
                i += 1;
                continue;
            }
        };
        // `read=` with a string answer is followed by `nul=`.
        let want = if k == "read" && f.get(i + 1).is_some_and(|n| n.starts_with("nul=")) {
            i += 1;
            format!("{v} {}", f[i])
        } else {
            v.to_string()
        };
        assert_eq!(got, want, "{f:?} {k}");
        i += 1;
    }
}

fn set_str(s: &State, prop: Prop, value: &str, cb: u32) -> Result<Change, u32> {
    let u = units(value);
    let read = |i: usize| u.get(i).copied().unwrap_or(0);
    match s.setter(prop)? {
        Setter::Mode => s.set_mode(read),
        Setter::Curve => s.set_curve(cb, read),
        other => panic!("{other:?} is not a string"),
    }
}

/// The probe's `all_props_brief` of a handle of state `s`: every property
/// read into a 512-byte buffer, as "<Name>=ok:<size>:<value>" or
/// "<Name>=<status>:<size>".
fn brief(s: &State) -> Vec<String> {
    Prop::ALL
        .iter()
        .map(|&p| {
            let u = units(p.name());
            let g = state::get(s, HANDLE, |i| u.get(i).copied().unwrap_or(0), false, false, false, 512, 0);
            let cb = g.size.map_or("untouched".into(), |n| n.to_string());
            match g.answer {
                Some(a) if g.status == SUCCESS => {
                    let (n, b) = written(&a, HANDLE);
                    let v = match p {
                        Prop::AlgorithmName
                        | Prop::ChainingMode
                        | Prop::ECCCurveName
                        | Prop::HkdfHashAlgorithm
                        | Prop::FunctionNameString
                        | Prop::CustomizationString
                        | Prop::ParameterSetName => {
                            decode(Prop::AlgorithmName, &b, BASE, HANDLE).rsplit_once(" nul=").unwrap().0.to_string()
                        }
                        Prop::DHParameters
                        | Prop::DSAParameters
                        | Prop::ECCParameters
                        | Prop::ECCCurveNameList
                        | Prop::HashOIDList
                        | Prop::IV
                        | Prop::HkdfSaltAndFinalize
                        | Prop::HkdfPrkAndFinalize
                        | Prop::PCP_PLATFORM_TYPE
                        | Prop::PCP_PROVIDER_VERSION
                        | Prop::SecretAgreementParam => "bytes".into(),
                        _ => decode(p, &b, BASE, HANDLE),
                    };
                    format!("{}=ok:{n}:{v}", p.name())
                }
                _ => format!("{}={}:{cb}", p.name(), hex(g.status as u64)),
            }
        })
        .collect()
}

/// `BCryptSetProperty` of a string on a handle of state `s` after the
/// handle checks: the status, the change on success.
fn set_any(s: &State, prop: &str, value: &str, cb: u32, flags: u32, null: bool) -> Result<Option<Change>, u32> {
    state::check_args(flags, false, null)?;
    s.check_set_length(cb)?;
    let u = units(prop);
    let p = state::find_property(|i| u.get(i).copied().unwrap_or(0))?;
    let v = units(value);
    let read = |i: usize| v.get(i).copied().unwrap_or(0);
    match s.setter(p)? {
        Setter::Mode => s.set_mode(read).map(Some),
        Setter::Curve => s.set_curve(cb, read).map(Some),
        setter => s.set_dword(setter, cb, || 16).map(Some),
    }
}

fn show_set(r: Result<Option<Change>, u32>) -> String {
    hex(st(r.map(|_| ())) as u64)
}

/// A `get_str` read of `prop` as the probe prints it: the string and
/// "nul=", or the status.
fn read_str(s: &State, prop: Prop) -> String {
    match s.property(prop, HANDLE) {
        Ok(a) => decode(Prop::AlgorithmName, &written(&a, HANDLE).1, BASE, HANDLE),
        Err(e) => hex(e as u64),
    }
}

#[test]
fn setprop_records() {
    for f in records("setprop") {
        let k = f[1];
        let want = |key: &str| num(val(&f, key).unwrap()) as u32;
        let wbytes = |v: &str| 2 * (v.encode_utf16().count() as u32 + 1);
        if let Some(a) = k.strip_prefix("mode-other-") {
            // ChainingMode on algorithms that are not ciphers (D589 item 5).
            let s = State::open(alg(a), 0);
            let got = [
                format!("st={}", show_set(set_any(&s, "ChainingMode", "ChainingModeECB", 32, 0, false))),
                format!("na={}", show_set(set_any(&s, "ChainingMode", "ChainingModeN/A", 32, 0, false))),
                format!("read={}", read_str(&s, Prop::ChainingMode)),
            ];
            assert_eq!(got.to_vec(), f[2..].to_vec(), "{f:?}");
        } else if let Some(rest) = k.strip_prefix("readonly2-") {
            let (a, p) = rest.rsplit_once('-').unwrap();
            let s = State::open(alg(a), 0);
            assert_eq!(show_set(set_any(&s, p, "", 4, 0, false)), val(&f, "st4").unwrap(), "{f:?}");
            assert_eq!(show_set(set_any(&s, p, "", 12, 0, false)), val(&f, "st12").unwrap(), "{f:?}");
        } else if let Some(a) = k.strip_prefix("custom-") {
            let s = State::open(alg(a), 0);
            let got = [
                format!("fn-st={}", show_set(set_any(&s, "FunctionNameString", "KMAC", 10, 0, false))),
                format!("fn-read={}", read_str(&s, Prop::FunctionNameString)),
                format!("cs-st={}", show_set(set_any(&s, "CustomizationString", "abc", 8, 0, false))),
                format!("cs-read={}", read_str(&s, Prop::CustomizationString)),
                format!("cs-empty={}", show_set(set_any(&s, "CustomizationString", "", 0, 0, false))),
            ];
            assert_eq!(got.to_vec(), f[2..].to_vec(), "{f:?}");
        } else if let Some(a) = k.strip_prefix("pset-size-") {
            let s = State::open(alg(a), 0);
            let v = val(&f, "value").unwrap();
            let n = v.encode_utf16().count() as u32;
            let r = read_str(&s, Prop::ParameterSetName);
            let got = [
                format!("value={v}"),
                format!("no-nul={}", show_set(set_any(&s, "ParameterSetName", v, 2 * n, 0, false))),
                format!("read={r}"),
                format!("odd={}", show_set(set_any(&s, "ParameterSetName", v, wbytes(v) - 1, 0, false))),
                format!("read={r}"),
                format!("plus2={}", show_set(set_any(&s, "ParameterSetName", v, wbytes(v) + 2, 0, false))),
                format!("read={r}"),
                format!("zero={}", show_set(set_any(&s, "ParameterSetName", v, 0, 0, false))),
                format!("null-0={}", show_set(set_any(&s, "ParameterSetName", v, 0, 0, true))),
                format!("flags1={}", show_set(set_any(&s, "ParameterSetName", v, wbytes(v), 1, false))),
            ];
            assert_eq!(got.to_vec(), f[2..].to_vec(), "{f:?}");
        } else if let Some(a) = k.strip_prefix("pset-twice-") {
            let s = State::open(alg(a), 0);
            let first = show_set(set_any(&s, "ParameterSetName", "768", 8, 0, false));
            let second = show_set(set_any(&s, "ParameterSetName", "1024", 10, 0, false));
            let got = [
                format!("first={first}"),
                format!("second={second}"),
                format!("read={}", read_str(&s, Prop::ParameterSetName)),
                format!("kem-secret={}", show_set(set_any(&s, "KEMSharedSecretLength", "", 4, 0, false))),
                format!("kem-ciphertext={}", show_set(set_any(&s, "KEMCiphertextLength", "", 4, 0, false))),
                format!("objlen={}", show_set(set_any(&s, "ObjectLength", "", 4, 0, false))),
            ];
            assert_eq!(got.to_vec(), f[2..].to_vec(), "{f:?}");
        } else if let Some(a) = k.strip_prefix("pset-other-") {
            let s = State::open(alg(a), 0);
            assert_eq!(show_set(set_any(&s, "ParameterSetName", "768", 8, 0, false)), val(&f, "st").unwrap(), "{f:?}");
        } else if let Some(v) = k.strip_prefix("pset-pseudo-") {
            let kind = pseudo::classify(num(v));
            let Kind::Pseudo(s) = kind else { panic!("{k}") };
            assert_eq!(pseudo::set_status(kind), Some(want("st")), "{f:?}");
            assert_eq!(Some(read_str(&s, Prop::ParameterSetName).as_str()), val(&f, "read"), "{f:?}");
        } else if let Some(rest) = k.strip_prefix("pset-") {
            // pset-<ALG>-unset or pset-<ALG>-<n> value=<v> st=<status>, then
            // every property's answer (D589 item 5: nothing changes).
            let (a, which) = rest.rsplit_once('-').unwrap();
            let s = State::open(alg(a), 0);
            let mut got: Vec<String> = Vec::new();
            if which != "unset" {
                let v = val(&f, "value").unwrap();
                let v0 = if v == "(empty)" { "" } else { v };
                got.push(format!("value={v}"));
                got.push(format!("st={}", show_set(set_any(&s, "ParameterSetName", v0, wbytes(v0), 0, false))));
            }
            got.extend(brief(&s));
            assert_eq!(got, f[2..].to_vec(), "{f:?}");
        } else if let Some(rest) = k.strip_prefix("mode-") {
            let (a, mode) = rest.rsplit_once('-').unwrap();
            let s = State::open(alg(a), 0);
            let r = set_str(&s, Prop::ChainingMode, mode, 2 * (mode.len() as u32 + 1));
            assert_eq!(st(r.map(|_| ())), want("st"), "{f:?}");
            reads(&r.map_or(s, |c| s.with(c)), &f);
        } else if k == "size-AES" {
            let s = State::open(alg("AES"), 0);
            let s1 = s.with(set_str(&s, Prop::ChainingMode, "ChainingModeECB", 30).unwrap());
            let s2 = s1.with(set_str(&s1, Prop::ChainingMode, "ChainingModeCBC", 34).unwrap());
            let s3 = s2.with(set_str(&s2, Prop::ChainingMode, "ChainingModeECB", 31).unwrap());
            let s4 = s3.with(set_str(&s3, Prop::ChainingMode, "ChainingModeCBC", 0).unwrap());
            let m = |s: &State| {
                let v = decode(Prop::ChainingMode, &written(&s.property(Prop::ChainingMode, 0).unwrap(), 0).1, 0, 0);
                let (r, n) = v.split_once(' ').unwrap();
                [format!("read={r}"), n.to_string()]
            };
            let h = |r: Result<(), u32>| hex(st(r) as u64);
            let mut got: Vec<String> = Vec::new();
            got.push("no-nul=0x0".into());
            got.extend(m(&s1));
            got.push("plus2=0x0".into());
            got.extend(m(&s2));
            got.push("odd=0x0".into());
            got.extend(m(&s3));
            got.push("zero=0x0".into());
            got.push(format!("null-0={}", h(state::check_args(0, false, true))));
            got.push(format!("null-8={}", h(state::check_args(0, false, true))));
            got.push(format!("flags1={}", h(state::check_args(1, false, false))));
            got.push(format!("flags80000000={}", h(state::check_args(0x8000_0000, false, false))));
            got.extend(m(&s4));
            assert_eq!(got, f[2..].to_vec(), "{f:?}");
        } else if let Some(name) = k.strip_prefix("readonly-AES-") {
            let s = State::open(alg("AES"), 0);
            let u = units(name);
            let got = state::find_property(|i| u.get(i).copied().unwrap_or(0)).and_then(|p| s.setter(p).map(|_| ()));
            assert_eq!(st(got), want("st4"), "{f:?}");
            assert_eq!(st(got), want("st12"), "{f:?}");
        } else if k == "msgblock-setup" {
            let s = State::open(alg("AES"), 0);
            assert_eq!(st(set_str(&s, Prop::ChainingMode, "ChainingModeCFB", 32).map(|_| ())), want("cfb"));
        } else if let Some(v) = k.strip_prefix("msgblock-AES-") {
            let s = State::open(alg("AES"), 0);
            let s = s.with(set_str(&s, Prop::ChainingMode, "ChainingModeCFB", 32).unwrap());
            let r = s.set_dword(s.setter(Prop::MessageBlockLength).unwrap(), 4, || num(v) as u32);
            assert_eq!(st(r.map(|_| ())), want("st"), "{f:?}");
            // Each record sets on the same handle; a refusal leaves 16.
            reads(&r.map_or(s, |c| s.with(c)), &f);
        } else if k == "msgblock-size2-AES" {
            let s = State::open(alg("AES"), 0);
            assert_eq!(st(s.set_dword(Setter::MessageBlock, 2, || 1).map(|_| ())), want("st"));
        } else if let Some(v) = k.strip_prefix("effkeylen-RC2-") {
            // The run sets each value on one handle in turn: a refusal reads
            // back the last value taken.
            let s = State::open(alg("RC2"), 0);
            let r = s.set_dword(s.setter(Prop::EffectiveKeyLength).unwrap(), 4, || num(v) as u32);
            assert_eq!(st(r.map(|_| ())), want("st"), "{f:?}");
            let last = if r.is_ok() { num(v) as u32 } else { num(val(&f, "read").unwrap()) as u32 };
            reads(&s.with(Change::EffectiveKey(last)), &f);
        } else if k == "effkeylen-size8-RC2" {
            let s = State::open(alg("RC2"), 0);
            assert_eq!(st(s.set_dword(Setter::EffectiveKey, 8, || 40).map(|_| ())), want("st"));
            assert_eq!(st(s.set_dword(Setter::EffectiveKey, 2, || 40).map(|_| ())), want("size2"));
        } else if let Some(a) = k.strip_prefix("curve-no-nul-") {
            let s = State::open(alg(a), 0);
            let r = set_str(&s, Prop::ECCCurveName, "nistP384", 16);
            assert_eq!(st(r.map(|_| ())), want("st"), "{f:?}");
            reads(&r.map_or(s, |c| s.with(c)), &f);
        } else if let Some(rest) = k.strip_prefix("curve-") {
            let (a, curve) = rest.split_once('-').unwrap();
            let s = State::open(alg(a), 0);
            let r = set_str(&s, Prop::ECCCurveName, curve, 2 * (curve.len() as u32 + 1));
            assert_eq!(st(r.map(|_| ())), want("st"), "{f:?}");
            reads(&r.map_or(s, |c| s.with(c)), &f);
        } else if k == "pseudo-AES_CBC" {
            let kind = pseudo::classify(0x1A1);
            assert_eq!(pseudo::set_status(kind), Some(want("st")));
            let Kind::Pseudo(s) = kind else { panic!("0x1A1") };
            reads(&s, &f);
        } else if k == "null-handle" {
            assert_eq!(pseudo::set_status(pseudo::classify(0)), Some(want("st")));
        } else if k == "hash-mode-SHA256" {
            assert_eq!(State::open(alg("SHA256"), 0).setter(Prop::ChainingMode).err(), Some(want("st")));
        } else {
            panic!("unknown setprop {k}");
        }
    }
}

// ------------------------------------------------------------ other rules

#[test]
fn the_nist_parameters_have_the_recorded_length_and_hash() {
    for r in tables::PROPS.iter().filter(|r| r.prop == Prop::ECCParameters) {
        let tables::Value::Ecc(len, fnv) = r.value else { panic!("{r:?}") };
        let Ok(Answer::Bytes(b)) = State::open(r.alg, 0).property(Prop::ECCParameters, 0) else { panic!("{r:?}") };
        assert_eq!((b.len() as u32, curves::fnv(b)), (len, fnv), "{}", ALGS[r.alg].name);
    }
}

#[test]
fn modelled_curves_are_in_the_curve_list() {
    let tables::Value::Curves(list) = tables::row(false, alg("ECDH"), Prop::ECCCurveNameList).unwrap().value else {
        panic!("ECDH lists curves")
    };
    for c in MODELLED {
        assert!(list.contains(&c.name), "{}", c.name);
    }
    // A listed curve minwine does not model fails visibly (D576 item 2).
    let s = State::open(alg("ECDH"), 0);
    assert_eq!(set_str(&s, Prop::ECCCurveName, "numsP256t1", 22), Err(NOT_IMPLEMENTED));
    // The caller's spelling reads back.
    let s = s.with(set_str(&s, Prop::ECCCurveName, "NISTp256", 18).unwrap());
    let (_, b) = written(&s.property(Prop::ECCCurveName, 0).unwrap(), 0);
    assert_eq!(decode(Prop::ECCCurveName, &b, BASE, 0), "NISTp256 nul=8");
}

#[test]
fn hmac_reusable_opens_answer_hmac_values_and_reusable() {
    let s = State::open(alg("SHA256"), flags::HMAC | flags::REUSABLE);
    assert_eq!(s.property(Prop::ObjectLength, 0), Ok(Answer::Dword(422)));
    assert_eq!(s.property(Prop::IsKeyedHash, 0), Ok(Answer::Dword(1)));
    assert_eq!(s.property(Prop::IsReusableHash, 0), Ok(Answer::Dword(1)));
    // 0x40 and the HMAC flag on a cipher answer as a plain open.
    assert_eq!(State::open(alg("AES"), flags::HMAC).property(Prop::ObjectLength, 0), Ok(Answer::Dword(654)));
    assert_eq!(State::open(alg("SHA1"), flags::MULTI).property(Prop::IsKeyedHash, 0), Ok(Answer::Dword(0)));
}

#[test]
fn names_are_read_only_as_far_as_they_can_match() {
    let s = units("SHA256");
    let mut seen = 0;
    assert_eq!(
        open::find_algorithm(|i| {
            seen = seen.max(i);
            s.get(i).copied().unwrap_or(0)
        }),
        Ok(alg("SHA256"))
    );
    assert_eq!(seen, 6);
    // "Q..." matches no algorithm: one unit is read.
    let mut reads = 0;
    assert_eq!(
        open::find_algorithm(|_| {
            reads += 1;
            u16::from(b'Q')
        }),
        Err(NOT_FOUND)
    );
    assert_eq!(reads, 1);
}

#[test]
fn objects_with_the_algorithm_tag_and_a_valid_index_are_handles() {
    let s = State::open(alg("RNG"), 0);
    let words = [s.alg as u32, s.flags, s.mode, s.message_block, s.effective_key];
    assert_eq!(pseudo::object_state(tag::ALGORITHM, words, 0), Some(s));
    assert_eq!(pseudo::object_state(tag::HASH, words, 0), None);
    assert_eq!(pseudo::object_state(tag::ALGORITHM, [99, 0, 0, 0, 0], 0), None);
}

#[test]
fn gen_random_argument_rules() {
    use random::*;
    // NULL handle (`rng-null-*`, `rng-flag*`). Without bit 2 the handle
    // wins over unknown bits (r2 `rng-null-noflag`, r3 flag 8, D577); the
    // probe's `rng-flag8` passed 8 | 2.
    assert_eq!(check_flags(true, 2), Ok(()));
    assert_eq!(check_flags(true, 3), Ok(()));
    // r7's rng2-null-* (D589 item 8) adds 4, 0x10 and 0x40000000.
    for f in [0, 1, 4, 8, 0x10, 0x4000_0000, 0x8000_0000] {
        assert_eq!(check_flags(true, f), Err(INVALID_HANDLE), "{f:#x}");
    }
    for f in [6, 0xA, 0x8000_0002] {
        assert_eq!(check_flags(true, f), Err(INVALID_PARAMETER), "{f:#x}");
    }
    // A handle (`rng-rng-*`, `rng-pseudo-rng-preferred`).
    assert_eq!(check_flags(false, 0), Ok(()));
    assert_eq!(check_flags(false, 1), Ok(()));
    for f in [2, 4, 0x8000_0000] {
        assert_eq!(check_flags(false, f), Err(INVALID_PARAMETER), "{f:#x}");
    }
    for name in ["RNG", "FIPS186DSARNG", "DUALECRNG"] {
        assert_eq!(check_handle(&State::open(alg(name), 0)), Ok(()));
    }
    assert_eq!(check_handle(&State::open(alg("AES"), 0)), Err(INVALID_HANDLE));
    let Kind::Pseudo(sha) = pseudo::classify(0x41) else { panic!("0x41") };
    assert_eq!(check_handle(&sha), Err(INVALID_HANDLE));
    let Kind::Pseudo(rng) = pseudo::classify(0x81) else { panic!("0x81") };
    assert_eq!(check_handle(&rng), Ok(()));
    assert_eq!(check_buffer(true, 0), Err(INVALID_PARAMETER));
    assert_eq!(check_buffer(true, 16), Err(INVALID_PARAMETER));
    assert_eq!(check_buffer(false, 0), Ok(false));
    assert_eq!(check_buffer(false, 1), Ok(true));
    // Requests of at most 64 MiB (D576 item 5).
    assert_eq!(requests(0).count(), 0);
    assert_eq!(requests(1).collect::<Vec<_>>(), [(0, 1)]);
    assert_eq!(requests(MAX_REQUEST).collect::<Vec<_>>(), [(0, MAX_REQUEST)]);
    assert_eq!(requests(MAX_REQUEST + 5).collect::<Vec<_>>(), [(0, MAX_REQUEST), (MAX_REQUEST, 5)]);
    let all: u64 = requests(u32::MAX).map(|(_, n)| n as u64).sum();
    assert_eq!(all, u32::MAX as u64);
}

#[test]
fn fips_reads_only_a_nonzero_dword_as_on() {
    assert_eq!(fips::enabled(fips::REG_DWORD, &0u32.to_le_bytes()), 0);
    assert_eq!(fips::enabled(fips::REG_DWORD, &7u32.to_le_bytes()), 1);
    assert_eq!(fips::enabled(fips::REG_DWORD, &[1, 0]), 0);
    assert_eq!(fips::enabled(3, &1u32.to_le_bytes()), 0);
}

/// D574 item 3, D589 item 1: the matrix is the generator's output from probe
/// run r7 (build 26100), unchanged.
#[test]
fn the_matrix_regenerates_from_run_r7() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let out = std::process::Command::new("awk")
        .current_dir(root)
        .args(["-f", "docs/m9-cng-matrix.awk"])
        .arg("docs/m9-evidence/task35-bcrypt-r7-windows/m9_bcrypt_probe/m9_bcrypt_probe-stdout.txt")
        .output()
        .expect("awk runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.stdout == MATRIX.as_bytes(), "docs/m9-cng-matrix.tsv differs from the generator's output");
}

/// `tests/guest-progs/m9_bcrypt_object.c` replays the matrix from a verbatim
/// copy (D573 item 3): the copy stays equal to the file.
#[test]
fn the_guest_fixture_embeds_the_matrix() {
    let c = include_str!("../../../tests/guest-progs/m9_bcrypt_object.c");
    let begin = "// BEGIN docs/m9-cng-matrix.tsv\n";
    let a = c.find(begin).expect("BEGIN marker") + begin.len();
    let b = c.find("// END docs/m9-cng-matrix.tsv").expect("END marker");
    let unescape = |s: &str| {
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(ch) = it.next() {
            if ch == '\\' {
                match it.next() {
                    Some('t') => out.push('\t'),
                    Some(o) => out.push(o),
                    None => {}
                }
            } else {
                out.push(ch);
            }
        }
        out
    };
    let rows: Vec<String> = c[a..b]
        .lines()
        .filter_map(|l| l.trim().strip_prefix('"').and_then(|l| l.strip_suffix("\",")))
        .map(unescape)
        .collect();
    let want: Vec<&str> = MATRIX.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(rows.len(), want.len());
    for (got, want) in rows.iter().zip(&want) {
        assert_eq!(got, want);
    }
}

/// D737: ProcessPrng's requests cover a `SIZE_T` length in 64 MiB pieces.
#[test]
fn process_prng_requests_cover_sizes_past_4_gib() {
    use crate::random::{MAX_REQUEST, requests_sized};
    let max = u64::from(MAX_REQUEST);
    assert_eq!(requests_sized(0).count(), 0);
    assert_eq!(requests_sized(7).collect::<Vec<_>>(), [(0, 7)]);
    assert_eq!(requests_sized(max + 1).collect::<Vec<_>>(), [(0, MAX_REQUEST), (max, 1)]);
    let big = (5u64 << 32) + 3;
    let parts: Vec<_> = requests_sized(big).collect();
    assert!(parts.iter().all(|&(_, n)| n > 0 && n <= MAX_REQUEST));
    assert!(parts.windows(2).all(|w| w[0].0 + u64::from(w[0].1) == w[1].0), "contiguous");
    assert_eq!(parts.iter().map(|&(_, n)| u64::from(n)).sum::<u64>(), big);
}
