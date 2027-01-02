//! The registers of a 32-bit thread (D1190). Inside the host they are an x64
//! [`Context`] whose flags word has [`Context::X86`]: the low halves of RIP,
//! RSP, RAX... are EIP, ESP, EAX..., and `FltSave` holds the x87 and the SSE
//! state. `Context::copy_parts` then selects the x86 parts. The x86
//! `CONTEXT` a program has ([`Context32`]) is converted here, both ways.

use super::{Context, Context32, FloatingSaveArea, M128A, Plain, XmmSaveArea32};

/// The FXSAVE image's size, `ExtendedRegisters`'.
const FXSAVE_SIZE: usize = 512;

impl Context {
    /// minwine's own mark of a flags word that selects x86 parts
    /// ([`Context32::CONTROL`] and the others). It is no Windows flag, but a
    /// 64-bit program may pass it all the same, with every other bit: the
    /// mark counts only without `CONTEXT_AMD64`, which such a program needs
    /// to select anything ([`Context::is_x86`]). It never reaches a program:
    /// [`Context32::from_wide`] drops it.
    pub const X86: u32 = 0x0080_0000 | Context32::I386;

    /// Do `flags` select x86 parts?
    pub const fn is_x86(flags: u32) -> bool {
        flags & (Self::X86 | Self::AMD64) == Self::X86
    }

    /// [`Context::copy_parts`] of a 32-bit thread's registers.
    pub(super) fn copy_x86_parts(&mut self, src: &Context, flags: u32) {
        let has = |part: u32| flags & part == part;
        if has(Context32::CONTROL) {
            (self.rbp, self.rip, self.rsp) = (low(src.rbp), low(src.rip), low(src.rsp));
            (self.seg_cs, self.seg_ss, self.eflags) = (src.seg_cs, src.seg_ss, src.eflags);
        }
        if has(Context32::INTEGER) {
            (self.rdi, self.rsi, self.rbx) = (low(src.rdi), low(src.rsi), low(src.rbx));
            (self.rdx, self.rcx, self.rax) = (low(src.rdx), low(src.rcx), low(src.rax));
        }
        if has(Context32::SEGMENTS) {
            (self.seg_ds, self.seg_es, self.seg_fs, self.seg_gs) = (src.seg_ds, src.seg_es, src.seg_fs, src.seg_gs);
        }
        if has(Context32::EXTENDED_REGISTERS) {
            (self.mx_csr, self.flt_save) = (src.flt_save.mx_csr, src.flt_save);
        }
        if has(Context32::FLOATING_POINT) {
            self.flt_save.set_x87(&src.flt_save);
        }
        if has(Context32::DEBUG_REGISTERS) {
            (self.dr0, self.dr1, self.dr2, self.dr3) = (low(src.dr0), low(src.dr1), low(src.dr2), low(src.dr3));
            (self.dr6, self.dr7) = (low(src.dr6), low(src.dr7));
        }
    }

    /// `self`, 64-bit code's registers as the host captured them, as those
    /// of 32-bit code: low halves, the x86 selectors, no R8 to R15 and no
    /// XMM8 to XMM15.
    pub fn as_x86(&self) -> Context {
        let mut c = Context {
            context_flags: Self::X86 | Context32::ALL | self.context_flags & Self::SERVICE_ACTIVE,
            seg_cs: Context32::USER_CS as u16,
            seg_ss: Context32::USER_DS as u16,
            seg_ds: Context32::USER_DS as u16,
            seg_es: Context32::USER_DS as u16,
            seg_gs: Context32::USER_DS as u16,
            seg_fs: Context32::USER_FS as u16,
            eflags: self.eflags,
            rip: low(self.rip),
            mx_csr: self.mx_csr,
            flt_save: self.flt_save,
            ..Context::default()
        };
        for n in 0..8 {
            c.set_reg(n, low(self.reg(n)));
        }
        c.flt_save.xmm_registers[8..].fill(M128A::default());
        c
    }
}

