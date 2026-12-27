//! `time_put<char, ostreambuf_iterator<char>>` (`xloctime`, D881): the
//! facet `_Getcat` makes, `do_put` over ucrtbase's `strftime` in the "C"
//! locale, and the two `put` members.
//!
//! The facet is ours alone (the program reaches it only through `put` and
//! the vftable), so it carries no `_Tnames` or `_Cvt` of its own: every
//! locale here is the classic one, whose names ucrtbase's `strftime` uses.

use crt::calendar::Tm;
use guest_common::field;

use crate::layout::{Facet, IosBase, Locale, Obj, OstreambufIter, TimePut, TimePutVtbl};
use crate::locale::span;
use crate::ptr::{ByValue, GuestPtr};
use crate::streambuf::EOF;
use crate::{alloc, except, imports, ptr};

/// `_X_TIME`.
const X_TIME: usize = 5;
/// The longest single field `do_put` formats, its leading `!` included.
/// A `%c` of the "C" locale is 24 characters; a longer field is cut to
/// nothing, as `strftime` reports 0 for it.
const FIELD_MAX: usize = 256;

impl OstreambufIter {
    /// `*it++ = c` ([ostreambuf.iter.ops]): `sputc`, also after a store
    /// failed (D1177); a failed `sputc`, or no buffer, marks the iterator
    /// failed, and it stays so.
    fn store(&mut self, c: u8) {
        if self.strbuf.some().is_none_or(|sb| sb.sputc(c) == EOF) {
            self.failed = 1;
        }
    }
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
pub extern "C" fn time_put_getcat(ppf: GuestPtr<Obj<Facet>>, _ploc: Obj<Locale>) -> usize {
    if !ppf.is_null() && ppf.read().is_null() {
        let f = alloc::object::<Facet>().unwrap_or_else(|| except::bad_alloc());
        f.construct(ptr::vt_time_put(), 0);
        ppf.write(f);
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
    _this: Obj<TimePut>,
    ret: GuestPtr<OstreambufIter>,
    dest: GuestPtr<OstreambufIter>,
    _ios: Obj<IosBase>,
    _fill: u8,
    t: GuestPtr<Tm>,
    spec: u8,
    modifier: u8,
) -> GuestPtr<OstreambufIter> {
    let mut fmt = [b'!', b'%', 0, 0, 0];
    if modifier == 0 {
        fmt[2] = spec;
    } else {
        fmt[2] = modifier;
        fmt[3] = spec;
    }
    let mut buf = [0u8; FIELD_MAX];
    let n = imports::strftime(GuestPtr::of(&mut buf).cast(), FIELD_MAX, GuestPtr::of(&mut fmt).cast(), t);
    let mut it = dest.read();
    for &c in buf.get(1..n.min(FIELD_MAX)).unwrap_or(&[]) {
        it.store(c);
    }
    ret.write(it);
    ret
}

impl Obj<TimePut> {
    /// `put(dest, ios, fill, t, spec, modifier)`: `do_put` through the
    /// facet's vftable, and the iterator that it gives.
    fn put(
        self,
        mut dest: OstreambufIter,
        ios: Obj<IosBase>,
        fill: u8,
        t: GuestPtr<Tm>,
        spec: u8,
        modifier: u8,
    ) -> OstreambufIter {
        let mut out = OstreambufIter { failed: 0, _pad0: [0; _], strbuf: Obj::null() };
        let args = (GuestPtr::of(&mut out), ByValue::of(GuestPtr::of(&mut dest)), ios, fill, t, spec, modifier);
        field!(self.vtbl(), TimePutVtbl.do_put).read().call(self, args);
        out
    }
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
pub extern "C" fn put(
    this: Obj<TimePut>,
    ret: GuestPtr<OstreambufIter>,
    dest: GuestPtr<OstreambufIter>,
    ios: Obj<IosBase>,
    fill: u8,
    t: GuestPtr<Tm>,
    spec: u8,
    modifier: u8,
) -> GuestPtr<OstreambufIter> {
    ret.write(this.put(dest.read(), ios, fill, t, spec, modifier));
    ret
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
    this: Obj<TimePut>,
    ret: GuestPtr<OstreambufIter>,
    dest: GuestPtr<OstreambufIter>,
    ios: Obj<IosBase>,
    fill: u8,
    t: GuestPtr<Tm>,
    first: GuestPtr<u8>,
    last: GuestPtr<u8>,
) -> GuestPtr<OstreambufIter> {
    let mut it = dest.read();
    let end = if first.is_null() { 0 } else { span(first, last) };
    let mut at = 0;
    while at < end {
        let c = first.add(at).read();
        at += 1;
        if c != b'%' {
            it.store(c);
            continue;
        }
        if at == end {
            it.store(c);
            break;
        }
        let mut spec = first.add(at).read();
        let mut modifier = 0;
        if spec == b'E' || spec == b'O' {
            at += 1;
            if at == end {
                it.store(c);
                it.store(spec);
                break;
            }
            modifier = spec;
            spec = first.add(at).read();
        }
        at += 1;
        it = this.put(it, ios, fill, t, spec, modifier);
    }
    ret.write(it);
    ret
}
