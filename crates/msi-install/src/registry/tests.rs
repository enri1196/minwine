use std::alloc::System;
use std::vec::Vec as StdVec;

use super::*;

fn utf16(s: &str) -> StdVec<u8> {
    let mut out: StdVec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
    out.extend_from_slice(&[0, 0]);
    out
}

fn multi(strings: &[&str]) -> StdVec<u8> {
    let mut out = StdVec::new();
    for s in strings {
        out.extend(utf16(s));
    }
    out.extend_from_slice(&[0, 0]);
    out
}

fn enc(v: &str) -> Value<System> {
    encode(&System, v).expect("encodes")
}

#[test]
fn plain_text_is_reg_sz() {
    let v = enc("hello");
    assert_eq!((v.ty, v.data.as_slice()), (value_type::SZ, utf16("hello").as_slice()));
    assert_eq!(enc("").data.as_slice(), &[0, 0]);
}

#[test]
fn hash_prefixes_pick_the_type() {
    let v = enc("#x0102FF");
    assert_eq!((v.ty, v.data.as_slice()), (value_type::BINARY, &[1, 2, 0xFF][..]));
    // An odd count: the first digit stands alone.
    assert_eq!(enc("#xABC").data.as_slice(), &[0x0A, 0xBC]);
    assert_eq!(encode(&System, "#xZZ").map(|_| ()), Err(BadBinary));
    let v = enc("#%%PATH%x");
    assert_eq!((v.ty, v.data.as_slice()), (value_type::EXPAND_SZ, utf16("%PATH%x").as_slice()));
    let v = enc("##literal");
    assert_eq!((v.ty, v.data.as_slice()), (value_type::SZ, utf16("#literal").as_slice()));
    let v = enc("#42");
    assert_eq!((v.ty, v.data.as_slice()), (value_type::DWORD, &42u32.to_le_bytes()[..]));
    assert_eq!(enc("#-1").data.as_slice(), &u32::MAX.to_le_bytes());
    // `#` and text that is no integer stay a string.
    let v = enc("#abc");
    assert_eq!((v.ty, v.data.as_slice()), (value_type::SZ, utf16("#abc").as_slice()));
}

#[test]
fn nuls_make_a_multi_string_and_say_how_it_combines() {
    let v = enc("one\0two\0three");
    assert_eq!((v.ty, v.combine), (value_type::MULTI_SZ, Combine::Replace));
    assert_eq!(v.data.as_slice(), multi(&["one", "two", "three"]).as_slice());
    assert_eq!(enc("\0add").combine, Combine::Append);
    assert_eq!(enc("add\0").combine, Combine::Prepend);
    assert_eq!(enc("\0both\0").combine, Combine::Replace);
}

#[test]
fn multi_strings_combine_without_duplicates() {
    let old = multi(&["a", "b", "c"]);
    let new = multi(&["b", "d"]);
    let a = &System;
    assert_eq!(combine_multi(a, &old, &new, Combine::Append).as_slice(), multi(&["a", "c", "b", "d"]).as_slice());
    assert_eq!(combine_multi(a, &old, &new, Combine::Prepend).as_slice(), multi(&["b", "d", "a", "c"]).as_slice());
    assert_eq!(combine_multi(a, &old, &new, Combine::Replace).as_slice(), new.as_slice());
    assert_eq!(remove_multi(a, &old, &new).as_slice(), multi(&["a", "c"]).as_slice());
    assert_eq!(remove_multi(a, &new, &new).as_slice(), &[0, 0]);
}

#[test]
fn raw_values_take_app_search_forms() {
    let raw = |ty, data: &[u8]| raw(&System, ty, data).map(|t| std::string::String::from_utf8(t.to_vec()).unwrap());
    assert_eq!(raw(value_type::SZ, &utf16("AMD64")).as_deref(), Some("AMD64"));
    assert_eq!(raw(value_type::SZ, &utf16("#x")).as_deref(), Some("##x"));
    assert_eq!(raw(value_type::EXPAND_SZ, &utf16("%A%")).as_deref(), Some("#%%A%"));
    assert_eq!(raw(value_type::DWORD, &10u32.to_le_bytes()).as_deref(), Some("#10"));
    assert_eq!(raw(value_type::BINARY, &[0x01, 0xAB]).as_deref(), Some("#x01ab"));
    assert_eq!(raw(value_type::MULTI_SZ, &multi(&["x", "y"])).as_deref(), Some("x[~]y[~]"));
    assert_eq!(raw(value_type::QWORD, &[0; 8]), None);
}
