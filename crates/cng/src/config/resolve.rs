//! `BCryptResolveProviders` (D631 items 3 and 4, D635 item 7): which
//! providers, with which images, serve a function in a context.
//!
//! - **Arguments.** The mode is `CRYPT_UM`, `CRYPT_KM` or `CRYPT_MM`
//!   (`CRYPT_ANY` and others `STATUS_INVALID_PARAMETER`, r1 `resolve-mode-*`);
//!   the flags within `CRYPT_ALL_FUNCTIONS | CRYPT_ALL_PROVIDERS`
//!   (`resolve-flags-4`, `-ffff`); a NULL, empty or any-case `Default`
//!   context is `Default`, an unknown one `STATUS_NOT_FOUND`
//!   (`resolve-ctx-*`); interface 0 is inferred from the function, and with
//!   no function, like interface 9, is `STATUS_INVALID_PARAMETER`
//!   (`resolve-if0-*`, `resolve-if9`, `resolve-all-um`); an empty function
//!   is none (`resolve-fn-empty`); the provider filter compares in any case
//!   (`resolve-prov-*`).
//! - **A function's providers.** The context's function key's `Providers`,
//!   then (outside `Default`) `Default`'s, then the registered providers
//!   whose image lists the function under the interface, in the registry's
//!   order, each provider once (`provider-resolve sha256-default`,
//!   `registered-only`, `resolve-if-ksp-all`, `fn-resolve`); a function key
//!   with `CRYPT_EXCLUSIVE` ends the list at its own providers (r2
//!   `r2-resolve-steps provider-removed=0xc0000225`, D639 item 3); a provider
//!   without the mode's image is left out. The answer spells the function
//!   as the source holds it (`resolve-fn-lowercase`: `SHA256`) and the
//!   provider as its registration's key.
//! - **Functions.** The named one; with none, the context's list then
//!   `Default`'s, each once, and the first that has a provider unless
//!   `CRYPT_ALL_FUNCTIONS` (`fn-resolve all-hash`, `resolve-all-hash`); a
//!   function no provider serves is left out (`MinwineNoSuchAlg`).
//! - **The answer.** The first provider of each function, or every one
//!   with `CRYPT_ALL_PROVIDERS`; `pUM` with `CRYPT_UM` and `CRYPT_MM`, `pKM`
//!   with `CRYPT_KM` and `CRYPT_MM`, each image with its interface's
//!   flags. None at all is `STATUS_NOT_FOUND`.
//!
//! - **Properties.** Each reference carries the function key's properties
//!   (the context's key, else `Default`'s) as `CRYPT_PROPERTY_REF`s (r2
//!   `r2-resolve-aes props=1 prop=...KeyLength:4:...`, D639 item 3).
//! - **Schannel.** Interface 0x10002's function list is the policy's when
//!   one is set ([`super::ops::functions`], D639 item 3).
//!
//! Not reproduced: r1's and r2's `fn-resolve sha256=0xc000003e` (a listed
//! function whose key has the exclusive flag, a provider and a property, in
//! a context other than `Default`), which r2's step-by-step build of the
//! same state (`r2-resolve-steps`) never answers; minwine answers it as any
//! other (D639 item 3, a recorded difference).

extern crate alloc;

use super::block::{self, Block, ImageRef, Reference};
use super::ops::{Path, context_or_default, context_path, functions, registrations_by_time};
use super::{
    ALL_FUNCTIONS, ALL_PROVIDERS, EXCLUSIVE, INTERFACES, Registration, Registry, W, exists, get_flags, get_list,
    interface_key, interface_ok, mode, names, position, same, w,
};
use crate::status::*;
use alloc::vec;
use alloc::vec::Vec;

/// The arguments of one resolution, as bcrypt.dll read them.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    pub context: Option<&'a [u16]>,
    pub interface: u32,
    pub function: Option<&'a [u16]>,
    pub provider: Option<&'a [u16]>,
    pub mode: u32,
    pub flags: u32,
}

