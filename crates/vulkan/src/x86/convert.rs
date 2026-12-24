//! One call's data on its way to x86-64 and back (D1160), driven by the tables
//! of [`nt_types::vulkan::x86`].
//!
//! On the way in, every structure and array with two layouts gets an x86-64
//! copy in the scratch buffers; a pointer to anything else passes as it is. On
//! the way back, only what the call changed is written to the program: a
//! structure's copy is compared with what was sent, field by field.

use std::cell::RefCell;

use core::mem::offset_of;

use nt_types::vulkan::x86::{Field, Kind, LAYOUTS, Layout, Len, To, UNIONS, Variant, by_name, by_stype};
use nt_types::vulkan::{Dispatch, structure};

use super::layout::{
    self as x86, GraphicsPipelineCreateInfo as Pipeline, GraphicsShaderGroupCreateInfo as ShaderGroup,
    PipelineDynamicStateCreateInfo as Dynamic, PipelineRasterizationStateCreateInfo as Rasterization,
    PipelineShaderStageCreateInfo as Stage, PipelineViewportShadingRateImageStateCreateInfo as Palettes,
};
use super::{Error, Handles};
use crate::dispatch::DispatchError;
use crate::engine::CallError;
use crate::layout::{BaseStructure, field_u32, field_u64, set_field_u64};
use crate::memory::{Fault, Memory, Scratch};

/// The longest `pNext` chain, as the engine's.
const MAX_CHAIN: usize = 4096;
/// How deep structures may point to structures. The registry's own nest four
/// deep; only a cycle goes further.
const MAX_DEPTH: u32 = 32;
/// The most scratch memory one call may take. A cycle in the program's data
/// ends here.
const MAX_SCRATCH: usize = 1 << 30;
/// How much of the program's memory is read at once: its counts allocate
/// nothing that was not there to read.
const READ: usize = 1 << 16;

const VK_DYNAMIC_STATE_RASTERIZER_DISCARD_ENABLE: u32 = 1_000_377_001;
const VK_DYNAMIC_STATE_VERTEX_INPUT_EXT: u32 = 1_000_352_000;
const VK_DYNAMIC_STATE_VIEWPORT_SHADING_RATE_PALETTE_NV: u32 = 1_000_164_004;
const VK_SHADER_STAGE_TESSELLATION: u32 = 0x2 | 0x4;
const VK_SHADER_STAGE_MESH: u32 = 0x80;
const VK_PIPELINE_CREATE_LIBRARY: u32 = 0x800;
// VkGraphicsPipelineLibraryFlagBitsEXT.
const VERTEX_INPUT_INTERFACE: u32 = 1;
const PRE_RASTERIZATION: u32 = 2;
const FRAGMENT_SHADER: u32 = 4;
const FRAGMENT_OUTPUT: u32 = 8;
const VK_GEOMETRY_TYPE_INSTANCES_KHR: u32 = 2;

/// What is refused inside a structure that is converted, by the name in its
/// [`Error::Unconverted`].
pub(super) const REFUSED_PARTS: [(&str, &str); 1] = [(
    ARRAY_OF_POINTERS,
    "an array of host pointers whose length only the build ranges say; no host driver minwine knows builds on the host",
)];
const ARRAY_OF_POINTERS: &str = "VkAccelerationStructureGeometryInstancesDataKHR::arrayOfPointers in a host build";

impl From<Fault> for Error {
    fn from(_: Fault) -> Error {
        Error::Call(CallError::Fault)
    }
}

/// The program's memory and the scratch buffers as one address space. The
/// program's addresses are below 4 GiB; a scratch buffer is wherever the host
/// allocates, so either may still be asked for an address of the other's.
pub(super) struct Joined<'a, 's> {
    pub program: &'a dyn Memory,
    pub scratch: &'a RefCell<&'s mut dyn Scratch>,
}

impl Memory for Joined<'_, '_> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        if addr <= u64::from(u32::MAX) {
            self.program.read(addr, buf).or_else(|_| self.scratch.borrow().read(addr, buf))
        } else {
            self.scratch.borrow().read(addr, buf).or_else(|_| self.program.read(addr, buf))
        }
    }

    fn write(&self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        if addr <= u64::from(u32::MAX) {
            self.program.write(addr, data).or_else(|_| self.scratch.borrow().write(addr, data))
        } else {
            self.scratch.borrow().write(addr, data).or_else(|_| self.program.write(addr, data))
        }
    }
}

/// [`Joined`], and a way to allocate more of its scratch.
pub(super) struct JoinedScratch<'a, 's>(pub Joined<'a, 's>);

