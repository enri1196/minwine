//! The order of a sequence table (Microsoft's "InstallExecuteSequence
//! Table"; the other sequence tables share its columns).
//!
//! The documented rules:
//! - A positive Sequence is the action's position. Zero, null and
//!   negative values other than the termination flags mean the action
//!   never runs.
//! - The termination flags run an action when the installer ends that
//!   way: -1 success, -2 user exit, -3 fatal error, -4 suspend. Each flag
//!   is used by at most one action.
//! - A false Condition skips the action; an invalid one ends the sequence
//!   with `iesBadActionData`.
//!
//! Inferred, not stated (D922): actions with the same Sequence run in the
//! table's order; a blank Condition is no condition.

use crate::Env;
use crate::condition::{Outcome, evaluate};

/// One row of a sequence table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step<'a> {
    pub action: &'a str,
    pub condition: Option<&'a str>,
    pub sequence: Option<i32>,
}

/// The termination flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Termination {
    /// `msiDoActionStatusSuccess` (-1).
    Success,
    /// `msiDoActionStatusUserExit` (-2).
    UserExit,
    /// `msiDoActionStatusFailure` (-3).
    Failure,
    /// `msiDoActionStatusSuspend` (-4).
    Suspend,
}

impl Termination {
    pub const ALL: [Termination; 4] =
        [Termination::Success, Termination::UserExit, Termination::Failure, Termination::Suspend];

    pub const fn value(self) -> i32 {
        match self {
            Termination::Success => -1,
            Termination::UserExit => -2,
            Termination::Failure => -3,
            Termination::Suspend => -4,
        }
    }
}

/// A termination flag used by two actions: the flag and the second row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuplicateTermination {
    pub flag: Termination,
    pub row: usize,
}

/// Check that each termination flag is used at most once.
pub fn check(steps: &[Step<'_>]) -> Result<(), DuplicateTermination> {
    for flag in Termination::ALL {
        let mut rows = steps.iter().enumerate().filter(|(_, s)| s.sequence == Some(flag.value()));
        rows.next();
        if let Some((row, _)) = rows.next() {
            return Err(DuplicateTermination { flag, row });
        }
    }
    Ok(())
}

/// Write the rows that run in sequence order into `out`, and return how
/// many there are. When `out` is too short, nothing is written and the
/// error is the length needed.
pub fn order(steps: &[Step<'_>], out: &mut [usize]) -> Result<usize, usize> {
    let runs = |s: &Step<'_>| s.sequence.is_some_and(|n| n > 0);
    let count = steps.iter().filter(|s| runs(s)).count();
    if out.len() < count {
        return Err(count);
    }
    // An insertion sort: stable, and the tables are short.
    for (len, (row, step)) in steps.iter().enumerate().filter(|(_, s)| runs(s)).enumerate() {
        let key = step.sequence;
        let mut at = len;
        while at > 0 && steps[out[at - 1]].sequence > key {
            out[at] = out[at - 1];
            at -= 1;
        }
        out[at] = row;
    }
    Ok(count)
}

/// The row that runs when the installer ends with `flag`.
pub fn terminal(steps: &[Step<'_>], flag: Termination) -> Option<usize> {
    steps.iter().position(|s| s.sequence == Some(flag.value()))
}

/// An action's condition was not a valid statement (`iesBadActionData`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadActionData;

/// Whether `step` runs now.
pub fn runs(step: &Step<'_>, env: &dyn Env) -> Result<bool, BadActionData> {
    match step.condition.map_or(Outcome::None, |c| evaluate(c, env)) {
        Outcome::True | Outcome::None => Ok(true),
        Outcome::False => Ok(false),
        Outcome::Error => Err(BadActionData),
    }
}

#[cfg(test)]
mod tests;
