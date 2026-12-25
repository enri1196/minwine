//! The engine for 32-bit code (WoW64, D1150): the x86 compilers' frame
//! handling, whose tables have the x64 ones' shape with absolute addresses
//! in place of RVAs, and whose frame keeps its own state.
//!
//! A function with `try` blocks or objects to destroy pushes a registration
//! `{next, handler, state}` just below its saved EBP and, with a `try`,
//! keeps its ESP in the word below that. The state is what x64 reads from
//! the PC. A catch block and an unwind action are funclets that run on the
//! function's own EBP, so there is one frame however deep the catch blocks
//! nest; while a catch block runs, its state is inside the try block's catch
//! states, and the DLL has a registration of its own on the chain for it.
//!
//! So an exception out of a catch block is offered first to that
//! registration, for the try blocks written inside the catch block, and then
//! to the function's, for the ones around it ([`search`]).

use super::throw::{CatchObject, CatchableType, Pmd, Thrown, compatible, property};
use super::{Error, MAX_ENTRIES, MAX_NAME, Mem, Result, adjective, fh3, len, read_i32, read_u8, read_u32, read_value};
use crate::abi::{self, ThrowInfo, TryBlockMapEntry, UnwindMapEntry};

/// `NumberParameters` of a C++ exception on x86: no image base.
pub const CXX_PARAMETERS: u32 = 3;

/// Where a TypeDescriptor's name is: after its vtable pointer and its
/// undecorated-name pointer.
const NAME: u32 = 8;

/// A `HandlerType` of x86, which has no `dispFrame`.
const HANDLER: u64 = 16;

fn at(base: u32, offset: u64) -> u64 {
    u64::from(base) + offset
}

/// A decoded x86 `FuncInfo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuncInfo {
    pub max_state: i32,
    unwind_map: u32,
    pub try_count: u32,
    try_map: u32,
    eh_flags: u32,
}

/// One try block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TryBlock {
    pub low: i32,
    pub high: i32,
    pub catch_high: i32,
    handlers: u32,
    map: u32,
}

/// One catch handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Handler {
    adjectives: u32,
    /// 0 for `catch (...)`.
    type_descriptor: u32,
    /// The catch object's offset from EBP, 0 for none.
    catch_object: i32,
    funclet: u32,
}

impl FuncInfo {
    pub fn read<M: Mem + ?Sized>(m: &M, info: u32) -> Result<FuncInfo> {
        // `EHFlags` ends the third version's; the earlier ones are shorter.
        let magic = read_u32(m, at(info, 0))? & 0x1FFF_FFFF;
        if !(0x1993_0520..=0x1993_0522).contains(&magic) {
            return Err(Error::Table("x86 FuncInfo magic"));
        }
        let word = |i: u64| read_u32(m, at(info, 4 * i));
        let (max_state, try_count) = (word(1)? as i32, word(3)?);
        if !(0..MAX_ENTRIES as i32).contains(&max_state) || try_count > MAX_ENTRIES {
            return Err(Error::Table("x86 FuncInfo count"));
        }
        let eh_flags = if magic >= 0x1993_0522 { word(8)? } else { 0 };
        Ok(FuncInfo { max_state, unwind_map: word(2)?, try_count, try_map: word(4)?, eh_flags })
    }

    /// `catch (...)` does not catch structured exceptions.
    fn ehs(&self) -> bool {
        self.eh_flags & fh3::EH_FLAG_EHS != 0
    }

    /// Does a structured exception reach the function's `try` blocks, so that
    /// `_set_se_translator`'s function is called for it (D1271)?
    pub fn translates(&self) -> bool {
        self.try_count != 0 && !self.ehs()
    }

    fn noexcept(&self) -> bool {
        self.eh_flags & fh3::EH_FLAG_NOEXCEPT != 0
    }

    /// `state`'s `toState` and the action to run on the way there, 0 for
    /// none.
    pub fn unwind_entry<M: Mem + ?Sized>(&self, m: &M, state: i32) -> Result<(i32, u32)> {
        if !(0..self.max_state).contains(&state) {
            return Err(Error::Table("x86 unwind state out of range"));
        }
        let entry: UnwindMapEntry = read_value(m, at(self.unwind_map, state as u64 * len::<UnwindMapEntry>()))?;
        if !(-1..state).contains(&entry.to_state) {
            return Err(Error::Table("x86 toState"));
        }
        Ok((entry.to_state, entry.action))
    }