const fn low(v: u64) -> u64 {
    v & 0xFFFF_FFFF
}

impl XmmSaveArea32 {
    /// Take the x87 half (everything before `MxCsr`, and the registers) of
    /// `src`.
    fn set_x87(&mut self, src: &XmmSaveArea32) {
        *self = XmmSaveArea32 {
            mx_csr: self.mx_csr,
            mx_csr_mask: self.mx_csr_mask,
            xmm_registers: self.xmm_registers,
            reserved4: self.reserved4,
            ..*src
        };
    }
}

/// The two-bit FNSAVE tag of a register that is not empty: valid 0, zero 1,
/// special 2 (Intel SDM volume 1, section 8.1.7).
fn tag_of(st: u128) -> u32 {
    let (exponent, significand) = ((st >> 64) & 0x7FFF, st as u64);
    match exponent {
        0 if significand == 0 => 1,
        0 | 0x7FFF => 2,
        _ if significand >> 63 == 0 => 2,
        _ => 0,
    }
}

impl FloatingSaveArea {
    /// FNSAVE's form of the x87 half of an FXSAVE image. The upper halves
    /// of the 16-bit fields are 0, as WoW64 gives them (native run
    /// 51756426351, D1250), and not ones, as FNSAVE stores them.
    pub fn from_fxsave(fx: &XmmSaveArea32) -> FloatingSaveArea {
        let mut a = FloatingSaveArea {
            control_word: fx.control_word.into(),
            status_word: fx.status_word.into(),
            error_offset: fx.error_offset,
            error_selector: u32::from(fx.error_selector) | u32::from(fx.error_opcode & 0x7FF) << 16,
            data_offset: fx.data_offset,
            data_selector: fx.data_selector.into(),
            ..FloatingSaveArea::default()
        };
        // The registers are stored from ST(0) on, the tags by physical
        // number: ST(i) is register (TOP + i) mod 8.
        let top = usize::from(fx.status_word >> 11 & 7);
        for (i, (st, from)) in a.register_area.iter_mut().zip(&fx.float_registers).enumerate() {
            st.copy_from_slice(&from.to_u128().to_le_bytes()[..10]);
            let physical = (top + i) & 7;
            let tag = if fx.tag_word >> physical & 1 == 0 { 3 } else { tag_of(from.to_u128()) };
            a.tag_word |= tag << (2 * physical);
        }
        a
    }

    /// Put this x87 state in an FXSAVE image; the rest of it stays.
    pub fn to_fxsave(&self, fx: &mut XmmSaveArea32) {
        fx.control_word = self.control_word as u16;
        fx.status_word = self.status_word as u16;
        fx.tag_word = (0..8).filter(|n| self.tag_word >> (2 * n) & 3 != 3).fold(0, |tags: u8, n| tags | 1 << n);
        fx.reserved1 = 0;
        fx.error_opcode = (self.error_selector >> 16) as u16 & 0x7FF;
        fx.error_offset = self.error_offset;
        (fx.error_selector, fx.reserved2) = (self.error_selector as u16, 0);
        fx.data_offset = self.data_offset;
        (fx.data_selector, fx.reserved3) = (self.data_selector as u16, 0);
        for (st, to) in self.register_area.iter().zip(&mut fx.float_registers) {
            let mut b = [0u8; 16];
            b[..10].copy_from_slice(st);
            *to = M128A::from_u128(u128::from_le_bytes(b));
        }
    }
}

impl Context32 {
    /// `sizeof(CONTEXT)` without `ExtendedRegisters`, which a caller must
    /// have room for only when `CONTEXT_EXTENDED_REGISTERS` asks for them.
    pub const LEGACY_SIZE: usize = 0xCC;

    /// The flags a context may give 32-bit code: the status flags, TF, DF,
    /// RF and ID. AC, NT and IOPL are cut (native run 51756426351, D1250; TF
    /// was not asked there).
    const EFLAGS_USER: u32 = 0x0021_0DD5;

