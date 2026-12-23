//! The CNG configuration (M9 Task 39, D630 to D637): contexts, their
//! functions and function providers, function properties, provider
//! registrations and the resolution of a function to its providers, kept in
//! the prefix registry where and as Windows keeps them (D631 item 1, D635
//! item 2), below `HKLM\SYSTEM\CurrentControlSet\Control\Cryptography`:
//!
//! - `Configuration\{Local,Domain}\<context>` with `Flags` (REG_DWORD);
//!   `<context>\<interface>` (eight hex digits) with `Functions`
//!   (REG_MULTI_SZ, the ordered list); `<interface>\<function>` with `Flags`
//!   and `Providers` (REG_MULTI_SZ) and a `Properties` subkey holding one
//!   REG_BINARY per property;
//! - `Providers\<name>` with `Aliases` (REG_MULTI_SZ) and `UM` and/or `KM`,
//!   each with `Image` (REG_SZ) and `<interface>\{Flags, Functions}`.
//!
//! `guest-dlls/bcrypt` reaches the registry through ntdll's `Nt*Key` calls
//! behind [`Registry`] and reads it at every call (no cache, D631 item 1);
//! this module holds the rules: the arguments and statuses of the 20
//! exports ([`ops`]), the resolution ([`resolve`]) and the nine query
//! blocks ([`block`]), every one as native run r1 of
//! `m9_bcrypt_config_probe` shows it (D635), host-tested against that run.
//! Configuration writes succeed as for an elevated administrator (D637).

extern crate alloc;

use alloc::vec::Vec;
use nt_types::Ptr;

pub mod block;
pub mod open;
pub mod ops;
pub mod resolve;

/// A name as the registry and the exports hold it: UTF-16 units, no NUL.
pub type W = Vec<u16>;

/// `CRYPT_LOCAL` and `CRYPT_DOMAIN`: the configuration tables.
pub const LOCAL: u32 = 1;
pub const DOMAIN: u32 = 2;

/// `CRYPT_UM`, `CRYPT_KM`, `CRYPT_MM` and `CRYPT_ANY`.
pub mod mode {
    pub const UM: u32 = 1;
    pub const KM: u32 = 2;
    pub const MM: u32 = 3;
    pub const ANY: u32 = 4;
}

/// `CRYPT_EXCLUSIVE`: the only configuration flag create and configure
/// take (r1 `ctx-configure-*`, `fn-configure-*`, D635 items 3 and 4).
pub const EXCLUSIVE: u32 = 1;
/// `CRYPT_ALL_FUNCTIONS` and `CRYPT_ALL_PROVIDERS` (BCryptResolveProviders).
pub const ALL_FUNCTIONS: u32 = 1;
pub const ALL_PROVIDERS: u32 = 2;
/// `CRYPT_PRIORITY_TOP` and `CRYPT_PRIORITY_BOTTOM`.
pub const PRIORITY_TOP: u32 = 0;
pub const PRIORITY_BOTTOM: u32 = u32::MAX;
/// `CRYPT_OVERWRITE` (BCryptRegisterProvider).
pub const OVERWRITE: u32 = 1;

/// REG_SZ, REG_BINARY, REG_DWORD, REG_MULTI_SZ.
pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;
pub const REG_BINARY: u32 = 3;
pub const REG_DWORD: u32 = 4;
pub const REG_MULTI_SZ: u32 = 7;

/// The key below which the configuration lives, as `NtOpenKey` takes it.
pub const ROOT: &str = r"\Registry\Machine\System\CurrentControlSet\Control\Cryptography";

/// The key and value names of the layout.
pub mod names {
    pub const CONFIGURATION: &str = "Configuration";
    pub const PROVIDERS: &str = "Providers";
    pub const LOCAL: &str = "Local";
    pub const DOMAIN: &str = "Domain";
    pub const DEFAULT: &str = "Default";
    pub const FLAGS: &str = "Flags";
    pub const FUNCTIONS: &str = "Functions";
    pub const PROPERTIES: &str = "Properties";
    pub const ALIASES: &str = "Aliases";
    pub const IMAGE: &str = "Image";
    pub const UM: &str = "UM";
    pub const KM: &str = "KM";
}

