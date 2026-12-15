//! The rules of "Directory Table", over the shape WiX and the Visual C++
//! runtime packages use.

extern crate std;

use std::string::String;

use super::{DefaultDir, DirectoryError, DirectoryRow, Name, check, source, target};
use crate::tests::{Mock, Text};

const ROWS: &[DirectoryRow<'static>] = &[
    DirectoryRow { key: "TARGETDIR", parent: None, default_dir: "SourceDir" },
    DirectoryRow { key: "ProgramFiles64Folder", parent: Some("TARGETDIR"), default_dir: "PFiles" },
    DirectoryRow { key: "INSTALLDIR", parent: Some("ProgramFiles64Folder"), default_dir: "TESTAPP|Test App" },
    DirectoryRow { key: "DocsDir", parent: Some("INSTALLDIR"), default_dir: "DOCS|Documents:Docs" },
    DirectoryRow { key: "Flat", parent: Some("INSTALLDIR"), default_dir: ".:Media" },
    DirectoryRow { key: "Here", parent: Some("INSTALLDIR"), default_dir: "." },
];

fn t(env: &Mock, key: &str) -> Result<String, DirectoryError> {
    let mut out = Text::default();
    target(ROWS, key, env, &mut out).map(|()| out.0)
}

fn s(env: &Mock, key: &str, short: bool) -> Result<String, DirectoryError> {
    let mut out = Text::default();
    source(ROWS, key, env, short, &mut out).map(|()| out.0)
}

#[test]
fn default_dir_names() {
    // "[targetname]:[sourcename]", each "short filename | long filename".
    let d = DefaultDir::parse("DOCS|Documents:Docs").unwrap();
    assert_eq!(d.target, Name { short: Some("DOCS"), long: "Documents" });
    assert_eq!(d.source, Name { short: None, long: "Docs" });
    assert_eq!(d.target.pick(true), "DOCS");
    assert_eq!(d.source.pick(true), "Docs");
    let d = DefaultDir::parse("PFiles").unwrap();
    assert_eq!(d.target, d.source);
    for bad in ["", "|x", "x|", ":x", "x:"] {
        assert_eq!(DefaultDir::parse(bad), None, "{bad}");
    }
}

#[test]
fn targets_build_on_the_root_drive_or_targetdir() {
    // "If the TARGETDIR property is undefined, the ROOTDRIVE property is
    // used to resolve the path."
    let env = Mock::with(&[("ROOTDRIVE", "C:\\")]);
    assert_eq!(t(&env, "TARGETDIR").unwrap(), "C:\\");
    assert_eq!(t(&env, "INSTALLDIR").unwrap(), "C:\\PFiles\\Test App\\");
    assert_eq!(t(&env, "DocsDir").unwrap(), "C:\\PFiles\\Test App\\Documents\\");
    // "If the TARGETDIR property is defined, the destination directory is
    // resolved to the property's value."
    let env = Mock::with(&[("ROOTDRIVE", "C:\\"), ("TARGETDIR", "D:\\Root")]);
    assert_eq!(t(&env, "INSTALLDIR").unwrap(), "D:\\Root\\PFiles\\Test App\\");
    assert_eq!(t(&Mock::default(), "INSTALLDIR"), Err(DirectoryError::NoRootPath));
}

#[test]
fn a_directory_property_overrides_the_target() {
    // "If the property is defined, the destination directory is resolved to
    // the property's value."
    let env =
        Mock::with(&[("ROOTDRIVE", "C:\\"), ("ProgramFiles64Folder", "C:\\Program Files\\"), ("DocsDir", "E:\\Docs")]);
    assert_eq!(t(&env, "INSTALLDIR").unwrap(), "C:\\Program Files\\Test App\\");
    assert_eq!(t(&env, "DocsDir").unwrap(), "E:\\Docs\\");
    // An empty value is undefined.
    let env = Mock::with(&[("ROOTDRIVE", "C:\\"), ("INSTALLDIR", "")]);
    assert_eq!(t(&env, "INSTALLDIR").unwrap(), "C:\\PFiles\\Test App\\");
}

#[test]
fn a_period_adds_no_subdirectory() {
    let env = Mock::with(&[("ROOTDRIVE", "C:\\")]);
    assert_eq!(t(&env, "Flat").unwrap(), "C:\\PFiles\\Test App\\");
    assert_eq!(t(&env, "Here").unwrap(), "C:\\PFiles\\Test App\\");
}

#[test]
fn short_target_names_with_shortfilenames() {
    let env = Mock::with(&[("ROOTDRIVE", "C:\\"), ("SHORTFILENAMES", "1")]);
    assert_eq!(t(&env, "DocsDir").unwrap(), "C:\\PFiles\\TESTAPP\\DOCS\\");
}

#[test]
fn sources_build_on_sourcedir_and_ignore_properties() {
    // "The source directory always takes the name specified in the
    // DefaultDir column and takes the parent directory specified in the
    // Directory_Parent column."
    let env = Mock::with(&[("SourceDir", "Z:\\media"), ("INSTALLDIR", "C:\\elsewhere\\")]);
    assert_eq!(s(&env, "TARGETDIR", false).unwrap(), "Z:\\media\\");
    assert_eq!(s(&env, "DocsDir", false).unwrap(), "Z:\\media\\PFiles\\Test App\\Docs\\");
    assert_eq!(s(&env, "DocsDir", true).unwrap(), "Z:\\media\\PFiles\\TESTAPP\\Docs\\");
    assert_eq!(s(&env, "Flat", false).unwrap(), "Z:\\media\\PFiles\\Test App\\Media\\");
    assert_eq!(s(&Mock::default(), "Flat", false), Err(DirectoryError::NoRootPath));
}

#[test]
fn unknown_keys() {
    let env = Mock::with(&[("ROOTDRIVE", "C:\\")]);
    assert_eq!(t(&env, "Nope"), Err(DirectoryError::UnknownKey));
}

#[test]
fn table_checks() {
    assert_eq!(check(ROWS), Ok(()));
    let row = |key, parent, default_dir| DirectoryRow { key, parent, default_dir };
    let root = row("TARGETDIR", None, "SourceDir");
    // A self-parent is a root.
    assert_eq!(check(&[row("TARGETDIR", Some("TARGETDIR"), "SourceDir")]), Ok(()));
    assert_eq!(check(&[root, root]), Err((DirectoryError::Duplicate, 1)));
    assert_eq!(check(&[root, row("A", Some("B"), "a")]), Err((DirectoryError::UnknownKey, 1)));
    assert_eq!(check(&[root, row("A", Some("B"), "a"), row("B", Some("A"), "b")]), Err((DirectoryError::Cycle, 1)));
    assert_eq!(check(&[root, row("A", Some("TARGETDIR"), "")]), Err((DirectoryError::BadDefaultDir, 1)));
    // "Only one root directory may be specified", keyed TARGETDIR.
    assert_eq!(check(&[row("OTHER", None, "SourceDir")]), Err((DirectoryError::Root, 0)));
    assert_eq!(check(&[]), Err((DirectoryError::Root, 0)));
    let cyclic = [root, row("A", Some("B"), "a"), row("B", Some("A"), "b")];
    let env = Mock::with(&[("ROOTDRIVE", "C:\\")]);
    let mut out = Text::default();
    assert_eq!(target(&cyclic, "A", &env, &mut out), Err(DirectoryError::Cycle));
}
