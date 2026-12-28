// D184: the documented construction and normalization primitives, the
// x64 `_fpieee_flt` subset and the `_except1` candidate. Logic in
// crt::math::{private_construct, fpieee, except_support}.

/// `_dexp`: `y` times two to the `exponent`, written at `out`.
fn construct_at<T: Float>(out: GuestPtr<T>, y: T, exponent: i32, name: &[u8], state: State) -> i16 {
    let environment = crt::math::Environment::from_mxcsr(intrinsics::mxcsr());
    let (outcome, _) = crt::math::private_construct::construct(T::FORMAT, y.bits(), exponent, environment);
    let args = [y.bits(), 0, 0];
    let result = finish_outcome_in(T::FORMAT, Function::Scalbn, args, exponent, name, outcome, state);
    out.write(T::of(result));
    crt::math::private_construct::construct_class(T::FORMAT, y.bits(), result)
}

/// `short _dexp(double *px, double y, long exp)`.
#[unsafe(no_mangle)]
pub extern "C" fn _dexp(out: GuestPtr<f64>, y: f64, exponent: i32) -> i16 {
    construct_at(out, y, exponent, b"_dexp\0", State::App)
}

/// `short _ldexp(long double *px, long double y, long exp)`: MSVC long double is binary64.
#[unsafe(no_mangle)]
pub extern "C" fn _ldexp(out: GuestPtr<f64>, y: f64, exponent: i32) -> i16 {
    construct_at(out, y, exponent, b"_ldexp\0", State::App)
}

