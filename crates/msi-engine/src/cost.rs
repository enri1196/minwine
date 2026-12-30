//! The features' and components' states (`CostFinalize`'s selection, and
//! `MsiSetInstallLevel`), from Microsoft's "Feature Table", "Condition
//! Table", "Component Table", "INSTALLLEVEL" and "ADDLOCAL".
//!
//! The documented rules:
//! - The install level is `INSTALLLEVEL`, 1 to 32,767, 1 when unset. A
//!   feature is installed only when its Level is not 0 and at most the
//!   install level. A Level of 0 is never installed, `ADDLOCAL=ALL`
//!   included.
//! - The Condition table sets a feature's Level when its condition is true.
//!   It is skipped when `Preselected` is 1 or a request property is set
//!   (`ADDLOCAL`, `REMOVE`, `ADDSOURCE`, `ADDDEFAULT`, `REINSTALL`,
//!   `ADVERTISE`, `COMPADD*`, `FILEADD*`), and its conditions cannot read
//!   installed states (they are false).
//! - The request properties are comma lists of features (`ALL` for
//!   every one), case sensitive, applied in the order `ADDLOCAL`,
//!   `REMOVE`, `ADDSOURCE`, `ADDDEFAULT`, `REINSTALL`, `ADVERTISE`,
//!   `COMPADDLOCAL`, `COMPADDSOURCE`, `COMPADDDEFAULT`, `FILEADDLOCAL`,
//!   `FILEADDSOURCE`, `FILEADDDEFAULT`; a later one overrides an earlier.
//! - Feature Attributes choose the state of a feature selected by level
//!   (or by `ADDDEFAULT`): favor local (0), favor source (1), follow the
//!   parent (2), favor advertise (4); disallow advertise (8) refuses
//!   `ADVERTISE`.
//! - A feature is not installed when its parent is not selected; when a
//!   child is installed its parent is too. A feature tree is at most 16
//!   deep (error 2701).
//! - A component is selected when any of its features is. Its Attributes
//!   choose local only (0), source only (1) or either (2). Its Condition,
//!   read with the feature and component states, disables it when false,
//!   except that an installed component stays unless it is transitive
//!   (64). A permanent component (16) is never removed.
//! - An action state is the requested state when it differs from the
//!   installed state; otherwise there is no action (`INSTALLSTATE_UNKNOWN`).
//!
//! Inferred, not stated (D922):
//! - A feature already installed keeps its state unless a request
//!   property names it; selection by level applies to the others.
//! - When several Condition rows for one feature are true, the last wins.
//! - A parent is raised to the state of a child that an add request
//!   (`ADDLOCAL`, `ADDSOURCE`, `ADDDEFAULT`, `ADVERTISE`) names by its key,
//!   unless `REMOVE` names the parent; `ALL` and selection by level raise
//!   no parent.
//! - A component takes local over source when its features differ;
//!   Attributes 3 is "either".
//! - An `INSTALLLEVEL` that is not an integer from 1 to 32,767 is 1.
//! - A component condition reads `$component` as no action yet.
//! - `REINSTALL`, `COMPADD*` and `FILEADD*` are not applied yet: setting one
//!   is [`CostError::Unsupported`], so the install fails visibly.

use crate::condition::{Outcome, evaluate, to_integer};
use crate::{Env, Sink, State, Symbol};

/// One row of the Feature table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureRow<'a> {
    pub key: &'a str,
    pub parent: Option<&'a str>,
    pub level: i32,
    pub attributes: u32,
}

/// One row of the Condition table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConditionRow<'a> {
    pub feature: &'a str,
    pub level: i32,
    pub condition: &'a str,
}

/// One row of the Component table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComponentRow<'a> {
    pub key: &'a str,
    pub attributes: u32,
    pub condition: Option<&'a str>,
}

/// One row of the FeatureComponents table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureComponent<'a> {
    pub feature: &'a str,
    pub component: &'a str,
}

/// The tables costing reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tables<'t, 'a> {
    pub features: &'t [FeatureRow<'a>],
    pub conditions: &'t [ConditionRow<'a>],
    pub components: &'t [ComponentRow<'a>],
    pub links: &'t [FeatureComponent<'a>],
}

