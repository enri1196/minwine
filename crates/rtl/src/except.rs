//! The dispatch and unwind loops behind `RtlDispatchException` and
//! `RtlUnwindEx`, and the scope-table walk of `__C_specific_handler`
//! (M7, D77).
//!
//! ntdll supplies the [`Env`]: the function lookup (the inverted table and
//! the dynamic tables), the thread's stack limits, and the calls into
//! handlers, which go through its `RtlpExecuteHandlerFor*` assembly so a
//! nested exception or a collided unwind is recognised. Unwind data and
//! stacks are guest-controlled: every bad frame ends the walk with an
//! error (see [`crate::unwind`]).

use core::mem::{offset_of, size_of};

use nt_types::NtStatus;
use nt_types::abi::{ExceptionRecord, ScopeTable, ScopeTableEntry, disposition as disp};
use nt_types::layout::GUEST_END;

use crate::unwind::{
    Context, Error, Memory, RuntimeFunction, UNW_FLAG_EHANDLER, UNW_FLAG_NHANDLER, UNW_FLAG_UHANDLER, read_u32,
    read_u64, read_value, virtual_unwind, write_u32,
};

/// `DISPATCHER_CONTEXT` (x64, [`nt_types::abi::DispatcherContext`]): its
/// address is what handlers get.
pub use nt_types::abi::DispatcherContext;

/// Where a PC lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// In a function with unwind data: the entry's address and value.
    Function { image_base: u64, entry_addr: u64, entry: RuntimeFunction },
    /// Guest code without unwind data: a leaf, whose return address is at
    /// RSP.
    Leaf,
    /// Outside the guest range: host code (D79). The walk ends here.
    Outside,
}

/// One call of a language handler.
#[derive(Debug)]
pub struct HandlerCall<'a> {
    pub handler: u64,
    pub record: u64,
    pub frame: u64,
    /// The `ContextRecord` argument: the exception's context while
    /// dispatching; `None` while unwinding, where it is [`Self::walk`].
    pub context: Option<u64>,
    /// `DispatcherContext.ContextRecord` is the address of this.
    pub walk: &'a mut Context,
    pub dc: &'a mut DispatcherContext,
    pub unwinding: bool,
}

/// What the loops need from ntdll.
pub trait Env: Memory {
    fn lookup(&self, pc: u64) -> Result<Lookup, Error>;
    /// `[StackLimit, StackBase)` of the current thread.
    fn stack_limits(&self) -> (u64, u64);
    /// Is the function that starts at `function` one that only the host goes to,
    /// with a return address of 0 (D1642)?
    fn outermost(&self, function: u64) -> bool;
    /// Call a language handler; returns its disposition. ntdll sets
    /// `dc.context_record` to the address of `call.walk`.
    fn call_handler(&mut self, call: HandlerCall<'_>) -> u32;
}

/// The function lookup of [`Env::lookup`] for a PC outside every table:
/// host code above the guest range; a leaf in it, and below it, where only
/// a guest call or jump through a NULL or small pointer can have taken the
/// PC (its return address is at RSP, as Windows unwinds it).
pub fn leaf_or_outside(pc: u64) -> Lookup {
    if pc < GUEST_END { Lookup::Leaf } else { Lookup::Outside }
}

/// How dispatch ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatched {
    /// A handler returned `ExceptionContinueExecution`: resume the
    /// exception's context (which the handler may have changed).
    Continue,
    /// No handler took the exception.
    Unhandled,
}

fn frame_ok(frame: u64, (low, high): (u64, u64)) -> bool {
    frame >= low && frame < high && frame.is_multiple_of(8)
}

fn flags_of<M: Memory + ?Sized>(env: &M, record: u64) -> Result<u32, Error> {
    read_u32(env, record + offset_of!(ExceptionRecord, exception_flags) as u64)
}

fn set_flags<E: Env + ?Sized>(env: &mut E, record: u64, flags: u32) -> Result<(), Error> {
    write_u32(env, record + offset_of!(ExceptionRecord, exception_flags) as u64, flags)
}

