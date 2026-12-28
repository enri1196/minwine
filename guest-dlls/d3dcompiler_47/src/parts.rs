//! What a reflection gives out: its constant buffers, their variables, and the
//! types of these and of a structure's members. These objects are no COM objects:
//! they are the reflection's, made with it and gone with it, so a method reaches
//! its reflection by the reference that the caller has. An index or a name that
//! matches nothing gets a shared object of nothing, whose `GetDesc` is `E_FAIL`.

use alloc::vec::Vec;
use core::marker::PhantomData;
use core::mem::ManuallyDrop;

use dxbc::Rdef;
use guest_common::atomic::Atomic;
use guest_common::com::{
    ID3D11ShaderReflection, ID3D11ShaderReflectionConstantBuffer as IBuffer,
    ID3D11ShaderReflectionConstantBufferVtbl as BufferVtbl, ID3D11ShaderReflectionType as IType,
    ID3D11ShaderReflectionTypeVtbl as TypeVtbl, ID3D11ShaderReflectionVariable as IVariable,
    ID3D11ShaderReflectionVariableVtbl as VariableVtbl,
};
use guest_common::object::Shared;
use guest_common::ptr::{GuestPtr, Heads, VTable, object_at};
use nt_types::abi::{D3d11ShaderBufferDesc, D3d11ShaderTypeDesc, D3d11ShaderVariableDesc, RdefVariable5};

use crate::imports::ProcessHeap;
use crate::{E_FAIL, E_INVALIDARG, E_OUTOFMEMORY, Reflection, S_FALSE, S_OK, text};

/// The most objects one reflection makes; a container that would need more is
/// refused.
const MOST: usize = 1 << 16;
/// How deep types nest (members, base classes, interfaces) before they are left out.
const MAX_DEPTH: u32 = 32;
/// `D3D_SVC_INTERFACE_POINTER`.
const INTERFACE_POINTER: u16 = 7;
/// `D3D11_SHADER_VARIABLE_DESC::StartTexture` of a variable without one.
const NO_START: u32 = u32::MAX;

pub type List<T> = Vec<T, ProcessHeap>;

/// The start of each object: what the program calls it through, and whose it is.
#[repr(C)]
struct Head<const METHODS: usize> {
    vtable: Heads<&'static VTable<METHODS>>,
    /// The reflection; NULL until it is made, and in the objects of nothing.
    owner: Atomic<GuestPtr<ID3D11ShaderReflection>>,
}

impl<const METHODS: usize> Head<METHODS> {
    const fn new(vtable: &'static VTable<METHODS>) -> Self {
        Head { vtable: Heads::new(vtable), owner: Atomic::zero() }
    }

    /// The reflection, by the caller's reference: no method here calls anything
    /// of the program's.
    fn owner(&self) -> Option<ManuallyDrop<Shared<Reflection>>> {
        self.owner.load().non_null().map(Shared::uncounted)
    }
}

/// An object of this kind, which the program knows as an `Interface`.
trait Part: Sync + Sized + 'static {
    type Interface;
    const NOTHING: &'static Self;

    /// The object as the program has it.
    fn ptr(&self) -> GuestPtr<Self::Interface> {
        GuestPtr::new(core::ptr::from_ref(self) as u64)
    }
}

/// The object whose method was called with `this`: the caller has a reference to
/// the reflection, which keeps it.
struct This<P: Part>(u64, PhantomData<P>);

impl<P: Part> This<P> {
    fn of(this: GuestPtr<P::Interface>) -> This<P> {
        This(this.addr(), PhantomData)
    }
}

impl<P: Part> core::ops::Deref for This<P> {
    type Target = P;
    fn deref(&self) -> &P {
        object_at(&self.0)
    }
}

/// `part`, or the object of nothing.
fn given<P: Part>(part: Option<&P>) -> GuestPtr<P::Interface> {
    part.unwrap_or(P::NOTHING).ptr()
}

/// A constant buffer.
#[repr(C)]
pub struct Buffer {
    head: Head<3>,
    /// Which of the shader's.
    index: u32,
    /// Where its variables begin among the reflection's.
    variables: usize,
}

/// A variable of a constant buffer.
#[repr(C)]
pub struct Variable {
    head: Head<4>,
    buffer: u32,
    /// Which of the buffer's.
    index: u32,
    /// Where its type is among the reflection's.
    of_type: Option<usize>,
}

