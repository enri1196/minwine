//! The nine configuration queries' blocks (D632 item 1, D635 item 5): one
//! self-contained block per answer, built here as bytes whose pointer words
//! hold offsets into the block; bcrypt.dll copies the bytes to the block's
//! address and adds that address to each word [`Block::pointers`] names
//! ([`Block::write`]).
//!
//! The layouts are r1's `words=` lines (`enum-*-alloc`, `resolve-*`,
//! `registered-ms-hash-*`, `provider-reg-hash`, `provider-resolve-ctx`):
//!
//! - a list (`CRYPT_CONTEXTS`, `CRYPT_CONTEXT_FUNCTIONS`,
//!   `CRYPT_CONTEXT_FUNCTION_PROVIDERS`, `CRYPT_PROVIDERS`): the count, the
//!   kind's constant word, the pointer to the array at 16, the array, then
//!   the strings packed at 2-byte alignment, no tail padding;
//! - a configuration (`CRYPT_CONTEXT_CONFIG`,
//!   `CRYPT_CONTEXT_FUNCTION_CONFIG`): the flags and the kind's constant in
//!   `dwReserved`, 8 bytes;
//! - references (`CRYPT_PROVIDER_REFS`): the count, 0x00020000, the array
//!   at 16, then each `CRYPT_PROVIDER_REF` (56 bytes) followed by its
//!   function and provider names and its `CRYPT_IMAGE_REF`s, each image
//!   followed by its name, every piece at 8-byte alignment;
//! - a registration (`CRYPT_PROVIDER_REG`): 32 bytes (the alias count,
//!   0x00000002, the alias array, `pUM`, `pKM`), the alias array and names
//!   packed, then each image (`CRYPT_IMAGE_REG`, 24 bytes, its name, its
//!   interface array, each `CRYPT_INTERFACE_REG` of 24 bytes with its
//!   function array and names packed), each piece at 8-byte alignment;
//! - a property: its bytes.
//!
//! Padding is zero. 26100 leaves some padding words unset
//! (`registered-ms-hash-own same-layout=no`; `provider-resolve-ctx`'s
//! `02000000ffffffff`): a recorded difference (D635 item 5). The ranges are
//! kept in [`Block::padding`] for the host tests.

extern crate alloc;

use super::{CryptContextConfig, CryptImageReg, CryptInterfaceReg, CryptProviderReg, W};
use alloc::vec::Vec;
use core::mem::offset_of;
use nt_types::abi::Plain;
use nt_types::{Ptr, narrow, wide};

/// The constant second word of each kind (r1 `words=`, D635 item 5).
pub mod constant {
    pub const CONTEXTS: u32 = 0x0001_0002;
    pub const FUNCTIONS: u32 = 0x0001_0202;
    pub const FUNCTION_PROVIDERS: u32 = 0x0001_0302;
    pub const CONTEXT_CONFIG: u32 = 0x0001_0004;
    pub const FUNCTION_CONFIG: u32 = 0x0001_0204;
    pub const REGISTERED: u32 = 0x0000_0003;
    pub const REGISTRATION: u32 = 0x0000_0002;
    pub const REFERENCES: u32 = 0x0002_0000;
}

/// The padding word that holds a kind's [`constant`]; x86's structures have
/// no padding there (D1137).
pub type Constant = [u32; nt_types::pick(1, 0)];

fn padding(constant: u32) -> Constant {
    [constant; nt_types::pick(1, 0)]
}

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// The head of a list or reference block: `CRYPT_CONTEXTS`,
    /// `CRYPT_CONTEXT_FUNCTIONS`, `CRYPT_CONTEXT_FUNCTION_PROVIDERS`,
    /// `CRYPT_PROVIDERS` and `CRYPT_PROVIDER_REFS` (mingw-w64's `bcrypt.h`)
    /// share it: the count, then the array pointer at 8. 26100's blocks
    /// hold the kind's [`constant`] in the SDK's padding word at 4 (r1
    /// `words=`, D635 item 5). Built as bytes (D688 rule 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptList {
        pub count: u32 = 0 | 0x0,
        pub constant: Constant = 4 | 0x4,
        /// The array of `count` pointers (strings, or [`CryptProviderRef`]s).
        pub array: Ptr = 8 | 0x4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, plain)]
    /// `CRYPT_PROVIDER_REF` (mingw-w64's `bcrypt.h`), built as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptProviderRef {
        pub interface: u32 = 0 | 0x0,
        pub function: Ptr = 8 | 0x4,
        pub provider: Ptr = 16 | 0x8,
        pub c_properties: u32 = 24 | 0xc,
        /// An array of `c_properties` [`CryptPropertyRef`] pointers.
        pub rgp_properties: Ptr = 32 | 0x10,
        /// A [`CryptImageRef`], or NULL.
        pub um: Ptr = 40 | 0x14,
        pub km: Ptr = 48 | 0x18,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 0xc, plain)]
    /// `CRYPT_PROPERTY_REF` (mingw-w64's `bcrypt.h`), built as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptPropertyRef {
        pub property: Ptr = 0 | 0x0,
        pub cb_value: u32 = 8 | 0x4,
        pub pb_value: Ptr = 16 | 0x8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0x8, plain)]
    /// `CRYPT_IMAGE_REF` (mingw-w64's `bcrypt.h`), built as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptImageRef {
        pub image: Ptr = 0 | 0x0,
        pub flags: u32 = 8 | 0x4,
    }
}