    pub fn try_block<M: Mem + ?Sized>(&self, m: &M, i: u32) -> Result<TryBlock> {
        if i >= self.try_count {
            return Err(Error::Table("x86 try index"));
        }
        let entry: TryBlockMapEntry = read_value(m, at(self.try_map, u64::from(i) * len::<TryBlockMapEntry>()))?;
        let (low, high, catch_high) = (entry.try_low, entry.try_high, entry.catch_high);
        if !(0 <= low && low <= high && high < catch_high && catch_high < self.max_state)
            || entry.n_catches > MAX_ENTRIES
        {
            return Err(Error::Table("x86 try block states"));
        }
        Ok(TryBlock { low, high, catch_high, handlers: entry.n_catches, map: entry.p_handler_array })
    }

    fn handler<M: Mem + ?Sized>(&self, m: &M, t: &TryBlock, j: u32) -> Result<Handler> {
        let word = |i: u64| read_u32(m, at(t.map, u64::from(j) * HANDLER + 4 * i));
        Ok(Handler {
            adjectives: word(0)?,
            type_descriptor: word(1)?,
            catch_object: word(2)? as i32,
            funclet: word(3)?,
        })
    }

    /// Is `t` for the registration searched: the one of the catch of try
    /// block `inside`, or the function's own? With the state in the catch
    /// states of a try block the catch is running, and the try blocks written
    /// in it belong to that catch's registration, the innermost.
    fn searched<M: Mem + ?Sized>(&self, m: &M, t: &TryBlock, state: i32, inside: Option<u32>) -> Result<bool> {
        let within = |c: &TryBlock| t.low > c.high && t.catch_high <= c.catch_high;
        let (outer, mut found) = match inside {
            Some(i) => (Some(self.try_block(m, i)?), false),
            None => (None, true),
        };
        for i in 0..self.try_count {
            let c = self.try_block(m, i)?;
            if !(c.high < state && state <= c.catch_high && within(&c)) {
                continue;
            }
            match outer {
                Some(o) if o == c => found = true,
                // A catch inside the one searched for: it has its own.
                Some(o) if c.low > o.high && c.catch_high <= o.catch_high => return Ok(false),
                Some(_) => {}
                None => return Ok(false),
            }
        }
        Ok(found)
    }
}

/// The object and ThrowInfo of a C++ exception record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thrown32 {
    pub object: u32,
    attributes: u32,
    /// The destructor, 0 if trivial.
    pub destructor: u32,
    array: u32,
    count: u32,
}

impl Thrown32 {
    pub fn read<M: Mem + ?Sized>(m: &M, object: u32, info: u32) -> Result<Thrown32> {
        let ti: ThrowInfo = read_value(m, at(info, 0))?;
        let attributes = ti.attributes;
        Thrown::check_attributes(attributes)?;
        let array = ti.p_catchable_type_array;
        let count = read_u32(m, at(array, 0))?;
        if !(1..=super::throw::MAX_TYPES).contains(&count) {
            return Err(Error::Table("CatchableTypeArray count"));
        }
        Ok(Thrown32 { object, attributes, destructor: ti.p_mfn_unwind, array, count })
    }

    /// Catchable type `i`, its addresses absolute.
    pub fn catchable<M: Mem + ?Sized>(&self, m: &M, i: u32) -> Result<CatchableType> {
        let address = at(read_u32(m, at(self.array, 4 + 4 * u64::from(i)))?, 0);
        let ct: abi::CatchableType = read_value(m, address)?;
        CatchableType::check_properties(ct.properties)?;
        Ok(CatchableType {
            address,
            properties: ct.properties,
            type_descriptor: ct.p_type.into(),
            pmd: ct.this_displacement,
            size: ct.size_or_offset,
            copy: ct.copy_function.into(),
        })
    }

