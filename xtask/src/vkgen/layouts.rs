//! `vk-gen`'s layout tables (D1160): how each structure and command argument
//! of the registry differs between 32-bit Windows and x86-64, for the host's
//! conversion (`crates/vulkan/src/x86.rs`). The tables' types are in
//! `crates/nt-types/src/vulkan/x86.rs`.
//!
//! [`probe`] asks the C compiler for the same offsets: its answer is committed
//! and a test of `nt-types` compares the tables with it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

use super::{Element, PIN_SHA256, PIN_VERSION, dispatch_kind, parse_tree};
use crate::util::{self, Result};

pub const LAYOUTS: &str = "crates/nt-types/src/vulkan/layouts.rs";
/// The C compiler's sizes and offsets.
pub const COMPILED: &str = "crates/nt-types/tests/data/vulkan-layouts.txt";
/// The commands' parameters, with its sizes.
pub const COMPILED_COMMANDS: &str = "crates/nt-types/tests/data/vulkan-commands.txt";

/// The extension of `VkDeferredOperationKHR`: its own commands work on an
/// operation, every other one with such a parameter may be deferred on it.
const DEFERRED: &str = "VK_KHR_deferred_host_operations";

/// A string the driver returns, which the specification lets be NULL.
const NAMES: [(&str, &str); 1] = [("VkDisplayPropertiesKHR", "displayName")];

/// The unions without a selector of which a command reads one member.
const HOST_ADDRESS: [&str; 2] = ["VkDeviceOrHostAddressKHR", "VkDeviceOrHostAddressConstKHR"];

/// Structures with two layouts that a command returns through a `void*`
/// (`vkGetShaderInfoAMD`).
const BEHIND_VOID: [&str; 1] = ["VkShaderStatisticsInfoAMD"];

/// Commands that give the driver a function of the program's, and whose
/// extension is hidden. (The structures with functions are taken out of the
/// chains by the engine, and `vkCreateDebugUtilsMessengerEXT` never reaches
/// the driver, D1086.)
const CALLBACKS: [&str; 1] = ["vkCreateDebugReportCallbackEXT"];

/// `VK_LAYER_SETTING_TYPE_STRING_EXT`: `VkLayerSettingEXT::pValues` is then an
/// array of strings.
const LAYER_SETTING_STRING: &str = "VK_LAYER_SETTING_TYPE_STRING_EXT";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Width {
    X86,
    X64,
}

