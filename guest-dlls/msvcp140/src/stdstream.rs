//! `std::cin`, `std::cout` and `std::cerr` (D169): constructed at process
//! attach over `basic_filebuf` objects on ucrtbase's `stdin`, `stdout` and
//! `stderr`, which keep no buffer of their own (synchronized with stdio).

use core::sync::atomic::AtomicU64;

use guest_common::ptr::{read_u32, write_u32, write_u64};

use crate::layout::{basic_ios, filebuf, ios_base, stream, vbase};
use crate::{imports, istream, ostream, streambuf};

#[unsafe(export_name = "?cin@std@@3V?$basic_istream@DU?$char_traits@D@std@@@1@A")]
pub static CIN: [AtomicU64; stream::ISTREAM_SIZE / 8] = [const { AtomicU64::new(0) }; stream::ISTREAM_SIZE / 8];

#[unsafe(export_name = "?cout@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A")]
pub static COUT: [AtomicU64; stream::OSTREAM_SIZE / 8] = [const { AtomicU64::new(0) }; stream::OSTREAM_SIZE / 8];

#[unsafe(export_name = "?cerr@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A")]
pub static CERR: [AtomicU64; stream::OSTREAM_SIZE / 8] = [const { AtomicU64::new(0) }; stream::OSTREAM_SIZE / 8];

const FB: usize = filebuf::SIZE as usize / 8;
static FB_IN: [AtomicU64; FB] = [const { AtomicU64::new(0) }; FB];
static FB_OUT: [AtomicU64; FB] = [const { AtomicU64::new(0) }; FB];
static FB_ERR: [AtomicU64; FB] = [const { AtomicU64::new(0) }; FB];

/// `std::_Raise_handler`: the handler `_RAISE` calls when exceptions are
/// disabled; null until a program sets it.
#[unsafe(export_name = "?_Raise_handler@std@@3P6AXAEBVexception@stdext@@@ZEA")]
pub static RAISE_HANDLER: AtomicU64 = AtomicU64::new(0);

fn a<const N: usize>(s: &[AtomicU64; N]) -> u64 {
    s.as_ptr() as u64
}

/// Construct the standard streams (process attach, after the locale).
pub fn attach() {
    let (fin, fout, ferr) = (a(&FB_IN), a(&FB_OUT), a(&FB_ERR));
    streambuf::filebuf_init(fin, imports::__acrt_iob_func(0));
    streambuf::filebuf_init(fout, imports::__acrt_iob_func(1));
    streambuf::filebuf_init(ferr, imports::__acrt_iob_func(2));
    let (cin, cout, cerr) = (a(&CIN), a(&COUT), a(&CERR));
    istream::ctor(cin, fin, 1, 1);
    ostream::ctor(cout, fout, 1, 1);
    ostream::ctor(cerr, ferr, 1, 1);
    // [narrow.stream.objects]: cin and cerr are tied to cout, and cerr is
    // unit-buffered.
    write_u64(vbase(cin) + basic_ios::TIESTR, cout);
    let e = vbase(cerr);
    write_u64(e + basic_ios::TIESTR, cout);
    write_u32(e + ios_base::FMTFL, read_u32(e + ios_base::FMTFL) | crt::iostream::flags::UNITBUF as u32);
}