impl Memory for JoinedScratch<'_, '_> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        self.0.read(addr, buf)
    }

    fn write(&self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        self.0.write(addr, data)
    }
}

impl Scratch for JoinedScratch<'_, '_> {
    fn alloc(&mut self, len: usize) -> u64 {
        self.0.scratch.borrow_mut().alloc(len)
    }

    fn put(&mut self, data: &[u8]) -> u64 {
        self.0.scratch.borrow_mut().put(data)
    }
}

/// Handles the driver made that no value was left for.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct NoValue {
    pub kind: Dispatch,
    /// Every handle of the array, and its x86-64 address.
    pub handles: Vec<u64>,
    pub at: u64,
}

/// An x86-64 copy the driver may have changed.
#[derive(Debug)]
struct Back {
    /// Where it is in the program, and its copy.
    program: u64,
    copy: u64,
    n: usize,
    what: What,
    /// The address of the count that says how many of them are valid after
    /// the call.
    count: Option<u64>,
    /// Where what was sent is in [`Converter::sent`].
    sent: usize,
}

#[derive(Clone, Copy, Debug)]
enum What {
    Struct(&'static Layout),
    /// 4 bytes for the program and 8 for the driver.
    Word(To),
}

/// Where a list of fields is, and how to take it.
#[derive(Clone, Copy)]
struct Place {
    /// The program's bytes and the x86-64 ones, both in [`Converter::work`].
    from: usize,
    to: usize,
    /// The driver writes it: a handle or a selector in it says nothing yet.
    out: bool,
    /// A node of a `pNext` chain, which [`Converter::chain`] links itself.
    node: bool,
    /// Whose fields they are, for an error.
    name: &'static str,
}

/// What decides which of a graphics pipeline's pointers are ignored.
#[derive(Clone, Copy, Debug, Default)]
struct State {
    /// `VkShaderStageFlagBits` of all its stages.
    stages: u32,
    /// Its `pDynamicState`.
    dynamic: u32,
    /// The parts it makes itself, see [`Converter::parts`].
    parts: u32,
    /// Rasterization is off, and not dynamic.
    discards: bool,
}

pub(super) struct Converter<'a, 's> {
    mem: &'a dyn Memory,
    scratch: &'a RefCell<&'s mut dyn Scratch>,
    handles: &'a dyn Handles,
    /// `VkDeviceOrHostAddressKHR` holds a pointer.
    host: bool,
    /// The free part of the last scratch buffer.
    free: (u64, usize),
    used: usize,
    /// A stack of the structures being converted, in both layouts.
    work: Vec<u8>,
    depth: u32,
    /// The graphics pipeline, or the shader group of one, being converted.
    state: State,
    back: Vec<Back>,
    sent: Vec<u8>,
}

/// Where element `i` of an array of `size`-byte elements at `array` is.
pub(super) fn element(array: u64, i: usize, size: usize) -> u64 {
    array + i as u64 * size as u64
}

/// The bytes of 8-byte words as those.
fn words(bytes: &[u8]) -> impl Iterator<Item = u64> {
    bytes.as_chunks::<{ size_of::<u64>() }>().0.iter().map(|w| u64::from_le_bytes(*w))
}

/// A Win32 handle of a 32-bit program, on x86-64.
fn sign_extend(h: u32) -> u64 {
    h as i32 as i64 as u64
}

fn as_address(a: u64) -> Result<u32, Error> {
    u32::try_from(a).map_err(|_| Error::AddressTooHigh)
}

fn variant(index: u16, selector: u32) -> Option<&'static Variant> {
    let all = UNIONS[usize::from(index)].variants;
    all.iter().find(|v| v.when.contains(&selector)).or_else(|| all.iter().find(|v| v.when.is_empty()))
}

/// The member of a union in a structure the driver writes that is converted on
/// the way in too: one without pointers to follow.
fn variant_out(index: u16, selector: u32) -> Option<&'static Variant> {
    let follows = |f: &Field| matches!(f.kind, Kind::Pointer { .. } | Kind::Next | Kind::Chain | Kind::Union { .. });
    variant(index, selector).filter(|v| !v.fields.iter().any(follows))
}

fn statistics() -> &'static Layout {
    by_name("VkShaderStatisticsInfoAMD").expect("in the tables")
}

/// The dispatchable handle an object of this `VkObjectType` (or
/// `VkDebugReportObjectTypeEXT`, which has the same first values) is.
fn dispatchable(object_type: u32) -> Option<Dispatch> {
    Some(match object_type {
        1 => Dispatch::Instance,
        2 => Dispatch::PhysicalDevice,
        3 => Dispatch::Device,
        4 => Dispatch::Queue,
        6 => Dispatch::CommandBuffer,
        _ => return None,
    })
}

