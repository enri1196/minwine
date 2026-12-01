//! `BCryptOpenAlgorithmProvider` and `BCryptEnumProviders` following the
//! configuration (D639 item 5; named extensions of Task 35's rows, D630
//! item 3): which provider an open goes to, and what opening through a
//! registered provider other than the primitive provider answers.
//!
//! - **A named provider.** The primitive provider by any case of its name
//!   keeps Task 35's path (bcrypt.dll itself). Another name or alias of a
//!   registration has its `UM\Image` loaded through ntdll's loader
//!   ([`Loader`]): its file name from the guest's system directory,
//!   whatever directory it gives ([`file_name`], D643; router probe r1),
//!   and its interface's `Get*Interface` export looked up
//!   ([`open_registered`]). An unknown name, or a registration that does
//!   not list the algorithm ([`serves`]), is `STATUS_NOT_FOUND`.
//! - **The router** (slice 3, D641): an image with the export is driven
//!   through its table ([`Loader::route`]): the open's status is the
//!   router's.
//! - **No name.** The providers of `Default`'s resolution of the algorithm,
//!   in order ([`order`]); the first that opens wins, any failure of a
//!   provider passed over (D641 item 7) but a refused open-time property,
//!   which ends the open (D645 item 7); a provider that opened is the
//!   process's choice for the algorithm from then on; else the first
//!   failure's status (r1 `precedence-add open-null=0x0` past an absent
//!   image, `provider-open pfn-null=0xc0000135` when only that one serves
//!   the algorithm; r2 `r2-open-* unnamed=0x0`).
//! - **Enumeration.** `BCryptEnumProviders(alg)` answers the same order's
//!   names, each once (r1 `provider-open enum-sha256=...:2:Microsoft
//!   Primitive Provider:Minwine Probe Provider`, `precedence-add
//!   enum=...Minwine...:Microsoft...`).
//!
//! Where the configuration knows nothing of the algorithm (a resolution
//! `STATUS_NOT_FOUND`), bcrypt.dll keeps Task 35's answer: the primitive
//! provider for an advertised algorithm, `STATUS_NOT_FOUND` otherwise.

extern crate alloc;

use super::ops::{Path, context_path, read_registration, registrations, registrations_by_time};
use super::resolve::{self, Request};
use super::{ALL_PROVIDERS, Registration, Registry, W, get_list, interface_key, mode, names, same, w};
use crate::status::*;
use alloc::vec::Vec;

/// `STATUS_ENTRYPOINT_NOT_FOUND`: the image has no table for the
/// interface (r2 `r2-open-bare-no-tables named=0xc0000139`, by bare name
/// and full path).
pub const ENTRYPOINT_NOT_FOUND: u32 = 0xC000_0139;

/// The primitive provider's name (Task 35's provider, bcrypt.dll itself).
pub const PRIMITIVE: &str = crate::tables::PROVIDER;

/// ntdll's loader as an open uses it, and the router's open (D641).
pub trait Loader {
    /// `LdrLoadDll` of the file `name` in the guest's system directory
    /// ([`file_name`], D643): the module, or the loader's status.
    fn load(&mut self, name: &[u16]) -> Result<u64, u32>;
    /// The address of the module's export `name` (`LdrGetProcedureAddress`),
    /// if it has one.
    fn export(&mut self, module: u64, name: &str) -> Option<u64>;
    /// `LdrUnloadDll`.
    fn unload(&mut self, module: u64);
    /// The router's open (D641 item 2): `Get*Interface` at `f` for `iface`
    /// with the registered `provider` name and `alg`, the table checked, the
    /// algorithm opened through it and its wrapper handed out. The module's
    /// load reference is the router's whatever the outcome (D644 item 4);
    /// the status.
    fn route(&mut self, module: u64, f: u64, iface: u32, provider: &[u16], alg: &[u16]) -> Outcome;
    /// The provider this process's first successful open of `alg` with no
    /// name chose, if any (D645 item 7).
    fn chosen(&mut self, alg: &[u16]) -> Option<W>;
    /// Record that choice.
    fn choose(&mut self, alg: &[u16], provider: &[u16]);
}

/// An open through one registered provider: its status, and whether an
/// open with no name stops there (a refused open-time property, D645 item
/// 7) instead of trying the next provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub status: u32,
    pub stop: bool,
}

impl Outcome {
    pub fn of(status: u32) -> Outcome {
        Outcome { status, stop: false }
    }
}

