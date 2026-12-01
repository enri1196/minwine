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

use super::W;
use alloc::vec::Vec;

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
            Kind::List | Kind::References | Kind::Registration => 8,
            Kind::Config | Kind::Property => 0,
        }
    }

    /// The block as it lies at `base`: `out` (at least [`Block::size`]
    /// bytes) gets the bytes, each pointer word plus `base`.
    pub fn write(&self, base: u64, out: &mut [u8]) {
        out[..self.bytes.len()].copy_from_slice(&self.bytes);
        for &p in &self.pointers {
            let off = u64::from_le_bytes(self.bytes[p..p + 8].try_into().expect("8 bytes"));
            out[p..p + 8].copy_from_slice(&(base + off).to_le_bytes());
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
    fn u32(&mut self, at: usize, v: u32) {
        self.bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    /// The pointer word at `at` names offset `to`.
    fn ptr(&mut self, at: usize, to: usize) {
        self.bytes[at..at + 8].copy_from_slice(&(to as u64).to_le_bytes());
        self.pointers.push(at);
    }
    /// A padding field of `n` bytes at `at`.
    fn pad_field(&mut self, at: usize, n: usize) {
        self.padding.push((at, n));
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
        self.reserve(8 * n)
    }
    /// Strings packed after an array at `array`, each element pointing at
    /// its string.
    fn strings(&mut self, array: usize, items: &[W]) {
        for (i, s) in items.iter().enumerate() {
            let at = self.string(s);
            self.ptr(array + 8 * i, at);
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
    b.reserve(16);
    b.u32(0, items.len() as u32);
    b.u32(4, constant);
    if !items.is_empty() {
        let array = b.array(items.len());
        b.ptr(8, array);
        b.strings(array, items);
    }
    b.done(Kind::List)
}

/// A configuration: the flags and the kind's constant (r1
/// `enum-ctxcfg-alloc words=0000000004000100`).
pub fn config(flags: u32, constant: u32) -> Block {
    let mut b = B::new();
    b.reserve(8);
    b.u32(0, flags);
    b.u32(4, constant);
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
    b.reserve(16);
    b.u32(0, refs.len() as u32);
    b.u32(4, constant::REFERENCES);
    let array = b.array(refs.len());
    b.ptr(8, array);
    for (i, r) in refs.iter().enumerate() {
        b.align8();
        let at = b.reserve(56);
        b.ptr(array + 8 * i, at);
        b.u32(at, r.interface);
        b.pad_field(at + 4, 4);
        b.pad_field(at + 28, 4);
        let f = b.string(&r.function);
        b.ptr(at + 8, f);
        b.align8();
        let p = b.string(&r.provider);
        b.ptr(at + 16, p);
        b.u32(at + 24, r.properties.len() as u32);
        if !r.properties.is_empty() {
            b.align8();
            let array = b.array(r.properties.len());
            b.ptr(at + 32, array);
            for (i, (name, value)) in r.properties.iter().enumerate() {
                b.align8();
                let pr = b.reserve(24);
                b.ptr(array + 8 * i, pr);
                b.u32(pr + 8, value.len() as u32);
                b.pad_field(pr + 12, 4);
                let n = b.string(name);
                b.ptr(pr, n);
                b.align8();
                let v = b.at();
                b.bytes.extend_from_slice(value);
                b.ptr(pr + 16, v);
            }
        }
        for (field, img) in [(40, &r.um), (48, &r.km)] {
            if let Some(img) = img {
                b.align8();
                let g = b.reserve(16);
                b.ptr(at + field, g);
                b.u32(g + 8, img.flags);
                b.pad_field(g + 12, 4);
                let s = b.string(&img.image);
                b.ptr(g, s);
            }
        }
    }
    b.align8();
    b.done(Kind::References)
}

/// A registration's `CRYPT_PROVIDER_REG` with the images given (r1
/// `registered-ms-hash-alloc`, `registered-ms-hash-mm`, `provider-reg-hash`,
/// `registered-prov-*`'s sizes).
pub fn registration(aliases: &[W], um: Option<&super::Image>, km: Option<&super::Image>) -> Block {
    let mut b = B::new();
    b.reserve(32);
    b.u32(0, aliases.len() as u32);
    b.u32(4, constant::REGISTRATION);
    if !aliases.is_empty() {
        let array = b.array(aliases.len());
        b.ptr(8, array);
        b.strings(array, aliases);
    }
    for (field, img) in [(16, um), (24, km)] {
        let Some(img) = img else { continue };
        b.align8();
        let g = b.reserve(24);
        b.ptr(field, g);
        b.u32(g + 8, img.interfaces.len() as u32);
        b.pad_field(g + 12, 4);
        let s = b.string(&img.image);
        b.ptr(g, s);
        b.align8();
        let array = b.array(img.interfaces.len());
        if !img.interfaces.is_empty() {
            b.ptr(g + 16, array);
        }
        for (i, f) in img.interfaces.iter().enumerate() {
            b.align8();
            let r = b.reserve(24);
            b.ptr(array + 8 * i, r);
            b.u32(r, f.id);
            b.u32(r + 4, f.flags);
            b.u32(r + 8, f.functions.len() as u32);
            b.pad_field(r + 12, 4);
            if !f.functions.is_empty() {
                let fa = b.array(f.functions.len());
                b.ptr(r + 16, fa);
                b.strings(fa, &f.functions);
            }
        }
    }
    b.align8();
    b.done(Kind::Registration)
}
