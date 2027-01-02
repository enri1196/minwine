//! The x64 structures of structured exception handling (`winnt.h`,
//! `setjmp.h` and phnt's `ntpebteb.h`; the step 7 audit's §D unit 7): the
//! `CONTEXT` the dispatcher, the unwinder and the context calls copy, the
//! `EXCEPTION_RECORD` and `DISPATCHER_CONTEXT` handlers get, the
//! `_JUMP_BUFFER` `_setjmp` fills, the `KNONVOLATILE_CONTEXT_POINTERS`
//! `RtlVirtualUnwind` fills, the TEB's active frames, the `MACHINE_FRAME`
//! an interrupt pushes, and minwine's exception frame (D76, D698), which
//! the signal handler writes on the guest stack for
//! `KiUserExceptionDispatcher`. Also the unwind data of an image that
//! rtl's unwinder decodes (`RUNTIME_FUNCTION`, `UNWIND_INFO`'s head,
//! `SCOPE_TABLE_AMD64`; the step 7 audit's part 2 §G unit 3): image
//! formats, read through rtl's bounded `Memory` reads and decoded from
//! those bytes with [`Plain::read_from`](crate::abi::Plain), never
//! projected over the image.
//!
//! Each size and offset is a literal from the SDK or phnt, cross-checked
//! against the offsets minwine's code read and wrote before it used these
//! (named at each struct; they were asserted against the
//! `nt_types::layout` modules they replaced until those had no user). An
//! x64 hole is a named `_pad*` field, zero in everything minwine writes
//! (D688 rule 10).
//!
//! `rtl::unwind` and `rtl::except` use [`Context`] and [`DispatcherContext`]
//! as their own (rtl is compiled into ntdll and into the host crates), so
//! these are plain values: copied in and out of guest memory whole, never
//! referenced there.

#[cfg(test)]
use core::mem::align_of;

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `M128A` (`winnt.h`): a 128-bit register image, 16-byte aligned
    /// (`DECLSPEC_ALIGN(16)`), the low quadword first.
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct M128A {
        /// `ULONGLONG Low`.
        pub low: u64 = 0 | 0x0,
        /// `LONGLONG High`.
        pub high: i64 = 8 | 0x8,
    }
}

impl M128A {
    /// The register's 128 bits.
    pub const fn to_u128(self) -> u128 {
        self.low as u128 | (self.high as u64 as u128) << 64
    }

    /// The register image of `v`.
    pub const fn from_u128(v: u128) -> M128A {
        M128A { low: v as u64, high: (v >> 64) as u64 as i64 }
    }
}

crate::abi_struct! {
    #[layout(size = 512, no_padding, plain)]
    /// `XMM_SAVE_AREA32` (`winnt.h`): the `FXSAVE` image, 16-byte aligned.
    /// Before: `layout::xmm_save_area` (control word 0, status word 2, tag
    /// word 4, `MxCsr` 0x18, `MxCsr_Mask` 0x1C, the x87 registers at 0x20,
    /// the XMM registers at 0xA0), which ntdll `except.rs` wrote the control
    /// word and `MxCsr` of inside a `CONTEXT`, and `sys` used for the
    /// exception frame and the signal frame's FXSAVE image (also
    /// `fp::supports_daz`'s, which read `MxCsr_Mask` at 28).
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct XmmSaveArea32 {
        pub control_word: u16 = 0x00,
        pub status_word: u16 = 0x02,
        /// `BYTE TagWord`: the abridged tag.
        pub tag_word: u8 = 0x04,
        pub reserved1: u8 = 0x05,
        pub error_opcode: u16 = 0x06,
        pub error_offset: u32 = 0x08,
        pub error_selector: u16 = 0x0C,
        pub reserved2: u16 = 0x0E,
        pub data_offset: u32 = 0x10,
        pub data_selector: u16 = 0x14,
        pub reserved3: u16 = 0x16,
        pub mx_csr: u32 = 0x18,
        pub mx_csr_mask: u32 = 0x1C,
        pub float_registers: [M128A; 8] = 0x20,
        pub xmm_registers: [M128A; 16] = 0xA0,
        pub reserved4: [u8; 96] = 0x1A0,
    }
}

