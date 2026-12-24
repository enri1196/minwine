//! The ThrowInfo graph (D165), catch matching and the PMD adjustment. The
//! graph's RVAs are relative to the throwing image (exception parameter 3).
//! Its tables are `crate::abi`'s structs, each read whole once its bytes are
//! checked to lie in the image (D688 rule 12).

use core::mem::{offset_of, size_of};

use super::{Error, Handler, Image, MAX_NAME, Mem, Result, adjective, len, read_i32, read_u8, read_u64, read_value};
use crate::abi::{self, CatchableTypeArray, ThrowInfo, TypeDescriptor};
use nt_types::abi::BuffPtr;

/// `ThrowInfo.attributes`.
pub mod attribute {
    pub const CONST: u32 = 0x01;
    pub const VOLATILE: u32 = 0x02;
    pub const UNALIGNED: u32 = 0x04;
    pub const PURE: u32 = 0x08;
    pub const WINRT: u32 = 0x10;
}

/// `CatchableType.properties`.
pub mod property {
    pub const SIMPLE: u32 = 0x01;
    pub const BY_REFERENCE_ONLY: u32 = 0x02;
    pub const VIRTUAL_BASE: u32 = 0x04;
    pub const WINRT: u32 = 0x08;
    pub const BAD_ALLOC: u32 = 0x10;
}

/// Most catchable types a ThrowInfo may list.
pub const MAX_TYPES: u32 = 4096;

/// A thrown C++ object and its ThrowInfo, checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thrown {
    pub object: u64,
    pub info: u64,
    pub image: Image,
    pub attributes: u32,
    /// `pmfnUnwind`: the destructor, 0 if trivial.
    pub destructor: u64,
    array: u64,
    pub count: u32,
}

/// A `PMD`: `{mdisp, pdisp, vdisp}` ([`crate::abi::Pmd`]).
pub use crate::abi::Pmd;

/// One CatchableType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatchableType {
    pub address: u64,
    pub properties: u32,
    pub type_descriptor: u64,
    pub pmd: Pmd,
    pub size: u32,
    /// The copy constructor, 0 if none.
    pub copy: u64,
}

impl Thrown {
    /// The object and ThrowInfo of a C++ exception record, with the base
    /// of the image holding the ThrowInfo.
    pub fn read<M: Mem + ?Sized>(m: &M, object: u64, info: u64, image_base: u64) -> Result<Thrown> {
        let image = Image::from_headers(m, image_base)?;
        if info < image.base || info - image.base > u32::MAX as u64 {
            return Err(Error::Table("ThrowInfo outside its image"));
        }
        let at = image.at((info - image.base) as u32, len::<ThrowInfo>())?;
        let ti: ThrowInfo = read_value(m, at)?;
        let attributes = ti.attributes;
        Thrown::check_attributes(attributes)?;
        let destructor = match ti.p_mfn_unwind {
            0 => 0,
            r => image.code(m, r)?,
        };
        let array = image.at(ti.p_catchable_type_array, len::<i32>())?;
        let count = read_i32(m, array + offset_of!(CatchableTypeArray, n_catchable_types) as u64)?;
        if count < 1 || count as u32 > MAX_TYPES {
            return Err(Error::Table("CatchableTypeArray count"));
        }
        let types = offset_of!(CatchableTypeArray, array_of_catchable_types) as u64;
        image.at((array - image.base) as u32, types + count as u64 * len::<u32>())?;
        Ok(Thrown { object, info, image, attributes, destructor, array, count: count as u32 })
    }

    /// Refuse the attributes D165 does not support.
    pub(super) fn check_attributes(attributes: u32) -> Result<()> {
        if attributes & (attribute::PURE | attribute::WINRT) != 0 || attributes & !0x1F != 0 {
            return Err(Error::Table("ThrowInfo attributes (pure, WinRT or unknown)"));
        }
        Ok(())
    }

    pub fn catchable<M: Mem + ?Sized>(&self, m: &M, i: u32) -> Result<CatchableType> {
        if i >= self.count {
            return Err(Error::Table("catchable type index"));
        }
        let types = self.array + offset_of!(CatchableTypeArray, array_of_catchable_types) as u64;
        let rva: u32 = read_value(m, types + i as u64 * len::<u32>())?;
        let at = self.image.at(rva, len::<abi::CatchableType>())?;
        let ct: abi::CatchableType = read_value(m, at)?;
        let properties = ct.properties;
        CatchableType::check_properties(properties)?;
        let type_descriptor = self.image.at(ct.p_type, len::<TypeDescriptor>())?;
        let pmd = ct.this_displacement;
        let size = ct.size_or_offset;
        let copy = match ct.copy_function {
            0 => 0,
            r => self.image.code(m, r)?,
        };
        Ok(CatchableType { address: at, properties, type_descriptor, pmd, size, copy })
    }

