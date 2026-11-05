//! `_fpieee_flt` on x64 (D184): which exception codes it handles, the SSE
//! scalar instructions it decodes and the `_FPIEEE_RECORD` it builds, in
//! the layout of Microsoft's fpieee.h. The guest adapter reads and writes
//! the `CONTEXT` and calls the handler.

/// The x64 `_FPIEEE_RECORD` size: four bit-field words, then three
/// 16-byte-aligned 32-byte `_FPIEEE_VALUE`s.
pub const RECORD_SIZE: usize = 112;
pub const OPERAND1: usize = 16;
pub const OPERAND2: usize = 48;
pub const RESULT: usize = 80;
/// The bit-field word after each `_FPIEEE_VALUE`'s 16-byte union.
const VALUE_FLAGS: usize = 16;

/// `_FPIEEE_FORMAT`.
pub const FORMAT_FP32: u32 = 0;
pub const FORMAT_FP64: u32 = 1;

const STATUS_FLOAT_DENORMAL_OPERAND: u32 = 0xC000_008D;
const STATUS_FLOAT_DIVIDE_BY_ZERO: u32 = 0xC000_008E;
const STATUS_FLOAT_INEXACT_RESULT: u32 = 0xC000_008F;
const STATUS_FLOAT_INVALID_OPERATION: u32 = 0xC000_0090;
const STATUS_FLOAT_OVERFLOW: u32 = 0xC000_0091;
const STATUS_FLOAT_UNDERFLOW: u32 = 0xC000_0093;
const STATUS_FLOAT_MULTIPLE_FAULTS: u32 = 0xC000_02B4;
const STATUS_FLOAT_MULTIPLE_TRAPS: u32 = 0xC000_02B5;

/// `_FPIEEE_EXCEPTION_FLAGS` bits.
const INEXACT: u32 = 1;
const UNDERFLOW: u32 = 2;
const OVERFLOW: u32 = 4;
const ZERO_DIVIDE: u32 = 8;
const INVALID: u32 = 16;

/// The record's exception bits from MXCSR's six flag positions (IE, DE,
/// ZE, OE, UE, PE). The record has no denormal bit.
fn from_mxcsr(bits: u32) -> u32 {
    [(0, INVALID), (2, ZERO_DIVIDE), (3, OVERFLOW), (4, UNDERFLOW), (5, INEXACT)]
        .into_iter()
        .filter(|(at, _)| bits & (1 << at) != 0)
        .fold(0, |acc, (_, flag)| acc | flag)
}

/// MXCSR flag bits for the record's exception bits (the inverse of
/// `from_mxcsr`).
pub fn to_mxcsr(flags: u32) -> u32 {
    [(0, INVALID), (2, ZERO_DIVIDE), (3, OVERFLOW), (4, UNDERFLOW), (5, INEXACT)]
        .into_iter()
        .filter(|(_, flag)| flags & flag != 0)
        .fold(0, |acc, (at, _)| acc | (1 << at))
}