/// A context's key for function `f` under `iface`, found in any case.
struct FunctionKey {
    /// The key's own spelling.
    name: W,
    providers: Vec<W>,
    exclusive: bool,
    /// The `Properties` values, in the registry's order.
    properties: Vec<(W, Vec<u8>)>,
}

/// The function key under `iface` of the context at `ctx` whose name is
/// `f` in any case.
fn function_key(r: &mut impl Registry, ctx: &Path, iface: u32, f: &[u16]) -> Result<Option<FunctionKey>, u32> {
    let ip = ctx.join(&[&interface_key(iface)]);
    let subs = match r.subkeys(&ip.parts()) {
        Ok(s) => s,
        Err(super::OBJECT_NAME_NOT_FOUND) => return Ok(None),
        Err(e) => return Err(e),
    };
    let Some(k) = subs.into_iter().find(|k| same(k, f)) else { return Ok(None) };
    let kp = ip.join(&[&k]);
    let providers = get_list(r, &kp.parts(), names::PROVIDERS)?;
    let exclusive = get_flags(r, &kp.parts())? & EXCLUSIVE != 0;
    let properties = match r.values(&kp.join(&[&w(names::PROPERTIES)]).parts()) {
        Ok(v) => v.into_iter().map(|(n, _, d)| (n, d)).collect(),
        Err(super::OBJECT_NAME_NOT_FOUND) => Vec::new(),
        Err(e) => return Err(e),
    };
    Ok(Some(FunctionKey { name: k, providers, exclusive, properties }))
}

/// One provider candidate for a function: the function as its source
/// spells it, the provider's name.
type Candidate = (W, W);

/// A function key's properties: name and value, in the registry's order.
type Properties = Vec<(W, Vec<u8>)>;

