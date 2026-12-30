//! A session a program opens and drives itself (`MsiOpenPackage`,
//! `MsiDoAction`, `MsiSequence`, `MsiSetFeatureState`, D1198), where
//! [`actions::install`](crate::actions::install) runs a whole install.
//!
//! Between the calls the session is its [`State`]. An install script is not
//! kept: `INSTALL` runs the execute sequence from its start to its end, and
//! the actions that write to a script fail outside it.

use msi_engine::State as InstallState;
use msi_engine::cost::{self, CostError};

use crate::actions::{self, Stop};
use crate::session::{Costed, File, Init, Session, State};
use crate::{Alloc, ERROR_FUNCTION_NOT_CALLED, ERROR_INSTALL_FAILURE, ERROR_SUCCESS, Machine, Package, Text, as_str};

/// `ERROR_INVALID_PARAMETER`.
const ERROR_INVALID_PARAMETER: u32 = 87;
/// `ERROR_UNKNOWN_FEATURE`.
const ERROR_UNKNOWN_FEATURE: u32 = 1606;
/// `ERROR_UNKNOWN_COMPONENT`.
const ERROR_UNKNOWN_COMPONENT: u32 = 1607;

/// What a program asks a session to run.
#[derive(Clone, Copy, Debug)]
pub enum Run<'a> {
    /// `MsiDoAction`: a standard or custom action, or `INSTALL`.
    Action(&'a str),
    /// `MsiSequence`: a sequence table.
    Sequence(&'a str),
}

/// The state of a session over `package`, with the properties of `init`; no
/// action has run. Or the Windows error.
pub fn open<A: Alloc>(
    a: A,
    package: &mut dyn Package<A>,
    machine: &mut dyn Machine<A>,
    init: &Init<'_>,
) -> Result<State<A>, u32> {
    let mut s = Session::new(a, package, machine);
    actions::prepare(&mut s, init).map_err(|Stop(code)| code)?;
    Ok(s.state)
}

/// Run `what` over `state`: the state after it, and the Windows error;
/// `ERROR_FUNCTION_NOT_CALLED` for an action the package does not have.
pub fn run<A: Alloc>(
    a: A,
    state: State<A>,
    package: &mut dyn Package<A>,
    machine: &mut dyn Machine<A>,
    what: Run<'_>,
) -> (State<A>, u32) {
    let mut s = Session::new(a, package, machine);
    s.state = state;
    let r = match what {
        // The top-level action: its UI sequence is not run (D925).
        Run::Action("INSTALL") => actions::run_sequence(&mut s, "InstallExecuteSequence"),
        Run::Sequence(table) => actions::run_sequence(&mut s, table),
        Run::Action(name) => {
            s.log(&["Action start: ", name, "."]);
            let r = actions::find_action(&mut s, name);
            crate::custom::wait_pending(&mut s);
            s.log(&["Action ended: ", name, if r.is_ok() { ". Return value 1." } else { ". Return value 3." }]);
            match r {
                Ok(()) if s.script.is_some() => {
                    s.log(&[name, ": minwine keeps no install script between a program's actions (D1198)"]);
                    Err(Stop(ERROR_INSTALL_FAILURE))
                }
                r => r,
            }
        }
    };
    (s.state, r.map_or_else(|Stop(code)| code, |()| ERROR_SUCCESS))
}

/// `MsiSetFeatureState`: ask for `INSTALLSTATE` `state` of feature `key`,
/// after `CostFinalize`: the features above and below it and the components
/// follow. The Windows error.
pub fn set_feature_state<A: Alloc>(state: &mut State<A>, key: &str, wanted: i32) -> u32 {
    let wanted = match wanted_state(wanted) {
        Ok(w) => w,
        Err(e) => return e,
    };
    let found = state.costed.as_ref().filter(|c| c.finalized);
    let Some(i) = found.and_then(|c| c.features.iter().position(|f| f.key.as_slice() == key.as_bytes())) else {
        return ERROR_UNKNOWN_FEATURE;
    };
    let (mut features, mut components) = state.selections();
    let r: Result<(), CostError> =
        actions::with_tables(state, |tables, env| cost::select(tables, env, &mut features, &mut components, i, wanted));
    match r {
        Ok(()) => {
            state.store_selections(&features, &components);
            ERROR_SUCCESS
        }
        Err(_) => ERROR_INSTALL_FAILURE,
    }
}

/// `MsiGetFeatureValidStates` after `CostFinalize`: bits `1 << INSTALLSTATE`,
/// or the Windows error.
pub fn valid_states<A: Alloc>(state: &State<A>, key: &str) -> Result<u32, u32> {
    let costed = state.costed.as_ref().filter(|c| c.finalized).ok_or(ERROR_UNKNOWN_FEATURE)?;
    let row = costed.features.iter().position(|f| f.key.as_slice() == key.as_bytes()).ok_or(ERROR_UNKNOWN_FEATURE)?;
    let in_cabinet = |c| costed.files.iter().any(|f| f.component == c && f.is_compressed(costed.compressed));
    let (features, _) = state.selections();
    Ok(actions::with_tables(state, |tables, _| cost::valid_states(tables, &features, row, in_cabinet)))
}

/// Which features `MsiGetFeatureCost` counts beside the one it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostTree {
    SelfOnly,
    Children,
    Parents,
}

