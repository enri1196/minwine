//! The client and server halves of a call over a parsed [`Proc`].
//!
//! The argument area (`stack`) is the call's arguments as the Win64 ABI
//! lays them out, 8 bytes a slot: the caller's on the client, one the
//! server allocates (zeroed, `stack_size` bytes) and passes to the manager
//! routine. A parameter's slot holds a base type by value, or a pointer.

use alloc::vec::Vec;

use super::engine::{Dec, Enc, collect, out_size};
use super::*;

/// Where a parameter's object lives, as the slot describes it.
enum Place {
    /// The object is in the slot itself.
    Slot,
    /// The slot holds a pointer to the object.
    Pointer,
}

fn place<A: Alloc>(proc: &Proc<A>, p: &Param) -> Place {
    if p.attrs & attr::SIMPLE_REF != 0 {
        return Place::Pointer;
    }
    if p.attrs & attr::BASETYPE != 0 {
        return Place::Slot;
    }
    match proc.types.get(p.ty) {
        // A parameter that is a pointer: the pointer is in the slot.
        Ty::Ptr { .. } | Ty::Base(_) => Place::Slot,
        // Win64 passes structures of 1, 2, 4 or 8 bytes in the slot,
        // others by reference.
        _ if p.attrs & attr::BY_VALUE != 0 => {
            if matches!(proc.types.mem_size(p.ty), 1 | 2 | 4 | 8) {
                Place::Slot
            } else {
                Place::Pointer
            }
        }
        // Arrays and strings decay to pointers.
        _ => Place::Pointer,
    }
}

/// The address of a parameter's object.
fn object<M: Mem, A: Alloc>(mem: &mut M, proc: &Proc<A>, p: &Param, stack: u64) -> Result<u64, Fault> {
    let slot = stack + u64::from(p.offset);
    match place(proc, p) {
        Place::Slot => Ok(slot),
        Place::Pointer => match mem.u64(slot)? {
            0 => Err(Fault::NULL_REF),
            a => Ok(a),
        },
    }
}

fn ctx(stack: u64) -> Ctx {
    Ctx { stack, st: None }
}

/// The client's `[in]` stub data.
///
/// Before marshalling, the fixed-size pointees of `[out]`-only parameters
/// are zeroed, so the pointers embedded in them read as NULL and the
/// unmarshaller allocates their pointees (D965).
pub fn client_marshal<M: Mem, A: Alloc>(proc: &Proc<A>, mem: &mut M, stack: u64) -> Result<Vec<u8, A>, Fault> {
    for p in &proc.params {
        if p.attrs & (attr::IN | attr::OUT | attr::BASETYPE | attr::RETURN) != attr::OUT {
            continue;
        }
        let o = object(mem, proc, p, stack)?;
        let (ty, o) = match proc.types.get(p.ty) {
            Ty::Ptr { pointee, .. } if p.attrs & attr::SIMPLE_REF == 0 => match mem.u64(o)? {
                0 => return Err(Fault::NULL_REF),
                q => (*pointee, q),
            },
            _ => (p.ty, o),
        };
        if matches!(proc.types.get(ty), Ty::Ptr { .. } | Ty::Blob { .. } | Ty::Union(_))
            || matches!(proc.types.get(ty), Ty::Struct(s) if s.conf.is_none())
        {
            mem.zero(o, u64::from(proc.types.mem_size(ty)))?;
        }
    }
    let mut enc = Enc::new(mem, &proc.types, proc.ndr64);
    for p in &proc.params {
        if p.attrs & attr::IN == 0 {
            continue;
        }
        let o = object(enc.mem, proc, p, stack)?;
        enc.top(p.ty, o, ctx(stack))?;
    }
    Ok(enc.out)
}

/// Unmarshal the client's `[out]` parameters from the response stub data
/// into the caller's memory; the return value, if any, widened to 64
/// bits.
pub fn client_unmarshal<M: Mem, A: Alloc>(proc: &Proc<A>, mem: &mut M, stack: u64, stub: &[u8]) -> Result<u64, Fault> {
    let mut ret = 0;
    let mut dec = Dec::new(mem, &proc.types, proc.ndr64, stub);
    for p in &proc.params {
        if p.attrs & attr::RETURN != 0 {
            let Ty::Base(b) = *proc.types.get(p.ty) else { return Err(Fault::UNSUPPORTED) };
            let tmp = dec.mem.alloc_zeroed(8)?;
            let r = dec.get(p.ty, tmp, ctx(stack), true).and_then(|_| read_value(dec.mem, b, tmp));
            dec.mem.free(tmp);
            ret = r?;
            continue;
        }
        if p.attrs & attr::OUT == 0 {
            continue;
        }
        let o = object(dec.mem, proc, p, stack)?;
        dec.top(p.ty, o, ctx(stack))?;
    }
    Ok(ret)
}

