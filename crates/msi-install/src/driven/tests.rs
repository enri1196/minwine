//! A program's own steps over the fixture package.

use std::alloc::System;

use super::{Run, open, run, set_feature_state};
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
