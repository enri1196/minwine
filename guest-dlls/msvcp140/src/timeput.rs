//! `time_put<char, ostreambuf_iterator<char>>` (`xloctime`, D881): the
//! facet `_Getcat` makes, `do_put` over ucrtbase's `strftime` in the "C"
//! locale, and the two `put` members.
//!
//! The facet is ours alone (the program reaches it only through `put` and
//! the vftable), so it carries no `_Tnames` or `_Cvt` of its own: every
//! locale here is the classic one, whose names ucrtbase's `strftime` uses.

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, read_ptr, read_u8, write_ptr};
use nt_types::{narrow, wide};

use crate::layout::{Facet, OstreambufIter, Slot, TimePutSlot, vfn};
use crate::{except, imports, ptr, streambuf};

/// `_X_TIME`.
const X_TIME: u64 = 5;
/// The longest single field `do_put` formats, its leading `!` included.
/// A `%c` of the "C" locale is 24 characters; a longer field is cut to
/// nothing, as `strftime` reports 0 for it.
const FIELD_MAX: usize = 256;

fn iter(p: u64) -> GuestPtr<OstreambufIter> {
    GuestPtr::new(p)
}

/// `*it++ = c` of an `ostreambuf_iterator` ([ostreambuf.iter.ops]):
/// `sputc` unless a store already failed; a failed `sputc`, or no buffer,
/// marks it failed.
fn store(it: GuestPtr<OstreambufIter>, c: u8) {
    if field!(it, OstreambufIter.failed).read() != 0 {
        return;
    }
    let sb = field!(it, OstreambufIter.strbuf).get();
    if sb == 0 || streambuf::sputc(sb, u64::from(c)) == streambuf::EOF {
        field!(it, OstreambufIter.failed).write(1);
    }
}

/// Copy the iterator at `from` to `to`.
fn copy_iter(to: u64, from: u64) {
    field!(iter(to), OstreambufIter.failed).write(field!(iter(from), OstreambufIter.failed).read());
    field!(iter(to), OstreambufIter._pad0).write([0; _]);
    field!(iter(to), OstreambufIter.strbuf).put(field!(iter(from), OstreambufIter.strbuf).get());
}

/// `static size_t time_put::_Getcat(const locale::facet **ppf, const locale
/// *ploc)`: a new facet with no references for `*ppf` if it is null; the
/// category `_X_TIME`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?_Getcat@?$time_put@DV?$ostreambuf_iterator@DU?$char_traits@D@std@@@std@@@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z"
    )
)]
pub extern "C" fn time_put_getcat(ppf: u64, _ploc: u64) -> u64 {
    if ppf != 0 && read_ptr(ppf) == 0 {
        let f = wide(imports::malloc(size_of::<Facet>() as u64));
        if f == 0 {
            except::bad_alloc();
        }
        let p = GuestPtr::<Facet>::new(f);
        field!(p, Facet.vfptr).put(ptr::vt_time_put());
        field!(p, Facet.myrefs).write(0);
        field!(p, Facet._pad0).write([0; _]);
        write_ptr(ppf, f);
    }
    X_TIME
}

/// `do_put(dest, ios_base &, char fill, const tm *t, char spec, char mod)
/// const` ([locale.time.put.virtuals]): `strftime` of `%` `mod` `spec`
/// (no `mod` when it is 0) into the iterator; the iterator back through
/// the hidden pointer. A leading `!` tells an empty field from a failed
/// one, since `strftime` answers 0 for both.
#[allow(clippy::too_many_arguments)]
pub extern "C" fn tp_do_put(
    _this: u64,
    ret: u64,
    dest: u64,
    _ios: u64,
    _fill: u64,
    t: u64,
    spec: u64,
    modifier: u64,
) -> u64 {
    let mut fmt = [b'!', b'%', 0, 0, 0];
    if modifier as u8 == 0 {
        fmt[2] = spec as u8;
    } else {
        fmt[2] = modifier as u8;
        fmt[3] = spec as u8;
    }
    let mut buf = [0u8; FIELD_MAX];
    let n = wide(imports::strftime(addr_of(&mut buf), FIELD_MAX as u64, addr_of(&mut fmt), t)) as usize;
    copy_iter(ret, dest);
    for &c in buf.get(1..n.min(FIELD_MAX)).unwrap_or(&[]) {
        store(iter(ret), c);
    }
    ret
}

/// `do_put` through the vftable of the facet at `this`.
#[allow(clippy::too_many_arguments)]
fn do_put(this: u64, ret: u64, dest: u64, ios: u64, fill: u8, t: u64, spec: u8, modifier: u8) -> u64 {
    let (f, dest) = (vfn(this, TimePutSlot::DoPut), ptr::iter_arg(dest));
    wide(ptr::member_put(f, this, narrow(ret), dest, narrow(ios), fill, narrow(t), spec, modifier))
}

/// `put(dest, ios_base &, char fill, const tm *t, char spec, char mod)
/// const`: `do_put` through the vftable.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?put@?$time_put@DV?$ostreambuf_iterator@DU?$char_traits@D@std@@@std@@@std@@QEBA?AV?$ostreambuf_iterator@DU?$char_traits@D@std@@@2@V32@AEAVios_base@2@DPEBUtm@@DD@Z"
    )
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn put(this: u64, ret: u64, dest: u64, ios: u64, fill: u64, t: u64, spec: u64, modifier: u64) -> u64 {
    do_put(this, ret, dest, ios, fill as u8, t, spec as u8, modifier as u8)
}

/// `put(dest, ios_base &, char fill, const tm *t, const char *first, const
/// char *last) const` ([locale.time.put.members]): the pattern's
/// characters copied, and each `%`, with an optional `E` or `O` modifier
/// and a specifier, given to `do_put`. A `%` (or `%E`, `%O`) that ends the
/// pattern is copied as it is (the standard leaves it open; inferred).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?put@?$time_put@DV?$ostreambuf_iterator@DU?$char_traits@D@std@@@std@@@std@@QEBA?AV?$ostreambuf_iterator@DU?$char_traits@D@std@@@2@V32@AEAVios_base@2@DPEBUtm@@PEBD3@Z"
    )
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn put_pattern(
    this: u64,
    ret: u64,
    dest: u64,
    ios: u64,
    fill: u64,
    t: u64,
    first: u64,
    last: u64,
) -> u64 {
    // Room for an iterator on either target.
    let mut cur = [0u64; 2];
    let mut out = [0u64; 2];
    let (cur_at, out_at) = (addr_of(&mut cur), addr_of(&mut out));
    copy_iter(cur_at, dest);
    let mut p = first;
    while first != 0 && p < last {
        let c = read_u8(p);
        p += 1;
        if c != b'%' {
            store(iter(cur_at), c);
            continue;
        }
        if p == last {
            store(iter(cur_at), c);
            break;
        }
        let mut spec = read_u8(p);
        let mut modifier = 0;
        if spec == b'E' || spec == b'O' {
            p += 1;
            if p == last {
                store(iter(cur_at), c);
                store(iter(cur_at), spec);
                break;
            }
            modifier = spec;
            spec = read_u8(p);
        }
        p += 1;
        do_put(this, out_at, cur_at, ios, fill as u8, t, spec, modifier);
        copy_iter(cur_at, out_at);
    }
    copy_iter(ret, cur_at);
    ret
}
