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
    let w = ptr::GuestPtr::<u16>::new(words);
    let mut bits = 0u64;
    for n in 0..count {
        bits |= u64::from(w.add(n).read()) << (16 * n);
    }
    let (out, class) = crt::math::private_construct::normalize(format, bits);
    if out != bits {
        for n in 0..count {
            w.add(n).write((out >> (16 * n)) as u16);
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
/// unsigned long cw, void *unknown)`: D187 pins native errno and op-20
/// callback behaviour; combined-flag dispatch/records remain candidates.
#[unsafe(no_mangle)]
pub extern "C" fn _except1(flags: u32, op: i32, arg: f64, result: f64, cw: u32, _unknown: u64) -> f64 {
    except1_in(flags, op, arg, result, cw, State::App)
}

fn except1_report(flags: u32, op: i32, arg: f64, result: f64, state: State) -> f64 {
    let Some((kind, error)) = crt::math::except_support::error_report(flags) else { return result };
    let handler = if state == State::App && op == 20 { crate::startup::user_matherr() } else { 0 };
    if handler != 0 {
        let mut exception = guest_common::math::Exception { kind, name: c"exp".as_ptr() as u64, arg1: arg, arg2: 0.0, retval: result };
        if ptr::call1(handler, &mut exception as *mut _ as u64) as i32 != 0 {
            return exception.retval;
        }
    }
    if let Some(error) = error {
        crate::errno::set_in(state, error);
    }
    result
}

fn except1_in(flags: u32, op: i32, arg: f64, result: f64, cw: u32, state: State) -> f64 {
    use crt::math::except_support::{Action, except1};
    match except1(flags, result.to_bits(), cw, intrinsics::mxcsr()) {
        Action::Return { bits, mxcsr } => {
            load_mxcsr_image(mxcsr);
            except1_report(flags, op, arg, f64::from_bits(bits), state)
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
            // A native software-origin record has flag0x80 (artifact857).
            // The public RaiseException adapter masks caller flags; build the
            // bounded EXCEPTION_RECORD and use ntdll to preserve this flag.
            let mut exception = [0u64; 20];
            exception[0] = u64::from(code) | (0x80 << 32);
            exception[3] = 1;
            exception[4] = &record as *const Record as u64;
            crate::imports::RtlRaiseException(exception.as_mut_ptr() as u64);
            // Continued: return the result under cw's controls (the oracle's behaviour).
            load_mxcsr_image((cw & 0xffc0) | (intrinsics::mxcsr() & 0x3f));
            except1_report(flags, op, arg, result, state)
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__except1(flags: u32, op: i32, arg: f64, result: f64, cw: u32, _unknown: u64) -> f64 {
    except1_in(flags, op, arg, result, cw, State::Os)
}

/// An `_FPIEEE_RECORD`, aligned as fpieee.h's `_CRT_ALIGN(16)` members require.
#[repr(C, align(16))]
struct Record([u8; crt::math::fpieee::RECORD_SIZE]);

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;

/// `int _fpieee_flt(unsigned long code, EXCEPTION_POINTERS *info,
/// int (*handler)(_FPIEEE_RECORD *))`, the D184 x64 subset.
#[unsafe(no_mangle)]
pub extern "C" fn _fpieee_flt(code: u32, info: u64, handler: u64) -> i32 {
    use crt::math::fpieee::{self, FORMAT_FP32, Source};
    use guest_common::field;
    use guest_common::ptr::GuestPtr;
    use nt_types::abi::{Context, ExceptionPointers, M128A, XmmSaveArea32};
    if info == 0 || handler == 0 {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let context = GuestPtr::<Context>::new(field!(GuestPtr::<ExceptionPointers>::new(info), ExceptionPointers.context_record).read());
    if context.is_null() {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let mxcsr = field!(context, Context.mx_csr).read();
    let Some(cause) = fpieee::cause(code, mxcsr) else { return EXCEPTION_CONTINUE_SEARCH };
    let rip = field!(context, Context.rip).read();
    // Rax to R15, consecutive in `CONTEXT`.
    let rax = field!(context, Context.rax);
    let mut gpr = [0u64; 16];
    for (n, value) in gpr.iter_mut().enumerate() {
        *value = rax.add(n).read();
    }
    let mut fetch = |address: u64| Some(ptr::read_u8(address));
    let Some(instruction) = fpieee::decode(&mut fetch, rip, &gpr) else { return EXCEPTION_CONTINUE_SEARCH };
    let flt_save = field!(context, Context.flt_save);
    // `Xmm<register>`'s low lane.
    let xmm = |register: u8| -> GuestPtr<M128A> {
        field!(flt_save, XmmSaveArea32.xmm_registers).cast::<M128A>().add(usize::from(register))
    };
    let lane = |register: u8, format: u32| {
        let at = xmm(register);
        if format == FORMAT_FP32 { u64::from(at.cast::<u32>().read()) } else { at.cast::<u64>().read() }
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
        let at = xmm(instruction.dest);
        if instruction.result_format == FORMAT_FP32 {
            at.cast::<u32>().write(value as u32)
        } else {
            at.cast::<u64>().write(value)
        };
        let clear = !fpieee::to_mxcsr(cause);
        let mx_csr = field!(context, Context.mx_csr);
        mx_csr.write(mx_csr.read() & clear);
        let flt_mx_csr = field!(flt_save, XmmSaveArea32.mx_csr);
        flt_mx_csr.write(flt_mx_csr.read() & clear);
        field!(context, Context.rip).write(rip.wrapping_add(instruction.length));
    }
    answer
}