impl Default for XmmSaveArea32 {
    /// All zero (`Default` is not derived for a 96-byte array).
    fn default() -> Self {
        XmmSaveArea32 {
            control_word: 0,
            status_word: 0,
            tag_word: 0,
            reserved1: 0,
            error_opcode: 0,
            error_offset: 0,
            error_selector: 0,
            reserved2: 0,
            data_offset: 0,
            data_selector: 0,
            reserved3: 0,
            mx_csr: 0,
            mx_csr_mask: 0,
            float_registers: [M128A::default(); 8],
            xmm_registers: [M128A::default(); 16],
            reserved4: [0; 96],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 0x4D0, no_padding, plain)]
    /// `CONTEXT` (`winnt.h`, x64), 16-byte aligned. `FltSave` is the
    /// union's `XMM_SAVE_AREA32` member; its other member (`Header[2]`,
    /// `Legacy[8]`, `Xmm0` to `Xmm15`) names the same bytes, so `Xmm<n>`
    /// is `flt_save.xmm_registers[n]`, at 0x1A0 + 16n. Before:
    /// `layout::context`, the offsets rtl's `Context` (a `[u8; 0x4D0]`)
    /// was read and written at, and `sys` (the exception frame) and
    /// kernelbase used; ntdll's assembly (`RtlCaptureContext`,
    /// `minwine_load_context`, `minwine_consolidate`) writes the same
    /// offsets as literals.
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Context {
        /// `P1Home` to `P6Home`: the home slots a callee may use.
        pub p1_home: u64 = 0x00,
        pub p2_home: u64 = 0x08,
        pub p3_home: u64 = 0x10,
        pub p4_home: u64 = 0x18,
        pub p5_home: u64 = 0x20,
        pub p6_home: u64 = 0x28,
        /// `ContextFlags` ([`Context::CONTROL`] and the others).
        pub context_flags: u32 = 0x30,
        pub mx_csr: u32 = 0x34,
        pub seg_cs: u16 = 0x38,
        pub seg_ds: u16 = 0x3A,
        pub seg_es: u16 = 0x3C,
        pub seg_fs: u16 = 0x3E,
        pub seg_gs: u16 = 0x40,
        pub seg_ss: u16 = 0x42,
        pub eflags: u32 = 0x44,
        pub dr0: u64 = 0x48,
        pub dr1: u64 = 0x50,
        pub dr2: u64 = 0x58,
        pub dr3: u64 = 0x60,
        pub dr6: u64 = 0x68,
        pub dr7: u64 = 0x70,
        pub rax: u64 = 0x78,
        pub rcx: u64 = 0x80,
        pub rdx: u64 = 0x88,
        pub rbx: u64 = 0x90,
        pub rsp: u64 = 0x98,
        pub rbp: u64 = 0xA0,
        pub rsi: u64 = 0xA8,
        pub rdi: u64 = 0xB0,
        pub r8: u64 = 0xB8,
        pub r9: u64 = 0xC0,
        pub r10: u64 = 0xC8,
        pub r11: u64 = 0xD0,
        pub r12: u64 = 0xD8,
        pub r13: u64 = 0xE0,
        pub r14: u64 = 0xE8,
        pub r15: u64 = 0xF0,
        pub rip: u64 = 0xF8,
        pub flt_save: XmmSaveArea32 = 0x100,
        pub vector_register: [M128A; 26] = 0x300,
        pub vector_control: u64 = 0x4A0,
        pub debug_control: u64 = 0x4A8,
        pub last_branch_to_rip: u64 = 0x4B0,
        pub last_branch_from_rip: u64 = 0x4B8,
        pub last_exception_to_rip: u64 = 0x4C0,
        pub last_exception_from_rip: u64 = 0x4C8,
    }
}

impl Context {
    /// `ContextFlags` (`winnt.h`): `CONTEXT_AMD64` and the parts it
    /// selects.
    pub const AMD64: u32 = 0x0010_0000;
    pub const CONTROL: u32 = Self::AMD64 | 0x01;
    pub const INTEGER: u32 = Self::AMD64 | 0x02;
    pub const SEGMENTS: u32 = Self::AMD64 | 0x04;
    pub const FLOATING_POINT: u32 = Self::AMD64 | 0x08;
    pub const DEBUG_REGISTERS: u32 = Self::AMD64 | 0x10;
    pub const FULL: u32 = Self::CONTROL | Self::INTEGER | Self::FLOATING_POINT;
    pub const ALL: u32 = Self::FULL | Self::SEGMENTS | Self::DEBUG_REGISTERS;
    pub const XSTATE: u32 = Self::AMD64 | 0x40;
    /// `CONTEXT_UNWOUND_TO_CALL`: RIP is a return address.
    pub const UNWOUND_TO_CALL: u32 = 0x2000_0000;
    /// `CONTEXT_EXCEPTION_REQUEST`, set by a caller that wants to know
    /// where the thread was, and the answer: `CONTEXT_EXCEPTION_REPORTING`
    /// with `CONTEXT_SERVICE_ACTIVE` for a thread in a system call or
    /// `CONTEXT_EXCEPTION_ACTIVE` for one delivering an exception.
    pub const EXCEPTION_REQUEST: u32 = 0x4000_0000;
    pub const EXCEPTION_REPORTING: u32 = 0x8000_0000;
    pub const SERVICE_ACTIVE: u32 = 0x1000_0000;
    pub const EXCEPTION_ACTIVE: u32 = 0x0800_0000;

