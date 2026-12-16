//! Each case cites the sentence of "Formatted" it checks; inferred rules
//! say so.

extern crate std;

use std::string::String;
use std::vec;

use super::{Options, Record, format};
use crate::Sink;
use crate::tests::{Mock, Text};

fn env() -> Mock {
    let mut m = Mock::with(&[
        ("ERRORTXT", "not enough memory"),
        ("PropertyA", "PropertyB"),
        ("PropertyB", "the value of B"),
        ("BadName", "9 not a name"),
        ("EMPTY", ""),
        ("INSTALLDIR", "C:\\Program Files\\App\\"),
        ("Long", "Name"),
        ("Name", "x"),
        ("x", "deep"),
    ]);
    m.environment = vec![("TEMP", "C:\\Temp")];
    m.files = vec![("app.exe", "C:\\Program Files\\App\\app.exe", "C:\\PROGRA~1\\App\\app.exe")];
    m.components = vec![("Core", "C:\\Program Files\\App\\")];
    m
}

fn f(template: &str) -> String {
    fmt(template, None, Options::default())
}

fn fmt(template: &str, record: Option<&dyn Record>, options: Options) -> String {
    let mut out = Text::default();
    format(template, &env(), record, options, &mut out);
    out.0
}

#[test]
fn properties_are_replaced() {
    // "If a substring of the form [propertyname] is encountered, it is
    // replaced by the value of the property."
    assert_eq!(f("System does not meet installation requirements. [ERRORTXT]"), {
        "System does not meet installation requirements. not enough memory"
    });
    assert_eq!(f("[INSTALLDIR]bin"), "C:\\Program Files\\App\\bin");
    // "If propertyname is not a valid property name, then the substring
    // resolves as blank."
    assert_eq!(f("a[MISSING]b"), "ab");
    assert_eq!(f("a[9x]b"), "ab");
    assert_eq!(f("a[]b"), "ab");
    assert_eq!(f("plain text"), "plain text");
}

#[test]
fn brackets_resolve_from_the_inside_out() {
    // "[[PropertyA]] ... the entire substring [[PropertyA]] is substituted
    // with the value of PropertyB."
    assert_eq!(f("[[PropertyA]]"), "the value of B");
    // "If PropertyA is not a valid property name, or if the value of
    // PropertyA is not a valid property name, then the substring is blank."
    assert_eq!(f("<[[BadName]]>"), "<>");
    assert_eq!(f("<[[MISSING]]>"), "<>");
    // Three levels: Long -> Name -> x -> deep.
    assert_eq!(f("[[Long]]"), "x");
    assert_eq!(f("[[[Long]]]"), "deep");
    assert_eq!(f("[Prop[Long]]"), "");
}

#[test]
fn unmatched_brackets_and_braces_stay() {
    // "Square brackets ([ ]) or curly braces ({ }) with no matching pair are
    // left in the text."
    assert_eq!(f("a [b"), "a [b");
    assert_eq!(f("a ]b"), "a ]b");
    assert_eq!(f("a {b"), "a {b");
    assert_eq!(f("a }b"), "a }b");
    assert_eq!(f("[a [ERRORTXT]"), "[a not enough memory");
}

#[test]
fn environment_variables() {
    assert_eq!(f("[%TEMP]\\x"), "C:\\Temp\\x");
    assert_eq!(f("[%temp]"), "C:\\Temp");
    assert_eq!(f("[%NONE]"), "");
}

#[test]
fn escapes_keep_one_character() {
    // "The text [\[]Bracket Text[\]] resolves to [Bracket Text]."
    assert_eq!(f("[\\[]Bracket Text[\\]]"), "[Bracket Text]");
    // "Only the first character after the backslash is kept; everything
    // else is removed."
    assert_eq!(f("[\\abc]"), "a");
    assert_eq!(f("[\\{][ERRORTXT][\\}]"), "{not enough memory}");
    assert_eq!(f("[\\é]"), "é");
    // An escape is not processed further.
    assert_eq!(f("[\\[]ERRORTXT]"), "[ERRORTXT]");
}

#[test]
fn tilde_is_the_null_character() {
    // "If a substring of the form [~] is found, it is replaced with the
    // null character."
    assert_eq!(f("a[~]b[~]"), "a\0b\0");
}

#[test]
fn files_and_components() {
    assert_eq!(f("\"[#app.exe]\" /run"), "\"C:\\Program Files\\App\\app.exe\" /run");
    // "[!filekey] ... valid only when used in the Value column of the
    // Registry or the IniFile tables. When used in other columns this syntax
    // is treated the same as [#filekey]."
    assert_eq!(f("[!app.exe]"), "C:\\Program Files\\App\\app.exe");
    let registry = Options { short_file_paths: true };
    assert_eq!(fmt("[!app.exe]", None, registry), "C:\\PROGRA~1\\App\\app.exe");
    assert_eq!(f("[$Core]data"), "C:\\Program Files\\App\\data");
    assert_eq!(f("<[#none]><[$none]>"), "<><>");
}

#[test]
fn braces() {
    // "If a substring is enclosed in curly braces ({ }), and it contains no
    // property names enclosed in square brackets ([ ]), the substring is
    // left unchanged, including the curly braces."
    assert_eq!(f("{text}"), "{text}");
    assert_eq!(f("{12345678-1234-1234-1234-123456789ABC}"), "{12345678-1234-1234-1234-123456789ABC}");
    // "... and it contains one or more property names enclosed in square
    // brackets ([ ]) then, if all the property names are valid, the text
    // (with the resolved substitutions) is displayed without the curly
    // braces."
    assert_eq!(f("a{ (error: [ERRORTXT])}b"), "a (error: not enough memory)b");
    // Inferred: a blank property removes the group.
    assert_eq!(f("a{ (error: [EMPTY])}b"), "ab");
    assert_eq!(f("a{[ERRORTXT] [MISSING]}b"), "ab");
    // Inferred: other references do not count as property names.
    assert_eq!(f("{[%TEMP]}"), "{C:\\Temp}");
    assert_eq!(f("{[\\[]}"), "{[}");
    assert_eq!(f("{{x}}"), "{{x}}");
    assert_eq!(f("{{[ERRORTXT]}}"), "not enough memory");
}

struct Fields(&'static [Option<&'static str>]);

impl Record for Fields {
    fn field(&self, index: usize, out: &mut dyn Sink) {
        if let Some(Some(text)) = self.0.get(index) {
            out.push_str(text);
        }
    }
}

#[test]
fn record_fields_are_inferred() {
    let r = Fields(&[Some("[1] and [2]"), Some("one"), None, Some("three")]);
    assert_eq!(fmt("[1] and [3]", Some(&r), Options::default()), "one and three");
    assert_eq!(fmt("<[2][4][99999999999999999999]>", Some(&r), Options::default()), "<>");
    assert_eq!(fmt("{x[1]}{y[2]}", Some(&r), Options::default()), "xone");
    assert_eq!(f("[1]"), "");
}

#[test]
fn nesting_is_bounded() {
    let deep = "[".repeat(40) + "PropertyA" + &"]".repeat(40);
    assert_eq!(f(&deep), "");
    let long = std::format!("[[{}]]", "a".repeat(300));
    assert_eq!(f(&long), "");
}
