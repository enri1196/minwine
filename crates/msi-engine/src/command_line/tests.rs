//! The examples of "Command-Line Options".

extern crate std;

use std::string::String;
use std::vec::Vec;

use super::{Argument, Unterminated, arguments, write_name};
use crate::tests::Text;

fn split(line: &str) -> Result<Vec<&str>, Unterminated> {
    arguments(line).map(|a| a.map(|a| a.raw)).collect()
}

fn unquote(a: Argument<'_>) -> String {
    let mut t = Text::default();
    a.value().write(&mut t);
    t.0
}

fn property(raw: &str) -> Option<(String, String)> {
    let (name, value) = Argument { raw }.property()?;
    let (mut n, mut v) = (Text::default(), Text::default());
    write_name(name, &mut n);
    value.write(&mut v);
    Some((n.0, v.0))
}

#[test]
fn arguments_split_at_blanks_outside_quotes() {
    assert_eq!(
        split("msiexec /i A:\\Example.msi PROPERTY=VALUE").unwrap(),
        ["msiexec", "/i", "A:\\Example.msi", "PROPERTY=VALUE"]
    );
    assert_eq!(split("  /i\t\"C:\\My Files\\x.msi\"  /qn ").unwrap(), ["/i", "\"C:\\My Files\\x.msi\"", "/qn"]);
    assert_eq!(split("PROPERTY=\"Embedded White Space\" /qn").unwrap(), ["PROPERTY=\"Embedded White Space\"", "/qn"]);
    assert_eq!(split("").unwrap(), Vec::<&str>::new());
    assert_eq!(split("A=\"open"), Err(Unterminated));
}

#[test]
fn values_lose_their_quoting() {
    // msiexec /i A:\Example.msi PROPERTY="Embedded White Space"
    assert_eq!(property("PROPERTY=\"Embedded White Space\""), Some(("PROPERTY".into(), "Embedded White Space".into())));
    // PROPERTY="" clears the property.
    assert_eq!(property("PROPERTY=\"\""), Some(("PROPERTY".into(), String::new())));
    assert_eq!(property("PROPERTY="), Some(("PROPERTY".into(), String::new())));
    // PROPERTY="Embedded ""Quotes"" White Space"
    assert_eq!(
        property("PROPERTY=\"Embedded \"\"Quotes\"\" White Space\"").unwrap().1,
        "Embedded \"Quotes\" White Space"
    );
    // COMPANYNAME="Acme ""Widgets"" and ""Gizmos."""
    let line =
        "msiexec /i testdb.msi INSTALLLEVEL=3 /l* msi.log COMPANYNAME=\"Acme \"\"Widgets\"\" and \"\"Gizmos.\"\"\"";
    let args: Vec<_> = arguments(line).map(Result::unwrap).collect();
    assert_eq!(args.len(), 7);
    assert_eq!(property(args[3].raw), Some(("INSTALLLEVEL".into(), "3".into())));
    assert_eq!(property(args[6].raw), Some(("COMPANYNAME".into(), "Acme \"Widgets\" and \"Gizmos.\"".into())));
    assert_eq!(unquote(args[2]), "testdb.msi");
}

#[test]
fn names_are_uppercase_and_values_keep_case() {
    // "All property names on the command line are interpreted as uppercase
    // but the value retains case sensitivity."
    assert_eq!(property("installdir=C:\\Mixed\\Case"), Some(("INSTALLDIR".into(), "C:\\Mixed\\Case".into())));
}

#[test]
fn options_and_paths() {
    assert_eq!(Argument { raw: "/i" }.option(), Some("i"));
    assert_eq!(Argument { raw: "-qn" }.option(), Some("qn"));
    assert_eq!(Argument { raw: "/" }.option(), None);
    assert_eq!(Argument { raw: "x.msi" }.option(), None);
    assert_eq!(unquote(Argument { raw: "\"C:\\My Files\\x.msi\"" }), "C:\\My Files\\x.msi");
    // A path is not a property, and neither is a quoted name.
    assert_eq!(Argument { raw: "C:\\a=b.msi" }.property(), None);
    assert_eq!(Argument { raw: "\"A\"=1" }.property(), None);
    assert_eq!(Argument { raw: "=1" }.property(), None);
}