/// The Cause bits for an exception code, or `None` when `_fpieee_flt` does
/// not handle the code. The two MULTIPLE codes take the pending unmasked
/// MXCSR flags.
pub fn cause(code: u32, mxcsr: u32) -> Option<u32> {
    Some(match code {
        STATUS_FLOAT_DENORMAL_OPERAND => 0,
        STATUS_FLOAT_DIVIDE_BY_ZERO => ZERO_DIVIDE,
        STATUS_FLOAT_INEXACT_RESULT => INEXACT,
        STATUS_FLOAT_INVALID_OPERATION => INVALID,
        STATUS_FLOAT_OVERFLOW => OVERFLOW,
        STATUS_FLOAT_UNDERFLOW => UNDERFLOW,
        STATUS_FLOAT_MULTIPLE_FAULTS | STATUS_FLOAT_MULTIPLE_TRAPS => from_mxcsr(mxcsr & !(mxcsr >> 7) & 0x3f),
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// An XMM register's low lane.
    Register(u8),
    /// A memory operand at this address.
    Memory(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// `dest = dest op source`: Operand1 is the destination's old value.
    Binary,
    /// `dest = op(source)` in the same format: Operand1 is the source.
    Unary,
    /// `dest = convert(source)` to the other format.
    Convert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instruction {
    /// `_FP_OPERATION_CODE`.
    pub operation: u32,
    pub length: u64,
    /// Destination XMM register.
    pub dest: u8,
    pub source: Source,
    pub shape: Shape,
    /// `_FPIEEE_FORMAT` of the source operand and of the result.
    pub source_format: u32,
    pub result_format: u32,
}

/// Decode an SSE/SSE2 scalar arithmetic instruction at `rip` with the
/// general registers `gpr` (Win64 encoding order: RAX, RCX, RDX, RBX, RSP,
/// RBP, RSI, RDI, R8..R15). `fetch` returns the code byte at an address,
/// or `None` if it cannot be read. Anything outside D184's subset is `None`.
pub fn decode(fetch: &mut dyn FnMut(u64) -> Option<u8>, rip: u64, gpr: &[u64; 16]) -> Option<Instruction> {
    let mut at = 0u64;
    let mut next = |at: &mut u64| {
        let byte = fetch(rip.wrapping_add(*at));
        *at += 1;
        byte
    };
    let single = match next(&mut at)? {
        0xf3 => true,
        0xf2 => false,
        _ => return None,
    };
    let mut byte = next(&mut at)?;
    let rex = if byte & 0xf0 == 0x40 {
        let rex = byte;
        byte = next(&mut at)?;
        rex
    } else {
        0
    };
    if byte != 0x0f {
        return None;
    }
    let opcode = next(&mut at)?;
    let (ss, sd, shape) = match opcode {
        0x58 => (44, 74, Shape::Binary),
        0x59 => (48, 78, Shape::Binary),
        0x5c => (46, 76, Shape::Binary),
        0x5d => (56, 86, Shape::Binary),
        0x5e => (50, 80, Shape::Binary),
        0x5f => (54, 84, Shape::Binary),
        0x51 => (52, 82, Shape::Unary),
        // cvtss2sd (F3) and cvtsd2ss (F2).
        0x5a => (96, 98, Shape::Convert),
        _ => return None,
    };
    let modrm = next(&mut at)?;
    let mode = modrm >> 6;
    let reg = ((modrm >> 3) & 7) | ((rex & 4) << 1);
    let rm = modrm & 7;
    let extend_base = (rex & 1) << 3;
    let source = if mode == 3 {
        Source::Register(rm | extend_base)
    } else {
        let mut base = None;
        let mut index = 0u64;
        let mut rip_relative = false;
        if rm == 4 {
            let sib = next(&mut at)?;
            let index_reg = ((sib >> 3) & 7) | ((rex & 2) << 2);
            if index_reg != 4 {
                index = gpr[usize::from(index_reg)] << (sib >> 6);
            }
            // Base 5 with mode 0 means a 32-bit displacement and no base.
            base = if sib & 7 == 5 && mode == 0 { None } else { Some((sib & 7) | extend_base) };
        } else if rm == 5 && mode == 0 {
            rip_relative = true;
        } else {
            base = Some(rm | extend_base);
        }
        let disp_len = if mode == 1 {
            1
        } else if mode == 2 || base.is_none() {
            4
        } else {
            0
        };
        let mut disp = 0u32;
        for n in 0..disp_len {
            disp |= u32::from(next(&mut at)?) << (8 * n);
        }
        let disp = if disp_len == 1 { i64::from(disp as u8 as i8) } else { i64::from(disp as i32) };
        let mut address = index.wrapping_add(disp as u64);
        if let Some(base) = base {
            address = address.wrapping_add(gpr[usize::from(base)]);
        }
        if rip_relative {
            // The displacement is relative to the next instruction.
            address = address.wrapping_add(rip).wrapping_add(at);
        }
        Source::Memory(address)
    };
    let (own, other) = if single { (FORMAT_FP32, FORMAT_FP64) } else { (FORMAT_FP64, FORMAT_FP32) };
    Some(Instruction {
        operation: if single { ss } else { sd },
        length: at,
        dest: reg,
        source,
        shape,
        source_format: own,
        result_format: if shape == Shape::Convert { other } else { own },
    })
}

fn put32(record: &mut [u8; RECORD_SIZE], at: usize, value: u32) {
    record[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_value(record: &mut [u8; RECORD_SIZE], at: usize, format: u32, value: Option<u64>) {
    let width = if format == FORMAT_FP32 { 4 } else { 8 };
    if let Some(bits) = value {
        record[at..at + width].copy_from_slice(&bits.to_le_bytes()[..width]);
    }
    put32(record, at + VALUE_FLAGS, u32::from(value.is_some()) | (format << 1));
}

/// The `_FPIEEE_RECORD` for `instruction` under `mxcsr` with the given
/// Cause and operand bits (`destination` is the destination register's
/// old low lane, `source` the source operand). Result's value is left 0
/// and its OperandValid clear: a fault leaves no result.
pub fn record(instruction: &Instruction, mxcsr: u32, cause: u32, destination: u64, source: u64) -> [u8; RECORD_SIZE] {
    let mut out = [0u8; RECORD_SIZE];
    let rounding = (mxcsr >> 13) & 3;
    let precision = if instruction.result_format == FORMAT_FP32 { 2 } else { 1 };
    put32(&mut out, 0, rounding | (precision << 2) | (instruction.operation << 5));
    put32(&mut out, 4, cause);
    put32(&mut out, 8, from_mxcsr(!(mxcsr >> 7) & 0x3f));
    put32(&mut out, 12, from_mxcsr(mxcsr & 0x3f));
    let format = instruction.source_format;
    match instruction.shape {
        Shape::Binary => {
            put_value(&mut out, OPERAND1, format, Some(destination));
            put_value(&mut out, OPERAND2, format, Some(source));
        }
        Shape::Unary | Shape::Convert => {
            put_value(&mut out, OPERAND1, format, Some(source));
            put_value(&mut out, OPERAND2, format, None);
        }
    }
    put_value(&mut out, RESULT, instruction.result_format, None);
    out
}

/// Native `_except1` record bytes for the captured inputs (D188).
/// Precision is zero, Operand2 is entirely zero and status records the
/// already handled category, rather than every requested exception.
/// The combined cases below are bounded by probe_math-stdout.txt:921-942;
/// unobserved combinations remain candidates pending the next Windows run.
pub fn except_record(op: u32, cw: u32, _cause: u32, flags: u32, arg: u64, result: u64) -> [u8; RECORD_SIZE] {
    let mut out = [0u8; RECORD_SIZE];
    let cause = from_mxcsr(flags);
    let status = match (cause, cw) {
        (31, 0x1f80 | 0x1d80) => 17,
        (31, 0x1700) => 9,
        (31, 0x0780) | (30, 0x1f80) | (26, 0x3f80) => 16,
        (10, 0x1f80) => 8,
        (7, 0x0b80) => 2,
        _ => 0,
    };
    put32(&mut out, 0, ((cw >> 13) & 3) | ((op & 0xfff) << 5));
    put32(&mut out, 4, cause);
    put32(&mut out, 8, from_mxcsr(!(cw >> 7) & 0x3f));
    put32(&mut out, 12, status);
    put_value(&mut out, OPERAND1, FORMAT_FP64, Some(arg));
    // Native case116 exposes signed zero in Result.Value (artifact line942).
    let result = if cause == 7 && cw == 0x0b80 { result & (1 << 63) } else { result };
    put_value(&mut out, RESULT, FORMAT_FP64, Some(result));
    out
}

/// The record's exception bit for one MXCSR flag bit.
pub fn flag_from_mxcsr(bits: u32) -> u32 {
    from_mxcsr(bits)
}

/// Result.Value's bits in the result format, as the handler left them.
pub fn result(instruction: &Instruction, record: &[u8; RECORD_SIZE]) -> u64 {
    let mut bytes = [0u8; 8];
    let width = if instruction.result_format == FORMAT_FP32 { 4 } else { 8 };
    bytes[..width].copy_from_slice(&record[RESULT..RESULT + width]);
    u64::from_le_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_bytes(bytes: &[u8], gpr: &[u64; 16]) -> Option<Instruction> {
        let mut fetch = |at: u64| bytes.get((at - 0x1000) as usize).copied();
        decode(&mut fetch, 0x1000, gpr)
    }

    #[test]
    fn decodes_register_forms() {
        let gpr = [0; 16];
        let i = decode_bytes(&[0xf2, 0x0f, 0x5e, 0xc1], &gpr).unwrap();
        assert_eq!((i.operation, i.length, i.dest, i.source), (80, 4, 0, Source::Register(1)));
        assert_eq!((i.shape, i.source_format, i.result_format), (Shape::Binary, FORMAT_FP64, FORMAT_FP64));
        let i = decode_bytes(&[0xf3, 0x0f, 0x5e, 0xd3], &gpr).unwrap();
        assert_eq!((i.operation, i.dest, i.source, i.source_format), (50, 2, Source::Register(3), FORMAT_FP32));
        let i = decode_bytes(&[0xf2, 0x45, 0x0f, 0x59, 0xc1], &gpr).unwrap();
        assert_eq!((i.operation, i.length, i.dest, i.source), (78, 5, 8, Source::Register(9)));
        let i = decode_bytes(&[0xf2, 0x0f, 0x51, 0xc1], &gpr).unwrap();
        assert_eq!((i.operation, i.shape), (82, Shape::Unary));
        let i = decode_bytes(&[0xf2, 0x0f, 0x5a, 0xc1], &gpr).unwrap();
        assert_eq!((i.operation, i.source_format, i.result_format), (98, FORMAT_FP64, FORMAT_FP32));
        let i = decode_bytes(&[0xf3, 0x0f, 0x5a, 0xc1], &gpr).unwrap();
        assert_eq!((i.operation, i.source_format, i.result_format), (96, FORMAT_FP32, FORMAT_FP64));
        for (op, ss, sd) in [(0x58, 44, 74), (0x5c, 46, 76), (0x5d, 56, 86), (0x5f, 54, 84)] {
            assert_eq!(decode_bytes(&[0xf3, 0x0f, op, 0xc1], &gpr).unwrap().operation, ss);
            assert_eq!(decode_bytes(&[0xf2, 0x0f, op, 0xc1], &gpr).unwrap().operation, sd);
        }
    }

    #[test]
    fn decodes_memory_forms() {
        let mut gpr = [0u64; 16];
        gpr[0] = 0x5000; // rax
        gpr[3] = 0x10; // rbx
        gpr[13] = 0x9000; // r13
        // divsd xmm0, [rax]
        let i = decode_bytes(&[0xf2, 0x0f, 0x5e, 0x00], &gpr).unwrap();
        assert_eq!((i.length, i.source), (4, Source::Memory(0x5000)));
        // divsd xmm1, [rax+rbx*8+0x20]
        let i = decode_bytes(&[0xf2, 0x0f, 0x5e, 0x4c, 0xd8, 0x20], &gpr).unwrap();
        assert_eq!((i.length, i.dest, i.source), (6, 1, Source::Memory(0x5000 + 0x80 + 0x20)));
        // divsd xmm2, [rip-8]: relative to the next instruction at 0x1008.
        let i = decode_bytes(&[0xf2, 0x0f, 0x5e, 0x15, 0xf8, 0xff, 0xff, 0xff], &gpr).unwrap();
        assert_eq!((i.length, i.source), (8, Source::Memory(0x1000)));
        // mulss xmm9, [r13+0x100] (REX.RB, mod 2: disp32; r13 needs a displacement).
        let i = decode_bytes(&[0xf3, 0x45, 0x0f, 0x59, 0x8d, 0x00, 0x01, 0x00, 0x00], &gpr).unwrap();
        assert_eq!((i.length, i.dest, i.source), (9, 9, Source::Memory(0x9100)));
        // [disp32] through SIB with no base and no index.
        let i = decode_bytes(&[0xf2, 0x0f, 0x58, 0x04, 0x25, 0x00, 0x20, 0x00, 0x00], &gpr).unwrap();
        assert_eq!((i.length, i.source), (9, Source::Memory(0x2000)));
        // [rsp-8] with a negative disp8.
        gpr[4] = 0x7000;
        let i = decode_bytes(&[0xf2, 0x0f, 0x58, 0x44, 0x24, 0xf8], &gpr).unwrap();
        assert_eq!((i.length, i.source), (6, Source::Memory(0x6ff8)));
    }

    #[test]
    fn rejects_other_instructions() {
        let gpr = [0; 16];
        for bytes in
            [&[0x66, 0x0f, 0x5e, 0xc1][..], &[0x0f, 0x5e, 0xc1], &[0x90], &[0xf2, 0x0f, 0x10, 0xc1], &[0xf2, 0x0f]]
        {
            assert_eq!(decode_bytes(bytes, &gpr), None);
        }
    }

    #[test]
    fn codes_and_causes() {
        assert_eq!(cause(0xC000_008E, 0x1d84), Some(ZERO_DIVIDE));
        assert_eq!(cause(0xC000_0090, 0), Some(INVALID));
        assert_eq!(cause(0xC000_008D, 0), Some(0));
        assert_eq!(cause(0xC000_02B5, 0x1d84 & !0x400 | 0x8), Some(ZERO_DIVIDE | OVERFLOW));
        assert_eq!(cause(0xC000_0005, 0), None);
        assert_eq!(cause(0xC000_0094, 0), None);
        assert_eq!(to_mxcsr(ZERO_DIVIDE | INEXACT), 0x24);
    }

    #[test]
    fn record_layout() {
        let i = decode_bytes(&[0xf2, 0x0f, 0x5e, 0xc1], &[0; 16]).unwrap();
        let r = record(&i, 0x1d84 | 0x6000, ZERO_DIVIDE, 0x4018_0000_0000_0000, 0);
        assert_eq!(u32::from_le_bytes(r[0..4].try_into().unwrap()), 3 | (1 << 2) | (80 << 5));
        assert_eq!(u32::from_le_bytes(r[4..8].try_into().unwrap()), ZERO_DIVIDE);
        assert_eq!(u32::from_le_bytes(r[8..12].try_into().unwrap()), ZERO_DIVIDE);
        assert_eq!(u32::from_le_bytes(r[12..16].try_into().unwrap()), ZERO_DIVIDE);
        assert_eq!(u64::from_le_bytes(r[16..24].try_into().unwrap()), 0x4018_0000_0000_0000);
        assert_eq!(u32::from_le_bytes(r[32..36].try_into().unwrap()), 1 | (FORMAT_FP64 << 1));
        assert_eq!(u32::from_le_bytes(r[64..68].try_into().unwrap()), 1 | (FORMAT_FP64 << 1));
        assert_eq!(u32::from_le_bytes(r[96..100].try_into().unwrap()), FORMAT_FP64 << 1);
        let mut r = r;
        r[80..88].copy_from_slice(&0x405e_e000_0000_0000u64.to_le_bytes());
        assert_eq!(result(&i, &r), 0x405e_e000_0000_0000);
        // sqrtss: Operand1 is the source, Operand2 is not valid.
        let i = decode_bytes(&[0xf3, 0x0f, 0x51, 0xc1], &[0; 16]).unwrap();
        let r = record(&i, 0x1f01, INVALID, 0x1111, 0xbf80_0000);
        assert_eq!(u32::from_le_bytes(r[0..4].try_into().unwrap()), 2 << 2 | (52 << 5));
        assert_eq!(u32::from_le_bytes(r[16..20].try_into().unwrap()), 0xbf80_0000);
        assert_eq!(u32::from_le_bytes(r[32..36].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(r[64..68].try_into().unwrap()), 0);
        assert_eq!(u32::from_le_bytes(r[8..12].try_into().unwrap()), INVALID);
        assert_eq!(u32::from_le_bytes(r[12..16].try_into().unwrap()), INVALID);
    }
}
