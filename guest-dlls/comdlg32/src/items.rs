//! The shell items and item arrays that a COM file dialog hands out for the
//! user's choice (D753 §4). The items are comdlg32's own `IShellItem`s of a
//! path, which a save's new file needs: it does not exist yet, and shell32's
//! items are of what exists (D753 §5).

use core::cell::Cell;

use commdlg::{eq_fold, fold, name};
use nt_types::Ptr;
use nt_types::abi::{Guid, IEnumShellItemsVtbl, IShellItemArrayVtbl, IShellItemVtbl, IUnknownVtbl};

use crate::com::{E_INVALIDARG, E_NOTIMPL, E_UNEXPECTED, IID_IENUMSHELLITEMS, IID_ISHELLITEM, IID_ISHELLITEMARRAY};
use crate::file::{self, List};
use crate::imports::CoTaskBlock;
use crate::object::{
    E_OUTOFMEMORY, E_POINTER, Held, Hr, IEnumShellItems, IPropertyStore, IShellItem, IShellItemArray, IUnknown, Live,
    ObjectRef, Objects, S_FALSE, S_OK, Served, Vtable, cleared, given, hr, method_table,
};
use crate::ptr::GuestPtr;
use crate::text::{self, W};

const MK_E_NOOBJECT: u32 = 0x8004_01E5;

// SIGDN_* and SFGAO_*.
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
const SIGDN_DESKTOPABSOLUTEPARSING: u32 = 0x8002_8000;
const SIGDN_DESKTOPABSOLUTEEDITING: u32 = 0x8004_C000;
const SIGDN_URL: u32 = 0x8006_8000;
const SFGAO_FILESYSTEM: u32 = 0x4000_0000;
const SFGAO_FOLDER: u32 = 0x2000_0000;
const SFGAO_FILESYSANCESTOR: u32 = 0x1000_0000;
const SFGAO_READONLY: u32 = 0x0004_0000;

/// A string for the program, in COM task memory.
pub fn give_string(out: GuestPtr<GuestPtr<u16>>, s: &[u16]) -> Hr {
    let out = cleared(out)?;
    let b = CoTaskBlock::from_units(s.iter().copied()).ok_or(E_OUTOFMEMORY)?;
    out.write(GuestPtr::new(b.into_raw()));
    Ok(S_OK)
}

/// The file-system path of the program's (or shell32's, or our) item.
pub fn item_path(item: GuestPtr<IShellItem>) -> Option<W> {
    if item.is_null() {
        return None;
    }
    let mut p = GuestPtr::<u16>::null();
    if item.get_display_name(SIGDN_FILESYSPATH, GuestPtr::of(&mut p)) != S_OK || p.is_null() {
        return None;
    }
    let w = text::read(p);
    drop(CoTaskBlock::from_raw(p.addr()));
    Some(w)
}

/// comdlg32's own `IShellItem` of a path (which may not exist yet: a
/// save's new file).
pub struct PathItem(W);

static ITEMS: Objects<PathItem, 1024> = Objects::new();

impl PathItem {
    /// A new item of `path`.
    pub fn new(path: &[u16]) -> Result<Held<PathItem>, u32> {
        Held::new(PathItem(text::of(path)))
    }

    /// The `SFGAO_*` attributes of what is at the path.
    fn attributes(&self) -> u32 {
        match file::attributes(&self.0) {
            u32::MAX => SFGAO_FILESYSTEM,
            a if a & 0x10 != 0 => SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_FILESYSANCESTOR,
            a if a & file::FILE_ATTRIBUTE_READONLY != 0 => SFGAO_FILESYSTEM | SFGAO_READONLY,
            _ => SFGAO_FILESYSTEM,
        }
    }
}

impl Served for PathItem {
    type Interface = IShellItem;
    const IID: Guid = IID_ISHELLITEM;

    fn vtable() -> Ptr {
        static VTBL: Vtable<IShellItemVtbl> = Vtable::new();
        let made = VTBL.get(|| {
            method_table!(IShellItemVtbl, IShellItem => ObjectRef<PathItem> {
                bind_to_handler(
                    bc: GuestPtr<IUnknown>,
                    handler: GuestPtr<Guid>,
                    iid: GuestPtr<Guid>,
                    out: GuestPtr<GuestPtr<IUnknown>>
                );
                get_parent(out: GuestPtr<GuestPtr<IShellItem>>);
                get_display_name(form: u32, out: GuestPtr<GuestPtr<u16>>);
                get_attributes(mask: u32, out: GuestPtr<u32>);
                compare(other: GuestPtr<IShellItem>, hint: u32, out: GuestPtr<i32>);
            })
        });
        made.arg()
    }