/// What kind of answer a block is: it decides what a short caller buffer
/// gets and what a size query answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    List,
    Config,
    References,
    Registration,
    Property,
}

/// A query's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    /// The block, pointer words holding offsets into it.
    pub bytes: Vec<u8>,
    /// The offsets of the pointer words.
    pub pointers: Vec<usize>,
    /// The padding: (offset, length) of bytes no field covers.
    pub padding: Vec<(usize, usize)>,
}

impl Block {
    /// `*pcbBuffer` after a successful call: the block's exact size.
    pub fn size(&self) -> u32 {
        self.bytes.len() as u32
    }

    /// What a size query (`ppBuffer` NULL) answers, with `STATUS_SUCCESS`
    /// (D635 item 5). A property's is its length but at least 8 (r2
    /// `r2-prop-sizes`: 8 for 1 to 8 bytes, 9, 10 and 16 for themselves;
    /// D639 item 3), every other kind's its size.
    pub fn size_query(&self) -> u32 {
        match self.kind {
            Kind::Property => self.size().max(8),
            _ => self.size(),
        }
    }

    /// How many leading bytes a caller's buffer too short for the block
    /// gets before `STATUS_BUFFER_TOO_SMALL`: the header's 8 for lists,
    /// references and registrations, nothing for the two configurations
    /// (r1 `*-short ... wrote=8`, `ctx-cfg-short wrote=0`) and a property.
    pub fn short_prefix(&self) -> usize {
        match self.kind {
            Kind::List | Kind::References | Kind::Registration => offset_of!(CryptList, array),
            Kind::Config | Kind::Property => 0,
        }
    }

    /// The block as it lies at `base`: `out` (at least [`Block::size`]
    /// bytes) gets the bytes, each pointer word plus `base`.
    pub fn write(&self, base: u64, out: &mut [u8]) {
        out[..self.bytes.len()].copy_from_slice(&self.bytes);
        for &p in &self.pointers {
            let off = wide(Ptr::read_from(&self.bytes[p..]).expect("a pointer word"));
            narrow(base + off).write_to(&mut out[p..]);
        }
    }
}

/// A block under construction.
struct B {
    bytes: Vec<u8>,
    pointers: Vec<usize>,
    padding: Vec<(usize, usize)>,
}

impl B {
    fn new() -> B {
        B { bytes: Vec::new(), pointers: Vec::new(), padding: Vec::new() }
    }
    fn at(&self) -> usize {
        self.bytes.len()
    }
    /// `n` zero bytes; their offset.
    fn reserve(&mut self, n: usize) -> usize {
        let at = self.at();
        self.bytes.resize(at + n, 0);
        at
    }
    /// The record `v` at `at` (reserved before): its bytes, and its pointer
    /// fields at `pointers` (offsets in `v`) recorded, each holding an
    /// offset into the block. A NULL one (0: no pointer names the block's
    /// own head) stays NULL.
    fn record<T: Plain>(&mut self, at: usize, v: T, pointers: &[usize]) {
        v.write_to(&mut self.bytes[at..]);
        for &p in pointers {
            if Ptr::read_from(&self.bytes[at + p..]) != Some(0) {
                self.pointers.push(at + p);
            }
        }
    }
    /// The pointer word at `at` names offset `to`.
    fn ptr(&mut self, at: usize, to: usize) {
        (to as Ptr).write_to(&mut self.bytes[at..]);
        self.pointers.push(at);
    }
    /// The SDK's padding after the `u32` field at `field` of the record
    /// at `at`, which aligns the pointer after it.
    fn pad_after_u32(&mut self, at: usize, field: usize) {
        // x86's structures have none.
        if size_of::<Ptr>() == 8 {
            self.padding.push((at + field + 4, 4));
        }
    }
    /// Zero padding up to the next multiple of 8.
    fn align8(&mut self) {
        let at = self.at();
        let n = at.next_multiple_of(8) - at;
        if n > 0 {
            self.reserve(n);
            self.padding.push((at, n));
        }
    }
    /// A NUL-terminated string; its offset.
    fn string(&mut self, s: &[u16]) -> usize {
        let at = self.at();
        for &u in s.iter().chain(&[0]) {
            self.bytes.extend_from_slice(&u.to_le_bytes());
        }
        at
    }
    /// An array of `n` pointers; its offset.
    fn array(&mut self, n: usize) -> usize {
        self.reserve(size_of::<Ptr>() * n)
    }
    /// Strings packed after an array at `array`, each element pointing at
    /// its string.
    fn strings(&mut self, array: usize, items: &[W]) {
        for (i, s) in items.iter().enumerate() {
            let at = self.string(s);
            self.ptr(array + size_of::<Ptr>() * i, at);
        }
    }
    fn done(self, kind: Kind) -> Block {
        Block { kind, bytes: self.bytes, pointers: self.pointers, padding: self.padding }
    }
}

