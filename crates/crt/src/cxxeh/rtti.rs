//! RTTI at run time (D772): `type_info`'s hash and ordering, and
//! `dynamic_cast` (`__RTDynamicCast`), over the x64 RTTI records the
//! compiler emits (`rttidata.h`, typed in [`crate::abi`]), image-relative
//! from each complete object locator's `pSelf`.
//!
//! - The hash is 64-bit FNV-1a over the decorated name after its leading
//!   `.`, then `h ^ (h >> 32)`; the ordering is `strcmp` of the same names,
//!   0 for the same record (inferred: Microsoft documents only that equal
//!   types hash and compare alike; m10_witcher_imports observes the hash).
//! - `dynamic_cast` finds the complete object through the locator's
//!   `offset` and `cdOffset`, then a base class of the target type in the
//!   class hierarchy's base class array. With single inheritance that is
//!   the first such base that is visible. With multiple or virtual
//!   inheritance the source must be a visible sub-object at its offset, and
//!   the target the first base of that type inside the source's own bases
//!   (an upcast), or else one that is neither invisible nor ambiguous (a
//!   down- or cross-cast). The rules for private bases inside other bases
//!   are not modelled (inferred, a partial status).
//!
//! 32-bit code's records ([`Arch::X86`], D1150) have the same fields with
//! absolute addresses for the RVAs, so a locator needs no `pSelf`, and 4-byte
//! pointers in objects and `type_info`s; its hash is 32-bit FNV-1a.

use nt_types::abi::BuffPtr;

use super::{Error, MAX_ENTRIES, MAX_NAME, Mem, Result, read_u8, read_u32, read_u64, read_value, throw, x86};
use crate::abi::{Pmd, RttiBaseClassDescriptor, RttiClassHierarchyDescriptor, RttiCompleteObjectLocator};

/// `CHD_MULTINH`, `CHD_VIRTINH`.
const CHD_MULTINH: u32 = 1;
const CHD_VIRTINH: u32 = 2;
/// `BCD_NOTVISIBLE`, `BCD_AMBIGUOUS`.
const BCD_NOTVISIBLE: u32 = 1;
const BCD_AMBIGUOUS: u32 = 2;
/// The x64 locator's signature (`COL_SIG_REV1`, image-relative).
const COL_SIG_REV1: u32 = 1;

/// Which compiler's records are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X64,
    X86,
}

impl Arch {
    /// The arch of this build's programs.
    pub const OWN: Arch = if cfg!(target_arch = "x86") { Arch::X86 } else { Arch::X64 };

    fn pointer_bytes(self) -> u64 {
        match self {
            Arch::X64 => 8,
            Arch::X86 => 4,
        }
    }

    fn read_ptr<M: Mem + ?Sized>(self, m: &M, addr: u64) -> Result<u64> {
        match self {
            Arch::X64 => read_u64(m, addr),
            Arch::X86 => Ok(read_u32(m, addr)?.into()),
        }
    }
}

/// The module whose records are read: what their addresses are relative to.
#[derive(Clone, Copy)]
struct Image {
    arch: Arch,
    /// 0 on x86, whose records hold addresses.
    base: u64,
}

impl Image {
    fn at(self, r: i32) -> u64 {
        match self.arch {
            Arch::X64 => self.base.wrapping_add(r as i64 as u64),
            Arch::X86 => u64::from(r as u32),
        }
    }

    fn same_type<M: Mem + ?Sized>(self, m: &M, a: u64, b: u64) -> Result<bool> {
        match self.arch {
            Arch::X64 => throw::same_type(m, a, b),
            Arch::X86 => x86::same_type(m, a as u32, b as u32),
        }
    }

    fn adjust<M: Mem + ?Sized>(self, m: &M, object: u64, pmd: Pmd) -> Result<u64> {
        match self.arch {
            Arch::X64 => throw::adjust(m, object, pmd),
            Arch::X86 => Ok(x86::adjust(m, object as u32, pmd)?.into()),
        }
    }
}

