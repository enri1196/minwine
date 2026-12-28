//! Compiled-shader containers (DXBC) as `D3DReflect` reads them (M11,
//! D807).
//!
//! `no_std`, no allocator, no `unsafe`; `guest-dlls/d3dcompiler_47` keeps
//! a copy of the program's bytecode and answers `ID3D11ShaderReflection`'s
//! methods from it through this crate. Names are answered as offsets in
//! the container, which the DLL turns into addresses in its copy: every
//! name returned here ends with a NUL inside its chunk.
//!
//! The container, RDEF, the signatures and STAT are read with the layouts
//! of `nt_types::abi`'s `d3dcompiler.rs` (inferred: no SDK header declares
//! them). The instruction stream's tokens are the WDK's
//! `d3d11TokenizedProgramFormat.hpp`.

#![no_std]

use nt_types::abi::{
    DxbcChunk, DxbcHeader, Plain, Rd11, RdefBinding, RdefConstantBuffer, RdefHeader, RdefMember, RdefType, RdefType5,
    RdefVariable, RdefVariable5, SignatureElement, SignatureHeader, StatChunk, StatChunk5,
};

/// A chunk's four-character code.
pub type FourCc = [u8; 4];

/// A container whose header and chunk table are in range.
#[derive(Clone, Copy, Debug)]
pub struct Container<'a> {
    bytes: &'a [u8],
    chunks: u32,
}

/// One chunk's data, and where it starts in the container.
#[derive(Clone, Copy, Debug)]
pub struct Chunk<'a> {
    pub data: &'a [u8],
    pub start: u32,
}

fn at<T: Plain>(bytes: &[u8], offset: u32) -> Option<T> {
    T::read_from(bytes.get(usize::try_from(offset).ok()?..)?)
}

impl<'a> Container<'a> {
    /// `bytes` as a container: the `DXBC` magic, a total size within
    /// `bytes`, and each chunk inside it. `bytes` is cut to the total size.
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        let h: DxbcHeader = at(bytes, 0)?;
        if &h.magic != b"DXBC" {
            return None;
        }
        let bytes = bytes.get(..usize::try_from(h.total_size).ok()?)?;
        let c = Container { bytes, chunks: h.chunk_count };
        for i in 0..h.chunk_count {
            c.chunk_at(i)?;
        }
        Some(c)
    }

    /// The container's size.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether the container has no bytes (never, once parsed).
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    fn chunk_at(&self, i: u32) -> Option<(FourCc, Chunk<'a>)> {
        let table = u32::try_from(DxbcHeader::SIZE).ok()?.checked_add(i.checked_mul(4)?)?;
        let offset: u32 = at(self.bytes, table)?;
        let head: DxbcChunk = at(self.bytes, offset)?;
        let start = offset.checked_add(u32::try_from(DxbcChunk::SIZE).ok()?)?;
        let end = start.checked_add(head.size)?;
        let data = self.bytes.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)?;
        Some((head.fourcc, Chunk { data, start }))
    }

    /// The first chunk of `fourcc`.
    pub fn chunk(&self, fourcc: &FourCc) -> Option<Chunk<'a>> {
        (0..self.chunks).filter_map(|i| self.chunk_at(i)).find(|(f, _)| f == fourcc).map(|(_, c)| c)
    }

    /// The first chunk of any of `fourccs`, with its code.
    pub fn any_chunk(&self, fourccs: &[FourCc]) -> Option<(FourCc, Chunk<'a>)> {
        (0..self.chunks).filter_map(|i| self.chunk_at(i)).find(|(f, _)| fourccs.contains(f))
    }
}

impl<'a> Chunk<'a> {
    /// A `T` at `offset` in the data.
    pub fn read<T: Plain>(&self, offset: u32) -> Option<T> {
        at(self.data, offset)
    }

    /// The string at `offset` in the data, as its offset in the container,
    /// if a NUL ends it inside the chunk.
    pub fn string(&self, offset: u32) -> Option<u32> {
        let tail = self.data.get(usize::try_from(offset).ok()?..)?;
        tail.contains(&0).then_some(self.start + offset)
    }

    /// The string at `offset` in the data, without its NUL.
    pub fn text(&self, offset: u32) -> Option<&'a [u8]> {
        let tail = self.data.get(usize::try_from(offset).ok()?..)?;
        tail.iter().position(|&b| b == 0).map(|n| &tail[..n])
    }
}

/// RDEF: constant buffers, their variables and types, and bindings.
#[derive(Clone, Copy, Debug)]
pub struct Rdef<'a> {
    pub chunk: Chunk<'a>,
    pub header: RdefHeader,
    rd11: Option<Rd11>,
}