/// The type of a variable or of a structure's member.
#[repr(C)]
pub struct Type {
    head: Head<11>,
    /// Where RDEF describes it.
    at: u32,
    /// Where the member is in its structure; 0 for a variable's type.
    offset: u32,
    /// Where its members' types begin among the reflection's.
    members: Option<usize>,
    /// Which of the reflection's the interface is of, and which the class's base is.
    sub_type: Option<usize>,
    base_class: Option<usize>,
    /// Where the class's interfaces begin.
    interfaces: Option<usize>,
}

static BUFFER: VTable<3> = VTable([
    BufferVtbl::get_desc(buffer_desc),
    BufferVtbl::get_variable_by_index(buffer_variable),
    BufferVtbl::get_variable_by_name(buffer_variable_named),
]);
static VARIABLE: VTable<4> = VTable([
    VariableVtbl::get_desc(variable_desc),
    VariableVtbl::get_type(variable_type),
    VariableVtbl::get_buffer(variable_buffer),
    VariableVtbl::get_interface_slot(variable_interface_slot),
]);
static TYPE: VTable<11> = VTable([
    TypeVtbl::get_desc(type_desc),
    TypeVtbl::get_member_type_by_index(type_member),
    TypeVtbl::get_member_type_by_name(type_member_named),
    TypeVtbl::get_member_type_name(type_member_name),
    TypeVtbl::is_equal(type_is_equal),
    TypeVtbl::get_sub_type(type_sub),
    TypeVtbl::get_base_class(type_base),
    TypeVtbl::get_num_interfaces(type_interfaces),
    TypeVtbl::get_interface_by_index(type_interface),
    TypeVtbl::is_of_type(type_is_equal),
    TypeVtbl::implements_interface(type_implements),
]);

impl Buffer {
    const fn new(index: u32, variables: usize) -> Buffer {
        Buffer { head: Head::new(&BUFFER), index, variables }
    }
}
impl Variable {
    const fn new(buffer: u32, index: u32, of_type: Option<usize>) -> Variable {
        Variable { head: Head::new(&VARIABLE), buffer, index, of_type }
    }
}
impl Type {
    const fn new(at: u32, offset: u32) -> Type {
        Type { head: Head::new(&TYPE), at, offset, members: None, sub_type: None, base_class: None, interfaces: None }
    }
}

static NO_BUFFER: Buffer = Buffer::new(0, 0);
static NO_VARIABLE: Variable = Variable::new(0, 0, None);
static NO_TYPE: Type = Type::new(0, 0);

impl Part for Buffer {
    type Interface = IBuffer;
    const NOTHING: &'static Buffer = &NO_BUFFER;
}
impl Part for Variable {
    type Interface = IVariable;
    const NOTHING: &'static Variable = &NO_VARIABLE;
}
impl Part for Type {
    type Interface = IType;
    const NOTHING: &'static Type = &NO_TYPE;
}

/// All the objects of a reflection. They do not move: the program has their
/// addresses.
pub struct Parts {
    buffers: List<Buffer>,
    variables: List<Variable>,
    types: List<Type>,
}

/// `item` at the end of `list`, or `E_OUTOFMEMORY`.
fn push<T>(list: &mut List<T>, item: T) -> Result<(), u32> {
    list.try_reserve(1).map_err(|_| E_OUTOFMEMORY)?;
    list.push(item);
    Ok(())
}

impl Parts {
    /// Those of what `rdef` describes; none without one. A false claim of it is
    /// `E_INVALIDARG`.
    pub fn new(rdef: Option<&Rdef<'_>>) -> Result<Parts, u32> {
        let mut parts = Parts {
            buffers: Vec::new_in(ProcessHeap::new()),
            variables: Vec::new_in(ProcessHeap::new()),
            types: Vec::new_in(ProcessHeap::new()),
        };
        if let Some(rdef) = rdef {
            parts.fill(rdef)?;
        }
        Ok(parts)
    }