/// One frame of a walk: unwind `next` (a copy of the frame's context) to
/// its caller. Returns the establisher frame and the handler.
fn step<E: Env + ?Sized>(
    env: &E,
    handler_type: u32,
    dc: &mut DispatcherContext,
    next: &mut Context,
) -> Result<Option<(u64, Option<u64>)>, Error> {
    let pc = next.rip;
    let rsp = next.rsp;
    match env.lookup(pc)? {
        Lookup::Outside => Ok(None),
        Lookup::Leaf => {
            next.rip = read_u64(env, rsp)?;
            next.rsp = rsp.wrapping_add(8);
            Ok(Some((rsp, None)))
        }
        Lookup::Function { image_base, entry_addr, entry } => {
            dc.control_pc = pc;
            dc.image_base = image_base;
            dc.function_entry = entry_addr;
            let u = virtual_unwind(env, handler_type, image_base, pc, entry, next, None)?;
            dc.handler_data = u.handler_data;
            // Above such a frame are another call's or nobody's: the walk ends
            // there as at host code (D79). Any other 0 is a value like the rest
            // of a stack that is walked without unwind data, and the walk goes
            // on, as on Windows (D981).
            if next.rip == 0 && env.outermost(image_base + u64::from(entry.begin_address)) {
                next.rip = GUEST_END;
            }
            Ok(Some((u.establisher, u.handler)))
        }
    }
}

/// The frame-based part of `RtlDispatchException`: walk the frames from
/// the exception's context at `context` and call each language handler
/// until one handles the exception. `Err` is a status to raise
/// (`STATUS_NONCONTINUABLE_EXCEPTION`, `STATUS_INVALID_DISPOSITION`).
pub fn dispatch<E: Env + ?Sized>(env: &mut E, record: u64, context: u64) -> Result<Dispatched, NtStatus> {
    let mut walk = Context::default();
    if crate::unwind::read_context(env, context, &mut walk).is_err() {
        return Ok(Dispatched::Unhandled);
    }
    let Ok(mut flags) = flags_of(env, record) else { return Ok(Dispatched::Unhandled) };
    let limits = env.stack_limits();
    let mut dc = DispatcherContext::default();
    let mut nested_frame = 0u64;
    for _ in 0..crate::unwind::MAX_FRAMES {
        let rsp = walk.rsp;
        if rsp >= limits.1 {
            break;
        }
        let Ok(Some((frame, handler))) = step(env, UNW_FLAG_EHANDLER, &mut dc, &mut walk) else {
            return Ok(Dispatched::Unhandled);
        };
        if !frame_ok(frame, limits) || walk.rsp <= rsp {
            let _ = set_flags(env, record, flags | ExceptionRecord::STACK_INVALID);
            return Ok(Dispatched::Unhandled);
        }
        if let Some(h) = handler {
            dc.language_handler = h;
            dc.establisher_frame = frame;
            dc.target_ip = 0;
            dc.scope_index = 0;
            if set_flags(env, record, flags).is_err() {
                return Ok(Dispatched::Unhandled);
            }
            let call = HandlerCall {
                handler: h,
                record,
                frame,
                context: Some(context),
                walk: &mut walk,
                dc: &mut dc,
                unwinding: false,
            };
            let d = env.call_handler(call);
            // The handler may have changed the flags.
            flags = flags_of(env, record).unwrap_or(flags);
            match d {
                disp::CONTINUE_EXECUTION => {
                    if flags & ExceptionRecord::NONCONTINUABLE != 0 {
                        return Err(NtStatus::NONCONTINUABLE_EXCEPTION);
                    }
                    return Ok(Dispatched::Continue);
                }
                disp::CONTINUE_SEARCH => {}
                disp::NESTED_EXCEPTION => {
                    flags |= ExceptionRecord::NESTED_CALL;
                    nested_frame = nested_frame.max(dc.establisher_frame);
                }
                _ => return Err(NtStatus::INVALID_DISPOSITION),
            }
            if nested_frame == frame {
                flags &= !ExceptionRecord::NESTED_CALL;
                nested_frame = 0;
            }
        }
    }
    Ok(Dispatched::Unhandled)
}

