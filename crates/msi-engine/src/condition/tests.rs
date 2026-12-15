//! Each case cites the sentence of "Conditional Statement Syntax" (or of
//! the Condition table, or of "Examples of Conditional Statement Syntax")
//! that it checks; inferred rules say so.

extern crate std;

use std::vec;

use super::{Outcome, evaluate, to_integer};
use crate::tests::Mock;
use crate::{State, Symbol};

fn props() -> Mock {
    Mock::with(&[
        ("VersionNT64", "603"),
        ("Installed", "00:00:00"),
        ("NAME", "Hello World"),
        ("EMPTY", ""),
        ("FLAGS", "65543"),
        ("QUOTES", "\""),
        ("SERVER", "a\"b"),
        ("ZERO", "0"),
        ("NEG", "-5"),
    ])
}

fn eval(s: &str) -> Outcome {
    evaluate(s, &props())
}

#[track_caller]
fn yes(s: &str) {
    assert_eq!(eval(s), Outcome::True, "{s}");
}

#[track_caller]
fn no(s: &str) {
    assert_eq!(eval(s), Outcome::False, "{s}");
}

#[test]
fn outcome_values_are_msicondition() {
    assert_eq!([Outcome::False, Outcome::True, Outcome::None, Outcome::Error].map(Outcome::value), [0, 1, 2, 3]);
}

#[test]
fn an_empty_statement_is_none() {
    assert_eq!(eval(""), Outcome::None);
    assert_eq!(eval("  \t"), Outcome::None);
}

#[test]
fn integers_compare_as_integers() {
    yes("VersionNT64 >= 600");
    yes("VersionNT64=603");
    no("VersionNT64 < 600");
    yes("NEG < 0");
    yes("-1 < 1");
    // A property converts; a literal does not (inferred).
    no("VersionNT64 = \"603\"");
}

#[test]
fn strings_compare_as_strings() {
    yes("NAME = \"Hello World\"");
    no("NAME = \"hello world\"");
    // "a tilde "~" prefixed to the operator performs a comparison that is
    // not case sensitive."
    yes("NAME ~= \"hello world\"");
    yes("NAME ~<> \"other\"");
    yes("\"abc\" < \"abd\"");
    yes("\"B\" ~> \"a\"");
}

#[test]
fn substring_operators() {
    // "><: TRUE if left string contains the right string", "<<: starts
    // with", ">>: ends with".
    yes("NAME >< \"lo Wo\"");
    no("NAME >< \"LO WO\"");
    yes("NAME ~>< \"LO WO\"");
    yes("NAME << \"Hello\"");
    yes("NAME ~<< \"HELLO\"");
    no("NAME << \"World\"");
    yes("NAME >> \"World\"");
    yes("NAME ~>> \"WORLD\"");
    yes("NAME >< \"\"");
    // The documented way to test for a quotation mark.
    yes("NOT NAME >< QUOTES");
    yes("SERVER >< QUOTES");
}

#[test]
fn bitwise_operators_between_integers() {
    // 65543 = 0x0001_0007.
    yes("FLAGS >< 4");
    no("FLAGS >< 8");
    // "<<: the high 16-bits of the left integer are equal to the right".
    yes("FLAGS << 1");
    // ">>: the low 16-bits of the left integer are equal to the right".
    yes("FLAGS >> 7");
    no("FLAGS >> 1");
}

#[test]
fn integer_against_string_is_false_except_not_equal() {
    // "Comparison of an integer with a string or property value that cannot
    // be converted to an integer is always msiEvaluateConditionFalse,
    // except for the comparison operator "<>", which returns
    // msiEvaluateConditionTrue."
    for op in ["=", "<", "<=", ">", ">=", "><", "<<", ">>", "~="] {
        no(&std::format!("NAME {op} 1"));
        no(&std::format!("1 {op} \"1\""));
    }
    yes("NAME <> 1");
    yes("1 <> \"1\"");
    // "Nonexistent property values are treated as empty strings."
    no("MISSING >= 600");
    yes("MISSING <> 600");
    yes("MISSING = \"\"");
    yes("EMPTY = MISSING");
}

