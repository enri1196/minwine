//! The configuration exports' rules over a [`Registry`] (D635 items 3 to 6,
//! D637): each function takes the arguments as bcrypt.dll read them from
//! the program (`None` for a NULL pointer) and changes or reads the
//! registry; the queries return a [`Block`] that [`deliver`] hands out in
//! the three sizing forms.

extern crate alloc;

use super::block::{self, Block, constant};
use super::{
    EXCLUSIVE, Image, Interface, OBJECT_NAME_NOT_FOUND, OVERWRITE, REG_BINARY, REG_DWORD, REG_SZ, Registration,
    Registry, W, decode_sz, encode_sz, exists, get, get_flags, get_list, interface_key, interface_ok, mode, names,
    parse_interface_key, place, position, put_list, same, w,
};
use crate::status::*;
use alloc::vec;
use alloc::vec::Vec;

/// The longest context name: a registry key name's limit (Microsoft Learn,
/// "Registry element size limits": 255 characters). r1 `ctx-create-errors
/// long-name=0xc000000d` (315 characters).
pub const MAX_CONTEXT_NAME: usize = 255;

/// A path below [`super::ROOT`].
#[derive(Clone, Debug)]
pub struct Path(Vec<W>);

impl Path {
    pub fn of(parts: &[&[u16]]) -> Path {
        Path(parts.iter().map(|p| p.to_vec()).collect())
    }
    /// This path with `more` appended.
    pub fn join(&self, more: &[&[u16]]) -> Path {
        let mut v = self.0.clone();
        v.extend(more.iter().map(|p| p.to_vec()));
        Path(v)
    }
    pub fn parts(&self) -> Vec<&[u16]> {
        self.0.iter().map(|p| &p[..]).collect()
    }
}

/// The table's key name: `CRYPT_LOCAL` or `CRYPT_DOMAIN`; any other table
/// is `STATUS_INVALID_PARAMETER` (r1 `enum-contexts-table`,
/// `ctx-create-errors table-0= table-3=`).
pub fn table_name(table: u32) -> Result<&'static str, u32> {
    match table {
        super::LOCAL => Ok(names::LOCAL),
        super::DOMAIN => Ok(names::DOMAIN),
        _ => Err(INVALID_PARAMETER),
    }
}

/// A context name as the exports other than create and delete read it:
/// NULL or empty is `Default` (r1 `enum-errors cfg-null= cfg-empty=`,
/// `ctx-configure-errors null-name=0x0`, `resolve-ctx-empty`; D635 item 3).
pub fn context_or_default(name: Option<&[u16]>) -> W {
    match name {
        Some(n) if !n.is_empty() => n.to_vec(),
        _ => w(names::DEFAULT),
    }
}

/// `Configuration\<table>\<context>`.
pub fn context_path(table: &str, ctx: &[u16]) -> Path {
    Path::of(&[&w(names::CONFIGURATION), &w(table), ctx])
}

/// The context's key, `STATUS_NOT_FOUND` when it does not exist.
fn context(r: &mut impl Registry, table: u32, ctx: Option<&[u16]>) -> Result<Path, u32> {
    let p = context_path(table_name(table)?, &context_or_default(ctx));
    if exists(r, &p.parts())? { Ok(p) } else { Err(NOT_FOUND) }
}

/// The checks of a context configuration: `CRYPT_EXCLUSIVE` or nothing;
/// `dwReserved` is ignored (r1 `ctx-configure-reserved st=0x0`).
fn config_flags(cfg: (u32, u32)) -> Result<u32, u32> {
    if cfg.0 & !EXCLUSIVE != 0 { Err(INVALID_PARAMETER) } else { Ok(cfg.0) }
}

/// A function name: NULL or empty is `STATUS_INVALID_PARAMETER` (r1
/// `fn-add-other null-fn= empty-fn=`, `enum-errors fncfg-null-fn=`).
fn function_name(f: Option<&[u16]>) -> Result<&[u16], u32> {
    f.filter(|f| !f.is_empty()).ok_or(INVALID_PARAMETER)
}

fn interface(i: u32) -> Result<W, u32> {
    if interface_ok(i) { Ok(interface_key(i)) } else { Err(INVALID_PARAMETER) }
}

