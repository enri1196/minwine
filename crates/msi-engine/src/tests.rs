//! A mock install for the grammars' tests, and the crate-level rules.

extern crate std;

use std::string::String;
use std::vec::Vec;

use crate::{Env, Sink, State, Symbol, is_identifier, is_public};

/// Text written to a `String`.
#[derive(Default)]
pub(crate) struct Text(pub String);

impl Sink for Text {
    fn push_str(&mut self, s: &str) {
        self.0.push_str(s);
    }
}

/// Properties, environment variables, states and paths, as lists.
#[derive(Default)]
pub(crate) struct Mock {
    pub properties: Vec<(&'static str, &'static str)>,
    pub environment: Vec<(&'static str, &'static str)>,
    /// `None`: states are not available yet.
    pub states: Option<Vec<(Symbol, &'static str, State)>>,
    pub files: Vec<(&'static str, &'static str, &'static str)>,
    pub components: Vec<(&'static str, &'static str)>,
}

impl Mock {
    pub fn with(properties: &[(&'static str, &'static str)]) -> Mock {
        Mock { properties: properties.to_vec(), ..Mock::default() }
    }
}

impl Env for Mock {
    fn property(&self, name: &str) -> Option<&str> {
        self.properties.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
    }

    fn environment(&self, name: &str) -> Option<&str> {
        self.environment.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| *v)
    }

    fn state(&self, symbol: Symbol, key: &str) -> Option<State> {
        let states = self.states.as_ref()?;
        Some(states.iter().find(|(s, k, _)| *s == symbol && *k == key).map_or(State::Unknown, |(_, _, v)| *v))
    }

    fn file_path(&self, key: &str, short: bool, out: &mut dyn Sink) {
        if let Some((_, long, short_path)) = self.files.iter().find(|(k, _, _)| *k == key) {
            out.push_str(if short { short_path } else { long });
        }
    }

    fn component_directory(&self, key: &str, out: &mut dyn Sink) {
        if let Some((_, dir)) = self.components.iter().find(|(k, _)| *k == key) {
            out.push_str(dir);
        }
    }
}

#[test]
fn identifiers_and_public_names() {
    assert!(is_identifier("INSTALLDIR"));
    assert!(is_identifier("_a.b9"));
    assert!(!is_identifier("9a"));
    assert!(!is_identifier(""));
    assert!(!is_identifier("a b"));
    // "Public property names cannot contain lowercase letters."
    assert!(is_public("INSTALLDIR"));
    assert!(is_public("MY_PROP.2"));
    assert!(!is_public("InstallDir"));
}

#[test]
fn install_state_values() {
    let values: Vec<i32> =
        [State::Unknown, State::Advertised, State::Absent, State::Local, State::Source].map(State::value).to_vec();
    assert_eq!(values, [-1, 1, 2, 3, 4]);
}

#[test]
fn a_fixed_buffer_reports_overflow() {
    let mut f = crate::Fixed::<4>::default();
    f.push_str("ab");
    f.push_str("cd");
    assert_eq!(f.get(), Some("abcd"));
    f.push_str("e");
    assert_eq!(f.get(), None);
}
