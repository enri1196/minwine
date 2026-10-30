//! Test-only glibc references, explicitly resolved in libm (D122/D123).
//! Rust's static compiler runtime can define hidden math symbols. Direct
//! link_name calls are therefore insufficient to identify the reference.

use crate::fp;
use core::ffi::{c_char, c_int, c_void};
use std::ffi::{CStr, CString};
use std::sync::OnceLock;

const NAMES: [&str; 61] = [
    "sqrt",
    "floor",
    "ceil",
    "trunc",
    "round",
    "nearbyint",
    "rint",
    "fabs",
    "fmod",
    "remainder",
    "fmin",
    "fmax",
    "fdim",
    "copysign",
    "nextafter",
    "fma",
    "ldexp",
    "frexp",
    "modf",
    "scalbn",
    "scalbln",
    "logb",
    "log",
    "log2",
    "log10",
    "log1p",
    "exp",
    "exp2",
    "expm1",
    "atan",
    "atan2",
    "asin",
    "acos",
    "cbrt",
    "hypot",
    "sinh",
    "cosh",
    "tanh",
    "asinh",
    "acosh",
    "atanh",
    "pow",
    "sin",
    "cos",
    "tan",
    "remquo",
    "ilogb",
    "lrint",
    "llrint",
    "lround",
    "llround",
    "erf",
    "erfc",
    "tgamma",
    "lgamma",
    "j0",
    "j1",
    "jn",
    "y0",
    "y1",
    "yn",
];

#[derive(Clone, Copy, Debug)]
pub struct Observation {
    pub bits: u64,
    pub extra: u64,
    pub integer: i32,
    pub flags: u32,
    pub errno: i32,
}

#[repr(C)]
struct DlInfo {
    filename: *const c_char,
    base: *mut c_void,
    symbol: *const c_char,
    address: *mut c_void,
}

#[link(name = "m")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dladdr(address: *const c_void, info: *mut DlInfo) -> c_int;
    #[link_name = "__errno_location"]
    fn glibc_errno() -> *mut i32;
    #[link_name = "gnu_get_libc_version"]
    fn glibc_version() -> *const c_char;
}

fn library_of(address: usize) -> String {
    let mut info = DlInfo {
        filename: core::ptr::null(),
        base: core::ptr::null_mut(),
        symbol: core::ptr::null(),
        address: core::ptr::null_mut(),
    };
    // SAFETY: dladdr observes a live loaded symbol; info is a writable local
    // of the glibc Dl_info layout. Libraries are never unloaded here.
    assert_ne!(unsafe { dladdr(address as *const c_void, &mut info) }, 0);
    assert!(!info.filename.is_null());
    // SAFETY: successful dladdr returns a process-lifetime C filename.
    unsafe { CStr::from_ptr(info.filename) }.to_str().expect("library filename UTF-8").to_owned()
}

fn symbols() -> &'static [usize; 2 * NAMES.len()] {
    static SYMBOLS: OnceLock<[usize; 2 * NAMES.len()]> = OnceLock::new();
    SYMBOLS.get_or_init(|| {
        // SAFETY: constant NUL-terminated SONAME and RTLD_NOW. Intentionally
        // keep the handle open for the process lifetime of cached pointers.
        let handle = unsafe { dlopen(c"libm.so.6".as_ptr(), 2) };
        assert!(!handle.is_null(), "glibc libm reference unavailable");
        core::array::from_fn(|i| {
            let name = CString::new(format!("{}{}", NAMES[i / 2], if i % 2 == 1 { "f" } else { "" })).unwrap();
            // SAFETY: handle is a live libm object and name is terminated.
            let address = unsafe { dlsym(handle, name.as_ptr()) } as usize;
            assert_ne!(address, 0, "missing glibc reference {name:?}");
            let library = library_of(address);
            assert!(library.contains("libm.so"), "reference {name:?} resolved outside libm: {library}");
            address
        })
    })
}

pub fn reference_symbols() -> Vec<(String, String, usize)> {
    symbols()
        .iter()
        .enumerate()
        .map(|(i, &p)| (format!("{}{}", NAMES[i / 2], if i % 2 == 1 { "f" } else { "" }), library_of(p), p))
        .collect()
}

pub fn version() -> &'static str {
    // SAFETY: glibc returns a process-lifetime NUL-terminated string.
    let ptr = unsafe { glibc_version() };
    // SAFETY: guaranteed by gnu_get_libc_version's documented contract.
    unsafe { CStr::from_ptr(ptr) }.to_str().expect("ASCII glibc version")
}

