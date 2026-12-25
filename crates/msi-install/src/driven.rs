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
use crate::session::{Init, Session, State};
use crate::{Alloc, ERROR_INSTALL_FAILURE, ERROR_SUCCESS, Machine, Package};

/// `ERROR_INVALID_PARAMETER`.
const ERROR_INVALID_PARAMETER: u32 = 87;
/// `ERROR_UNKNOWN_FEATURE`.
const ERROR_UNKNOWN_FEATURE: u32 = 1606;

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
    // INSTALLSTATE_DEFAULT is the feature's own choice.
    let wanted = match wanted {
        1 => Some(InstallState::Advertised),
        2 => Some(InstallState::Absent),
        3 => Some(InstallState::Local),
        4 => Some(InstallState::Source),
        5 => None,
        _ => return ERROR_INVALID_PARAMETER,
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

#[cfg(test)]
mod tests;