    /// User-mode selectors: Linux's and Windows' are the same values.
    pub const USER_CS: u16 = 0x33;
    pub const USER_SS: u16 = 0x2B;
    /// `EFlags`: the trap flag, the direction flag, the resume flag (the next
    /// instruction runs whatever execute breakpoint it is at), and bit 1
    /// (always set).
    pub const EFLAGS_TF: u32 = 0x100;
    pub const EFLAGS_DF: u32 = 0x400;
    pub const EFLAGS_RF: u32 = 0x1_0000;
    pub const EFLAGS_RESERVED: u32 = 0x2;
    /// The default `MxCsr` (every exception masked) and x87 control word.
    pub const DEFAULT_MXCSR: u32 = 0x1F80;
    pub const DEFAULT_FPU_CW: u16 = 0x27F;

    /// Copy the parts `flags` selects from `src`: each `CONTEXT_*` flag's
    /// registers (D78; shared with the broker since D792). `ContextFlags`
    /// itself is not copied. With [`Context::X86`] in `flags` both hold a
    /// 32-bit thread's registers and the parts are the x86 ones (D1190).
    pub fn copy_parts(&mut self, src: &Context, flags: u32) {
        if Self::is_x86(flags) {
            return self.copy_x86_parts(src, flags);
        }
        let has = |part: u32| flags & part == part;
        if has(Self::CONTROL) {
            (self.seg_cs, self.seg_ss, self.eflags, self.rsp, self.rip) =
                (src.seg_cs, src.seg_ss, src.eflags, src.rsp, src.rip);
        }
        if has(Self::INTEGER) {
            for n in (0..16).filter(|&n| n != 4) {
                self.set_reg(n, src.reg(n));
            }
        }
        if has(Self::SEGMENTS) {
            (self.seg_ds, self.seg_es, self.seg_fs, self.seg_gs) = (src.seg_ds, src.seg_es, src.seg_fs, src.seg_gs);
        }
        if has(Self::FLOATING_POINT) {
            (self.mx_csr, self.flt_save) = (src.mx_csr, src.flt_save);
        }
        if has(Self::DEBUG_REGISTERS) {
            (self.dr0, self.dr1, self.dr2, self.dr3) = (src.dr0, src.dr1, src.dr2, src.dr3);
            (self.dr6, self.dr7) = (src.dr6, src.dr7);
        }
    }

    /// `flags` without its debug-register part, `CONTEXT_AMD64` kept
    /// (D792: masking with `!DEBUG_REGISTERS` dropped `CONTEXT_AMD64`
    /// too, and with it every part).
    pub const fn without_debug_registers(flags: u32) -> u32 {
        flags & !(Self::DEBUG_REGISTERS & !Self::AMD64)
    }

    /// Do the parts `flags` include the debug registers?
    pub const fn selects_debug_registers(flags: u32) -> bool {
        flags & Self::DEBUG_REGISTERS == Self::DEBUG_REGISTERS || Self::is_x86(flags) && flags & 0x10 != 0
    }

    /// Do the parts `flags` include anything but the debug registers? What
    /// asks for no part (`CONTEXT_EXCEPTION_REQUEST`) counts.
    pub const fn selects_others(flags: u32) -> bool {
        let machine = Self::AMD64 | super::Context32::I386 | Self::X86;
        Self::without_debug_registers(flags) & !machine != 0
    }

    /// `Dr0` to `Dr3`, `Dr6` and `Dr7`.
    pub const fn debug_registers(&self) -> [u64; 6] {
        [self.dr0, self.dr1, self.dr2, self.dr3, self.dr6, self.dr7]
    }

    /// Set them, in the same order.
    pub const fn set_debug_registers(&mut self, dr: [u64; 6]) {
        [self.dr0, self.dr1, self.dr2, self.dr3, self.dr6, self.dr7] = dr;
    }

    /// General register `n` (mod 16) in the Win64 register-number order
    /// the unwind codes use: RAX, RCX, RDX, RBX, RSP, RBP, RSI, RDI, R8 to
    /// R15, the order they have in the `CONTEXT` too.
    pub fn reg(&self, n: usize) -> u64 {
        match n & 15 {
            0 => self.rax,
            1 => self.rcx,
            2 => self.rdx,
            3 => self.rbx,
            4 => self.rsp,
            5 => self.rbp,
            6 => self.rsi,
            7 => self.rdi,
            8 => self.r8,
            9 => self.r9,
            10 => self.r10,
            11 => self.r11,
            12 => self.r12,
            13 => self.r13,
            14 => self.r14,
            _ => self.r15,
        }
    }

    /// Set general register `n` (mod 16), numbered as [`reg`](Self::reg).
    pub fn set_reg(&mut self, n: usize, v: u64) {
        let r = match n & 15 {
            0 => &mut self.rax,
            1 => &mut self.rcx,
            2 => &mut self.rdx,
            3 => &mut self.rbx,
            4 => &mut self.rsp,
            5 => &mut self.rbp,
            6 => &mut self.rsi,
            7 => &mut self.rdi,
            8 => &mut self.r8,
            9 => &mut self.r9,
            10 => &mut self.r10,
            11 => &mut self.r11,
            12 => &mut self.r12,
            13 => &mut self.r13,
            14 => &mut self.r14,
            _ => &mut self.r15,
        };
        *r = v;
    }

