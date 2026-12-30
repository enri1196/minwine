//! A program's own steps over the fixture package.

use std::alloc::System;

use super::{CostTree, Run, component_cost, feature_cost, open, run, set_feature_state, valid_states};
use crate::session::State;
use crate::tests::{Fake, Fixture, init};
use crate::{ERROR_FUNCTION_NOT_CALLED, ERROR_INSTALL_FAILURE};

const EXTRA: &str = "C:\\Program Files\\Minwine Fixture\\extra.txt";
const APP: &str = "C:\\Program Files\\Minwine Fixture\\app.txt";

/// Open the fixture and run `steps`, which must succeed.
fn session(m: &mut Fake, steps: &[&str]) -> State<System> {
    let mut package = Fixture::open();
    let mut state = open(System, &mut package, m, &init("")).unwrap();
    for name in steps {
        let (s, r) = run(System, state, &mut package, m, Run::Action(name));
        assert_eq!(r, 0, "{name}");
        state = s;
    }
    state
}

const COSTING: &[&str] = &["CostInitialize", "FileCost", "CostFinalize"];

fn feature(s: &State<System>, key: &str) -> (i32, i32) {
    let f = s.costed.as_ref().unwrap().features.iter().find(|f| f.key == key.as_bytes()).unwrap();
    (f.selection.installed.value(), f.selection.action.value())
}

#[test]
fn a_program_costs_selects_and_installs() {
    let mut m = Fake::windows();
    let before = m.state();
    let mut s = session(&mut m, COSTING);
    assert_eq!(m.state(), before, "costing changes nothing");
    // Above INSTALLLEVEL: absent, and no action.
    assert_eq!(feature(&s, "Extra"), (2, -1));
    assert_eq!(set_feature_state(&mut s, "Extra", 3), 0);
    assert_eq!(feature(&s, "Extra"), (2, 3));
    assert_eq!(set_feature_state(&mut s, "NoSuchFeature", 3), 1606);
    assert_eq!(set_feature_state(&mut s, "Extra", 9), 87);
    assert_eq!(set_feature_state(&mut s, "Extra", 2), 0);
    assert_eq!(feature(&s, "Extra"), (2, -1));
    let mut package = Fixture::open();
    // A program names the features to the install as properties do.
    s.set("ADDLOCAL", "ALL");
    let (_, r) = run(System, s, &mut package, &mut m, Run::Action("INSTALL"));
    assert_eq!(r, 0);
    assert!(m.file(APP).is_some() && m.file(EXTRA).is_some());
}

/// The fixture's files are in a cabinet, so no feature runs from its source.
#[test]
fn a_program_asks_what_features_can_be_and_cost() {
    let mut m = Fake::windows();
    let mut s = session(&mut m, COSTING);
    let (local, absent, advertised) = (1 << 3, 1 << 2, 1 << 1);
    assert_eq!(valid_states(&s, "Extra"), Ok(local | absent | advertised));
    assert_eq!(valid_states(&s, "NoSuchFeature"), Err(1606));
    let blocks = |s: &State<System>, name: &str| {
        let f = &s.costed.as_ref().unwrap().files;
        f.iter().filter(|f| f.name.ends_with(name.as_bytes())).map(|f| (f.size + 511) / 512).sum::<i32>()
    };
    let extra = blocks(&s, "extra.txt");
    assert!(extra > 0);
    assert_eq!(feature_cost(&s, "Extra", CostTree::SelfOnly, 3), Ok(extra));
    // Not there: nothing to free.
    assert_eq!(feature_cost(&s, "Extra", CostTree::SelfOnly, 2), Ok(0));
    assert_eq!(feature_cost(&s, "Extra", CostTree::SelfOnly, 7), Err(87));
    assert_eq!(feature_cost(&s, "NoSuchFeature", CostTree::SelfOnly, 3), Err(1606));
    let component = {
        let c = s.costed.as_ref().unwrap();
        let f = c.files.iter().find(|f| f.name.ends_with(b"extra.txt")).unwrap();
        std::string::String::from_utf8(c.components[f.component].key.to_vec()).unwrap()
    };
    let of = |s: &State<System>, wanted| component_cost(s, &component, wanted).map(|(d, n)| (d.to_vec(), n));
    assert_eq!(of(&s, 3), Ok((b"C:".to_vec(), extra)));
    assert_eq!(component_cost(&s, "NoSuchComponent", 3).map(|_| ()), Err(1607));
    // One that is there costs nothing, and gives its room back.
    for c in &mut s.costed.as_mut().unwrap().components {
        c.selection.installed = msi_engine::State::Local;
    }
    assert_eq!((of(&s, 3).unwrap().1, of(&s, 2).unwrap().1), (0, -extra));
    assert_eq!(feature_cost(&s, "Extra", CostTree::Children, 2), Ok(-extra));
    let s = session(&mut m, &[]);
    assert_eq!((valid_states(&s, "Extra"), component_cost(&s, &component, 3).map(|_| ())), (Err(1606), Err(1626)));
}

#[test]
fn a_feature_has_no_state_before_costing() {
    let mut m = Fake::windows();
    let mut s = session(&mut m, &[]);
    assert_eq!(set_feature_state(&mut s, "Extra", 3), 1606);
}

#[test]
fn an_action_the_package_lacks_is_not_called() {
    let mut m = Fake::windows();
    let mut package = Fixture::open();
    let s = session(&mut m, &[]);
    let (s, r) = run(System, s, &mut package, &mut m, Run::Action("NoSuchAction"));
    assert_eq!(r, ERROR_FUNCTION_NOT_CALLED);
    let (_, r) = run(System, s, &mut package, &mut m, Run::Sequence("NoSuchTable"));
    assert_eq!(r, ERROR_INSTALL_FAILURE);
}

#[test]
fn a_script_is_not_kept_between_actions() {
    let mut m = Fake::windows();
    let mut package = Fixture::open();
    let before = m.state();
    let s = session(&mut m, COSTING);
    let (_, r) = run(System, s, &mut package, &mut m, Run::Action("InstallInitialize"));
    assert_eq!(r, ERROR_INSTALL_FAILURE);
    assert!(m.logged("keeps no install script"));
    assert_eq!(m.state(), before);
}

/// Learn: the action succeeds, valid or not, and sets `ProductID` for a valid key.
#[test]
fn a_product_id_template_does_not_stop_the_install() {
    let mut m = Fake::windows();
    let mut package = Fixture::open();
    let mut s = session(&mut m, &[]);
    s.set("PIDTemplate", "12345<###-%%%%%%%>@@@@@");
    let (mut s, r) = run(System, s, &mut package, &mut m, Run::Action("ValidateProductID"));
    assert_eq!((r, s.get("ProductID")), (0, ""));
    assert!(m.logged("there is no PIDKEY to validate"));
    s.set("PIDKEY", "123-4567890");
    let (_, r) = run(System, s, &mut package, &mut m, Run::Action("ValidateProductID"));
    assert_eq!(r, 0);
    assert!(m.logged("does not compare a PIDKEY"));
}