/// The decorated name of `__std_type_info_data` at `data` (after its
/// `_UndecoratedName` pointer), past the leading `.`.
fn decorated_name(arch: Arch, data: u64) -> BuffPtr<u8> {
    BuffPtr::<u8>::new(data).add(arch.pointer_bytes() as usize + 1)
}

/// `size_t __std_type_info_hash(const __std_type_info_data *data)`.
pub fn type_info_hash<M: Mem + ?Sized>(m: &M, arch: Arch, data: u64) -> Result<u64> {
    let name = decorated_name(arch, data);
    let (mut h, prime) = match arch {
        Arch::X64 => (14_695_981_039_346_656_037u64, 1_099_511_628_211),
        Arch::X86 => (2_166_136_261, 16_777_619),
    };
    for i in 0..MAX_NAME as usize {
        let c = read_u8(m, name.add(i).addr())?;
        if c == 0 {
            return Ok(h ^ (h >> 32));
        }
        h ^= u64::from(c);
        h = h.wrapping_mul(prime);
        if arch == Arch::X86 {
            h &= u64::from(u32::MAX);
        }
    }
    Err(Error::Table("type_info name too long"))
}

/// `int __std_type_info_compare(const __std_type_info_data *lhs, const
/// __std_type_info_data *rhs)`: the sign of `strcmp` of the names.
pub fn type_info_compare<M: Mem + ?Sized>(m: &M, arch: Arch, lhs: u64, rhs: u64) -> Result<i32> {
    if lhs == rhs {
        return Ok(0);
    }
    let (a, b) = (decorated_name(arch, lhs), decorated_name(arch, rhs));
    for i in 0..MAX_NAME as usize {
        let (x, y) = (read_u8(m, a.add(i).addr())?, read_u8(m, b.add(i).addr())?);
        if x != y {
            return Ok(if x < y { -1 } else { 1 });
        }
        if x == 0 {
            return Ok(0);
        }
    }
    Err(Error::Table("type_info name too long"))
}

/// `void *__AdjustPointer(void *this, const PMD &pmd)` (D1178): the
/// sub-object of `object` that the program's `PMD` at `pmd` places, for a
/// conversion to a base class: `mdisp` bytes on, and with `pdisp >= 0` also
/// by the vbtable's entry.
pub fn adjust_pointer<M: Mem + ?Sized>(m: &M, arch: Arch, object: u64, pmd: u64) -> Result<u64> {
    let pmd: Pmd = read_value(m, pmd)?;
    Image { arch, base: 0 }.adjust(m, object, pmd)
}

/// One base class: its type descriptor's address and its record.
#[derive(Clone, Copy)]
struct Base {
    type_desc: u64,
    contained: u32,
    pmd: Pmd,
    attributes: u32,
}

/// The `i`th base class of the array at `array`.
fn base_at<M: Mem + ?Sized>(m: &M, image: Image, array: u64, i: u32) -> Result<Base> {
    let entry: i32 = read_value(m, BuffPtr::<i32>::new(array).add(i as usize).addr())?;
    let bcd: RttiBaseClassDescriptor = read_value(m, image.at(entry))?;
    Ok(Base {
        type_desc: image.at(bcd.p_type_descriptor),
        contained: bcd.num_contained_bases,
        pmd: bcd.pmd,
        attributes: bcd.attributes,
    })
}

/// The complete object locator of the polymorphic object at `inptr` and
/// its image (on x64 from the locator's `pSelf`).
fn locator<M: Mem + ?Sized>(m: &M, arch: Arch, inptr: u64) -> Result<(RttiCompleteObjectLocator, Image)> {
    let vftable = arch.read_ptr(m, inptr)?;
    // The locator's address is the slot before the vftable's first.
    let col_at = arch.read_ptr(m, vftable.wrapping_sub(arch.pointer_bytes()))?;
    if arch == Arch::X86 {
        let words = BuffPtr::<u32>::new(col_at);
        let word = |i: usize| read_u32(m, words.add(i).addr());
        if word(0)? != 0 {
            return Err(Error::Table("x86 complete object locator signature"));
        }
        let col = RttiCompleteObjectLocator {
            signature: 0,
            offset: word(1)?,
            cd_offset: word(2)?,
            p_type_descriptor: word(3)? as i32,
            p_class_descriptor: word(4)? as i32,
            p_self: 0,
        };
        return Ok((col, Image { arch, base: 0 }));
    }
    let col: RttiCompleteObjectLocator = read_value(m, col_at)?;
    if col.signature != COL_SIG_REV1 {
        return Err(Error::Table("complete object locator signature"));
    }
    Ok((col, Image { arch, base: col_at.wrapping_sub(col.p_self as i64 as u64) }))
}

