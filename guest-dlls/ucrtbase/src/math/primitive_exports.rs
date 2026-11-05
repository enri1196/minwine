// D184: the documented construction and normalization primitives, the
// x64 `_fpieee_flt` subset and the `_except1` candidate. Logic in
// crt::math::{private_construct, fpieee, except_support}.

fn construct_pointer(format: Format, out: u64, y: u64, exponent: i32, name: &[u8], state: State) -> i16 {
    let (outcome, _) = crt::math::private_construct::construct(
        format,
        y,
        exponent,
        crt::math::Environment::from_mxcsr(intrinsics::mxcsr()),
    );
    let result = finish_outcome_in(format, Function::Scalbn, [y, 0, 0], exponent, name, outcome, state);
    if format == Format::Binary64 {
        ptr::write_u64(out, result)
    } else {
        ptr::write_u32(out, result as u32)
    };
    crt::math::private_construct::construct_class(format, y, result)
}

/// `short _dexp(double *px, double y, long exp)`.
#[unsafe(no_mangle)]
pub extern "C" fn _dexp(out: u64, y: f64, exponent: i32) -> i16 {
    construct_pointer(Format::Binary64, out, y.to_bits(), exponent, b"_dexp\0", State::App)
}

/// `short _ldexp(long double *px, long double y, long exp)`: MSVC long double is binary64.
#[unsafe(no_mangle)]
pub extern "C" fn _ldexp(out: u64, y: f64, exponent: i32) -> i16 {
    construct_pointer(Format::Binary64, out, y.to_bits(), exponent, b"_ldexp\0", State::App)
}