/// Which query a block answers: it decides `*pcbBuffer` on failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Contexts,
    ContextConfig,
    Functions,
    FunctionConfig,
    FunctionProviders,
    Property,
    /// A resolution; `arguments_ok`: its mode and flags passed their
    /// checks ([`super::resolve::mode_and_flags_ok`]).
    Resolve {
        arguments_ok: bool,
    },
    Registered,
    Registration,
}

impl Query {
    /// Whether a failure with the provider allocating sets `*pcbBuffer` to
    /// 384 (D639 item 3, D638 item 2): every kind failing with
    /// `STATUS_NOT_FOUND` (r2 `r2-fail-cb ctxcfg-unknown=0xc0000225/384`,
    /// `functions-unknown`, `fncfg-unknown`, `fnprov-unknown`,
    /// `prop-unknown`, `resolve-unknown`, `reg-unknown`), and a resolution
    /// whose mode and flags passed, whatever it then fails with (r1
    /// `resolve-all-um st=0xc000000d cb=384`, interface 0 with no function;
    /// r2 `resolve-mode7=0xc000000d/untouched`). `STATUS_INVALID_PARAMETER`
    /// otherwise leaves it (`contexts-bad-table`, `functions-if9`).
    pub fn failure_sets_size(self, status: u32) -> bool {
        status == NOT_FOUND || matches!(self, Query::Resolve { arguments_ok: true })
    }
}

/// The size of a block the function allocates, at least (r1 `heap=384`,
/// `heap=434`; D635 item 5); also the `*pcbBuffer` of a failure
/// ([`Query::failure_sets_size`]).
pub const MIN_BLOCK: u32 = 384;

/// How the program asked for the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buffer {
    /// `ppBuffer` NULL: the size.
    Size,
    /// `*ppBuffer` NULL: bcrypt.dll allocates the block.
    Allocate,
    /// `*ppBuffer` the program's buffer of this many bytes (`*pcbBuffer`).
    Caller(u32),
}

/// What bcrypt.dll does with the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    /// Allocate a process-heap block of this size, write the block there,
    /// store its address in `*ppBuffer`.
    Allocate(u32),
    /// Write the block into the program's buffer.
    Write,
    /// Write the block's first bytes only.
    Prefix(usize),
}

/// The status, the value for `*pcbBuffer` (`None`: left as it was) and the
/// action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub status: u32,
    pub size: Option<u32>,
    pub action: Action,
}

/// The three sizing forms (D632 items 1 and 2, D635 item 5): a size query
/// succeeds with the size (not Learn's `STATUS_BUFFER_TOO_SMALL`); an
/// allocation ignores the size on entry and is `max(size, 384)` bytes; a
/// program's buffer too short gets [`Block::short_prefix`] bytes and
/// `STATUS_BUFFER_TOO_SMALL` with the full size. A failure leaves
/// `*pcbBuffer` but for [`Query::failure_sets_size`].
pub fn deliver(q: Query, answer: &Result<Block, u32>, buf: Buffer) -> Delivery {
    match answer {
        Err(e) => Delivery {
            status: *e,
            size: (buf == Buffer::Allocate && q.failure_sets_size(*e)).then_some(MIN_BLOCK),
            action: Action::Nothing,
        },
        Ok(b) => match buf {
            Buffer::Size => Delivery { status: SUCCESS, size: Some(b.size_query()), action: Action::Nothing },
            Buffer::Allocate => {
                Delivery { status: SUCCESS, size: Some(b.size()), action: Action::Allocate(b.size().max(MIN_BLOCK)) }
            }
            Buffer::Caller(cb) if cb < b.size() => {
                let n = if (cb as usize) >= b.short_prefix() { b.short_prefix() } else { 0 };
                Delivery { status: BUFFER_TOO_SMALL, size: Some(b.size()), action: Action::Prefix(n) }
            }
            Buffer::Caller(_) => Delivery { status: SUCCESS, size: Some(b.size()), action: Action::Write },
        },
    }
}

// ------------------------------------------------------------ contexts