/// The driver's handle behind the program's.
pub(super) fn to_driver(handles: &dyn Handles, kind: Dispatch, value: u32) -> Result<u64, Error> {
    if value == 0 {
        return Ok(0);
    }
    handles.to_driver(kind, value).ok_or(Error::Call(CallError::Dispatch(DispatchError::UnknownHandle)))
}

impl<'a, 's> Converter<'a, 's> {
    pub fn new(
        mem: &'a dyn Memory,
        scratch: &'a RefCell<&'s mut dyn Scratch>,
        handles: &'a dyn Handles,
        host: bool,
    ) -> Converter<'a, 's> {
        Converter {
            mem,
            scratch,
            handles,
            host,
            free: (0, 0),
            used: 0,
            work: Vec::with_capacity(1024),
            depth: 0,
            state: State::default(),
            back: Vec::new(),
            sent: Vec::new(),
        }
    }

    /// A call's arguments, one 8-byte slot each.
    pub fn arguments(&mut self, name: &'static str, fields: &'static [Field], args: &[u64]) -> Result<Vec<u64>, Error> {
        self.work.clear();
        self.work.extend(args.iter().flat_map(|a| a.to_le_bytes()));
        let to = self.push(8 * args.len())?;
        self.fields(fields, Place { from: 0, to, out: false, node: false, name })?;
        Ok(words(&self.work[to..]).collect())
    }

    /// `VkShaderStatisticsInfoAMD` for the program's `pInfo`, whose size the
    /// program put behind `pInfoSize`: `size` is its copy, and becomes the
    /// x86-64 one. A program's buffer that is too small is one for the driver.
    pub fn shader_statistics(&mut self, info: u32, size: u64) -> Result<u64, Error> {
        if info == 0 {
            return Ok(0);
        }
        let layout = statistics();
        let have = self.scratch.borrow().read_u64(size)?;
        if have < layout.size32.into() {
            self.scratch.borrow().write_u64(size, 0)?;
            return self.alloc(layout.size64 as usize);
        }
        self.scratch.borrow().write_u64(size, layout.size64.into())?;
        self.work.clear();
        self.structures(info.into(), layout, 1, true, None)
    }

    /// The size the driver answered with, as the program's.
    pub fn shader_statistics_size(&self, size: u64) -> Result<(), Error> {
        let layout = statistics();
        let scratch = self.scratch.borrow();
        if scratch.read_u64(size)? == layout.size64.into() {
            scratch.write_u64(size, layout.size32.into())?;
        }
        Ok(())
    }

    /// Room on the work stack, zeroed.
    fn push(&mut self, len: usize) -> Result<usize, Error> {
        let at = self.work.len();
        let end = at.checked_add(len).filter(|&n| n <= MAX_SCRATCH).ok_or(Fault)?;
        self.work.resize(end, 0);
        Ok(at)
    }

    /// `n` elements of `size` bytes of the program's, onto the work stack.
    fn load(&mut self, addr: u64, n: usize, size: usize) -> Result<usize, Error> {
        let len = n.checked_mul(size).ok_or(Fault)?;
        let at = self.work.len();
        let mut done = 0;
        while done < len {
            let part = READ.min(len - done);
            let to = self.push(part)?;
            self.mem.read(addr + done as u64, &mut self.work[to..])?;
            done += part;
        }
        Ok(at)
    }

    /// A zeroed, 8-byte aligned piece of a scratch buffer.
    fn alloc(&mut self, len: usize) -> Result<u64, Error> {
        let len = len.next_multiple_of(8);
        self.used += len;
        if self.used > MAX_SCRATCH {
            return Err(Fault.into());
        }
        if len > self.free.1 {
            let size = len.max(self.used.clamp(1024, READ));
            self.free = (self.scratch.borrow_mut().alloc(size), size);
        }
        let at = self.free.0;
        self.free = (at + len as u64, self.free.1 - len);
        Ok(at)
    }

    /// Writes the work stack from `from` on to the scratch buffer at `at`, and
    /// remembers it when the driver may change it.
    fn send(&mut self, at: u64, from: usize, back: Option<(u64, usize, What, Option<u64>)>) -> Result<(), Error> {
        self.scratch.borrow().write(at, &self.work[from..])?;
        if let Some((program, n, what, count)) = back {
            self.back.push(Back { program, copy: at, n, what, count, sent: self.sent.len() });
            self.sent.extend_from_slice(&self.work[from..]);
        }
        Ok(())
    }