/// Feature Attributes bits.
pub mod feature_attributes {
    pub const FAVOR_SOURCE: u32 = 0x1;
    pub const FOLLOW_PARENT: u32 = 0x2;
    pub const FAVOR_ADVERTISE: u32 = 0x4;
    pub const DISALLOW_ADVERTISE: u32 = 0x8;
    pub const UI_DISALLOW_ABSENT: u32 = 0x10;
}

/// Component Attributes bits.
pub mod component_attributes {
    pub const SOURCE_ONLY: u32 = 0x1;
    pub const OPTIONAL: u32 = 0x2;
    pub const PERMANENT: u32 = 0x10;
    pub const TRANSITIVE: u32 = 0x40;
}

/// A feature's or component's states. The guest sets `installed`; costing
/// sets `request` and `action`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub installed: State,
    pub request: State,
    pub action: State,
}

/// Why costing stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostError {
    /// The selections are not one per row.
    Mismatch,
    /// A row names a feature or component that is not in its table: the
    /// table and the row.
    UnknownKey { table: &'static str, row: usize },
    /// A request property names a feature that is not in the table.
    UnknownRequest { property: &'static str },
    /// A feature deeper than 16, or in a cycle (error 2701): its row.
    TooDeep { row: usize },
    /// A condition that is not a valid statement: the table and the row.
    BadCondition { table: &'static str, row: usize },
    /// A request property this engine does not apply yet.
    Unsupported { property: &'static str },
}

const MAX_DEPTH: usize = 16;

/// The request properties applied here, in the documented order, and the
/// state each asks for (`None`: the feature's default).
const REQUESTS: [(&str, Request); 5] = [
    ("ADDLOCAL", Request::Local),
    ("REMOVE", Request::Absent),
    ("ADDSOURCE", Request::Source),
    ("ADDDEFAULT", Request::Default),
    ("ADVERTISE", Request::Advertise),
];

const UNSUPPORTED: [&str; 7] =
    ["REINSTALL", "COMPADDLOCAL", "COMPADDSOURCE", "COMPADDDEFAULT", "FILEADDLOCAL", "FILEADDSOURCE", "FILEADDDEFAULT"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    Local,
    Absent,
    Source,
    Default,
    Advertise,
}

fn set<'e>(env: &'e dyn Env, name: &str) -> Option<&'e str> {
    env.property(name).filter(|v| !v.is_empty())
}

/// The install level: `INSTALLLEVEL`, or 1.
pub fn install_level(env: &dyn Env) -> i32 {
    set(env, "INSTALLLEVEL").and_then(to_integer).filter(|l| (1..=32_767).contains(l)).unwrap_or(1)
}

/// Compute the features' and components' requested and action states.
/// `features` and `components` hold one selection per row, with the
/// installed states set.
pub fn cost(
    tables: &Tables<'_, '_>,
    env: &dyn Env,
    features: &mut [Selection],
    components: &mut [Selection],
) -> Result<(), CostError> {
    if features.len() != tables.features.len() || components.len() != tables.components.len() {
        return Err(CostError::Mismatch);
    }
    for i in 0..tables.features.len() {
        depth(tables, i)?;
    }
    for (row, link) in tables.links.iter().enumerate() {
        let unknown = CostError::UnknownKey { table: "FeatureComponents", row };
        feature_index(tables, link.feature).ok_or(unknown)?;
        tables.components.iter().position(|c| c.key == link.component).ok_or(unknown)?;
    }
    for f in features.iter_mut() {
        f.request = f.installed;
    }
    if let Some(&property) = UNSUPPORTED.iter().find(|p| set(env, p).is_some()) {
        return Err(CostError::Unsupported { property });
    }
    let requested = REQUESTS.iter().any(|(p, _)| set(env, p).is_some());
    if requested || set(env, "Preselected") == Some("1") {
        apply_requests(tables, env, features)?;
    } else {
        select_by_level(tables, env, features)?;
    }
    settle(tables, env, features, components)
}

/// `MsiSetFeatureState` after [`cost`]: ask for `state` of feature `row`
/// (`None`: the state its Attributes choose). A present state raises the
/// absent features above it, and a feature that follows its parent takes the
/// parent's. A feature of Level 0 is never installed.
pub fn select(
    tables: &Tables<'_, '_>,
    env: &dyn Env,
    features: &mut [Selection],
    components: &mut [Selection],
    row: usize,
    state: Option<State>,
) -> Result<(), CostError> {
    if features.len() != tables.features.len() || components.len() != tables.components.len() || row >= features.len() {
        return Err(CostError::Mismatch);
    }
    let state = state.unwrap_or_else(|| default_request(tables, features, row));
    if state.present() && tables.features[row].level == 0 {
        return Ok(());
    }
    features[row].request = state;
    // `cost` has checked that the features above end.
    let mut at = row;
    while let Some(p) = parent_index(tables, at).filter(|&p| state.present() && !features[p].request.present()) {
        features[p].request = state;
        at = p;
    }
    let below = depth(tables, row)?;
    for d in below + 1..=MAX_DEPTH {
        for i in 0..features.len() {
            let follows = tables.features[i].attributes & feature_attributes::FOLLOW_PARENT != 0;
            if follows && depth(tables, i)? == d && descends(tables, i, row) {
                features[i].request = parent_index(tables, i).map_or(state, |p| features[p].request);
            }
        }
    }
    settle(tables, env, features, components)
}

/// Whether feature `i` is below feature `above`.
fn descends(tables: &Tables<'_, '_>, i: usize, above: usize) -> bool {
    let mut at = i;
    while let Some(p) = parent_index(tables, at) {
        if p == above {
            return true;
        }
        at = p;
    }
    false
}

/// `MsiGetFeatureValidStates`: the states feature `row` can be given, as bits
/// `1 << State`. `in_cabinet` is whether a component, by its row, has a file
/// that is not beside the package.
///
/// Learn says what each of the feature's attributes and its components'
/// allow. Of a feature that follows its parent it says only that its states
/// "are based upon the parent feature's action or installed state": it takes
/// that state, or is absent (inferred).
pub fn valid_states(
    tables: &Tables<'_, '_>,
    features: &[Selection],
    row: usize,
    in_cabinet: impl Fn(usize) -> bool,
) -> u32 {
    use component_attributes::{OPTIONAL, SOURCE_ONLY};
    use feature_attributes::{DISALLOW_ADVERTISE, FOLLOW_PARENT, UI_DISALLOW_ABSENT};
    let bit = |s: State| 1u32 << s.value();
    let feature = &tables.features[row];
    let mut own = tables
        .links
        .iter()
        .filter(|l| l.feature == feature.key)
        .filter_map(|l| tables.components.iter().position(|c| c.key == l.component))
        .peekable();
    let (mut local, mut source) = (own.peek().is_none(), own.peek().is_none());
    let mut compressed = false;
    for c in own {
        let attributes = tables.components[c].attributes;
        local |= attributes & SOURCE_ONLY == 0 || attributes & OPTIONAL != 0;
        source |= attributes & (SOURCE_ONLY | OPTIONAL) != 0;
        compressed |= in_cabinet(c);
    }
    let mut states = 0;
    for (valid, state) in [
        (local, State::Local),
        (source && !compressed, State::Source),
        (feature.attributes & DISALLOW_ADVERTISE == 0, State::Advertised),
        (feature.attributes & UI_DISALLOW_ABSENT == 0, State::Absent),
    ] {
        states |= if valid { bit(state) } else { 0 };
    }
    let parent = parent_index(tables, row).filter(|_| feature.attributes & FOLLOW_PARENT != 0).map(|p| &features[p]);
    match parent.map(|p| if p.action == State::Unknown { p.installed } else { p.action }) {
        Some(s) if s != State::Unknown => states & (bit(s) | bit(State::Absent)),
        _ => states,
    }
}

/// The features' actions, and the components' states, from the requests.
fn settle(
    tables: &Tables<'_, '_>,
    env: &dyn Env,
    features: &mut [Selection],
    components: &mut [Selection],
) -> Result<(), CostError> {
    // An unselected parent removes its children.
    for d in 1..=MAX_DEPTH {
        for i in 0..features.len() {
            let Some(p) = parent_index(tables, i) else { continue };
            if depth(tables, i)? == d && !features[p].request.present() && features[i].request.present() {
                features[i].request = State::Absent;
            }
        }
    }
    for f in features.iter_mut() {
        f.action = action(f);
    }
    cost_components(tables, env, features, components)
}

fn action(s: &Selection) -> State {
    if s.request != s.installed { s.request } else { State::Unknown }
}

fn feature_index(tables: &Tables<'_, '_>, key: &str) -> Option<usize> {
    tables.features.iter().position(|f| f.key == key)
}

fn parent_index(tables: &Tables<'_, '_>, i: usize) -> Option<usize> {
    feature_index(tables, tables.features[i].parent?)
}

/// A feature's depth: 0 for a root.
fn depth(tables: &Tables<'_, '_>, i: usize) -> Result<usize, CostError> {
    let mut at = i;
    for d in 0..=MAX_DEPTH {
        let Some(parent) = tables.features[at].parent else {
            return Ok(d);
        };
        at = feature_index(tables, parent).ok_or(CostError::UnknownKey { table: "Feature", row: i })?;
    }
    Err(CostError::TooDeep { row: i })
}

/// The state a feature's Attributes choose.
fn default_request(tables: &Tables<'_, '_>, features: &[Selection], i: usize) -> State {
    use feature_attributes::*;
    let attributes = tables.features[i].attributes;
    if attributes & FAVOR_ADVERTISE != 0 {
        State::Advertised
    } else if attributes & FOLLOW_PARENT != 0 {
        parent_index(tables, i).map_or(State::Local, |p| features[p].request)
    } else if attributes & FAVOR_SOURCE != 0 {
        State::Source
    } else {
        State::Local
    }
}

/// The Condition table's conditions read no states.
struct NoStates<'e>(&'e dyn Env);