/// `BCryptCreateContext(dwTable, pszContext, pConfig)` (r1 `ctx-create`,
/// `ctx-create-config`, `ctx-create-errors`; D635 item 3): a new key with
/// `Flags`; an existing name in any case (`Default` included) is
/// `STATUS_OBJECT_NAME_COLLISION`; NULL, empty or over-long names, flags
/// other than 0 or `CRYPT_EXCLUSIVE` and other tables are
/// `STATUS_INVALID_PARAMETER`. `CRYPT_DOMAIN` is a table like the other.
pub fn create_context(
    r: &mut impl Registry,
    table: u32,
    name: Option<&[u16]>,
    cfg: Option<(u32, u32)>,
) -> Result<(), u32> {
    let t = table_name(table)?;
    let name = name.filter(|n| !n.is_empty() && n.len() <= MAX_CONTEXT_NAME).ok_or(INVALID_PARAMETER)?;
    let flags = match cfg {
        Some(c) => config_flags(c)?,
        None => 0,
    };
    let p = context_path(t, name);
    if exists(r, &p.parts())? {
        return Err(OBJECT_NAME_COLLISION);
    }
    r.create(&p.parts())?;
    r.set(&p.parts(), &w(names::FLAGS), REG_DWORD, &flags.to_le_bytes())
}

/// `BCryptDeleteContext(dwTable, pszContext)` (r1 `ctx-delete`): the whole
/// subtree, functions included; NULL is `STATUS_INVALID_PARAMETER`, an
/// unknown context `STATUS_NOT_FOUND`.
pub fn delete_context(r: &mut impl Registry, table: u32, name: Option<&[u16]>) -> Result<(), u32> {
    let t = table_name(table)?;
    let name = name.filter(|n| !n.is_empty()).ok_or(INVALID_PARAMETER)?;
    let p = context_path(t, name);
    if !exists(r, &p.parts())? {
        return Err(NOT_FOUND);
    }
    r.delete_tree(&p.parts())
}

/// `BCryptConfigureContext(dwTable, pszContext, pConfig)` (r1
/// `ctx-configure-*`): a NULL configuration and flags other than 0 or
/// `CRYPT_EXCLUSIVE` are `STATUS_INVALID_PARAMETER`; a NULL name is
/// `Default` (`null-name=0x0`, D635 item 2).
pub fn configure_context(
    r: &mut impl Registry,
    table: u32,
    name: Option<&[u16]>,
    cfg: Option<(u32, u32)>,
) -> Result<(), u32> {
    table_name(table)?;
    let flags = config_flags(cfg.ok_or(INVALID_PARAMETER)?)?;
    let p = context(r, table, name)?;
    r.set(&p.parts(), &w(names::FLAGS), REG_DWORD, &flags.to_le_bytes())
}

/// `BCryptQueryContextConfiguration` (r1 `enum-ctxcfg-*`, `ctx-cfg-*`).
pub fn context_config(r: &mut impl Registry, table: u32, name: Option<&[u16]>) -> Result<Block, u32> {
    let p = context(r, table, name)?;
    Ok(block::config(get_flags(r, &p.parts())?, constant::CONTEXT_CONFIG))
}

/// `BCryptEnumContexts(dwTable)` (r1 `enum-contexts-*`): the table's
/// contexts in the registry's order (D635 item 3: 26100 lists a context the
/// same process created after the seeded ones, a recorded difference).
pub fn enum_contexts(r: &mut impl Registry, table: u32) -> Result<Block, u32> {
    let t = table_name(table)?;
    let keys = match r.subkeys(&Path::of(&[&w(names::CONFIGURATION), &w(t)]).parts()) {
        Ok(k) => k,
        Err(OBJECT_NAME_NOT_FOUND) => Vec::new(),
        Err(e) => return Err(e),
    };
    Ok(block::list(constant::CONTEXTS, &keys))
}

// ------------------------------------------------------------ functions

/// The context's interface key, after the argument checks.
fn interface_path(r: &mut impl Registry, table: u32, ctx: Option<&[u16]>, iface: u32) -> Result<Path, u32> {
    table_name(table)?;
    let i = interface(iface)?;
    Ok(context(r, table, ctx)?.join(&[&i]))
}