    fn live() -> &'static impl Live<PathItem> {
        &ITEMS
    }
}

impl ObjectRef<PathItem> {
    fn bind_to_handler(
        self,
        _bc: GuestPtr<IUnknown>,
        _handler: GuestPtr<Guid>,
        _iid: GuestPtr<Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> Hr {
        let _ = cleared(out);
        Err(MK_E_NOOBJECT)
    }

    fn get_parent(self, out: GuestPtr<GuestPtr<IShellItem>>) -> Hr {
        let out = cleared(out)?;
        let p = &self.value()?.0;
        if p.len() <= name::root_len(p) {
            return Err(MK_E_NOOBJECT);
        }
        PathItem::new(name::parent(p))?.give(out)
    }

    /// The path for the absolute forms, `file:///` for the URL, the last
    /// component for the others (as shell32's items, D348).
    fn get_display_name(self, form: u32, out: GuestPtr<GuestPtr<u16>>) -> Hr {
        let out = cleared(out)?;
        let p = &self.value()?.0;
        match form {
            SIGDN_FILESYSPATH | SIGDN_DESKTOPABSOLUTEPARSING | SIGDN_DESKTOPABSOLUTEEDITING => give_string(out, p),
            SIGDN_URL => {
                let mut u = text::lit("file:///");
                u.extend(p.iter().map(|&c| if c == u16::from(b'\\') { u16::from(b'/') } else { c }));
                give_string(out, &u)
            }
            _ => {
                let n = name::file_name(p);
                give_string(out, if n.is_empty() { p } else { n })
            }
        }
    }

    fn get_attributes(self, mask: u32, out: GuestPtr<u32>) -> Hr {
        let out = given(out)?;
        let has = self.value()?.attributes() & mask;
        out.write(has);
        Ok(if has == mask { S_OK } else { S_FALSE })
    }

    fn compare(self, other: GuestPtr<IShellItem>, _hint: u32, out: GuestPtr<i32>) -> Hr {
        let out = given(out)?;
        let a = &self.value()?.0;
        let b = item_path(other).ok_or(E_INVALIDARG)?;
        let order = if eq_fold(a, &b) {
            0
        } else if a.iter().map(|&c| fold(c)).lt(b.iter().map(|&c| fold(c))) {
            -1
        } else {
            1
        };
        out.write(order);
        Ok(if order == 0 { S_OK } else { S_FALSE })
    }
}

// ------------------------------------------------------------ item arrays

/// comdlg32's `IShellItemArray` of paths.
pub struct Array(List<W>);

static ARRAYS: Objects<Array, 64> = Objects::new();

impl Array {
    pub fn new(paths: List<W>) -> Result<Held<Array>, u32> {
        Held::new(Array(paths))
    }
}

impl Served for Array {
    type Interface = IShellItemArray;
    const IID: Guid = IID_ISHELLITEMARRAY;

    fn vtable() -> Ptr {
        static VTBL: Vtable<IShellItemArrayVtbl> = Vtable::new();
        let made = VTBL.get(|| {
            method_table!(IShellItemArrayVtbl, IShellItemArray => ObjectRef<Array> {
                bind_to_handler(
                    bc: GuestPtr<IUnknown>,
                    handler: GuestPtr<Guid>,
                    iid: GuestPtr<Guid>,
                    out: GuestPtr<GuestPtr<IUnknown>>
                );
                get_property_store(flags: u32, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IPropertyStore>>);
                get_property_description_list(
                    key: GuestPtr<nt_types::abi::PropertyKey>,
                    iid: GuestPtr<Guid>,
                    out: GuestPtr<GuestPtr<IUnknown>>
                );
                get_attributes(flags: u32, mask: u32, out: GuestPtr<u32>);
                get_count(out: GuestPtr<u32>);
                get_item_at(i: u32, out: GuestPtr<GuestPtr<IShellItem>>);
                enum_items(out: GuestPtr<GuestPtr<IEnumShellItems>>);
            })
        });
        made.arg()
    }

    fn live() -> &'static impl Live<Array> {
        &ARRAYS
    }
}

/// The answer of a method that is not there.
fn no_handler<T>(out: GuestPtr<GuestPtr<T>>) -> Hr {
    crate::not_built(0x80, b"IShellItemArray's handler and property methods");
    let _ = cleared(out);
    Err(E_NOTIMPL)
}