    /// `Xmm<n>` (`n` mod 16).
    pub fn xmm(&self, n: usize) -> u128 {
        self.flt_save.xmm_registers[n & 15].to_u128()
    }

    /// Set `Xmm<n>` (`n` mod 16).
    pub fn set_xmm(&mut self, n: usize, v: u128) {
        self.flt_save.xmm_registers[n & 15] = M128A::from_u128(v);
    }
}

crate::abi_struct! {
    #[layout(size = 0x98, x86 = 0x50, no_padding, plain)]
    /// `EXCEPTION_RECORD` (`winnt.h`, x64). Before: `layout::exception_record`
    /// (0, 4, 8, 0x10, 0x18, the information at 0x20, size 0x98), which
    /// ntdll `except.rs` and `stubs.rs` read records at and built them
    /// with as `[u64; 0x98 / 8]` (the code and flags in word 0, `RECORD /
    /// 8`, `ADDRESS / 8`, `NUMBER_PARAMETERS / 8`, `INFORMATION / 8`), as
    /// did kernelbase's `RaiseException`, and `sys` (the exception frame),
    /// combase and kernelbase read the code and flags at.
    /// The hole after `NumberParameters` is zero in every record minwine
    /// builds.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExceptionRecord {
        pub exception_code: u32 = 0x00 | 0x0,
        /// `ExceptionFlags` ([`ExceptionRecord::NONCONTINUABLE`] and the
        /// others).
        pub exception_flags: u32 = 0x04 | 0x4,
        /// `struct _EXCEPTION_RECORD *ExceptionRecord`: the chained record.
        pub exception_record: crate::Ptr = 0x08 | 0x8,
        pub exception_address: crate::Ptr = 0x10 | 0xC,
        pub number_parameters: u32 = 0x18 | 0x10,
        /// The hole before `ExceptionInformation`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 0x1C | 0x14,
        /// `ULONG_PTR ExceptionInformation[EXCEPTION_MAXIMUM_PARAMETERS]`.
        pub exception_information: [crate::Ptr; 15] = 0x20 | 0x14,
    }
}

impl ExceptionRecord {
    /// `EXCEPTION_MAXIMUM_PARAMETERS`.
    pub const MAXIMUM_PARAMETERS: usize = 15;

    /// `ExceptionFlags` (`winnt.h` `EXCEPTION_*`).
    pub const NONCONTINUABLE: u32 = 0x01;
    pub const UNWINDING: u32 = 0x02;
    pub const EXIT_UNWIND: u32 = 0x04;
    pub const STACK_INVALID: u32 = 0x08;
    pub const NESTED_CALL: u32 = 0x10;
    pub const TARGET_UNWIND: u32 = 0x20;
    pub const COLLIDED_UNWIND: u32 = 0x40;
    pub const SOFTWARE: u32 = 0x80;
    /// Either unwinding flag (`EXCEPTION_UNWIND`).
    pub const UNWIND: u32 = Self::UNWINDING | Self::EXIT_UNWIND;
}

/// `EXCEPTION_DISPOSITION` (`excpt.h`), what a language handler returns,
/// and the filter results of `__except`.
pub mod disposition {
    pub const CONTINUE_EXECUTION: u32 = 0;
    pub const CONTINUE_SEARCH: u32 = 1;
    pub const NESTED_EXCEPTION: u32 = 2;
    pub const COLLIDED_UNWIND: u32 = 3;
    /// `EXCEPTION_EXECUTE_HANDLER`, `EXCEPTION_CONTINUE_SEARCH` and
    /// `EXCEPTION_CONTINUE_EXECUTION`, as a filter returns them (`LONG`).
    pub const FILTER_EXECUTE_HANDLER: i32 = 1;
    pub const FILTER_CONTINUE_SEARCH: i32 = 0;
    pub const FILTER_CONTINUE_EXECUTION: i32 = -1;
}