/// `BCryptAddContextFunction(dwTable, pszContext, dwInterface, pszFunction,
/// dwPosition)` (r1 `fn-add`, `fn-add-other`; D635 item 4): any name under
/// the accepted interfaces, placed by [`super::place`]; the function's own
/// key is not created (`registry-fn-added-*`).
pub fn add_function(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
    pos: u32,
) -> Result<(), u32> {
    table_name(table)?;
    interface(iface)?;
    let f = function_name(f)?;
    let p = interface_path(r, table, ctx, iface)?;
    let mut list = get_list(r, &p.parts(), names::FUNCTIONS)?;
    place(&mut list, f, pos);
    r.create(&p.parts())?;
    put_list(r, &p.parts(), names::FUNCTIONS, &list)
}

/// `BCryptRemoveContextFunction` (r1 `fn-remove`): the name out of
/// `Functions` (any case), the function's key and values left
/// (`registry-fn-removed-*`); an absent name is `STATUS_NOT_FOUND`.
pub fn remove_function(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
) -> Result<(), u32> {
    table_name(table)?;
    interface(iface)?;
    let f = function_name(f)?;
    let p = interface_path(r, table, ctx, iface)?;
    let mut list = get_list(r, &p.parts(), names::FUNCTIONS)?;
    let i = position(&list, f).ok_or(NOT_FOUND)?;
    list.remove(i);
    put_list(r, &p.parts(), names::FUNCTIONS, &list)
}

/// `BCryptEnumContextFunctions` (r1 `enum-functions-*`, `ctx-empty`): an
/// interface without functions is `STATUS_NOT_FOUND`.
pub fn enum_functions(r: &mut impl Registry, table: u32, ctx: Option<&[u16]>, iface: u32) -> Result<Block, u32> {
    let p = interface_path(r, table, ctx, iface)?;
    let list = functions(r, &p, iface)?;
    if list.is_empty() {
        return Err(NOT_FOUND);
    }
    Ok(block::list(constant::FUNCTIONS, &list))
}

/// The Schannel interface's identifier (`NCRYPT_SCHANNEL_INTERFACE`).
pub const SCHANNEL: u32 = 0x10002;

/// The cipher-suite order of the group policy, when it is set (D639 item
/// 3): `HKLM\SOFTWARE\Policies\Microsoft\Cryptography\Configuration\SSL\
/// 00010002`'s `Functions`, a REG_SZ comma list (r2 `registry-policy-value
/// SSL/00010002 name=Functions type=1`). A fresh prefix has none.
pub fn schannel_policy(r: &mut impl Registry) -> Result<Option<Vec<W>>, u32> {
    Ok(match r.policy()? {
        Some((super::REG_SZ | super::REG_EXPAND_SZ, d)) => {
            let s = super::decode_sz(&d);
            Some(s.split(|&u| u == u16::from(b',')).filter(|x| !x.is_empty()).map(<[u16]>::to_vec).collect())
        }
        _ => None,
    })
}

/// The function list of the interface key at `p` (interface `iface`): its
/// `Functions`, which for the Schannel interface the policy's list replaces
/// when the context has one (D639 item 3; r1 `enum-ctx-Default-0x10002`
/// lists the policy's 10 of the 28 suites stored, `fn-interfaces
/// 0x10002=...:10:` for a context listing only its own name, `ctx-empty
/// 0x10002=0xc0000225` for a context with no list).
pub fn functions(r: &mut impl Registry, p: &Path, iface: u32) -> Result<Vec<W>, u32> {
    let stored = get_list(r, &p.parts(), names::FUNCTIONS)?;
    if iface == SCHANNEL
        && !stored.is_empty()
        && let Some(policy) = schannel_policy(r)?
    {
        return Ok(policy);
    }
    Ok(stored)
}

/// The function's key, after the argument checks.
fn function_path(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
) -> Result<Path, u32> {
    table_name(table)?;
    interface(iface)?;
    let f = function_name(f)?;
    Ok(interface_path(r, table, ctx, iface)?.join(&[f]))
}

/// The function's key if it exists, else `STATUS_NOT_FOUND`.
fn existing_function(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
) -> Result<Path, u32> {
    let p = function_path(r, table, ctx, iface, f)?;
    if exists(r, &p.parts())? { Ok(p) } else { Err(NOT_FOUND) }
}