    /// Is the type at `td` among the types it can be caught as, whatever the
    /// qualifiers (`_is_exception_typeof`, D1161)?
    pub fn is_a<M: Mem + ?Sized>(&self, m: &M, td: u64) -> Result<bool> {
        for i in 0..self.count {
            if same_type(m, self.catchable(m, i)?.type_descriptor, td)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The first catchable type `h` catches, in array order (D165), or
    /// `None`. `h` must not be a `catch (...)`.
    pub fn find<M: Mem + ?Sized>(&self, m: &M, h: &Handler) -> Result<Option<CatchableType>> {
        for i in 0..self.count {
            let ct = self.catchable(m, i)?;
            if same_type(m, ct.type_descriptor, h.type_descriptor)?
                && compatible(self.attributes, ct.properties, h.adjectives)
            {
                return Ok(Some(ct));
            }
        }
        Ok(None)
    }
}

impl CatchableType {
    /// Refuse the properties D165 does not support.
    pub(super) fn check_properties(properties: u32) -> Result<()> {
        if properties & property::WINRT != 0 || properties & !0x1F != 0 {
            return Err(Error::Table("CatchableType properties"));
        }
        Ok(())
    }
}

/// May a handler with `adjectives` catch a type with `properties` of an
/// object thrown with `attributes`? One caught by reference only needs a
/// reference, and the handler needs every qualifier of the thrown object.
pub(super) fn compatible(attributes: u32, properties: u32, adjectives: u32) -> bool {
    if properties & property::BY_REFERENCE_ONLY != 0 && adjectives & adjective::REFERENCE == 0 {
        return false;
    }
    let quals = [
        (attribute::CONST, adjective::CONST),
        (attribute::VOLATILE, adjective::VOLATILE),
        (attribute::UNALIGNED, adjective::UNALIGNED),
    ];
    quals.iter().all(|&(a, q)| attributes & a == 0 || adjectives & q != 0)
}

/// Two TypeDescriptors are the same type if they are the same address or
/// their decorated names (after the [`TypeDescriptor`] head) are equal.
pub fn same_type<M: Mem + ?Sized>(m: &M, a: u64, b: u64) -> Result<bool> {
    if a == b {
        return Ok(true);
    }
    let name = size_of::<TypeDescriptor>() as u64;
    let (a, b) = (BuffPtr::<u8>::new(a + name), BuffPtr::<u8>::new(b + name));
    for i in 0..MAX_NAME as usize {
        let (x, y) = (read_u8(m, a.add(i).addr())?, read_u8(m, b.add(i).addr())?);
        if x != y {
            return Ok(false);
        }
        if x == 0 {
            return Ok(true);
        }
    }
    Err(Error::Table("TypeDescriptor name too long"))
}

/// The MS ABI's `this` adjustment of `object` by `pmd`: `p = o + mdisp`,
/// and with `pdisp >= 0`, `p += pdisp + *(i32 *)(*(u64 *)(o + pdisp) + vdisp)`.
pub fn adjust<M: Mem + ?Sized>(m: &M, object: u64, pmd: Pmd) -> Result<u64> {
    let mut p = object.wrapping_add(pmd.mdisp as i64 as u64);
    if pmd.pdisp >= 0 {
        // The program's object and its vbtable, at byte displacements.
        let vbptr = BuffPtr::<u8>::new(object).add(pmd.pdisp as usize);
        let vbtable = read_u64(m, vbptr.addr())?;
        let off = read_i32(m, BuffPtr::<u8>::new(vbtable).add(pmd.vdisp as i64 as usize).addr())?;
        p = p.wrapping_add(pmd.pdisp as u64).wrapping_add(off as i64 as u64);
    }
    Ok(p)
}

/// How the catch object is built (D165), once the frames in between are
/// unwound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatchObject {
    /// No catch object (`catch (...)`, an unnamed handler, or a structured
    /// exception).
    None,
    /// Store this u64 at the slot: a reference, or a thrown pointer adjusted
    /// as a value.
    Store(u64),
    /// Copy `len` bytes from `src`.
    Copy { src: u64, len: u64 },
    /// Call `copy(slot, src)`, with R8 = 1 when the type has a virtual base.
    Construct { copy: u64, src: u64, virtual_base: bool },
}

/// The catch object for handler adjectives `adjectives`, the matched
/// catchable type `ct` and the thrown object at `object`. `pointee` reads
/// the memory a thrown pointer points to (the program's own pointer).
pub fn catch_object<M: Mem + ?Sized, P: Mem + ?Sized>(
    m: &M,
    pointee: &P,
    adjectives: u32,
    ct: &CatchableType,
    object: u64,
) -> Result<CatchObject> {
    if adjectives & adjective::REFERENCE != 0 {
        return Ok(CatchObject::Store(adjust(m, object, ct.pmd)?));
    }
    if ct.properties & property::SIMPLE != 0 {
        if ct.size == 8 {
            // A pointer (or another 8-byte scalar, whose PMD is the
            // identity): the value is adjusted, and null stays null.
            let v = read_u64(m, object)?;
            return Ok(CatchObject::Store(if v == 0 { 0 } else { adjust(pointee, v, ct.pmd)? }));
        }
        return Ok(CatchObject::Copy { src: object, len: ct.size as u64 });
    }
    let src = adjust(m, object, ct.pmd)?;
    if ct.copy == 0 {
        return Ok(CatchObject::Copy { src, len: ct.size as u64 });
    }
    Ok(CatchObject::Construct { copy: ct.copy, src, virtual_base: ct.properties & property::VIRTUAL_BASE != 0 })
}
