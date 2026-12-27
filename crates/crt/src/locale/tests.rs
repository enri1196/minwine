extern crate std;
use super::*;
use std::string::String;
use std::vec::Vec;

fn ucrt(name: &str) -> Option<State> {
    State(0).set_ucrt(0, name.as_bytes(), &Spellings::new())
}

/// The text `setlocale` gives for `category` of `state`.
fn answer(state: State, category: i32, kept: &Spellings) -> String {
    let mut out = [0xff; 256];
    let text: Vec<u8> = match (category, state.name(category.max(1), kept)) {
        (0, _) => {
            let n = state.describe_kept(kept, &mut out);
            out[..n].to_vec()
        }
        (_, Name::Long(name)) => name.to_vec(),
        (_, Name::Kept(name)) => name.iter().map(|c| c.load(Ordering::Relaxed)).collect(),
    };
    let end = text.iter().position(|&c| c == 0).expect("a NUL");
    String::from_utf8(text[..end].to_vec()).unwrap()
}

/// Every `setlocale` that native run C11 asked of both DLLs, from "C": what it
/// gives, and for `LC_ALL` each category afterwards.
#[test]
fn setlocale_has_the_native_answers() {
    const RUN: &str = include_str!("../../../../docs/m11-evidence/typed/C11/m11_crt_state_probe-stdout.txt");
    let kept = Spellings::new();
    let mut rows = [0; 2];
    for line in RUN.lines() {
        let Some((dll, rest)) = line.split_once(" setlocale(") else { continue };
        let Some((category, rest)) = rest.split_once(", \"") else { continue };
        let Some((name, rest)) = rest.split_once("\") ") else { continue };
        let (want, rest) = rest.split_once(" errno ").unwrap();
        let category = category.parse().unwrap();
        let old = dll == "msvcrt.dll";
        let set = if old {
            State(0).set_old(category, name.as_bytes())
        } else {
            State(0).set_ucrt(category, name.as_bytes(), &kept)
        };
        let got = set.map_or("NULL".into(), |state| answer(state, category, &kept));
        assert_eq!(got, want, "{dll} {category} {name}");
        if let Some((_, all)) = rest.split_once(" all ") {
            let state = set.unwrap_or(State(0));
            let got: Vec<String> = (0..=5).map(|category| answer(state, category, &kept)).collect();
            assert_eq!(got.join(" | "), all, "{dll} {name}");
        }
        rows[usize::from(old)] += 1;
    }
    assert!(rows[0] > 100 && rows[1] > 100, "{rows:?}");
}

#[test]
fn create_sets_one_category_or_all() {
    let create = |category, name: &[u8]| create(category, name, &Spellings::new());
    assert_eq!(create(0, b"C"), Some(State(0)));
    let all = create(0, b".UTF8").unwrap();
    assert!((1..=5).all(|c| all.get(c) == Locale::Utf8));
    let numeric = create(4, b".1252").unwrap();
    assert_eq!(numeric.get(4), Locale::Ansi);
    assert!([1, 2, 3, 5].iter().all(|&c| numeric.get(c) == Locale::C));
    assert_eq!(create(2, b"en-US").map(|s| s.get(2)), Some(Locale::Ansi));
    for category in [-1, 6, 100] {
        assert_eq!(create(category, b"C"), None);
    }
    for name in [b"de-DE".as_slice(), b"French", b"c"] {
        assert_eq!(create(0, name), None);
    }
}

#[test]
fn lconv_generations_preserve_and_invalidate_thread_objects() {
    let global = LconvGeneration::initial();
    let other_dll = LconvGeneration::initial();
    let built = global.refresh_generation(0).unwrap();
    assert_eq!(global.refresh_generation(built), None);
    global.bump();
    assert!(global.refresh_generation(built).is_some());
    assert_eq!(other_dll.refresh_generation(built), None);
    let rebuilt = global.current();
    assert_eq!(global.refresh_generation(rebuilt), None);
    // Zero stays reserved even on wraparound.
    let wrapping = LconvGeneration(AtomicU32::new(u32::MAX));
    wrapping.bump();
    assert_eq!(wrapping.refresh_generation(0), Some(1));
}

/// Windows runs 42117821746 and 42215027991 (D203).
#[test]
fn ucrt_names() {
    for (name, locale, page) in [
        ("C", Locale::C, 0),
        ("", Locale::Ansi, 1252),
        (".1252", Locale::Ansi, 1252),
        ("English_United States.1252", Locale::Ansi, 1252),
        ("en-US", Locale::Ansi, 1252),
        (".UTF-8", Locale::Utf8, 65001),
        ("English_United States.utf8", Locale::Utf8, 65001),
        (".65001", Locale::Utf8, 65001),
        ("en-US.UTF-8", Locale::Utf8, 65001),
        (".OCP", Locale::Oem, 437),
    ] {
        let state = ucrt(name).unwrap();
        assert!((1..=5).all(|c| state.get(c) == locale), "{name}");
        assert_eq!(state.get(2).codepage(), page, "{name}");
    }
    for name in ["POSIX", "French", "c"] {
        assert_eq!(ucrt(name), None);
    }
}