/// A variable in RDEF, with shader model 5's texture and sampler fields
/// (zero before it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Variable {
    pub base: RdefVariable,
    pub sm5: RdefVariable5,
}

/// What the sizes of shader model 5's structures begin with, in 5.0 and in 5.1
/// (native run D42).
const RD11: [FourCc; 2] = [*b"RD11", 0x2544_1313u32.to_le_bytes()];

/// A type in RDEF, with what shader model 5 adds (zero before it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Type {
    pub base: RdefType,
    pub sm5: RdefType5,
    /// Its name's container offset.
    pub name: Option<u32>,
}

impl<'a> Rdef<'a> {
    pub fn new(c: &Container<'a>) -> Option<Self> {
        let chunk = c.chunk(b"RDEF")?;
        let header: RdefHeader = chunk.read(0)?;
        let rd11 = if header.major >= 5 {
            let r: Rd11 = chunk.read(u32::try_from(RdefHeader::SIZE).ok()?)?;
            RD11.contains(&r.magic).then_some(r)
        } else {
            None
        };
        Some(Rdef { chunk, header, rd11 })
    }

    fn size(&self, f: impl Fn(&Rd11) -> u32, default: usize) -> u32 {
        self.rd11.as_ref().map_or(default as u32, f)
    }

    /// Whether what RDEF claims is in its chunk: the arrays of bindings, constant buffers
    /// and variables, whose elements are at least the size this crate reads, and the names
    /// of the first two. Windows' `D3DReflect` refuses a container with anything else
    /// (native run D39, D1506). For a variable see [`variable_sound`](Self::variable_sound).
    pub fn sound(&self) -> bool {
        let named = |offset| self.chunk.string(offset).is_some();
        let h = &self.header;
        self.creator().is_some()
            && self.holds::<RdefBinding>(h.binding_offset, h.binding_count, |r| r.binding_size)
            && self.holds::<RdefConstantBuffer>(h.cb_offset, h.cb_count, |r| r.cb_size)
            && (0..h.binding_count).all(|i| self.binding(i).is_some_and(|b| named(b.name_offset)))
            && (0..h.cb_count).all(|i| {
                self.constant_buffer(i).is_some_and(|b| {
                    named(b.name_offset)
                        && self.holds::<RdefVariable>(b.variable_offset, b.variable_count, |r| r.variable_size)
                })
            })
    }

    /// Whether `count` elements at `offset`, whose size RD11 has at `size`, are in the
    /// chunk and have room for a `T`.
    fn holds<T: Plain>(&self, offset: u32, count: u32, size: impl Fn(&Rd11) -> u32) -> bool {
        let size = u64::from(self.size(size, T::SIZE));
        let all = u64::from(count).checked_mul(size).and_then(|all| all.checked_add(u64::from(offset)));
        count == 0 || size >= T::SIZE as u64 && all.is_some_and(|end| end <= self.chunk.data.len() as u64)
    }

    /// Whether `v`'s name, type and default are in the chunk.
    pub fn variable_sound(&self, v: &Variable) -> bool {
        let b = &v.base;
        self.chunk.string(b.name_offset).is_some()
            && b.type_offset != 0
            && self.type_at(b.type_offset).is_some()
            && (b.default_offset as usize) < self.chunk.data.len()
    }

    /// Member `i` of `t`, when its name and its type are in the chunk.
    pub fn sound_member(&self, t: &RdefType, i: u32) -> Option<RdefMember> {
        let m = self.member(t, i)?;
        (self.chunk.string(m.name_offset).is_some() && self.type_at(m.type_offset).is_some()).then_some(m)
    }

    /// RD11's interface slot count (0 before shader model 5).
    pub fn interface_slots(&self) -> u32 {
        self.rd11.map_or(0, |r| r.interface_slots)
    }

    /// The creator string, as a container offset.
    pub fn creator(&self) -> Option<u32> {
        self.chunk.string(self.header.creator_offset)
    }

    pub fn constant_buffer(&self, i: u32) -> Option<RdefConstantBuffer> {
        if i >= self.header.cb_count {
            return None;
        }
        let stride = self.size(|r| r.cb_size, RdefConstantBuffer::SIZE);
        self.chunk.read(self.header.cb_offset.checked_add(i.checked_mul(stride)?)?)
    }

    pub fn binding(&self, i: u32) -> Option<RdefBinding> {
        if i >= self.header.binding_count {
            return None;
        }
        let stride = self.size(|r| r.binding_size, RdefBinding::SIZE);
        self.chunk.read(self.header.binding_offset.checked_add(i.checked_mul(stride)?)?)
    }