/// The interfaces the configuration functions take: 1 to 8 (bcrypt's
/// classes, KEM included) and 0x10001 to 0x10004 (NCrypt's key storage,
/// Schannel, signature and key protection identifiers); any other is
/// `STATUS_INVALID_PARAMETER` (r1 `fn-add-other if-0= if-9=`,
/// `enum-errors functions-if-*`, D635 item 4).
pub fn interface_ok(i: u32) -> bool {
    (1..=8).contains(&i) || (0x10001..=0x10004).contains(&i)
}

/// Every accepted interface, in the order an interface is inferred from a
/// function name ([`resolve`]).
pub const INTERFACES: [u32; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 0x10001, 0x10002, 0x10003, 0x10004];

/// An interface's key name: its identifier as eight hex digits
/// (`00000002`, `00010002`; r1 `registry-cfg-key Local/Default/00000002`).
pub fn interface_key(i: u32) -> W {
    const D: &[u8; 16] = b"0123456789ABCDEF";
    (0..8).map(|k| u16::from(D[((i >> (28 - 4 * k)) & 15) as usize])).collect()
}

/// The identifier an interface key names, if it is eight hex digits.
pub fn parse_interface_key(k: &[u16]) -> Option<u32> {
    if k.len() != 8 {
        return None;
    }
    k.iter().try_fold(0u32, |acc, &c| {
        let d = char::from_u32(u32::from(c))?.to_digit(16)?;
        Some(acc << 4 | d)
    })
}

/// `s` (ASCII) as units.
pub fn w(s: &str) -> W {
    s.encode_utf16().collect()
}

/// Names compare as the crate compares names ([`crate::names::same_folded`]):
/// case-insensitively in ASCII (r1 `ctx-create other-case=0xc0000035`,
/// `fn-add lowercase-bottom`, `registered-errors lowercase=0x0`).
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| crate::names::same_folded(x, y))
}

/// The index of `name` in `list` ([`same`]).
pub fn position(list: &[W], name: &[u16]) -> Option<usize> {
    list.iter().position(|x| same(x, name))
}

/// Place `name` in an ordered list: at index `pos` (past the end appends,
/// so `CRYPT_PRIORITY_BOTTOM` appends and `CRYPT_PRIORITY_TOP` is 0); a
/// name already present, in any case, is taken out first and the new
/// spelling inserted (r1 `fn-add`: `sha256-again-top`, `lowercase-bottom`,
/// `md5-at-1`, `sha1-at-100`; D635 item 4).
pub fn place(list: &mut Vec<W>, name: &[u16], pos: u32) {
    list.retain(|x| !same(x, name));
    let at = usize::try_from(pos).unwrap_or(usize::MAX).min(list.len());
    list.insert(at, name.to_vec());
}

/// REG_MULTI_SZ data: each string with its NUL, then one more NUL.
pub fn encode_multi(list: &[W]) -> Vec<u8> {
    let mut out = Vec::new();
    for s in list {
        for &u in s.iter().chain(&[0]) {
            out.extend_from_slice(&u.to_le_bytes());
        }
    }
    out.extend_from_slice(&[0, 0]);
    out
}