crate::abi_struct! {
    #[layout(size = 0x50, no_padding, plain)]
    /// `DISPATCHER_CONTEXT` (`winnt.h`, x64): what a language handler
    /// gets, by address. It replaced `layout::dispatcher_context` (asserted
    /// against it until its last users, the vcruntime DLLs, moved here in
    /// §D unit 9) and `rtl::except::DispatcherContext` (these fields, with a
    /// size assert only).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DispatcherContext {
        pub control_pc: u64 = 0x00,
        pub image_base: u64 = 0x08,
        /// `PRUNTIME_FUNCTION FunctionEntry`.
        pub function_entry: u64 = 0x10,
        pub establisher_frame: u64 = 0x18,
        pub target_ip: u64 = 0x20,
        /// `PCONTEXT ContextRecord`.
        pub context_record: u64 = 0x28,
        /// `PEXCEPTION_ROUTINE LanguageHandler`.
        pub language_handler: u64 = 0x30,
        pub handler_data: u64 = 0x38,
        /// `PUNWIND_HISTORY_TABLE HistoryTable`.
        pub history_table: u64 = 0x40,
        pub scope_index: u32 = 0x48,
        pub fill0: u32 = 0x4C,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `SETJMP_FLOAT128` (`setjmp.h`): an XMM register in a jump buffer,
    /// 16-byte aligned (`_CRT_ALIGN(16)`), the low quadword first.
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SetjmpFloat128 {
        pub part: [u64; 2] = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 0x100, no_padding, plain)]
    /// `_JUMP_BUFFER` (`setjmp.h`, x64): what `_setjmp` fills (D80) and
    /// `longjmp` and `RtlRestoreContext` read. Today: ntdll `except.rs`,
    /// through `layout::jump_buffer` (`Frame` 0, RBX 8 to R15 0x48, RIP
    /// 0x50, `MxCsr` 0x58, `FpCsr` 0x5C, `Xmm6` 0x60, size 0x100; this
    /// struct was asserted against it before it went); ntdll's `_setjmp`
    /// writes the same offsets as literals (and `Spare` as zero).
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct JumpBuffer {
        pub frame: u64 = 0x00,
        pub rbx: u64 = 0x08,
        pub rsp: u64 = 0x10,
        pub rbp: u64 = 0x18,
        pub rsi: u64 = 0x20,
        pub rdi: u64 = 0x28,
        pub r12: u64 = 0x30,
        pub r13: u64 = 0x38,
        pub r14: u64 = 0x40,
        pub r15: u64 = 0x48,
        pub rip: u64 = 0x50,
        pub mx_csr: u32 = 0x58,
        /// The x87 control word.
        pub fp_csr: u16 = 0x5C,
        pub spare: u16 = 0x5E,
        /// `Xmm6` to `Xmm15`.
        pub xmm: [SetjmpFloat128; 10] = 0x60,
    }
}

crate::abi_struct! {
    #[layout(size = 0x100, no_padding, plain)]
    /// `KNONVOLATILE_CONTEXT_POINTERS` (`winnt.h`, x64): where
    /// `RtlVirtualUnwind` found each register, as the union's arrays
    /// (`Xmm0` to `Xmm15`, `Rax` to `R15`, both in register-number order).
    /// Today: ntdll `except.rs` `virtual_unwind`, which wrote entry `n` at
    /// `8n` and `0x80 + 8n`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KnonvolatileContextPointers {
        /// `PM128A FloatingContext[16]`.
        pub floating_context: [u64; 16] = 0x00,
        /// `PDWORD64 IntegerContext[16]`.
        pub integer_context: [u64; 16] = 0x80,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `TEB_ACTIVE_FRAME_CONTEXT` (phnt `ntpebteb.h`, x64): a frame's name.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TebActiveFrameContext {
        pub flags: u32 = 0,
        /// The hole before `FrameName`.
        pub _pad0: u32 = 4,
        /// `PCSTR FrameName`.
        pub frame_name: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xC, no_padding, plain)]
    /// `TEB_ACTIVE_FRAME` (phnt `ntpebteb.h`, x64): an entry of the list
    /// `TEB.ActiveFrame` (`Teb::active_frame`) heads, which
    /// `RtlPushFrame` and `RtlPopFrame` keep. Today: ntdll `except.rs`,
    /// `Previous` at 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TebActiveFrame {
        pub flags: u32 = 0 | 0x0,
        /// The hole before `Previous`.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `struct _TEB_ACTIVE_FRAME *Previous`.
        pub previous: crate::Ptr = 8 | 0x4,
        /// `PTEB_ACTIVE_FRAME_CONTEXT Context`.
        pub context: crate::Ptr = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 0x28, no_padding, plain)]
    /// `MACHINE_FRAME`: what an interrupt or exception pushes, lowest
    /// address first, and what `UWOP_PUSH_MACHFRAME` unwinds (RIP from 0,
    /// RSP from 0x18; Microsoft's "x64 exception handling": RIP, CS,
    /// EFLAGS, old RSP, SS, one quadword each). Before:
    /// `layout::machine_frame` (the same offsets, size 0x28), which the
    /// signal handler wrote in the exception frame; rtl's unwinder read RSP
    /// at +0x18, and ntdll's `minwine_consolidate` writes RIP and RSP at 0
    /// and 0x18. The selectors and EFLAGS are written as quadwords, the
    /// upper bytes zero.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MachineFrame {
        pub rip: u64 = 0x00,
        pub seg_cs: u64 = 0x08,
        pub eflags: u64 = 0x10,
        pub rsp: u64 = 0x18,
        pub seg_ss: u64 = 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 0x5C0, no_padding, plain)]
    /// minwine's exception frame (D76, D698, `docs/abi.md`): what the
    /// signal handler in `sys` writes, whole, at `(RSP - 0x5C0) & ~15` on
    /// the faulting thread's stack, and where `KiUserExceptionDispatcher`
    /// starts with RSP at its start. Before: `layout::exception_frame`
    /// (`CONTEXT` 0, `RECORD` 0x4F0, `MACHINE_FRAME` 0x590, size 0x5C0),
    /// and the 0x4F0 and 0x590 ntdll's dispatcher assembly had as literals.
    /// Every byte no field names is a zero field: the frame is guest
    /// memory a program's handlers read (D688 rule 10).
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExceptionFrame {
        /// The `CONTEXT`: its home slots are the dispatcher's shadow space.
        pub context: Context = 0x000,
        /// Room for a `CONTEXT_EX` (0x20); zero.
        pub _context_ex: [u64; 4] = 0x4D0,
        pub record: ExceptionRecord = 0x4F0,
        /// Zero.
        pub _pad0: u64 = 0x588,
        /// The frame `KiUserExceptionDispatcher`'s `.seh_pushframe`
        /// describes: the fault's RIP and RSP.
        pub machine_frame: MachineFrame = 0x590,
        /// Zero: the frame is a multiple of 16 bytes.
        pub _pad1: u64 = 0x5B8,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `RUNTIME_FUNCTION` (`IMAGE_RUNTIME_FUNCTION_ENTRY`, `winnt.h`, x64;
    /// llvm-mingw's header: 0, 4, 8, size 12): a function's start, end and
    /// unwind data, as RVAs. An entry of an image's `.pdata`, of a table
    /// `RtlAddFunctionTable` registers, or the chained entry after an
    /// `UNWIND_INFO`'s codes. Before: rtl `unwind.rs`'s `RuntimeFunction`
    /// (`begin` 0, `end` 4, `unwind_data` 8, read field by field, `SIZE`
    /// 12) and ntdll `functable.rs`'s `[u32; 3]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RuntimeFunction {
        pub begin_address: u32 = 0,
        pub end_address: u32 = 4,
        /// `UnwindData` (`UnwindInfoAddress`): the `UNWIND_INFO`'s RVA; with
        /// bit 0 set, the RVA of the entry to use instead.
        pub unwind_data: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// The fixed head of an `UNWIND_INFO` (Microsoft's "x64 exception
    /// handling"; no SDK header declares it): `Version:3, Flags:5`,
    /// `SizeOfProlog`, `CountOfCodes`, `FrameRegister:4, FrameOffset:4`,
    /// one byte each, then `CountOfCodes` 2-byte `UNWIND_CODE`s. Before:
    /// rtl `unwind.rs` `virtual_unwind`, which read these four bytes as
    /// `head[0]` to `head[3]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UnwindInfoHeader {
        /// `Version` (bits 0 to 2) and `Flags` (bits 3 to 7).
        pub version_and_flags: u8 = 0,
        pub size_of_prolog: u8 = 1,
        pub count_of_codes: u8 = 2,
        /// `FrameRegister` (bits 0 to 3) and `FrameOffset` (bits 4 to 7,
        /// in units of 16 bytes).
        pub frame_register_and_offset: u8 = 3,
    }
}

