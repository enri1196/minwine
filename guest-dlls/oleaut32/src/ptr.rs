//! The one call that oleaut32 makes with arguments it only knows at run time
//! (`DispCallFunc`, `ITypeInfo::Invoke`; D1321): the frame is made in
//! assembly, as in rpcrt4's stub interpreter (D967).

pub use guest_common::ptr::*;
use nt_types::Ptr;

/// A function of the program's whose arguments are only known at run time.
pub enum Code {}

/// What a function left in the registers.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Returned {
    /// RAX, or EDX:EAX.
    pub value: u64,
    /// XMM0, or the top of the x87 stack as a `double`.
    pub float: u64,
}

#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    ".text",
    ".globl minwine_oa_call",
    ".def minwine_oa_call; .scl 2; .type 32; .endef",
    ".seh_proc minwine_oa_call",
    "minwine_oa_call:",
    "push rbp",
    ".seh_pushreg rbp",
    "push rsi",
    ".seh_pushreg rsi",
    "push rdi",
    ".seh_pushreg rdi",
    "push rbx",
    ".seh_pushreg rbx",
    "mov rbp, rsp",
    ".seh_setframe rbp, 0",
    ".seh_endprologue",
    "mov rbx, r9",
    "mov r10, rcx",
    // Room for max(count, 4) slots, RSP 16-aligned at the call.
    "mov rax, r8",
    "cmp rax, 4",
    "jae 2f",
    "mov eax, 4",
    "2:",
    "lea rax, [rax * 8 + 15]",
    "and rax, -16",
    "sub rsp, 8",
    // The stack grows a page at a time.
    "3:",
    "cmp rax, 4096",
    "jbe 4f",
    "sub rsp, 4096",
    "or qword ptr [rsp], 0",
    "sub rax, 4096",
    "jmp 3b",
    "4:",
    "sub rsp, rax",
    "mov rsi, rdx",
    "mov rcx, r8",
    "mov rdi, rsp",
    "cld",
    "rep movsq",
    "mov rcx, [rsp]",
    "mov rdx, [rsp + 8]",
    "mov r8, [rsp + 16]",
    "mov r9, [rsp + 24]",
    "movq xmm0, rcx",
    "movq xmm1, rdx",
    "movq xmm2, r8",
    "movq xmm3, r9",
    "call r10",
    "mov [rbx], rax",
    "movq [rbx + 8], xmm0",
    "lea rsp, [rbp]",
    "pop rbx",
    "pop rdi",
    "pop rsi",
    "pop rbp",
    "ret",
    ".seh_endproc",
);

#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    ".text",
    ".globl _minwine_oa_call",
    ".def _minwine_oa_call; .scl 2; .type 32; .endef",
    "_minwine_oa_call:",
    "push ebp",
    "mov ebp, esp",
    "push esi",
    "push edi",
    "push ebx",
    "mov ecx, [ebp + 16]",
    "mov esi, [ebp + 12]",
    "lea eax, [ecx * 4]",
    // The stack grows a page at a time.
    "3:",
    "cmp eax, 4096",
    "jbe 4f",
    "sub esp, 4096",
    "or dword ptr [esp], 0",
    "sub eax, 4096",
    "jmp 3b",
    "4:",
    "sub esp, eax",
    "and esp, -16",
    "mov edi, esp",
    "cld",
    "rep movsd",
    "call dword ptr [ebp + 8]",
    "mov ebx, [ebp + 20]",
    "mov [ebx], eax",
    "mov [ebx + 4], edx",
    "cmp dword ptr [ebp + 24], 0",
    "je 2f",
    "fstp qword ptr [ebx + 8]",
    "2:",
    // The function may have removed its arguments (`__stdcall`) or not.
    "lea esp, [ebp - 12]",
    "pop ebx",
    "pop edi",
    "pop esi",
    "pop ebp",
    "ret",
);

#[cfg(windows)]
unsafe extern "C" {
    fn minwine_oa_call(f: Ptr, args: *const Ptr, count: usize, out: *mut Returned, float: u32);
}

/// Call the program's function `f` with `args` on its stack, or where the
/// first ones go. `float` when it returns a floating-point number.
pub fn call(f: GuestPtr<Code>, args: &[Ptr], float: bool) -> Returned {
    #[cfg(windows)]
    {
        let mut out = Returned::default();
        // SAFETY: the assembly copies `args` to a frame of its own, calls `f`
        // with the platform's convention, restores the registers that the
        // convention keeps, and writes only `out`. `f` and what the arguments
        // point at are the program's, called under the guest-pointer contract
        // (D14).
        unsafe { minwine_oa_call(f.arg(), args.as_ptr(), args.len(), &mut out, float.into()) };
        out
    }
    #[cfg(not(windows))]
    {
        let _ = (f, args, float);
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}
