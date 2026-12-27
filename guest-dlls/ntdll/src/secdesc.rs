//! Security descriptors (M11, D1273). The rules are `rtl::descriptor`'s and
//! `rtl::acl`'s; this module reads and writes the program's memory, where an
//! absolute descriptor holds addresses and a self-relative one offsets.

use guest_common::field;
use nt_types::abi::{Plain, SecurityDescriptor, SecurityDescriptorRelative};
use nt_types::{NtStatus, Ptr, wide};
use rtl::acl::{self as rules, Error, Part};
use rtl::descriptor::{self, Parts, SE_RM_CONTROL_VALID, SE_SELF_RELATIVE};

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, read_u8, read_u32, write_u8, write_u16, write_u32};
use crate::sid::status;

/// The sizes of the two headers: 40 (20 on x86) and 20 bytes.
const ABSOLUTE: usize = size_of::<SecurityDescriptor>();
const RELATIVE: usize = SecurityDescriptorRelative::SIZE;

/// A component of a descriptor, by its place among the four.
#[derive(Clone, Copy)]
enum Slot {
    Owner,
    Group,
    Sacl,
    Dacl,
}

/// The descriptor at `p` as a self-relative one. The revision, the
/// resource manager's byte and the control word are the same in both forms
/// and widths, and an absolute descriptor is no shorter.
fn head(p: u64) -> GuestPtr<SecurityDescriptorRelative> {
    GuestPtr::new(p)
}

/// The address of a component of the descriptor at `p`; 0 without it.
fn component(p: u64, slot: Slot) -> u64 {
    let h = head(p).read();
    if h.control & SE_SELF_RELATIVE != 0 {
        match [h.owner, h.group, h.sacl, h.dacl][slot as usize] {
            0 => 0,
            offset => p + u64::from(offset),
        }
    } else {
        let a = GuestPtr::<SecurityDescriptor>::new(p).read();
        wide([a.owner, a.group, a.sacl, a.dacl][slot as usize])
    }
}

/// The parts of the descriptor at `p`, in either form; the SIDs' and ACLs'
/// lengths are what their headers say. The caller must not write them while
/// the parts are in use.
pub(crate) fn parts<'a>(p: u64) -> Result<Parts<'a>, NtStatus> {
    if p == 0 {
        return Err(NtStatus::INVALID_SECURITY_DESCR);
    }
    let h = head(p).read();
    if h.revision != 1 {
        return Err(NtStatus(Error::UnknownRevision.status()));
    }
    let control = h.control;
    let sid = |slot| match component(p, slot) {
        0 => None,
        s => Some(crate::sid::whole(s)),
    };
    let list = |slot, present| match component(p, slot) {
        a if a != 0 && control & present != 0 => Some(crate::acl::at(a)),
        _ => None,
    };
    Ok(Parts {
        control,
        rm: h.sbz1,
        owner: sid(Slot::Owner),
        group: sid(Slot::Group),
        sacl: list(Slot::Sacl, rules::SE_SACL_PRESENT),
        dacl: list(Slot::Dacl, rules::SE_DACL_PRESENT),
    })
}

/// [`parts`], NULL being no descriptor.
pub(crate) fn optional<'a>(p: Ptr) -> Result<Option<Parts<'a>>, NtStatus> {
    if p == 0 { Ok(None) } else { parts(wide(p)).map(Some) }
}

/// An NTSTATUS result as an export returns it.
pub(crate) fn code(r: Result<(), NtStatus>) -> u32 {
    r.map_or_else(|e| e.0, |()| NtStatus::SUCCESS.0)
}

/// A builder of `rtl`'s: writes through `put(offset, bytes)` and returns
/// the size.
type Build<'a> = dyn Fn(&mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus> + 'a;