    /// `E_INVALIDARG` when RDEF claims what is not in it (native run D39).
    fn fill(&mut self, rdef: &Rdef<'_>) -> Result<(), u32> {
        if !rdef.sound() {
            return Err(E_INVALIDARG);
        }
        // Constant buffers may share their variables, so that a small container still
        // asks for many objects: nothing is made before their number is known.
        let buffers = || (0..rdef.header.cb_count).filter_map(|i| rdef.constant_buffer(i));
        let mut left = MOST;
        for buffer in buffers() {
            left = left.checked_sub(1 + buffer.variable_count as usize).ok_or(E_OUTOFMEMORY)?;
        }
        // How deep each type is: the variables' first, then those that each one names.
        let mut levels: List<u32> = Vec::new_in(ProcessHeap::new());
        for (i, buffer) in (0..).zip(buffers()) {
            push(&mut self.buffers, Buffer::new(i, self.variables.len()))?;
            for v in 0..buffer.variable_count {
                let described = rdef.variable(&buffer, v).filter(|v| rdef.variable_sound(v)).ok_or(E_INVALIDARG)?;
                push(&mut self.variables, Variable::new(i, v, Some(self.types.len())))?;
                push(&mut self.types, Type::new(described.base.type_offset, 0))?;
                push(&mut levels, 0)?;
            }
        }
        let mut next = 0;
        while let (Some(of), Some(&level)) = (self.types.get(next), levels.get(next)) {
            let at = of.at;
            if let Some(t) = rdef.type_at(at).filter(|_| level < MAX_DEPTH) {
                let sm5 = t.sm5;
                let have = self.buffers.len() + self.variables.len() + self.types.len();
                let named = usize::from(t.base.members) + 2;
                if sm5.interface_count as usize > MOST || have + named + sm5.interface_count as usize > MOST {
                    return Err(E_OUTOFMEMORY);
                }
                let mut add = |types: &mut List<Type>, at: u32, offset: u32| {
                    rdef.type_at(at).ok_or(E_INVALIDARG)?;
                    push(types, Type::new(at, offset))?;
                    push(&mut levels, level + 1)?;
                    Ok::<usize, u32>(types.len() - 1)
                };
                if t.base.members > 0 {
                    self.types[next].members = Some(self.types.len());
                }
                for m in 0..u32::from(t.base.members) {
                    let member = rdef.sound_member(&t.base, m).ok_or(E_INVALIDARG)?;
                    add(&mut self.types, member.type_offset, member.offset)?;
                }
                // An interface is of its own type.
                self.types[next].sub_type = match sm5.sub_type {
                    0 => None,
                    own if own == at => Some(next),
                    other => Some(add(&mut self.types, other, 0)?),
                };
                if sm5.base_class != 0 {
                    self.types[next].base_class = Some(add(&mut self.types, sm5.base_class, 0)?);
                }
                if sm5.interface_count > 0 {
                    self.types[next].interfaces = Some(self.types.len());
                }
                for i in 0..sm5.interface_count {
                    add(&mut self.types, rdef.interface(&t, i).ok_or(E_INVALIDARG)?, 0)?;
                }
            }
            next += 1;
        }
        Ok(())
    }

    /// They are `reflection`'s: it is made, and the program does not know it yet.
    pub fn belong_to(&self, reflection: GuestPtr<ID3D11ShaderReflection>) {
        self.buffers.iter().for_each(|b| b.head.owner.store(reflection));
        self.variables.iter().for_each(|v| v.head.owner.store(reflection));
        self.types.iter().for_each(|t| t.head.owner.store(reflection));
    }

    /// Constant buffer `index`, or the one of nothing.
    pub fn buffer(&self, index: Option<u32>) -> GuestPtr<IBuffer> {
        given(index.and_then(|i| self.buffers.get(i as usize)))
    }

    /// Variable `index` of constant buffer `buffer`, or the one of nothing.
    pub fn variable(&self, place: Option<(u32, u32)>) -> GuestPtr<IVariable> {
        given(place.and_then(|(buffer, index)| {
            let first = self.buffers.get(buffer as usize)?.variables;
            self.variables.get(first + index as usize).filter(|v| v.buffer == buffer)
        }))
    }

    /// Type `index`, or the one of nothing.
    fn type_at(&self, index: Option<usize>) -> GuestPtr<IType> {
        given(index.and_then(|i| self.types.get(i)))
    }
}

// ------------------------------------------------------------ constant buffers

extern "system" fn buffer_desc(this: GuestPtr<IBuffer>, out: GuestPtr<D3d11ShaderBufferDesc>) -> u32 {
    let this = This::<Buffer>::of(this);
    let Some(owner) = this.head.owner() else { return E_FAIL };
    if out.is_null() {
        return E_FAIL;
    }
    let Some(rdef) = owner.rdef() else { return E_FAIL };
    let Some(b) = rdef.constant_buffer(this.index) else { return E_FAIL };
    out.write(D3d11ShaderBufferDesc {
        name: owner.name(rdef.chunk.string(b.name_offset)).arg(),
        kind: b.kind,
        variables: b.variable_count,
        size: b.size,
        flags: b.flags,
    });
    S_OK
}