/// The strings of REG_MULTI_SZ data, up to the first empty one (an odd
/// trailing byte is ignored, a missing final NUL tolerated).
pub fn decode_multi(data: &[u8]) -> Vec<W> {
    let mut out = Vec::new();
    let mut cur = W::new();
    for c in data.as_chunks::<2>().0 {
        let u = u16::from_le_bytes(*c);
        if u != 0 {
            cur.push(u);
        } else if cur.is_empty() {
            break;
        } else {
            out.push(core::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// REG_SZ data: the string and its NUL.
pub fn encode_sz(s: &[u16]) -> Vec<u8> {
    s.iter().chain(&[0]).flat_map(|u| u.to_le_bytes()).collect()
}

/// A REG_SZ or REG_EXPAND_SZ value's string, up to its first NUL.
pub fn decode_sz(data: &[u8]) -> W {
    data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&u| u != 0).collect()
}

/// A REG_DWORD value's number; another type or size reads as 0.
pub fn decode_dword(ty: u32, data: &[u8]) -> u32 {
    match (ty, data) {
        (REG_DWORD, [a, b, c, d]) => u32::from_le_bytes([*a, *b, *c, *d]),
        _ => 0,
    }
}

/// The prefix registry as the configuration uses it: keys named by their
/// path of components below [`ROOT`]. bcrypt.dll implements it over ntdll's
/// `Nt*Key` calls, the host tests over a tree in memory. A status is an
/// NTSTATUS; a key that does not exist is `Err(`[`OBJECT_NAME_NOT_FOUND`]`)`.
pub trait Registry {
    /// The key's subkeys, in the registry's enumeration order.
    fn subkeys(&mut self, path: &[&[u16]]) -> Result<Vec<W>, u32>;
    /// The value `name` of the key (`None` when the key has no such value).
    fn get(&mut self, path: &[&[u16]], name: &[u16]) -> Result<Option<(u32, Vec<u8>)>, u32>;
    /// Create the key and every missing key above it.
    fn create(&mut self, path: &[&[u16]]) -> Result<(), u32>;
    /// Set a value of an existing key.
    fn set(&mut self, path: &[&[u16]], name: &[u16], ty: u32, data: &[u8]) -> Result<(), u32>;
    /// Delete a value (`Err(`[`OBJECT_NAME_NOT_FOUND`]`)` when absent).
    fn delete_value(&mut self, path: &[&[u16]], name: &[u16]) -> Result<(), u32>;
    /// The key's values (name, type, data), in the registry's order.
    fn values(&mut self, path: &[&[u16]]) -> Result<Vec<(W, u32, Vec<u8>)>, u32>;
    /// Delete the key and everything below it.
    fn delete_tree(&mut self, path: &[&[u16]]) -> Result<(), u32>;
    /// The Schannel cipher-suite policy's `Functions` value, `None` when
    /// the key or the value is absent: [`POLICY`]'s `Functions`, outside
    /// [`ROOT`] (D639 item 3).
    fn policy(&mut self) -> Result<Option<(u32, Vec<u8>)>, u32>;
    /// The key's last-write time (`KEY_BASIC_INFORMATION.LastWriteTime`),
    /// which orders registrations as 26100 lists them (D647 item 6); a
    /// registry without times answers 0 for every key.
    fn written(&mut self, _path: &[&[u16]]) -> Result<u64, u32> {
        Ok(0)
    }
}

/// The group policy key whose `Functions` orders Schannel's cipher suites
/// (D639 item 3), as `NtOpenKey` takes it.
pub const POLICY: &str = r"\Registry\Machine\SOFTWARE\Policies\Microsoft\Cryptography\Configuration\SSL\00010002";

/// `STATUS_OBJECT_NAME_NOT_FOUND`: what the registry answers for a key or
/// value that does not exist.
pub const OBJECT_NAME_NOT_FOUND: u32 = 0xC000_0034;

/// Does the key at `path` exist?
pub fn exists(r: &mut impl Registry, path: &[&[u16]]) -> Result<bool, u32> {
    match r.subkeys(path) {
        Ok(_) => Ok(true),
        Err(OBJECT_NAME_NOT_FOUND) => Ok(false),
        Err(e) => Err(e),
    }
}

/// The value `name` of the key at `path`, `None` when the key or the value
/// is absent.
pub fn get(r: &mut impl Registry, path: &[&[u16]], name: &str) -> Result<Option<(u32, Vec<u8>)>, u32> {
    match r.get(path, &w(name)) {
        Err(OBJECT_NAME_NOT_FOUND) => Ok(None),
        v => v,
    }
}

/// A REG_MULTI_SZ list value (empty when absent or of another type).
pub fn get_list(r: &mut impl Registry, path: &[&[u16]], name: &str) -> Result<Vec<W>, u32> {
    Ok(match get(r, path, name)? {
        Some((REG_MULTI_SZ, d)) => decode_multi(&d),
        _ => Vec::new(),
    })
}

/// Write a list value, or delete it when the list is empty (r1
/// `registry-fn-removed-* 00000002/SHA256 values=1`: the last provider's
/// removal leaves no `Providers` value).
pub fn put_list(r: &mut impl Registry, path: &[&[u16]], name: &str, list: &[W]) -> Result<(), u32> {
    if list.is_empty() {
        match r.delete_value(path, &w(name)) {
            Ok(()) | Err(OBJECT_NAME_NOT_FOUND) => Ok(()),
            Err(e) => Err(e),
        }
    } else {
        r.set(path, &w(name), REG_MULTI_SZ, &encode_multi(list))
    }
}

/// A key's `Flags` (0 when absent).
pub fn get_flags(r: &mut impl Registry, path: &[&[u16]]) -> Result<u32, u32> {
    Ok(get(r, path, names::FLAGS)?.map_or(0, |(t, d)| decode_dword(t, &d)))
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `CRYPT_CONTEXT_CONFIG` (mingw-w64's `bcrypt.h`), as a program passes
    /// it to `BCryptCreateContext` or `BCryptConfigureContext`: read field
    /// by field from the program's memory. `CRYPT_CONTEXT_FUNCTION_CONFIG`
    /// has the same layout ([`CryptContextFunctionConfig`]). The query
    /// blocks [`block::config`] builds are these 8 bytes (D688 rule 12:
    /// written as bytes through `Plain`), `reserved` the kind's constant.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptContextConfig {
        pub flags: u32 = 0,
        pub reserved: u32 = 4,
    }
}

/// `CRYPT_CONTEXT_FUNCTION_CONFIG`: `dwFlags`, `dwReserved`, as
/// [`CryptContextConfig`].
pub type CryptContextFunctionConfig = CryptContextConfig;

nt_types::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `CRYPT_PROVIDER_REG` (mingw-w64's `bcrypt.h`) as a program passes it
    /// to `BCryptRegisterProvider`, read field by field from its memory into
    /// a [`Registration`]. [`block::registration`] builds the same layout
    /// as bytes (`Plain`), its pointers offsets into the block.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptProviderReg {
        pub c_aliases: u32 = 0 | 0x0,
        /// The SDK's padding before the alias array: 26100's blocks hold
        /// [`block::constant::REGISTRATION`] there (r1 `words=`, D635 item
        /// 5); never read from a program's registration.
        pub constant: block::Constant = 4 | 0x4,
        /// An array of `c_aliases` string pointers.
        pub rgpsz_aliases: Ptr = 8 | 0x4,
        /// A [`CryptImageReg`], or NULL.
        pub um: Ptr = 16 | 0x8,
        pub km: Ptr = 24 | 0xc,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 0xc, plain)]
    /// `CRYPT_IMAGE_REG` (mingw-w64's `bcrypt.h`), read into an [`Image`];
    /// [`block::registration`] builds it as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptImageReg {
        pub image: Ptr = 0 | 0x0,
        pub c_interfaces: u32 = 8 | 0x4,
        /// An array of `c_interfaces` [`CryptInterfaceReg`] pointers.
        pub rgp_interfaces: Ptr = 16 | 0x8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 0x10, plain)]
    /// `CRYPT_INTERFACE_REG` (mingw-w64's `bcrypt.h`), read into an
    /// [`Interface`]; [`block::registration`] builds it as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptInterfaceReg {
        pub interface: u32 = 0 | 0x0,
        pub flags: u32 = 4 | 0x4,
        pub c_functions: u32 = 8 | 0x8,
        /// An array of `c_functions` string pointers.
        pub rgpsz_functions: Ptr = 16 | 0xc,
    }
}