/// `short _fdexp(float *px, float y, long exp)`.
#[unsafe(no_mangle)]
pub extern "C" fn _fdexp(out: u64, y: f32, exponent: i32) -> i16 {
    construct_pointer(Format::Binary32, out, u64::from(y.to_bits()), exponent, b"_fdexp\0", State::App)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__ldexp(out: u64, y: f64, exponent: i32) -> i16 {
    construct_pointer(Format::Binary64, out, y.to_bits(), exponent, b"_ldexp\0", State::Os)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__fdexp(out: u64, y: f32, exponent: i32) -> i16 {
    construct_pointer(Format::Binary32, out, u64::from(y.to_bits()), exponent, b"_fdexp\0", State::Os)
}

/// `_dnorm`/`_fdnorm` over `words` little-endian `unsigned short`s, the high
/// word last (`_D0_C = 3`, `_F0_C = 1`). Unchanged values are not written.
fn normalize_words(format: Format, words: u64) -> i16 {
    let count = if format == Format::Binary64 { 4 } else { 2 };
    let mut bits = 0u64;
    for n in 0..count {
        bits |= u64::from(ptr::read_u16(words + 2 * n)) << (16 * n);
    }
    let (out, class) = crt::math::private_construct::normalize(format, bits);
    if out != bits {
        for n in 0..count {
            ptr::write_u16(words + 2 * n, (out >> (16 * n)) as u16);
        }
    }
    class
}

/// `short _dnorm(unsigned short *ps)`.
#[unsafe(no_mangle)]
pub extern "C" fn _dnorm(words: u64) -> i16 {
    normalize_words(Format::Binary64, words)
}

/// `short _fdnorm(unsigned short *ps)`.
#[unsafe(no_mangle)]
pub extern "C" fn _fdnorm(words: u64) -> i16 {
    normalize_words(Format::Binary32, words)
}

/// No CRT state is involved, so the OS twin is the same operation (D154).
#[unsafe(no_mangle)]
pub extern "C" fn _o__dnorm(words: u64) -> i16 {
    normalize_words(Format::Binary64, words)
}

/// Set MXCSR to `target` through the validated portable boundary (D160).
/// A value the processor does not support leaves MXCSR unchanged.
fn load_mxcsr_image(target: u32) {
    let _ = intrinsics::restore_fp_environment(crt::math::control::word(target), crt::math::control::status(target));
}

/// `double _except1(unsigned long flags, int op, double arg, double result,
/// unsigned long cw, void *unknown)`: the D184 candidate. errno and the
/// math-error handler are not touched; `unknown` is not used.
#[unsafe(no_mangle)]
pub extern "C" fn _except1(flags: u32, op: i32, arg: f64, result: f64, cw: u32, _unknown: u64) -> f64 {
    use crt::math::except_support::{Action, except1};
    match except1(flags, result.to_bits(), cw, intrinsics::mxcsr()) {
        Action::Return { bits, mxcsr } => {
            load_mxcsr_image(mxcsr);
            f64::from_bits(bits)
        }
        Action::Raise { code, bit, flagged } => {
            let record = Record(crt::math::fpieee::except_record(
                op as u32,
                cw,
                crt::math::fpieee::flag_from_mxcsr(bit),
                flagged,
                arg.to_bits(),
                result.to_bits(),
            ));
            let parameters = [&record as *const Record as u64];
            crate::imports::RaiseException(code, 0, 1, parameters.as_ptr() as u64);
            // Continued: return the result under cw's controls (the oracle's behaviour).
            load_mxcsr_image((cw & 0xffc0) | (intrinsics::mxcsr() & 0x3f));
            result
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__except1(flags: u32, op: i32, arg: f64, result: f64, cw: u32, unknown: u64) -> f64 {
    _except1(flags, op, arg, result, cw, unknown)
}

/// An `_FPIEEE_RECORD`, aligned as fpieee.h's `_CRT_ALIGN(16)` members require.
#[repr(C, align(16))]
struct Record([u8; crt::math::fpieee::RECORD_SIZE]);

// x64 CONTEXT offsets (winnt.h layout).
const CONTEXT_MXCSR: u64 = 0x34;
const CONTEXT_RAX: u64 = 0x78;
const CONTEXT_RIP: u64 = 0xf8;
const CONTEXT_FLTSAVE_MXCSR: u64 = 0x100 + 0x18;
const CONTEXT_XMM0: u64 = 0x1a0;
const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;

/// `int _fpieee_flt(unsigned long code, EXCEPTION_POINTERS *info,
/// int (*handler)(_FPIEEE_RECORD *))`, the D184 x64 subset.
#[unsafe(no_mangle)]
pub extern "C" fn _fpieee_flt(code: u32, info: u64, handler: u64) -> i32 {
    use crt::math::fpieee::{self, FORMAT_FP32, Source};
    if info == 0 || handler == 0 {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let context = ptr::read_u64(info + 8);
    if context == 0 {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let mxcsr = ptr::read_u32(context + CONTEXT_MXCSR);
    let Some(cause) = fpieee::cause(code, mxcsr) else { return EXCEPTION_CONTINUE_SEARCH };
    let rip = ptr::read_u64(context + CONTEXT_RIP);
    let mut gpr = [0u64; 16];
    for (n, value) in gpr.iter_mut().enumerate() {
        *value = ptr::read_u64(context + CONTEXT_RAX + 8 * n as u64);
    }
    let mut fetch = |address: u64| Some(ptr::read_u8(address));
    let Some(instruction) = fpieee::decode(&mut fetch, rip, &gpr) else { return EXCEPTION_CONTINUE_SEARCH };
    let lane = |register: u8, format: u32| {
        let at = context + CONTEXT_XMM0 + 16 * u64::from(register);
        if format == FORMAT_FP32 { u64::from(ptr::read_u32(at)) } else { ptr::read_u64(at) }
    };
    let destination = lane(instruction.dest, instruction.source_format);
    let source = match instruction.source {
        Source::Register(register) => lane(register, instruction.source_format),
        Source::Memory(address) if instruction.source_format == FORMAT_FP32 => u64::from(ptr::read_u32(address)),
        Source::Memory(address) => ptr::read_u64(address),
    };
    let mut record = Record(fpieee::record(&instruction, mxcsr, cause, destination, source));
    let answer = ptr::call1(handler, &mut record as *mut Record as u64) as i32;
    if answer == EXCEPTION_CONTINUE_EXECUTION {
        let value = fpieee::result(&instruction, &record.0);
        let at = context + CONTEXT_XMM0 + 16 * u64::from(instruction.dest);
        if instruction.result_format == FORMAT_FP32 {
            ptr::write_u32(at, value as u32)
        } else {
            ptr::write_u64(at, value)
        };
        let clear = !fpieee::to_mxcsr(cause);
        ptr::write_u32(context + CONTEXT_MXCSR, ptr::read_u32(context + CONTEXT_MXCSR) & clear);
        ptr::write_u32(context + CONTEXT_FLTSAVE_MXCSR, ptr::read_u32(context + CONTEXT_FLTSAVE_MXCSR) & clear);
        ptr::write_u64(context + CONTEXT_RIP, rip.wrapping_add(instruction.length));
    }
    answer
}