    fn fields(&mut self, fields: &'static [Field], p: Place) -> Result<(), Error> {
        for f in fields {
            let (from, to) = (p.from + usize::from(f.at32), p.to + usize::from(f.at64));
            let word = |c: &Self| field_u32(&c.work, from);
            let value = match f.kind {
                Kind::Same(n) => {
                    self.work.copy_within(from..from + usize::from(n), to);
                    continue;
                }
                Kind::Size | Kind::Address => word(self).into(),
                Kind::Handle => sign_extend(word(self)),
                Kind::Name => 0,
                Kind::Dispatchable(_) if p.out => 0,
                Kind::Dispatchable(kind) => to_driver(self.handles, kind, word(self))?,
                Kind::Dispatchables { .. } if p.out => continue,
                Kind::Dispatchables { kind, max, count32, .. } => {
                    let n = field_u32(&self.work, p.from + usize::from(count32)).min(max.into()) as usize;
                    for i in 0..n {
                        let h = to_driver(self.handles, kind, field_u32(&self.work, from + 4 * i))?;
                        set_field_u64(&mut self.work, to + 8 * i, h);
                    }
                    continue;
                }
                Kind::Object { type_at } => {
                    let h = field_u64(&self.work, from);
                    match dispatchable(field_u32(&self.work, p.from + usize::from(type_at))).filter(|_| !p.out) {
                        Some(kind) => to_driver(self.handles, kind, h as u32)?,
                        None => h,
                    }
                }
                Kind::HostAddress if self.host => word(self).into(),
                Kind::HostAddress => field_u64(&self.work, from),
                Kind::Refused if word(self) != 0 => return Err(Error::Unconverted(p.name)),
                Kind::Refused => 0,
                Kind::Next if p.node && usize::from(f.at32) == offset_of!(x86::BaseStructure, p_next) => continue,
                Kind::Next => {
                    let first = word(self);
                    self.nested(|c| c.chain(first, p.out))?
                }
                Kind::Chain => {
                    let first = word(self);
                    self.nested(|c| c.chain(first, true))?
                }
                Kind::Deferred => 0,
                Kind::Pointer { loose: true, .. } if self.ignored(f, p) => 0,
                Kind::Pointer { to, len, out, .. } => {
                    let (n, count) = self.count(len, p)?;
                    let at = word(self);
                    self.nested(|c| c.pointer(at, to, n, out, count))?
                }
                Kind::Union { index, selector32, .. } => {
                    let selector = field_u32(&self.work, p.from + usize::from(selector32));
                    match variant(index, selector) {
                        // The driver writes both the selector and the member,
                        // so this may be anything: see `back`.
                        _ if p.out && variant_out(index, selector).is_none() => {}
                        Some(v) => self.fields(v.fields, Place { from, to, ..p })?,
                        None => return Err(Error::Unconverted(UNIONS[usize::from(index)].name)),
                    }
                    continue;
                }
            };
            set_field_u64(&mut self.work, to, value);
        }
        Ok(())
    }

    fn nested(&mut self, f: impl FnOnce(&mut Self) -> Result<u64, Error>) -> Result<u64, Error> {
        if self.depth == MAX_DEPTH {
            return Err(Fault.into());
        }
        self.depth += 1;
        let top = self.work.len();
        let r = f(self);
        self.work.truncate(top);
        self.depth -= 1;
        r
    }

    /// How many a pointer points to, and where that count is when the driver
    /// answers with it.
    fn count(&self, len: Len, p: Place) -> Result<(usize, Option<u64>), Error> {
        let at = |o: u16| field_u32(&self.work, p.from + usize::from(o));
        Ok(match len {
            Len::One => (1, None),
            Len::At(o) => (at(o) as usize, None),
            Len::Behind(o) => match u64::from(at(o)) {
                0 => (0, None),
                count => (self.mem.read_u32(count)? as usize, Some(count)),
            },
            Len::Within { pointer, field } => match u64::from(at(pointer)) {
                0 => (0, None),
                s => (self.mem.read_u32(element(s, 1, field.into()))? as usize, None),
            },
        })
    }

    fn pointer(&mut self, at: u32, to: To, n: usize, out: bool, count: Option<u64>) -> Result<u64, Error> {
        let program = u64::from(at);
        if at == 0 || n == 0 {
            return Ok(program);
        }
        if let To::Struct(l) = to {
            let layout = &LAYOUTS[usize::from(l)];
            return self.structures(program, layout, n, out, count);
        }
        let from = self.load(program, n, 4)?;
        let start = self.push(n * 8)?;
        for i in 0..n {
            let w = field_u32(&self.work, from + 4 * i);
            let v = match to {
                To::Dispatchable(_) if out => 0,
                To::Dispatchable(kind) => to_driver(self.handles, kind, w)?,
                To::Handle => sign_extend(w),
                To::Structs(l) if w != 0 => {
                    self.nested(|c| c.structures(w.into(), &LAYOUTS[usize::from(l)], 1, out, None))?
                }
                _ => w.into(),
            };
            set_field_u64(&mut self.work, start + 8 * i, v);
        }
        let copy = self.alloc(n * 8)?;
        self.send(copy, start, out.then_some((program, n, What::Word(to), count)))?;
        Ok(copy)
    }