/// The file a registration's `UM\Image` names (D643): its last path
/// component, which is loaded from the guest's system directory whatever
/// directory the registration gives. `CRYPT_IMAGE_REG`'s Learn page says
/// `pszImage` "contains only the file name of the provider module"; config
/// probe r2 loads `version.dll` by bare name and as
/// `<System32>\version.dll` (`r2-open-*-no-tables named=0xc0000139`) but
/// not `<System32>\version.dll.absent` (0xC0000135); router probe r1 does
/// not load an image registered by its full path in the program's own
/// directory (`hash-open-exact st=0xc0000135`).
pub fn file_name(image: &[u16]) -> &[u16] {
    let cut = image.iter().rposition(|&c| c == u16::from(b'\\') || c == u16::from(b'/')).map_or(0, |i| i + 1);
    &image[cut..]
}

/// The `Get*Interface` export of an interface (`bcrypt_provider.h`, D633,
/// D636 item 1). Interface 8 (KEM) has no table in the header.
pub fn table_export(iface: u32) -> Option<&'static str> {
    Some(match iface {
        1 => "GetCipherInterface",
        2 => "GetHashInterface",
        3 => "GetAsymmetricEncryptionInterface",
        4 => "GetSecretAgreementInterface",
        5 => "GetSignatureInterface",
        6 => "GetRngInterface",
        7 => "GetKeyDerivationInterface",
        _ => return None,
    })
}

/// Is `name` the primitive provider's, in any case?
pub fn is_primitive(name: &[u16]) -> bool {
    same(name, &w(PRIMITIVE))
}

/// The registration a provider name or alias names (any case), its key's
/// spelling first.
pub fn named(r: &mut impl Registry, name: &[u16]) -> Result<Option<(W, Registration)>, u32> {
    let all = registrations(r)?;
    let found = all
        .iter()
        .position(|(k, _)| same(k, name))
        .or_else(|| all.iter().position(|(_, reg)| reg.aliases.iter().any(|a| same(a, name))));
    Ok(found.map(|i| all.into_iter().nth(i).expect("index")))
}

/// The interface a registration serves algorithm `alg` under: `class` when
/// the algorithm is advertised, else the first interface of its user-mode
/// image that lists the name.
pub fn interface_of(reg: &Registration, alg: &[u16], class: Option<u32>) -> Option<u32> {
    class
        .or_else(|| reg.um.as_ref()?.interfaces.iter().find(|i| i.functions.iter().any(|f| same(f, alg))).map(|i| i.id))
}

/// Does registration `reg`'s user-mode image list `alg` under its
/// interface? A named provider that does not is `STATUS_NOT_FOUND` before
/// any image is loaded: Task 35's matrix (native run r7) answers every
/// algorithm opened through "Microsoft Platform Crypto Provider", which is
/// registered for key storage only, `STATUS_NOT_FOUND`
/// (`m9_bcrypt_object`'s `pcp=0xc0000225`), while r1's provider, which
/// lists SHA256, gets its image's loader status. Whether 26100 asks for the
/// interface alone or for the name in its list is not observed; minwine
/// asks for the name, as the resolution does.
pub fn serves(reg: &Registration, alg: &[u16], class: Option<u32>) -> bool {
    let Some(i) = interface_of(reg, alg, class) else { return false };
    reg.um.as_ref().and_then(|u| u.interface(i)).is_some_and(|f| f.functions.iter().any(|x| same(x, alg)))
}

/// Opening `alg` under `iface` through registration `reg`, registered as
/// `name` (D639 item 5, D641 item 2): the loader's failure unchanged
/// (`STATUS_DLL_NOT_FOUND` for an absent image, r1 `provider-open`, r2
/// `r2-open-full-absent`); no table export `STATUS_ENTRYPOINT_NOT_FOUND`;
/// with the export, the router's open ([`Loader::route`]). A module without
/// the export is unloaded again; one with it stays loaded for the process
/// (D644 item 4).
pub fn open_registered(
    loader: &mut impl Loader,
    name: &[u16],
    reg: &Registration,
    alg: &[u16],
    iface: Option<u32>,
) -> Outcome {
    let Some(um) = reg.um.as_ref() else { return Outcome::of(NOT_FOUND) };
    let module = match loader.load(file_name(&um.image)) {
        Ok(m) => m,
        Err(e) => return Outcome::of(e),
    };
    let found = iface.and_then(|i| Some((i, loader.export(module, table_export(i)?)?)));
    match found {
        // The module is the router's now (D644 item 4, D645 item 6).
        Some((i, f)) => loader.route(module, f, i, name, alg),
        None => {
            loader.unload(module);
            Outcome::of(ENTRYPOINT_NOT_FOUND)
        }
    }
}

/// The providers `Default` resolves `alg` to (interface `iface`, 0 to infer
/// it), in order, each once; `STATUS_NOT_FOUND` when the configuration
/// knows nothing of it.
pub fn order(r: &mut impl Registry, iface: u32, alg: &[u16]) -> Result<Vec<W>, u32> {
    let q = Request {
        context: None,
        interface: iface,
        function: Some(alg),
        provider: None,
        mode: mode::UM,
        flags: ALL_PROVIDERS,
    };
    let refs = resolve::references(r, &q)?;
    let mut out: Vec<W> = Vec::new();
    for x in refs {
        if !out.iter().any(|p| same(p, &x.provider)) {
            out.push(x.provider);
        }
    }
    Ok(out)
}