/// The units of the costs.
const BLOCK: i64 = 512;

/// What the files of component `row` take on the disk.
fn blocks<A: Alloc>(costed: &Costed<A>, row: usize) -> i64 {
    let size = |f: &File<A>| (i64::from(f.size.max(0)) + BLOCK - 1) / BLOCK;
    costed.files.iter().filter(|f| f.component == row).map(size).sum()
}

/// What giving component `row` the `INSTALLSTATE` `wanted` takes on the disk:
/// its files' blocks when it comes there, as many less when it goes, else 0
/// (inferred: Learn has the unit, and that a removal has a cost too).
fn component_blocks<A: Alloc>(costed: &Costed<A>, row: usize, wanted: InstallState) -> i64 {
    let is_there = costed.components[row].selection.installed == InstallState::Local;
    match (is_there, wanted == InstallState::Local) {
        (false, true) => blocks(costed, row),
        (true, false) => -blocks(costed, row),
        _ => 0,
    }
}

/// An `INSTALLSTATE` as a program asks for one; [`None`] for the feature's own
/// choice.
fn wanted_state(wanted: i32) -> Result<Option<InstallState>, u32> {
    Ok(match wanted {
        1 => Some(InstallState::Advertised),
        2 => Some(InstallState::Absent),
        3 => Some(InstallState::Local),
        4 => Some(InstallState::Source),
        5 => None,
        _ => return Err(ERROR_INVALID_PARAMETER),
    })
}

/// `MsiGetFeatureCost` after `CostFinalize`: the blocks of 512 bytes that the
/// components of feature `key`, and of those `tree` adds, take in the
/// `INSTALLSTATE` `wanted`. A component of several features counts once.
pub fn feature_cost<A: Alloc>(state: &State<A>, key: &str, tree: CostTree, wanted: i32) -> Result<i32, u32> {
    let costed = state.costed.as_ref().filter(|c| c.finalized).ok_or(ERROR_UNKNOWN_FEATURE)?;
    // A default is local but for a feature that favors its source.
    let wanted = wanted_state(wanted)?.unwrap_or(InstallState::Local);
    let of = |key: &[u8]| costed.features.iter().position(|f| f.key.as_slice() == key);
    let named = of(key.as_bytes()).ok_or(ERROR_UNKNOWN_FEATURE)?;
    // `CostFinalize` has checked that the features above end.
    let parent = |i: &usize| costed.features[*i].parent.as_ref().and_then(|p| of(p));
    let is_above = |above: usize, i: usize| core::iter::successors(Some(i), parent).any(|x| x == above);
    let counts = |feature: &str| {
        of(feature.as_bytes()).is_some_and(|i| match tree {
            CostTree::SelfOnly => i == named,
            CostTree::Children => is_above(named, i),
            CostTree::Parents => is_above(i, named),
        })
    };
    let total: i64 = actions::with_tables(state, |tables, _| {
        let is_in = |c: &str| tables.links.iter().any(|l| l.component == c && counts(l.feature));
        let rows = tables.components.iter().enumerate().filter(|(_, c)| is_in(c.key));
        rows.map(|(i, _)| component_blocks(costed, i, wanted)).sum()
    });
    Ok(total.clamp(i32::MIN.into(), i32::MAX.into()) as i32)
}

/// `MsiEnumComponentCosts` of component `key`, whose files are all on one
/// drive: that drive (`C:`) and the blocks.
pub fn component_cost<A: Alloc>(state: &State<A>, key: &str, wanted: i32) -> Result<(Text<A>, i32), u32> {
    let costed = state.costed.as_ref().filter(|c| c.finalized).ok_or(ERROR_FUNCTION_NOT_CALLED)?;
    let wanted = wanted_state(wanted)?.unwrap_or(InstallState::Local);
    let (row, component) = state.component(key).ok_or(ERROR_UNKNOWN_COMPONENT)?;
    let mut drive = state.directory_path(as_str(&component.directory)).ok_or(ERROR_INSTALL_FAILURE)?;
    drive.truncate(2);
    Ok((drive, component_blocks(costed, row, wanted).clamp(i32::MIN.into(), i32::MAX.into()) as i32))
}

#[cfg(test)]
mod tests;