    fn structures(
        &mut self,
        program: u64,
        layout: &'static Layout,
        n: usize,
        out: bool,
        count: Option<u64>,
    ) -> Result<u64, Error> {
        let (size32, size64) = (layout.size32 as usize, layout.size64 as usize);
        let from = self.load(program, n, size32)?;
        let start = self.push(n.checked_mul(size64).ok_or(Fault)?)?;
        for i in 0..n {
            self.structure(
                layout,
                Place { from: from + i * size32, to: start + i * size64, out, node: false, name: layout.name },
            )?;
        }
        let copy = self.alloc(n * size64)?;
        self.send(copy, start, out.then_some((program, n, What::Struct(layout), count)))?;
        Ok(copy)
    }

    fn structure(&mut self, layout: &'static Layout, p: Place) -> Result<(), Error> {
        if self.host
            && layout.name == "VkAccelerationStructureGeometryKHR"
            && field_u32(&self.work, p.from + offset_of!(x86::AccelerationStructureGeometryInstances, geometry_type))
                == VK_GEOMETRY_TYPE_INSTANCES_KHR
            && field_u32(
                &self.work,
                p.from + offset_of!(x86::AccelerationStructureGeometryInstances, array_of_pointers),
            ) != 0
        {
            return Err(Error::Unconverted(ARRAY_OF_POINTERS));
        }
        if !matches!(layout.name, "VkGraphicsPipelineCreateInfo" | "VkGraphicsShaderGroupCreateInfoNV") {
            return self.fields(layout.fields, p);
        }
        let state = self.state(layout.name, p.from);
        let outer = std::mem::replace(&mut self.state, state);
        let r = self.fields(layout.fields, p);
        self.state = outer;
        r
    }

    /// A `pNext` chain, one node after the other: a program's chain may be
    /// long, and this may not run out of stack.
    fn chain(&mut self, first: u32, out: bool) -> Result<u64, Error> {
        let (mut head, mut last, mut next) = (0, 0, u64::from(first));
        for _ in 0..MAX_CHAIN {
            if next == 0 {
                return Ok(head);
            }
            let stype = self.mem.read_u32(next)?;
            let layout = by_stype(stype).ok_or_else(|| {
                structure(stype).map_or(Error::UnknownStructure(stype), |s| Error::Unconverted(s.name))
            })?;
            let top = self.work.len();
            let from = self.load(next, 1, layout.size32 as usize)?;
            let to = self.push(layout.size64 as usize)?;
            self.structure(layout, Place { from, to, out, node: true, name: layout.name })?;
            let after = field_u32(&self.work, from + offset_of!(x86::BaseStructure, p_next));
            let copy = self.alloc(layout.size64 as usize)?;
            self.send(copy, to, out.then_some((next, 1, What::Struct(layout), None)))?;
            self.work.truncate(top);
            if last == 0 {
                head = copy;
            } else {
                self.scratch.borrow().write_u64(last + offset_of!(BaseStructure, p_next) as u64, copy)?;
            }
            (last, next) = (copy, after.into());
        }
        Err(Fault.into())
    }

