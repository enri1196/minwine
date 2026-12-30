//! `IAssemblyName`: a name whose parts are set one by one.

use alloc::vec::Vec;

use assembly::{Arch, Key, Name, Token, Version, part};
use guest_common::com::{Guid, IAssemblyName, IUnknown};
use guest_common::object::{Answer, FALSE, OK, Shared, create};
use guest_common::ptr::{GuestPtr, GuestSlice};
use guest_common::{class, implement};

use crate::error::{E_INVALIDARG, E_NOTIMPL, FILE_NOT_FOUND, INSUFFICIENT_BUFFER, INVALID_NAME, R};
use crate::files::{self, Units, append, empty, give};
use crate::imports::{ProcessHeap, RwLock};

/// A [`Name`] with its own text.
pub struct Stored {
    simple: Units,
    version: Version,
    culture: Option<Units>,
    key: Option<Key>,
    arch: Option<Arch>,
}

impl Stored {
    pub fn of(n: &Name) -> R<Stored> {
        let culture = n.culture.map(files::copy).transpose()?;
        Ok(Stored { simple: files::copy(n.simple)?, version: n.version, culture, key: n.key, arch: n.arch })
    }

    pub fn name(&self) -> Name<'_> {
        Name {
            simple: &self.simple,
            version: self.version,
            culture: self.culture.as_deref(),
            key: self.key,
            arch: self.arch,
        }
    }
}

pub struct NameObject(RwLock<Stored>);

class! { NameObject in ProcessHeap { IAssemblyName } }

/// `ASM_NAME`.
mod property {
    pub const PUBLIC_KEY: u32 = 0;
    pub const PUBLIC_KEY_TOKEN: u32 = 1;
    pub const NAME: u32 = 3;
    pub const MAJOR_VERSION: u32 = 4;
    pub const REVISION_NUMBER: u32 = 7;
    pub const CULTURE: u32 = 8;
    pub const NULL_PUBLIC_KEY: u32 = 15;
    pub const NULL_PUBLIC_KEY_TOKEN: u32 = 16;
    /// `ASM_NAME_MAX_PARAMS`.
    pub const END: u32 = 28;
}

/// `ASM_CMP_FLAGS`.
mod compare {
    pub const NAME: u32 = 0x1;
    /// The three other numbers follow.
    pub const MAJOR_VERSION: u32 = 0x2;
    pub const PUBLIC_KEY_TOKEN: u32 = 0x20;
    pub const CULTURE: u32 = 0x40;
    pub const DEFAULT: u32 = 0x100;
    /// Those above.
    pub const ALL: u32 = 0x7F;
    pub const ARCHITECTURE: u32 = 0x400;
}

impl NameObject {
    pub fn new(name: Stored) -> R<Shared<NameObject>> {
        create(NameObject(RwLock::new(name)))
    }

    /// The name as it is now: the program's memory is not touched while the
    /// lock is held.
    fn now(&self) -> R<Stored> {
        Stored::of(&self.0.read().name())
    }

    fn set(&self, id: u32, from: GuestSlice<u8>) -> R<()> {
        let text = || -> R<Units> {
            let mut out = empty();
            let units = GuestSlice::new(from.ptr().cast::<u16>(), from.len() / 2);
            append(&mut out, units.iter().take_while(|&u| u != 0))?;
            Ok(out)
        };
        let given = !from.is_empty();
        match id {
            property::NAME => {
                let text = text()?;
                self.0.write().simple = text;
            }
            property::CULTURE => {
                let text = given.then(text).transpose()?;
                self.0.write().culture = text;
            }
            property::MAJOR_VERSION..=property::REVISION_NUMBER => {
                let number = match from.len() {
                    0 => None,
                    2 => Some(from.ptr().cast::<u16>().read()),
                    _ => return Err(E_INVALIDARG),
                };
                self.0.write().version[(id - property::MAJOR_VERSION) as usize] = number;
            }
            property::PUBLIC_KEY_TOKEN => {
                let key = match from.len() {
                    0 => None,
                    8 => Some(Key::Token(from.ptr().cast::<Token>().read())),
                    _ => return Err(E_INVALIDARG),
                };
                self.0.write().key = key;
            }
            property::PUBLIC_KEY => {
                let mut key = empty();
                append(&mut key, from.iter())?;
                self.0.write().key = given.then(|| Key::of(&key));
            }
            property::NULL_PUBLIC_KEY | property::NULL_PUBLIC_KEY_TOKEN => self.0.write().key = Some(Key::None),
            id if id < property::END => {
                crate::limit(b"fusion-name-property: a name keeps its simple name, version, culture and key alone");
                return Err(E_NOTIMPL);
            }
            _ => return Err(E_INVALIDARG),
        }
        Ok(())
    }
}

/// Give a property's bytes; one that is not set has none.
fn property(value: &[u8], to: GuestPtr<u8>, bytes: GuestPtr<u32>) -> Answer {
    let room = bytes.read() as usize;
    bytes.write(value.len() as u32);
    if value.is_empty() {
        return OK;
    }
    if to.is_null() || room < value.len() {
        return Err(INSUFFICIENT_BUFFER);
    }
    GuestSlice::new(to, value.len()).copy_from(value);
    OK
}

