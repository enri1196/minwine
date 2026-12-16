//! The Sequence and Condition rules of "InstallExecuteSequence Table".

extern crate std;

use super::{BadActionData, DuplicateTermination, Step, Termination, check, order, runs, terminal};
use crate::tests::Mock;

const fn step(action: &'static str, sequence: Option<i32>) -> Step<'static> {
    Step { action, condition: None, sequence }
}

const STEPS: &[Step<'static>] = &[
    step("InstallFinalize", Some(6600)),
    step("CostInitialize", Some(800)),
    step("ExitDialog", Some(-1)),
    step("Never", None),
    step("Zero", Some(0)),
    step("Other", Some(-7)),
    step("InstallValidate", Some(1400)),
    step("FileCost", Some(900)),
    step("Same", Some(900)),
    step("FatalError", Some(-3)),
];

#[test]
fn positive_sequences_run_in_order() {
    let mut out = [usize::MAX; 10];
    let n = order(STEPS, &mut out).unwrap();
    let actions: std::vec::Vec<_> = out[..n].iter().map(|&i| STEPS[i].action).collect();
    // "Zero, all other negative numbers, or a Null value indicate that the
    // action is never run." Equal sequences keep the table's order
    // (inferred).
    assert_eq!(actions, ["CostInitialize", "FileCost", "Same", "InstallValidate", "InstallFinalize"]);
    // A short buffer: the length needed, nothing written.
    let mut short = [usize::MAX; 2];
    assert_eq!(order(STEPS, &mut short), Err(5));
    assert_eq!(short, [usize::MAX; 2]);
    assert_eq!(order(&[], &mut []), Ok(0));
}

#[test]
fn termination_flags() {
    assert_eq!(Termination::ALL.map(Termination::value), [-1, -2, -3, -4]);
    assert_eq!(terminal(STEPS, Termination::Success), Some(2));
    assert_eq!(terminal(STEPS, Termination::Failure), Some(9));
    assert_eq!(terminal(STEPS, Termination::UserExit), None);
    assert_eq!(check(STEPS), Ok(()));
    // "Each termination flag (negative value) can be used with no more than
    // one action."
    let twice = [step("A", Some(-2)), step("B", Some(5)), step("C", Some(-2))];
    assert_eq!(check(&twice), Err(DuplicateTermination { flag: Termination::UserExit, row: 2 }));
}

#[test]
fn conditions_decide_whether_a_step_runs() {
    let env = Mock::with(&[("Installed", "1")]);
    let with = |condition| Step { action: "A", condition, sequence: Some(1) };
    assert_eq!(runs(&with(None), &env), Ok(true));
    assert_eq!(runs(&with(Some("")), &env), Ok(true));
    assert_eq!(runs(&with(Some("NOT Installed")), &env), Ok(false));
    assert_eq!(runs(&with(Some("Installed")), &env), Ok(true));
    // "If the expression syntax is invalid, then the sequence terminates,
    // returning iesBadActionData."
    assert_eq!(runs(&with(Some("Installed AND")), &env), Err(BadActionData));
}