/// The candidates for `f`, and the properties its references carry: the
/// context's function key's providers, then (outside `Default`)
/// `Default`'s, then the registrations that list `f`, each provider once.
/// A key with `CRYPT_EXCLUSIVE` ends the list there (r2 `r2-resolve-steps
/// provider-removed=0xc0000225`: an exclusive key without providers
/// resolves to nothing; D639 item 3). The properties are those of the
/// first key found, the context's then `Default`'s (r2 `r2-resolve-aes ...
/// prop=...KeyLength`).
fn candidates(
    r: &mut impl Registry,
    ctx: &Path,
    is_default: bool,
    iface: u32,
    f: &[u16],
    regs: &[(W, Registration)],
) -> Result<(Vec<Candidate>, Properties), u32> {
    let mut out = Vec::new();
    let mut properties = None;
    let mut keys = vec![ctx.clone()];
    if !is_default {
        keys.push(context_path(names::LOCAL, &w(names::DEFAULT)));
    }
    let mut exclusive = false;
    for k in &keys {
        let Some(key) = function_key(r, k, iface, f)? else { continue };
        out.extend(key.providers.iter().map(|p| (key.name.clone(), p.clone())));
        properties.get_or_insert(key.properties);
        if key.exclusive {
            exclusive = true;
            break;
        }
    }
    if !exclusive {
        for (name, reg) in regs {
            let listed = [reg.um.as_ref(), reg.km.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(|img| img.interface(iface))
                .find_map(|i| i.functions.iter().find(|x| same(x, f)));
            if let Some(spelled) = listed {
                out.push((spelled.clone(), name.clone()));
            }
        }
    }
    let mut seen: Vec<W> = Vec::new();
    out.retain(|(_, p)| {
        if position(&seen, p).is_some() {
            false
        } else {
            seen.push(p.clone());
            true
        }
    });
    Ok((out, properties.unwrap_or_default()))
}

/// The image reference of `reg`'s image of mode `m` for `iface`.
fn image_ref(reg: &Registration, m: u32, iface: u32) -> Option<ImageRef> {
    let img = reg.image(m)?;
    Some(ImageRef { image: img.image.clone(), flags: img.interface(iface).map_or(0, |i| i.flags) })
}

/// The references for function `f` under `iface`.
#[allow(clippy::too_many_arguments)]
fn references_for(
    r: &mut impl Registry,
    ctx: &Path,
    is_default: bool,
    iface: u32,
    f: &[u16],
    regs: &[(W, Registration)],
    q: &Request<'_>,
) -> Result<Vec<Reference>, u32> {
    let mut out = Vec::new();
    let (found, properties) = candidates(r, ctx, is_default, iface, f, regs)?;
    for (spelled, p) in found {
        if q.provider.is_some_and(|want| !same(want, &p)) {
            continue;
        }
        let Some((key, reg)) = regs.iter().find(|(k, _)| same(k, &p)) else { continue };
        let um = if q.mode != mode::KM { image_ref(reg, mode::UM, iface) } else { None };
        let km = if q.mode != mode::UM { image_ref(reg, mode::KM, iface) } else { None };
        let complete = match q.mode {
            mode::UM => um.is_some(),
            mode::KM => km.is_some(),
            _ => um.is_some() && km.is_some(),
        };
        if !complete {
            continue;
        }
        out.push(Reference {
            interface: iface,
            function: spelled,
            provider: key.clone(),
            properties: properties.clone(),
            um,
            km,
        });
        if q.flags & ALL_PROVIDERS == 0 {
            break;
        }
    }
    Ok(out)
}

/// The first checks: the mode is `CRYPT_UM`, `CRYPT_KM` or `CRYPT_MM` and
/// the flags within `CRYPT_ALL_FUNCTIONS | CRYPT_ALL_PROVIDERS`. A failure
/// past them sets `*pcbBuffer` to 384 when allocating, one of them does not
/// ([`super::ops::Query::failure_sets_size`]).
pub fn mode_and_flags_ok(m: u32, flags: u32) -> bool {
    (mode::UM..=mode::MM).contains(&m) && flags & !(ALL_FUNCTIONS | ALL_PROVIDERS) == 0
}

/// `BCryptResolveProviders(pszContext, dwInterface, pszFunction,
/// pszProvider, dwMode, dwFlags, ...)`'s block.
pub fn resolve(r: &mut impl Registry, q: &Request<'_>) -> Result<Block, u32> {
    references(r, q).map(|refs| block::references(&refs))
}

/// The references [`resolve`] answers.
pub fn references(r: &mut impl Registry, q: &Request<'_>) -> Result<Vec<Reference>, u32> {
    if !mode_and_flags_ok(q.mode, q.flags) {
        return Err(INVALID_PARAMETER);
    }
    let function = q.function.filter(|f| !f.is_empty());
    if (q.interface != 0 && !interface_ok(q.interface)) || (q.interface == 0 && function.is_none()) {
        return Err(INVALID_PARAMETER);
    }
    let name = context_or_default(q.context);
    let is_default = same(&name, &w(names::DEFAULT));
    let ctx = context_path(names::LOCAL, &name);
    if !exists(r, &ctx.parts())? {
        return Err(NOT_FOUND);
    }
    let regs = registrations_by_time(r)?;
    let ifaces: Vec<u32> = if q.interface == 0 { INTERFACES.to_vec() } else { vec![q.interface] };
    for iface in ifaces {
        let functions: Vec<W> = match function {
            Some(f) => vec![f.to_vec()],
            None => {
                let mut l = functions(r, &ctx.join(&[&interface_key(iface)]), iface)?;
                if !is_default {
                    let d = context_path(names::LOCAL, &w(names::DEFAULT));
                    l.extend(functions(r, &d.join(&[&interface_key(iface)]), iface)?);
                }
                let mut seen: Vec<W> = Vec::new();
                l.retain(|f| {
                    if position(&seen, f).is_some() {
                        false
                    } else {
                        seen.push(f.clone());
                        true
                    }
                });
                l
            }
        };
        let mut refs = Vec::new();
        for f in &functions {
            let found = references_for(r, &ctx, is_default, iface, f, &regs, q)?;
            if found.is_empty() {
                continue;
            }
            refs.extend(found);
            if function.is_none() && q.flags & ALL_FUNCTIONS == 0 {
                break;
            }
        }
        if !refs.is_empty() {
            return Ok(refs);
        }
    }
    Err(NOT_FOUND)
}