impl Env for NoStates<'_> {
    fn property(&self, name: &str) -> Option<&str> {
        self.0.property(name)
    }

    fn environment(&self, name: &str) -> Option<&str> {
        self.0.environment(name)
    }
}

fn select_by_level(tables: &Tables<'_, '_>, env: &dyn Env, features: &mut [Selection]) -> Result<(), CostError> {
    let no_states = NoStates(env);
    for (row, c) in tables.conditions.iter().enumerate() {
        feature_index(tables, c.feature).ok_or(CostError::UnknownKey { table: "Condition", row })?;
        if evaluate(c.condition, &no_states) == Outcome::Error {
            return Err(CostError::BadCondition { table: "Condition", row });
        }
    }
    // The last true Condition row of the feature sets its level.
    let level = |i: usize| {
        let key = tables.features[i].key;
        tables
            .conditions
            .iter()
            .rev()
            .find(|c| c.feature == key && evaluate(c.condition, &no_states) == Outcome::True)
            .map_or(tables.features[i].level, |c| c.level)
    };
    let install_level = install_level(env);
    for d in 0..=MAX_DEPTH {
        for i in 0..features.len() {
            if depth(tables, i)? != d || features[i].installed.present() {
                continue;
            }
            let level = level(i);
            if level != 0 && level <= install_level {
                features[i].request = default_request(tables, features, i);
            }
        }
    }
    Ok(())
}