/// A provider registration (`CRYPT_PROVIDER_REG`), as a program passes it
/// to `BCryptRegisterProvider` or the registry holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registration {
    pub aliases: Vec<W>,
    pub um: Option<Image>,
    pub km: Option<Image>,
}

/// One image of a registration (`CRYPT_IMAGE_REG`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    pub image: W,
    pub interfaces: Vec<Interface>,
}

/// One interface of an image (`CRYPT_INTERFACE_REG`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Interface {
    pub id: u32,
    pub flags: u32,
    pub functions: Vec<W>,
}

impl Image {
    /// The interface `id`.
    pub fn interface(&self, id: u32) -> Option<&Interface> {
        self.interfaces.iter().find(|i| i.id == id)
    }
}

impl Registration {
    /// The image of mode `UM` or `KM`.
    pub fn image(&self, m: u32) -> Option<&Image> {
        if m == mode::KM { self.km.as_ref() } else { self.um.as_ref() }
    }
}

/// `BCryptSetAuditingInterface`'s answer, for NULL and for a table alike:
/// `STATUS_PRIVILEGE_NOT_HELD`, the table never called (r1 `audit-set
/// null=0xc0000061`, `audit-set-table`, `audit-ops-with-table stubs=-`;
/// D635 item 10). That is the elevated administrator's answer, whom
/// minwine's processes are (D637); a caller holding the privilege is
/// unobserved.
pub fn set_auditing_interface() -> u32 {
    crate::status::PRIVILEGE_NOT_HELD
}