    /// [`Thrown::is_a`].
    pub fn is_a<M: Mem + ?Sized>(&self, m: &M, td: u32) -> Result<bool> {
        for i in 0..self.count {
            if same_type(m, self.catchable(m, i)?.type_descriptor as u32, td)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The first catchable type `h` catches, in array order.
    fn find<M: Mem + ?Sized>(&self, m: &M, h: &Handler) -> Result<Option<CatchableType>> {
        for i in 0..self.count {
            let ct = self.catchable(m, i)?;
            if compatible(self.attributes, ct.properties, h.adjectives)
                && same_type(m, ct.type_descriptor as u32, h.type_descriptor)?
            {
                return Ok(Some(ct));
            }
        }
        Ok(None)
    }
}

/// [`super::throw::same_type`] of x86 TypeDescriptors.
pub(super) fn same_type<M: Mem + ?Sized>(m: &M, a: u32, b: u32) -> Result<bool> {
    if a == b {
        return Ok(true);
    }
    for i in 0..MAX_NAME {
        let (x, y) = (read_u8(m, at(a, u64::from(NAME) + i))?, read_u8(m, at(b, u64::from(NAME) + i))?);
        if x != y {
            return Ok(false);
        }
        if x == 0 {
            return Ok(true);
        }
    }
    Err(Error::Table("TypeDescriptor name too long"))
}

/// The `this` adjustment of `object` by `pmd`, as [`super::throw::adjust`]
/// with a 4-byte vbtable pointer.
pub fn adjust<M: Mem + ?Sized>(m: &M, object: u32, pmd: Pmd) -> Result<u32> {
    let mut p = object.wrapping_add_signed(pmd.mdisp);
    if pmd.pdisp >= 0 {
        let vbtable = read_u32(m, object.wrapping_add_signed(pmd.pdisp).into())?;
        let off = read_i32(m, vbtable.wrapping_add_signed(pmd.vdisp).into())?;
        p = p.wrapping_add_signed(pmd.pdisp).wrapping_add_signed(off);
    }
    Ok(p)
}

/// How the catch object is built, as [`super::throw::catch_object`]; a
/// pointer has 4 bytes.
fn catch_object<M: Mem + ?Sized>(m: &M, adjectives: u32, ct: &CatchableType, object: u32) -> Result<CatchObject> {
    if adjectives & adjective::REFERENCE != 0 {
        return Ok(CatchObject::Store(adjust(m, object, ct.pmd)?.into()));
    }
    if ct.properties & property::SIMPLE != 0 {
        if ct.size == 4 {
            let v = read_u32(m, object.into())?;
            return Ok(CatchObject::Store(if v == 0 { 0 } else { adjust(m, v, ct.pmd)?.into() }));
        }
        return Ok(CatchObject::Copy { src: object.into(), len: ct.size.into() });
    }
    let src = adjust(m, object, ct.pmd)?.into();
    if ct.copy == 0 {
        return Ok(CatchObject::Copy { src, len: ct.size.into() });
    }
    Ok(CatchObject::Construct { copy: ct.copy, src, virtual_base: ct.properties & property::VIRTUAL_BASE != 0 })
}

/// A match: how to run the catch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catch {
    /// The try block, whose catch's registration searches with it as
    /// `inside`.
    pub try_index: u32,
    /// The function's state to unwind to: the try block's own first one.
    pub low: i32,
    /// The function's state while the catch runs.
    pub state: i32,
    pub funclet: u32,
    /// Where the catch object goes, as an offset from EBP, and how it is
    /// built.
    pub object: Option<(i32, CatchObject)>,
}

/// What the search found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    ContinueSearch,
    Catch(Catch),
    /// A C++ exception would leave a noexcept function.
    Terminate,
}

