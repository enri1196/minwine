//! The x86 compiler's own entries into the math functions (D1132), which
//! only the 32-bit `ucrtbase.dll` exports: `_CI*` take their arguments on
//! the x87 stack, `_libm_sse2_*_precise` and `__libm_sse2_*` in XMM0 and
//! XMM1, and each answers in the register it was called through. `_ftol`
//! truncates `ST0` to a 64-bit integer. All of them stand for the ordinary
//! `cdecl` functions, whose results they pass on.

/// An exported function `$name` with the body `$body`, which calls `$target`
/// by its C name.
macro_rules! entry {
    ($name:literal, $body:expr) => {
        #[cfg(windows)]
        core::arch::global_asm!(concat!(
            "    .text\n",
            "    .globl _",
            $name,
            "\n",
            "    .def _",
            $name,
            "; .scl 2; .type 32; .endef\n",
            "    .p2align 4\n",
            "_",
            $name,
            ":\n",
            $body,
            "    ret\n",
            "    .section .drectve,\"yni\"\n",
            "    .ascii \" -export:",
            $name,
            "\"\n",
            "    .text\n",
        ));
    };
}

/// `f(ST0)` in `ST0`.
macro_rules! x87_one {
    ($name:literal, $target:literal) => {
        entry!($name, concat!("    sub esp, 8\n    fstp qword ptr [esp]\n    call _", $target, "\n    add esp, 8\n"));
    };
}

/// `f(ST1, ST0)` in `ST0`: the first argument was loaded first.
macro_rules! x87_two {
    ($name:literal, $target:literal) => {
        entry!(
            $name,
            concat!(
                "    sub esp, 16\n    fstp qword ptr [esp + 8]\n    fstp qword ptr [esp]\n    call _",
                $target,
                "\n    add esp, 16\n"
            )
        );
    };
}

/// `f(XMM0)` in `XMM0`, doubles.
macro_rules! sse_one {
    ($name:literal, $target:literal) => {
        entry!(
            $name,
            concat!(
                "    sub esp, 8\n    movsd qword ptr [esp], xmm0\n    call _",
                $target,
                "\n    fstp qword ptr [esp]\n    movsd xmm0, qword ptr [esp]\n    add esp, 8\n"
            )
        );
    };
}

/// `f(XMM0, XMM1)` in `XMM0`, doubles.
macro_rules! sse_two {
    ($name:literal, $target:literal) => {
        entry!(
            $name,
            concat!(
                "    sub esp, 16\n    movsd qword ptr [esp], xmm0\n    movsd qword ptr [esp + 8], xmm1\n    call _",
                $target,
                "\n    fstp qword ptr [esp]\n    movsd xmm0, qword ptr [esp]\n    add esp, 16\n"
            )
        );
    };
}

/// `f(XMM0)` in `XMM0`, floats.
macro_rules! sse_one_float {
    ($name:literal, $target:literal) => {
        entry!(
            $name,
            concat!(
                "    push eax\n    movss dword ptr [esp], xmm0\n    call _",
                $target,
                "\n    fstp dword ptr [esp]\n    movss xmm0, dword ptr [esp]\n    pop eax\n"
            )
        );
    };
}

/// `f(XMM0, XMM1)` in `XMM0`, floats.
macro_rules! sse_two_float {
    ($name:literal, $target:literal) => {
        entry!(
            $name,
            concat!(
                "    sub esp, 8\n    movss dword ptr [esp], xmm0\n    movss dword ptr [esp + 4], xmm1\n    call _",
                $target,
                "\n    fstp dword ptr [esp]\n    movss xmm0, dword ptr [esp]\n    add esp, 8\n"
            )
        );
    };
}

x87_one!("_CIacos", "acos");
x87_one!("_CIasin", "asin");
x87_one!("_CIatan", "atan");
x87_one!("_CIcos", "cos");
x87_one!("_CIcosh", "cosh");
x87_one!("_CIexp", "exp");
x87_one!("_CIlog", "log");
x87_one!("_CIlog10", "log10");
x87_one!("_CIsin", "sin");
x87_one!("_CIsinh", "sinh");
x87_one!("_CIsqrt", "sqrt");
x87_one!("_CItan", "tan");
x87_one!("_CItanh", "tanh");
x87_two!("_CIatan2", "atan2");
x87_two!("_CIfmod", "fmod");
x87_two!("_CIpow", "pow");

sse_one!("_libm_sse2_acos_precise", "acos");
sse_one!("_libm_sse2_asin_precise", "asin");
sse_one!("_libm_sse2_atan_precise", "atan");
sse_one!("_libm_sse2_cos_precise", "cos");
sse_one!("_libm_sse2_exp_precise", "exp");
sse_one!("_libm_sse2_log10_precise", "log10");
sse_one!("_libm_sse2_log_precise", "log");
sse_two!("_libm_sse2_pow_precise", "pow");
sse_one!("_libm_sse2_sin_precise", "sin");
sse_one!("_libm_sse2_sqrt_precise", "sqrt");
sse_one!("_libm_sse2_tan_precise", "tan");

sse_one!("__libm_sse2_acos", "acos");
sse_one!("__libm_sse2_asin", "asin");
sse_one!("__libm_sse2_atan", "atan");
sse_two!("__libm_sse2_atan2", "atan2");
sse_one!("__libm_sse2_cos", "cos");
sse_one!("__libm_sse2_exp", "exp");
sse_one!("__libm_sse2_log", "log");
sse_one!("__libm_sse2_log10", "log10");
sse_two!("__libm_sse2_pow", "pow");
sse_one!("__libm_sse2_sin", "sin");
sse_one!("__libm_sse2_tan", "tan");
sse_one_float!("__libm_sse2_acosf", "acosf");
sse_one_float!("__libm_sse2_asinf", "asinf");
sse_one_float!("__libm_sse2_atanf", "atanf");
sse_one_float!("__libm_sse2_cosf", "cosf");
sse_one_float!("__libm_sse2_expf", "expf");
sse_one_float!("__libm_sse2_log10f", "log10f");
sse_one_float!("__libm_sse2_logf", "logf");
sse_two_float!("__libm_sse2_powf", "powf");
sse_one_float!("__libm_sse2_sinf", "sinf");
sse_one_float!("__libm_sse2_tanf", "tanf");

// `__int64 _ftol(ST0)`: `FISTTP` truncates whatever the rounding control is
// (SSE3, which every x64 processor minwine runs on has).
entry!("_ftol", "    sub esp, 8\n    fisttp qword ptr [esp]\n    pop eax\n    pop edx\n");