/// What `___lc_locale_name_func` gives after each `setlocale` of native run C14's
/// `names_of_locales`.
#[test]
fn windows_names() {
    const RUN: &[u8] = include_bytes!("../../../../docs/m11-evidence/typed/C14/m11_crt_state_probe4-stdout.txt");
    let kept = Spellings::new();
    let mut rows = 0;
    for line in String::from_utf8_lossy(RUN).lines() {
        let Some((name, rest)) = line.strip_prefix('"').and_then(|line| line.split_once("\" is ")) else { continue };
        let Some((_, want)) = rest.split_once(" NULL ") else { continue };
        let state = State(0).set_ucrt(0, name.as_bytes(), &kept).unwrap();
        let text: Vec<u16> = match state.windows_name(2, &kept) {
            Some(WindowsName::Known(text)) => text.to_vec(),
            Some(WindowsName::Kept(text)) => text.iter().map(|c| c.load(Ordering::Relaxed)).collect(),
            None => panic!("{name} has a name"),
        };
        let end = text.iter().position(|&c| c == 0).expect("a NUL");
        assert_eq!(want.split_once(' ').unwrap().0, String::from_utf16(&text[..end]).unwrap(), "{name}");
        rows += 1;
    }
    assert_eq!(rows, 21);
    assert!(State(0).windows_name(1, &kept).is_none());
    // Native run C15: an underscore, and a second name of the same locale.
    let known = |state: State| match state.windows_name(2, &kept) {
        Some(WindowsName::Known(text)) => String::from_utf16_lossy(text),
        Some(WindowsName::Kept(text)) => text.iter().map(|c| c.load(Ordering::Relaxed) as u8 as char).collect(),
        None => String::new(),
    };
    let set = |state: State, name: &[u8]| state.set_ucrt(0, name, &kept).unwrap();
    assert_eq!(known(set(State(0), b"EN_us.UTF-8")), "EN-us\0");
    assert_eq!(known(set(State(0), b"en_us")), "en_us\0");
    assert_eq!(known(set(set(State(0), b".UTF-8"), b"american.utf8")), "en-US\0");
    assert_eq!(known(set(State(0), b"american.utf8")), "en\0");
    // The two names of the user's locale are one for `setlocale`.
    let both = State(0).set_ucrt(0, b"", &kept).unwrap().set_ucrt(5, b"english", &kept).unwrap();
    assert!(both.has_one_name());
    assert_eq!(answer(both, 0, &kept), "English_United States.1252");
}

/// Run 51923981536's rows of msvcrt's `setlocale` (D1402).
#[test]
fn msvcrt_names() {
    let us = State(0).set(0, Locale::Ansi);
    for name in
        [&b""[..], b"English_United States.1252", b"English_United States", b"english", b"USA", b".1252", b".ACP"]
    {
        assert_eq!(State(0).set_old(0, name), Some(us), "{name:?}");
    }
    for name in [&b"en-US"[..], b"en_US", b"en-US.1252", b".65001", b".UTF-8", b"nowhere"] {
        assert_eq!(State(0).set_old(0, name), None, "{name:?}");
    }
    let mixed = b"LC_COLLATE=C;LC_CTYPE=English_United States.1252;LC_MONETARY=C;LC_NUMERIC=C;LC_TIME=C";
    assert_eq!(us.set_old(0, mixed), Some(State(0).set(2, Locale::Ansi)));
    for name in [&b"LC_ALL=C"[..], b"=C", b"LC_CTYPE=nowhere"] {
        assert_eq!(State(0).set_old(0, name), None, "{name:?}");
    }
}

/// A name is given back as it was written, the same one from one place, and
/// when there is no more room as the long one.
#[test]
fn names_are_kept_as_written() {
    let kept = Spellings::new();
    let place = |state: State| match state.name(2, &kept) {
        Name::Kept(text) => Some(text.as_ptr()),
        Name::Long(_) => None,
    };
    let of = |capitals: usize| -> String {
        let letters = "en-us.utf-8".chars().enumerate();
        letters.map(|(i, c)| if capitals >> i & 1 != 0 { c.to_ascii_uppercase() } else { c }).collect()
    };
    // Bits 0, 1, 3 and 4 are letters.
    let names: Vec<String> = (0..32).filter(|n| n & 4 == 0).chain(64..96).map(of).collect();
    let mut long = 0;
    for name in &names {
        let state = State(0).set_ucrt(2, name.as_bytes(), &kept).unwrap();
        assert_eq!(state.get(2), Locale::Utf8);
        let again = State(0).set_ucrt(2, name.as_bytes(), &kept).unwrap();
        assert_eq!(state, again);
        match place(state) {
            Some(at) => {
                assert_eq!(answer(state, 2, &kept), *name);
                assert_eq!(place(again), Some(at));
            }
            None => {
                assert_eq!(answer(state, 2, &kept), "English_United States.utf8");
                long += 1;
            }
        }
    }
    assert!(long > 0 && names.len() - long >= Spellings::MOST);
}

#[test]
fn independent_categories() {
    let state = State(0).set(4, Locale::Ansi);
    assert_eq!(state.get(2), Locale::C);
    assert_eq!(conventions(state, false).0, [1, 2, 3, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(conventions(state, false).1, [127; 8]);
    assert_eq!(conventions(State(0), true).1, [255; 8]);
    assert_eq!(conventions(State(0).set(0, Locale::Utf8), false).1, [2, 2, 1, 0, 1, 0, 3, 0]);
    let mut buf = [0; 256];
    let n = state.describe(&mut buf);
    assert_eq!(&buf[..n], b"LC_COLLATE=C;LC_CTYPE=C;LC_MONETARY=C;LC_NUMERIC=English_United States.1252;LC_TIME=C\0");
}