/// The address of the complete object of the polymorphic sub-object at
/// `inptr`, whose locator is `col`.
fn complete_object<M: Mem + ?Sized>(m: &M, inptr: u64, col: &RttiCompleteObjectLocator) -> Result<u64> {
    let mut complete = inptr.wrapping_sub(u64::from(col.offset));
    if col.cd_offset != 0 {
        let at = BuffPtr::<u8>::new(inptr).add(-i64::from(col.cd_offset) as usize).addr();
        let cd: i32 = read_value(m, at)?;
        complete = complete.wrapping_sub(cd as i64 as u64);
    }
    Ok(complete)
}

/// `dynamic_cast<void *>` of the polymorphic sub-object at `inptr`
/// (`__RTCastToVoid`, D1271): its complete object. `inptr` is not null.
pub fn cast_to_void<M: Mem + ?Sized>(m: &M, arch: Arch, inptr: u64) -> Result<u64> {
    complete_object(m, inptr, &locator(m, arch, inptr)?.0)
}

/// `typeid` of the polymorphic object at `inptr` (`__RTtypeid`, D907): the
/// type descriptor of its complete object, from its locator. `inptr` is
/// not null (the caller throws `std::bad_typeid` for null).
pub fn type_id<M: Mem + ?Sized>(m: &M, arch: Arch, inptr: u64) -> Result<u64> {
    let (col, image) = locator(m, arch, inptr)?;
    Ok(image.at(col.p_type_descriptor))
}

/// `dynamic_cast` of the polymorphic sub-object at `inptr` (whose vfptr is
/// `vf_delta` bytes into the source object), statically of type `src`, to
/// `target`: the target sub-object's address, or `None` when the cast
/// fails. `inptr` is not null (the caller answers null with null).
pub fn dynamic_cast<M: Mem + ?Sized>(
    m: &M,
    arch: Arch,
    inptr: u64,
    vf_delta: i32,
    src: u64,
    target: u64,
) -> Result<Option<u64>> {
    let (col, image) = locator(m, arch, inptr)?;
    let complete = complete_object(m, inptr, &col)?;
    let source = inptr.wrapping_sub(vf_delta as i64 as u64);
    let chd: RttiClassHierarchyDescriptor = read_value(m, image.at(col.p_class_descriptor))?;
    if chd.num_base_classes > MAX_ENTRIES {
        return Err(Error::Table("too many base classes"));
    }
    let (array, count) = (image.at(chd.p_base_class_array), chd.num_base_classes);
    let found = if chd.attributes & (CHD_MULTINH | CHD_VIRTINH) == 0 {
        single(m, image, array, count, target)?
    } else {
        multiple(m, image, array, count, complete, source, src, target)?
    };
    found.map(|b| image.adjust(m, complete, b.pmd)).transpose()
}

/// Single inheritance: the first visible base of the target type.
fn single<M: Mem + ?Sized>(m: &M, image: Image, array: u64, count: u32, target: u64) -> Result<Option<Base>> {
    for i in 0..count {
        let b = base_at(m, image, array, i)?;
        if b.attributes & BCD_NOTVISIBLE == 0 && image.same_type(m, b.type_desc, target)? {
            return Ok(Some(b));
        }
    }
    Ok(None)
}