/// The loop of `RtlUnwindEx`: from `ctx` (the context of the caller's
/// frame, captured by ntdll), call every unwind handler up to the frame
/// `target_frame` (0: unwind every frame, an exit unwind), then make `ctx`
/// the context to restore: the target frame's, at `target_ip`, with RAX
/// = `retval`. `record` is in guest memory. `Err` is the status to raise.
pub fn unwind<E: Env + ?Sized>(
    env: &mut E,
    target_frame: u64,
    target_ip: u64,
    record: u64,
    retval: u64,
    ctx: &mut Context,
) -> Result<(), NtStatus> {
    let bad = |_| NtStatus::BAD_FUNCTION_TABLE;
    let mut flags = flags_of(env, record).map_err(bad)? | ExceptionRecord::UNWINDING;
    if target_frame == 0 {
        flags |= ExceptionRecord::EXIT_UNWIND;
    }
    let limits = env.stack_limits();
    let mut dc = DispatcherContext { target_ip, ..DispatcherContext::default() };
    let mut reached = false;
    for _ in 0..crate::unwind::MAX_FRAMES {
        let mut next = *ctx;
        let rsp = ctx.rsp;
        let Some((mut frame, handler)) = step(env, UNW_FLAG_UHANDLER, &mut dc, &mut next).map_err(bad)? else {
            // Host code: the target is beyond a host boundary (D79).
            return Err(NtStatus::INVALID_UNWIND_TARGET);
        };
        if !frame_ok(frame, limits) || next.rsp <= rsp {
            let _ = set_flags(env, record, flags | ExceptionRecord::STACK_INVALID);
            return Err(NtStatus::BAD_STACK);
        }
        if let Some(mut h) = handler {
            if target_frame != 0 && frame > target_frame {
                return Err(NtStatus::INVALID_UNWIND_TARGET);
            }
            dc.scope_index = 0;
            loop {
                if frame == target_frame {
                    flags |= ExceptionRecord::TARGET_UNWIND;
                }
                set_flags(env, record, flags).map_err(bad)?;
                dc.establisher_frame = frame;
                dc.language_handler = h;
                let call =
                    HandlerCall { handler: h, record, frame, context: None, walk: ctx, dc: &mut dc, unwinding: true };
                let d = env.call_handler(call);
                flags = flags_of(env, record).unwrap_or(flags)
                    & !(ExceptionRecord::COLLIDED_UNWIND | ExceptionRecord::TARGET_UNWIND);
                match d {
                    disp::CONTINUE_SEARCH => break,
                    disp::COLLIDED_UNWIND => {
                        // A handler of an earlier unwind started this one:
                        // carry on from where that unwind was (the
                        // RtlpExecuteHandlerForUnwind frame's handler
                        // copied its dispatcher context into `dc`).
                        crate::unwind::read_context(env, dc.context_record, ctx).map_err(bad)?;
                        next = *ctx;
                        let entry: RuntimeFunction = read_value(env, dc.function_entry).map_err(bad)?;
                        virtual_unwind(env, UNW_FLAG_NHANDLER, dc.image_base, dc.control_pc, entry, &mut next, None)
                            .map_err(bad)?;
                        frame = dc.establisher_frame;
                        h = dc.language_handler;
                        flags |= ExceptionRecord::COLLIDED_UNWIND;
                    }
                    _ => return Err(NtStatus::INVALID_DISPOSITION),
                }
            }
        }
        if frame == target_frame {
            reached = true;
            break;
        }
        *ctx = next;
    }
    if !reached {
        return Err(NtStatus::BAD_STACK);
    }
    let _ = set_flags(env, record, flags);
    let code = read_u32(env, record + offset_of!(ExceptionRecord, exception_code) as u64).map_err(bad)?;
    if code != NtStatus::UNWIND_CONSOLIDATE.to_raw() {
        ctx.rip = target_ip;
    }
    ctx.set_reg(crate::unwind::RAX, retval);
    Ok(())
}

// ------------------------------------------------------------ __C_specific_handler

/// Most records a scope table may have.
pub const MAX_SCOPES: u32 = 0x1_0000;
/// `HandlerAddress` of `__except(EXCEPTION_EXECUTE_HANDLER)`: no filter.
const EXECUTE_HANDLER: u32 = 1;

