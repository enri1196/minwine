use super::*;

fn info(version: Option<&str>, language: Option<u16>) -> FileInfo {
    FileInfo { size: 1, version: version.and_then(parse), language, created: 10, modified: 10 }
}

fn new<'a>(version: Option<&str>, languages: &'a str) -> New<'a> {
    New { version: version.and_then(parse), languages }
}

#[test]
fn versions_parse_as_four_sixteen_bit_parts() {
    assert_eq!(parse("1.2.3.4"), Some(0x0001_0002_0003_0004));
    assert_eq!(parse("14.52"), Some(0x000E_0034_0000_0000));
    assert_eq!(parse("65535.0.0.1"), Some(0xFFFF_0000_0000_0001));
    for bad in ["", "1..2", "1.2.3.4.5", "65536", "a.b", "1.2.", "123456"] {
        assert_eq!(parse(bad), None, "{bad}");
    }
}

#[test]
fn reinstall_mode_defaults_to_omus() {
    let m = Mode::parse("");
    assert!(m.older && !m.equal && !m.different && !m.all && !m.missing_only);
    let m = Mode::parse("AE");
    assert!(m.all && m.equal && !m.older);
}

#[test]
fn a_missing_file_is_always_copied() {
    assert!(copies(new(None, ""), None, Mode::parse("p"), 1033));
}

#[test]
fn versioned_files_follow_the_version() {
    let omus = Mode::parse("");
    assert!(copies(new(Some("2.0"), ""), Some(info(Some("1.0"), None)), omus, 1033));
    assert!(!copies(new(Some("1.0"), ""), Some(info(Some("2.0"), None)), omus, 1033));
    // Equal versions: kept under omus, copied under e.
    assert!(!copies(new(Some("1.0"), "1033"), Some(info(Some("1.0"), Some(1033))), omus, 1033));
    assert!(copies(new(Some("1.0"), "1033"), Some(info(Some("1.0"), Some(1033))), Mode::parse("e"), 1033));
    // d: any different version.
    assert!(copies(new(Some("1.0"), ""), Some(info(Some("2.0"), None)), Mode::parse("d"), 1033));
    // a and p win over the versions.
    assert!(copies(new(Some("1.0"), ""), Some(info(Some("2.0"), None)), Mode::parse("a"), 1033));
    assert!(!copies(new(Some("2.0"), ""), Some(info(Some("1.0"), None)), Mode::parse("p"), 1033));
}

#[test]
fn equal_versions_follow_the_language() {
    let omus = Mode::parse("");
    // The new file has the product's language and the old one another.
    assert!(copies(new(Some("1.0"), "1033"), Some(info(Some("1.0"), Some(1031))), omus, 1033));
    // The old file is language neutral and the new one is not.
    assert!(copies(new(Some("1.0"), "1031"), Some(info(Some("1.0"), Some(0))), omus, 1033));
    // Both neutral: kept.
    assert!(!copies(new(Some("1.0"), ""), Some(info(Some("1.0"), Some(0))), omus, 1033));
    assert!(!copies(new(Some("1.0"), "0"), Some(info(Some("1.0"), None)), omus, 1033));
}

#[test]
fn versions_beat_unversioned_files() {
    let omus = Mode::parse("");
    assert!(copies(new(Some("1.0"), ""), Some(info(None, None)), omus, 1033));
    assert!(!copies(new(None, ""), Some(info(Some("1.0"), None)), omus, 1033));
}

#[test]
fn unversioned_files_are_kept_once_modified() {
    let omus = Mode::parse("");
    let untouched = info(None, None);
    assert!(copies(new(None, ""), Some(untouched), omus, 1033));
    let edited = FileInfo { modified: 11, ..untouched };
    assert!(!copies(new(None, ""), Some(edited), omus, 1033));
}
