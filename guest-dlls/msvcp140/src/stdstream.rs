//! `std::cin`, `std::cout` and `std::cerr` (D169), and `std::clog` (M11,
//! D880): constructed at process attach over `basic_filebuf` objects on
//! ucrtbase's `stdin`, `stdout` and `stderr`, which keep no buffer of their
//! own (synchronized with stdio).

use core::sync::atomic::{AtomicU64, AtomicUsize};

use guest_common::field;
use nt_types::wide;

use crate::layout::{BasicIos, Filebuf, IosBase, Istream, Ostream, Slot, vbase};
use crate::{imports, ios, istream, ostream, streambuf};

// The objects are built in place in atomic words, writable through the
// addresses handed out: each array has its class's size and alignment.
const IS: usize = size_of::<Istream>() / 8;
const OS: usize = size_of::<Ostream>() / 8;
const FB: usize = size_of::<Filebuf>() / 8;
const _: () = {
    assert!(size_of::<[AtomicU64; IS]>() == size_of::<Istream>());
    assert!(size_of::<[AtomicU64; OS]>() == size_of::<Ostream>());
    assert!(size_of::<[AtomicU64; FB]>() == size_of::<Filebuf>());
    assert!(align_of::<AtomicU64>() >= align_of::<Istream>());
    assert!(align_of::<AtomicU64>() >= align_of::<Ostream>());
    assert!(align_of::<AtomicU64>() >= align_of::<Filebuf>());
};

#[unsafe(export_name = "?cin@std@@3V?$basic_istream@DU?$char_traits@D@std@@@1@A")]
pub static CIN: [AtomicU64; IS] = [const { AtomicU64::new(0) }; IS];

#[unsafe(export_name = "?cout@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A")]
pub static COUT: [AtomicU64; OS] = [const { AtomicU64::new(0) }; OS];

#[unsafe(export_name = "?cerr@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A")]
pub static CERR: [AtomicU64; OS] = [const { AtomicU64::new(0) }; OS];

#[unsafe(export_name = "?clog@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A")]
pub static CLOG: [AtomicU64; OS] = [const { AtomicU64::new(0) }; OS];

static FB_IN: [AtomicU64; FB] = [const { AtomicU64::new(0) }; FB];
static FB_OUT: [AtomicU64; FB] = [const { AtomicU64::new(0) }; FB];
static FB_ERR: [AtomicU64; FB] = [const { AtomicU64::new(0) }; FB];
static FB_LOG: [AtomicU64; FB] = [const { AtomicU64::new(0) }; FB];

/// `std::_Raise_handler`: the handler `_RAISE` calls when exceptions are
/// disabled; null until a program sets it.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Raise_handler@std@@3P6AXAEBVexception@stdext@@@ZEA"))]
#[cfg_attr(target_arch = "x86", unsafe(export_name = "?_Raise_handler@std@@3P6AXABVexception@stdext@@@ZA"))]
pub static RAISE_HANDLER: AtomicUsize = AtomicUsize::new(0);

fn a<const N: usize>(s: &[AtomicU64; N]) -> u64 {
    s.as_ptr() as u64
}

/// `cerr`, `clog` and `cout`: what the last `ios_base::Init` destructor
/// flushes, in that order (D911).
pub fn flushed_at_exit() -> [u64; 3] {
    [a(&CERR), a(&CLOG), a(&COUT)]
}

/// Construct the standard streams (process attach, after the locale).
pub fn attach() {
    let (fin, fout, ferr) = (a(&FB_IN), a(&FB_OUT), a(&FB_ERR));
    streambuf::filebuf_init(fin, wide(imports::__acrt_iob_func(0)));
    streambuf::filebuf_init(fout, wide(imports::__acrt_iob_func(1)));
    streambuf::filebuf_init(ferr, wide(imports::__acrt_iob_func(2)));
    let (cin, cout, cerr) = (a(&CIN), a(&COUT), a(&CERR));
    istream::ctor(cin, fin, 1, 1);
    ostream::ctor(cout, fout, 1, 1);
    ostream::ctor(cerr, ferr, 1, 1);
    // [narrow.stream.objects]: cin and cerr are tied to cout, and cerr is
    // unit-buffered.
    field!(ios::bios(vbase(cin)), BasicIos.tiestr).put(cout);
    let e = vbase(cerr);
    field!(ios::bios(e), BasicIos.tiestr).put(cout);
    let flags = field!(ios::base(e), IosBase.fmtfl);
    flags.write(flags.read() | crt::iostream::flags::UNITBUF);
    // clog (D880): its own filebuf on stderr, neither tied nor
    // unit-buffered ([narrow.stream.objects] asks neither; what MSVC's own
    // clog sets is not observed).
    let flog = a(&FB_LOG);
    streambuf::filebuf_init(flog, wide(imports::__acrt_iob_func(2)));
    ostream::ctor(a(&CLOG), flog, 1, 1);
}