fn apply_requests(tables: &Tables<'_, '_>, env: &dyn Env, features: &mut [Selection]) -> Result<(), CostError> {
    for (property, request) in REQUESTS {
        let Some(list) = set(env, property) else { continue };
        for name in list.split(',') {
            if name == "ALL" {
                for i in 0..features.len() {
                    apply(tables, features, i, request);
                }
            } else {
                let i = feature_index(tables, name).ok_or(CostError::UnknownRequest { property })?;
                apply(tables, features, i, request);
            }
        }
    }
    // A child named in an add request raises its parents, unless REMOVE
    // names them or their Level is 0 (then the child is removed below).
    for d in (1..=MAX_DEPTH).rev() {
        for i in 0..features.len() {
            let Some(p) = parent_index(tables, i) else { continue };
            let raise = features[i].request.present() && !features[p].request.present();
            let asked = named_in(tables, env, i, &ADDS) && !named_in(tables, env, p, &["REMOVE"]);
            if raise && asked && depth(tables, i)? == d && tables.features[p].level != 0 {
                features[p].request = features[i].request;
            }
        }
    }
    // A feature that follows its parent and was not named takes the
    // parent's state, parents first.
    for d in 1..=MAX_DEPTH {
        for i in 0..features.len() {
            let follows = tables.features[i].attributes & feature_attributes::FOLLOW_PARENT != 0;
            if !follows || depth(tables, i)? != d || named(tables, env, i) {
                continue;
            }
            if let Some(p) = parent_index(tables, i) {
                features[i].request = features[p].request;
            }
        }
    }
    Ok(())
}

