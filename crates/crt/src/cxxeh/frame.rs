//! One frame's part of the search and unwind phases (D165, D168), for
//! either table format.
//!
//! The search finds the first handler of the first try block, in map
//! order, that covers the frame's state and catches the exception. It
//! returns what to do; the DLL then calls `RtlUnwindEx` or terminate. The
//! unwind runs the frame's unwind actions, through [`Env::call_action`],
//! from its state down to the target state.
//!
//! A frame's state is the state of the newest catch record for its
//! establisher frame, if there is one (a catch of this frame is running or
//! was left by an exception), and otherwise the state of its PC.

use super::throw::{CatchableType, Thrown};
use super::{Action, Kind, Mem, Result, Tables, TryBlock, read_u64};
use nt_types::abi::BuffPtr;

/// The frame being handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// `DISPATCHER_CONTEXT.ControlPc`.
    pub pc: u64,
    /// `DISPATCHER_CONTEXT.EstablisherFrame`.
    pub establisher: u64,
    /// The first byte of the frame's function entry.
    pub function_start: u64,
}

/// The exception being dispatched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exception {
    /// A C++ exception (a rethrow already replaced by the current one).
    Cxx(Thrown),
    /// Any other exception: only `catch (...)` without `/EHs` catches it.
    Other,
}

/// A match: where to unwind to and how to run the catch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catch {
    /// The frame the unwind stops at: this frame.
    pub target_frame: u64,
    /// The frame funclets receive in RDX and catch objects are relative to.
    pub root_frame: u64,
    pub funclet: u64,
    /// The catch object's address, if the handler has one.
    pub catch_object: Option<u64>,
    /// The matched catchable type (none for `catch (...)` or a structured
    /// exception).
    pub catchable: Option<CatchableType>,
    pub adjectives: u32,
    /// The target frame's state while the catch runs: the `toState` of the
    /// try block's `tryLow`.
    pub state: i32,
    /// FH4: where to continue when the funclet returns 0.
    pub continuation: Option<u64>,
}

/// What the search phase found in this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    ContinueSearch,
    Catch(Catch),
    /// A C++ exception would leave a noexcept frame.
    Terminate,
}

/// Where an unwind of this frame stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The frame is unwound through.
    PassThrough,
    /// This frame is the target and the state is known (vcruntime's
    /// consolidation record).
    State(i32),
    /// This frame is the target of another unwind: the state of this PC.
    Ip(u64),
}

/// What the frame algorithm needs from the DLL.
pub trait Env: Mem {
    /// The state of the newest catch record whose target is `frame`.
    fn record_state(&self, frame: u64) -> Option<i32>;
    /// Drop the unwound catch records whose target is `frame`.
    fn consume_records(&mut self, frame: u64);
    /// State saved by the interrupted handler, only on a collided unwind.
    fn collided_state(&self) -> Option<i32>;
    /// Save the next state before calling an action that may not return.
    fn save_unwind_state(&mut self, state: i32);
    /// Call an unwind action (through the guarded caller, D168).
    fn call_action(&mut self, action: Action, root_frame: u64);
}

/// Encode a next state in DISPATCHER_CONTEXT.ScopeIndex (D208).
/// Zero is reserved for a handler that has not started an action.
pub fn encode_unwind_state(state: i32) -> Result<u32> {
    if !(-1..super::MAX_ENTRIES as i32).contains(&state) {
        return Err(super::Error::Table("collided unwind state"));
    }
    Ok((state + 2) as u32)
}

/// Decode the interrupted handler's ScopeIndex, including terminal -1.
pub fn decode_unwind_state(index: u32) -> Result<Option<i32>> {
    if index > super::MAX_ENTRIES + 1 {
        return Err(super::Error::Table("collided unwind state"));
    }
    Ok(if index == 0 { None } else { Some(index as i32 - 2) })
}

/// The frame's kind and root frame; `None` for a cleanup funclet.
fn root<T: Tables, E: Env + ?Sized>(env: &E, t: &T, f: &Frame) -> Result<Option<(Kind, u64)>> {
    let kind = t.classify(env, f.function_start)?;
    let root = match kind {
        Kind::Parent => f.establisher,
        Kind::Catch { disp_frame, .. } | Kind::OwnCatch { disp_frame } => {
            // The parent's frame pointer, `dispFrame` bytes into this
            // funclet's establisher frame.
            read_u64(env, BuffPtr::<u8>::new(f.establisher).add(disp_frame as usize).addr())?
        }
        Kind::Cleanup => return Ok(None),
    };
    Ok(Some((kind, root)))
}