    pub fn variable(&self, cb: &RdefConstantBuffer, i: u32) -> Option<Variable> {
        if i >= cb.variable_count {
            return None;
        }
        let stride = self.size(|r| r.variable_size, RdefVariable::SIZE);
        let offset = cb.variable_offset.checked_add(i.checked_mul(stride)?)?;
        let base = self.chunk.read(offset)?;
        let sm5 = if stride as usize >= RdefVariable::SIZE + RdefVariable5::SIZE {
            self.chunk.read(offset + RdefVariable::SIZE as u32)?
        } else {
            RdefVariable5::default()
        };
        Some(Variable { base, sm5 })
    }

    /// The type at `offset`.
    pub fn type_at(&self, offset: u32) -> Option<Type> {
        let base = self.chunk.read(offset)?;
        let after = offset.checked_add(RdefType::SIZE as u32)?;
        let has_more = self.size(|r| r.type_size, 0) as usize >= RdefType::SIZE + RdefType5::SIZE;
        let sm5 = if has_more { self.chunk.read(after)? } else { RdefType5::default() };
        let name = Some(sm5.name_offset).filter(|&n| n != 0).and_then(|n| self.chunk.string(n));
        Some(Type { base, sm5, name })
    }

    /// The offset of the type of interface `i` of the class `t`.
    pub fn interface(&self, t: &Type, i: u32) -> Option<u32> {
        if i >= t.sm5.interface_count {
            return None;
        }
        self.chunk.read(t.sm5.interface_offset.checked_add(i.checked_mul(4)?)?)
    }

    pub fn member(&self, t: &RdefType, i: u32) -> Option<RdefMember> {
        if i >= u32::from(t.members) {
            return None;
        }
        let stride = self.size(|r| r.member_size, RdefMember::SIZE);
        self.chunk.read(t.member_offset.checked_add(i.checked_mul(stride)?)?)
    }

    /// The index of the constant buffer named `name`.
    pub fn constant_buffer_named(&self, name: &[u8]) -> Option<u32> {
        (0..self.header.cb_count)
            .find(|&i| self.constant_buffer(i).and_then(|c| self.chunk.text(c.name_offset)) == Some(name))
    }

    /// The index of the binding named `name`.
    pub fn binding_named(&self, name: &[u8]) -> Option<u32> {
        (0..self.header.binding_count)
            .find(|&i| self.binding(i).and_then(|b| self.chunk.text(b.name_offset)) == Some(name))
    }

    /// The constant buffer and index of the variable named `name`, the
    /// first in buffer order.
    pub fn variable_named(&self, name: &[u8]) -> Option<(u32, u32)> {
        (0..self.header.cb_count).find_map(|c| {
            let cb = self.constant_buffer(c)?;
            (0..cb.variable_count)
                .find(|&v| self.variable(&cb, v).and_then(|x| self.chunk.text(x.base.name_offset)) == Some(name))
                .map(|v| (c, v))
        })
    }
}

/// Which signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Input,
    Output,
    PatchConstant,
}

/// A signature element with its stream and minimum precision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parameter {
    pub element: SignatureElement,
    /// The semantic name's container offset.
    pub name: u32,
    pub stream: u32,
    pub min_precision: u32,
}

/// A signature chunk.
#[derive(Clone, Copy, Debug)]
pub struct Signature<'a> {
    chunk: Chunk<'a>,
    header: SignatureHeader,
    /// The bytes before the element (a stream) and after it.
    before: u32,
    after: u32,
}

impl<'a> Signature<'a> {
    pub fn new(c: &Container<'a>, which: Which) -> Option<Self> {
        let codes: &[FourCc] = match which {
            Which::Input => &[*b"ISGN", *b"ISG1"],
            Which::Output => &[*b"OSGN", *b"OSG5", *b"OSG1"],
            Which::PatchConstant => &[*b"PCSG", *b"PSG1"],
        };
        let (code, chunk) = c.any_chunk(codes)?;
        let (before, after) = match &code {
            b"ISG1" | b"OSG1" | b"PSG1" => (4, 4),
            b"OSG5" => (4, 0),
            _ => (0, 0),
        };
        Some(Signature { chunk, header: chunk.read(0)?, before, after })
    }

    pub fn count(&self) -> u32 {
        self.header.count
    }

    pub fn parameter(&self, i: u32) -> Option<Parameter> {
        if i >= self.header.count {
            return None;
        }
        let stride = self.before + SignatureElement::SIZE as u32 + self.after;
        let offset = self.header.offset.checked_add(i.checked_mul(stride)?)?;
        let stream = if self.before != 0 { self.chunk.read(offset)? } else { 0 };
        let element: SignatureElement = self.chunk.read(offset + self.before)?;
        let min_precision =
            if self.after != 0 { self.chunk.read(offset + self.before + SignatureElement::SIZE as u32)? } else { 0 };
        let name = self.chunk.string(element.name_offset)?;
        Some(Parameter { element, name, stream, min_precision })
    }
}