/// A list of names with the kind's constant (r1 `enum-contexts-alloc`,
/// `enum-functions-alloc`, `enum-fnprov-alloc`, `registered-list-alloc`).
/// An empty list is the 16-byte header with a NULL array (not observed:
/// as the registration's alias array of no aliases, r1
/// `registered-ms-hash-reg alias-array=null`).
pub fn list(constant: u32, items: &[W]) -> Block {
    let mut b = B::new();
    let head = b.reserve(CryptList::SIZE);
    let mut array = 0;
    if !items.is_empty() {
        array = b.array(items.len());
        b.strings(array, items);
    }
    let list = CryptList { count: items.len() as u32, constant: padding(constant), array: array as Ptr };
    b.record(head, list, &[offset_of!(CryptList, array)]);
    b.done(Kind::List)
}

/// A configuration: the flags and the kind's constant (r1
/// `enum-ctxcfg-alloc words=0000000004000100`).
pub fn config(flags: u32, constant: u32) -> Block {
    let mut b = B::new();
    let at = b.reserve(CryptContextConfig::SIZE);
    b.record(at, CryptContextConfig { flags, reserved: constant }, &[]);
    b.done(Kind::Config)
}

/// A property's bytes (r1 `fn-prop-alloc words=01020304`).
pub fn property(value: &[u8]) -> Block {
    Block { kind: Kind::Property, bytes: value.to_vec(), pointers: Vec::new(), padding: Vec::new() }
}

/// One `CRYPT_IMAGE_REF`: the image and the interface's flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageRef {
    pub image: W,
    pub flags: u32,
}

/// One `CRYPT_PROVIDER_REF`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub interface: u32,
    pub function: W,
    pub provider: W,
    /// The `CRYPT_PROPERTY_REF`s: name and value.
    pub properties: Vec<(W, Vec<u8>)>,
    pub um: Option<ImageRef>,
    pub km: Option<ImageRef>,
}

