//! The x64 structures of structured exception handling (`winnt.h`,
//! `setjmp.h` and phnt's `ntpebteb.h`; the step 7 audit's §D unit 7): the
//! `CONTEXT` the dispatcher, the unwinder and the context calls copy, the
//! `EXCEPTION_RECORD` and `DISPATCHER_CONTEXT` handlers get, the
//! `_JUMP_BUFFER` `_setjmp` fills, the `KNONVOLATILE_CONTEXT_POINTERS`
//! `RtlVirtualUnwind` fills, and the TEB's active frames.
//!
//! Each size and offset is a literal from the SDK or phnt, cross-checked
//! against the offsets minwine's code read and wrote before it used these
//! (named at each struct, and asserted below against the `nt_types::layout`
//! modules that still have users). An x64 hole is a named `_pad*` field,
//! zero in everything minwine writes (D688 rule 10).
//!
//! `rtl::unwind` and `rtl::except` use [`Context`] and [`DispatcherContext`]
//! as their own (rtl is compiled into ntdll and into the host crates), so
//! these are plain values: copied in and out of guest memory whole, never
//! referenced there.

use core::mem::{align_of, offset_of, size_of};

use crate::layout::{context, dispatcher_context, exception_record, jump_buffer, xmm_save_area};

crate::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// `M128A` (`winnt.h`): a 128-bit register image, 16-byte aligned
    /// (`DECLSPEC_ALIGN(16)`), the low quadword first.
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct M128A {
        /// `ULONGLONG Low`.
        pub low: u64 = 0,
        /// `LONGLONG High`.
        pub high: i64 = 8,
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
    #[layout(size = 512, no_padding)]
    /// `XMM_SAVE_AREA32` (`winnt.h`): the `FXSAVE` image, 16-byte aligned.
    /// Today: `layout::xmm_save_area` (control word 0, status word 2, tag
    /// word 4, `MxCsr` 0x18, `MxCsr_Mask` 0x1C, the x87 registers at 0x20,
    /// the XMM registers at 0xA0), which ntdll `except.rs` wrote the control
    /// word and `MxCsr` of inside a `CONTEXT`, and `sys` (the exception
    /// frame) still uses.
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
    #[layout(size = 0x4D0, no_padding)]
    /// `CONTEXT` (`winnt.h`, x64), 16-byte aligned. `FltSave` is the
    /// union's `XMM_SAVE_AREA32` member; its other member (`Header[2]`,
    /// `Legacy[8]`, `Xmm0` to `Xmm15`) names the same bytes, so `Xmm<n>`
    /// is `flt_save.xmm_registers[n]`, at 0x1A0 + 16n. Today:
    /// `layout::context`, the offsets rtl's `Context` (a `[u8; 0x4D0]`)
    /// was read and written at, which `sys` (the exception frame) and
    /// kernelbase still use; ntdll's assembly (`RtlCaptureContext`,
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
        /// `ContextFlags` (`layout::context::CONTROL` and the others).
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
    #[layout(size = 0x98, no_padding)]
    /// `EXCEPTION_RECORD` (`winnt.h`, x64). Today: `layout::exception_record`
    /// (0, 4, 8, 0x10, 0x18, the information at 0x20, size 0x98), which
    /// ntdll `except.rs` and `stubs.rs` read records at and built them
    /// with as `[u64; 0x98 / 8]` (the code and flags in word 0, `RECORD /
    /// 8`, `ADDRESS / 8`, `NUMBER_PARAMETERS / 8`, `INFORMATION / 8`).
    /// The hole after `NumberParameters` is zero in every record minwine
    /// builds.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExceptionRecord {
        pub exception_code: u32 = 0x00,
        /// `ExceptionFlags` (`layout::exception_record::NONCONTINUABLE` and
        /// the others).
        pub exception_flags: u32 = 0x04,
        /// `struct _EXCEPTION_RECORD *ExceptionRecord`: the chained record.
        pub exception_record: u64 = 0x08,
        pub exception_address: u64 = 0x10,
        pub number_parameters: u32 = 0x18,
        /// The hole before `ExceptionInformation`; zero.
        pub _pad0: u32 = 0x1C,
        /// `ULONG_PTR ExceptionInformation[EXCEPTION_MAXIMUM_PARAMETERS]`.
        pub exception_information: [u64; 15] = 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 0x50, no_padding)]
    /// `DISPATCHER_CONTEXT` (`winnt.h`, x64): what a language handler
    /// gets, by address. Today: `layout::dispatcher_context`, and
    /// `rtl::except::DispatcherContext` (these fields, with a size assert
    /// only), which this replaces.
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
    #[layout(size = 16, no_padding)]
    /// `SETJMP_FLOAT128` (`setjmp.h`): an XMM register in a jump buffer,
    /// 16-byte aligned (`_CRT_ALIGN(16)`), the low quadword first.
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SetjmpFloat128 {
        pub part: [u64; 2] = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 0x100, no_padding)]
    /// `_JUMP_BUFFER` (`setjmp.h`, x64): what `_setjmp` fills (D80) and
    /// `longjmp` and `RtlRestoreContext` read. Today: `layout::jump_buffer`
    /// (`Frame` 0, RBX 8 to R15 0x48, RIP 0x50, `MxCsr` 0x58, `FpCsr`
    /// 0x5C, `Xmm6` 0x60), which ntdll `except.rs` read; ntdll's `_setjmp`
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
    #[layout(size = 0x100, no_padding)]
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
    #[layout(size = 16, no_padding)]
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
    #[layout(size = 24, no_padding)]
    /// `TEB_ACTIVE_FRAME` (phnt `ntpebteb.h`, x64): an entry of the list
    /// `TEB.ActiveFrame` (`layout::teb::ACTIVE_FRAME`) heads, which
    /// `RtlPushFrame` and `RtlPopFrame` keep. Today: ntdll `except.rs`,
    /// `Previous` at 8.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TebActiveFrame {
        pub flags: u32 = 0,
        /// The hole before `Previous`.
        pub _pad0: u32 = 4,
        /// `struct _TEB_ACTIVE_FRAME *Previous`.
        pub previous: u64 = 8,
        /// `PTEB_ACTIVE_FRAME_CONTEXT Context`.
        pub context: u64 = 16,
    }
}