extern "system" fn buffer_variable(this: GuestPtr<IBuffer>, index: u32) -> GuestPtr<IVariable> {
    let this = This::<Buffer>::of(this);
    match this.head.owner() {
        Some(owner) => owner.parts.variable(Some((this.index, index))),
        None => NO_VARIABLE.ptr(),
    }
}

extern "system" fn buffer_variable_named(this: GuestPtr<IBuffer>, name: GuestPtr<u8>) -> GuestPtr<IVariable> {
    let this = This::<Buffer>::of(this);
    let Some(owner) = this.head.owner().filter(|_| !name.is_null()) else { return NO_VARIABLE.ptr() };
    let wanted = text(name);
    let index = owner.rdef().and_then(|rdef| {
        let b = rdef.constant_buffer(this.index)?;
        (0..b.variable_count)
            .find(|&i| rdef.variable(&b, i).and_then(|v| rdef.chunk.text(v.base.name_offset)) == Some(wanted))
    });
    owner.parts.variable(index.map(|i| (this.index, i)))
}

// ------------------------------------------------------------ variables

extern "system" fn variable_desc(this: GuestPtr<IVariable>, out: GuestPtr<D3d11ShaderVariableDesc>) -> u32 {
    let this = This::<Variable>::of(this);
    let Some(owner) = this.head.owner() else { return E_FAIL };
    if out.is_null() {
        return E_FAIL;
    }
    let Some(rdef) = owner.rdef() else { return E_FAIL };
    let Some(v) = rdef.constant_buffer(this.buffer).and_then(|b| rdef.variable(&b, this.index)) else { return E_FAIL };
    let b = v.base;
    let default = (b.default_offset != 0 && (b.default_offset as usize) < rdef.chunk.data.len())
        .then(|| rdef.chunk.start + b.default_offset);
    // Before shader model 5 there are no texture or sampler fields: no
    // start (-1) and no size (inferred).
    let sm5 = if rdef.header.major >= 5 {
        v.sm5
    } else {
        RdefVariable5 { start_texture: NO_START, start_sampler: NO_START, ..RdefVariable5::default() }
    };
    out.write(D3d11ShaderVariableDesc {
        name: owner.name(rdef.chunk.string(b.name_offset)).arg(),
        start_offset: b.start_offset,
        size: b.size,
        flags: b.flags,
        pad0: Default::default(),
        default_value: owner.name(default).arg(),
        start_texture: sm5.start_texture,
        texture_size: sm5.texture_size,
        start_sampler: sm5.start_sampler,
        sampler_size: sm5.sampler_size,
    });
    S_OK
}

extern "system" fn variable_type(this: GuestPtr<IVariable>) -> GuestPtr<IType> {
    let this = This::<Variable>::of(this);
    match this.head.owner() {
        Some(owner) => owner.parts.type_at(this.of_type),
        None => NO_TYPE.ptr(),
    }
}

extern "system" fn variable_buffer(this: GuestPtr<IVariable>) -> GuestPtr<IBuffer> {
    let this = This::<Variable>::of(this);
    match this.head.owner() {
        Some(owner) => owner.parts.buffer(Some(this.buffer)),
        None => NO_BUFFER.ptr(),
    }
}

/// `GetInterfaceSlot`: the variable's place counts the slots, and each element of an array
/// has one; -1 for a variable that is no interface (native run D42).
extern "system" fn variable_interface_slot(this: GuestPtr<IVariable>, index: u32) -> u32 {
    let this = This::<Variable>::of(this);
    let slot = this.head.owner().and_then(|owner| {
        let rdef = owner.rdef()?;
        let v = rdef.constant_buffer(this.buffer).and_then(|b| rdef.variable(&b, this.index))?;
        let t = rdef.type_at(v.base.type_offset)?.base;
        let is_one = t.class == INTERFACE_POINTER && index < u32::from(t.elements.max(1));
        is_one.then(|| v.base.start_offset.wrapping_add(index))
    });
    slot.unwrap_or(u32::MAX)
}

// ------------------------------------------------------------ types

extern "system" fn type_desc(this: GuestPtr<IType>, out: GuestPtr<D3d11ShaderTypeDesc>) -> u32 {
    let this = This::<Type>::of(this);
    let Some(owner) = this.head.owner() else { return E_FAIL };
    if out.is_null() {
        return E_FAIL;
    }
    let Some(described) = owner.rdef().and_then(|rdef| rdef.type_at(this.at)) else { return E_FAIL };
    let t = described.base;
    out.write(D3d11ShaderTypeDesc {
        class: t.class.into(),
        kind: t.kind.into(),
        rows: t.rows.into(),
        columns: t.columns.into(),
        elements: t.elements.into(),
        members: t.members.into(),
        offset: this.offset,
        pad0: Default::default(),
        name: owner.name(described.name).arg(),
    });
    S_OK
}