/// A text's bytes with its NUL.
fn bytes_of(text: &[u16]) -> R<Vec<u8, ProcessHeap>> {
    let mut out = empty();
    append(&mut out, text.iter().chain(&[0]).flat_map(|u| u.to_le_bytes()))?;
    Ok(out)
}

implement! {
    IAssemblyName for NameObject {
        fn set_property(s, id: u32, from: GuestPtr<u8>, bytes: u32) {
            let len = if from.is_null() { 0 } else { bytes as usize };
            s.set(id, GuestSlice::new(from, len))?;
            OK
        }
        fn get_property(s, id: u32, to: GuestPtr<u8>, bytes: GuestPtr<u32>) {
            if bytes.is_null() || id >= property::END {
                return Err(E_INVALIDARG);
            }
            let n = s.now()?;
            match (id, &n.culture, n.key) {
                (property::NAME, ..) => property(&bytes_of(&n.simple)?, to, bytes),
                (property::CULTURE, Some(c), _) => property(&bytes_of(c)?, to, bytes),
                (property::PUBLIC_KEY_TOKEN, _, Some(Key::Token(t))) => property(&t, to, bytes),
                (property::MAJOR_VERSION..=property::REVISION_NUMBER, ..) => {
                    let number = n.version[(id - property::MAJOR_VERSION) as usize].map(u16::to_le_bytes);
                    property(number.as_ref().map_or(&[], |v| &v[..]), to, bytes)
                }
                _ => property(&[], to, bytes),
            }
        }
        /// Learn has the name read-only after it; nothing here depends on that.
        fn finalize(_s) {
            OK
        }
        fn get_display_name(s, to: GuestPtr<u16>, units: GuestPtr<u32>, parts: u32) {
            if units.is_null() {
                return Err(E_INVALIDARG);
            }
            let mut text = empty();
            let parts = if parts == 0 { part::ALL } else { parts };
            s.now()?.name().write(parts, &mut |u| files::push(&mut text, u))?;
            give(&text, to, units)?;
            OK
        }
        fn reserved(
            _s, _iid: GuestPtr<Guid>, _a: GuestPtr<IUnknown>, _b: GuestPtr<IUnknown>, _text: GuestPtr<u16>,
            _flags: i64, _c: GuestPtr<u8>, _d: u32, _out: GuestPtr<GuestPtr<u8>>,
        ) {
            Err(E_NOTIMPL)
        }
        fn get_name(s, units: GuestPtr<u32>, to: GuestPtr<u16>) {
            if units.is_null() {
                return Err(E_INVALIDARG);
            }
            give(&s.now()?.simple, to, units)?;
            OK
        }
        /// A name without all four numbers has no version.
        fn get_version(s, high: GuestPtr<u32>, low: GuestPtr<u32>) {
            if high.is_null() || low.is_null() {
                return Err(E_INVALIDARG);
            }
            let [Some(major), Some(minor), Some(build), Some(revision)] = s.now()?.version else {
                return Err(FILE_NOT_FOUND);
            };
            high.write(u32::from(major) << 16 | u32::from(minor));
            low.write(u32::from(build) << 16 | u32::from(revision));
            OK
        }
        fn is_equal(s, other: GuestPtr<IAssemblyName>, parts: u32) {
            let (a, b) = (s.now()?, of(other)?);
            let (a, b) = (a.name(), b.name());
            let parts = if parts & compare::DEFAULT != 0 { parts | compare::ALL } else { parts };
            let asked = |p| parts & p != 0;
            let same = (0..4).all(|i| !asked(compare::MAJOR_VERSION << i) || a.version[i] == b.version[i])
                && (!asked(compare::NAME) || a.is_named(&b))
                && (!asked(compare::PUBLIC_KEY_TOKEN) || a.key == b.key)
                && (!asked(compare::CULTURE) || a.culture == b.culture)
                && (!asked(compare::ARCHITECTURE) || a.arch == b.arch);
            if same { OK } else { FALSE }
        }
        fn clone(s, out: GuestPtr<GuestPtr<IAssemblyName>>) {
            if out.is_null() {
                return Err(E_INVALIDARG);
            }
            NameObject::new(s.now()?)?.into_com().give(out);
            OK
        }
    }
}

/// The name in an object of this DLL's; another's is refused.
pub fn of(object: GuestPtr<IAssemblyName>) -> R<Stored> {
    Shared::<NameObject>::of_ptr(object).ok_or(E_INVALIDARG)?.now()
}

/// The name a display name says.
pub fn parse(text: GuestPtr<u16>) -> R<Stored> {
    if text.is_null() {
        return Err(E_INVALIDARG);
    }
    Stored::of(&Name::parse(&files::given(text)?).ok_or(INVALID_NAME)?)
}

/// A name that says its simple name alone, or nothing.
pub fn simple(text: GuestPtr<u16>) -> R<Stored> {
    let simple = if text.is_null() { empty() } else { files::given(text)? };
    Ok(Stored { simple, version: Version::default(), culture: None, key: None, arch: None })
}