/// `BCryptConfigureContextFunction` (r1 `fn-configure-*`; D635 item 4):
/// writes `<interface>\<function>\Flags`, creating the key, whether or not
/// the function is listed. A NULL configuration deletes the function's key
/// with its flags, providers and properties, the name staying in
/// `Functions`; on a function without a key it is `STATUS_NOT_FOUND` (r2
/// `r2-configure-fn-null null=0x0 then=0xc0000225 null-absent-fn=0xc0000225`,
/// `registry-r2-ctx-*`; D639 item 3).
pub fn configure_function(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
    cfg: Option<(u32, u32)>,
) -> Result<(), u32> {
    let flags = cfg.map(config_flags).transpose()?;
    let p = function_path(r, table, ctx, iface, f)?;
    let Some(flags) = flags else {
        if !exists(r, &p.parts())? {
            return Err(NOT_FOUND);
        }
        return r.delete_tree(&p.parts());
    };
    r.create(&p.parts())?;
    r.set(&p.parts(), &w(names::FLAGS), REG_DWORD, &flags.to_le_bytes())
}

/// `BCryptQueryContextFunctionConfiguration` (r1 `enum-fncfg-*`,
/// `fn-cfg-*`): any function key that exists.
pub fn function_config(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
) -> Result<Block, u32> {
    let p = existing_function(r, table, ctx, iface, f)?;
    Ok(block::config(get_flags(r, &p.parts())?, constant::FUNCTION_CONFIG))
}

/// `BCryptEnumContextFunctionProviders` (r1 `enum-fnprov-*`, `fn-prov-*`,
/// `fn-providers before=0x0:0:`): the function key's `Providers`, empty
/// when it has none.
pub fn enum_function_providers(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
) -> Result<Block, u32> {
    let p = existing_function(r, table, ctx, iface, f)?;
    let list = get_list(r, &p.parts(), names::PROVIDERS)?;
    Ok(block::list(constant::FUNCTION_PROVIDERS, &list))
}

/// `BCryptAddContextFunctionProvider` (r1 `fn-providers`; D635 item 4): a
/// registered provider (else `STATUS_NOT_FOUND`) placed at `pos`; one
/// already listed is left where it is; the function need not be listed.
#[allow(clippy::too_many_arguments)]
pub fn add_function_provider(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
    prov: Option<&[u16]>,
    pos: u32,
) -> Result<(), u32> {
    let p = function_path(r, table, ctx, iface, f)?;
    let prov = prov.filter(|p| !p.is_empty()).ok_or(INVALID_PARAMETER)?;
    if !exists(r, &Path::of(&[&w(names::PROVIDERS), prov]).parts())? {
        return Err(NOT_FOUND);
    }
    let mut list = get_list(r, &p.parts(), names::PROVIDERS)?;
    if position(&list, prov).is_some() {
        return Ok(());
    }
    let at = usize::try_from(pos).unwrap_or(usize::MAX).min(list.len());
    list.insert(at, prov.to_vec());
    r.create(&p.parts())?;
    put_list(r, &p.parts(), names::PROVIDERS, &list)
}

/// `BCryptRemoveContextFunctionProvider` (r1 `fn-remove prov-*`): a
/// provider not listed is `STATUS_NOT_FOUND`; the last one's removal takes
/// the `Providers` value away.
pub fn remove_function_provider(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
    prov: Option<&[u16]>,
) -> Result<(), u32> {
    let p = function_path(r, table, ctx, iface, f)?;
    let prov = prov.filter(|p| !p.is_empty()).ok_or(INVALID_PARAMETER)?;
    let mut list = get_list(r, &p.parts(), names::PROVIDERS)?;
    let i = position(&list, prov).ok_or(NOT_FOUND)?;
    list.remove(i);
    put_list(r, &p.parts(), names::PROVIDERS, &list)
}