    /// True for a pointer the driver does not read, which may then be anything
    /// at all, by the specification's rules for each structure. Any other one
    /// is converted, and a bad one fails the call.
    fn ignored(&self, f: &Field, p: Place) -> bool {
        let at = |o: usize| field_u32(&self.work, p.from + o);
        if at(f.at32.into()) == 0 {
            return true;
        }
        let s = &self.state;
        match p.name {
            "VkGraphicsPipelineCreateInfo" => {
                const VERTEX_INPUT: usize = offset_of!(Pipeline, p_vertex_input_state);
                const INPUT_ASSEMBLY: usize = offset_of!(Pipeline, p_input_assembly_state);
                const TESSELLATION: usize = offset_of!(Pipeline, p_tessellation_state);
                const VIEWPORT: usize = offset_of!(Pipeline, p_viewport_state);
                const RASTERIZATION: usize = offset_of!(Pipeline, p_rasterization_state);
                const MULTISAMPLE: usize = offset_of!(Pipeline, p_multisample_state);
                const DEPTH_STENCIL: usize = offset_of!(Pipeline, p_depth_stencil_state);
                const COLOR_BLEND: usize = offset_of!(Pipeline, p_color_blend_state);
                let without = |parts: u32| s.parts & parts == 0;
                match f.at32.into() {
                    VERTEX_INPUT => without(VERTEX_INPUT_INTERFACE) || self.no_vertex_input(),
                    INPUT_ASSEMBLY => without(VERTEX_INPUT_INTERFACE) || s.stages & VK_SHADER_STAGE_MESH != 0,
                    TESSELLATION => without(PRE_RASTERIZATION) || s.stages & VK_SHADER_STAGE_TESSELLATION == 0,
                    VIEWPORT => without(PRE_RASTERIZATION) || s.discards,
                    RASTERIZATION => without(PRE_RASTERIZATION),
                    MULTISAMPLE => without(FRAGMENT_SHADER | FRAGMENT_OUTPUT) || s.discards,
                    // Whether the render pass has such an attachment is not
                    // known here, and without one these two are ignored.
                    DEPTH_STENCIL => without(FRAGMENT_SHADER) || s.discards || self.is_another(f, p),
                    COLOR_BLEND => without(FRAGMENT_OUTPUT) || s.discards || self.is_another(f, p),
                    _ => false,
                }
            }
            "VkGraphicsShaderGroupCreateInfoNV" => {
                const VERTEX_INPUT: usize = offset_of!(ShaderGroup, p_vertex_input_state);
                const TESSELLATION: usize = offset_of!(ShaderGroup, p_tessellation_state);
                match f.at32.into() {
                    VERTEX_INPUT => self.no_vertex_input(),
                    TESSELLATION => s.stages & VK_SHADER_STAGE_TESSELLATION == 0,
                    _ => false,
                }
            }
            "VkPipelineViewportShadingRateImageStateCreateInfoNV" => {
                // Without the image nothing reads them, but the enable may be
                // dynamic, so good ones are kept.
                let n = at(offset_of!(Palettes, viewport_count)) as usize;
                self.is_dynamic(VK_DYNAMIC_STATE_VIEWPORT_SHADING_RATE_PALETTE_NV)
                    || at(offset_of!(Palettes, shading_rate_image_enable)) == 0
                        && !self.readable(at(f.at32.into()).into(), n, size_of::<x86::ShadingRatePalette>())
            }
            // Ignored for a primary command buffer, and which one it is, is
            // not known here.
            "VkCommandBufferBeginInfo" => self.is_another(f, p),
            _ => false,
        }
    }

    /// True when the structure a pointer points to cannot be read, or has
    /// another `sType` than the one that belongs there.
    fn is_another(&self, f: &Field, p: Place) -> bool {
        let Kind::Pointer { to: To::Struct(l), .. } = f.kind else { return false };
        let stype = self.mem.read_u32(field_u32(&self.work, p.from + usize::from(f.at32)).into());
        !stype.is_ok_and(|s| by_stype(s).is_some_and(|there| there.name == LAYOUTS[usize::from(l)].name))
    }

    fn readable(&self, addr: u64, n: usize, size: usize) -> bool {
        let last = n.checked_sub(1).map(|i| element(addr, i, size));
        last.is_none_or(|last| [addr, last].iter().all(|&a| self.mem.read_u32(a).is_ok()))
    }

    /// The vertex input state is neither a mesh pipeline's nor a dynamic one's.
    fn no_vertex_input(&self) -> bool {
        self.state.stages & VK_SHADER_STAGE_MESH != 0 || self.is_dynamic(VK_DYNAMIC_STATE_VERTEX_INPUT_EXT)
    }

    /// What the specification's "ignored" depends on, for the pipeline or the
    /// shader group at `from` in the work stack.
    fn state(&self, name: &str, from: usize) -> State {
        let at = |o: usize| field_u32(&self.work, from + o);
        if name == "VkGraphicsShaderGroupCreateInfoNV" {
            // The dynamic states are its pipeline's.
            let stages = self.stages(at(offset_of!(ShaderGroup, stage_count)), at(offset_of!(ShaderGroup, p_stages)));
            return State { stages, ..self.state };
        }
        let mut state = State {
            stages: self.stages(at(offset_of!(Pipeline, stage_count)), at(offset_of!(Pipeline, p_stages))),
            dynamic: at(offset_of!(Pipeline, p_dynamic_state)),
            parts: self.parts(at(offset_of!(Pipeline, p_next)), at(offset_of!(Pipeline, flags))),
            discards: false,
        };
        // Without that part, the pipeline's library has the state.
        state.discards = state.parts & PRE_RASTERIZATION != 0
            && self.discards(at(offset_of!(Pipeline, p_rasterization_state)).into(), state.dynamic);
        state
    }

