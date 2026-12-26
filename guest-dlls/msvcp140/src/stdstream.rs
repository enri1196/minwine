//! `std::cin`, `std::cout` and `std::cerr` (D169), and `std::clog` (M11,
//! D880): constructed at process attach over `basic_filebuf` objects on
//! ucrtbase's `stdin`, `stdout` and `stderr`, which keep no buffer of their
//! own (synchronized with stdio).

use core::sync::atomic::AtomicUsize;

use guest_common::field;

use crate::imports;
use crate::layout::{Filebuf, IosBase, Istream, Obj, Ostream, Streambuf};
use crate::ptr::StaticObj;

#[unsafe(export_name = "?cin@std@@3V?$basic_istream@DU?$char_traits@D@std@@@1@A")]
pub static CIN: StaticObj<Istream<u8>> = StaticObj::new();

#[unsafe(export_name = "?cout@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A")]
pub static COUT: StaticObj<Ostream<u8>> = StaticObj::new();

#[unsafe(export_name = "?cerr@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A")]
pub static CERR: StaticObj<Ostream<u8>> = StaticObj::new();

#[unsafe(export_name = "?clog@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A")]
pub static CLOG: StaticObj<Ostream<u8>> = StaticObj::new();

static FB_IN: StaticObj<Filebuf> = StaticObj::new();
static FB_OUT: StaticObj<Filebuf> = StaticObj::new();
static FB_ERR: StaticObj<Filebuf> = StaticObj::new();
static FB_LOG: StaticObj<Filebuf> = StaticObj::new();

/// `std::_Raise_handler`: the handler `_RAISE` calls when exceptions are
/// disabled; null until a program sets it.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Raise_handler@std@@3P6AXAEBVexception@stdext@@@ZEA"))]
#[cfg_attr(target_arch = "x86", unsafe(export_name = "?_Raise_handler@std@@3P6AXABVexception@stdext@@@ZA"))]
pub static RAISE_HANDLER: AtomicUsize = AtomicUsize::new(0);

/// `cerr`, `clog` and `cout`: what the last `ios_base::Init` destructor
/// flushes, in that order (D911).
pub fn flushed_at_exit() -> [Obj<Ostream<u8>>; 3] {
    [CERR.obj(), CLOG.obj(), COUT.obj()]
}

/// The file buffer `fb` over ucrtbase's standard stream `index`.
fn open(fb: &'static StaticObj<Filebuf>, index: u32) -> Obj<Streambuf<u8>> {
    fb.obj().construct(imports::__acrt_iob_func(index));
    fb.obj().base()
}

/// Construct the standard streams (process attach, after the locale).
pub fn attach() {
    let (fin, fout, ferr) = (open(&FB_IN, 0), open(&FB_OUT, 1), open(&FB_ERR, 2));
    let (cin, cout, cerr) = (CIN.obj(), COUT.obj(), CERR.obj());
    cin.construct(fin, true, true);
    cout.construct(fout, true, true);
    cerr.construct(ferr, true, true);
    // [narrow.stream.objects]: cin and cerr are tied to cout, and cerr is
    // unit-buffered.
    cin.ios().set_tie(cout);
    cerr.ios().set_tie(cout);
    let flags = field!(*cerr.ios().base(), IosBase.fmtfl);
    flags.write(flags.read() | crt::iostream::flags::UNITBUF);
    // clog (D880): its own filebuf on stderr, neither tied nor
    // unit-buffered ([narrow.stream.objects] asks neither; what MSVC's own
    // clog sets is not observed).
    CLOG.obj().construct(open(&FB_LOG, 2), true, true);
}