    /// EFLAGS as a thread takes them from a context: what 32-bit code may
    /// not set is cut, and IF is set. The reserved bit 1 is the CPU's to set:
    /// a get before the thread runs reads it as 0.
    pub const fn user_eflags(flags: u32) -> u32 {
        flags & Self::EFLAGS_USER | 0x200
    }

    /// `ContextFlags` as `NtGetContextThread` and `NtSetContextThread` take
    /// them from 32-bit code (native run 51756426351, D1250):
    /// `CONTEXT_i386` is there whether it was given or not, bits that name no
    /// part are dropped, and `CONTEXT_EXCEPTION_REQUEST` stays. `None` with
    /// `CONTEXT_XSTATE`, for which no context here has room (D83).
    pub const fn asked_parts(flags: u32) -> Option<u32> {
        if flags & Self::XSTATE_PART != 0 {
            return None;
        }
        Some(flags & (Self::ALL | Context::EXCEPTION_REQUEST) | Self::I386)
    }

    /// `CONTEXT_XSTATE` without `CONTEXT_i386`.
    const XSTATE_PART: u32 = 0x40;

    /// The host's form of these registers, with this flags word. The x87
    /// state is `FloatSave`'s if the flags select it, else
    /// `ExtendedRegisters`'.
    pub fn to_wide(&self) -> Context {
        let mut image = [0u8; FXSAVE_SIZE];
        for (to, from) in image.as_chunks_mut::<32>().0.iter_mut().zip(&self.extended_registers) {
            *to = *from;
        }
        let mut fx = XmmSaveArea32::read_from(&image).unwrap_or_default();
        if self.context_flags & Self::FLOATING_POINT == Self::FLOATING_POINT {
            self.float_save.to_fxsave(&mut fx);
        }
        Context {
            context_flags: self.context_flags & !Context::AMD64 | Context::X86 & !Self::I386,
            mx_csr: fx.mx_csr,
            seg_cs: self.seg_cs as u16,
            seg_ds: self.seg_ds as u16,
            seg_es: self.seg_es as u16,
            seg_fs: self.seg_fs as u16,
            seg_gs: self.seg_gs as u16,
            seg_ss: self.seg_ss as u16,
            eflags: self.eflags,
            dr0: self.dr0.into(),
            dr1: self.dr1.into(),
            dr2: self.dr2.into(),
            dr3: self.dr3.into(),
            dr6: self.dr6.into(),
            dr7: self.dr7.into(),
            rax: self.eax.into(),
            rcx: self.ecx.into(),
            rdx: self.edx.into(),
            rbx: self.ebx.into(),
            rsp: self.esp.into(),
            rbp: self.ebp.into(),
            rsi: self.esi.into(),
            rdi: self.edi.into(),
            rip: self.eip.into(),
            flt_save: fx,
            ..Context::default()
        }
    }

    /// The x86 form of the host's `c`: every part, whatever its flags say.
    pub fn from_wide(c: &Context) -> Context32 {
        let mut image = [0u8; FXSAVE_SIZE];
        XmmSaveArea32 { mx_csr: c.mx_csr, ..c.flt_save }.write_to(&mut image);
        let mut out = Context32 {
            context_flags: c.context_flags & !(Context::X86 & !Self::I386),
            dr0: c.dr0 as u32,
            dr1: c.dr1 as u32,
            dr2: c.dr2 as u32,
            dr3: c.dr3 as u32,
            dr6: c.dr6 as u32,
            dr7: c.dr7 as u32,
            float_save: FloatingSaveArea::from_fxsave(&c.flt_save),
            seg_gs: c.seg_gs.into(),
            seg_fs: c.seg_fs.into(),
            seg_es: c.seg_es.into(),
            seg_ds: c.seg_ds.into(),
            edi: c.rdi as u32,
            esi: c.rsi as u32,
            ebx: c.rbx as u32,
            edx: c.rdx as u32,
            ecx: c.rcx as u32,
            eax: c.rax as u32,
            ebp: c.rbp as u32,
            eip: c.rip as u32,
            seg_cs: c.seg_cs.into(),
            eflags: c.eflags,
            esp: c.rsp as u32,
            seg_ss: c.seg_ss.into(),
            extended_registers: [[0; 32]; 16],
        };
        for (to, from) in out.extended_registers.iter_mut().zip(image.as_chunks::<32>().0) {
            *to = *from;
        }
        out
    }