fn state<T: Tables, E: Env + ?Sized>(env: &E, t: &T, f: &Frame) -> Result<i32> {
    match env.record_state(f.establisher) {
        Some(s) => Ok(s),
        None => t.state_from_ip(env, f.pc),
    }
}

/// Is `t` searched from a frame of kind `kind`? A catch funclet searches
/// only the try blocks inside its own catch states (D168).
fn searched(kind: Kind, t: &TryBlock) -> bool {
    match kind {
        Kind::Catch { try_block: r, .. } => t.low > r.high && t.catch_high <= r.catch_high,
        _ => true,
    }
}

/// The search phase for one frame.
pub fn search<T: Tables, E: Env + ?Sized>(env: &E, t: &T, f: &Frame, e: &Exception) -> Result<Search> {
    let Some((kind, root_frame)) = root(env, t, f)? else { return Ok(Search::ContinueSearch) };
    let s = state(env, t, f)?;
    for i in 0..t.try_count() {
        let tb = t.try_block(env, i)?;
        if !(tb.low <= s && s <= tb.high) || !searched(kind, &tb) {
            continue;
        }
        for j in 0..tb.handlers {
            let h = t.handler(env, &tb, j)?;
            let catchable = match e {
                Exception::Cxx(thrown) if !h.is_catch_all() => match thrown.find(env, &h)? {
                    Some(ct) => Some(ct),
                    None => continue,
                },
                Exception::Cxx(_) => None,
                Exception::Other if h.is_catch_all() && !t.ehs() => None,
                Exception::Other => continue,
            };
            let (state, _) = t.unwind_entry(env, tb.low)?;
            let catch_object = match e {
                Exception::Cxx(_) => h.catch_object.map(|d| root_frame.wrapping_add(d as i64 as u64)),
                Exception::Other => None,
            };
            return Ok(Search::Catch(Catch {
                target_frame: f.establisher,
                root_frame,
                funclet: h.funclet,
                catch_object,
                catchable,
                adjectives: h.adjectives,
                state,
                continuation: h.continuation,
            }));
        }
    }
    if t.noexcept() && matches!(e, Exception::Cxx(_)) {
        return Ok(Search::Terminate);
    }
    Ok(Search::ContinueSearch)
}

/// The unwind phase for one frame: run the actions from the frame's state
/// down to the target, then drop the frame's unwound catch records.
pub fn unwind<T: Tables, E: Env + ?Sized>(env: &mut E, t: &T, f: &Frame, target: Target) -> Result<()> {
    let Some((kind, root_frame)) = root(env, t, f)? else { return Ok(()) };
    let mut s = match env.collided_state() {
        Some(s) => s,
        None => state(env, t, f)?,
    };
    let stop = match target {
        Target::State(s) => s,
        Target::Ip(pc) => t.state_from_ip(env, pc)?,
        Target::PassThrough => match kind {
            // The states below the catch's own belong to the parent frame,
            // which is unwound when it is reached.
            Kind::Catch { try_block, .. } => t.unwind_entry(env, try_block.low)?.0,
            _ => -1,
        },
    };
    while s > stop {
        let (to, action) = t.unwind_entry(env, s)?;
        s = to;
        if action != Action::None {
            env.save_unwind_state(s);
            env.call_action(action, root_frame);
        }
    }
    env.consume_records(f.establisher);
    Ok(())
}

/// Where to continue after a catch funclet returned `returned` (D168): an
/// FH3 funclet returns the address, which must lie in an executable
/// section of the target frame's image; an FH4 funclet returns the index 0
/// of the one continuation its handler entry lists. Anything else is an
/// error, which the DLL turns into a fast fail.
pub fn continuation<M: Mem + ?Sized>(
    m: &M,
    fh4: bool,
    image: &super::Image,
    returned: u64,
    listed: Option<u64>,
) -> Result<u64> {
    if fh4 {
        return match (returned, listed) {
            (0, Some(c)) => Ok(c),
            _ => Err(super::Error::Table("FH4 continuation index")),
        };
    }
    if image.is_code(m, returned)? { Ok(returned) } else { Err(super::Error::Table("FH3 continuation outside code")) }
}