/// The quick answer for an open with no provider name: does `Default`'s
/// key for `alg` under `iface` list the primitive provider first? Then the
/// open is Task 35's without reading the registrations (the seeded
/// configuration's every algorithm).
pub fn primitive_first(r: &mut impl Registry, iface: u32, alg: &[u16]) -> Result<bool, u32> {
    let p: Path = context_path(names::LOCAL, &w(names::DEFAULT)).join(&[&interface_key(iface), alg]);
    let list = get_list(r, &p.parts(), names::PROVIDERS)?;
    Ok(list.first().is_some_and(|f| is_primitive(f)))
}

/// One provider of [`order`] opened: `None` for the primitive provider
/// (bcrypt.dll opens it), else the status of [`open_registered`].
pub fn open_one(
    r: &mut impl Registry,
    loader: &mut impl Loader,
    provider: &[u16],
    alg: &[u16],
    class: Option<u32>,
) -> Result<Option<Outcome>, u32> {
    if is_primitive(provider) {
        return Ok(None);
    }
    let reg = read_registration(r, provider)?;
    Ok(Some(open_registered(loader, provider, &reg, alg, interface_of(&reg, alg, class))))
}

/// `BCryptOpenAlgorithmProvider` after its argument checks: `alg` (its
/// class when advertised), the provider name if given; `primitive` opens
/// through the primitive provider (Task 35's path, which allocates the
/// handle) and gives its status. The status of the open.
pub fn open_algorithm(
    r: &mut impl Registry,
    loader: &mut impl Loader,
    alg: &[u16],
    provider: Option<&[u16]>,
    class: Option<u32>,
    mut primitive: impl FnMut() -> u32,
) -> u32 {
    if let Some(p) = provider {
        if is_primitive(p) {
            return primitive();
        }
        return match named(r, p) {
            Ok(Some((key, reg))) if serves(&reg, alg, class) => {
                open_registered(loader, &key, &reg, alg, interface_of(&reg, alg, class)).status
            }
            Ok(_) => NOT_FOUND,
            Err(e) => e,
        };
    }
    let iface = class.unwrap_or(0);
    if class.is_some() && primitive_first(r, iface, alg).unwrap_or(false) {
        return primitive();
    }
    // The process's earlier choice (D645 item 7: r3 `unnamed-cache-open-2`).
    if let Some(p) = loader.chosen(alg) {
        return match open_one(r, loader, &p, alg, class) {
            Ok(None) => primitive(),
            Ok(Some(o)) => o.status,
            Err(e) => e,
        };
    }
    let providers = match order(r, iface, alg) {
        Ok(o) if !o.is_empty() => o,
        _ => return primitive(),
    };
    let mut first = None;
    for p in providers {
        let o = match open_one(r, loader, &p, alg, class) {
            Ok(None) => Outcome::of(primitive()),
            Ok(Some(o)) => {
                if o.status == SUCCESS {
                    loader.choose(alg, &p);
                }
                o
            }
            Err(e) => Outcome::of(e),
        };
        if o.status == SUCCESS {
            return SUCCESS;
        }
        if o.stop {
            return o.status;
        }
        first.get_or_insert(o.status);
    }
    first.unwrap_or(NOT_FOUND)
}

/// `BCryptEnumProviders(alg)`'s names when the configuration resolves the
/// algorithm ([`order`]); `None` keeps Task 35's answer.
pub fn enum_names(r: &mut impl Registry, alg: &[u16], class: Option<u32>) -> Option<Vec<W>> {
    order(r, class.unwrap_or(0), alg).ok().filter(|o| !o.is_empty())
}

/// The algorithms registered providers list for the operations of `mask`
/// (0: all) that Task 35's list lacks, each once, with its class, in the
/// registrations' order (D645 item 8: r3 `setup-enum algorithms=0x0:19
/// toy=yes`; where 26100 puts them and with which flags is to check).
pub fn registered_algorithms(r: &mut impl Registry, mask: u32) -> Vec<(W, u32)> {
    let mut out: Vec<(W, u32)> = Vec::new();
    let Ok(all) = registrations_by_time(r) else { return out };
    for (_, reg) in all {
        let Some(um) = reg.um else { continue };
        for i in um.interfaces {
            if !(1..=8).contains(&i.id) || (mask != 0 && mask >> (i.id - 1) & 1 == 0) {
                continue;
            }
            for f in i.functions {
                let known = crate::tables::ALGS.iter().any(|a| same(&w(a.name), &f));
                if !known && !out.iter().any(|(n, _)| same(n, &f)) {
                    out.push((f, i.id));
                }
            }
        }
    }
    out
}