impl Type {
    /// The type of the member that `which` picks, or the one of nothing.
    fn member(&self, which: impl FnOnce(&Rdef<'_>, &nt_types::abi::RdefType) -> Option<u32>) -> GuestPtr<IType> {
        let Some(owner) = self.head.owner() else { return NO_TYPE.ptr() };
        let index = owner.rdef().and_then(|rdef| {
            let t = rdef.type_at(self.at)?.base;
            which(&rdef, &t).filter(|&m| m < u32::from(t.members))
        });
        owner.parts.type_at(index.and_then(|m| Some(self.members? + m as usize)))
    }
}

extern "system" fn type_member(this: GuestPtr<IType>, index: u32) -> GuestPtr<IType> {
    This::<Type>::of(this).member(|_, _| Some(index))
}

extern "system" fn type_member_named(this: GuestPtr<IType>, name: GuestPtr<u8>) -> GuestPtr<IType> {
    if name.is_null() {
        return NO_TYPE.ptr();
    }
    let wanted = text(name);
    This::<Type>::of(this).member(|rdef, t| {
        (0..u32::from(t.members))
            .find(|&m| rdef.member(t, m).and_then(|m| rdef.chunk.text(m.name_offset)) == Some(wanted))
    })
}

extern "system" fn type_member_name(this: GuestPtr<IType>, index: u32) -> GuestPtr<u8> {
    let this = This::<Type>::of(this);
    let Some(owner) = this.head.owner() else { return GuestPtr::null() };
    owner.name(owner.rdef().and_then(|rdef| {
        let t = rdef.type_at(this.at)?.base;
        rdef.chunk.string(rdef.member(&t, index)?.name_offset)
    }))
}

/// `IsEqual`: the same type of the same reflection, S_OK; another, S_FALSE; E_FAIL when
/// asked of the type of nothing (native run D42). `IsOfType` is the same, for a class
/// derived from the other too.
extern "system" fn type_is_equal(this: GuestPtr<IType>, other: GuestPtr<IType>) -> u32 {
    if other.is_null() {
        return E_INVALIDARG;
    }
    let (a, b) = (This::<Type>::of(this), This::<Type>::of(other));
    let owner = a.head.owner.load();
    if owner.is_null() {
        return E_FAIL;
    }
    if owner == b.head.owner.load() && a.at == b.at { S_OK } else { S_FALSE }
}

impl Type {
    /// The type that this one names at `which`; NULL when it names none, and the type of
    /// nothing for that of nothing (native run D42).
    fn named(&self, which: impl FnOnce(&Type) -> Option<usize>) -> GuestPtr<IType> {
        match self.head.owner() {
            None => NO_TYPE.ptr(),
            Some(owner) => which(self).map_or(GuestPtr::null(), |i| owner.parts.type_at(Some(i))),
        }
    }
}

extern "system" fn type_sub(this: GuestPtr<IType>) -> GuestPtr<IType> {
    This::<Type>::of(this).named(|t| t.sub_type)
}

extern "system" fn type_base(this: GuestPtr<IType>) -> GuestPtr<IType> {
    This::<Type>::of(this).named(|t| t.base_class)
}

extern "system" fn type_interfaces(this: GuestPtr<IType>) -> u32 {
    let this = This::<Type>::of(this);
    this.head.owner().and_then(|owner| Some(owner.rdef()?.type_at(this.at)?.sm5.interface_count)).unwrap_or(0)
}

/// `GetInterfaceByIndex`: the type of nothing past the last.
extern "system" fn type_interface(this: GuestPtr<IType>, index: u32) -> GuestPtr<IType> {
    let n = type_interfaces(this);
    let this = This::<Type>::of(this);
    let Some(owner) = this.head.owner().filter(|_| index < n) else { return NO_TYPE.ptr() };
    owner.parts.type_at(this.interfaces.map(|first| first + index as usize))
}

/// `ImplementsInterface`: S_FALSE, for a class that does too, and E_FAIL when asked of the
/// type of nothing (native run D42).
extern "system" fn type_implements(this: GuestPtr<IType>, base: GuestPtr<IType>) -> u32 {
    match This::<Type>::of(this).head.owner() {
        _ if base.is_null() => E_INVALIDARG,
        None => E_FAIL,
        Some(_) => S_FALSE,
    }
}
