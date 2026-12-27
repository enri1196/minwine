//! Host tests: every expected value is one the native probe runs printed
//! (`docs/m9-evidence/task21-com-probe-r{2,3,5}-windows/`).

extern crate std;

use std::string::String;
use std::vec::Vec;

use crate::apartment::{Caller, Model, Place, place};
use crate::guid::{self, Clsid};
use crate::hr;
use crate::objref::{self, Form, FreeData, ObjRef};
use crate::variant::{self, EN_US, Val, convert, vt};
use crate::wait::{self, Check};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn at(s: &[u16]) -> impl Fn(usize) -> u16 + '_ {
    move |i| s.get(i).copied().unwrap_or(0)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| std::format!("{x:02x}")).collect()
}

const PROBE: &str = "{6D770000-0000-4D77-8000-000000000001}";
const PROBE_BYTES: &str = "0000776d0000774d8000000000000001";

/// `CLSIDFromString` on `s` over a GUID of 0xAA bytes, as the probe did.
fn clsid(s: &str) -> (Clsid, String) {
    let u = w(s);
    let mut g = [0xAAu8; 16];
    let r = guid::clsid_from_string(at(&u), &mut g);
    (r, hex(&g))
}

fn iid(s: &str) -> (u32, String) {
    let u = w(s);
    let mut g = [0xAAu8; 16];
    let r = guid::iid_from_string(at(&u), u.len(), &mut g);
    (r, hex(&g))
}

#[test]
fn guid_text_round_trips_in_upper_case() {
    let mut g = [0u8; 16];
    assert!(guid::parse_braced(at(&w(PROBE)), &mut g));
    assert_eq!(hex(&g), PROBE_BYTES);
    let t = guid::format(&g);
    assert_eq!(String::from_utf16_lossy(&t[..38]), PROBE);
    assert_eq!(t[38], 0);
    let s = String::from_utf16_lossy(&guid::format(&guid::IID_ISTREAM)[..38]);
    assert_eq!(s, "{0000000C-0000-0000-C000-000000000046}");
}

#[test]
fn clsid_from_string_writes_what_it_parsed_before_the_bad_character() {
    // Run r2, guid family: each malformed form and what was written.
    assert_eq!(clsid(PROBE), (Clsid::Parsed, PROBE_BYTES.into()));
    assert_eq!(clsid(&PROBE.to_lowercase()), (Clsid::Parsed, PROBE_BYTES.into()));
    assert_eq!(clsid("{6D770000-0000-4D77-8000-000000000001"), (Clsid::Bad, PROBE_BYTES.into()));
    assert_eq!(clsid("{6D770000-0000-4D77-8000-000000000001}x"), (Clsid::Bad, PROBE_BYTES.into()));
    assert_eq!(clsid("{6D770000-0000-4D77-8000-000000000001} "), (Clsid::Bad, PROBE_BYTES.into()));
    assert_eq!(
        clsid("{6D770000-0000-4D77-8000-00000000000 1}"),
        (Clsid::Bad, "0000776d0000774d80000000000000aa".into())
    );
    assert_eq!(
        clsid("{6D770000-0000-4D77-8000-00000000000G}"),
        (Clsid::Bad, "0000776d0000774d80000000000000aa".into())
    );
    assert_eq!(
        clsid("{GD770000-0000-4D77-8000-000000000001}"),
        (Clsid::Bad, "00000000aaaaaaaaaaaaaaaaaaaaaaaa".into())
    );
    assert_eq!(clsid("{6D770000-0000-4D77-8000-00000000001}"), (Clsid::Bad, "0000776d0000774d80000000000000aa".into()));
    assert_eq!(
        clsid("{6D770000-0000-4D77-8000-0000000000001}"),
        (Clsid::Bad, "0000776d0000774d8000000000000000".into())
    );
    assert_eq!(clsid("{6D77000000004D778000000000000001}"), (Clsid::Bad, "0000776daaaaaaaaaaaaaaaaaaaaaaaa".into()));
    assert_eq!(
        clsid("{6D7700000-000-4D77-8000-000000000001}"),
        (Clsid::Bad, "0000776daaaaaaaaaaaaaaaaaaaaaaaa".into())
    );
    assert_eq!(
        clsid("{+D770000-0000-4D77-8000-000000000001}"),
        (Clsid::Bad, "00000000aaaaaaaaaaaaaaaaaaaaaaaa".into())
    );
    assert_eq!(clsid("{"), (Clsid::Bad, "00000000aaaaaaaaaaaaaaaaaaaaaaaa".into()));
    assert_eq!(clsid("{00000000-0000-0000-0000-000000000000}"), (Clsid::Parsed, "0".repeat(32)));
    // Not braced: a ProgID for the caller to look up; empty: untouched.
    assert_eq!(clsid("6D770000-0000-4D77-8000-000000000001").0, Clsid::ProgId);
    assert_eq!(clsid(" {6D770000-0000-4D77-8000-000000000001}").0, Clsid::ProgId);
    assert_eq!(clsid("(6D770000-0000-4D77-8000-000000000001)").0, Clsid::ProgId);
    assert_eq!(clsid(""), (Clsid::Empty, "aa".repeat(16)));
}