/// The request properties that add features.
const ADDS: [&str; 4] = ["ADDLOCAL", "ADDSOURCE", "ADDDEFAULT", "ADVERTISE"];

/// Whether one of `properties` names feature `i` by its key (not `ALL`).
fn named_in(tables: &Tables<'_, '_>, env: &dyn Env, i: usize, properties: &[&str]) -> bool {
    let key = tables.features[i].key;
    properties.iter().filter_map(|p| set(env, p)).any(|list| list.split(',').any(|n| n == key))
}

fn named(tables: &Tables<'_, '_>, env: &dyn Env, i: usize) -> bool {
    named_in(tables, env, i, &REQUESTS.map(|(p, _)| p))
}

fn apply(tables: &Tables<'_, '_>, features: &mut [Selection], i: usize, request: Request) {
    let row = &tables.features[i];
    let state = match request {
        Request::Absent => State::Absent,
        _ if row.level == 0 => return,
        Request::Local => State::Local,
        Request::Source => State::Source,
        Request::Default => default_request(tables, features, i),
        Request::Advertise if row.attributes & feature_attributes::DISALLOW_ADVERTISE != 0 => return,
        Request::Advertise => State::Advertised,
    };
    features[i].request = state;
}

/// Components' conditions read the features' states and the components'
/// installed states.
struct CostEnv<'a, 't, 'r> {
    env: &'a dyn Env,
    tables: &'a Tables<'t, 'r>,
    features: &'a [Selection],
    components: &'a [Selection],
}

impl Env for CostEnv<'_, '_, '_> {
    fn property(&self, name: &str) -> Option<&str> {
        self.env.property(name)
    }

    fn environment(&self, name: &str) -> Option<&str> {
        self.env.environment(name)
    }

    fn state(&self, symbol: Symbol, key: &str) -> Option<State> {
        let feature = || feature_index(self.tables, key).map(|i| self.features[i]);
        let component = || self.tables.components.iter().position(|c| c.key == key).map(|i| self.components[i]);
        Some(match symbol {
            Symbol::FeatureAction => feature().map_or(State::Unknown, |s| s.action),
            Symbol::FeatureInstalled => feature().map_or(State::Unknown, |s| s.installed),
            Symbol::ComponentInstalled => component().map_or(State::Unknown, |s| s.installed),
            Symbol::ComponentAction => State::Unknown,
        })
    }

    fn file_path(&self, key: &str, short: bool, out: &mut dyn Sink) {
        self.env.file_path(key, short, out);
    }

    fn component_directory(&self, key: &str, out: &mut dyn Sink) {
        self.env.component_directory(key, out);
    }
}

fn cost_components(
    tables: &Tables<'_, '_>,
    env: &dyn Env,
    features: &[Selection],
    components: &mut [Selection],
) -> Result<(), CostError> {
    use component_attributes::*;
    for i in 0..components.len() {
        let row = &tables.components[i];
        // The best state of the component's selected features.
        let mut best = State::Absent;
        for link in tables.links.iter().filter(|l| l.component == row.key) {
            let f = feature_index(tables, link.feature).expect("checked above");
            match features[f].request {
                State::Local => best = State::Local,
                State::Source if best != State::Local => best = State::Source,
                _ => {}
            }
        }
        let mut request = match (best, row.attributes & 0x3) {
            (State::Absent, _) => State::Absent,
            (_, 0) => State::Local,
            (_, SOURCE_ONLY) => State::Source,
            (best, _) => best,
        };
        let enabled = match row.condition.filter(|c| !c.is_empty()) {
            None => true,
            Some(condition) => {
                let cx = CostEnv { env, tables, features, components };
                match evaluate(condition, &cx) {
                    Outcome::True | Outcome::None => true,
                    Outcome::False => false,
                    Outcome::Error => return Err(CostError::BadCondition { table: "Component", row: i }),
                }
            }
        };
        let installed = components[i].installed;
        if !enabled {
            request = if installed.present() && row.attributes & TRANSITIVE == 0 { installed } else { State::Absent };
        }
        if request == State::Absent && installed.present() && row.attributes & PERMANENT != 0 {
            request = installed;
        }
        components[i].request = request;
        components[i].action = action(&components[i]);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
