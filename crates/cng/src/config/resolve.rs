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
//!   `registered-only`, `resolve-if-ksp-all`, `fn-resolve`); a provider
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
//! Not reproduced (to check in r2, D635 item 12): r1's `fn-resolve
//! sha256=0xc000003e`, one resolution of a listed function with the
//! exclusive flag and a property in a context other than `Default`;
//! minwine answers it as any other. Properties are never part of the
//! answer ([`super::block::references`]).

extern crate alloc;

use super::block::{self, Block, ImageRef, Reference};
use super::ops::{Path, context_or_default, context_path, registrations};
use super::{
    ALL_FUNCTIONS, ALL_PROVIDERS, INTERFACES, Registration, Registry, W, exists, get_list, interface_key, interface_ok,
    mode, names, position, same, w,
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

/// The function key under `iface` of the context at `ctx` whose name is
/// `f` in any case: its spelling and its `Providers`.
fn context_providers(r: &mut impl Registry, ctx: &Path, iface: u32, f: &[u16]) -> Result<Vec<(W, W)>, u32> {
    let ip = ctx.join(&[&interface_key(iface)]);
    let subs = match r.subkeys(&ip.parts()) {
        Ok(s) => s,
        Err(super::OBJECT_NAME_NOT_FOUND) => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let Some(k) = subs.into_iter().find(|k| same(k, f)) else { return Ok(Vec::new()) };
    let list = get_list(r, &ip.join(&[&k]).parts(), names::PROVIDERS)?;
    Ok(list.into_iter().map(|p| (k.clone(), p)).collect())
}

/// The candidates for `f`: (function spelling, provider name).
fn candidates(
    r: &mut impl Registry,
    ctx: &Path,
    is_default: bool,
    iface: u32,
    f: &[u16],
    regs: &[(W, Registration)],
) -> Result<Vec<(W, W)>, u32> {
    let mut out = context_providers(r, ctx, iface, f)?;
    if !is_default {
        let d = context_path(names::LOCAL, &w(names::DEFAULT));
        out.extend(context_providers(r, &d, iface, f)?);
    }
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
    let mut seen: Vec<W> = Vec::new();
    out.retain(|(_, p)| {
        if position(&seen, p).is_some() {
            false
        } else {
            seen.push(p.clone());
            true
        }
    });
    Ok(out)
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
    for (spelled, p) in candidates(r, ctx, is_default, iface, f, regs)? {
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
        out.push(Reference { interface: iface, function: spelled, provider: key.clone(), um, km });
        if q.flags & ALL_PROVIDERS == 0 {
            break;
        }
    }
    Ok(out)
}

/// `BCryptResolveProviders(pszContext, dwInterface, pszFunction,
/// pszProvider, dwMode, dwFlags, ...)`'s block.
pub fn resolve(r: &mut impl Registry, q: &Request<'_>) -> Result<Block, u32> {
    if !(mode::UM..=mode::MM).contains(&q.mode) || q.flags & !(ALL_FUNCTIONS | ALL_PROVIDERS) != 0 {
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
    let regs = registrations(r)?;
    let ifaces: Vec<u32> = if q.interface == 0 { INTERFACES.to_vec() } else { vec![q.interface] };
    for iface in ifaces {
        let functions: Vec<W> = match function {
            Some(f) => vec![f.to_vec()],
            None => {
                let mut l = get_list(r, &ctx.join(&[&interface_key(iface)]).parts(), names::FUNCTIONS)?;
                if !is_default {
                    let d = context_path(names::LOCAL, &w(names::DEFAULT));
                    l.extend(get_list(r, &d.join(&[&interface_key(iface)]).parts(), names::FUNCTIONS)?);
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
            return Ok(block::references(&refs));
        }
    }
    Err(NOT_FOUND)
}