#[test]
fn iid_from_string_checks_the_length_first() {
    assert_eq!(iid(PROBE), (hr::S_OK, PROBE_BYTES.into()));
    // Not 38 units: E_INVALIDARG, nothing written (run r2).
    for s in
        ["6D770000-0000-4D77-8000-000000000001", "{6D770000-0000-4D77-8000-000000000001}x", "", "Minwine.ComProbe.1"]
    {
        assert_eq!(iid(s), (hr::E_INVALIDARG, "aa".repeat(16)), "{s}");
    }
    // 38 units, malformed: CO_E_IIDSTRING with the partial writes.
    assert_eq!(
        iid("{6D770000-0000-4D77-8000-00000000000G}"),
        (hr::CO_E_IIDSTRING, "0000776d0000774d80000000000000aa".into())
    );
    assert_eq!(
        iid("{GD770000-0000-4D77-8000-000000000001}"),
        (hr::CO_E_IIDSTRING, "00000000aaaaaaaaaaaaaaaaaaaaaaaa".into())
    );
    assert_eq!(iid("(6D770000-0000-4D77-8000-000000000001)"), (hr::CO_E_IIDSTRING, "aa".repeat(16)));
}

#[test]
fn objref_has_windows_shape_and_refuses_other_data() {
    let (flags, refs) = ObjRef::for_flags(objref::MSHLFLAGS_NORMAL);
    let r = ObjRef { iid: guid::IID_IUNKNOWN, flags, refs, oxid: 7, oid: 9, ipid: [3; 16] };
    let b = r.encode();
    // Run r3: signature, flags, IID, STDOBJREF flags and references.
    assert_eq!(hex(&b[..32]), "4d454f57010000000000000000000000c0000000000000460000000005000000");
    assert_eq!(b.len(), 68);
    // The rest of STDOBJREF (OXID at 32, OID at 40, IPID at 48), then an
    // empty DUALSTRINGARRAY at 64 (MS-DCOM 2.2.18.4).
    assert_eq!(hex(&b[32..48]), "07000000000000000900000000000000");
    assert_eq!(hex(&b[48..68]), "0303030303030303030303030303030300000000");
    assert_eq!(ObjRef::decode(&b), Some(r));
    assert_eq!(ObjRef::for_flags(objref::MSHLFLAGS_TABLESTRONG), (0, 0));
    assert_eq!(ObjRef::for_flags(objref::MSHLFLAGS_TABLEWEAK), (objref::SORF_TABLEWEAK, 0));
    assert_eq!(ObjRef::for_flags(objref::MSHLFLAGS_NOPING), (objref::SORF_NOPING, 5));
    let mut bad = b;
    bad[0] = b'X';
    assert_eq!(ObjRef::decode(&bad), None);
    assert_eq!(ObjRef::decode(&[0x67; 68]), None);
    let head = |b: &[u8]| *b.first_chunk::<{ objref::HEAD }>().unwrap();
    assert_eq!(objref::form(&head(&b)), Some(Form::Standard));
    assert_eq!(objref::form(&head(&bad)), None);
    // The free-threaded marshaler's custom form (native run D2, 52150303458):
    // 76 bytes, cbExtension 0 at 40, 28 at 44, then the MSHLFLAGS, the
    // address in 8 bytes and the process's GUID.
    let free = FreeData { flags: 0, object: 0x1122_3344_5566_7788, secret: [5; 16] };
    let c = free.encode_custom(&guid::IID_IUNKNOWN);
    assert_eq!(c.len(), 76);
    assert_eq!(hex(&c[..24]), "4d454f57040000000000000000000000c000000000000046");
    assert_eq!(hex(&c[24..40]), "3a03000000000000c000000000000046");
    assert_eq!(hex(&c[40..60]), "000000001c000000000000008877665544332211");
    assert_eq!(c[60..], [5; 16]);
    assert_eq!(objref::form(&head(&c)), Some(Form::Custom));
    assert_eq!(objref::custom_class(c.first_chunk().unwrap()), Some((guid::CLSID_FREEMARSHALER, 28)));
    assert_eq!(objref::custom_class(b.first_chunk().unwrap()), None);
    assert_eq!(FreeData::decode(c.last_chunk().unwrap()), Some(free));
    assert_eq!(free.encode()[..], c[48..]);
    let holds = |flags| {
        let data = FreeData { flags, ..free };
        (data.is_table(), data.has_reference())
    };
    assert_eq!(holds(objref::MSHLFLAGS_NOPING), (false, true));
    assert_eq!(holds(objref::MSHLFLAGS_TABLESTRONG), (true, true));
    assert_eq!(holds(objref::MSHLFLAGS_TABLEWEAK), (true, false));
    assert!(objref::context_known(3) && !objref::context_known(0x77));
    assert!(objref::flags_known(0) && !objref::flags_known(0x100) && !objref::flags_known(3));
}