// The layouts, against the offsets the rest of minwine used (D688 rule 6).
const _: () = {
    assert!(size_of::<XmmSaveArea32>() == xmm_save_area::SIZE);
    assert!(offset_of!(XmmSaveArea32, control_word) == xmm_save_area::CONTROL_WORD);
    assert!(offset_of!(XmmSaveArea32, status_word) == xmm_save_area::STATUS_WORD);
    assert!(offset_of!(XmmSaveArea32, tag_word) == xmm_save_area::TAG_WORD);
    assert!(offset_of!(XmmSaveArea32, mx_csr) == xmm_save_area::MX_CSR);
    assert!(offset_of!(XmmSaveArea32, mx_csr_mask) == xmm_save_area::MX_CSR_MASK);
    assert!(offset_of!(XmmSaveArea32, float_registers) == xmm_save_area::FLOAT_REGISTERS);
    assert!(offset_of!(XmmSaveArea32, xmm_registers) == xmm_save_area::XMM_REGISTERS);
    assert!(align_of::<XmmSaveArea32>() == 16);

    assert!(size_of::<Context>() == context::SIZE);
    assert!(align_of::<Context>() == context::ALIGN);
    assert!(offset_of!(Context, p1_home) == context::P1_HOME);
    assert!(offset_of!(Context, context_flags) == context::CONTEXT_FLAGS);
    assert!(offset_of!(Context, mx_csr) == context::MX_CSR);
    assert!(offset_of!(Context, seg_cs) == context::SEG_CS);
    assert!(offset_of!(Context, seg_ds) == context::SEG_DS);
    assert!(offset_of!(Context, seg_es) == context::SEG_ES);
    assert!(offset_of!(Context, seg_fs) == context::SEG_FS);
    assert!(offset_of!(Context, seg_gs) == context::SEG_GS);
    assert!(offset_of!(Context, seg_ss) == context::SEG_SS);
    assert!(offset_of!(Context, eflags) == context::EFLAGS);
    assert!(offset_of!(Context, dr0) == context::DR0);
    assert!(offset_of!(Context, dr7) == context::DR7);
    assert!(offset_of!(Context, rax) == context::RAX);
    assert!(offset_of!(Context, rcx) == context::RCX);
    assert!(offset_of!(Context, rdx) == context::RDX);
    assert!(offset_of!(Context, rbx) == context::RBX);
    assert!(offset_of!(Context, rsp) == context::RSP);
    assert!(offset_of!(Context, rbp) == context::RBP);
    assert!(offset_of!(Context, rsi) == context::RSI);
    assert!(offset_of!(Context, rdi) == context::RDI);
    assert!(offset_of!(Context, r8) == context::R8);
    assert!(offset_of!(Context, r12) == context::R12);
    assert!(offset_of!(Context, r15) == context::R15);
    assert!(offset_of!(Context, rip) == context::RIP);
    assert!(offset_of!(Context, flt_save) == context::FLT_SAVE);
    assert!(offset_of!(Context, flt_save) + offset_of!(XmmSaveArea32, xmm_registers) == context::XMM0);
    assert!(offset_of!(Context, vector_register) == context::VECTOR_REGISTER);
    assert!(offset_of!(Context, vector_control) == context::VECTOR_CONTROL);
    assert!(offset_of!(Context, debug_control) == context::DEBUG_CONTROL);
    assert!(offset_of!(Context, last_branch_to_rip) == context::LAST_BRANCH_TO_RIP);
    assert!(offset_of!(Context, last_branch_from_rip) == context::LAST_BRANCH_FROM_RIP);
    assert!(offset_of!(Context, last_exception_to_rip) == context::LAST_EXCEPTION_TO_RIP);
    assert!(offset_of!(Context, last_exception_from_rip) == context::LAST_EXCEPTION_FROM_RIP);

    assert!(size_of::<ExceptionRecord>() == exception_record::SIZE);
    assert!(offset_of!(ExceptionRecord, exception_code) == exception_record::CODE);
    assert!(offset_of!(ExceptionRecord, exception_flags) == exception_record::FLAGS);
    assert!(offset_of!(ExceptionRecord, exception_record) == exception_record::RECORD);
    assert!(offset_of!(ExceptionRecord, exception_address) == exception_record::ADDRESS);
    assert!(offset_of!(ExceptionRecord, number_parameters) == exception_record::NUMBER_PARAMETERS);
    assert!(offset_of!(ExceptionRecord, exception_information) == exception_record::INFORMATION);
    assert!(size_of::<[u64; 15]>() == 8 * exception_record::MAXIMUM_PARAMETERS);

    assert!(size_of::<DispatcherContext>() == dispatcher_context::SIZE);
    assert!(offset_of!(DispatcherContext, control_pc) == dispatcher_context::CONTROL_PC);
    assert!(offset_of!(DispatcherContext, image_base) == dispatcher_context::IMAGE_BASE);
    assert!(offset_of!(DispatcherContext, function_entry) == dispatcher_context::FUNCTION_ENTRY);
    assert!(offset_of!(DispatcherContext, establisher_frame) == dispatcher_context::ESTABLISHER_FRAME);
    assert!(offset_of!(DispatcherContext, target_ip) == dispatcher_context::TARGET_IP);
    assert!(offset_of!(DispatcherContext, context_record) == dispatcher_context::CONTEXT_RECORD);
    assert!(offset_of!(DispatcherContext, language_handler) == dispatcher_context::LANGUAGE_HANDLER);
    assert!(offset_of!(DispatcherContext, handler_data) == dispatcher_context::HANDLER_DATA);
    assert!(offset_of!(DispatcherContext, history_table) == dispatcher_context::HISTORY_TABLE);
    assert!(offset_of!(DispatcherContext, scope_index) == dispatcher_context::SCOPE_INDEX);
    assert!(offset_of!(DispatcherContext, fill0) == dispatcher_context::FILL0);

    assert!(size_of::<JumpBuffer>() == jump_buffer::SIZE);
    assert!(offset_of!(JumpBuffer, frame) == jump_buffer::FRAME);
    assert!(offset_of!(JumpBuffer, rbx) == jump_buffer::RBX);
    assert!(offset_of!(JumpBuffer, rsp) == jump_buffer::RSP);
    assert!(offset_of!(JumpBuffer, rbp) == jump_buffer::RBP);
    assert!(offset_of!(JumpBuffer, rsi) == jump_buffer::RSI);
    assert!(offset_of!(JumpBuffer, rdi) == jump_buffer::RDI);
    assert!(offset_of!(JumpBuffer, r12) == jump_buffer::R12);
    assert!(offset_of!(JumpBuffer, r13) == jump_buffer::R13);
    assert!(offset_of!(JumpBuffer, r14) == jump_buffer::R14);
    assert!(offset_of!(JumpBuffer, r15) == jump_buffer::R15);
    assert!(offset_of!(JumpBuffer, rip) == jump_buffer::RIP);
    assert!(offset_of!(JumpBuffer, mx_csr) == jump_buffer::MX_CSR);
    assert!(offset_of!(JumpBuffer, fp_csr) == jump_buffer::FP_CSR);
    assert!(offset_of!(JumpBuffer, xmm) == jump_buffer::XMM6);
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    fn u64_at(b: &[u8], off: usize) -> u64 {
        u64::from_le_bytes(b[off..off + 8].try_into().unwrap())
    }

    #[test]
    fn the_context_registers_sit_at_their_windows_offsets() {
        let mut c = Context::default();
        for n in 0..16 {
            c.set_reg(n, 0x1000 + n as u64);
            c.set_xmm(n, (0x3300 + n as u128) << 64 | (0x2200 + n as u128));
        }
        c.rip = 0x5678;
        c.context_flags = context::FULL;
        c.flt_save.mx_csr = context::DEFAULT_MXCSR;
        let mut b = [0u8; context::SIZE];
        c.write_to(&mut b);
        for n in 0..16 {
            assert_eq!(u64_at(&b, context::RAX + 8 * n), 0x1000 + n as u64, "register {n}");
            assert_eq!(c.reg(n), 0x1000 + n as u64);
            assert_eq!(u64_at(&b, context::XMM0 + 16 * n), 0x2200 + n as u64, "xmm{n} low");
            assert_eq!(u64_at(&b, context::XMM0 + 16 * n + 8), 0x3300 + n as u64, "xmm{n} high");
            assert_eq!(c.xmm(n + 16), (0x3300 + n as u128) << 64 | (0x2200 + n as u128), "n is taken mod 16");
        }
        assert_eq!(u64_at(&b, context::RSP), 0x1004);
        assert_eq!(u64_at(&b, context::RIP), 0x5678);
        assert_eq!(&b[context::CONTEXT_FLAGS..][..4], &context::FULL.to_le_bytes());
        assert_eq!(&b[context::FLT_SAVE + xmm_save_area::MX_CSR..][..4], &context::DEFAULT_MXCSR.to_le_bytes());
        assert_eq!(Context::read_from(&b), Some(c));
    }

    #[test]
    fn records_and_dispatcher_contexts_encode_at_their_layout_offsets() {
        let r = ExceptionRecord {
            exception_code: 0xC000_0005,
            exception_flags: exception_record::NONCONTINUABLE,
            exception_record: 0x1111,
            exception_address: 0x2222,
            number_parameters: 2,
            exception_information: core::array::from_fn(|i| 0x100 + i as u64),
            ..ExceptionRecord::default()
        };
        let mut b = [0xAAu8; exception_record::SIZE];
        r.write_to(&mut b);
        assert_eq!(&b[exception_record::CODE..][..4], &0xC000_0005u32.to_le_bytes());
        assert_eq!(&b[exception_record::FLAGS..][..4], &exception_record::NONCONTINUABLE.to_le_bytes());
        assert_eq!(u64_at(&b, exception_record::RECORD), 0x1111);
        assert_eq!(u64_at(&b, exception_record::ADDRESS), 0x2222);
        assert_eq!(&b[exception_record::NUMBER_PARAMETERS..][..8], &[2, 0, 0, 0, 0, 0, 0, 0], "the hole is zero");
        assert_eq!(u64_at(&b, exception_record::INFORMATION + 8 * 14), 0x10E);

        let d = DispatcherContext { establisher_frame: 0x3333, scope_index: 5, ..DispatcherContext::default() };
        let mut b = [0xAAu8; dispatcher_context::SIZE];
        d.write_to(&mut b);
        assert_eq!(u64_at(&b, dispatcher_context::ESTABLISHER_FRAME), 0x3333);
        assert_eq!(&b[dispatcher_context::SCOPE_INDEX..][..4], &5u32.to_le_bytes());
    }

    #[test]
    fn a_jump_buffer_holds_xmm6_to_xmm15_from_0x60() {
        let mut j = JumpBuffer { rip: 0x4444, fp_csr: context::DEFAULT_FPU_CW, ..JumpBuffer::default() };
        j.xmm[9] = SetjmpFloat128 { part: [0x55, 0x66] };
        let mut b = [0u8; jump_buffer::SIZE];
        j.write_to(&mut b);
        assert_eq!(u64_at(&b, jump_buffer::RIP), 0x4444);
        assert_eq!(&b[jump_buffer::FP_CSR..][..2], &context::DEFAULT_FPU_CW.to_le_bytes());
        assert_eq!((u64_at(&b, jump_buffer::XMM6 + 16 * 9), u64_at(&b, jump_buffer::XMM6 + 16 * 9 + 8)), (0x55, 0x66));
        assert_eq!(align_of::<JumpBuffer>(), 16);
    }
}