/// A type, as far as its layout goes.
#[derive(Clone, Debug)]
enum Ty {
    Scalar(u32),
    /// `size_t`.
    Size,
    /// `HANDLE`, `HWND` and the like.
    WinHandle,
    /// A dispatchable handle and its `Dispatch`.
    Dispatchable(&'static str),
    /// A dispatchable handle minwine does not map.
    Unmapped,
    /// A type that is itself a pointer: a function's, `LPCWSTR`.
    Pointer,
    Record {
        members: Vec<Decl>,
        union: bool,
    },
    Alias(String),
    /// `void`, `char` behind a pointer, and what the registry has no layout
    /// for.
    Void,
    Unknown,
}

/// A member of a structure or a parameter of a command.
#[derive(Clone, Debug)]
struct Decl {
    name: String,
    ty: String,
    stars: usize,
    /// Declared `const` (what it points to).
    constant: bool,
    /// `noautovalidity`: the specification says in words when it is valid,
    /// so a pointer may be anything where it is ignored.
    loose: bool,
    dims: Vec<u32>,
    bits: Option<u32>,
    len: Option<String>,
    selector: Option<String>,
    selection: Vec<String>,
    object_type: Option<String>,
    stype: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum K {
    Same(u32),
    Size,
    Handle,
    Dispatchable(&'static str),
    Dispatchables { kind: &'static str, max: u32, count: (u32, u32) },
    Object(u32),
    Address,
    Name,
    Pointer { to: To, len: Len, out: bool, loose: bool },
    Next,
    Chain,
    Deferred,
    Union { name: String, selector: (u32, u32) },
    HostAddress,
    Refused(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum To {
    Struct(String),
    Structs(String),
    Address,
    Size,
    Handle,
    Dispatchable(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Len {
    One,
    At(u32),
    Behind(u32),
    Within { pointer: u32, field: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct F {
    at: (u32, u32),
    kind: K,
}

/// Size, alignment, and each member's offset (`None` for a bit-field that
/// shares its unit with the one before).
type Offsets = (u32, u32, Vec<Option<u32>>);

/// A type's size and alignment, once looked up.
type Memo = HashMap<(String, Width), Option<(u32, u32)>>;

/// A union's members: the selector's values and the fields.
type Variants = Vec<(Vec<u32>, Vec<F>)>;

struct Model {
    types: HashMap<String, Ty>,
    /// The registry's order of types.
    order: Vec<String>,
    values: HashMap<String, u32>,
    commands: HashMap<String, Vec<Decl>>,
    /// The commands that may answer `VK_OPERATION_DEFERRED_KHR`.
    defer: BTreeSet<String>,
    aliases: HashMap<String, String>,
    /// The extensions that bring a type or command, and whether every one of
    /// them is another platform's; core ones are not here.
    brought: HashMap<String, Vec<String>>,
    foreign: BTreeSet<String>,
    /// What some supported version or extension requires.
    required: BTreeSet<String>,
    memo: RefCell<Memo>,
}

fn decl(owner: &str, m: &Element, constants: &HashMap<String, u32>) -> Result<Decl> {
    let name = m.element("name").ok_or_else(|| format!("{owner}: a member without a name"))?.text();
    let ty = m.element("type").ok_or_else(|| format!("{owner}: {name} without a type"))?.text();
    let (before, after) = m.around_name();
    let mut dims = Vec::new();
    let mut rest = after.as_str();
    while let Some(open) = rest.find('[') {
        let close = rest[open..].find(']').ok_or_else(|| format!("{owner}: unclosed ["))? + open;
        let d = rest[open + 1..close].trim();
        dims.push(
            d.parse().ok().or_else(|| constants.get(d).copied()).ok_or_else(|| format!("{owner}.{name}: bound {d}"))?,
        );
        rest = &rest[close + 1..];
    }
    let bits = match rest.trim().strip_prefix(':') {
        Some(b) => Some(b.trim().parse().map_err(|_| format!("{owner}: bit width {b}"))?),
        None => None,
    };
    let list = |a: &str| m.attr(a).map(|s| s.split(',').map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
    Ok(Decl {
        name,
        ty,
        stars: before.matches('*').count(),
        constant: before.contains("const"),
        loose: m.attr("noautovalidity") == Some("true"),
        dims,
        bits,
        len: m.attr("len").map(|l| l.split(',').next().unwrap_or(l).to_string()),
        selector: m.attr("selector").map(str::to_string),
        selection: list("selection"),
        object_type: m.attr("objecttype").map(str::to_string),
        stype: m.attr("values").map(str::to_string),
    })
}

/// A declaration outside the registry (`windows.h`).
fn plain(name: &str, ty: &str, stars: usize) -> Decl {
    Decl {
        name: name.into(),
        ty: ty.into(),
        stars,
        constant: false,
        loose: false,
        dims: Vec::new(),
        bits: None,
        len: None,
        selector: None,
        selection: Vec::new(),
        object_type: None,
        stype: None,
    }
}

/// Every enumerant's value, aliases resolved.
fn enumerants(root: &Element) -> HashMap<String, u32> {
    let mut values: HashMap<String, u32> = HashMap::new();
    let mut aliases: Vec<(String, String)> = Vec::new();
    let mut add = |e: &Element, ext: Option<u32>| {
        let Some(name) = e.attr("name") else { return };
        if let Some(a) = e.attr("alias") {
            aliases.push((name.into(), a.into()));
        } else if let Some(v) = e.attr("value").and_then(|v| v.parse::<i64>().ok()) {
            values.insert(name.into(), v as u32);
        } else if let Some(offset) = e.attr("offset").and_then(|o| o.parse::<u32>().ok())
            && let Some(number) = e.attr("extnumber").and_then(|n| n.parse().ok()).or(ext)
        {
            let v = 1_000_000_000 + (number - 1) * 1000 + offset;
            values.insert(name.into(), if e.attr("dir") == Some("-") { v.wrapping_neg() } else { v });
        }
    };
    for e in root.elements("enums") {
        for c in e.elements("enum") {
            add(c, None);
        }
    }
    let extensions = root.element("extensions");
    let blocks = root.elements("feature").map(|f| (f, None)).chain(
        extensions.iter().flat_map(|x| x.elements("extension")).map(|e| {
            let number = e.attr("number").and_then(|n| n.parse().ok());
            (e, number)
        }),
    );
    for (block, number) in blocks {
        for r in block.elements("require") {
            for c in r.elements("enum") {
                add(c, number);
            }
        }
    }
    for _ in 0..4 {
        for (n, a) in &aliases {
            if let Some(&v) = values.get(a) {
                values.insert(n.clone(), v);
            }
        }
    }
    values
}

impl Model {
    fn parse(xml: &str) -> Result<Model> {
        let root = parse_tree(xml)?;
        let mut constants = HashMap::new();
        let values = enumerants(&root);
        let mut wide = BTreeSet::new();
        for e in root.elements("enums") {
            if e.attr("name") == Some("API Constants") {
                for c in e.elements("enum") {
                    let Some(n) = c.attr("name") else { continue };
                    if let Some(&v) = values.get(n) {
                        constants.insert(n.to_string(), v);
                    }
                }
            }
            if e.attr("bitwidth") == Some("64")
                && let Some(n) = e.attr("name")
            {
                wide.insert(n.to_string());
            }
        }
        let mut types: HashMap<String, Ty> = HashMap::new();
        for (name, size) in [("char", 1), ("uint8_t", 1), ("int8_t", 1), ("uint16_t", 2), ("int16_t", 2)]
            .into_iter()
            .chain([("uint32_t", 4), ("int32_t", 4), ("int", 4), ("float", 4), ("DWORD", 4)])
            .chain([("uint64_t", 8), ("int64_t", 8), ("double", 8)])
        {
            types.insert(name.into(), Ty::Scalar(size));
        }
        types.insert("void".into(), Ty::Void);
        types.insert("size_t".into(), Ty::Size);
        types.insert("LPCWSTR".into(), Ty::Pointer);
        for h in ["HINSTANCE", "HWND", "HMONITOR", "HANDLE"] {
            types.insert(h.into(), Ty::WinHandle);
        }
        // `minwinbase.h`.
        types.insert(
            "SECURITY_ATTRIBUTES".into(),
            Ty::Record {
                members: vec![
                    plain("nLength", "DWORD", 0),
                    plain("lpSecurityDescriptor", "void", 1),
                    plain("bInheritHandle", "int", 0),
                ],
                union: false,
            },
        );
        let mut order = vec!["SECURITY_ATTRIBUTES".to_string()];
        for ty in root.element("types").ok_or("vk.xml: no <types>")?.elements("type").filter(|e| e.for_vulkan("api")) {
            let name = match ty.attr("name") {
                Some(n) => n.to_string(),
                None => match ty.element("name").or_else(|| ty.element("proto")?.element("name")) {
                    Some(n) => n.text(),
                    None => continue,
                },
            };
            if types.contains_key(&name) {
                continue;
            }
            let t = if let Some(a) = ty.attr("alias") {
                Ty::Alias(a.into())
            } else {
                match ty.attr("category") {
                    Some("handle") if !ty.text().contains("NON_DISPATCHABLE") => match dispatch_kind(&name) {
                        "Global" => Ty::Unmapped,
                        k => Ty::Dispatchable(k),
                    },
                    Some("handle") => Ty::Scalar(8),
                    Some("funcpointer") => Ty::Pointer,
                    Some("enum") => Ty::Scalar(if wide.contains(&name) { 8 } else { 4 }),
                    Some("bitmask" | "basetype") if ty.text().contains('*') => Ty::Pointer,
                    Some("bitmask" | "basetype") => {
                        ty.element("type").map_or(Ty::Unknown, |inner| Ty::Alias(inner.text()))
                    }
                    Some(kind @ ("struct" | "union")) => {
                        let members: Result<Vec<Decl>> = ty
                            .elements("member")
                            .filter(|m| m.for_vulkan("api"))
                            .map(|m| decl(&name, m, &constants))
                            .collect();
                        Ty::Record { members: members?, union: kind == "union" }
                    }
                    _ => Ty::Unknown,
                }
            };
            order.push(name.clone());
            types.insert(name, t);
        }

        let (mut commands, mut defer) = (HashMap::new(), BTreeSet::new());
        let mut aliases = HashMap::new();
        for c in
            root.element("commands").ok_or("vk.xml: no <commands>")?.elements("command").filter(|c| c.for_vulkan("api"))
        {
            if let Some(a) = c.attr("alias") {
                aliases.insert(c.attr("name").ok_or("vk.xml: an alias without a name")?.to_string(), a.to_string());
                continue;
            }
            let name = c.element("proto").and_then(|p| p.element("name")).ok_or("vk.xml: <proto>")?.text();
            let params: Result<Vec<Decl>> = c
                .elements("param")
                .filter(|p| p.for_vulkan("api"))
                .map(|p| {
                    let mut d = decl(&name, p, &constants)?;
                    // An array parameter is a pointer.
                    d.stars += usize::from(!d.dims.is_empty());
                    d.dims.clear();
                    Ok(d)
                })
                .collect();
            if c.attr("successcodes").is_some_and(|s| s.split(',').any(|c| c == "VK_OPERATION_DEFERRED_KHR")) {
                defer.insert(name.clone());
            }
            commands.insert(name, params?);
        }

        let mut core = BTreeSet::new();
        let mut brought: HashMap<String, Vec<String>> = HashMap::new();
        let mut native = BTreeSet::new();
        let items = |r: &Element| -> Vec<String> {
            ["type", "command"]
                .iter()
                .flat_map(|k| r.elements(k).filter_map(|t| t.attr("name").map(str::to_string)).collect::<Vec<_>>())
                .collect()
        };
        for f in root.elements("feature").filter(|f| f.for_vulkan("api")) {
            for r in f.elements("require").filter(|r| r.for_vulkan("api")) {
                core.extend(items(r));
            }
        }
        for e in root.element("extensions").ok_or("vk.xml: no <extensions>")?.elements("extension") {
            if !e.attr("supported").is_some_and(|s| s.split(',').any(|a| a == "vulkan")) {
                continue;
            }
            let name = e.attr("name").ok_or("vk.xml: extension without a name")?;
            let ours = matches!(e.attr("platform"), None | Some("win32" | "provisional"));
            for r in e.elements("require").filter(|r| r.for_vulkan("api")) {
                for i in items(r) {
                    if ours {
                        native.insert(i.clone());
                    }
                    let list = brought.entry(i).or_default();
                    if !list.iter().any(|x| x == name) {
                        list.push(name.into());
                    }
                }
            }
        }
        let mut required = core.clone();
        required.extend(brought.keys().cloned());
        let foreign =
            brought.keys().filter(|n| !core.contains(*n) && !native.contains(*n)).cloned().collect::<BTreeSet<_>>();
        brought.retain(|n, _| !core.contains(n));
        Ok(Model {
            types,
            order,
            values,
            commands,
            defer,
            aliases,
            brought,
            foreign,
            required,
            memo: RefCell::default(),
        })
    }

    /// The name and type an alias chain ends at.
    fn resolve<'a>(&'a self, mut name: &'a str) -> (&'a str, &'a Ty) {
        for _ in 0..8 {
            match self.types.get(name) {
                Some(Ty::Alias(a)) => name = a,
                Some(t) => return (name, t),
                None => break,
            }
        }
        (name, &Ty::Unknown)
    }

    /// (size, alignment) of a type; `None` where the registry does not say.
    fn layout(&self, name: &str, w: Width) -> Option<(u32, u32)> {
        let word = if w == Width::X86 { (4, 4) } else { (8, 8) };
        let (name, ty) = self.resolve(name);
        match ty {
            Ty::Scalar(n) => Some((*n, *n)),
            Ty::Size | Ty::WinHandle | Ty::Dispatchable(_) | Ty::Unmapped | Ty::Pointer => Some(word),
            Ty::Void | Ty::Unknown | Ty::Alias(_) => None,
            Ty::Record { members, union } => {
                let key = (name.to_string(), w);
                if let Some(&l) = self.memo.borrow().get(&key) {
                    return l;
                }
                let l = self.offsets(members, *union, w).map(|(s, a, _)| (s, a));
                self.memo.borrow_mut().insert(key, l);
                l
            }
        }
    }

    /// The Microsoft layout: a bit-field starts a new unit when its type's
    /// size changes or its bits do not fit.
    fn offsets(&self, members: &[Decl], union: bool, w: Width) -> Option<Offsets> {
        let word = if w == Width::X86 { 4 } else { 8 };
        let (mut size, mut max_align) = (0u32, 1u32);
        let mut unit: Option<(u32, u32)> = None; // (size, bits used)
        let mut at = Vec::new();
        for m in members {
            let (one, align) = if m.stars > 0 { (word, word) } else { self.layout(&m.ty, w)? };
            let whole = one * m.dims.iter().product::<u32>();
            max_align = max_align.max(align);
            if union {
                size = size.max(whole);
                at.push(Some(0));
                continue;
            }
            if let Some(bits) = m.bits {
                if let Some((s, used)) = unit
                    && s == one
                    && used + bits <= one * 8
                {
                    unit = Some((s, used + bits));
                    at.push(None);
                    continue;
                }
                unit = Some((one, bits));
            } else {
                unit = None;
            }
            let offset = size.next_multiple_of(align);
            at.push(Some(offset));
            size = offset + whole;
        }
        Some((size.next_multiple_of(max_align), max_align, at))
    }

    /// Whether a type is the same bytes for both programs.
    fn same(&self, name: &str) -> bool {
        match self.resolve(name).1 {
            Ty::Scalar(_) => true,
            Ty::Record { members, .. } => members.iter().all(|m| m.stars == 0 && self.same(&m.ty)),
            _ => false,
        }
    }

    /// Why a structure has no layout: a type of `video.xml` in it, or one of
    /// another platform's.
    fn unknown(&self, name: &str) -> Option<&'static str> {
        let (members, _) = self.members(name)?;
        let m = members.iter().find(|m| m.stars == 0 && self.layout(&m.ty, Width::X86).is_none())?;
        match self.resolve(&m.ty) {
            (n, Ty::Unknown) => Some(if n.starts_with("StdVideo") { "Video" } else { "Platform" }),
            (n, _) => self.unknown(n),
        }
    }

    fn members<'a>(&'a self, name: &'a str) -> Option<(&'a [Decl], bool)> {
        match self.resolve(name).1 {
            Ty::Record { members, union } => Some((members, *union)),
            _ => None,
        }
    }

    /// The fields of a structure, the embedded ones in line, appended at
    /// `base`.
    fn fields(&self, name: &str, base: (u32, u32), out: &mut Vec<F>) -> Result<()> {
        let (members, union) = self.members(name).ok_or_else(|| format!("{name}: not a structure"))?;
        if union {
            return Err(format!("{name}: a union without a selector"));
        }
        let no_layout = || format!("{name}: no layout");
        let (_, _, at32) = self.offsets(members, false, Width::X86).ok_or_else(no_layout)?;
        let (_, _, at64) = self.offsets(members, false, Width::X64).ok_or_else(no_layout)?;
        let at: Vec<Option<(u32, u32)>> =
            at32.iter().zip(&at64).map(|(a, b)| a.zip(*b).map(|(a, b)| (base.0 + a, base.1 + b))).collect();
        if self.resolve(name).0 == "VkLayerSettingEXT" {
            return self.layer_setting(members, &at, out);
        }
        for (m, at_m) in members.iter().zip(&at) {
            // A bit-field in an open unit: the unit's bytes are in the list.
            let Some(at_m) = *at_m else { continue };
            self.field(name, members, &at, m, at_m, out)?;
        }
        Ok(())
    }

    /// `VkLayerSettingEXT`: `pValues` is an array of strings for one `type`,
    /// for which the registry has no attribute.
    fn layer_setting(&self, members: &[Decl], at: &[Option<(u32, u32)>], out: &mut Vec<F>) -> Result<()> {
        for (m, at_m) in members.iter().zip(at) {
            let at_m = at_m.ok_or("VkLayerSettingEXT: a bit-field")?;
            if m.name == "pValues" {
                let selector = sibling(members, at, "type").ok_or("VkLayerSettingEXT: no type")?.1;
                // The variants' offsets are the structure's own.
                out.push(F { at: (0, 0), kind: K::Union { name: "VkLayerSettingEXT".into(), selector } });
            } else {
                self.field("VkLayerSettingEXT", members, at, m, at_m, out)?;
            }
        }
        Ok(())
    }

    fn len(&self, owner: &str, members: &[Decl], at: &[Option<(u32, u32)>], m: &Decl) -> Result<Len> {
        let Some(l) = m.len.as_deref().filter(|l| *l != "null-terminated" && *l != "1") else { return Ok(Len::One) };
        let bad = || format!("{owner}.{}: length {l}", m.name);
        if let Some((p, f)) = l.split_once("->") {
            let (d, a) = sibling(members, at, p).ok_or_else(bad)?;
            let (inner, _) = self.members(&d.ty).ok_or_else(bad)?;
            let (_, _, offsets) = self.offsets(inner, false, Width::X86).ok_or_else(bad)?;
            let i = inner.iter().position(|x| x.name == f).ok_or_else(bad)?;
            return Ok(Len::Within { pointer: a.0, field: offsets[i].ok_or_else(bad)? });
        }
        let (d, a) = sibling(members, at, l).ok_or_else(bad)?;
        match d.stars {
            0 if self.layout(&d.ty, Width::X86) == Some((4, 4)) => Ok(Len::At(a.0)),
            1 if self.layout(&d.ty, Width::X86) == Some((4, 4)) => Ok(Len::Behind(a.0)),
            _ => Err(bad()),
        }
    }

    fn field(
        &self,
        owner: &str,
        members: &[Decl],
        at: &[Option<(u32, u32)>],
        m: &Decl,
        at_m: (u32, u32),
        out: &mut Vec<F>,
    ) -> Result<()> {
        let bad = |what: &str| format!("{owner}.{}: {what}", m.name);
        let count = m.dims.iter().product::<u32>();
        let (name, ty) = self.resolve(&m.ty);
        let owned = |list: &[(&str, &str)]| list.contains(&(owner, m.name.as_str()));
        let kind = if m.stars == 0 {
            match ty {
                _ if m.object_type.is_some() => {
                    let of = m.object_type.as_deref().unwrap_or_default();
                    K::Object(sibling(members, at, of).ok_or_else(|| bad("its object type"))?.1.0)
                }
                Ty::Scalar(n) => K::Same(n * count),
                Ty::Record { .. } if self.same(name) => {
                    K::Same(self.layout(name, Width::X86).ok_or_else(|| bad("no layout"))?.0 * count)
                }
                Ty::Dispatchable(k) if !m.dims.is_empty() => {
                    let of = m.len.as_deref().ok_or_else(|| bad("no count"))?;
                    K::Dispatchables {
                        kind: k,
                        max: count,
                        count: sibling(members, at, of).ok_or_else(|| bad("its count"))?.1,
                    }
                }
                _ if !m.dims.is_empty() => return Err(bad("an array of what has two layouts")),
                Ty::Size => K::Size,
                Ty::WinHandle => K::Handle,
                Ty::Dispatchable(k) => K::Dispatchable(k),
                Ty::Unmapped => K::Refused("Unmapped"),
                Ty::Pointer => K::Address,
                Ty::Record { union: true, .. } if HOST_ADDRESS.contains(&name) => K::HostAddress,
                Ty::Record { union: true, .. } if name == "VkDeviceOrHostAddressConstAMDX" => K::Refused("WorkGraph"),
                Ty::Record { union: true, .. } => {
                    let of = m.selector.as_deref().ok_or_else(|| bad("a union without a selector"))?;
                    let selector = sibling(members, at, of).ok_or_else(|| bad("its selector"))?.1;
                    K::Union { name: name.into(), selector }
                }
                Ty::Record { .. } => return self.fields(name, at_m, out),
                Ty::Void | Ty::Unknown | Ty::Alias(_) => K::Refused("Platform"),
            }
        } else if m.name == "pNext" {
            K::Next
        } else if name == "VkBaseOutStructure" && m.stars == 1 && !m.constant {
            K::Chain
        } else if owned(&NAMES) {
            K::Name
        } else {
            let unknown = match ty {
                Ty::Unmapped => Some("Unmapped"),
                Ty::Unknown => Some(if name.starts_with("StdVideo") { "Video" } else { "Platform" }),
                Ty::Record { .. } if self.layout(name, Width::X86).is_none() => self.unknown(name),
                _ => None,
            };
            if let Some(why) = unknown {
                out.push(F { at: at_m, kind: K::Refused(why) });
                return Ok(());
            }
            let to = match (m.stars, ty) {
                (_, Ty::Void) => None,
                _ if self.same(name) => None,
                (1, Ty::Size) => Some(To::Size),
                (1, Ty::WinHandle) => Some(To::Handle),
                (1, Ty::Dispatchable(k)) => Some(To::Dispatchable(k)),
                (1, Ty::Pointer) => Some(To::Address),
                // The host passes NULL whatever the program gave (D754).
                (1, Ty::Record { .. }) if name == "VkAllocationCallbacks" => None,
                (1, Ty::Record { .. }) => Some(To::Struct(name.into())),
                (2, Ty::Record { .. }) => Some(To::Structs(name.into())),
                _ => return Err(bad("a pointer of an unknown shape")),
            };
            // An array of addresses, whatever is behind them.
            let to = if m.stars == 2 && to.is_none() { Some(To::Address) } else { to };
            match to {
                None => K::Address,
                Some(to) => K::Pointer { to, len: self.len(owner, members, at, m)?, out: !m.constant, loose: m.loose },
            }
        };
        out.push(F { at: at_m, kind });
        Ok(())
    }

    /// A union's members: the selector's values and the fields, from the
    /// union's start.
    fn variants(&self, name: &str) -> Result<Variants> {
        let (members, union) = self.members(name).ok_or_else(|| format!("{name}: not a union"))?;
        if name == "VkLayerSettingEXT" {
            let string = *self.values.get(LAYER_SETTING_STRING).ok_or("no layer setting of strings")?;
            let offsets = |w| Some(self.offsets(members, false, w)?.2);
            let (a, b) = offsets(Width::X86).zip(offsets(Width::X64)).ok_or("VkLayerSettingEXT: no layout")?;
            let at: Vec<_> = a.iter().zip(&b).map(|(a, b)| a.zip(*b)).collect();
            let of = |n: &str| sibling(members, &at, n).ok_or(format!("VkLayerSettingEXT: no {n}"));
            let (values, count) = (of("pValues")?.1, of("valueCount")?.1);
            let strings = K::Pointer { to: To::Address, len: Len::At(count.0), out: false, loose: false };
            return Ok(vec![
                (vec![string], vec![F { at: values, kind: strings }]),
                (Vec::new(), vec![F { at: values, kind: K::Address }]),
            ]);
        }
        if !union {
            return Err(format!("{name}: not a union"));
        }
        let at = vec![Some((0, 0)); members.len()];
        // "If the token has no data, `data` is ignored": every other type.
        let ignored = (name == "VkIndirectCommandsTokenDataEXT").then(|| Ok((Vec::new(), Vec::new())));
        members
            .iter()
            .map(|m| {
                let when: Option<Vec<u32>> = m.selection.iter().map(|s| self.values.get(s).copied()).collect();
                let when = when.filter(|w| !w.is_empty()).ok_or_else(|| format!("{name}.{}: selection", m.name))?;
                let mut fields = Vec::new();
                self.field(name, members, &at, m, (0, 0), &mut fields)?;
                Ok((when, merge(fields)))
            })
            .chain(ignored)
            .collect()
    }

    /// The fields of a command's arguments, 8 bytes each.
    fn arguments(&self, command: &str) -> Result<Vec<F>> {
        let target = self.aliases.get(command).map_or(command, String::as_str);
        let params = self.commands.get(target).ok_or_else(|| format!("{command}: not declared"))?;
        let at: Vec<Option<(u32, u32)>> = (0..params.len() as u32).map(|i| Some((8 * i, 8 * i))).collect();
        let mut out = Vec::new();
        for (p, at_p) in params.iter().zip(&at) {
            self.field(target, params, &at, p, at_p.unwrap_or_default(), &mut out)?;
        }
        let own = self.by(target).iter().any(|e| e == DEFERRED);
        for (p, f) in params.iter().zip(&mut out) {
            if p.stars == 0 && p.ty == "VkDeferredOperationKHR" && !own {
                f.kind = K::Deferred;
            }
        }
        if self.defer.contains(target) && !out.iter().any(|f| f.kind == K::Deferred) {
            return Err(format!("{command}: deferred without an operation"));
        }
        // A value narrower than its slot is zero-extended there.
        for f in &mut out {
            if let K::Same(n) = &mut f.kind {
                *n = 8;
            }
        }
        Ok(out)
    }

    fn foreign(&self, name: &str) -> bool {
        self.foreign.contains(name)
    }

    fn by(&self, name: &str) -> &[String] {
        self.brought.get(name).map_or(&[], Vec::as_slice)
    }
}

/// A member by name and its offsets.
fn sibling<'a>(members: &'a [Decl], at: &[Option<(u32, u32)>], name: &str) -> Option<(&'a Decl, (u32, u32))> {
    let i = members.iter().position(|m| m.name == name)?;
    Some((&members[i], at[i]?))
}

/// Neighbouring runs of the same bytes as one, the padding between them
/// included.
fn merge(fields: Vec<F>) -> Vec<F> {
    let mut out: Vec<F> = Vec::new();
    for f in fields {
        if let (K::Same(n), Some(F { at, kind: K::Same(have) })) = (&f.kind, out.last_mut())
            && f.at.0 - at.0 == f.at.1 - at.1
        {
            *have = f.at.0 - at.0 + n;
            continue;
        }
        out.push(f);
    }
    out
}

fn sorted_index<'a>(names: impl Iterator<Item = &'a String>) -> HashMap<&'a str, usize> {
    names.enumerate().map(|(i, n)| (n.as_str(), i)).collect()
}

/// What the tables hold.
#[derive(Default)]
struct Tables {
    layouts: BTreeMap<String, Vec<F>>,
    unions: BTreeMap<String, Variants>,
    /// Per command of the order given: its fields, or why not.
    plans: Vec<std::result::Result<Vec<F>, &'static str>>,
    /// Structures that are not converted, or not whole.
    refused: BTreeMap<String, &'static str>,
}

impl Tables {
    fn build(m: &Model, order: &[&str]) -> Result<Tables> {
        let mut t = Tables::default();
        for &name in order {
            let plan = if m.foreign(name) {
                Err("Platform")
            } else if CALLBACKS.contains(&name) {
                Err("Callback")
            } else {
                m.arguments(name)
                    .map(|fields| match refusal(&fields) {
                        Some(why) => Err(why),
                        None => Ok(fields),
                    })
                    .map_err(|e| format!("{name}: {e}"))?
            };
            t.plans.push(plan);
        }
        // Every structure a chain may hold, then what those and the commands
        // point to.
        for name in &m.order {
            let Some((members, _)) = m.members(name).filter(|_| m.resolve(name).0 == name) else { continue };
            if members.first().is_none_or(|x| x.stype.is_none()) || !m.required.contains(name) {
                continue;
            }
            if m.foreign(name) {
                t.refused.insert(name.clone(), "Platform");
            } else if let Some(why) = m.unknown(name) {
                t.refused.insert(name.clone(), why);
            } else {
                t.add(m, name)?;
            }
        }
        for name in BEHIND_VOID {
            t.add(m, name)?;
        }
        for fields in t.plans.iter().flatten().cloned().collect::<Vec<_>>() {
            t.follow(m, &fields)?;
        }
        // A command whose structure is a work graph's has nothing to convert
        // without it.
        for plan in &mut t.plans {
            let Ok(fields) = plan else { continue };
            let graph = |f: &F| matches!(&f.kind, K::Pointer { to: To::Struct(s), .. } if t.refused.get(s) == Some(&"WorkGraph"));
            if fields.iter().any(graph) {
                *plan = Err("WorkGraph");
            }
        }
        Ok(t)
    }

    fn add(&mut self, m: &Model, name: &str) -> Result<()> {
        if self.layouts.contains_key(name) {
            return Ok(());
        }
        let mut fields = Vec::new();
        m.fields(name, (0, 0), &mut fields)?;
        let fields = merge(fields);
        if let Some(why) = refusal(&fields) {
            self.refused.insert(name.into(), why);
        }
        self.layouts.insert(name.into(), fields.clone());
        self.follow(m, &fields)
    }

    fn follow(&mut self, m: &Model, fields: &[F]) -> Result<()> {
        for f in fields {
            match &f.kind {
                K::Pointer { to: To::Struct(s) | To::Structs(s), .. } => self.add(m, s)?,
                K::Union { name, .. } if !self.unions.contains_key(name) => {
                    let variants = m.variants(name)?;
                    self.unions.insert(name.clone(), variants.clone());
                    for (_, fields) in &variants {
                        self.follow(m, fields)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether a structure reaches a [`K::HostAddress`].
    fn host_address(&self, fields: &[F], seen: &mut BTreeSet<String>) -> bool {
        fields.iter().any(|f| match &f.kind {
            K::HostAddress => true,
            K::Pointer { to: To::Struct(s) | To::Structs(s), .. } => {
                seen.insert(s.clone()) && self.host_address(&self.layouts[s], seen)
            }
            K::Union { name, .. } => {
                seen.insert(name.clone()) && self.unions[name].iter().any(|(_, f)| self.host_address(f, seen))
            }
            _ => false,
        })
    }
}

/// Why some field of these is not converted.
fn refusal(fields: &[F]) -> Option<&'static str> {
    fields.iter().find_map(|f| match f.kind {
        K::Refused(why) => Some(why),
        _ => None,
    })
}

/// Which side of a device-or-host address the command reads: the pointer for
/// the commands that build or copy on the host, and what `buildType` says for
/// the two that size a build.
fn side(m: &Model, name: &str) -> String {
    let target = m.aliases.get(name).map_or(name, String::as_str);
    let ask = m.commands[target].iter().position(|p| p.name == "buildType" && p.stars == 0);
    match ask {
        Some(i) => format!("Side::Asked({i})"),
        None if target.starts_with("vkCmd") => "Side::Device".into(),
        None => "Side::Host".into(),
    }
}

/// The text of [`LAYOUTS`].
pub fn render(xml: &str, order: &[&str]) -> Result<String> {
    let m = Model::parse(xml)?;
    let t = Tables::build(&m, order)?;
    let layouts = sorted_index(t.layouts.keys());
    let unions = sorted_index(t.unions.keys());
    let len = |l: &Len| match l {
        Len::One => "Len::One".to_string(),
        Len::At(a) => format!("Len::At({a})"),
        Len::Behind(a) => format!("Len::Behind({a})"),
        Len::Within { pointer, field } => format!("Len::Within {{ pointer: {pointer}, field: {field} }}"),
    };
    let to = |x: &To| match x {
        To::Struct(s) => format!("To::Struct({})", layouts[s.as_str()]),
        To::Structs(s) => format!("To::Structs({})", layouts[s.as_str()]),
        To::Address => "To::Address".into(),
        To::Size => "To::Size".into(),
        To::Handle => "To::Handle".into(),
        To::Dispatchable(k) => format!("To::Dispatchable(D::{k})"),
    };
    let field = |f: &F| {
        let kind = match &f.kind {
            K::Same(n) => format!("Same({n})"),
            K::Size => "Size".into(),
            K::Handle => "Handle".into(),
            K::Dispatchable(k) => format!("Dispatchable(D::{k})"),
            K::Dispatchables { kind, max, count } => {
                format!("Dispatchables {{ kind: D::{kind}, max: {max}, count32: {}, count64: {} }}", count.0, count.1)
            }
            K::Object(a) => format!("Object {{ type_at: {a} }}"),
            K::Address => "Address".into(),
            K::Name => "Name".into(),
            K::Pointer { to: t, len: l, out, loose } => {
                format!("Pointer {{ to: {}, len: {}, out: {out}, loose: {loose} }}", to(t), len(l))
            }
            K::Next => "Next".into(),
            K::Chain => "Chain".into(),
            K::Deferred => "Deferred".into(),
            K::Union { name, selector } => format!(
                "Union {{ index: {}, selector32: {}, selector64: {} }}",
                unions[name.as_str()],
                selector.0,
                selector.1
            ),
            K::HostAddress => "HostAddress".into(),
            K::Refused(_) => "Refused".into(),
        };
        format!("f({}, {}, {kind})", f.at.0, f.at.1)
    };
    let list = |fields: &[F]| fields.iter().map(&field).collect::<Vec<_>>().join(", ");
    let sizes = |name: &str| -> Result<(u32, u32)> {
        let one = |w| m.layout(name, w).map(|l| l.0).ok_or_else(|| format!("{name}: no layout"));
        Ok((one(Width::X86)?, one(Width::X64)?))
    };

    let mut s = String::new();
    let _ = writeln!(
        s,
        "// @generated by `cargo xtask vk-gen` from vk.xml {PIN_VERSION} (SHA-256 {PIN_SHA256}). Do not edit.\n\
         // The Vulkan registry is Apache-2.0 OR MIT (Copyright 2015-2024 The Khronos Group Inc.).\n\
         \n\
         use super::Dispatch as D;\n\
         use super::x86::Kind::*;\n\
         use super::x86::{{Field, Kind, Layout, Len, Plan, Side, To, Unconverted, Union as Choice, Variant, Why}};\n\
         \n\
         const fn f(at32: u16, at64: u16, kind: Kind) -> Field {{\n    Field::new(at32, at64, kind)\n}}\n\
         \n\
         /// Every structure with two layouts, by name.\npub static LAYOUTS: &[Layout] = &["
    );
    for (name, fields) in &t.layouts {
        let (a, b) = sizes(name)?;
        let _ =
            writeln!(s, "    Layout {{ name: \"{name}\", size32: {a}, size64: {b}, fields: &[{}] }},", list(fields));
    }
    let _ = writeln!(s, "];\n\n/// Every union whose members have two layouts.\npub static UNIONS: &[Choice] = &[");
    for (name, variants) in &t.unions {
        let (a, b) = sizes(name)?;
        let variants: Vec<String> = variants
            .iter()
            .map(|(when, fields)| format!("Variant {{ when: &{when:?}, fields: &[{}] }}", list(fields)))
            .collect();
        let _ = writeln!(
            s,
            "    Choice {{ name: \"{name}\", size32: {a}, size64: {b}, variants: &[{}] }},",
            variants.join(", ")
        );
    }
    let mut stypes = Vec::new();
    for (i, name) in t.layouts.keys().enumerate() {
        let first = m.members(name).and_then(|(ms, _)| ms.first());
        let Some(stype) = first.and_then(|d| d.stype.as_deref()) else { continue };
        stypes.push((*m.values.get(stype).ok_or_else(|| format!("{name}: {stype}"))?, i));
    }
    stypes.sort_unstable();
    if let Some(w) = stypes.windows(2).find(|w| w[0].0 == w[1].0) {
        return Err(format!("two structures with sType {}", w[0].0));
    }
    let _ =
        writeln!(s, "];\n\n/// `sType` and the index in [`LAYOUTS`], sorted.\npub static BY_STYPE: &[(u32, u16)] = &[");
    for chunk in stypes.chunks(8) {
        let line: Vec<String> = chunk.iter().map(|(a, b)| format!("({a}, {b})")).collect();
        let _ = writeln!(s, "    {},", line.join(", "));
    }
    let _ =
        writeln!(s, "];\n\n/// How each command of [`super::COMMANDS`] is converted.\npub static PLANS: &[Plan] = &[");
    for (name, plan) in order.iter().zip(&t.plans) {
        let plan = match plan {
            Err(_) => "Plan::Unconverted".to_string(),
            Ok(fields) if passes(fields) => "Plan::Passes".into(),
            Ok(fields) => {
                let side =
                    if t.host_address(fields, &mut BTreeSet::new()) { side(&m, name) } else { "Side::Device".into() };
                format!("Plan::Converts(&[{}], {side})", list(fields))
            }
        };
        let _ = writeln!(s, "    {plan}, // {name}");
    }
    let _ = writeln!(
        s,
        "];\n\n/// The commands, then the structures, that are not converted, or not whole.\n\
         pub static UNCONVERTED: &[Unconverted] = &["
    );
    let commands = order.iter().zip(&t.plans).filter_map(|(n, p)| Some((*n, *p.as_ref().err()?)));
    let mut commands: Vec<(&str, &str)> = commands.collect();
    commands.sort_unstable();
    for (name, why) in commands.into_iter().chain(t.refused.iter().map(|(n, w)| (n.as_str(), *w))) {
        let _ = writeln!(s, "    Unconverted {{ name: \"{name}\", why: Why::{why}, extensions: &{:?} }},", m.by(name));
    }
    let _ = writeln!(s, "];");
    Ok(s)
}

/// Only the dispatchable handle in the first argument needs conversion.
fn passes(fields: &[F]) -> bool {
    fields.iter().enumerate().all(|(i, f)| match f.kind {
        K::Same(_) | K::Address => true,
        K::Dispatchable(_) => i == 0,
        _ => false,
    })
}

/// `cargo xtask vk-gen <vk.xml> --compile <include dir>`: the C compiler's
/// sizes and offsets of every structure the tables and commands know, from the
/// pinned registry's own headers, into [`COMPILED`] and [`COMPILED_COMMANDS`].
pub fn probe(root: &Path, xml: &str, order: &[&str], headers: &Path) -> Result<()> {
    let m = Model::parse(xml)?;
    let t = Tables::build(&m, order)?;
    // The structures with two layouts, and what is embedded in or pointed to
    // by them or a command.
    let mut names: BTreeSet<String> = t.layouts.keys().chain(t.unions.keys()).cloned().collect();
    let mut todo: Vec<String> = names.iter().cloned().collect();
    for (name, plan) in order.iter().zip(&t.plans) {
        if plan.is_ok() {
            let target = m.aliases.get(*name).map_or(*name, String::as_str);
            todo.extend(m.commands[target].iter().map(|p| p.ty.clone()));
        }
    }
    while let Some(n) = todo.pop() {
        let (n, _) = m.resolve(&n);
        let Some((members, _)) = m.members(n) else { continue };
        if m.layout(n, Width::X64).is_none() || n == "VkAllocationCallbacks" {
            continue;
        }
        if names.insert(n.into()) || t.layouts.contains_key(n) || t.unions.contains_key(n) {
            todo.extend(members.iter().map(|d| m.resolve(&d.ty).0.to_string()).filter(|d| !names.contains(d)));
        }
    }
    let mut c = String::from(
        "#define VK_USE_PLATFORM_WIN32_KHR\n#define VK_ENABLE_BETA_EXTENSIONS\n#include <vulkan/vulkan.h>\n\
         #include <stddef.h>\n__attribute__((section(\".vklay\"))) const unsigned layout[] = {\nVK_HEADER_VERSION,\n",
    );
    let mut rows: Vec<(String, Vec<Decl>)> = Vec::new();
    let mut entries = 1;
    for n in &names {
        let (members, _) = m.members(n).ok_or_else(|| format!("{n}: not a structure"))?;
        let members: Vec<Decl> = members.iter().filter(|d| d.bits.is_none()).cloned().collect();
        let _ = writeln!(c, "sizeof({n}),");
        for d in &members {
            let _ = writeln!(c, "offsetof({n}, {0}), sizeof((({n}*)0)->{0}),", d.name);
        }
        entries += 1 + 2 * members.len();
        rows.push((n.clone(), members));
    }
    // Each parameter's size, and that of what it points to.
    let parameters: Vec<Option<&Vec<Decl>>> = order
        .iter()
        .zip(&t.plans)
        .map(|(n, plan)| plan.is_ok().then(|| &m.commands[m.aliases.get(*n).map_or(*n, String::as_str)]))
        .collect();
    for p in parameters.iter().flatten().flat_map(|ps| ps.iter()) {
        let own = if p.stars > 0 { "void*" } else { &p.ty };
        let _ = match (p.stars, p.ty.as_str()) {
            (0, _) | (_, "void") => writeln!(c, "sizeof({own}), 0,"),
            _ => writeln!(c, "sizeof({own}), sizeof({}),", p.ty),
        };
        entries += 2;
    }
    c.push_str("};\n");
    let dir = root.join("target/vk-layouts");
    let source = dir.join("layouts.c");
    util::write(&source, &c)?;
    let mut answers = Vec::new();
    for target in ["i686-w64-mingw32", "x86_64-w64-mingw32"] {
        // The table as the compiler writes it in assembly: one `.long` each.
        let out = dir.join(format!("{target}.s"));
        util::run(
            Command::new(format!("{target}-clang")).arg("-I").arg(headers).arg("-S").arg(&source).arg("-o").arg(&out),
        )?;
        let text = util::read(&out)?;
        let table = text.split_once(".vklay").ok_or("no table in the assembly")?.1;
        let table = table.split(".section").next().unwrap_or(table);
        let words: Vec<u32> = table
            .lines()
            .filter_map(|l| l.trim().strip_prefix(".long")?.split_whitespace().next()?.parse().ok())
            .collect();
        if words.len() != entries {
            return Err(format!("{}: {} entries, not {entries}", out.display(), words.len()));
        }
        answers.push(words.into_iter());
    }
    let [mut a, mut b] = <[_; 2]>::try_from(answers).map_err(|_| "two targets")?;
    let mut both = || a.next().zip(b.next()).ok_or("the compiled table is short");
    let version = both()?;
    if version != (super::PIN_HEADER, super::PIN_HEADER) {
        return Err(format!("{}: headers {}, not the registry's {}", headers.display(), version.0, super::PIN_HEADER));
    }
    let clang = util::output(Command::new("i686-w64-mingw32-clang").arg("--version"))?;
    let mut s = format!(
        "# Sizes and offsets of Vulkan's structures as the C compiler has them on 32-bit and 64-bit Windows\n\
         # (`cargo xtask vk-gen <vk.xml> --compile <include dir>`, D1160). Do not edit.\n\
         # Headers: Vulkan-Headers {PIN_VERSION}. Compiler: {}.\n\
         # <name> <size, x86> <size, x86-64>, then per member <name>:<type>:<offset>+<size>:<offset>+<size>\n\
         # (`*` for a pointer). Bit-fields have no offset and are left out.\n",
        clang.lines().next().unwrap_or_default()
    );
    for (name, members) in &rows {
        let (x, y) = both()?;
        let _ = write!(s, "{name} {x} {y}");
        for d in members {
            let (at, size) = (both()?, both()?);
            let ty = if d.stars > 0 { "*" } else { m.resolve(&d.ty).0 };
            let _ = write!(s, " {}:{ty}:{}+{}:{}+{}", d.name, at.0, size.0, at.1, size.1);
        }
        s.push('\n');
    }
    util::write(&root.join(COMPILED), &s)?;
    let mut s = format!(
        "# The parameters of Vulkan's commands and their sizes on 32-bit and 64-bit Windows, as the C compiler\n\
         # has them (`cargo xtask vk-gen <vk.xml> --compile <include dir>`, D1160). Do not edit.\n\
         # Registry: {PIN_VERSION}.\n\
         # <command>, then per parameter <type>[*]:<size, x86>+<size, x86-64>:<size of what it points to>, 0+0 for\n\
         # a value and for void. `-` for a command that is not converted.\n"
    );
    for (name, params) in order.iter().zip(&parameters) {
        s.push_str(name);
        for p in params.map_or(&[][..], Vec::as_slice) {
            let (own, behind) = (both()?, both()?);
            let stars = "*".repeat(p.stars);
            let _ = write!(s, " {}{stars}:{}+{}:{}+{}", p.ty, own.0, own.1, behind.0, behind.1);
        }
        s.push_str(if params.is_some() { "\n" } else { " -\n" });
    }
    util::write(&root.join(COMPILED_COMMANDS), &s)?;
    println!("vk-gen: {} structures compiled into {COMPILED}", rows.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<registry>
<types>
<type category="define">typedef uint32_t <name>VkFlags</name>;</type>
<type category="basetype">typedef <type>uint64_t</type> <name>VkDeviceSize</name>;</type>
<type category="handle"><type>VK_DEFINE_HANDLE</type>(<name>VkDevice</name>)</type>
<type category="handle"><type>VK_DEFINE_NON_DISPATCHABLE_HANDLE</type>(<name>VkThing</name>)</type>
<type category="handle"><type>VK_DEFINE_NON_DISPATCHABLE_HANDLE</type>(<name>VkDeferredOperationKHR</name>)</type>
<type category="enum" name="VkStructureType"/>
<type category="enum" name="VkResult"/>
<type category="struct" name="VkBaseOutStructure">
<member><type>VkStructureType</type> <name>sType</name></member>
<member>struct <type>VkBaseOutStructure</type>* <name>pNext</name></member></type>
<type category="struct" name="VkPart"><member><type>uint32_t</type> <name>x</name></member></type>
<type category="struct" name="VkShaderStatisticsInfoAMD"><member><type>size_t</type> <name>n</name></member></type>
<type category="struct" name="VkInfo">
<member values="VK_STRUCTURE_TYPE_INFO"><type>VkStructureType</type> <name>sType</name></member>
<member>const <type>void</type>* <name>pNext</name></member>
<member><type>uint32_t</type> <name>a</name>:24</member>
<member><type>uint32_t</type> <name>b</name>:8</member>
<member><type>VkDeviceSize</type> <name>size</name></member>
<member><type>uint32_t</type> <name>count</name></member>
<member len="count">const <type>VkPart</type>* <name>pParts</name></member>
<member len="count,null-terminated">const <type>char</type>* const* <name>ppNames</name></member>
<member><type>size_t</type> <name>bytes</name></member>
<member><type>VkThing</type> <name>thing</name>[2]</member>
</type>
<type category="struct" name="VkOdd">
<member values="VK_STRUCTURE_TYPE_ODD"><type>VkStructureType</type> <name>sType</name></member>
<member>const <type>void</type>* <name>pNext</name></member>
<member><type>StdVideoOdd</type> <name>odd</name></member>
</type>
</types>
<enums name="VkStructureType" type="enum">
<enum value="7" name="VK_STRUCTURE_TYPE_INFO"/><enum value="8" name="VK_STRUCTURE_TYPE_ODD"/>
</enums>
<commands>
<command><proto><type>void</type> <name>vkSet</name></proto>
<param><type>VkDevice</type> <name>device</name></param>
<param><type>float</type> <name>values</name>[4]</param></command>
<command><proto><type>void</type> <name>vkGet</name></proto>
<param><type>VkDevice</type> <name>device</name></param>
<param><type>uint32_t</type>* <name>pCount</name></param>
<param len="pCount"><type>VkInfo</type>* <name>pInfos</name></param></command>
<command successcodes="VK_SUCCESS,VK_OPERATION_DEFERRED_KHR"><proto><type>VkResult</type> <name>vkMake</name></proto>
<param><type>VkDevice</type> <name>device</name></param>
<param optional="true"><type>VkDeferredOperationKHR</type> <name>deferredOperation</name></param>
<param noautovalidity="true">const <type>VkInfo</type>* <name>pInfo</name></param>
<param><type>VkBaseOutStructure</type>* <name>pAny</name></param></command>
<command successcodes="VK_SUCCESS"><proto><type>VkResult</type> <name>vkJoin</name></proto>
<param><type>VkDevice</type> <name>device</name></param>
<param><type>VkDeferredOperationKHR</type> <name>operation</name></param></command>
</commands>
<feature api="vulkan" name="VK_VERSION_1_0" number="1.0"><require>
<type name="VkInfo"/><type name="VkOdd"/><command name="vkSet"/><command name="vkGet"/><command name="vkMake"/>
</require></feature>
<extensions>
<extension name="VK_KHR_deferred_host_operations" number="269" supported="vulkan"><require>
<type name="VkDeferredOperationKHR"/><command name="vkJoin"/></require></extension>
</extensions>
</registry>"#;

    fn f(at32: u32, at64: u32, kind: K) -> F {
        F { at: (at32, at64), kind }
    }

    #[test]
    fn layouts_of_a_small_registry() {
        let m = Model::parse(XML).unwrap();
        // The bit-fields share four bytes; 64-bit integers are aligned in
        // both.
        assert_eq!(m.layout("VkInfo", Width::X86), Some((56, 8)));
        assert_eq!(m.layout("VkInfo", Width::X64), Some((80, 8)));
        assert_eq!(m.layout("VkOdd", Width::X86), None);

        let t = Tables::build(&m, &["vkSet", "vkGet", "vkMake", "vkJoin"]).unwrap();
        let strings = K::Pointer { to: To::Address, len: Len::At(24), out: false, loose: false };
        assert_eq!(
            t.layouts["VkInfo"],
            [
                f(0, 0, K::Same(4)),
                f(4, 8, K::Next),
                f(8, 16, K::Same(20)),
                f(28, 40, K::Address),
                f(32, 48, strings),
                f(36, 56, K::Size),
                f(40, 64, K::Same(16)),
            ]
        );
        assert_eq!(t.refused, BTreeMap::from([("VkOdd".to_string(), "Video")]));
        assert_eq!(
            t.plans[0],
            Ok(vec![f(0, 0, K::Dispatchable("Device")), f(8, 8, K::Address)]),
            "an array parameter is a pointer"
        );
        let infos = K::Pointer { to: To::Struct("VkInfo".into()), len: Len::Behind(8), out: true, loose: false };
        assert_eq!(t.plans[1].as_ref().unwrap()[2], f(16, 16, infos));

        let info = K::Pointer { to: To::Struct("VkInfo".into()), len: Len::One, out: false, loose: true };
        let device = f(0, 0, K::Dispatchable("Device"));
        assert_eq!(
            t.plans[2],
            Ok(vec![device.clone(), f(8, 8, K::Deferred), f(16, 16, info), f(24, 24, K::Chain)]),
            "it may be deferred, and answers with any structure"
        );
        assert_eq!(t.plans[3], Ok(vec![device, f(8, 8, K::Same(8))]), "an operation's own command");
        // One that may be deferred without an operation to say so.
        let m = Model::parse(
            &XML.replace("<command><proto>", "<command successcodes=\"VK_OPERATION_DEFERRED_KHR\"><proto>"),
        );
        assert!(Tables::build(&m.unwrap(), &["vkSet"]).is_err());
    }
}