/// Multiple or virtual inheritance (see the module documentation).
#[allow(clippy::too_many_arguments)]
fn multiple<M: Mem + ?Sized>(
    m: &M,
    image: Image,
    array: u64,
    count: u32,
    complete: u64,
    source: u64,
    src: u64,
    target: u64,
) -> Result<Option<Base>> {
    // The source sub-object: its type at its address.
    let mut from = None;
    for i in 0..count {
        let b = base_at(m, image, array, i)?;
        if image.same_type(m, b.type_desc, src)? && image.adjust(m, complete, b.pmd)? == source {
            from = Some((i, b));
            break;
        }
    }
    let Some((at, s)) = from else { return Ok(None) };
    // An upcast: a base of the target type among the source's own bases.
    for i in at..=at.saturating_add(s.contained).min(count - 1) {
        let b = base_at(m, image, array, i)?;
        if image.same_type(m, b.type_desc, target)? {
            return Ok((b.attributes & BCD_NOTVISIBLE == 0).then_some(b));
        }
    }
    // A down- or cross-cast needs a visible source and an unambiguous,
    // visible target.
    if s.attributes & BCD_NOTVISIBLE != 0 {
        return Ok(None);
    }
    for i in 0..count {
        let b = base_at(m, image, array, i)?;
        if image.same_type(m, b.type_desc, target)? {
            return Ok((b.attributes & (BCD_NOTVISIBLE | BCD_AMBIGUOUS) == 0).then_some(b));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use core::mem::size_of;
    use std::vec::Vec;

    const BASE: u64 = 0x1_4000_0000;

    /// A flat image at BASE.
    struct Img(Vec<u8>);

    impl Img {
        fn new() -> Self {
            Img(std::vec![0; 0x4000])
        }
        fn put(&mut self, at: u64, b: &[u8]) {
            let o = (at - BASE) as usize;
            self.0[o..o + b.len()].copy_from_slice(b);
        }
        fn u32(&mut self, at: u64, v: u32) {
            self.put(at, &v.to_le_bytes());
        }
        fn i32(&mut self, at: u64, v: i32) {
            self.put(at, &v.to_le_bytes());
        }
        fn u64(&mut self, at: u64, v: u64) {
            self.put(at, &v.to_le_bytes());
        }
        /// A TypeDescriptor named `name` at `at`.
        fn td(&mut self, at: u64, name: &str) {
            self.put(at + size_of::<crate::abi::TypeDescriptor>() as u64, name.as_bytes());
        }
        /// A base class descriptor at `at`.
        fn bcd(&mut self, at: u64, td: u64, contained: u32, mdisp: i32, attributes: u32) {
            self.i32(at, (td - BASE) as i32);
            self.u32(at + 4, contained);
            self.i32(at + 8, mdisp);
            self.i32(at + 12, -1);
            self.i32(at + 16, 0);
            self.u32(at + 20, attributes);
        }
        /// A locator at `col` for a sub-object at `offset` in its complete
        /// object, whose hierarchy is at `chd`; vftable at `vft`.
        fn col(&mut self, col: u64, offset: u32, chd: u64, vft: u64) {
            self.u32(col, COL_SIG_REV1);
            self.u32(col + 4, offset);
            let td = self.td_of_chd(chd);
            self.i32(col + 12, td);
            self.i32(col + 16, (chd - BASE) as i32);
            self.i32(col + 20, (col - BASE) as i32);
            self.u64(vft - 8, col);
        }
        /// The RVA of the type descriptor of `chd`'s first base (the
        /// class itself), as the compiler writes it in the locator.
        fn td_of_chd(&self, chd: u64) -> i32 {
            let mut b = [0u8; 4];
            self.read(chd + 12, &mut b);
            let array = BASE.wrapping_add(i32::from_le_bytes(b) as i64 as u64);
            self.read(array, &mut b);
            let bcd = BASE.wrapping_add(i32::from_le_bytes(b) as i64 as u64);
            self.read(bcd, &mut b);
            i32::from_le_bytes(b)
        }
        fn chd(&mut self, chd: u64, attributes: u32, bases: &[u64], array: u64) {
            self.u32(chd + 4, attributes);
            self.u32(chd + 8, bases.len() as u32);
            self.i32(chd + 12, (array - BASE) as i32);
            for (i, b) in bases.iter().enumerate() {
                self.i32(array + 4 * i as u64, (*b - BASE) as i32);
            }
        }
    }

    impl Mem for Img {
        fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
            let Some(o) = addr.checked_sub(BASE).map(|o| o as usize) else { return false };
            let Some(src) = self.0.get(o..o + buf.len()) else { return false };
            buf.copy_from_slice(src);
            true
        }
    }

    #[test]
    fn hash_and_compare_follow_the_decorated_names() {
        let mut m = Img::new();
        // type_info: vfptr, _UndecoratedName, then ".?AVA@@".
        m.put(BASE + 0x10, b".?AVA@@\0");
        m.put(BASE + 0x48, b".?AVB@@\0");
        let (a, b) = (BASE + 0x08, BASE + 0x40);
        let mut h: u64 = 14_695_981_039_346_656_037;
        for c in b"?AVA@@" {
            h = (h ^ u64::from(*c)).wrapping_mul(1_099_511_628_211);
        }
        assert_eq!(type_info_hash(&m, Arch::X64, a), Ok(h ^ (h >> 32)));
        assert_eq!(type_info_compare(&m, Arch::X64, a, b), Ok(-1));
        assert_eq!(type_info_compare(&m, Arch::X64, b, a), Ok(1));
        assert_eq!(type_info_compare(&m, Arch::X64, a, a), Ok(0));
        assert!(type_info_hash(&m, Arch::X64, 0x10).is_err());
    }

    /// A base at an offset, and a virtual one: the vbtable pointer is
    /// `pdisp` bytes into the object, and `vdisp` bytes into the table is the
    /// base's offset from that pointer.
    #[test]
    fn adjust_pointer_follows_the_programs_pmd() {
        let mut m = Img::new();
        let (object, pmd, vbtable) = (BASE + 0x3000, BASE + 0x100, BASE + 0x200);
        let mut set = |mdisp: i32, pdisp: i32, vdisp: i32| {
            m.i32(pmd, mdisp);
            m.i32(pmd + 4, pdisp);
            m.i32(pmd + 8, vdisp);
            m.u64(object + 8, vbtable);
            m.i32(vbtable + 4, 0x18);
            m.i32(vbtable + 8, -0x20);
            adjust_pointer(&m, Arch::X64, object, pmd)
        };
        assert_eq!(set(0, -1, 0), Ok(object));
        assert_eq!(set(0x10, -1, 4), Ok(object + 0x10), "no virtual base: vdisp is not read");
        assert_eq!(set(-8, -1, 0), Ok(object - 8));
        assert_eq!(set(0, 8, 4), Ok(object + 8 + 0x18));
        assert_eq!(set(4, 8, 8), Ok(object + 4 + 8 - 0x20));
        assert!(adjust_pointer(&m, Arch::X64, object, 0x10).is_err(), "a PMD outside memory");
        assert!(adjust_pointer(&m, Arch::X64, 0x10, pmd).is_err(), "a virtual base of an object outside it");
    }

    #[test]
    fn x86_adjust_pointer_reads_a_4_byte_vbtable_pointer() {
        /// The object at 0x40_0000: a vfptr, then the vbtable pointer, with
        /// other bytes after it that an 8-byte read would take in.
        struct Img32([u8; 0x40]);
        impl Mem for Img32 {
            fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
                let Some(o) = addr.checked_sub(0x40_0000).map(|o| o as usize) else { return false };
                let Some(src) = self.0.get(o..o + buf.len()) else { return false };
                buf.copy_from_slice(src);
                true
            }
        }
        let mut m = Img32([0; 0x40]);
        for (at, v) in [(4, 0x40_0020u32), (8, 0xFFFF_FFFF), (0x24, 0xC), (0x30, 0), (0x34, 4), (0x38, 4)] {
            m.0[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        assert_eq!(adjust_pointer(&m, Arch::X86, 0x40_0000, 0x40_0030), Ok(0x40_0000 + 4 + 0xC));
    }

    /// class Base { virtual ~Base(); }; class Derived : public Base {};
    /// struct Other { virtual ~Other(); }; an object of Derived at 0x3000.
    fn single_image() -> (Img, u64, u64, u64) {
        let mut m = Img::new();
        let (td_d, td_b, td_o) = (BASE + 0x100, BASE + 0x140, BASE + 0x180);
        m.td(td_d, ".?AVDerived@@");
        m.td(td_b, ".?AVBase@@");
        m.td(td_o, ".?AVOther@@");
        let (bcd_d, bcd_b) = (BASE + 0x200, BASE + 0x240);
        m.bcd(bcd_d, td_d, 1, 0, 0);
        m.bcd(bcd_b, td_b, 0, 0, 0);
        m.chd(BASE + 0x300, 0, &[bcd_d, bcd_b], BASE + 0x340);
        m.col(BASE + 0x400, 0, BASE + 0x300, BASE + 0x508);
        m.u64(BASE + 0x3000, BASE + 0x508);
        (m, td_d, td_b, td_o)
    }

    #[test]
    fn single_inheritance_downcasts_and_refuses_unrelated_types() {
        let (m, td_d, td_b, td_o) = single_image();
        let obj = BASE + 0x3000;
        assert_eq!(dynamic_cast(&m, Arch::X64, obj, 0, td_b, td_d), Ok(Some(obj)));
        assert_eq!(dynamic_cast(&m, Arch::X64, obj, 0, td_b, td_b), Ok(Some(obj)));
        assert_eq!(dynamic_cast(&m, Arch::X64, obj, 0, td_b, td_o), Ok(None));
        assert!(dynamic_cast(&m, Arch::X64, BASE + 0x3800, 0, td_b, td_d).is_err(), "no vftable");
    }

    #[test]
    fn type_id_is_the_complete_object_s_descriptor() {
        let (m, td_d, ..) = single_image();
        assert_eq!(type_id(&m, Arch::X64, BASE + 0x3000), Ok(td_d));
        assert!(type_id(&m, Arch::X64, BASE + 0x3800).is_err(), "no vftable");
    }

    /// struct A { virtual f(); }; struct B { virtual g(); };
    /// struct C : A, B {}; B at offset 8 of C at 0x3000.
    #[test]
    fn multiple_inheritance_cross_and_down_casts() {
        let mut m = Img::new();
        let (td_c, td_a, td_b, td_x) = (BASE + 0x100, BASE + 0x140, BASE + 0x180, BASE + 0x1C0);
        m.td(td_c, ".?AUC@@");
        m.td(td_a, ".?AUA@@");
        m.td(td_b, ".?AUB@@");
        m.td(td_x, ".?AUX@@");
        let (bcd_c, bcd_a, bcd_b) = (BASE + 0x200, BASE + 0x240, BASE + 0x280);
        m.bcd(bcd_c, td_c, 2, 0, 0);
        m.bcd(bcd_a, td_a, 0, 0, 0);
        m.bcd(bcd_b, td_b, 0, 8, 0);
        m.chd(BASE + 0x300, CHD_MULTINH, &[bcd_c, bcd_a, bcd_b], BASE + 0x340);
        // The A-in-C vftable at 0x508 (offset 0), the B-in-C one at 0x608.
        m.col(BASE + 0x400, 0, BASE + 0x300, BASE + 0x508);
        m.col(BASE + 0x480, 8, BASE + 0x300, BASE + 0x608);
        let c = BASE + 0x3000;
        m.u64(c, BASE + 0x508);
        m.u64(c + 8, BASE + 0x608);
        // From B (at c + 8): down to C, across to A.
        assert_eq!(dynamic_cast(&m, Arch::X64, c + 8, 0, td_b, td_c), Ok(Some(c)));
        assert_eq!(dynamic_cast(&m, Arch::X64, c + 8, 0, td_b, td_a), Ok(Some(c)));
        assert_eq!(dynamic_cast(&m, Arch::X64, c, 0, td_a, td_b), Ok(Some(c + 8)));
        assert_eq!(dynamic_cast(&m, Arch::X64, c + 8, 0, td_b, td_x), Ok(None));
        // `dynamic_cast<void *>` from either.
        assert_eq!([c, c + 8].map(|p| cast_to_void(&m, Arch::X64, p)), [Ok(c), Ok(c)]);
        assert!(cast_to_void(&m, Arch::X64, BASE + 0x3800).is_err(), "no vftable");
        // An ambiguous target fails.
        m.u32(bcd_a + 20, BCD_AMBIGUOUS);
        assert_eq!(dynamic_cast(&m, Arch::X64, c + 8, 0, td_b, td_a), Ok(None));
    }

    /// A 32-bit module's records for `struct A { virtual f(); }; struct B {
    /// virtual g(); }; struct C : A, B {};`, B at offset 4 of the C at
    /// 0x3000: addresses for the RVAs, no `pSelf`.
    #[test]
    fn x86_records_hold_addresses() {
        const AT: u32 = 0x40_0000;
        struct Img32(Vec<u8>);
        impl Mem for Img32 {
            fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
                let Some(o) = addr.checked_sub(AT.into()).map(|o| o as usize) else { return false };
                let Some(src) = self.0.get(o..o + buf.len()) else { return false };
                buf.copy_from_slice(src);
                true
            }
        }
        let mut m = Img32(std::vec![0; 0x4000]);
        let mut words = |at: u32, w: &[u32]| {
            for (i, v) in w.iter().enumerate() {
                let o = (at - AT) as usize + 4 * i;
                m.0[o..o + 4].copy_from_slice(&v.to_le_bytes());
            }
        };
        let (td_c, td_a, td_b) = (AT + 0x100, AT + 0x140, AT + 0x180);
        let (bcd_c, bcd_a, bcd_b) = (AT + 0x200, AT + 0x240, AT + 0x280);
        let (chd, col_a, col_b) = (AT + 0x300, AT + 0x400, AT + 0x440);
        for (at, td, contained, mdisp) in [(bcd_c, td_c, 2, 0), (bcd_a, td_a, 0, 0), (bcd_b, td_b, 0, 4)] {
            words(at, &[td, contained, mdisp, u32::MAX, 0, 0]);
        }
        words(chd, &[0, CHD_MULTINH, 3, AT + 0x340]);
        words(AT + 0x340, &[bcd_c, bcd_a, bcd_b]);
        words(col_a, &[0, 0, 0, td_c, chd]);
        words(col_b, &[0, 4, 0, td_c, chd]);
        words(AT + 0x504, &[col_a]);
        words(AT + 0x604, &[col_b]);
        words(AT + 0x3000, &[AT + 0x508, AT + 0x608]);
        for (td, name) in [(td_c, ".?AUC@@"), (td_a, ".?AUA@@"), (td_b, ".?AUB@@")] {
            let o = (td - AT) as usize + 8;
            m.0[o..o + name.len()].copy_from_slice(name.as_bytes());
        }
        let c = u64::from(AT) + 0x3000;
        let cast = |from: u64, src: u32, to: u32| dynamic_cast(&m, Arch::X86, from, 0, src.into(), to.into());
        assert_eq!(cast(c + 4, td_b, td_c), Ok(Some(c)));
        assert_eq!(cast(c + 4, td_b, td_a), Ok(Some(c)));
        assert_eq!(cast(c, td_a, td_b), Ok(Some(c + 4)));
        assert_eq!(type_id(&m, Arch::X86, c + 4), Ok(td_c.into()));
        assert_eq!(cast_to_void(&m, Arch::X86, c + 4), Ok(c));
        // `__std_type_info_data` starts at the undecorated name's pointer.
        let mut h = 2_166_136_261u32;
        for b in b"?AUC@@" {
            h = (h ^ u32::from(*b)).wrapping_mul(16_777_619);
        }
        let data = |td: u32| u64::from(td) + 4;
        assert_eq!(type_info_hash(&m, Arch::X86, data(td_c)), Ok(h.into()));
        assert_eq!(type_info_compare(&m, Arch::X86, data(td_a), data(td_b)), Ok(-1));
    }
}