/// What `write` writes, measured first, in a process heap block.
pub(crate) fn block(write: &Build) -> Result<(HeapBlock, usize), NtStatus> {
    let n = write(&mut |_, _| {})?;
    let b = HeapBlock::new(n as u64).ok_or(NtStatus::NO_MEMORY)?;
    write(&mut |o, x| ptr::write_bytes(GuestPtr::new(b.addr() + o as u64), x))?;
    Ok((b, n))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateSecurityDescriptor(p: Ptr, revision: u32) -> u32 {
    status(rules::init_security_descriptor(revision).map(|sd| GuestPtr::<SecurityDescriptor>::new(wide(p)).write(sd)))
}

/// Set one part of the absolute descriptor at `p`.
fn set(p: Ptr, part: Part, value: Ptr, defaulted: u8) -> u32 {
    let sd = GuestPtr::<SecurityDescriptor>::new(wide(p));
    status(rules::set_part(sd.read(), part, wide(value), defaulted != 0).map(|new| sd.write(new)))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetOwnerSecurityDescriptor(p: Ptr, owner: Ptr, defaulted: u8) -> u32 {
    set(p, Part::Owner, owner, defaulted)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetGroupSecurityDescriptor(p: Ptr, group: Ptr, defaulted: u8) -> u32 {
    set(p, Part::Group, group, defaulted)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetDaclSecurityDescriptor(p: Ptr, present: u8, dacl: Ptr, defaulted: u8) -> u32 {
    set(p, if present != 0 { Part::Dacl } else { Part::NoDacl }, dacl, defaulted)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetSaclSecurityDescriptor(p: Ptr, present: u8, sacl: Ptr, defaulted: u8) -> u32 {
    set(p, if present != 0 { Part::Sacl } else { Part::NoSacl }, sacl, defaulted)
}

/// The control word of the descriptor at `p`, when its revision is 1.
fn control(p: u64) -> Result<u16, NtStatus> {
    let h = head(p).read();
    if h.revision != 1 {
        return Err(NtStatus(Error::UnknownRevision.status()));
    }
    Ok(h.control)
}

/// An owner or group and its defaulted bit.
fn get_sid(p: Ptr, slot: Slot, bit: u16, out: Ptr, defaulted: Ptr) -> u32 {
    let p = wide(p);
    code(control(p).map(|c| {
        ptr::write_ptr(wide(out), component(p, slot));
        write_u8(wide(defaulted), (c & bit != 0).into());
    }))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlGetOwnerSecurityDescriptor(p: Ptr, owner: Ptr, defaulted: Ptr) -> u32 {
    get_sid(p, Slot::Owner, rules::SE_OWNER_DEFAULTED, owner, defaulted)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlGetGroupSecurityDescriptor(p: Ptr, group: Ptr, defaulted: Ptr) -> u32 {
    get_sid(p, Slot::Group, rules::SE_GROUP_DEFAULTED, group, defaulted)
}

/// An ACL; without one only `present` is written (Learn).
fn get_acl(p: Ptr, slot: Slot, (bit, default): (u16, u16), present: Ptr, out: Ptr, defaulted: Ptr) -> u32 {
    let p = wide(p);
    code(control(p).map(|c| {
        write_u8(wide(present), (c & bit != 0).into());
        if c & bit != 0 {
            ptr::write_ptr(wide(out), component(p, slot));
            write_u8(wide(defaulted), (c & default != 0).into());
        }
    }))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlGetDaclSecurityDescriptor(p: Ptr, present: Ptr, dacl: Ptr, defaulted: Ptr) -> u32 {
    get_acl(p, Slot::Dacl, (rules::SE_DACL_PRESENT, rules::SE_DACL_DEFAULTED), present, dacl, defaulted)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSaclSecurityDescriptor(p: Ptr, present: Ptr, sacl: Ptr, defaulted: Ptr) -> u32 {
    get_acl(p, Slot::Sacl, (rules::SE_SACL_PRESENT, rules::SE_SACL_DEFAULTED), present, sacl, defaulted)
}

/// The revision is stored even when it is not one this knows (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetControlSecurityDescriptor(p: Ptr, out: Ptr, revision: Ptr) -> u32 {
    write_u32(wide(revision), read_u8(wide(p)).into());
    code(control(wide(p)).map(|c| write_u16(wide(out), c)))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetControlSecurityDescriptor(p: Ptr, of_interest: u16, bits: u16) -> u32 {
    let p = wide(p);
    let new = control(p).and_then(|c| descriptor::set_control(c, of_interest, bits).map_err(|e| NtStatus(e.status())));
    code(new.map(|c| field!(head(p), SecurityDescriptorRelative.control).write(c)))
}

/// The settable bits of `bits` are turned on, the others ignored (phnt's
/// note).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetAttributesSecurityDescriptor(p: Ptr, bits: u16, revision: Ptr) -> u32 {
    let p = wide(p);
    write_u32(wide(revision), read_u8(p).into());
    code(control(p).map(|c| field!(head(p), SecurityDescriptorRelative.control).write(c | bits & descriptor::SETTABLE)))
}

/// The byte, or 0 and FALSE when the descriptor has none.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSecurityDescriptorRMControl(p: Ptr, out: Ptr) -> u8 {
    let h = head(wide(p)).read();
    let valid = h.control & SE_RM_CONTROL_VALID != 0;
    write_u8(wide(out), if valid { h.sbz1 } else { 0 });
    valid.into()
}

/// NULL takes the byte away.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetSecurityDescriptorRMControl(p: Ptr, byte: Ptr) {
    let sd = head(wide(p));
    let control = field!(sd, SecurityDescriptorRelative.control);
    let c = control.read();
    field!(sd, SecurityDescriptorRelative.sbz1).write(if byte == 0 { 0 } else { read_u8(wide(byte)) });
    control.write(if byte == 0 { c & !SE_RM_CONTROL_VALID } else { c | SE_RM_CONTROL_VALID });
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlValidSecurityDescriptor(p: Ptr) -> u8 {
    parts(wide(p)).is_ok_and(|p| p.valid()).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlValidRelativeSecurityDescriptor(p: Ptr, len: u32, required: u32) -> u8 {
    if p == 0 {
        return 0;
    }
    descriptor::valid_relative(ptr::bytes(wide(p), len as usize), required).into()
}

/// The header of the descriptor's own form and its components, each rounded
/// up to 4 bytes; the header alone for one that is not valid (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLengthSecurityDescriptor(p: Ptr) -> u32 {
    let relative = head(wide(p)).read().control & SE_SELF_RELATIVE != 0;
    let header = if relative { RELATIVE } else { ABSOLUTE };
    (header + parts(wide(p)).map_or(0, |p| p.length())) as u32
}

/// The self-relative form of `from` into the caller's buffer.
fn make_relative(from: &Parts, out: Ptr, len: Ptr) -> u32 {
    let need = (RELATIVE + from.length()) as u32;
    let room = read_u32(wide(len));
    write_u32(wide(len), need);
    if room < need || out == 0 {
        return NtStatus::BUFFER_TOO_SMALL.0;
    }
    from.write(&mut |o, b| ptr::write_bytes(GuestPtr::new(wide(out) + o as u64), b));
    NtStatus::SUCCESS.0
}

/// Either form is converted (phnt's note). For one that is self-relative
/// already the length is stored only when the buffer is short (run
/// 51923981536, D1401; that it is left alone otherwise is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlMakeSelfRelativeSD(p: Ptr, out: Ptr, len: Ptr) -> u32 {
    let room = read_u32(wide(len));
    parts(wide(p)).map_or_else(
        |e| e.0,
        |p| {
            let s = make_relative(&p, out, len);
            if s == 0 && p.control & SE_SELF_RELATIVE != 0 {
                write_u32(wide(len), room);
            }
            s
        },
    )
}

/// A self-relative descriptor is `STATUS_BAD_DESCRIPTOR_FORMAT`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAbsoluteToSelfRelativeSD(p: Ptr, out: Ptr, len: Ptr) -> u32 {
    match parts(wide(p)) {
        Err(e) => e.0,
        Ok(p) if p.control & SE_SELF_RELATIVE != 0 => NtStatus::BAD_DESCRIPTOR_FORMAT.0,
        Ok(p) => make_relative(&p, out, len),
    }
}

/// Write an absolute header at `out` over the components at these addresses.
fn write_absolute(out: u64, from: &Parts, [owner, group, sacl, dacl]: [u64; 4]) {
    let [owner, group, sacl, dacl] = [owner, group, sacl, dacl].map(nt_types::narrow);
    let control = from.control & !SE_SELF_RELATIVE;
    let sd = SecurityDescriptor { revision: 1, sbz1: from.rm, control, owner, group, sacl, dacl, ..Default::default() };
    GuestPtr::<SecurityDescriptor>::new(out).write(sd);
}

/// The parts of the self-relative descriptor at `p`.
fn relative_parts<'a>(p: u64) -> Result<Parts<'a>, NtStatus> {
    parts(p).and_then(|p| if p.control & SE_SELF_RELATIVE != 0 { Ok(p) } else { Err(NtStatus::BAD_DESCRIPTOR_FORMAT) })
}

/// The header and each component into a buffer of its own. Every size is
/// stored, and nothing else when one is short (Learn's `MakeAbsoluteSD`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSelfRelativeToAbsoluteSD(
    p: Ptr,
    out: Ptr,
    out_size: Ptr,
    dacl: Ptr,
    dacl_size: Ptr,
    sacl: Ptr,
    sacl_size: Ptr,
    owner: Ptr,
    owner_size: Ptr,
    group: Ptr,
    group_size: Ptr,
) -> u32 {
    let from = match relative_parts(wide(p)) {
        Err(e) => return e.0,
        Ok(from) => from,
    };
    let length = |part: Option<&[u8]>| part.map_or(0, <[u8]>::len);
    let needs = [
        (out_size, ABSOLUTE),
        (owner_size, length(from.owner)),
        (group_size, length(from.group)),
        (sacl_size, length(from.sacl)),
        (dacl_size, length(from.dacl)),
    ];
    let mut fits = true;
    for (size, need) in needs {
        fits &= read_u32(wide(size)) as usize >= need;
        write_u32(wide(size), need as u32);
    }
    if !fits {
        return NtStatus::BUFFER_TOO_SMALL.0;
    }
    let copy = |part: Option<&[u8]>, to: Ptr| {
        part.map_or(0, |b| {
            ptr::write_bytes(GuestPtr::new(wide(to)), b);
            wide(to)
        })
    };
    let at = [copy(from.owner, owner), copy(from.group, group), copy(from.sacl, sacl), copy(from.dacl, dacl)];
    write_absolute(wide(out), &from, at);
    NtStatus::SUCCESS.0
}

/// In place: the absolute header, then the components, which on x64 the
/// larger header moves (phnt's note). `BufferSize` is the whole buffer's,
/// and what is needed when that is too small, a multiple of an address's
/// size (run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSelfRelativeToAbsoluteSD2(p: Ptr, size: Ptr) -> u32 {
    let p = wide(p);
    code((|| {
        let from = relative_parts(p)?;
        let need = (ABSOLUTE + from.length()).next_multiple_of(size_of::<Ptr>()) as u32;
        let room = read_u32(wide(size));
        write_u32(wide(size), need);
        if room < need {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        // A copy, whose components keep the places they have after the
        // relative header.
        let (copy, n) = block(&|put| Ok(from.write(put)))?;
        let moved = |slot| match component(copy.addr(), slot) {
            0 => 0,
            a => p + ABSOLUTE as u64 + (a - copy.addr() - RELATIVE as u64),
        };
        let at = [Slot::Owner, Slot::Group, Slot::Sacl, Slot::Dacl].map(moved);
        let from = parts(copy.addr())?;
        ptr::copy(p + ABSOLUTE as u64, copy.addr() + RELATIVE as u64, (n - RELATIVE) as u64);
        write_absolute(p, &from, at);
        Ok(())
    })())
}

/// A self-relative copy on the process heap, of either form.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopySecurityDescriptor(p: Ptr, out: Ptr) -> u32 {
    code(parts(wide(p)).and_then(|p| block(&|put| Ok(p.write(put)))).map(|(b, _)| {
        ptr::write_ptr(wide(out), b.into_raw());
    }))
}

/// Every SID that starts with `old`'s authority and sub-authorities gets as
/// many of `new`'s sub-authorities in their place: the owner's, the group's
/// and the entries'. The SID there keeps its header, the authority too
/// (phnt), so `new`'s is not used. A `new` with fewer sub-authorities than
/// `old` is taken too: as many are read from it (run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn RtlReplaceSidInSd(p: Ptr, old: Ptr, new: Ptr, changes: Ptr) -> u32 {
    let p = wide(p);
    write_u32(wide(changes), 0);
    let (Some(old), Some(_)) = (crate::sid::at(wide(old)), crate::sid::at(wide(new))) else {
        return NtStatus::INVALID_SID.0;
    };
    let from = match parts(p) {
        Err(e) => return e.0,
        Ok(from) if !from.valid() => return NtStatus::INVALID_SECURITY_DESCR.0,
        Ok(from) => (from.sacl.is_some(), from.dacl.is_some()),
    };
    let new = ptr::bytes(wide(new) + 8, old.len() - 8);
    let replace = |at: u64| {
        if at != 0 && crate::sid::at(at).is_some_and(|s| descriptor::has_prefix(s, old)) {
            ptr::write_bytes(GuestPtr::new(at + 8), new);
            write_u32(wide(changes), read_u32(wide(changes)) + 1);
        }
    };
    replace(component(p, Slot::Owner));
    replace(component(p, Slot::Group));
    for (there, slot) in [(from.0, Slot::Sacl), (from.1, Slot::Dacl)] {
        let list = component(p, slot);
        for i in 0.. {
            // The list is read again for each entry: the one before it may
            // have been written.
            let entry = |i| rules::entries(crate::acl::at(list)).nth(i).and_then(Result::ok);
            let Some(at) = (if there { entry(i) } else { None }) else { break };
            if let Some(sid) = rules::sid_offset(at.1) {
                replace(list + (at.0 + sid) as u64);
            }
        }
    }
    NtStatus::SUCCESS.0
}
