//! The Windows Installer engine's pure rules (M11, installer slice 3b,
//! D887, D888).
//!
//! `no_std`, no allocator, no `unsafe`. The guest msi.dll owns the
//! package's tables and the install's properties and states (its own
//! `Vec`s over the process heap, D682); the engine reads them through
//! [`Env`] and writes text to a [`Sink`]. The host tests each grammar
//! against Microsoft's documentation of it; a rule the documentation does
//! not state is marked *inferred* where it is applied, and listed in D888.
//!
//! - [`condition`]: conditional statements (`MsiEvaluateCondition`, the
//!   Condition columns);
//! - [`format`]: the Formatted data type (`MsiFormatRecord`, every
//!   Formatted column);
//! - [`command_line`]: `PROPERTY=VALUE` pairs and msiexec's arguments;
//! - [`directory`]: the Directory table's target and source paths;
//! - [`cost`]: the features' and components' install and action states;
//! - [`sequence`]: the order of a sequence table.

#![no_std]

pub mod command_line;
pub mod condition;
pub mod cost;
pub mod directory;
pub mod format;
pub mod msiexec;
pub mod sequence;
pub mod text;

pub use text::{Count, Fixed, Sink};

/// `INSTALLSTATE`: a feature's or a component's state, as conditions and
/// `MsiGetFeatureState` report it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// `INSTALLSTATE_UNKNOWN` (-1): no action.
    #[default]
    Unknown,
    /// `INSTALLSTATE_ADVERTISED` (1); not available for components.
    Advertised,
    /// `INSTALLSTATE_ABSENT` (2).
    Absent,
    /// `INSTALLSTATE_LOCAL` (3).
    Local,
    /// `INSTALLSTATE_SOURCE` (4).
    Source,
}

impl State {
    /// The `INSTALLSTATE_*` value.
    pub const fn value(self) -> i32 {
        match self {
            State::Unknown => -1,
            State::Advertised => 1,
            State::Absent => 2,
            State::Local => 3,
            State::Source => 4,
        }
    }

    /// Whether the feature or component is (or will be) present.
    pub const fn present(self) -> bool {
        matches!(self, State::Local | State::Source | State::Advertised)
    }
}

/// The four state symbols of a conditional statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symbol {
    /// `$component`: the component's action state.
    ComponentAction,
    /// `?component`: the component's installed state.
    ComponentInstalled,
    /// `&feature`: the feature's action state.
    FeatureAction,
    /// `!feature`: the feature's installed state.
    FeatureInstalled,
}

/// What the grammars read from the install in progress. The guest
/// implements it over its own tables; every method but
/// [`Env::property`] has a default for an install that has not reached
/// the point where it means something.
pub trait Env {
    /// A property's value. Nonexistent and empty are the same to the
    /// grammars.
    fn property(&self, name: &str) -> Option<&str>;

    /// An environment variable's value (names are not case sensitive; the
    /// guest's lookup applies that).
    fn environment(&self, _name: &str) -> Option<&str> {
        None
    }

    /// A state symbol's value: `Some` with the state (`State::Unknown` for
    /// a key the tables do not hold, inferred), or `None` where states are
    /// not available yet. A condition that reads an unavailable state is
    /// false (the Condition table's rule).
    fn state(&self, _symbol: Symbol, _key: &str) -> Option<State> {
        None
    }

    /// `[#key]` (`short` false) and `[!key]` (`short` true): the file's
    /// full path, by its component's state. Nothing written is blank.
    fn file_path(&self, _key: &str, _short: bool, _out: &mut dyn Sink) {}

    /// `[$key]`: the component's directory, by its action state. Nothing
    /// written is blank.
    fn component_directory(&self, _key: &str, _out: &mut dyn Sink) {}
}

/// Whether `name` is a property name: a letter or `_`, then letters,
/// digits, `_` and `.` (the Identifier data type; inferred for the
/// grammars, which say only "valid property name").
pub fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

/// A public property: its name has no lowercase letters (Microsoft's
/// "Public Properties").
pub fn is_public(name: &str) -> bool {
    !name.chars().any(char::is_lowercase)
}

#[cfg(test)]
mod tests;