    /// The parts of a graphics pipeline that this one makes itself
    /// (`VkGraphicsPipelineLibraryFlagsEXT`): what its chain says, none in a
    /// library or a linked pipeline that does not say, and else all.
    fn parts(&self, mut next: u32, mut flags: u32) -> u32 {
        let (mut said, mut linked) = (None, false);
        for _ in 0..MAX_CHAIN {
            let node = u64::from(next);
            let word = |field: u64| self.mem.read_u32(field).unwrap_or(0);
            match by_stype(word(node + offset_of!(x86::BaseStructure, s_type) as u64))
                .filter(|_| node != 0)
                .map(|l| l.name)
            {
                None => break,
                Some("VkGraphicsPipelineLibraryCreateInfoEXT") => {
                    said = Some(word(node + offset_of!(x86::GraphicsPipelineLibraryCreateInfo, flags) as u64));
                }
                Some("VkPipelineLibraryCreateInfoKHR") => {
                    linked |= word(node + offset_of!(x86::PipelineLibraryCreateInfo, library_count) as u64) != 0;
                }
                // Used instead of the structure's own.
                Some("VkPipelineCreateFlags2CreateInfo") => {
                    flags = word(node + offset_of!(x86::PipelineCreateFlags2CreateInfo, flags) as u64);
                }
                Some(_) => {}
            }
            next = word(node + offset_of!(x86::BaseStructure, p_next) as u64);
        }
        let all = VERTEX_INPUT_INTERFACE | PRE_RASTERIZATION | FRAGMENT_SHADER | FRAGMENT_OUTPUT;
        said.unwrap_or(if linked || flags & VK_PIPELINE_CREATE_LIBRARY != 0 { 0 } else { all })
    }

    /// The `VkShaderStageFlagBits` of the `n` stages at `stages`.
    fn stages(&self, n: u32, stages: u32) -> u32 {
        (0..n as usize)
            .map(|i| element(stages.into(), i, size_of::<Stage>()))
            .map_while(|s| self.mem.read_u32(s + offset_of!(Stage, stage) as u64).ok())
            .fold(0, |all, s| all | s)
    }

    /// True when the rasterization state at `raster` turns rasterization off,
    /// and the dynamic state at `dynamic` does not leave that to the command
    /// buffer.
    fn discards(&self, raster: u64, dynamic: u32) -> bool {
        let discard = raster + offset_of!(Rasterization, rasterizer_discard_enable) as u64;
        raster != 0
            && self.mem.read_u32(discard).is_ok_and(|d| d != 0)
            && !self.has_dynamic(dynamic, VK_DYNAMIC_STATE_RASTERIZER_DISCARD_ENABLE)
    }

    /// Whether `state` is one of the current pipeline's dynamic states.
    fn is_dynamic(&self, state: u32) -> bool {
        self.has_dynamic(self.state.dynamic, state)
    }

    fn has_dynamic(&self, dynamic: u32, state: u32) -> bool {
        if dynamic == 0 {
            return false;
        }
        let (info, word) = (u64::from(dynamic), |field: u64| self.mem.read_u32(field).unwrap_or(0));
        let states = word(info + offset_of!(Dynamic, p_dynamic_states) as u64);
        (0..word(info + offset_of!(Dynamic, dynamic_state_count) as u64) as usize)
            .map_while(|i| self.mem.read_u32(element(states.into(), i, size_of::<u32>())).ok())
            .any(|s| s == state)
    }

    /// Writes what the call changed back to the program. `parent` is the
    /// driver's handle a handle it made belongs to; `made` is false when the
    /// call failed and made none.
    pub fn finish(&mut self, parent: u64, made: bool) -> Result<Result<(), NoValue>, Error> {
        for b in std::mem::take(&mut self.back) {
            let mut n = b.n;
            if let Some(count) = b.count {
                n = n.min(self.mem.read_u32(count)? as usize);
            }
            let size = match b.what {
                What::Struct(l) => l.size64 as usize,
                What::Word(_) => 8,
            };
            self.work.clear();
            self.work.resize(n * size, 0);
            self.scratch.borrow().read(b.copy, &mut self.work)?;
            match b.what {
                What::Struct(l) => {
                    for i in 0..n {
                        let now = &self.work[i * size..(i + 1) * size];
                        let sent = &self.sent[b.sent + i * size..][..size];
                        if let Err(kind) =
                            self.back(l.fields, b.program + u64::from(l.size32) * i as u64, Some(sent), now, 0, parent)?
                        {
                            return Ok(Err(NoValue { kind, handles: Vec::new(), at: 0 }));
                        }
                    }
                }
                What::Word(To::Dispatchable(kind)) => {
                    if !made {
                        // vkAllocateCommandBuffers is the one that says what
                        // a failure leaves: NULL.
                        if kind == Dispatch::CommandBuffer {
                            self.mem.write(b.program, &vec![0; 4 * n])?;
                        }
                        continue;
                    }
                    let mut values = Vec::with_capacity(4 * n);
                    let handles: Vec<u64> = words(&self.work).collect();
                    for &h in &handles {
                        match self.to_program(kind, h, parent) {
                            Some(v) => values.extend_from_slice(&v.to_le_bytes()),
                            None => return Ok(Err(NoValue { kind, handles, at: b.copy })),
                        }
                    }
                    self.mem.write(b.program, &values)?;
                }
                What::Word(to) => {
                    for i in 0..n {
                        let now = field_u64(&self.work, 8 * i);
                        if now != field_u64(&self.sent, b.sent + 8 * i) {
                            let v = match to {
                                To::Size => u32::try_from(now).unwrap_or(u32::MAX),
                                To::Handle => now as u32,
                                _ => as_address(now)?,
                            };
                            self.mem.write_u32(element(b.program, i, size_of::<u32>()), v)?;
                        }
                    }
                }
            }
        }
        Ok(Ok(()))
    }