/// The search of one registration, the function's or (`inside`) the one of
/// the running catch of try block `inside`: the first handler, in map order,
/// of a try block that covers `state` and is this registration's to search.
/// `thrown` is `None` for an exception that is not a C++ one, which only a
/// `catch (...)` without `/EHs` catches.
pub fn search<M: Mem + ?Sized>(
    m: &M,
    f: &FuncInfo,
    state: i32,
    inside: Option<u32>,
    thrown: Option<&Thrown32>,
) -> Result<Search> {
    for i in 0..f.try_count {
        let t = f.try_block(m, i)?;
        if !(t.low <= state && state <= t.high) || !f.searched(m, &t, state, inside)? {
            continue;
        }
        for j in 0..t.handlers {
            let h = f.handler(m, &t, j)?;
            let all = h.type_descriptor == 0 || h.adjectives & adjective::ELLIPSIS != 0;
            let object = match thrown {
                Some(e) if !all => {
                    let Some(ct) = e.find(m, &h)? else { continue };
                    if h.catch_object == 0 {
                        None
                    } else {
                        Some((h.catch_object, catch_object(m, h.adjectives, &ct, e.object)?))
                    }
                }
                Some(_) => None,
                None if all && !f.ehs() => None,
                None => continue,
            };
            return Ok(Search::Catch(Catch {
                try_index: i,
                low: t.low,
                state: t.high + 1,
                funclet: h.funclet,
                object,
            }));
        }
    }
    // The function's own registration comes after its catches'.
    if inside.is_none() && f.noexcept() && thrown.is_some() {
        return Ok(Search::Terminate);
    }
    Ok(Search::ContinueSearch)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;
    use std::vec::Vec;

    const BASE: u32 = 0x40_0000;

    struct Mock(Vec<u8>);

    impl Mock {
        fn put(&mut self, at: u32, words: &[i64]) {
            for (i, w) in words.iter().enumerate() {
                let o = (at - BASE) as usize + 4 * i;
                self.0[o..o + 4].copy_from_slice(&w.to_le_bytes()[..4]);
            }
        }
        fn name(&mut self, at: u32, name: &[u8]) {
            let o = (at - BASE + NAME) as usize;
            self.0[o..o + name.len()].copy_from_slice(name);
        }
    }

    impl Mem for Mock {
        fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
            let Some(o) = addr.checked_sub(BASE.into()).map(|o| o as usize) else { return false };
            let Some(b) = o.checked_add(buf.len()).and_then(|e| self.0.get(o..e)) else { return false };
            buf.copy_from_slice(b);
            true
        }
    }

    const INFO: u32 = BASE + 0x100;
    const TRIES: u32 = BASE + 0x300;
    /// Type descriptors: `Derived` and `Base` of the thrown object, and the
    /// catching module's own `Base`.
    const DERIVED: u32 = BASE + 0x800;
    const PARENT: u32 = BASE + 0x820;
    const PARENT2: u32 = BASE + 0x840;
    const THROW: u32 = BASE + 0x900;
    const OBJECT: u32 = BASE + 0xA00;

    /// ```text
    /// state 0: an object (action 0x401000)
    /// try { state 1 } catch (Base &) { state 2, try { state 3 } catch (...) { state 4 } }
    /// ```
    fn mock(eh_flags: i64) -> Mock {
        let mut m = Mock(vec![0; 0x1000]);
        m.put(INFO, &[0x1993_0522, 5, 0x40_0200, 2, TRIES.into(), 0, 0, 0, eh_flags]);
        m.put(BASE + 0x200, &[-1, 0x40_1000, 0, 0, 0, 0, 2, 0, 2, 0]);
        m.put(TRIES, &[3, 3, 4, 1, 0x40_0400, 1, 1, 4, 1, 0x40_0420]);
        m.put(BASE + 0x400, &[0x40, 0, 0, 0x40_2000]);
        m.put(BASE + 0x420, &[8, PARENT2.into(), -20, 0x40_2100]);
        m.name(DERIVED, b".?AUDerived@@\0");
        m.name(PARENT, b".?AUBase@@\0");
        m.name(PARENT2, b".?AUBase@@\0");
        m.put(THROW, &[0, 0x40_3000, 0, 0x40_0920]);
        m.put(BASE + 0x920, &[2, 0x40_0940, 0x40_0960]);
        m.put(BASE + 0x940, &[0, DERIVED.into(), 0, -1, 0, 12, 0x40_3100]);
        m.put(BASE + 0x960, &[0, PARENT.into(), 4, -1, 0, 8, 0]);
        m
    }

    #[test]
    fn a_catch_of_the_base_class() {
        let m = mock(0);
        let f = FuncInfo::read(&m, INFO).unwrap();
        let thrown = Thrown32::read(&m, OBJECT, THROW).unwrap();
        assert_eq!((thrown.object, thrown.destructor), (OBJECT, 0x40_3000));
        assert_eq!([DERIVED, PARENT2, OBJECT].map(|td| thrown.is_a(&m, td)), [Ok(true), Ok(true), Ok(false)]);
        assert!(f.translates());
        let found = search(&m, &f, 1, None, Some(&thrown)).unwrap();
        let object = Some((-20, CatchObject::Store(u64::from(OBJECT) + 4)));
        assert_eq!(found, Search::Catch(Catch { try_index: 1, low: 1, state: 2, funclet: 0x40_2100, object }));
        // Outside the try block, and a structured exception: a typed catch
        // does not take it.
        assert_eq!(search(&m, &f, 0, None, Some(&thrown)), Ok(Search::ContinueSearch));
        assert_eq!(search(&m, &f, 1, None, None), Ok(Search::ContinueSearch));
        assert_eq!(f.unwind_entry(&m, 0), Ok((-1, 0x40_1000)));
        assert_eq!(f.unwind_entry(&m, 3), Ok((2, 0)));
        assert!(f.unwind_entry(&m, 5).is_err());
    }

    #[test]
    fn a_try_block_in_a_catch_belongs_to_the_catchs_registration() {
        let m = mock(0);
        let f = FuncInfo::read(&m, INFO).unwrap();
        let thrown = Thrown32::read(&m, OBJECT, THROW).unwrap();
        let inner = Search::Catch(Catch { try_index: 0, low: 3, state: 4, funclet: 0x40_2000, object: None });
        assert_eq!(search(&m, &f, 3, Some(1), Some(&thrown)), Ok(inner));
        // The function's own registration passes it by.
        assert_eq!(search(&m, &f, 3, None, Some(&thrown)), Ok(Search::ContinueSearch));
        // `catch (...)` takes a structured exception, but not under /EHs.
        assert_eq!(search(&m, &f, 3, Some(1), None), Ok(inner));
        let m = mock(fh3::EH_FLAG_EHS.into());
        let f = FuncInfo::read(&m, INFO).unwrap();
        assert!(!f.translates());
        assert_eq!(search(&m, &f, 3, Some(1), None), Ok(Search::ContinueSearch));
    }

    #[test]
    fn noexcept_ends_at_the_functions_own_registration() {
        let m = mock(fh3::EH_FLAG_NOEXCEPT.into());
        let f = FuncInfo::read(&m, INFO).unwrap();
        let thrown = Thrown32::read(&m, OBJECT, THROW).unwrap();
        assert_eq!(search(&m, &f, 0, None, Some(&thrown)), Ok(Search::Terminate));
        assert_eq!(search(&m, &f, 2, Some(1), Some(&thrown)), Ok(Search::ContinueSearch));
        assert_eq!(search(&m, &f, 0, None, None), Ok(Search::ContinueSearch));
    }

    #[test]
    fn a_virtual_base_has_a_4_byte_vbtable_pointer() {
        let mut m = mock(0);
        m.put(OBJECT + 8, &[i64::from(BASE) + 0xB00]);
        m.put(BASE + 0xB00, &[0, 24]);
        assert_eq!(adjust(&m, OBJECT, Pmd { mdisp: 2, pdisp: 8, vdisp: 4 }), Ok(OBJECT + 2 + 8 + 24));
        assert_eq!(adjust(&m, OBJECT, Pmd { mdisp: 16, pdisp: -1, vdisp: 0 }), Ok(OBJECT + 16));
    }

    #[test]
    fn bad_tables_are_errors() {
        let refused = |at: u32, words: &[i64]| {
            let mut m = mock(0);
            m.put(at, words);
            let f = FuncInfo::read(&m, INFO)?;
            let thrown = Thrown32::read(&m, OBJECT, THROW)?;
            search(&m, &f, 3, None, Some(&thrown))
        };
        assert!(refused(INFO, &[0x1993_0523]).is_err(), "magic");
        assert!(refused(INFO + 4, &[-1]).is_err(), "states");
        assert!(refused(INFO + 12, &[0x7FFF_FFFF]).is_err(), "try blocks");
        assert!(refused(INFO + 16, &[0xFFFF_FFF0]).is_err(), "the try map's address");
        assert!(refused(TRIES, &[3, 2]).is_err(), "a try block's states");
        assert!(refused(THROW + 12, &[0]).is_err(), "no catchable types");
        assert!(refused(BASE + 0x920, &[0]).is_err(), "their count");
        // The older FuncInfo has no flags, whatever follows it.
        let mut m = mock(fh3::EH_FLAG_NOEXCEPT.into());
        m.put(INFO, &[0x1993_0520]);
        let f = FuncInfo::read(&m, INFO).unwrap();
        assert!(!f.noexcept() && !f.ehs());
    }
}