#[test]
fn threading_models_place_objects_as_run_r3_did() {
    let sta = Caller::Sta { main: true };
    let sta2 = Caller::Sta { main: false };
    assert_eq!(place(sta, Model::Apartment), Place::Here);
    assert_eq!(place(sta, Model::Free), Place::Mta);
    assert_eq!(place(sta, Model::Both), Place::Here);
    assert_eq!(place(sta, Model::Neutral), Place::Neutral);
    assert_eq!(place(sta, Model::Single), Place::Here);
    assert_eq!(place(sta2, Model::Single), Place::MainSta);
    assert_eq!(place(Caller::Mta, Model::Apartment), Place::HostSta);
    assert_eq!(place(Caller::Mta, Model::Free), Place::Here);
    assert_eq!(place(Caller::Mta, Model::Both), Place::Here);
    assert_eq!(place(Caller::Mta, Model::Single), Place::MainSta);
    assert_eq!(Model::from_text(w("apartment").into_iter()), Model::Apartment);
    assert_eq!(Model::from_text(w("BOTH").into_iter()), Model::Both);
    assert_eq!(Model::from_text(w("Freely").into_iter()), Model::Single);
    assert_eq!(Model::from_code(4), Model::Neutral);
}

#[test]
fn cowait_arguments_and_results() {
    assert_eq!(wait::check_handles(0, 1, false, true), Check::NoIndex);
    assert_eq!(wait::check_handles(0, 0, false, false), Check::Fail(hr::RPC_E_NO_SYNC));
    assert_eq!(wait::check_handles(0, 1, true, false), Check::Fail(hr::E_INVALIDARG));
    assert_eq!(wait::check_handles(0x8000_0000, 1, false, false), Check::Fail(hr::E_INVALIDARG));
    assert_eq!(
        wait::check_handles(wait::COWAIT_DISPATCH_WINDOW_MESSAGES, 1, false, false),
        Check::Untouched(hr::CO_E_NOT_SUPPORTED)
    );
    assert_eq!(wait::check_handles(wait::COWAIT_ALERTABLE, 1, false, false), Check::Wait(wait::COWAIT_ALERTABLE));
    assert_eq!(wait::check_objects(0x100, 1), Check::Fail(hr::E_INVALIDARG));
    assert_eq!(wait::check_objects(0, 64), Check::Fail(hr::E_INVALIDARG));
    assert_eq!(wait::check_objects(0, 0), Check::Fail(hr::RPC_E_NO_SYNC));
    assert_eq!(wait::check_objects(wait::CWMO_DISPATCH_WINDOW_MESSAGES, 1), Check::Fail(hr::CO_E_NOT_SUPPORTED));
    assert_eq!(wait::check_objects(wait::CWMO_DISPATCH_CALLS, 1), Check::Wait(wait::COWAIT_DISPATCH_CALLS));
    let both = wait::COWAIT_DISPATCH_CALLS | wait::COWAIT_DISPATCH_WINDOW_MESSAGES;
    assert_eq!(wait::check_handles(both, 1, false, false), Check::Wait(both));
    assert_eq!(
        wait::check_objects(wait::CWMO_DISPATCH_CALLS | wait::CWMO_DISPATCH_WINDOW_MESSAGES, 1),
        Check::Wait(both)
    );
    assert_eq!(wait::outside_sta(1, 0), (hr::S_OK, 1));
    assert_eq!(wait::outside_sta(258, 0), (hr::RPC_S_CALLPENDING, 258));
    assert_eq!(wait::outside_sta(0xC0, 0), (hr::S_OK, 0xC0));
    assert_eq!(wait::outside_sta(u32::MAX, 6), (hr::E_HANDLE, u32::MAX));
    assert_eq!(wait::outside_sta(u32::MAX, 87), (hr::E_INVALIDARG, u32::MAX));
    assert_eq!(wait::in_sta(258), (hr::RPC_S_CALLPENDING, None));
    assert_eq!(wait::in_sta(u32::MAX), (hr::RPC_S_CALLPENDING, None));
    assert_eq!(wait::in_sta(0xC0), (hr::S_OK, Some(0xC0)));
}