/// A resolution's `CRYPT_PROVIDER_REFS` (r1 `resolve-sha256-alloc`,
/// `resolve-sha256-km`, `resolve-sha256-mm`, `provider-resolve-ctx`; r2
/// `r2-resolve-aes`): after the provider's name, the property array, then
/// each `CRYPT_PROPERTY_REF` (24 bytes: name, `cbValue`, value) followed by
/// its name and its value, every piece at 8-byte alignment.
pub fn references(refs: &[Reference]) -> Block {
    let mut b = B::new();
    let head = b.reserve(CryptList::SIZE);
    let array = b.array(refs.len());
    for (i, r) in refs.iter().enumerate() {
        b.align8();
        let at = b.reserve(CryptProviderRef::SIZE);
        b.ptr(array + size_of::<Ptr>() * i, at);
        b.pad_after_u32(at, offset_of!(CryptProviderRef, interface));
        b.pad_after_u32(at, offset_of!(CryptProviderRef, c_properties));
        let function = b.string(&r.function);
        b.align8();
        let provider = b.string(&r.provider);
        let mut properties = 0;
        if !r.properties.is_empty() {
            b.align8();
            properties = b.array(r.properties.len());
            for (i, (name, value)) in r.properties.iter().enumerate() {
                b.align8();
                let pr = b.reserve(CryptPropertyRef::SIZE);
                b.ptr(properties + size_of::<Ptr>() * i, pr);
                b.pad_after_u32(pr, offset_of!(CryptPropertyRef, cb_value));
                let n = b.string(name);
                b.align8();
                let v = b.at();
                b.bytes.extend_from_slice(value);
                let p = CryptPropertyRef { property: n as Ptr, cb_value: value.len() as u32, pb_value: v as Ptr };
                b.record(pr, p, &[offset_of!(CryptPropertyRef, property), offset_of!(CryptPropertyRef, pb_value)]);
            }
        }
        let mut images = [0usize; 2];
        for (slot, img) in images.iter_mut().zip([&r.um, &r.km]) {
            if let Some(img) = img {
                b.align8();
                let g = b.reserve(CryptImageRef::SIZE);
                *slot = g;
                b.pad_after_u32(g, offset_of!(CryptImageRef, flags));
                let s = b.string(&img.image);
                b.record(g, CryptImageRef { image: s as Ptr, flags: img.flags }, &[offset_of!(CryptImageRef, image)]);
            }
        }
        let reference = CryptProviderRef {
            interface: r.interface,
            function: function as Ptr,
            provider: provider as Ptr,
            c_properties: r.properties.len() as u32,
            rgp_properties: properties as Ptr,
            um: images[0] as Ptr,
            km: images[1] as Ptr,
        };
        b.record(
            at,
            reference,
            &[
                offset_of!(CryptProviderRef, function),
                offset_of!(CryptProviderRef, provider),
                offset_of!(CryptProviderRef, rgp_properties),
                offset_of!(CryptProviderRef, um),
                offset_of!(CryptProviderRef, km),
            ],
        );
    }
    b.align8();
    let list = CryptList { count: refs.len() as u32, constant: padding(constant::REFERENCES), array: array as Ptr };
    b.record(head, list, &[offset_of!(CryptList, array)]);
    b.done(Kind::References)
}

/// A registration's `CRYPT_PROVIDER_REG` with the images given (r1
/// `registered-ms-hash-alloc`, `registered-ms-hash-mm`, `provider-reg-hash`,
/// `registered-prov-*`'s sizes).
pub fn registration(aliases: &[W], um: Option<&super::Image>, km: Option<&super::Image>) -> Block {
    let mut b = B::new();
    let head = b.reserve(CryptProviderReg::SIZE);
    let mut alias_array = 0;
    if !aliases.is_empty() {
        alias_array = b.array(aliases.len());
        b.strings(alias_array, aliases);
    }
    let mut images = [0usize; 2];
    for (slot, img) in images.iter_mut().zip([um, km]) {
        let Some(img) = img else { continue };
        b.align8();
        let g = b.reserve(CryptImageReg::SIZE);
        *slot = g;
        b.pad_after_u32(g, offset_of!(CryptImageReg, c_interfaces));
        let s = b.string(&img.image);
        b.align8();
        let array = b.array(img.interfaces.len());
        for (i, f) in img.interfaces.iter().enumerate() {
            b.align8();
            let r = b.reserve(CryptInterfaceReg::SIZE);
            b.ptr(array + size_of::<Ptr>() * i, r);
            b.pad_after_u32(r, offset_of!(CryptInterfaceReg, c_functions));
            let mut functions = 0;
            if !f.functions.is_empty() {
                functions = b.array(f.functions.len());
                b.strings(functions, &f.functions);
            }
            let interface = CryptInterfaceReg {
                interface: f.id,
                flags: f.flags,
                c_functions: f.functions.len() as u32,
                rgpsz_functions: functions as Ptr,
            };
            b.record(r, interface, &[offset_of!(CryptInterfaceReg, rgpsz_functions)]);
        }
        let interfaces = if img.interfaces.is_empty() { 0 } else { array };
        let image = CryptImageReg {
            image: s as Ptr,
            c_interfaces: img.interfaces.len() as u32,
            rgp_interfaces: interfaces as Ptr,
        };
        b.record(g, image, &[offset_of!(CryptImageReg, image), offset_of!(CryptImageReg, rgp_interfaces)]);
    }
    b.align8();
    let reg = CryptProviderReg {
        c_aliases: aliases.len() as u32,
        constant: padding(constant::REGISTRATION),
        rgpsz_aliases: alias_array as Ptr,
        um: images[0] as Ptr,
        km: images[1] as Ptr,
    };
    b.record(
        head,
        reg,
        &[
            offset_of!(CryptProviderReg, rgpsz_aliases),
            offset_of!(CryptProviderReg, um),
            offset_of!(CryptProviderReg, km),
        ],
    );
    b.done(Kind::Registration)
}