/// What `__C_specific_handler` calls.
pub trait ScopeEnv: Memory {
    /// An `__except` filter: `LONG filter(EXCEPTION_POINTERS *, frame)`.
    fn call_filter(&mut self, filter: u64, record: u64, context: u64, frame: u64) -> i32;
    /// A `__finally` block: `void handler(BOOLEAN abnormal, frame)`.
    fn call_termination(&mut self, handler: u64, frame: u64);
    /// `RtlUnwindEx` to an `__except` block. In ntdll it never returns.
    fn unwind(&mut self, frame: u64, target: u64, record: u64, retval: u64, context: u64, history: u64);
}

/// `__C_specific_handler(record, frame, context, dispatcher)`: walk the
/// function's scope table (`HandlerData`). While dispatching, run the
/// filters of the `__except` scopes covering the PC, and unwind to the
/// first that accepts; while unwinding, run the `__finally` blocks the
/// unwind leaves. A malformed table ends the walk with
/// `ExceptionContinueSearch`.
pub fn c_specific_handler<E: ScopeEnv + ?Sized>(env: &mut E, record: u64, frame: u64, context: u64, dc: u64) -> u32 {
    scope_walk(env, record, frame, context, dc).unwrap_or(disp::CONTINUE_SEARCH)
}

fn scope_walk<E: ScopeEnv + ?Sized>(env: &mut E, record: u64, frame: u64, context: u64, dc: u64) -> Result<u32, Error> {
    let base = read_u64(env, dc + offset_of!(DispatcherContext, image_base) as u64)?;
    let pc = read_u64(env, dc + offset_of!(DispatcherContext, control_pc) as u64)?.wrapping_sub(base);
    let table = read_u64(env, dc + offset_of!(DispatcherContext, handler_data) as u64)?;
    let count = read_u32(env, table + offset_of!(ScopeTable, count) as u64)?;
    if count > MAX_SCOPES {
        return Err(Error::TooManyScopes);
    }
    let flags = flags_of(env, record)?;
    let scope_index = dc + offset_of!(DispatcherContext, scope_index) as u64;
    let first = read_u32(env, scope_index)?;
    let records = table + offset_of!(ScopeTable, scope_record) as u64;
    let scope = |env: &E, i: u32| -> Result<[u32; 4], Error> {
        let s: ScopeTableEntry = read_value(env, records + i as u64 * size_of::<ScopeTableEntry>() as u64)?;
        Ok([s.begin_address, s.end_address, s.handler_address, s.jump_target])
    };
    if flags & ExceptionRecord::UNWIND == 0 {
        for i in first..count {
            let [begin, end, handler, jump] = scope(env, i)?;
            if !(begin as u64..end as u64).contains(&pc) || jump == 0 {
                continue;
            }
            let verdict = if handler == EXECUTE_HANDLER {
                1
            } else {
                env.call_filter(base + handler as u64, record, context, frame)
            };
            if verdict < 0 {
                return Ok(disp::CONTINUE_EXECUTION);
            }
            if verdict > 0 {
                let code = read_u32(env, record + offset_of!(ExceptionRecord, exception_code) as u64)? as u64;
                let ctx = read_u64(env, dc + offset_of!(DispatcherContext, context_record) as u64)?;
                let history = read_u64(env, dc + offset_of!(DispatcherContext, history_table) as u64)?;
                env.unwind(frame, base + jump as u64, record, code, ctx, history);
                return Ok(disp::CONTINUE_SEARCH);
            }
        }
    } else {
        let target = read_u64(env, dc + offset_of!(DispatcherContext, target_ip) as u64)?.wrapping_sub(base);
        for i in first..count {
            let [begin, end, handler, jump] = scope(env, i)?;
            if !(begin as u64..end as u64).contains(&pc) {
                continue;
            }
            if flags & ExceptionRecord::TARGET_UNWIND != 0 {
                // An unwind into this function: stop at the scope it
                // lands in (its `__except` block, or a jump inside it).
                if (begin as u64..end as u64).contains(&target) || (jump != 0 && jump as u64 == target) {
                    break;
                }
            }
            if jump == 0 {
                write_u32(env, scope_index, i + 1)?;
                env.call_termination(base + handler as u64, frame);
            }
        }
    }
    Ok(disp::CONTINUE_SEARCH)
}

#[cfg(test)]
mod tests;