#[test]
fn logical_operators_and_precedence() {
    // "Not, And, Or, Xor, Eqv, Imp", high to low.
    yes("NOT MISSING");
    no("NOT Installed");
    yes("Installed AND VersionNT64");
    yes("MISSING OR NAME");
    yes("MISSING XOR NAME");
    no("NAME XOR NAME");
    yes("MISSING EQV EMPTY");
    yes("MISSING IMP MISSING");
    no("NAME IMP MISSING");
    // NOT binds tighter than AND: (NOT MISSING) AND NAME.
    yes("NOT MISSING AND NAME");
    // AND before OR: NAME OR (MISSING AND MISSING).
    yes("NAME OR MISSING AND MISSING");
    // OR before XOR: (NAME OR NAME) XOR NAME = true XOR true.
    no("NAME OR NAME XOR NAME");
    // XOR before IMP: (NAME XOR NAME) IMP MISSING = false IMP false.
    yes("NAME XOR NAME IMP MISSING");
    // "Parentheses can be used to override operator precedence."
    no("NOT (MISSING OR NAME)");
    yes("(NAME OR NAME) AND NOT (MISSING)");
    // "Operators are not case sensitive."
    yes("not MISSING and Name <> 1 oR MISSING");
}

#[test]
fn names_and_values_are_case_sensitive() {
    // "Symbol names and values are case sensitive."
    no("name");
    yes("NAME");
}

#[test]
fn a_value_alone_is_inferred() {
    yes("NAME");
    no("EMPTY");
    no("MISSING");
    // A set property is true even when it reads as 0.
    yes("ZERO");
    yes("1");
    no("0");
    yes("\"x\"");
    no("\"\"");
}

#[test]
fn environment_variables() {
    let mut env = props();
    env.environment = vec![("PATH", "C:\\Windows")];
    // "Environment variable names are not case sensitive."
    assert_eq!(evaluate("%Path ~>< \"windows\"", &env), Outcome::True);
    assert_eq!(evaluate("%UNSET", &env), Outcome::False);
}

#[test]
fn feature_and_component_states() {
    let mut env = props();
    env.states = Some(vec![
        (Symbol::FeatureAction, "Main", State::Local),
        (Symbol::FeatureInstalled, "Main", State::Absent),
        (Symbol::ComponentInstalled, "Core", State::Local),
        (Symbol::ComponentAction, "Core", State::Absent),
    ]);
    // "Run action only if the product will be installed local. Do not run
    // action on a reinstallation."
    assert_eq!(evaluate("(&Main=3) AND NOT(!Main=3)", &env), Outcome::True);
    // "Run action only if the component was installed local, but is
    // transitioning out of state."
    assert_eq!(evaluate("(?Core=3) AND ($Core=2 OR $Core=4)", &env), Outcome::True);
    assert_eq!(evaluate("?Core=$Core", &env), Outcome::False);
    // A key the tables do not hold is INSTALLSTATE_UNKNOWN (inferred).
    assert_eq!(evaluate("&Other=-1", &env), Outcome::True);
}

#[test]
fn states_not_yet_available_make_the_statement_false() {
    // The Condition table: "Any expression ... that attempts to check the
    // installed state of a feature or component always evaluates to false."
    let env = props();
    assert_eq!(evaluate("NOT (!Main=3)", &env), Outcome::False);
    assert_eq!(evaluate("NAME OR ?Core=3", &env), Outcome::False);
}

#[test]
fn invalid_statements_are_errors() {
    for s in [
        "(",
        "NAME)",
        "NAME =",
        "= 1",
        "NAME AND",
        "\"open",
        "NAME NAME",
        "1 = = 1",
        "$",
        "%",
        "NOT",
        "12abc",
        "99999999999",
        "@NAME",
        "~NAME",
        "NAME ~ = 1",
        "()",
    ] {
        assert_eq!(eval(s), Outcome::Error, "{s}");
    }
}

#[test]
fn integers_from_text() {
    assert_eq!(to_integer("603"), Some(603));
    assert_eq!(to_integer("-12"), Some(-12));
    assert_eq!(to_integer("2147483647"), Some(i32::MAX));
    assert_eq!(to_integer("2147483648"), None);
    for s in ["", "-", "+1", " 1", "1 ", "1.0", "0x10", "1e3"] {
        assert_eq!(to_integer(s), None, "{s}");
    }
}