/// `BCryptSetContextFunctionProperty(..., pszProperty, cbValue, pbValue)`
/// (r1 `fn-property-*`; D635 item 4): REG_BINARY of `cbValue` bytes in the
/// function's `Properties` key; a NULL value deletes the property
/// (`STATUS_NOT_FOUND` when absent); length 0 with a buffer is
/// `STATUS_INTERNAL_ERROR`; a NULL or empty name
/// `STATUS_INVALID_PARAMETER`; the function's key must exist, listed or not
/// (`fn-property-set fn-not-in-ctx=0x0` on a configured function,
/// `child-setup prop=0xc0000225` on a listed one never configured).
/// `value` is `None` for a NULL `pbValue`.
#[allow(clippy::too_many_arguments)]
pub fn set_property(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
    prop: Option<&[u16]>,
    value: Option<&[u8]>,
) -> Result<(), u32> {
    let p = function_path(r, table, ctx, iface, f)?;
    let prop = prop.filter(|p| !p.is_empty()).ok_or(INVALID_PARAMETER)?;
    if !exists(r, &p.parts())? {
        return Err(NOT_FOUND);
    }
    let p = p.join(&[&w(names::PROPERTIES)]);
    match value {
        None => match r.delete_value(&p.parts(), prop) {
            Ok(()) => Ok(()),
            Err(OBJECT_NAME_NOT_FOUND) => Err(NOT_FOUND),
            Err(e) => Err(e),
        },
        Some([]) => Err(INTERNAL_ERROR),
        Some(v) => {
            r.create(&p.parts())?;
            r.set(&p.parts(), prop, REG_BINARY, v)
        }
    }
}

/// `BCryptQueryContextFunctionProperty` (r1 `fn-prop-*`,
/// `fn-property-get`): the bytes as stored; property names compare in any
/// case.
pub fn query_property(
    r: &mut impl Registry,
    table: u32,
    ctx: Option<&[u16]>,
    iface: u32,
    f: Option<&[u16]>,
    prop: Option<&[u16]>,
) -> Result<Block, u32> {
    let p = function_path(r, table, ctx, iface, f)?.join(&[&w(names::PROPERTIES)]);
    let prop = prop.filter(|p| !p.is_empty()).ok_or(INVALID_PARAMETER)?;
    match r.get(&p.parts(), prop) {
        Ok(Some((_, v))) => Ok(block::property(&v)),
        Ok(None) | Err(OBJECT_NAME_NOT_FOUND) => Err(NOT_FOUND),
        Err(e) => Err(e),
    }
}

// ------------------------------------------------------------ registrations

/// `Providers\<name>`.
fn provider_path(name: &[u16]) -> Path {
    Path::of(&[&w(names::PROVIDERS), name])
}

/// Read one image (`UM` or `KM`) of the registration at `p`.
fn read_image(r: &mut impl Registry, p: &Path) -> Result<Option<Image>, u32> {
    let subs = match r.subkeys(&p.parts()) {
        Ok(s) => s,
        Err(OBJECT_NAME_NOT_FOUND) => return Ok(None),
        Err(e) => return Err(e),
    };
    let image = match get(r, &p.parts(), names::IMAGE)? {
        Some((_, d)) => decode_sz(&d),
        None => W::new(),
    };
    let mut interfaces = Vec::new();
    for s in subs {
        let Some(id) = parse_interface_key(&s) else { continue };
        let ip = p.join(&[&s]);
        interfaces.push(Interface {
            id,
            flags: get_flags(r, &ip.parts())?,
            functions: get_list(r, &ip.parts(), names::FUNCTIONS)?,
        });
    }
    Ok(Some(Image { image, interfaces }))
}

/// The registration under `Providers\<key>`.
pub fn read_registration(r: &mut impl Registry, key: &[u16]) -> Result<Registration, u32> {
    let p = provider_path(key);
    Ok(Registration {
        aliases: get_list(r, &p.parts(), names::ALIASES)?,
        um: read_image(r, &p.join(&[&w(names::UM)]))?,
        km: read_image(r, &p.join(&[&w(names::KM)]))?,
    })
}