    fn to_program(&self, kind: Dispatch, handle: u64, parent: u64) -> Option<u32> {
        if handle == 0 { Some(0) } else { self.handles.to_program(kind, handle, parent) }
    }

    /// The fields of one structure that differ from what was `sent`, or all of
    /// them without it, to the program's one at `program`. `base` is where they start in the x86-64
    /// one. `Err` is a handle without a value.
    fn back(
        &self,
        fields: &[Field],
        program: u64,
        sent: Option<&[u8]>,
        now: &[u8],
        base: usize,
        parent: u64,
    ) -> Result<Result<(), Dispatch>, Error> {
        for f in fields {
            let (at, from) = (program + u64::from(f.at32), base + usize::from(f.at64));
            let word = |b: &[u8]| field_u64(b, from);
            let changed = || sent.is_none_or(|s| word(s) != word(now));
            match f.kind {
                Kind::Same(n) => {
                    let part = from..from + usize::from(n);
                    let now = &now[part.clone()];
                    let Some(sent) = sent.map(|s| &s[part]) else {
                        self.mem.write(at, now)?;
                        continue;
                    };
                    if let Some(first) = sent.iter().zip(now).position(|(a, b)| a != b) {
                        let last = sent.iter().zip(now).rposition(|(a, b)| a != b).unwrap_or(first);
                        self.mem.write(at + first as u64, &now[first..=last])?;
                    }
                }
                Kind::Size if changed() => {
                    self.mem.write_u32(at, u32::try_from(word(now)).unwrap_or(u32::MAX))?;
                }
                Kind::Handle if changed() => self.mem.write_u32(at, word(now) as u32)?,
                Kind::Address if changed() => self.mem.write_u32(at, as_address(word(now))?)?,
                Kind::Object { .. } | Kind::HostAddress if changed() => self.mem.write_u64(at, word(now))?,
                // NULL is an answer too: the specification allows it where the
                // driver has no name.
                Kind::Name => self.mem.write_u32(at, u32::try_from(word(now)).unwrap_or(0))?,
                Kind::Dispatchable(kind) if changed() => {
                    let Some(v) = self.to_program(kind, word(now), parent) else { return Ok(Err(kind)) };
                    self.mem.write_u32(at, v)?;
                }
                Kind::Dispatchables { kind, max, count64, .. } => {
                    let n = field_u32(now, base + usize::from(count64)).min(max.into());
                    for i in 0..n as usize {
                        let h = field_u64(now, from + 8 * i);
                        let Some(v) = self.to_program(kind, h, parent) else { return Ok(Err(kind)) };
                        self.mem.write_u32(element(at, i, size_of::<u32>()), v)?;
                    }
                }
                Kind::Union { index, selector64, .. } => {
                    let selector = base + usize::from(selector64);
                    let Some(v) = variant(index, field_u32(now, selector)) else { continue };
                    // Another member than the one that was sent, if one was:
                    // its bytes there say nothing about the program's.
                    let before = sent.and_then(|s| variant_out(index, field_u32(s, selector)));
                    let sent = sent.filter(|_| before.is_some_and(|b| std::ptr::eq(b, v)));
                    if let Err(kind) = self.back(v.fields, at, sent, now, from, parent)? {
                        return Ok(Err(kind));
                    }
                }
                // Unchanged, or the program's own: pNext, the pointers to what
                // was converted, and the refused, which are NULL.
                _ => {}
            }
        }
        Ok(Ok(()))
    }
}
