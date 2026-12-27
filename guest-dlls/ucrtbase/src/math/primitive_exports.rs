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
pub extern "C" fn _dexp(out: Ptr, y: f64, exponent: i32) -> i16 {
    let out = nt_types::wide(out);
    construct_pointer(Format::Binary64, out, y.to_bits(), exponent, b"_dexp\0", State::App)
}

/// `short _ldexp(long double *px, long double y, long exp)`: MSVC long double is binary64.
#[unsafe(no_mangle)]
pub extern "C" fn _ldexp(out: Ptr, y: f64, exponent: i32) -> i16 {
    let out = nt_types::wide(out);
    construct_pointer(Format::Binary64, out, y.to_bits(), exponent, b"_ldexp\0", State::App)
}

/// `short _fdexp(float *px, float y, long exp)`.
#[unsafe(no_mangle)]
pub extern "C" fn _fdexp(out: Ptr, y: f32, exponent: i32) -> i16 {
    let out = nt_types::wide(out);
    construct_pointer(Format::Binary32, out, u64::from(y.to_bits()), exponent, b"_fdexp\0", State::App)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__ldexp(out: Ptr, y: f64, exponent: i32) -> i16 {
    let out = nt_types::wide(out);
    construct_pointer(Format::Binary64, out, y.to_bits(), exponent, b"_ldexp\0", State::Os)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__fdexp(out: Ptr, y: f32, exponent: i32) -> i16 {
    let out = nt_types::wide(out);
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
pub extern "C" fn _dnorm(words: Ptr) -> i16 {
    let words = nt_types::wide(words);
    normalize_words(Format::Binary64, words)
}

/// `short _fdnorm(unsigned short *ps)`.
#[unsafe(no_mangle)]
pub extern "C" fn _fdnorm(words: Ptr) -> i16 {
    let words = nt_types::wide(words);
    normalize_words(Format::Binary32, words)
}

/// No CRT state is involved, so the OS twin is the same operation (D154).
#[unsafe(no_mangle)]
pub extern "C" fn _o__dnorm(words: Ptr) -> i16 {
    let words = nt_types::wide(words);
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
pub extern "C" fn _except1(flags: u32, op: i32, arg: f64, result: f64, cw: u32, _unknown: Ptr) -> f64 {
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
            let record = crt::math::fpieee::except_record(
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
            exception.exception_information[0] = nt_types::narrow(&record as *const crt::abi::FpieeeRecord as u64);
            crate::imports::RtlRaiseException(ptr::addr_of(&mut exception));
            // Continued: return the result under cw's controls (the oracle's behaviour).
            load_mxcsr_image((cw & 0xffc0) | (intrinsics::mxcsr() & 0x3f));
            except1_report(flags, op, arg, result, state)
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__except1(flags: u32, op: i32, arg: f64, result: f64, cw: u32, _unknown: Ptr) -> f64 {
    except1_in(flags, op, arg, result, cw, State::Os)
}

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;

/// Where `_fpieee_flt` finds the faulting thread's registers in its
/// `CONTEXT`.
struct FpContext {
    /// The instruction pointer, `usize` wide.
    ip: u64,
    /// The general registers in encoding order.
    gpr: [u64; 16],
    mxcsr: ptr::GuestPtr<u32>,
    /// The other copy of MXCSR a `CONTEXT` has on x64.
    saved_mxcsr: ptr::GuestPtr<u32>,
    /// `Xmm0`, the others following at 16 bytes each.
    xmm: u64,
}

#[cfg(not(target_arch = "x86"))]
impl FpContext {
    fn at(context: u64) -> FpContext {
        use guest_common::field;
        use nt_types::abi::{Context, XmmSaveArea32};
        let context = ptr::GuestPtr::<Context>::new(context);
        // Rax to R15, consecutive in `CONTEXT`.
        let rax = field!(context, Context.rax);
        let flt_save = field!(context, Context.flt_save);
        FpContext {
            ip: field!(context, Context.rip).addr(),
            gpr: core::array::from_fn(|n| rax.add(n).read()),
            mxcsr: field!(context, Context.mx_csr),
            saved_mxcsr: field!(flt_save, XmmSaveArea32.mx_csr),
            xmm: field!(flt_save, XmmSaveArea32.xmm_registers).addr(),
        }
    }
}

/// The SSE state of an x86 `CONTEXT` is the FXSAVE image in
/// `ExtendedRegisters` (D1150).
#[cfg(target_arch = "x86")]
impl FpContext {
    fn at(context: u64) -> FpContext {
        use guest_common::field;
        use nt_types::abi::{Context32, XmmSaveArea32};
        let context = ptr::GuestPtr::<Context32>::new(context);
        let r = |p: ptr::GuestPtr<u32>| u64::from(p.read());
        let mut gpr = [0u64; 16];
        gpr[..8].copy_from_slice(&[
            r(field!(context, Context32.eax)),
            r(field!(context, Context32.ecx)),
            r(field!(context, Context32.edx)),
            r(field!(context, Context32.ebx)),
            r(field!(context, Context32.esp)),
            r(field!(context, Context32.ebp)),
            r(field!(context, Context32.esi)),
            r(field!(context, Context32.edi)),
        ]);
        let image = field!(context, Context32.extended_registers).addr();
        let mxcsr = ptr::GuestPtr::new(image + core::mem::offset_of!(XmmSaveArea32, mx_csr) as u64);
        FpContext {
            ip: field!(context, Context32.eip).addr(),
            gpr,
            mxcsr,
            saved_mxcsr: mxcsr,
            xmm: image + core::mem::offset_of!(XmmSaveArea32, xmm_registers) as u64,
        }
    }
}

/// `int _fpieee_flt(unsigned long code, EXCEPTION_POINTERS *info,
/// int (*handler)(_FPIEEE_RECORD *))`, the D184 subset: scalar SSE
/// instructions, on x86 as on x64 (D1150).
#[unsafe(no_mangle)]
pub extern "C" fn _fpieee_flt(code: u32, info: Ptr, handler: Ptr) -> i32 {
    let info = nt_types::wide(info);
    let handler = nt_types::wide(handler);
    use crt::math::fpieee::{self, FORMAT_FP32, Source};
    if info == 0 || handler == 0 {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    // `EXCEPTION_POINTERS.ContextRecord`, its second pointer.
    let context = ptr::read_ptr(info + ptr::PTR_BYTES);
    if context == 0 {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let context = FpContext::at(context);
    let mxcsr = context.mxcsr.read();
    let Some(cause) = fpieee::cause(code, mxcsr) else { return EXCEPTION_CONTINUE_SEARCH };
    let ip = ptr::read_ptr(context.ip);
    let mut fetch = |address: u64| Some(ptr::read_u8(address));
    let x86 = cfg!(target_arch = "x86");
    let Some(instruction) = fpieee::decode(&mut fetch, ip, &context.gpr, x86) else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    // `Xmm<register>`'s low lane.
    let lane = |register: u8, format: u32| {
        let at = context.xmm + 16 * u64::from(register);
        if format == FORMAT_FP32 { u64::from(ptr::read_u32(at)) } else { ptr::read_u64(at) }
    };
    let destination = lane(instruction.dest, instruction.source_format);
    let source = match instruction.source {
        Source::Register(register) => lane(register, instruction.source_format),
        Source::Memory(address) if instruction.source_format == FORMAT_FP32 => u64::from(ptr::read_u32(address)),
        Source::Memory(address) => ptr::read_u64(address),
    };
    let mut record = fpieee::record(&instruction, mxcsr, cause, destination, source);
    let answer = ptr::cdecl::call1(handler, ptr::addr_of(&mut record)) as i32;
    if answer == EXCEPTION_CONTINUE_EXECUTION {
        let value = fpieee::result(&instruction, &record);
        let at = context.xmm + 16 * u64::from(instruction.dest);
        if instruction.result_format == FORMAT_FP32 {
            ptr::write_u32(at, value as u32)
        } else {
            ptr::write_u64(at, value)
        };
        let clear = !fpieee::to_mxcsr(cause);
        context.mxcsr.write(mxcsr & clear);
        if context.saved_mxcsr.addr() != context.mxcsr.addr() {
            context.saved_mxcsr.write(context.saved_mxcsr.read() & clear);
        }
        ptr::write_ptr(context.ip, ip.wrapping_add(instruction.length));
    }
    answer
}