/// Every registration, in the registry's order: its key name and contents.
pub fn registrations(r: &mut impl Registry) -> Result<Vec<(W, Registration)>, u32> {
    let keys = match r.subkeys(&Path::of(&[&w(names::PROVIDERS)]).parts()) {
        Ok(k) => k,
        Err(OBJECT_NAME_NOT_FOUND) => Vec::new(),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for k in keys {
        let reg = read_registration(r, &k)?;
        out.push((k, reg));
    }
    Ok(out)
}

/// Every registration in registration order (D647 item 6): its key's
/// last-write time, oldest first, the registry's order among equal times
/// (router probe r4 `provorder-enum` follows `time-rank=`, not the names).
pub fn registrations_by_time(r: &mut impl Registry) -> Result<Vec<(W, Registration)>, u32> {
    let all = registrations(r)?;
    let mut timed = Vec::with_capacity(all.len());
    for (k, reg) in all {
        let t = r.written(&provider_path(&k).parts())?;
        timed.push((t, k, reg));
    }
    timed.sort_by_key(|(t, _, _)| *t);
    Ok(timed.into_iter().map(|(_, k, reg)| (k, reg)).collect())
}

/// `BCryptEnumRegisteredProviders` (r1 `registered-list-*`): the
/// registry's order, as for contexts.
pub fn enum_registered(r: &mut impl Registry) -> Result<Block, u32> {
    let keys = match r.subkeys(&Path::of(&[&w(names::PROVIDERS)]).parts()) {
        Ok(k) => k,
        Err(OBJECT_NAME_NOT_FOUND) => Vec::new(),
        Err(e) => return Err(e),
    };
    Ok(block::list(constant::REGISTERED, &keys))
}

/// `image` with only interface `iface` (every interface for 0); `None`
/// when it has none of them.
fn only(image: Option<&Image>, iface: u32) -> Option<Image> {
    let img = image?;
    if iface == 0 {
        return Some(img.clone());
    }
    let f = img.interface(iface)?;
    Some(Image { image: img.image.clone(), interfaces: vec![f.clone()] })
}

/// `BCryptQueryProviderRegistration(pszProvider, dwMode, dwInterface)` (r1
/// `registered-*`, `provider-reg-*`; D635 item 6): a provider found by its
/// name or an alias, in any case; `CRYPT_UM` and `CRYPT_KM` need that image
/// and `CRYPT_MM` both (else `STATUS_NOT_FOUND`), `CRYPT_ANY` takes what
/// there is; an image without the interface is left out (`pUM` NULL);
/// interface 0 is every interface (r1 `registered-errors if-0=0x0`; what
/// 26100's block holds then is to check in r2).
pub fn query_registration(r: &mut impl Registry, prov: Option<&[u16]>, m: u32, iface: u32) -> Result<Block, u32> {
    let prov = prov.filter(|p| !p.is_empty()).ok_or(INVALID_PARAMETER)?;
    if !(mode::UM..=mode::ANY).contains(&m) || (iface != 0 && !interface_ok(iface)) {
        return Err(INVALID_PARAMETER);
    }
    let all = registrations(r)?;
    let found = all
        .iter()
        .find(|(k, _)| same(k, prov))
        .or_else(|| all.iter().find(|(_, reg)| position(&reg.aliases, prov).is_some()));
    let Some((_, reg)) = found else { return Err(NOT_FOUND) };
    let (want_um, want_km) = match m {
        mode::UM => (true, false),
        mode::KM => (false, true),
        mode::MM => (true, true),
        _ => (reg.um.is_some(), reg.km.is_some()),
    };
    if (want_um && reg.um.is_none()) || (want_km && reg.km.is_none()) || !(want_um || want_km) {
        return Err(NOT_FOUND);
    }
    let um = if want_um { only(reg.um.as_ref(), iface) } else { None };
    let km = if want_km { only(reg.km.as_ref(), iface) } else { None };
    Ok(block::registration(&reg.aliases, um.as_ref(), km.as_ref()))
}

/// Write one image of a registration below `p`.
fn write_image(r: &mut impl Registry, p: &Path, img: &Image) -> Result<(), u32> {
    r.create(&p.parts())?;
    r.set(&p.parts(), &w(names::IMAGE), REG_SZ, &encode_sz(&img.image))?;
    for f in &img.interfaces {
        let ip = p.join(&[&interface_key(f.id)]);
        r.create(&ip.parts())?;
        r.set(&ip.parts(), &w(names::FLAGS), REG_DWORD, &f.flags.to_le_bytes())?;
        put_list(r, &ip.parts(), names::FUNCTIONS, &f.functions)?;
    }
    Ok(())
}

/// `BCryptRegisterProvider(pszProvider, dwFlags, pReg)` (r1
/// `provider-register`, `registry-provider-registered-*`; D635 item 6):
/// `Aliases`, then each image's `Image` and `<interface>\{Flags,
/// Functions}`; an existing name is `STATUS_OBJECT_NAME_COLLISION` unless
/// `CRYPT_OVERWRITE` replaces it, and so is an alias another registration
/// holds; other flags, NULL arguments, an empty name or no image are
/// `STATUS_INVALID_PARAMETER`.
pub fn register_provider(
    r: &mut impl Registry,
    name: Option<&[u16]>,
    flags: u32,
    reg: Option<&Registration>,
) -> Result<(), u32> {
    if flags & !OVERWRITE != 0 {
        return Err(INVALID_PARAMETER);
    }
    let name = name.filter(|n| !n.is_empty()).ok_or(INVALID_PARAMETER)?;
    let reg = reg.ok_or(INVALID_PARAMETER)?;
    if reg.um.is_none() && reg.km.is_none() {
        return Err(INVALID_PARAMETER);
    }
    let p = provider_path(name);
    let existing = exists(r, &p.parts())?;
    if existing && flags & OVERWRITE == 0 {
        return Err(OBJECT_NAME_COLLISION);
    }
    // An alias another registration already has, as its name or an alias,
    // collides too: r1 `priv-elevated-write register=0xc0000035` registers
    // "Minwine Probe Provider 2" with the alias "Minwine Probe Provider"
    // holds, and `priv-undo prov2=0xc0000225` shows no such key existed
    // (`notify-register-provider st=0x0`, the same registration with the
    // alias free, succeeds). The cause is read from those lines; r2 can
    // confirm it.
    for (k, other) in registrations(r)?.iter().filter(|(k, _)| !same(k, name)) {
        if reg.aliases.iter().any(|a| same(a, k) || position(&other.aliases, a).is_some()) {
            return Err(OBJECT_NAME_COLLISION);
        }
    }
    if existing {
        r.delete_tree(&p.parts())?;
    }
    r.create(&p.parts())?;
    put_list(r, &p.parts(), names::ALIASES, &reg.aliases)?;
    if let Some(um) = &reg.um {
        write_image(r, &p.join(&[&w(names::UM)]), um)?;
    }
    if let Some(km) = &reg.km {
        write_image(r, &p.join(&[&w(names::KM)]), km)?;
    }
    Ok(())
}

/// `BCryptUnregisterProvider(pszProvider)` (r1 `provider-unregister`; D635
/// item 6): the registration's key by its name (an alias, an unknown name
/// or a second call is `STATUS_NOT_FOUND`), and the provider out of every
/// context's function provider lists.
pub fn unregister_provider(r: &mut impl Registry, name: Option<&[u16]>) -> Result<(), u32> {
    let name = name.filter(|n| !n.is_empty()).ok_or(INVALID_PARAMETER)?;
    let p = provider_path(name);
    if !exists(r, &p.parts())? {
        return Err(NOT_FOUND);
    }
    r.delete_tree(&p.parts())?;
    for table in [names::LOCAL, names::DOMAIN] {
        let tp = Path::of(&[&w(names::CONFIGURATION), &w(table)]);
        let ctxs = match r.subkeys(&tp.parts()) {
            Ok(c) => c,
            Err(OBJECT_NAME_NOT_FOUND) => continue,
            Err(e) => return Err(e),
        };
        for c in ctxs {
            let cp = tp.join(&[&c]);
            for i in r.subkeys(&cp.parts())? {
                let ip = cp.join(&[&i]);
                for f in r.subkeys(&ip.parts())? {
                    let fp = ip.join(&[&f]);
                    let mut list = get_list(r, &fp.parts(), names::PROVIDERS)?;
                    let before = list.len();
                    list.retain(|x| !same(x, name));
                    if list.len() != before {
                        put_list(r, &fp.parts(), names::PROVIDERS, &list)?;
                    }
                }
            }
        }
    }
    Ok(())
}