fn cv(v: Val, to: u16) -> Result<String, u32> {
    convert(v, to).map(|r| hex(&r.bytes()))
}

#[test]
fn variant_scalar_conversions_follow_run_r5() {
    use Val::*;
    let i2 = Int(-5, vt::I2);
    assert_eq!(cv(i2, vt::I4), Ok("fbffffff00000000".into()));
    assert_eq!(cv(i2, vt::I8), Ok("fbffffffffffffff".into()));
    assert_eq!(cv(i2, vt::UI1), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(i2, vt::UI4), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(i2, vt::R4), Ok("0000a0c000000000".into()));
    assert_eq!(cv(i2, vt::CY), Ok("b03cffffffffffff".into()));
    assert_eq!(cv(i2, vt::BOOL), Ok("ffff000000000000".into()));
    assert_eq!(cv(i2, vt::ERROR), Err(hr::DISP_E_TYPEMISMATCH));
    assert_eq!(convert(i2, vt::EMPTY), Ok(Empty));
    assert_eq!(convert(i2, vt::NULL), Ok(Null));
    let i4 = Int(70000, vt::I4);
    assert_eq!(cv(i4, vt::I2), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(i4, vt::CY), Ok("0027b92900000000".into()));
    // I4 and UI4 reinterpret.
    assert_eq!(cv(Int(-1, vt::I4), vt::UI4), Ok("ffffffff00000000".into()));
    assert_eq!(cv(Int(0xFFFF_FFFF, vt::UI4), vt::I4), Ok("ffffffff00000000".into()));
    assert_eq!(cv(Int(0xFFFF_FFFF, vt::UI4), vt::I2), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(Int(0xFFFF_FFFF, vt::UI4), vt::DATE), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(Int(0xFFFF_FFFF, vt::UI4), vt::CY), Ok("f0d8ffff0f270000".into()));
    assert_eq!(cv(Int(1 << 40, vt::I8), vt::DATE), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(Int(1 << 40, vt::I8), vt::CY), Ok("0000000000102700".into()));
    // Round half to even.
    assert_eq!(cv(R8(2.5), vt::I4), Ok("0200000000000000".into()));
    assert_eq!(cv(R8(3.5), vt::I4), Ok("0400000000000000".into()));
    assert_eq!(cv(R8(-2.5), vt::I2), Ok("feff000000000000".into()));
    assert_eq!(cv(R8(-2.5), vt::UI1), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(R4(1.5), vt::I2), Ok("0200000000000000".into()));
    assert_eq!(cv(R8(1e20), vt::I8), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(R8(1e20), vt::CY), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(R8(1e20), vt::DATE), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(cv(R8(1e20), vt::R4), Ok("ec78ad6000000000".into()));
    assert_eq!(cv(R8(0.1), vt::CY), Ok("e803000000000000".into()));
    assert_eq!(cv(R8(2.5), vt::CY), Ok("a861000000000000".into()));
    // TRUE.
    assert_eq!(cv(Bool(-1), vt::UI1), Ok("ff00000000000000".into()));
    assert_eq!(cv(Bool(-1), vt::UI4), Ok("ffffffff00000000".into()));
    assert_eq!(cv(Bool(-1), vt::R8), Ok("000000000000f0bf".into()));
    assert_eq!(cv(Bool(-1), vt::CY), Ok("f0d8ffffffffffff".into()));
    // Currency.
    assert_eq!(cv(Cy(12345), vt::I2), Ok("0100000000000000".into()));
    assert_eq!(cv(Cy(12345), vt::R8), Ok("8d976e1283c0f33f".into()));
    // Empty, null, error.
    assert_eq!(cv(Empty, vt::R8), Ok("0000000000000000".into()));
    assert_eq!(cv(Empty, vt::ERROR), Err(hr::DISP_E_TYPEMISMATCH));
    assert_eq!(cv(Null, vt::I4), Err(hr::DISP_E_TYPEMISMATCH));
    assert_eq!(convert(Null, vt::EMPTY), Err(hr::DISP_E_TYPEMISMATCH));
    assert_eq!(convert(Null, vt::NULL), Ok(Null));
    assert_eq!(convert(Error(0x8000_4005), vt::ERROR), Ok(Error(0x8000_4005)));
    assert_eq!(convert(Error(0x8000_4005), vt::NULL), Err(hr::DISP_E_TYPEMISMATCH));
    assert_eq!(convert(Date(1.5), vt::ERROR), Err(hr::DISP_E_TYPEMISMATCH));
    assert_eq!(cv(Date(1.5), vt::BOOL), Ok("ffff000000000000".into()));
    assert_eq!(cv(Int(1, vt::I4), 0x7F), Err(hr::DISP_E_BADVARTYPE));
}

#[test]
fn words_for_booleans_follow_run_r5() {
    assert_eq!(variant::parse_bool(&w("True")), Some(true));
    assert_eq!(variant::parse_bool(&w("#TRUE#")), Some(true));
    assert_eq!(variant::parse_bool(&w("#true#")), None);
    assert_eq!(variant::parse_bool(&w(" false ")), Some(false));
    assert_eq!(variant::parse_bool(&w("12")), None);
}

fn fmt(v: Val) -> String {
    String::from_utf16_lossy(variant::format(v, EN_US, false).unwrap().as_slice())
}

#[test]
fn number_text_out_follows_run_r5() {
    use Val::*;
    assert_eq!(fmt(Int(-5, vt::I2)), "-5");
    assert_eq!(fmt(Int(4_294_967_295, vt::UI4)), "4294967295");
    assert_eq!(fmt(Int(1 << 40, vt::I8)), "1099511627776");
    assert_eq!(fmt(R8(2.5)), "2.5");
    assert_eq!(fmt(R8(-2.5)), "-2.5");
    assert_eq!(fmt(R8(1e20)), "1E+20");
    assert_eq!(fmt(R8(0.1)), "0.1");
    assert_eq!(fmt(R8(0.0)), "0");
    assert_eq!(fmt(R8(1234.0)), "1234");
    // Not in the run: the plain form of [MS-VBAL] 5.5.1.2.4.
    assert_eq!(fmt(R8(1e-5)), "0.00001");
    assert_eq!(fmt(R8(1.5e-14)), "0.000000000000015");
    assert_eq!(fmt(R8(1.5e-15)), "1.5E-15");
    assert_eq!(fmt(R4(1e-6)), "0.000001");
    assert_eq!(fmt(R4(1e-7)), "1E-07");
    assert_eq!(fmt(R8(f64::INFINITY)), "1.#INF");
    assert_eq!(fmt(R8(f64::NAN)), "-1.#IND");
    assert_eq!(fmt(R8(1.0 / 3.0)), "0.333333333333333");
    assert_eq!(fmt(R4(1.5)), "1.5");
    assert_eq!(fmt(R4(0.1)), "0.1");
    assert_eq!(fmt(Cy(12345)), "1.2345");
    assert_eq!(fmt(Cy(-25000)), "-2.5");
    assert_eq!(fmt(Cy(-5000)), "-0.5");
    let dec = |neg, scale, mant| fmt(Dec(crate::decimal::Dec { neg, scale, mant }));
    assert_eq!(dec(true, 4, 25000), "-2.5");
    assert_eq!(dec(true, 28, 0), "0");
    assert_eq!(dec(false, 28, 1), "0.0000000000000000000000000001");
    assert_eq!(dec(true, 0, crate::decimal::MAX), "-79228162514264337593543950335");
    assert_eq!(fmt(Cy(i64::MIN)), "-922337203685477.5808");
    assert_eq!(fmt(Bool(-1)), "-1");
    assert_eq!(fmt(Bool(0)), "0");
    assert_eq!(fmt(Empty), "");
    let alpha = variant::format(Bool(-1), EN_US, true).unwrap();
    assert_eq!(String::from_utf16_lossy(alpha.as_slice()), "True");
    assert!(variant::format(Date(1.5), EN_US, false).is_none());
    let de = variant::Locale { decimal: u16::from(b',') };
    assert_eq!(String::from_utf16_lossy(variant::format(R8(2.5), de, false).unwrap().as_slice()), "2,5");
}

#[test]
fn date_parts_split_days_and_time() {
    // Run r5: 1.5 is 12/31/1899 12:00:00 PM.
    let p = variant::date_parts(1.5).unwrap();
    assert_eq!((p.year, p.month, p.day, p.hour, p.minute, p.second), (1899, 12, 31, 12, 0, 0));
    assert!(p.has_date && p.has_time);
    let z = variant::date_parts(0.25).unwrap();
    assert_eq!((z.year, z.month, z.day, z.hour, z.has_date), (1899, 12, 30, 6, false));
    let d = variant::date_parts(45_000.0).unwrap();
    assert_eq!((d.year, d.month, d.day, d.has_time), (2023, 3, 15, false));
    assert_eq!(d.day_of_week, 3); // a Wednesday
    let n = variant::date_parts(-1.5).unwrap();
    assert_eq!((n.year, n.month, n.day, n.hour), (1899, 12, 29, 12));
    // The last half second of a day is the next day, before 1899 too.
    let e = variant::date_parts(-1.999_999).unwrap();
    assert_eq!((e.year, e.month, e.day, e.hour, e.has_date), (1899, 12, 30, 0, false));
    let e = variant::date_parts(1.999_999).unwrap();
    assert_eq!((e.year, e.month, e.day, e.hour), (1900, 1, 1, 0));
    assert!(variant::date_parts(2_958_465.999_999).is_some_and(|p| p.second == 59));
    assert!(variant::date_parts(3e6).is_none());
    assert!(variant::date_parts(f64::NAN).is_none());
}

#[test]
fn variant_types_known_to_clear() {
    for t in [vt::EMPTY, vt::I4, vt::BSTR, vt::UNKNOWN, vt::I4 | vt::BYREF, vt::I4 | vt::ARRAY, vt::RECORD] {
        assert!(variant::known(t), "{t:#x}");
    }
    for t in [0x7F, 0xFFFF, vt::EMPTY | vt::BYREF, vt::EMPTY | vt::ARRAY, 15, 0x8000 | vt::I4] {
        assert!(!variant::known(t), "{t:#x}");
    }
}

#[test]
fn bstr_blocks_refuse_what_windows_refuses() {
    use crate::bstr::block_size;
    // Run r5: 0x7FFFFFF0 units fit, 0x7FFFFFFF do not; 0xFFFFFFF0 bytes
    // do not, 0x80000000 do.
    assert!(block_size(2 * 0x7FFF_FFF0).is_some());
    assert!(block_size(2 * 0x7FFF_FFFF).is_none());
    assert!(block_size(0xFFFF_FFF0).is_none());
    assert!(block_size(0xFFFF_FFFF).is_none());
    assert!(block_size(0x8000_0000).is_some());
    assert_eq!(block_size(10), Some(20));
    assert_eq!(block_size(0), Some(10));
}