    /// Copy the parts `flags` selects from `src`, each as it is there.
    /// `ContextFlags` is not copied.
    pub fn copy_parts(&mut self, src: &Context32, flags: u32) {
        let has = |part: u32| flags & part == part;
        if has(Self::CONTROL) {
            (self.ebp, self.eip, self.esp) = (src.ebp, src.eip, src.esp);
            (self.seg_cs, self.seg_ss, self.eflags) = (src.seg_cs, src.seg_ss, src.eflags);
        }
        if has(Self::INTEGER) {
            (self.edi, self.esi, self.ebx) = (src.edi, src.esi, src.ebx);
            (self.edx, self.ecx, self.eax) = (src.edx, src.ecx, src.eax);
        }
        if has(Self::SEGMENTS) {
            (self.seg_gs, self.seg_fs, self.seg_es, self.seg_ds) = (src.seg_gs, src.seg_fs, src.seg_es, src.seg_ds);
        }
        if has(Self::FLOATING_POINT) {
            self.float_save = src.float_save;
        }
        if has(Self::EXTENDED_REGISTERS) {
            self.extended_registers = src.extended_registers;
        }
        if has(Self::DEBUG_REGISTERS) {
            (self.dr0, self.dr1, self.dr2, self.dr3) = (src.dr0, src.dr1, src.dr2, src.dr3);
            (self.dr6, self.dr7) = (src.dr6, src.dr7);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: u128 = 0x3FFF_8000_0000_0000_0000;
    const INFINITY: u128 = 0x7FFF_8000_0000_0000_0000;

    #[test]
    fn a_64_bit_callers_flags_select_x64_parts_whatever_else_they_have() {
        let src = Context { rip: 0x1_4000_1000, rsp: 0x2_0000_0008, r9: 9, ..Context::default() };
        for flags in [u32::MAX, Context::ALL | Context::X86] {
            let mut c = Context::default();
            c.copy_parts(&src, flags);
            assert_eq!([c.rip, c.rsp, c.r9], [src.rip, src.rsp, 9]);
        }
        assert!(Context::is_x86(Context32 { context_flags: u32::MAX, ..Context32::default() }.to_wide().context_flags));
    }

    /// Two registers pushed (0, then 1.0): TOP is 6, ST(0) is register 6.
    fn two_pushed() -> XmmSaveArea32 {
        let mut fx = XmmSaveArea32 {
            control_word: 0x27F,
            status_word: 6 << 11,
            tag_word: 0b1100_0000,
            error_opcode: 0x123,
            error_offset: 0x1111,
            error_selector: 0x23,
            data_offset: 0x2222,
            data_selector: 0x2B,
            mx_csr: 0x1F80,
            mx_csr_mask: 0xFFFF,
            ..XmmSaveArea32::default()
        };
        fx.float_registers[0] = M128A::from_u128(ONE);
        fx.xmm_registers[3] = M128A::from_u128(0x33);
        fx
    }

    #[test]
    fn the_x87_state_has_fnsaves_tags() {
        let mut fx = two_pushed();
        let a = FloatingSaveArea::from_fxsave(&fx);
        assert_eq!(a.tag_word, 0x4FFF, "register 7 is zero, 6 valid, the rest empty");
        assert_eq!((a.control_word, a.status_word), (0x027F, 0x3000));
        assert_eq!((a.error_selector, a.data_selector), (0x0123_0023, 0x2B));
        assert_eq!(a.register_area[0], [0, 0, 0, 0, 0, 0, 0, 0x80, 0xFF, 0x3F]);
        let mut back = XmmSaveArea32 {
            mx_csr: fx.mx_csr,
            mx_csr_mask: fx.mx_csr_mask,
            xmm_registers: fx.xmm_registers,
            ..XmmSaveArea32::default()
        };
        a.to_fxsave(&mut back);
        assert_eq!(back, fx);
        fx.float_registers[0] = M128A::from_u128(INFINITY);
        assert_eq!(FloatingSaveArea::from_fxsave(&fx).tag_word, 0x6FFF, "infinity is special");
        fx.float_registers[0] = M128A::from_u128(1);
        assert_eq!(FloatingSaveArea::from_fxsave(&fx).tag_word, 0x6FFF, "a denormal is special");
        fx.tag_word = 0;
        assert_eq!(FloatingSaveArea::from_fxsave(&fx).tag_word, 0xFFFF);
    }

    fn wide() -> Context {
        Context {
            context_flags: Context::X86 | Context32::ALL,
            mx_csr: 0x1F80,
            seg_cs: 0x23,
            seg_ss: 0x2B,
            seg_ds: 0x2B,
            seg_es: 0x2B,
            seg_fs: 0x53,
            seg_gs: 0x2B,
            eflags: 0x246,
            rax: 1,
            rcx: 2,
            rdx: 3,
            rbx: 4,
            rsp: 5,
            rbp: 6,
            rsi: 7,
            rdi: 8,
            rip: 9,
            flt_save: two_pushed(),
            ..Context::default()
        }
    }

    #[test]
    fn the_two_forms_convert_both_ways() {
        let w = wide();
        let c = Context32::from_wide(&w);
        assert_eq!(c.context_flags, Context32::ALL, "minwine's mark stays inside");
        assert_eq!([c.eax, c.ecx, c.edx, c.ebx, c.esp, c.ebp, c.esi, c.edi, c.eip], [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!((c.seg_cs, c.seg_ss, c.seg_fs, c.eflags), (0x23, 0x2B, 0x53, 0x246));
        assert_eq!(c.extended_registers[0][24..28], 0x1F80u32.to_le_bytes());
        assert_eq!(c.extended_registers[6][16], 0x33, "XMM3 at 0xA0 + 48");
        assert_eq!(c.to_wide(), w);
    }

    #[test]
    fn float_save_gives_the_x87_state_when_both_are_selected() {
        let mut c = Context32::from_wide(&wide());
        c.float_save.control_word = 0x37F;
        assert_eq!(c.to_wide().flt_save.control_word, 0x37F);
        assert_eq!(c.to_wide().flt_save.xmm_registers[3].low, 0x33);
        c.context_flags = Context32::EXTENDED_REGISTERS;
        assert_eq!(c.to_wide().flt_save.control_word, 0x27F);
        // CONTEXT_AMD64 in an x86 flags word means nothing.
        c.context_flags = Context32::CONTROL | Context::AMD64;
        assert_eq!(c.to_wide().context_flags, Context::X86 | Context32::CONTROL);
        c.context_flags = 1;
        assert!(!Context::is_x86(c.to_wide().context_flags), "no part without CONTEXT_i386");
    }

    #[test]
    fn flags_a_program_may_not_set_are_cut() {
        // What run 51756426351 read back after a set of 0xFFFFFEFF.
        assert_eq!(Context32::user_eflags(!0x100), 0x0021_0ED5);
        assert_eq!(Context32::user_eflags(0), 0x200);
    }

    #[test]
    fn a_flags_word_is_taken_as_windows_takes_it() {
        // Run 51756426351, sections `parts` and `odd`: given, and left there.
        for (given, taken) in [
            (0, 0x10000),
            (1, 0x10001),
            (0x10008, 0x10008),
            (0x10_0003, 0x10003),
            (0x11_0003, 0x10003),
            (0x10080, 0x10000),
            (0x8001_0003, 0x10003),
            (0x0081_0007, 0x10007),
        ] {
            assert_eq!(Context32::asked_parts(given), Some(taken), "{given:#x}");
        }
        assert_eq!(Context32::asked_parts(!0x40), Some(0x4001_003F));
        assert_eq!([0x10040, u32::MAX].map(Context32::asked_parts), [None; 2]);
    }

    #[test]
    fn x86_parts_are_not_the_x64_ones() {
        let mark = |f: u32| f | Context::X86;
        let src = wide();
        let mut d = Context { rbp: 0xAA, rsp: 0xBB, r8: 0xCC, ..Context::default() };
        d.copy_parts(&src, mark(Context32::INTEGER));
        assert_eq!((d.rdi, d.rax, d.rbp, d.rsp, d.r8), (8, 1, 0xAA, 0xBB, 0xCC), "EBP belongs to CONTROL");
        d.copy_parts(&src, mark(Context32::CONTROL));
        assert_eq!((d.rbp, d.rsp, d.rip, d.seg_cs, d.eflags), (6, 5, 9, 0x23, 0x246));
        assert_eq!(d.seg_fs, 0);
        d.copy_parts(&src, mark(Context32::FLOATING_POINT));
        assert_eq!((d.flt_save.tag_word, d.flt_save.mx_csr, d.mx_csr), (0b1100_0000, 0, 0));
        assert_eq!(d.flt_save.xmm_registers[3], M128A::default(), "SSE is not in FLOATING_POINT");
        d.copy_parts(&src, mark(Context32::EXTENDED_REGISTERS));
        assert_eq!((d.flt_save, d.mx_csr), (src.flt_save, 0x1F80));
        // Without the mark an x86 flags word selects nothing, as before.
        let mut e = Context::default();
        e.copy_parts(&src, Context32::ALL);
        assert_eq!(e, Context::default());
    }

    #[test]
    fn debug_registers_are_looked_at_under_the_x86_flag_too() {
        let flags = Context::X86 | Context32::ALL;
        assert!(Context::selects_debug_registers(flags));
        assert!(!Context::selects_debug_registers(Context::without_debug_registers(flags)));
        assert!(!Context::selects_debug_registers(Context32::ALL), "not marked: nothing is selected");
        assert!(Context::selects_others(flags));
        assert!(!Context::selects_others(Context::X86 | Context32::DEBUG_REGISTERS));
        assert_eq!(Context::without_debug_registers(flags) & !0x10, flags & !0x10);
    }

    #[test]
    fn copying_x86_parts_takes_only_the_flagged_registers() {
        let src = Context32::from_wide(&wide());
        let mut d = Context32 { edi: 0x55, ebp: 0x66, ..Context32::default() };
        d.copy_parts(&src, Context32::CONTROL);
        assert_eq!((d.edi, d.ebp, d.eip), (0x55, 6, 9));
        assert_eq!(d.extended_registers, [[0; 32]; 16]);
        d.copy_parts(&src, Context32::ALL);
        assert_eq!(Context32 { context_flags: Context32::ALL, ..d }, src);
        let mut none = Context32::default();
        none.copy_parts(&src, 0x3F);
        assert_eq!(none, Context32::default());
    }

    #[test]
    fn captured_registers_become_32_bit_codes() {
        let mut c = Context { rip: 0x1_2345_6789, r8: 7, context_flags: Context::SERVICE_ACTIVE, ..Context::default() };
        c.set_xmm(8, 1);
        c.set_xmm(7, 2);
        let x = c.as_x86();
        assert_eq!((x.rip, x.r8, x.xmm(8), x.xmm(7)), (0x2345_6789, 0, 0, 2));
        assert_eq!(x.context_flags, Context::X86 | Context32::ALL | Context::SERVICE_ACTIVE);
        assert_eq!((x.seg_cs, x.seg_fs), (0x23, 0x53));
    }
}