/// Unmarshal the server's `[in]` parameters into the zeroed argument area
/// at `stack`, and allocate the `[out]`-only ones. On failure, what was
/// allocated is freed.
pub fn server_unmarshal<M: Mem, A: Alloc>(proc: &Proc<A>, mem: &mut M, stack: u64, stub: &[u8]) -> Result<(), Fault> {
    let mut dec = Dec::new(mem, &proc.types, proc.ndr64, stub);
    let r = server_unmarshal_into(proc, &mut dec, stack);
    if r.is_err() {
        let allocated = core::mem::replace(&mut dec.allocated, Vec::new_in(proc.types.alloc().clone()));
        for p in allocated.into_iter().rev() {
            dec.mem.free(p);
        }
    }
    r
}

fn server_unmarshal_into<M: Mem, A: Alloc>(
    proc: &Proc<A>,
    dec: &mut Dec<'_, '_, M, A>,
    stack: u64,
) -> Result<(), Fault> {
    for p in &proc.params {
        if p.attrs & attr::RETURN != 0 {
            continue;
        }
        let slot = stack + u64::from(p.offset);
        let pointer = matches!(place(proc, p), Place::Pointer);
        if p.attrs & attr::IN != 0 {
            let o = if pointer { dec.pointee(p.ty, slot)? } else { slot };
            dec.top(p.ty, o, ctx(stack))?;
        } else if p.attrs & attr::OUT != 0 {
            // `[out]`-only: the server allocates the object, zeroed; a
            // `[ref]` parameter's pointee too.
            let server_alloc = u64::from(p.attrs >> attr::SERVER_ALLOC_SHIFT) * 8;
            if pointer {
                let size = out_size(dec.mem, &proc.types, p.ty, ctx(stack))?.max(server_alloc);
                let o = dec.mem.alloc_zeroed(size)?;
                dec.allocated.push(o);
                dec.mem.put_u64(slot, o)?;
            } else if let Ty::Ptr { pointee, .. } = *proc.types.get(p.ty) {
                let size = out_size(dec.mem, &proc.types, pointee, ctx(stack))?.max(server_alloc);
                let o = dec.mem.alloc_zeroed(size)?;
                dec.allocated.push(o);
                dec.mem.put_u64(slot, o)?;
            }
        }
    }
    Ok(())
}

/// The server's response stub data, after the manager routine returned
/// `ret` (stored into the return value's slot first).
pub fn server_marshal<M: Mem, A: Alloc>(
    proc: &Proc<A>,
    mem: &mut M,
    stack: u64,
    ret: u64,
) -> Result<Vec<u8, A>, Fault> {
    for p in &proc.params {
        if p.attrs & attr::RETURN != 0 {
            mem.put_u64(stack + u64::from(p.offset), ret)?;
        }
    }
    let mut enc = Enc::new(mem, &proc.types, proc.ndr64);
    for p in &proc.params {
        if p.attrs & (attr::OUT | attr::RETURN) == 0 {
            continue;
        }
        let o = object(enc.mem, proc, p, stack)?;
        enc.top(p.ty, o, ctx(stack))?;
    }
    Ok(enc.out)
}

/// Free what the server's unmarshalling and the manager routine left in
/// the argument area: every pointee reachable from the parameters, then
/// the parameters' own memory.
pub fn server_free<M: Mem, A: Alloc>(proc: &Proc<A>, mem: &mut M, stack: u64) {
    let mut out = Vec::new_in(proc.types.alloc().clone());
    for p in &proc.params {
        if p.attrs & attr::RETURN != 0 {
            continue;
        }
        let slot = stack + u64::from(p.offset);
        // A failed walk frees what it found so far.
        let _ = match place(proc, p) {
            Place::Slot => collect(mem, &proc.types, p.ty, slot, ctx(stack), &mut out),
            Place::Pointer => match mem.u64(slot) {
                Ok(0) | Err(_) => Ok(()),
                Ok(o) => {
                    let r = collect(mem, &proc.types, p.ty, o, ctx(stack), &mut out);
                    out.push(o);
                    r
                }
            },
        };
    }
    // Each address once: a pointee two parameters share is freed once.
    let mut seen: Vec<u64, A> = Vec::new_in(proc.types.alloc().clone());
    for p in out {
        if !seen.contains(&p) {
            seen.push(p);
            mem.free(p);
        }
    }
}

/// The binding handle's slot for an explicit handle.
pub fn handle_slot<A: Alloc>(proc: &Proc<A>, stack: u64) -> Option<u64> {
    match proc.handle {
        Handle::Explicit(off) => Some(stack + u64::from(off)),
        Handle::Implicit => None,
    }
}
