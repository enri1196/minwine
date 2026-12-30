//! The rules of the Feature, Condition and Component tables, INSTALLLEVEL
//! and ADDLOCAL, over one feature tree.

extern crate std;

use std::vec::Vec;

use super::component_attributes::{OPTIONAL, PERMANENT, SOURCE_ONLY, TRANSITIVE};
use super::feature_attributes::{DISALLOW_ADVERTISE, FAVOR_ADVERTISE, FAVOR_SOURCE, FOLLOW_PARENT};
use super::{
    ComponentRow, ConditionRow, CostError, FeatureComponent, FeatureRow, Selection, Tables, cost, install_level,
    select, valid_states,
};
use crate::State::{self, Absent, Advertised, Local, Source, Unknown};
use crate::tests::Mock;

const fn feature(key: &'static str, parent: Option<&'static str>, level: i32, attributes: u32) -> FeatureRow<'static> {
    FeatureRow { key, parent, level, attributes }
}

const FEATURES: &[FeatureRow<'static>] = &[
    feature("Main", None, 1, 0),
    feature("Docs", Some("Main"), 3, 0),
    feature("Extras", None, 0, 0),
    feature("Tools", Some("Main"), 1, FAVOR_SOURCE),
    feature("Child", Some("Tools"), 1, FOLLOW_PARENT),
    feature("Adv", None, 1, FAVOR_ADVERTISE | DISALLOW_ADVERTISE),
];

const fn component(key: &'static str, attributes: u32, condition: Option<&'static str>) -> ComponentRow<'static> {
    ComponentRow { key, attributes, condition }
}

const COMPONENTS: &[ComponentRow<'static>] = &[
    component("Core", 0, None),
    component("Manual", 0, None),
    component("Tool", OPTIONAL, None),
    component("SrcOnly", SOURCE_ONLY, None),
    component("Cond", 0, Some("NOT DISABLE")),
    component("Perm", PERMANENT, None),
    component("Trans", TRANSITIVE, Some("NOT DISABLE")),
    component("Shared", 0, None),
];

const fn link(feature: &'static str, component: &'static str) -> FeatureComponent<'static> {
    FeatureComponent { feature, component }
}

const LINKS: &[FeatureComponent<'static>] = &[
    link("Main", "Core"),
    link("Docs", "Manual"),
    link("Tools", "Tool"),
    link("Main", "SrcOnly"),
    link("Main", "Cond"),
    link("Docs", "Perm"),
    link("Main", "Trans"),
    link("Tools", "Shared"),
    link("Docs", "Shared"),
];

struct Run {
    features: Vec<Selection>,
    components: Vec<Selection>,
}

impl Run {
    fn feature(&self, key: &str) -> (State, State) {
        let s = self.features[FEATURES.iter().position(|f| f.key == key).unwrap()];
        (s.request, s.action)
    }

    fn component(&self, key: &str) -> (State, State) {
        let s = self.components[COMPONENTS.iter().position(|c| c.key == key).unwrap()];
        (s.request, s.action)
    }
}