/// The `D3D_NAME` of an output of a pixel shader, which its container does not have:
/// Windows goes by the semantic name (native runs D42 and D43).
pub fn pixel_output(name: &[u8]) -> u32 {
    const NAMES: [(&[u8], u32); 6] = [
        (b"SV_Target", 64),
        (b"SV_Depth", 65),
        (b"SV_Coverage", 66),
        (b"SV_DepthGreaterEqual", 67),
        (b"SV_DepthLessEqual", 68),
        (b"SV_StencilRef", 69),
    ];
    NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map_or(0, |&(_, value)| value)
}

/// The feature level 9 that a shader was compiled for as well: `Aon9` has a shader of
/// Direct3D 9 at the offset in its fourth word, which begins with its version, 2.0 for
/// `D3D_FEATURE_LEVEL_9_1` and 2.1 for `9_3` (native run D42).
pub fn level_9(c: &Container<'_>) -> Option<u32> {
    let chunk = c.chunk(b"Aon9")?;
    let version: u32 = chunk.read(chunk.read(12)?)?;
    Some(if version & 0xFFFF > 0x200 { 0x9300 } else { 0x9100 })
}

/// STAT, zero when the container has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    pub sm4: StatChunk,
    pub sm5: StatChunk5,
}

pub fn stat(c: &Container<'_>) -> Stat {
    let Some(chunk) = c.chunk(b"STAT") else { return Stat::default() };
    Stat { sm4: chunk.read(0).unwrap_or_default(), sm5: chunk.read(StatChunk::SIZE as u32).unwrap_or_default() }
}

/// `D3D10_SB_OPCODE_CUSTOMDATA`, `D3D10_SB_OPCODE_DCL_GLOBAL_FLAGS`,
/// `D3D11_SB_OPCODE_DCL_THREAD_GROUP` (WDK).
const OPCODE_CUSTOMDATA: u32 = 35;
const OPCODE_DCL_GLOBAL_FLAGS: u32 = 106;
const OPCODE_DCL_THREAD_GROUP: u32 = 155;
/// `D3D11_SB_GLOBAL_FLAG_FORCE_EARLY_DEPTH_STENCIL`.
const FORCE_EARLY_DEPTH_STENCIL: u32 = 1 << 13;

/// What the instruction stream (SHEX or SHDR) declares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Code {
    /// The version token: minor (bits 0-3), major (4-7), program type
    /// (16-31), as `D3D11_SHADER_DESC.Version` reports it.
    pub version: u32,
    /// `dcl_thread_group`'s x, y, z.
    pub thread_group: Option<[u32; 3]>,
    /// `[earlydepthstencil]`.
    pub early_depth_stencil: bool,
}

impl Code {
    /// Is it a pixel shader?
    pub fn is_pixel(&self) -> bool {
        self.version >> 16 == 0
    }
    pub fn major(&self) -> u32 {
        (self.version >> 4) & 0xF
    }
    pub fn minor(&self) -> u32 {
        self.version & 0xF
    }
}

pub fn code(c: &Container<'_>) -> Option<Code> {
    let (_, chunk) = c.any_chunk(&[*b"SHEX", *b"SHDR"])?;
    let version: u32 = chunk.read(0)?;
    let length: u32 = chunk.read(4)?;
    let mut out = Code { version, ..Code::default() };
    let mut i = 2u32;
    while i < length {
        let Some(token) = chunk.read::<u32>(i * 4) else { break };
        let opcode = token & 0x7FF;
        let len = if opcode == OPCODE_CUSTOMDATA {
            chunk.read::<u32>((i + 1) * 4).unwrap_or(0)
        } else {
            (token >> 24) & 0x7F
        };
        match opcode {
            OPCODE_DCL_THREAD_GROUP => {
                let word = |k: u32| chunk.read::<u32>((i + k) * 4);
                if let (Some(x), Some(y), Some(z)) = (word(1), word(2), word(3)) {
                    out.thread_group = Some([x, y, z]);
                }
            }
            OPCODE_DCL_GLOBAL_FLAGS => out.early_depth_stencil = token & FORCE_EARLY_DEPTH_STENCIL != 0,
            _ => {}
        }
        if len == 0 {
            break;
        }
        i = i.saturating_add(len);
    }
    Some(out)
}

#[cfg(test)]
mod tests;
