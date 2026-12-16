use super::*;

fn row(key: &str, parent: Option<&str>, default_dir: &str) -> DirectoryRow {
    DirectoryRow { key: key.into(), parent: parent.map(Into::into), default_dir: default_dir.into() }
}

fn v(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| p.to_string()).collect()
}

fn none(_: &str) -> Option<String> {
    None
}

/// A typical tree: TARGETDIR, a standard folder, a vendor and product
/// folder with short and long names, a `.` directory and a source name.
fn tree() -> Vec<DirectoryRow> {
    vec![
        // Children before their parents: the order must not matter.
        row("INSTALLDIR", Some("VendorDir"), "PRODUC~1|Product App:Src"),
        row("SameDir", Some("INSTALLDIR"), "."),
        row("VendorDir", Some("ProgramFiles64Folder"), "VENDOR~1|Vendor Name"),
        row("ProgramFiles64Folder", Some("TARGETDIR"), "PFiles"),
        row("TARGETDIR", None, "SourceDir"),
    ]
}

#[test]
fn names_parse_as_short_long_pairs() {
    assert_eq!(Name::parse("long"), Some(Name { short: None, long: "long".into() }));
    assert_eq!(Name::parse("S|Long"), Some(Name { short: Some("S".into()), long: "Long".into() }));
    assert_eq!(Name::parse(""), None);
    assert_eq!(Name::parse("S|"), None);
    assert_eq!(Name::parse("|Long"), None);
    let pair = Name::parse("S|Long").unwrap();
    assert_eq!((pair.pick(true), pair.pick(false)), ("S", "Long"));
    assert_eq!(Name::parse("Only").unwrap().pick(true), "Only");
}

#[test]
fn default_dir_without_a_source_part_uses_the_target_for_both() {
    let d = DefaultDir::parse("T|Target").unwrap();
    assert_eq!(d.target, d.source);
    let d = DefaultDir::parse("T|Target:S|Source").unwrap();
    assert_eq!((d.target.long.as_str(), d.source.long.as_str()), ("Target", "Source"));
    assert_eq!(DefaultDir::parse(":Source"), None);
    assert_eq!(DefaultDir::parse("Target:"), None);
}

#[test]
fn without_properties_the_root_name_starts_the_target_path() {
    let dirs = resolve(&tree(), &none, false).unwrap();
    assert_eq!(dirs["TARGETDIR"].target, v(&["SourceDir"]));
    assert_eq!(dirs["INSTALLDIR"].target, v(&["SourceDir", "PFiles", "Vendor Name", "Product App"]));
    // The source path uses the source part, relative to the package.
    assert_eq!(dirs["INSTALLDIR"].source, v(&["PFiles", "Vendor Name", "Src"]));
    assert_eq!(dirs["TARGETDIR"].source, Vec::<String>::new());
}

#[test]
fn a_dot_directory_is_its_parent() {
    let dirs = resolve(&tree(), &none, false).unwrap();
    assert_eq!(dirs["SameDir"], dirs["INSTALLDIR"]);
}

#[test]
fn short_names_pick_the_short_source_names_only() {
    let dirs = resolve(&tree(), &none, true).unwrap();
    assert_eq!(dirs["INSTALLDIR"].source, v(&["PFiles", "VENDOR~1", "Src"]));
    assert_eq!(dirs["INSTALLDIR"].target, v(&["SourceDir", "PFiles", "Vendor Name", "Product App"]));
}

#[test]
fn a_directory_property_replaces_the_path_and_children_build_on_it() {
    let property = |key: &str| match key {
        "TARGETDIR" => Some("C:\\".to_string()),
        "ProgramFiles64Folder" => Some("C:\\Program Files\\".to_string()),
        _ => None,
    };
    let dirs = resolve(&tree(), &property, false).unwrap();
    assert_eq!(dirs["TARGETDIR"].target, v(&["C:"]));
    assert_eq!(dirs["INSTALLDIR"].target, v(&["C:", "Program Files", "Vendor Name", "Product App"]));
    // The source tree keeps the package's names.
    assert_eq!(dirs["INSTALLDIR"].source, v(&["PFiles", "Vendor Name", "Src"]));
}

#[test]
fn a_root_may_name_itself_as_its_parent() {
    let dirs =
        resolve(&[row("TARGETDIR", Some("TARGETDIR"), "SourceDir"), row("A", Some("TARGETDIR"), "a")], &none, false)
            .unwrap();
    assert_eq!(dirs["A"].target, v(&["SourceDir", "a"]));
}

#[test]
fn malformed_tables_are_errors() {
    let err = |rows: &[DirectoryRow]| match resolve(rows, &none, false) {
        Err(MsiError::Directory { key, reason }) => (key, reason),
        other => panic!("expected a directory error, got {other:?}"),
    };
    assert_eq!(err(&[row("A", Some("B"), "a"), row("B", Some("A"), "b")]).1, "its parents form a cycle");
    assert_eq!(err(&[row("A", Some("Missing"), "a")]), ("Missing".into(), "its parent is not in the table"));
    assert_eq!(err(&[row("A", None, "")]), ("A".into(), "an empty DefaultDir name"));
    assert_eq!(err(&[row("A", None, "a"), row("A", None, "b")]), ("A".into(), "the key appears twice"));
}