fn run_with(
    conditions: &[ConditionRow<'_>],
    properties: &[(&'static str, &'static str)],
    installed: &[(&str, State)],
) -> Result<Run, CostError> {
    let tables = Tables { features: FEATURES, conditions, components: COMPONENTS, links: LINKS };
    let state = |key: &str| installed.iter().find(|(k, _)| *k == key).map_or(Absent, |(_, s)| *s);
    let mut features: Vec<Selection> =
        FEATURES.iter().map(|f| Selection { installed: state(f.key), ..Selection::default() }).collect();
    let mut components: Vec<Selection> =
        COMPONENTS.iter().map(|c| Selection { installed: state(c.key), ..Selection::default() }).collect();
    cost(&tables, &Mock::with(properties), &mut features, &mut components)?;
    Ok(Run { features, components })
}

fn run(properties: &[(&'static str, &'static str)]) -> Run {
    run_with(&[], properties, &[]).unwrap()
}

#[test]
fn install_level_property() {
    // "If no value is specified, the install level defaults to 1."
    assert_eq!(install_level(&Mock::default()), 1);
    assert_eq!(install_level(&Mock::with(&[("INSTALLLEVEL", "3")])), 3);
    assert_eq!(install_level(&Mock::with(&[("INSTALLLEVEL", "32767")])), 32_767);
    // Inferred: outside 1 to 32,767, or not an integer, is 1.
    for bad in ["0", "32768", "-1", "x"] {
        assert_eq!(install_level(&Mock::with(&[("INSTALLLEVEL", bad)])), 1, "{bad}");
    }
}

#[test]
fn a_fresh_install_selects_by_level_and_attributes() {
    let r = run(&[]);
    // "A feature is installed only if the feature level value is less than
    // or equal to the current install level."
    assert_eq!(r.feature("Main"), (Local, Local));
    assert_eq!(r.feature("Docs"), (Absent, Unknown));
    // "An install level of 0 (zero) disables the item".
    assert_eq!(r.feature("Extras"), (Absent, Unknown));
    // Favor source; follow the parent; favor advertise.
    assert_eq!(r.feature("Tools"), (Source, Source));
    assert_eq!(r.feature("Child"), (Source, Source));
    assert_eq!(r.feature("Adv"), (Advertised, Advertised));
    // Local only, either, source only.
    assert_eq!(r.component("Core"), (Local, Local));
    assert_eq!(r.component("Tool"), (Source, Source));
    assert_eq!(r.component("SrcOnly"), (Source, Source));
    assert_eq!(r.component("Manual"), (Absent, Unknown));
    // "If two or more features refer to the same component, then that
    // component is selected for installation if any of the associated
    // features are selected."
    assert_eq!(r.component("Shared"), (Local, Local));
    // An Optional component of a source feature is a source component;
    // Shared is local only (Attributes 0) whatever its features favor.
    let r = run(&[("INSTALLLEVEL", "3")]);
    assert_eq!(r.feature("Docs"), (Local, Local));
    assert_eq!(r.component("Manual"), (Local, Local));
}

#[test]
fn the_condition_table_sets_levels() {
    let rows = [
        ConditionRow { feature: "Docs", level: 1, condition: "WANTDOCS" },
        ConditionRow { feature: "Main", level: 0, condition: "NOMAIN" },
        // "Any expression in the Condition table that attempts to check the
        // installed state of a feature or component always evaluates to
        // false."
        ConditionRow { feature: "Tools", level: 0, condition: "NOT (!Main=3)" },
    ];
    let r = run_with(&rows, &[("WANTDOCS", "1")], &[]).unwrap();
    assert_eq!(r.feature("Docs"), (Local, Local));
    assert_eq!(r.feature("Tools"), (Source, Source));
    let r = run_with(&rows, &[("NOMAIN", "1")], &[]).unwrap();
    // "If the parent feature is not selected, then this feature is not
    // installed."
    assert_eq!(r.feature("Main"), (Absent, Unknown));
    assert_eq!(r.feature("Tools"), (Absent, Unknown));
    assert_eq!(r.feature("Child"), (Absent, Unknown));
    assert_eq!(r.component("Core"), (Absent, Unknown));
    // Skipped when a request property is set.
    let r = run_with(&rows, &[("NOMAIN", "1"), ("ADDLOCAL", "Main")], &[]).unwrap();
    assert_eq!(r.feature("Main"), (Local, Local));
    let bad = [ConditionRow { feature: "Main", level: 0, condition: "AND" }];
    assert_eq!(run_with(&bad, &[], &[]).err(), Some(CostError::BadCondition { table: "Condition", row: 0 }));
    let unknown = [ConditionRow { feature: "Nope", level: 0, condition: "1" }];
    assert_eq!(run_with(&unknown, &[], &[]).err(), Some(CostError::UnknownKey { table: "Condition", row: 0 }));
}

#[test]
fn addlocal_all_installs_every_enabled_feature() {
    // "setting ADDLOCAL=ALL installs all features locally regardless of the
    // value of the INSTALLLEVEL property. If the value of the Level column
    // in the Feature table is 0, that feature is not installed".
    let r = run(&[("ADDLOCAL", "ALL")]);
    for key in ["Main", "Docs", "Tools", "Child", "Adv"] {
        assert_eq!(r.feature(key), (Local, Local), "{key}");
    }
    assert_eq!(r.feature("Extras"), (Absent, Unknown));
    assert_eq!(r.component("Tool"), (Local, Local));
    // "If the SourceOnly bit flag is set ... that component is installed
    // as run from source."
    assert_eq!(r.component("SrcOnly"), (Source, Source));
}

#[test]
fn requests_name_features_and_raise_their_parents() {
    let r = run(&[("ADDLOCAL", "Docs")]);
    // "if a child feature is installed, its parent feature is also
    // installed." The others are not selected by level.
    assert_eq!(r.feature("Docs"), (Local, Local));
    assert_eq!(r.feature("Main"), (Local, Local));
    assert_eq!(r.feature("Tools"), (Absent, Unknown));
    assert_eq!(r.feature("Child"), (Absent, Unknown));
    let r = run(&[("ADDLOCAL", "Main,Tools")]);
    assert_eq!(r.feature("Tools"), (Local, Local));
    // Not named, it follows its parent.
    assert_eq!(r.feature("Child"), (Local, Local));
    // Disallow advertise refuses ADVERTISE.
    let r = run(&[("ADVERTISE", "Adv,Main")]);
    assert_eq!(r.feature("Adv"), (Absent, Unknown));
    assert_eq!(r.feature("Main"), (Advertised, Advertised));
    // An advertised feature installs no components.
    assert_eq!(r.component("Core"), (Absent, Unknown));
    // ADDDEFAULT takes the feature's own choice.
    let r = run(&[("ADDDEFAULT", "Main,Tools")]);
    assert_eq!(r.feature("Tools"), (Source, Source));
}

#[test]
fn later_properties_override_earlier_ones() {
    // "ADDLOCAL=ALL, ADDSOURCE = MyFeature, all the features are first set
    // to run-local and then MyFeature is set to run-from-source."
    let r = run(&[("ADDLOCAL", "ALL"), ("ADDSOURCE", "Docs")]);
    assert_eq!(r.feature("Docs"), (Source, Source));
    assert_eq!(r.feature("Main"), (Local, Local));
    // "ADDSOURCE=ALL, ADDLOCAL=MyFeature, first MyFeature is set to
    // run-local, and then when ADDSOURCE=ALL is evaluated, all features
    // (including MyFeature) are reset to run-from-source."
    let r = run(&[("ADDSOURCE", "ALL"), ("ADDLOCAL", "Main")]);
    assert_eq!(r.feature("Main"), (Source, Source));
    // REMOVE comes after ADDLOCAL.
    let r = run(&[("ADDLOCAL", "ALL"), ("REMOVE", "Tools")]);
    assert_eq!(r.feature("Tools"), (Absent, Unknown));
    assert_eq!(r.feature("Child"), (Absent, Unknown));
    // A parent REMOVE names is not raised by its child, which goes too.
    let r = run(&[("ADDLOCAL", "Docs"), ("REMOVE", "Main")]);
    assert_eq!(r.feature("Main"), (Absent, Unknown));
    assert_eq!(r.feature("Docs"), (Absent, Unknown));
}

#[test]
fn maintenance_keeps_installed_features_and_removes_them_on_request() {
    let installed = [
        ("Main", Local),
        ("Docs", Local),
        ("Core", Local),
        ("Manual", Local),
        ("Cond", Local),
        ("Perm", Local),
        ("Trans", Local),
    ];
    // No request: installed features keep their state, with no action.
    let r = run_with(&[], &[("DISABLE", "1")], &installed).unwrap();
    assert_eq!(r.feature("Main"), (Local, Unknown));
    assert_eq!(r.feature("Docs"), (Local, Unknown));
    assert_eq!(r.component("Core"), (Local, Unknown));
    // "unless the Transitive bit in the Attributes column is set for a
    // component, the component remains enabled once installed even if the
    // conditional statement ... later evaluates to False".
    assert_eq!(r.component("Cond"), (Local, Unknown));
    assert_eq!(r.component("Trans"), (Absent, Absent));
    // REMOVE=ALL removes all but the permanent component.
    let r = run_with(&[], &[("REMOVE", "ALL")], &installed).unwrap();
    assert_eq!(r.feature("Main"), (Absent, Absent));
    assert_eq!(r.component("Core"), (Absent, Absent));
    // "If this bit is set, the installer does not remove the component
    // during an uninstall."
    assert_eq!(r.component("Perm"), (Local, Unknown));
}

#[test]
fn component_conditions_read_feature_states() {
    // "The Condition column in the Component table accepts conditional
    // expressions containing references to the installed states of
    // features and components."
    let r = run(&[("DISABLE", "1")]);
    assert_eq!(r.component("Cond"), (Absent, Unknown));
    assert_eq!(r.component("Trans"), (Absent, Unknown));
    let components = [component("C", 0, Some("&Main=3 AND ?C=2"))];
    let tables = Tables { features: FEATURES, conditions: &[], components: &components, links: &[link("Main", "C")] };
    let mut f = std::vec![Selection { installed: Absent, ..Selection::default() }; FEATURES.len()];
    let mut c = [Selection { installed: Absent, ..Selection::default() }];
    cost(&tables, &Mock::default(), &mut f, &mut c).unwrap();
    assert_eq!(c[0].request, Local);
    let components = [component("C", 0, Some("&Main="))];
    let tables = Tables { components: &components, ..tables };
    assert_eq!(
        cost(&tables, &Mock::default(), &mut f, &mut c),
        Err(CostError::BadCondition { table: "Component", row: 0 })
    );
}

#[test]
fn bad_requests_and_tables() {
    assert_eq!(
        run_with(&[], &[("ADDLOCAL", "Nope")], &[]).err(),
        Some(CostError::UnknownRequest { property: "ADDLOCAL" })
    );
    assert_eq!(
        run_with(&[], &[("ADDLOCAL", "main")], &[]).err(),
        Some(CostError::UnknownRequest { property: "ADDLOCAL" })
    );
    // Not applied yet: the install fails visibly.
    assert_eq!(
        run_with(&[], &[("REINSTALL", "ALL")], &[]).err(),
        Some(CostError::Unsupported { property: "REINSTALL" })
    );
    // Preselected with no request: nothing is selected by level.
    let r = run(&[("Preselected", "1")]);
    assert_eq!(r.feature("Main"), (Absent, Unknown));
    let tables = Tables { features: FEATURES, conditions: &[], components: COMPONENTS, links: LINKS };
    let mut short = [Selection::default(); 1];
    assert_eq!(cost(&tables, &Mock::default(), &mut short, &mut []), Err(CostError::Mismatch));
    let bad_link = [link("Main", "Nope")];
    let tables = Tables { features: FEATURES, conditions: &[], components: &[], links: &bad_link };
    let mut f = [Selection::default(); 6];
    assert_eq!(
        cost(&tables, &Mock::default(), &mut f, &mut []),
        Err(CostError::UnknownKey { table: "FeatureComponents", row: 0 })
    );
}

#[test]
fn feature_trees_are_at_most_16_deep() {
    // "The maximum depth of any feature is 16. An error 2701 results".
    const KEYS: [&str; 18] = [
        "f0", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13", "f14", "f15", "f16",
        "f17",
    ];
    let chain: Vec<FeatureRow<'_>> =
        (0..18).map(|i| feature(KEYS[i], if i == 0 { None } else { Some(KEYS[i - 1]) }, 1, 0)).collect();
    let mut f = std::vec![Selection::default(); 17];
    let tables = Tables { features: &chain[..17], ..Tables::default() };
    assert_eq!(cost(&tables, &Mock::default(), &mut f, &mut []), Ok(()));
    let mut f = std::vec![Selection::default(); 18];
    let tables = Tables { features: &chain, ..Tables::default() };
    assert_eq!(cost(&tables, &Mock::default(), &mut f, &mut []), Err(CostError::TooDeep { row: 17 }));
    let cycle = [feature("A", Some("B"), 1, 0), feature("B", Some("A"), 1, 0)];
    let tables = Tables { features: &cycle, ..Tables::default() };
    let mut f = [Selection::default(); 2];
    assert_eq!(cost(&tables, &Mock::default(), &mut f, &mut []), Err(CostError::TooDeep { row: 0 }));
    let orphan = [feature("A", Some("Nope"), 1, 0)];
    let tables = Tables { features: &orphan, ..Tables::default() };
    let mut f = [Selection::default(); 1];
    assert_eq!(
        cost(&tables, &Mock::default(), &mut f, &mut []),
        Err(CostError::UnknownKey { table: "Feature", row: 0 })
    );
}

#[test]
fn a_program_sets_a_features_state() {
    let tables = Tables { features: FEATURES, conditions: &[], components: COMPONENTS, links: LINKS };
    let at = |key: &str| FEATURES.iter().position(|f| f.key == key).unwrap();
    let env = Mock::default();
    let mut r = run(&[]);
    let set = |r: &mut Run, key: &str, state| {
        select(&tables, &env, &mut r.features, &mut r.components, at(key), state).unwrap();
    };
    set(&mut r, "Docs", Some(Local));
    assert_eq!(r.feature("Docs"), (Local, Local));
    assert_eq!(r.component("Manual"), (Local, Local));
    // The child that follows its parent.
    set(&mut r, "Tools", Some(Local));
    assert_eq!(r.feature("Child"), (Local, Local));
    // Without its parent a child goes; a child asked for brings it back.
    set(&mut r, "Main", Some(Absent));
    assert_eq!((r.feature("Docs"), r.feature("Child")), ((Absent, Unknown), (Absent, Unknown)));
    assert_eq!(r.component("Core"), (Absent, Unknown));
    set(&mut r, "Tools", None);
    assert_eq!((r.feature("Main"), r.feature("Tools")), ((Source, Source), (Source, Source)));
    assert_eq!(r.feature("Docs"), (Absent, Unknown));
    // Level 0.
    set(&mut r, "Extras", Some(Local));
    assert_eq!(r.feature("Extras"), (Absent, Unknown));
}

/// Learn's rules of `MsiGetFeatureValidStates`, its example first.
#[test]
fn a_features_attributes_and_components_say_what_it_can_be() {
    let feature = |key, parent, attributes| FeatureRow { key, parent, level: 1, attributes };
    let features = [
        feature("Feature1", None, 0),
        feature("Empty", None, 0),
        feature("Fixed", None, 0x8 | 0x10),
        feature("Child", Some("Feature1"), 0x2),
    ];
    let component = |key, attributes| ComponentRow { key, attributes, condition: None };
    let components = [component("Local", 0), component("Source", 1), component("Either", 2)];
    let of = |links: &[FeatureComponent<'_>], row, selections: &[Selection; 4], in_cabinet: &[usize]| {
        let tables = Tables { features: &features, conditions: &[], components: &components, links };
        valid_states(&tables, selections, row, |c| in_cabinet.contains(&c))
    };
    let none = [Selection::default(); 4];
    let link = |feature, component| FeatureComponent { feature, component };
    let (advertised, absent, local, source) = (2, 4, 8, 16);
    assert_eq!(of(&[link("Feature1", "Local")], 0, &none, &[]), 14);
    assert_eq!(of(&[], 1, &none, &[]), advertised | absent | local | source);
    assert_eq!(of(&[link("Feature1", "Source")], 0, &none, &[]), advertised | absent | source);
    assert_eq!(of(&[link("Feature1", "Either")], 0, &none, &[]), advertised | absent | local | source);
    // Not from the source when a file is in a cabinet.
    assert_eq!(of(&[link("Feature1", "Either")], 0, &none, &[2]), advertised | absent | local);
    assert_eq!(of(&[link("Fixed", "Local")], 2, &none, &[]), local);
    // One that follows its parent.
    let mut parent = none;
    parent[0].action = State::Local;
    assert_eq!(of(&[link("Child", "Either")], 3, &parent, &[]), absent | local);
}