/// `short _fdexp(float *px, float y, long exp)`.
#[unsafe(no_mangle)]
pub extern "C" fn _fdexp(out: GuestPtr<f32>, y: f32, exponent: i32) -> i16 {
    construct_at(out, y, exponent, b"_fdexp\0", State::App)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__ldexp(out: GuestPtr<f64>, y: f64, exponent: i32) -> i16 {
    construct_at(out, y, exponent, b"_ldexp\0", State::Os)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__fdexp(out: GuestPtr<f32>, y: f32, exponent: i32) -> i16 {
    construct_at(out, y, exponent, b"_fdexp\0", State::Os)
}

/// `_dnorm`/`_fdnorm` over `N` little-endian `unsigned short`s, the high
/// word last (`_D0_C = 3`, `_F0_C = 1`). Unchanged values are not written.
fn normalize_words<const N: usize>(format: Format, words: GuestPtr<u16>) -> i16 {
    let words = words.cast::<[u16; N]>();
    let bits = words.read().iter().rev().fold(0u64, |bits, &word| bits << 16 | u64::from(word));
    let (out, class) = crt::math::private_construct::normalize(format, bits);
    if out != bits {
        words.write(core::array::from_fn(|n| (out >> (16 * n)) as u16));
    }
    class
}

/// `short _dnorm(unsigned short *ps)`.
#[unsafe(no_mangle)]
pub extern "C" fn _dnorm(words: GuestPtr<u16>) -> i16 {
    normalize_words::<4>(Format::Binary64, words)
}

/// `short _fdnorm(unsigned short *ps)`.
#[unsafe(no_mangle)]
pub extern "C" fn _fdnorm(words: GuestPtr<u16>) -> i16 {
    normalize_words::<2>(Format::Binary32, words)
}

/// No CRT state is involved, so the OS twin is the same operation (D154).
#[unsafe(no_mangle)]
pub extern "C" fn _o__dnorm(words: GuestPtr<u16>) -> i16 {
    normalize_words::<4>(Format::Binary64, words)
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
pub extern "C" fn _except1(flags: u32, op: i32, arg: f64, result: f64, cw: u32, _unknown: GuestPtr<c_void>) -> f64 {
    except1_in(flags, op, arg, result, cw, State::App)
}

fn except1_report(flags: u32, op: i32, arg: f64, result: f64, state: State) -> f64 {
    let Some((kind, error)) = crt::math::except_support::error_report(flags) else { return result };
    let handler = if state == State::App && op == 20 { crate::startup::user_matherr().get() } else { None };
    if let Some(handler) = handler {
        let mut exception = guest_common::math::Exception { kind, name: nt_types::narrow(c"exp".as_ptr() as u64), arg1: arg, arg2: 0.0, retval: result };
        if handler.call((GuestPtr::of(&mut exception),)) != 0 {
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
            let mut record = crt::math::fpieee::except_record(
                op as u32,
                cw,
                crt::math::fpieee::flag_from_mxcsr(bit),
                flagged,
                arg.to_bits(),
                result.to_bits(),
            );
            // A native software-origin record has flag0x80 (artifact857).
            // The public RaiseException adapter masks caller flags; build the
            // bounded EXCEPTION_RECORD and use ntdll to preserve this flag.
            let mut exception = nt_types::abi::ExceptionRecord {
                exception_code: code,
                exception_flags: nt_types::abi::ExceptionRecord::SOFTWARE,
                number_parameters: 1,
                ..Default::default()
            };
            exception.exception_information[0] = GuestPtr::of(&mut record).arg();
            crate::imports::RtlRaiseException(GuestPtr::of(&mut exception));
            // Continued: return the result under cw's controls (the oracle's behaviour).
            load_mxcsr_image((cw & 0xffc0) | (intrinsics::mxcsr() & 0x3f));
            except1_report(flags, op, arg, result, state)
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__except1(flags: u32, op: i32, arg: f64, result: f64, cw: u32, _unknown: GuestPtr<c_void>) -> f64 {
    except1_in(flags, op, arg, result, cw, State::Os)
}

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;

/// Where `_fpieee_flt` finds the faulting thread's registers in its
/// `CONTEXT`.
struct FpContext {
    ip: GuestPtr<usize>,
    /// The general registers in encoding order.
    gpr: [u64; 16],
    mxcsr: GuestPtr<u32>,
    /// The other copy of MXCSR a `CONTEXT` has on x64.
    saved_mxcsr: GuestPtr<u32>,
    /// `Xmm0` and those that follow it.
    xmm: GuestPtr<[u64; 2]>,
}

#[cfg(not(target_arch = "x86"))]
impl FpContext {
    fn at(context: GuestPtr<Context>) -> FpContext {
        // Rax to R15, consecutive in `CONTEXT`.
        let rax = field!(context, Context.rax);
        let flt_save = field!(context, Context.flt_save);
        FpContext {
            ip: field!(context, Context.rip).cast(),
            gpr: core::array::from_fn(|n| rax.add(n).read()),
            mxcsr: field!(context, Context.mx_csr),
            saved_mxcsr: field!(flt_save, XmmSaveArea32.mx_csr),
            xmm: field!(flt_save, XmmSaveArea32.xmm_registers).cast(),
        }
    }
}

/// The SSE state of an x86 `CONTEXT` is the FXSAVE image in
/// `ExtendedRegisters` (D1150).
#[cfg(target_arch = "x86")]
impl FpContext {
    fn at(context: GuestPtr<Context>) -> FpContext {
        let r = |p: GuestPtr<u32>| u64::from(p.read());
        let mut gpr = [0u64; 16];
        gpr[..8].copy_from_slice(&[
            r(field!(context, Context.eax)),
            r(field!(context, Context.ecx)),
            r(field!(context, Context.edx)),
            r(field!(context, Context.ebx)),
            r(field!(context, Context.esp)),
            r(field!(context, Context.ebp)),
            r(field!(context, Context.esi)),
            r(field!(context, Context.edi)),
        ]);
        let image = field!(context, Context.extended_registers).cast::<XmmSaveArea32>();
        let mxcsr = field!(image, XmmSaveArea32.mx_csr);
        FpContext {
            ip: field!(context, Context.eip).cast(),
            gpr,
            mxcsr,
            saved_mxcsr: mxcsr,
            xmm: field!(image, XmmSaveArea32.xmm_registers).cast(),
        }
    }
}

/// A scalar of `format` in guest memory.
fn scalar<T>(at: GuestPtr<T>, format: u32) -> u64 {
    if format == FORMAT_FP32 { u64::from(at.cast::<u32>().read()) } else { at.cast::<u64>().read() }
}

/// `int (*)(_FPIEEE_RECORD *)`, what `_fpieee_flt` asks for the result.
pub type FpieeeHandler = extern "C" fn(GuestPtr<FpieeeRecord>) -> i32;

/// `int _fpieee_flt(unsigned long code, EXCEPTION_POINTERS *info,
/// int (*handler)(_FPIEEE_RECORD *))`, the D184 subset: scalar SSE
/// instructions, on x86 as on x64 (D1150).
#[unsafe(no_mangle)]
pub extern "C" fn _fpieee_flt(code: u32, info: GuestPtr<ExceptionPointers>, handler: FnPtr<FpieeeHandler>) -> i32 {
    let Some(handler) = handler.get() else { return EXCEPTION_CONTINUE_SEARCH };
    if info.is_null() {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let context = field!(info, ExceptionPointers.context_record).cast::<GuestPtr<Context>>().read();
    if context.is_null() {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let context = FpContext::at(context);
    let mxcsr = context.mxcsr.read();
    let Some(cause) = fpieee::cause(code, mxcsr) else { return EXCEPTION_CONTINUE_SEARCH };
    let ip = context.ip.read() as u64;
    // The instruction's bytes, and an operand's address that it computes.
    let mut fetch = |address: u64| Some(GuestPtr::<u8>::new(address).read()); // raw-address: the instruction pointer
    let x86 = cfg!(target_arch = "x86");
    let Some(instruction) = fpieee::decode(&mut fetch, ip, &context.gpr, x86) else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    // `Xmm<register>`'s low lane.
    let lane = |register: u8, format: u32| scalar(context.xmm.add(usize::from(register)), format);
    let destination = lane(instruction.dest, instruction.source_format);
    let source = match instruction.source {
        Source::Register(register) => lane(register, instruction.source_format),
        Source::Memory(address) => scalar(GuestPtr::<u8>::new(address), instruction.source_format), // raw-address: computed from registers
    };
    let mut record = fpieee::record(&instruction, mxcsr, cause, destination, source);
    let answer = handler.call((GuestPtr::of(&mut record),));
    if answer == EXCEPTION_CONTINUE_EXECUTION {
        let value = fpieee::result(&instruction, &record);
        let at = context.xmm.add(usize::from(instruction.dest));
        if instruction.result_format == FORMAT_FP32 {
            at.cast::<u32>().write(value as u32)
        } else {
            at.cast::<u64>().write(value)
        };
        let clear = !fpieee::to_mxcsr(cause);
        context.mxcsr.write(mxcsr & clear);
        if context.saved_mxcsr != context.mxcsr {
            context.saved_mxcsr.write(context.saved_mxcsr.read() & clear);
        }
        context.ip.write(ip.wrapping_add(instruction.length) as usize);
    }
    answer
}