impl ObjectRef<Array> {
    fn bind_to_handler(
        self,
        _bc: GuestPtr<IUnknown>,
        _handler: GuestPtr<Guid>,
        _iid: GuestPtr<Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> Hr {
        no_handler(out)
    }

    fn get_property_store(self, _flags: u32, _iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IPropertyStore>>) -> Hr {
        no_handler(out)
    }

    fn get_property_description_list(
        self,
        _key: GuestPtr<nt_types::abi::PropertyKey>,
        _iid: GuestPtr<Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> Hr {
        no_handler(out)
    }

    /// The AND of the items' attributes (`SIATTRIBFLAGS_AND`, the only one
    /// read here).
    fn get_attributes(self, _flags: u32, mask: u32, out: GuestPtr<u32>) -> Hr {
        let out = given(out)?;
        let mut all = mask;
        for p in self.value()?.0.iter() {
            all &= PathItem::new(p)?.object().value()?.attributes();
        }
        out.write(all);
        Ok(if all == mask { S_OK } else { S_FALSE })
    }

    fn get_count(self, out: GuestPtr<u32>) -> Hr {
        let out = given(out)?;
        out.write(self.value()?.0.len() as u32);
        Ok(S_OK)
    }

    fn get_item_at(self, i: u32, out: GuestPtr<GuestPtr<IShellItem>>) -> Hr {
        let out = cleared(out)?;
        let p = self.value()?.0.get(i as usize).ok_or(E_INVALIDARG)?;
        PathItem::new(p)?.give(out)
    }

    fn enum_items(self, out: GuestPtr<GuestPtr<IEnumShellItems>>) -> Hr {
        let out = cleared(out)?;
        Enumerator::new(Held::more(self)?, 0)?.give(out)
    }
}

/// An array's `IEnumShellItems`.
pub struct Enumerator {
    /// Alive while the program releases it no more often than it should.
    array: Held<Array>,
    at: Cell<u32>,
}

static ENUMS: Objects<Enumerator, 64> = Objects::new();

impl Enumerator {
    fn new(array: Held<Array>, at: u32) -> Result<Held<Enumerator>, u32> {
        Held::new(Enumerator { array, at: Cell::new(at) })
    }

    fn paths(&self) -> Result<&List<W>, u32> {
        self.array.object().value().map(|a| &a.0).map_err(|_| E_UNEXPECTED)
    }
}

impl Served for Enumerator {
    type Interface = IEnumShellItems;
    const IID: Guid = IID_IENUMSHELLITEMS;

    fn vtable() -> Ptr {
        static VTBL: Vtable<IEnumShellItemsVtbl> = Vtable::new();
        let made = VTBL.get(|| {
            method_table!(IEnumShellItemsVtbl, IEnumShellItems => ObjectRef<Enumerator> {
                next(count: u32, out: GuestPtr<GuestPtr<IShellItem>>, fetched: GuestPtr<u32>);
                skip(count: u32);
                reset();
                clone(out: GuestPtr<GuestPtr<IEnumShellItems>>);
            })
        });
        made.arg()
    }

    fn live() -> &'static impl Live<Enumerator> {
        &ENUMS
    }
}

impl ObjectRef<Enumerator> {
    /// `HRESULT Next(ULONG celt, IShellItem **rgelt, ULONG *pceltFetched)`.
    fn next(self, count: u32, out: GuestPtr<GuestPtr<IShellItem>>, fetched: GuestPtr<u32>) -> Hr {
        if out.is_null() || (count > 1 && fetched.is_null()) {
            return Err(E_POINTER);
        }
        let e = self.value()?;
        let paths = e.paths()?;
        let mut n = 0u32;
        while n < count
            && let Some(path) = paths.get(e.at.get() as usize)
            && let Ok(item) = PathItem::new(path)
        {
            out.add(n as usize).write(item.into_raw());
            e.at.set(e.at.get() + 1);
            n += 1;
        }
        if !fetched.is_null() {
            fetched.write(n);
        }
        Ok(if n == count { S_OK } else { S_FALSE })
    }

    fn skip(self, count: u32) -> Hr {
        let e = self.value()?;
        let len = e.paths()?.len() as u32;
        let to = e.at.get().saturating_add(count);
        e.at.set(to.min(len));
        Ok(if to <= len { S_OK } else { S_FALSE })
    }

    fn reset(self) -> Hr {
        self.value()?.at.set(0);
        Ok(S_OK)
    }

    fn clone(self, out: GuestPtr<GuestPtr<IEnumShellItems>>) -> Hr {
        let out = cleared(out)?;
        let e = self.value()?;
        let array = Held::more(e.array.object()).map_err(|_| E_UNEXPECTED)?;
        Enumerator::new(array, e.at.get())?.give(out)
    }
}