impl UnwindInfoHeader {
    pub const fn version(self) -> u8 {
        self.version_and_flags & 7
    }

    /// The `UNW_FLAG_*` bits.
    pub const fn flags(self) -> u8 {
        self.version_and_flags >> 3
    }

    /// The frame register's number (0: none).
    pub const fn frame_register(self) -> u8 {
        self.frame_register_and_offset & 15
    }

    /// `FrameOffset`, in units of 16 bytes.
    pub const fn frame_offset(self) -> u8 {
        self.frame_register_and_offset >> 4
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// A `ScopeRecord` of `SCOPE_TABLE_AMD64` (`winnt.h`; llvm-mingw's
    /// header: 0, 4, 8, 12, size 16): one `__try` scope, RVAs.
    /// Before: rtl `except.rs` `scope_walk`, which read the four `u32`s at
    /// `table + 4 + 16 * i`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScopeTableEntry {
        pub begin_address: u32 = 0,
        pub end_address: u32 = 4,
        /// The `__except` filter, `EXCEPTION_EXECUTE_HANDLER` (1), or the
        /// `__finally` block when `JumpTarget` is 0.
        pub handler_address: u32 = 8,
        /// The `__except` block; 0 for a `__finally`.
        pub jump_target: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding)]
    /// `SCOPE_TABLE_AMD64` (`winnt.h`; llvm-mingw's header: `Count` 0,
    /// `ScopeRecord` 4, size 20 with its one declared record): the
    /// language-specific data of `__C_specific_handler`, `Count` records
    /// long. Read field by field (`Count`, then each record), never whole.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScopeTable {
        pub count: u32 = 0,
        pub scope_record: [ScopeTableEntry; 1] = 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    fn u64_at(b: &[u8], off: usize) -> u64 {
        u64::from_le_bytes(b[off..off + 8].try_into().unwrap())
    }

    #[test]
    fn copying_parts_takes_only_the_flagged_registers() {
        let src =
            Context { rsp: 0x10, rip: 0x20, rdi: 0x30, rcx: 0x40, dr0: 0x50, mx_csr: 0x1F80, ..Context::default() };
        let mut dst = Context { rsp: 1, rip: 2, rdi: 3, rcx: 4, ..Context::default() };
        dst.copy_parts(&src, Context::INTEGER);
        assert_eq!((dst.rsp, dst.rip, dst.rdi, dst.rcx), (1, 2, 0x30, 0x40), "INTEGER leaves RSP to CONTROL");
        dst.copy_parts(&src, Context::CONTROL);
        assert_eq!((dst.rsp, dst.rip), (0x10, 0x20));
        assert_eq!(dst.dr0, 0, "no debug registers without their flag");
        // D792: dropping the debug part keeps CONTEXT_AMD64, so the other
        // parts still apply.
        let flags = Context::CONTROL | Context::INTEGER | Context::DEBUG_REGISTERS;
        assert_eq!(Context::without_debug_registers(flags), Context::CONTROL | Context::INTEGER);
        let mut d2 = Context::default();
        d2.copy_parts(&src, Context::without_debug_registers(flags));
        assert_eq!((d2.rsp, d2.rdi, d2.dr0), (0x10, 0x30, 0));
        assert!(Context::selects_debug_registers(Context::ALL));
        assert!(!Context::selects_debug_registers(Context::FULL));
        for only in [Context::DEBUG_REGISTERS, Context::AMD64, 0] {
            assert!(!Context::selects_others(only), "{only:#x}");
        }
        for others in [Context::ALL, Context::CONTROL, Context::DEBUG_REGISTERS | Context::EXCEPTION_REQUEST] {
            assert!(Context::selects_others(others), "{others:#x}");
        }
        d2.set_debug_registers([1, 2, 3, 4, 6, 7]);
        assert_eq!((d2.dr0, d2.dr3, d2.dr6, d2.dr7), (1, 4, 6, 7));
        assert_eq!(d2.debug_registers(), [1, 2, 3, 4, 6, 7]);
    }

    #[test]
    fn the_context_registers_sit_at_their_windows_offsets() {
        let mut c = Context::default();
        for n in 0..16 {
            c.set_reg(n, 0x1000 + n as u64);
            c.set_xmm(n, (0x3300 + n as u128) << 64 | (0x2200 + n as u128));
        }
        c.rip = 0x5678;
        c.context_flags = Context::FULL;
        c.flt_save.mx_csr = Context::DEFAULT_MXCSR;
        let mut b = [0u8; 0x4D0];
        c.write_to(&mut b);
        for n in 0..16 {
            assert_eq!(u64_at(&b, 0x78 + 8 * n), 0x1000 + n as u64, "register {n}");
            assert_eq!(c.reg(n), 0x1000 + n as u64);
            assert_eq!(u64_at(&b, 0x1A0 + 16 * n), 0x2200 + n as u64, "xmm{n} low");
            assert_eq!(u64_at(&b, 0x1A0 + 16 * n + 8), 0x3300 + n as u64, "xmm{n} high");
            assert_eq!(c.xmm(n + 16), (0x3300 + n as u128) << 64 | (0x2200 + n as u128), "n is taken mod 16");
        }
        assert_eq!(u64_at(&b, 0x98), 0x1004);
        assert_eq!(u64_at(&b, 0xF8), 0x5678);
        assert_eq!(&b[0x30..][..4], &Context::FULL.to_le_bytes());
        assert_eq!(&b[0x100 + 0x18..][..4], &Context::DEFAULT_MXCSR.to_le_bytes());
        assert_eq!(Context::read_from(&b), Some(c));
    }

    #[test]
    fn records_and_dispatcher_contexts_encode_at_their_layout_offsets() {
        let r = ExceptionRecord {
            exception_code: 0xC000_0005,
            exception_flags: ExceptionRecord::NONCONTINUABLE,
            exception_record: 0x1111,
            exception_address: 0x2222,
            number_parameters: 2,
            exception_information: core::array::from_fn(|i| 0x100 + i as u64),
            ..ExceptionRecord::default()
        };
        let mut b = [0xAAu8; 0x98];
        r.write_to(&mut b);
        assert_eq!(&b[0..][..4], &0xC000_0005u32.to_le_bytes());
        assert_eq!(&b[4..][..4], &ExceptionRecord::NONCONTINUABLE.to_le_bytes());
        assert_eq!(u64_at(&b, 8), 0x1111);
        assert_eq!(u64_at(&b, 0x10), 0x2222);
        assert_eq!(&b[0x18..][..8], &[2, 0, 0, 0, 0, 0, 0, 0], "the hole is zero");
        assert_eq!(u64_at(&b, 0x20 + 8 * 14), 0x10E);

        let d = DispatcherContext { establisher_frame: 0x3333, scope_index: 5, ..DispatcherContext::default() };
        let mut b = [0xAAu8; 0x50];
        d.write_to(&mut b);
        assert_eq!(u64_at(&b, 0x18), 0x3333);
        assert_eq!(&b[0x48..][..4], &5u32.to_le_bytes());
    }

    #[test]
    fn the_exception_frame_puts_the_record_and_machine_frame_where_the_dispatcher_reads_them() {
        let mut f = ExceptionFrame::default();
        f.context.rip = 0x1111;
        f.record.exception_code = 0xC000_0005;
        f.machine_frame = MachineFrame { rip: 0x2222, seg_cs: 0x33, eflags: 0x246, rsp: 0x3333, seg_ss: 0x2B };
        let mut b = [0xAAu8; 0x5C0];
        f.write_to(&mut b);
        assert_eq!(u64_at(&b, 0xF8), 0x1111);
        assert_eq!(&b[0x4F0..][..4], &0xC000_0005u32.to_le_bytes());
        assert_eq!([u64_at(&b, 0x590), u64_at(&b, 0x598), u64_at(&b, 0x5A0)], [0x2222, 0x33, 0x246]);
        assert_eq!([u64_at(&b, 0x5A8), u64_at(&b, 0x5B0)], [0x3333, 0x2B]);
        assert!(b[0x4D0..0x4F0].iter().chain(&b[0x588..0x590]).chain(&b[0x5B8..]).all(|&x| x == 0));
        assert_eq!(ExceptionFrame::read_from(&b), Some(f));
        assert_eq!(align_of::<ExceptionFrame>(), 16);
    }

    #[test]
    fn a_jump_buffer_holds_xmm6_to_xmm15_from_0x60() {
        let mut j = JumpBuffer { rip: 0x4444, fp_csr: Context::DEFAULT_FPU_CW, ..JumpBuffer::default() };
        j.xmm[9] = SetjmpFloat128 { part: [0x55, 0x66] };
        let mut b = [0u8; 0x100];
        j.write_to(&mut b);
        assert_eq!(u64_at(&b, 0x50), 0x4444);
        assert_eq!(&b[0x5C..][..2], &Context::DEFAULT_FPU_CW.to_le_bytes());
        assert_eq!((u64_at(&b, 0x60 + 16 * 9), u64_at(&b, 0x60 + 16 * 9 + 8)), (0x55, 0x66));
        assert_eq!(align_of::<JumpBuffer>(), 16);
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, plain)]
    /// `ADDRESS64` (`dbghelp.h`): an address of a stack frame (D774).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Address64 {
        pub offset: u64 = 0 | 0x0,
        pub segment: u16 = 8 | 0x8,
        /// The hole before `Mode`.
        pub _pad0: u16 = 10 | 0xa,
        /// `ADDRESS_MODE`: `AddrModeFlat` is 3.
        pub mode: u32 = 12 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 264, x86 = 0x108, plain)]
    /// `STACKFRAME64` (`dbghelp.h`): `StackWalk64`'s frame (D774).
    /// `KdHelp` (`KDHELP64`) is not used on x64 and kept as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StackFrame64 {
        pub addr_pc: Address64 = 0 | 0x0,
        pub addr_return: Address64 = 16 | 0x10,
        pub addr_frame: Address64 = 32 | 0x20,
        pub addr_stack: Address64 = 48 | 0x30,
        pub addr_bstore: Address64 = 64 | 0x40,
        /// `FuncTableEntry`: the frame's `RUNTIME_FUNCTION`, or NULL.
        pub func_table_entry: crate::Ptr = 80 | 0x50,
        pub params: [u64; 4] = 88 | 0x58,
        pub far: u32 = 120 | 0x78,
        pub virtual_: u32 = 124 | 0x7c,
        pub reserved: [u64; 3] = 128 | 0x80,
        pub kd_help: [u64; 14] = 152 | 0x98,
    }
}

crate::abi_struct! {
    #[layout(size = 88, x86 = 0x58, plain)]
    /// `SYMBOL_INFO` (`dbghelp.h`): its fixed part, then `MaxNameLen`
    /// characters of `Name` from offset 84 (D774).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SymbolInfo {
        pub size_of_struct: u32 = 0 | 0x0,
        pub type_index: u32 = 4 | 0x4,
        pub reserved: [u64; 2] = 8 | 0x8,
        pub index: u32 = 24 | 0x18,
        pub size: u32 = 28 | 0x1c,
        pub mod_base: u64 = 32 | 0x20,
        pub flags: u32 = 40 | 0x28,
        /// The hole before `Value`.
        pub _pad0: u32 = 44 | 0x2c,
        pub value: u64 = 48 | 0x30,
        pub address: u64 = 56 | 0x38,
        pub register: u32 = 64 | 0x40,
        pub scope: u32 = 68 | 0x44,
        pub tag: u32 = 72 | 0x48,
        pub name_len: u32 = 76 | 0x4c,
        pub max_name_len: u32 = 80 | 0x50,
        /// The first characters of `Name`.
        pub name: [u8; 4] = 84 | 0x54,
    }
}
