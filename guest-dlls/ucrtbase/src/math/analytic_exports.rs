macro_rules! analytic_complex_exports {
    ($ty:ident, $scalar:ty, $format:ident, $abs:ident, $arg:ident, $sqrt:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $abs(value: $ty) -> $scalar {
            let out = complex_run(Format::$format, crt::math::ComplexFunction::Abs, value.bits(), [0; 2]);
            <$scalar>::from_bits(out.bits as _)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $arg(value: $ty) -> $scalar {
            let out = complex_run(Format::$format, crt::math::ComplexFunction::Argument, value.bits(), [0; 2]);
            <$scalar>::from_bits(out.bits as _)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn $sqrt(value: $ty) -> $ty {
            $ty::result(complex_run(Format::$format, crt::math::ComplexFunction::Sqrt, value.bits(), [0; 2]))
        }
    };
}
analytic_complex_exports!(Complex64, f64, Binary64, cabs, carg, csqrt);
analytic_complex_exports!(Complex32, f32, Binary32, cabsf, cargf, csqrtf);

#[unsafe(no_mangle)]
pub extern "C" fn _cabs(value: Complex64) -> f64 {
    f64::from_bits(run(Format::Binary64, Function::Hypot, [value.bits()[0], value.bits()[1], 0], 0, b"_cabs\0"))
}

macro_rules! analytic_unary {
    ($name:ident,$ty:ident,$format:ident,$function:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(value: $ty) -> $ty {
            $ty::result(complex_run(Format::$format, crt::math::ComplexFunction::$function, value.bits(), [0; 2]))
        }
    };
}
macro_rules! analytic_pair {
    ($double:ident,$single:ident,$function:ident) => {
        analytic_unary!($double, Complex64, Binary64, $function);
        analytic_unary!($single, Complex32, Binary32, $function);
    };
}
analytic_pair!(cexp, cexpf, Exp);
analytic_pair!(clog, clogf, Log);
analytic_pair!(clog10, clog10f, Log10);
analytic_pair!(csin, csinf, Sin);
analytic_pair!(ccos, ccosf, Cos);
analytic_pair!(ctan, ctanf, Tan);
analytic_pair!(csinh, csinhf, Sinh);
analytic_pair!(ccosh, ccoshf, Cosh);
analytic_pair!(ctanh, ctanhf, Tanh);
analytic_pair!(casin, casinf, Asin);
analytic_pair!(cacos, cacosf, Acos);
analytic_pair!(catan, catanf, Atan);
analytic_pair!(casinh, casinhf, Asinh);
analytic_pair!(cacosh, cacoshf, Acosh);
analytic_pair!(catanh, catanhf, Atanh);

#[unsafe(no_mangle)]
pub extern "C" fn cpow(value: Complex64, power: Complex64) -> Complex64 {
    Complex64::result(complex_run(Format::Binary64, crt::math::ComplexFunction::Pow, value.bits(), power.bits()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cpowf(value: Complex32, power: Complex32) -> Complex32 {
    Complex32::result(complex_run(Format::Binary32, crt::math::ComplexFunction::Pow, value.bits(), power.bits()))
}