/// Invoke a strongly identified libm symbol, never a same-named host runtime
/// definition. The caller establishes a fresh reference environment.
pub fn reference_call(name: &str, single: bool, args: [u64; 3], n: i32) -> Observation {
    let index = NAMES.iter().position(|&s| s == name).expect("missing reference descriptor");
    let address = symbols()[2 * index + usize::from(single)];
    // SAFETY: glibc's thread-local errno pointer is valid on this thread.
    let errno = unsafe { glibc_errno() };
    // SAFETY: pointer is to this thread's live errno cell.
    let saved_errno = unsafe { errno.read() };
    // SAFETY: same live thread-local cell, no outstanding Rust borrow.
    unsafe { errno.write(7103) };
    let mut extra = 0u64;
    let mut integer = 0i32;
    macro_rules! function {
        ($ty:ty) => {{
            // SAFETY: the fixed descriptor and precision select exactly the
            // documented C ABI for this dlsym address; handle never closes.
            unsafe { core::mem::transmute::<usize, $ty>(address) }
        }};
    }
    let bits =
        if name == "ilogb" {
            if single {
                function!(extern "C" fn(f32) -> i32)(f32::from_bits(args[0] as u32)) as i64 as u64
            } else {
                function!(extern "C" fn(f64) -> i32)(f64::from_bits(args[0])) as i64 as u64
            }
        } else if matches!(name, "lrint" | "llrint" | "lround" | "llround") {
            if single {
                let x = f32::from_bits(args[0] as u32);
                if matches!(name, "lrint" | "lround") {
                    function!(extern "C" fn(f32) -> core::ffi::c_long)(x) as i64 as u64
                } else {
                    function!(extern "C" fn(f32) -> core::ffi::c_longlong)(x) as u64
                }
            } else {
                let x = f64::from_bits(args[0]);
                if matches!(name, "lrint" | "lround") {
                    function!(extern "C" fn(f64) -> core::ffi::c_long)(x) as i64 as u64
                } else {
                    function!(extern "C" fn(f64) -> core::ffi::c_longlong)(x) as u64
                }
            }
        } else if single {
            let [x, y, z] = args.map(|b| f32::from_bits(b as u32));
            let result = match name {
                "fma" => function!(extern "C" fn(f32, f32, f32) -> f32)(x, y, z),
                "jn" | "yn" => function!(extern "C" fn(i32, f32) -> f32)(n, x),
                "remquo" => function!(extern "C" fn(f32, f32, &mut i32) -> f32)(x, y, &mut integer),
                "ldexp" | "scalbn" => function!(extern "C" fn(f32, i32) -> f32)(x, n),
                "scalbln" => function!(extern "C" fn(f32, core::ffi::c_long) -> f32)(x, n.into()),
                "frexp" => function!(extern "C" fn(f32, &mut i32) -> f32)(x, &mut integer),
                "modf" => {
                    let mut part = 0f32;
                    let result = function!(extern "C" fn(f32, &mut f32) -> f32)(x, &mut part);
                    extra = u64::from(part.to_bits());
                    result
                }
                "fmod" | "remainder" | "fmin" | "fmax" | "fdim" | "copysign" | "nextafter" | "atan2" | "hypot"
                | "pow" => function!(extern "C" fn(f32, f32) -> f32)(x, y),
                _ if matches!(
                    name,
                    "sqrt"
                        | "floor"
                        | "ceil"
                        | "trunc"
                        | "round"
                        | "nearbyint"
                        | "rint"
                        | "fabs"
                        | "logb"
                        | "log"
                        | "log2"
                        | "log10"
                        | "log1p"
                        | "exp"
                        | "exp2"
                        | "expm1"
                        | "atan"
                        | "asin"
                        | "acos"
                        | "cbrt"
                        | "sinh"
                        | "cosh"
                        | "tanh"
                        | "asinh"
                        | "acosh"
                        | "atanh"
                        | "sin"
                        | "cos"
                        | "tan"
                        | "erf"
                        | "erfc"
                        | "tgamma"
                        | "lgamma"
                        | "j0"
                        | "j1"
                        | "y0"
                        | "y1"
                ) =>
                {
                    function!(extern "C" fn(f32) -> f32)(x)
                }
                _ => panic!("missing typed native reference ABI: {name}"),
            };
            u64::from(result.to_bits())
        } else {
            let [x, y, z] = args.map(f64::from_bits);
            let result = match name {
                "fma" => function!(extern "C" fn(f64, f64, f64) -> f64)(x, y, z),
                "jn" | "yn" => function!(extern "C" fn(i32, f64) -> f64)(n, x),
                "remquo" => function!(extern "C" fn(f64, f64, &mut i32) -> f64)(x, y, &mut integer),
                "ldexp" | "scalbn" => function!(extern "C" fn(f64, i32) -> f64)(x, n),
                "scalbln" => function!(extern "C" fn(f64, core::ffi::c_long) -> f64)(x, n.into()),
                "frexp" => function!(extern "C" fn(f64, &mut i32) -> f64)(x, &mut integer),
                "modf" => {
                    let mut part = 0f64;
                    let result = function!(extern "C" fn(f64, &mut f64) -> f64)(x, &mut part);
                    extra = part.to_bits();
                    result
                }
                "fmod" | "remainder" | "fmin" | "fmax" | "fdim" | "copysign" | "nextafter" | "atan2" | "hypot"
                | "pow" => function!(extern "C" fn(f64, f64) -> f64)(x, y),
                _ if matches!(
                    name,
                    "sqrt"
                        | "floor"
                        | "ceil"
                        | "trunc"
                        | "round"
                        | "nearbyint"
                        | "rint"
                        | "fabs"
                        | "logb"
                        | "log"
                        | "log2"
                        | "log10"
                        | "log1p"
                        | "exp"
                        | "exp2"
                        | "expm1"
                        | "atan"
                        | "asin"
                        | "acos"
                        | "cbrt"
                        | "sinh"
                        | "cosh"
                        | "tanh"
                        | "asinh"
                        | "acosh"
                        | "atanh"
                        | "sin"
                        | "cos"
                        | "tan"
                        | "erf"
                        | "erfc"
                        | "tgamma"
                        | "lgamma"
                        | "j0"
                        | "j1"
                        | "y0"
                        | "y1"
                ) =>
                {
                    function!(extern "C" fn(f64) -> f64)(x)
                }
                _ => panic!("missing typed native reference ABI: {name}"),
            };
            result.to_bits()
        };
    let flags = (fp::mxcsr() | u32::from(fp::x87_status())) & 0x3f;
    // SAFETY: same live thread-local errno cell.
    let error = unsafe { errno.read() };
    // SAFETY: restore the caller's thread-local errno.
    unsafe { errno.write(saved_errno) };
    Observation { bits, extra, integer, flags, errno: error }
}
