//! `cargo xtask vk-gen <vk.xml> [--check]`: the Vulkan command table
//! (D754) from the pinned registry.
//!
//! The registry is not in the repository: its version and SHA-256 are
//! pinned below and in `docs/m10-evidence/vulkan-scope/README.md`, and a
//! different file is refused. The table keeps every index it already has
//! (read back from the committed file) and appends new commands.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use xmlparser::{ElementEnd, Token, Tokenizer};

use crate::util::{self, Result};

mod layouts;
mod thunks86;

pub const TABLE: &str = "crates/nt-types/src/vulkan/table.rs";
pub const THUNKS: &str = "guest-dlls/vulkan-1/src/thunks.rs";
pub const DEF: &str = "guest-dlls/vulkan-1/exports.def";
const PIN_VERSION: &str = "1.4.363";
const PIN_HEADER: u32 = 363;
const PIN_SHA256: &str = "55ec60950cfb18c3575dcf5fd52741b2bb70eb1e466408f803a91049973ee6fb";

/// The extensions whose commands `vulkan-1.dll` exports by name (D754).
const EXPORTED_EXTENSIONS: [&str; 5] =
    ["VK_KHR_surface", "VK_KHR_swapchain", "VK_KHR_display", "VK_KHR_display_swapchain", "VK_KHR_win32_surface"];

/// The commands `vulkan-1.dll`'s `lib.rs` wraps: their generated thunk is
/// neither exported nor in the table, the wrapper of the same name in
/// `lib.rs` is, and it calls the thunk (`vkCreateDevice`, D948).
const WRAPPED: [&str; 1] = ["vkCreateDevice"];

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let (input, check) = match args {
        [input] if !input.starts_with('-') => (input, false),
        [input, flag] if flag == "--check" => (input, true),
        [input, flag, _] if flag == "--compile" => (input, false),
        _ => return Err(format!("usage: vk-gen <vk.xml> [--check | --compile <include dir>], not {args:?}")),
    };
    let input = Path::new(input);
    let hash = crate::corpus::sha256(input)?;
    if hash != PIN_SHA256 {
        return Err(format!(
            "{}: SHA-256 {hash}, not the pinned {PIN_VERSION} registry's {PIN_SHA256}",
            input.display()
        ));
    }
    let xml = util::read(input)?;
    let registry = Registry::parse(&xml)?;
    let table = root.join(TABLE);
    let previous = if table.exists() { previous_order(&util::read(&table)?) } else { Vec::new() };
    let order = order(&registry, &previous)?;
    if let [_, _, headers] = args {
        return layouts::probe(root, &xml, &order, Path::new(headers));
    }
    let outputs = [
        (TABLE, render(&registry, &order)?),
        (THUNKS, render_thunks(&registry, &order)),
        (DEF, render_def(&registry, &order)),
        (thunks86::THUNKS86, thunks86::render(&xml, &registry, &order)?),
        (layouts::LAYOUTS, layouts::render(&xml, &order)?),
    ];
    if check {
        for (path, text) in &outputs {
            if util::read(&root.join(path))? != *text {
                return Err(format!("{path} is stale: run `cargo xtask vk-gen {}`", input.display()));
            }
        }
        println!("vk-gen: {} up to date", outputs.map(|(path, _)| path).join(", "));
        return Ok(());
    }
    for (path, text) in &outputs {
        util::write(&root.join(path), text)?;
    }
    println!(
        "vk-gen: {} commands, {} extensions, {} structures written",
        order.len(),
        registry.extensions.len(),
        registry.structures.len()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// A small element tree over xmlparser.

#[derive(Debug, Default)]
struct Element {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<Node>,
}

#[derive(Debug)]
enum Node {
    Element(Element),
    Text(String),
}

impl Element {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn elements<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + use<'a> {
        self.children.iter().filter_map(move |n| match n {
            Node::Element(e) if e.name == name => Some(e),
            _ => None,
        })
    }

    fn element<'a>(&'a self, name: &'a str) -> Option<&'a Element> {
        self.elements(name).next()
    }

    /// The concatenated text of the element and its descendants.
    fn text(&self) -> String {
        let mut s = String::new();
        self.collect_text(&mut s);
        s
    }

    fn collect_text(&self, s: &mut String) {
        for n in &self.children {
            match n {
                Node::Text(t) => s.push_str(t),
                Node::Element(e) if e.name == "comment" => {}
                Node::Element(e) => e.collect_text(s),
            }
        }
    }

    /// The text before and after the `<name>` child: a declarator's
    /// qualifiers and pointer stars, then its array bounds and bit width.
    fn around_name(&self) -> (String, String) {
        let (mut before, mut after, mut seen) = (String::new(), String::new(), false);
        for n in &self.children {
            let out = if seen { &mut after } else { &mut before };
            match n {
                Node::Text(t) => out.push_str(t),
                Node::Element(e) if e.name == "comment" => {}
                Node::Element(e) if e.name == "name" => seen = true,
                Node::Element(e) => e.collect_text(out),
            }
        }
        (before, after)
    }

    /// True when the element's `api` attribute, if any, names `vulkan`.
    fn for_vulkan(&self, key: &str) -> bool {
        self.attr(key).is_none_or(|v| v.split(',').any(|a| a == "vulkan"))
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn parse_tree(xml: &str) -> Result<Element> {
    let mut stack = vec![Element::default()];
    for token in Tokenizer::from(xml) {
        let token = token.map_err(|e| format!("vk.xml: {e}"))?;
        match token {
            Token::ElementStart { local, .. } => {
                stack.push(Element { name: local.as_str().into(), ..Element::default() })
            }
            Token::Attribute { local, value, .. } => {
                let top = stack.last_mut().ok_or("vk.xml: attribute outside an element")?;
                top.attrs.push((local.as_str().into(), unescape(value.as_str())));
            }
            Token::ElementEnd { end: ElementEnd::Open, .. } => {}
            Token::ElementEnd { end: ElementEnd::Close(..) | ElementEnd::Empty, .. } => {
                let done = stack.pop().ok_or("vk.xml: unbalanced end tag")?;
                stack.last_mut().ok_or("vk.xml: unbalanced end tag")?.children.push(Node::Element(done));
            }
            Token::Text { text } => {
                if let Some(top) = stack.last_mut() {
                    top.children.push(Node::Text(unescape(text.as_str())));
                }
            }
            _ => {}
        }
    }
    let doc = stack.pop().filter(|_| stack.is_empty()).ok_or("vk.xml: unclosed elements")?;
    doc.children
        .into_iter()
        .find_map(|n| match n {
            Node::Element(e) if e.name == "registry" => Some(e),
            _ => None,
        })
        .ok_or_else(|| "vk.xml: no <registry>".into())
}

// ---------------------------------------------------------------------------
// The registry's commands and extensions.

#[derive(Clone, Debug, PartialEq, Eq)]
struct Shape {
    params: u8,
    floats: u16,
    ret: &'static str,
    dispatch: &'static str,
    /// Each parameter's Win64 type, for the guest thunk; `None` when one
    /// is of a type with no known width (a platform type), and the
    /// command gets no thunk.
    classes: Option<Vec<Class>>,
    /// Bit `i` set when parameter `i` is a `const VkAllocationCallbacks*`.
    allocator: u16,
}

/// A parameter's Win64 type: how the guest thunk receives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    U8,
    U16,
    U32,
    U64,
    F32,
}

impl Class {
    fn rust(self) -> &'static str {
        match self {
            Class::U8 => "u8",
            Class::U16 => "u16",
            Class::U32 => "u32",
            Class::U64 => "u64",
            Class::F32 => "f32",
        }
    }
}

#[derive(Debug)]
struct Ext {
    name: String,
    number: u32,
    kind: &'static str,
    platform: Option<String>,
    provisional: bool,
}

#[derive(Debug)]
enum Origin {
    Core(u8),
    Extensions(Vec<u16>),
}

#[derive(Debug)]
struct Registry {
    /// Every command with a `vulkan` origin, in document order.
    order: Vec<String>,
    shapes: HashMap<String, Shape>,
    origins: HashMap<String, Origin>,
    extensions: Vec<Ext>,
    /// Every structure with a fixed `sType` whose size is known:
    /// (`sType`, size, name), by `sType`.
    structures: Vec<(u32, u32, String)>,
}

fn ret_kind(ty: &str) -> Result<&'static str> {
    Ok(match ty {
        "void" => "Void",
        "VkResult" => "I32",
        "VkBool32" | "uint32_t" => "U32",
        "uint64_t" | "VkDeviceAddress" | "VkDeviceSize" => "U64",
        "PFN_vkVoidFunction" => "Ptr",
        other => return Err(format!("vk.xml: unhandled return type {other}")),
    })
}

fn dispatch_kind(ty: &str) -> &'static str {
    match ty {
        "VkInstance" => "Instance",
        "VkPhysicalDevice" => "PhysicalDevice",
        "VkDevice" => "Device",
        "VkQueue" => "Queue",
        "VkCommandBuffer" => "CommandBuffer",
        _ => "Global",
    }
}

impl Registry {
    fn parse(xml: &str) -> Result<Registry> {
        let root = parse_tree(xml)?;
        let types = Types::parse(&root)?;
        let commands = root.element("commands").ok_or("vk.xml: no <commands>")?;

        // Shapes of the commands that are not aliases, then aliases.
        let mut shapes: HashMap<String, Shape> = HashMap::new();
        let mut aliases: Vec<(String, String)> = Vec::new();
        let mut declared: Vec<String> = Vec::new();
        for c in commands.elements("command") {
            if !c.for_vulkan("api") {
                continue;
            }
            if let Some(target) = c.attr("alias") {
                let name = c.attr("name").ok_or("vk.xml: alias without a name")?;
                aliases.push((name.into(), target.into()));
                declared.push(name.into());
                continue;
            }
            let proto = c.element("proto").ok_or("vk.xml: command without <proto>")?;
            let name = proto.element("name").ok_or("vk.xml: <proto> without <name>")?.text();
            let ret = proto.element("type").ok_or_else(|| format!("{name}: no return type"))?.text();
            let mut params = 0u8;
            let mut floats = 0u16;
            let mut dispatch = "Global";
            let mut classes = Some(Vec::new());
            let mut allocator = 0u16;
            for p in c.elements("param").filter(|p| p.for_vulkan("api")) {
                let ty = p.element("type").ok_or_else(|| format!("{name}: param without <type>"))?.text();
                let text = p.text();
                let by_pointer = text.contains('*') || text.contains('[');
                if ty == "VkAllocationCallbacks" && by_pointer {
                    allocator |= 1 << params;
                }
                let class = if by_pointer { Some(Class::U64) } else { types.class(&ty) };
                classes = classes.and_then(|mut v: Vec<Class>| {
                    v.push(class?);
                    Some(v)
                });
                if params == 0 && !by_pointer {
                    dispatch = dispatch_kind(&ty);
                }
                if ty == "double" && !by_pointer {
                    return Err(format!("{name}: a double parameter"));
                }
                if ty == "float" && !by_pointer {
                    floats |= 1 << params;
                }
                params += 1;
                if usize::from(params) >= nt_types::vulkan::BLOCK_SLOTS {
                    return Err(format!("{name}: more than {} parameters", nt_types::vulkan::BLOCK_SLOTS - 1));
                }
            }
            if floats.count_ones() > 3 {
                return Err(format!("{name}: more than three float parameters"));
            }
            shapes.insert(name.clone(), Shape { params, floats, ret: ret_kind(&ret)?, dispatch, classes, allocator });
            declared.push(name);
        }
        for (name, target) in &aliases {
            let shape = shapes.get(target).cloned().ok_or_else(|| format!("{name}: alias of unknown {target}"))?;
            shapes.insert(name.clone(), shape);
        }

        // Core versions.
        let mut origins: HashMap<String, Origin> = HashMap::new();
        for f in root.elements("feature").filter(|f| f.for_vulkan("api")) {
            let number = f.attr("number").ok_or("vk.xml: feature without a number")?;
            let minor = match number.split_once('.') {
                Some(("1", m)) => m.parse::<u8>().map_err(|_| format!("vk.xml: feature number {number}"))?,
                _ => return Err(format!("vk.xml: feature number {number}")),
            };
            for r in f.elements("require").filter(|r| r.for_vulkan("api")) {
                for c in r.elements("command") {
                    let name = c.attr("name").ok_or("vk.xml: <command> without a name")?;
                    origins.entry(name.into()).or_insert(Origin::Core(minor));
                }
            }
        }

        // Extensions.
        let mut extensions = Vec::new();
        let exts = root.element("extensions").ok_or("vk.xml: no <extensions>")?;
        for e in exts.elements("extension") {
            if !e.attr("supported").is_some_and(|s| s.split(',').any(|a| a == "vulkan")) {
                continue;
            }
            let name = e.attr("name").ok_or("vk.xml: extension without a name")?;
            let number = e.attr("number").and_then(|n| n.parse().ok()).ok_or_else(|| format!("{name}: no number"))?;
            let kind = match e.attr("type") {
                Some("instance") => "Instance",
                Some("device") => "Device",
                other => return Err(format!("{name}: type {other:?}")),
            };
            let index = u16::try_from(extensions.len()).map_err(|_| "vk.xml: too many extensions")?;
            extensions.push(Ext {
                name: name.into(),
                number,
                kind,
                platform: e.attr("platform").map(str::to_string),
                provisional: e.attr("provisional") == Some("true"),
            });
            for r in e.elements("require").filter(|r| r.for_vulkan("api")) {
                for c in r.elements("command") {
                    let cmd = c.attr("name").ok_or("vk.xml: <command> without a name")?;
                    match origins.entry(cmd.into()).or_insert_with(|| Origin::Extensions(Vec::new())) {
                        Origin::Core(_) => {}
                        Origin::Extensions(list) => {
                            if !list.contains(&index) {
                                list.push(index);
                            }
                        }
                    }
                }
            }
        }

        // Keep the commands some vulkan feature or extension requires.
        let order: Vec<String> = declared.into_iter().filter(|n| origins.contains_key(n)).collect();
        for name in origins.keys() {
            if !shapes.contains_key(name) {
                return Err(format!("vk.xml: {name} required but not declared"));
            }
        }
        let structures = types.structures(&root, &extensions)?;
        Ok(Registry { order, shapes, origins, extensions, structures })
    }

    fn exported(&self, name: &str) -> bool {
        match &self.origins[name] {
            Origin::Core(_) => true,
            Origin::Extensions(list) => {
                list.iter().any(|&i| EXPORTED_EXTENSIONS.contains(&self.extensions[usize::from(i)].name.as_str()))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Types: parameter widths and structure sizes (x86-64; Windows' LLP64 and
// Linux' LP64 agree, as no Vulkan type is a `long`).

#[derive(Clone, Debug)]
enum TypeDef {
    /// A value of known size and alignment; `class` when it can be passed
    /// by value.
    Scalar {
        size: u32,
        align: u32,
        class: Option<Class>,
    },
    Struct {
        members: Vec<Member>,
        union: bool,
    },
    Alias(String),
    /// Only ever behind a pointer (`void`, platform types of unknown size).
    Opaque,
}

#[derive(Clone, Debug)]
struct Member {
    ty: String,
    pointer: bool,
    /// Array bounds, numbers or API constants.
    dims: Vec<String>,
    bits: Option<u32>,
}

#[derive(Debug, Default)]
struct Types {
    defs: HashMap<String, TypeDef>,
    constants: HashMap<String, u32>,
}

fn scalar(size: u32, class: Option<Class>) -> TypeDef {
    TypeDef::Scalar { size, align: size, class }
}

impl Types {
    fn parse(root: &Element) -> Result<Types> {
        let mut t = Types::default();
        for (name, size, class) in [
            ("char", 1, None),
            ("uint8_t", 1, Some(Class::U8)),
            ("int8_t", 1, Some(Class::U8)),
            ("uint16_t", 2, Some(Class::U16)),
            ("int16_t", 2, Some(Class::U16)),
            ("uint32_t", 4, Some(Class::U32)),
            ("int32_t", 4, Some(Class::U32)),
            ("int", 4, Some(Class::U32)),
            ("uint64_t", 8, Some(Class::U64)),
            ("int64_t", 8, Some(Class::U64)),
            ("size_t", 8, Some(Class::U64)),
            ("float", 4, Some(Class::F32)),
            ("double", 8, None),
            // windows.h, as Win64 has them.
            ("HINSTANCE", 8, Some(Class::U64)),
            ("HWND", 8, Some(Class::U64)),
            ("HMONITOR", 8, Some(Class::U64)),
            ("HANDLE", 8, Some(Class::U64)),
            ("LPCWSTR", 8, Some(Class::U64)),
            ("DWORD", 4, Some(Class::U32)),
        ] {
            t.defs.insert(name.into(), scalar(size, class));
        }
        t.defs.insert("void".into(), TypeDef::Opaque);
        let types = root.element("types").ok_or("vk.xml: no <types>")?;
        for ty in types.elements("type").filter(|e| e.for_vulkan("api")) {
            let name = match ty.attr("name") {
                Some(n) => n.to_string(),
                // A function pointer's name is in its `<proto>` from the
                // 1.4 registries on (`PFN_vk*`).
                None => match ty.element("name").or_else(|| ty.element("proto")?.element("name")) {
                    Some(n) => n.text(),
                    None => continue,
                },
            };
            if t.defs.contains_key(&name) {
                continue;
            }
            if let Some(target) = ty.attr("alias") {
                t.defs.insert(name, TypeDef::Alias(target.into()));
                continue;
            }
            let def = match ty.attr("category") {
                Some("handle" | "funcpointer") => scalar(8, Some(Class::U64)),
                Some("enum") => scalar(4, Some(Class::U32)),
                Some("bitmask" | "basetype") => {
                    if ty.text().contains('*') {
                        scalar(8, Some(Class::U64))
                    } else if let Some(inner) = ty.element("type") {
                        TypeDef::Alias(inner.text())
                    } else {
                        TypeDef::Opaque
                    }
                }
                Some(kind @ ("struct" | "union")) => {
                    let mut members = Vec::new();
                    for m in ty.elements("member").filter(|m| m.for_vulkan("api")) {
                        let inner = m.element("type").ok_or_else(|| format!("{name}: member without <type>"))?.text();
                        let (before, after) = m.around_name();
                        let mut dims = Vec::new();
                        let mut rest = after.as_str();
                        while let Some(open) = rest.find('[') {
                            let close = rest[open..].find(']').ok_or_else(|| format!("{name}: unclosed ["))? + open;
                            dims.push(rest[open + 1..close].trim().to_string());
                            rest = &rest[close + 1..];
                        }
                        let bits = match rest.trim().strip_prefix(':') {
                            Some(b) => Some(b.trim().parse().map_err(|_| format!("{name}: bit width {b}"))?),
                            None => None,
                        };
                        members.push(Member { ty: inner, pointer: before.contains('*'), dims, bits });
                    }
                    TypeDef::Struct { members, union: kind == "union" }
                }
                _ => TypeDef::Opaque,
            };
            t.defs.insert(name, def);
        }
        // 64-bit flag bits (`VkAccessFlagBits2` and the like).
        for e in root.elements("enums") {
            if e.attr("bitwidth") == Some("64")
                && let Some(n) = e.attr("name")
            {
                t.defs.insert(n.into(), scalar(8, Some(Class::U64)));
            }
            if e.attr("name") == Some("API Constants") {
                let mut aliases = Vec::new();
                for c in e.elements("enum") {
                    let Some(n) = c.attr("name") else { continue };
                    if let Some(a) = c.attr("alias") {
                        aliases.push((n.to_string(), a.to_string()));
                    } else if let Some(v) = c.attr("value").and_then(|v| v.parse::<u32>().ok()) {
                        t.constants.insert(n.into(), v);
                    }
                }
                for (n, a) in aliases {
                    if let Some(&v) = t.constants.get(&a) {
                        t.constants.insert(n, v);
                    }
                }
            }
        }
        Ok(t)
    }

    fn resolve<'a>(&'a self, mut name: &'a str) -> Option<&'a TypeDef> {
        for _ in 0..8 {
            match self.defs.get(name)? {
                TypeDef::Alias(a) => name = a,
                def => return Some(def),
            }
        }
        None
    }

    /// How a value of type `name` is passed, `None` when unknown.
    fn class(&self, name: &str) -> Option<Class> {
        match self.resolve(name)? {
            TypeDef::Scalar { class, .. } => *class,
            _ => None,
        }
    }

    /// (size, alignment) of a type, `None` when some part is unknown.
    fn layout(&self, name: &str, memo: &mut HashMap<String, Option<(u32, u32)>>) -> Option<(u32, u32)> {
        if let Some(&l) = memo.get(name) {
            return l;
        }
        memo.insert(name.into(), None); // a cycle is unknown
        let l = match self.resolve(name)? {
            TypeDef::Scalar { size, align, .. } => Some((*size, *align)),
            TypeDef::Opaque | TypeDef::Alias(_) => None,
            TypeDef::Struct { members, union } => self.struct_layout(members, *union, memo),
        };
        memo.insert(name.into(), l);
        l
    }

    fn struct_layout(
        &self,
        members: &[Member],
        union: bool,
        memo: &mut HashMap<String, Option<(u32, u32)>>,
    ) -> Option<(u32, u32)> {
        let round = |v: u32, a: u32| v.div_ceil(a) * a;
        let (mut size, mut max_align) = (0u32, 1u32);
        // The open bit-field unit: (its offset, its size, bits used).
        let mut unit: Option<(u32, u32, u32)> = None;
        for m in members {
            let (mut msize, malign) = if m.pointer { (8, 8) } else { self.layout(&m.ty, memo)? };
            for d in &m.dims {
                let n = d.parse::<u32>().ok().or_else(|| self.constants.get(d).copied())?;
                msize *= n;
            }
            max_align = max_align.max(malign);
            if union {
                size = size.max(msize);
                continue;
            }
            if let Some(bits) = m.bits {
                match unit {
                    Some((_, usize_, used)) if usize_ == msize && used + bits <= msize * 8 => {
                        unit = unit.map(|(o, s, u)| (o, s, u + bits));
                    }
                    _ => {
                        let offset = round(size, malign);
                        size = offset + msize;
                        unit = Some((offset, msize, bits));
                    }
                }
                continue;
            }
            unit = None;
            size = round(size, malign) + msize;
        }
        Some((round(size, max_align), max_align))
    }

    /// `VkStructureType`'s values, by name.
    fn stype_values(root: &Element, extensions: &[Ext]) -> Result<HashMap<String, u32>> {
        let mut v = HashMap::new();
        let value = |e: &Element, ext: Option<u32>| -> Option<u32> {
            if let Some(x) = e.attr("value") {
                return x.parse().ok();
            }
            let offset: u32 = e.attr("offset")?.parse().ok()?;
            let number: u32 = e.attr("extnumber").and_then(|n| n.parse().ok()).or(ext)?;
            Some(1_000_000_000 + (number - 1) * 1000 + offset)
        };
        for e in root.elements("enums").filter(|e| e.attr("name") == Some("VkStructureType")) {
            for c in e.elements("enum") {
                if let (Some(n), Some(x)) = (c.attr("name"), value(c, None)) {
                    v.insert(n.to_string(), x);
                }
            }
        }
        let mut blocks: Vec<(&Element, Option<u32>)> = root.elements("feature").map(|f| (f, None)).collect();
        if let Some(exts) = root.element("extensions") {
            for e in exts.elements("extension") {
                let number = e.attr("number").and_then(|n| n.parse().ok());
                blocks.push((e, number));
            }
        }
        for (block, number) in blocks {
            for r in block.elements("require") {
                for c in r.elements("enum").filter(|c| c.attr("extends") == Some("VkStructureType")) {
                    if c.attr("dir") == Some("-") {
                        continue;
                    }
                    if let (Some(n), Some(x)) = (c.attr("name"), value(c, number)) {
                        v.entry(n.to_string()).or_insert(x);
                    }
                }
            }
        }
        // Extensions not supported for vulkan are in the registry too; the
        // list is only a check that numbers are known.
        let _ = extensions;
        Ok(v)
    }

    /// Every structure with a fixed `sType` and a known size.
    fn structures(&self, root: &Element, extensions: &[Ext]) -> Result<Vec<(u32, u32, String)>> {
        let values = Types::stype_values(root, extensions)?;
        let mut memo = HashMap::new();
        let mut out = Vec::new();
        let types = root.element("types").ok_or("vk.xml: no <types>")?;
        for ty in types.elements("type").filter(|e| e.attr("category") == Some("struct") && e.attr("alias").is_none()) {
            if !ty.for_vulkan("api") {
                continue;
            }
            let Some(name) = ty.attr("name") else { continue };
            let Some(stype) = ty
                .elements("member")
                .find(|m| m.element("name").is_some_and(|n| n.text() == "sType"))
                .and_then(|m| m.attr("values"))
            else {
                continue;
            };
            let Some(&value) = values.get(stype) else { continue };
            if let Some((size, _)) = self.layout(name, &mut memo) {
                out.push((value, size, name.to_string()));
            }
        }
        out.sort();
        out.dedup_by_key(|e| e.0);
        Ok(out)
    }
}

/// The command names of the committed table, in index order.
fn previous_order(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim_start().strip_prefix("Command { name: \""))
        .filter_map(|l| l.split_once('"').map(|(n, _)| n.to_string()))
        .collect()
}

/// The table's order: the committed order first, then new commands.
fn order<'a>(r: &'a Registry, previous: &'a [String]) -> Result<Vec<&'a str>> {
    let mut order: Vec<&str> = Vec::new();
    for name in previous {
        if !r.shapes.contains_key(name) || !r.origins.contains_key(name) {
            return Err(format!("{TABLE}: {name} is no longer in the registry; indexes cannot be reused"));
        }
        order.push(name);
    }
    for name in &r.order {
        if !order.contains(&name.as_str()) {
            order.push(name);
        }
    }
    u16::try_from(order.len()).map_err(|_| "vk.xml: too many commands")?;
    Ok(order)
}

fn render(r: &Registry, order: &[&str]) -> Result<String> {
    let count = order.len() as u16;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "// @generated by `cargo xtask vk-gen` from vk.xml {PIN_VERSION} (SHA-256 {PIN_SHA256}). Do not edit.\n\
         // The Vulkan registry is Apache-2.0 OR MIT (Copyright 2015-2024 The Khronos Group Inc.).\n\
         \n\
         use super::{{Command, Dispatch, ExtKind, Extension, Origin, Ret, Structure}};\n\
         \n\
         /// The registry this table was generated from.\n\
         pub const REGISTRY: &str = \"{PIN_VERSION}\";\n\
         /// Its `VK_HEADER_VERSION`.\n\
         pub const HEADER_VERSION: u32 = {PIN_HEADER};\n"
    );

    let _ = writeln!(
        s,
        "/// Every extension with `vulkan` among its APIs, in registry order.\npub static EXTENSIONS: &[Extension] = &["
    );
    for e in &r.extensions {
        let platform = e.platform.as_ref().map_or("None".to_string(), |p| format!("Some(\"{p}\")"));
        let _ = writeln!(
            s,
            "    Extension {{ name: \"{}\", number: {}, kind: ExtKind::{}, platform: {platform}, provisional: {} }},",
            e.name, e.number, e.kind, e.provisional
        );
    }
    let _ = writeln!(s, "];\n");

    let _ = writeln!(
        s,
        "/// Every command, aliases included; the index is the position.\npub static COMMANDS: &[Command] = &["
    );
    for name in order {
        let shape = &r.shapes[*name];
        let origin = match &r.origins[*name] {
            Origin::Core(minor) => format!("Origin::Core({minor})"),
            Origin::Extensions(list) => {
                let list: Vec<String> = list.iter().map(u16::to_string).collect();
                format!("Origin::Extensions(&[{}])", list.join(", "))
            }
        };
        let _ = writeln!(
            s,
            "    Command {{ name: \"{name}\", params: {}, floats: {:#b}, allocator: {:#b}, ret: Ret::{}, dispatch: Dispatch::{}, origin: {origin}, export: {} }},",
            shape.params,
            shape.floats,
            shape.allocator,
            shape.ret,
            shape.dispatch,
            r.exported(name)
        );
    }
    let _ = writeln!(s, "];\n");

    let mut by_name: Vec<u16> = (0..count).collect();
    by_name.sort_by_key(|&i| order[usize::from(i)]);
    let _ = writeln!(
        s,
        "/// Every structure with a fixed `sType` whose size the registry fixes, by `sType`.\n\
         pub static STRUCTURES: &[Structure] = &["
    );
    for (stype, size, name) in &r.structures {
        let _ = writeln!(s, "    Structure {{ stype: {stype}, size: {size}, name: \"{name}\" }},");
    }
    let _ = writeln!(s, "];\n");

    let _ = writeln!(s, "/// [`COMMANDS`]' indexes, sorted by name.\npub static BY_NAME: &[u16] = &[");
    for chunk in by_name.chunks(16) {
        let line: Vec<String> = chunk.iter().map(u16::to_string).collect();
        let _ = writeln!(s, "    {},", line.join(", "));
    }
    let _ = writeln!(s, "];");

    // Summary counts, for the scoping note.
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for name in order {
        *counts.entry(r.shapes[*name].ret).or_default() += 1;
    }
    eprintln!("vk-gen: returns {counts:?}");
    Ok(s)
}

/// Whether a command's thunk first asks for a direct call (D827): its first
/// parameter is a device, a queue or a command buffer, whose first word is
/// the device's dispatch key. The host publishes a function only for the
/// commands its gate forwards unchanged (`vulkan::engine::path`); for the
/// others the directory answers 0 and the thunk takes the gate.
fn direct_try(shape: &Shape) -> bool {
    matches!(shape.dispatch, "Device" | "Queue" | "CommandBuffer") && shape.ret != "Ptr"
}

/// The parameters that are a `const VkAllocationCallbacks*`.
fn allocator_params(shape: &Shape) -> Vec<u32> {
    (0..16).filter(|&i| shape.allocator & (1 << i) != 0).collect()
}

/// The guest thunks of `vulkan-1.dll` (D754 "The DLL"): one typed Win64
/// function per command that has known parameter types, in table order.
fn render_thunks(r: &Registry, order: &[&str]) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "// @generated by `cargo xtask vk-gen` from vk.xml {PIN_VERSION} (SHA-256 {PIN_SHA256}). Do not edit.\n\
         //! The commands' thunks: each stores its arguments in a block and makes\n\
         //! one `MinwineVulkan` call (D754). Exported ones are named in\n\
         //! `exports.def`; the rest are reached through `vkGet*ProcAddr`.\n\
         //! A command of a device, a queue or a command buffer first asks for a\n\
         //! direct call of the host's function (D827, `ptr::direct`), with a\n\
         //! NULL `pAllocator` only.\n\
         \n\
         #![allow(non_snake_case, clippy::too_many_arguments, clippy::unnecessary_cast)]\n\
         \n\
         use crate::call;\n"
    );
    let mut table = String::new();
    for (index, name) in order.iter().enumerate() {
        let shape = &r.shapes[*name];
        if shape.ret == "Ptr" {
            // vkGetInstanceProcAddr and vkGetDeviceProcAddr: lib.rs.
            let _ = writeln!(table, "        {index} => crate::{name} as *const () as usize,");
            continue;
        }
        let Some(classes) = &shape.classes else { continue };
        let params: Vec<String> = classes.iter().enumerate().map(|(i, c)| format!("a{i}: {}", c.rust())).collect();
        let args: Vec<String> = classes
            .iter()
            .enumerate()
            .map(|(i, c)| match c {
                Class::U64 => format!("a{i}"),
                Class::U8 | Class::U16 | Class::U32 => format!("u64::from(a{i})"),
                Class::F32 => format!("u64::from(a{i}.to_bits())"),
            })
            .collect();
        let (ret, conv) = match shape.ret {
            "Void" => ("", ";"),
            "I32" => (" -> i32", " as u32 as i32"),
            "U32" => (" -> u32", " as u32"),
            _ => (" -> u64", ""),
        };
        let wrapped = WRAPPED.contains(name);
        if r.exported(name) && !wrapped {
            let _ = writeln!(s, "#[unsafe(no_mangle)]");
        }
        let slow = format!("call({index}, &[{}]){conv}", args.join(", "));
        let body = if direct_try(shape) {
            // D827: the host function's own type, the same parameters as
            // the thunk's, for a System V call.
            let types: Vec<&str> = classes.iter().map(|c| c.rust()).collect();
            let names: Vec<String> = (0..classes.len()).map(|i| format!("a{i}")).collect();
            // A pAllocator other than NULL takes the gate, which passes the
            // driver NULL (D754 "Filtering"): a NULL handle never goes direct.
            let handle = match allocator_params(shape).as_slice() {
                [] => "a0".to_string(),
                params => {
                    let nulls: Vec<String> = params.iter().map(|p| format!("a{p} == 0")).collect();
                    format!("if {} {{ a0 }} else {{ 0 }}", nulls.join(" && "))
                }
            };
            format!(
                "    match crate::ptr::direct({handle}, {index}) {{\n        \
                 0 => {{ {slow} }}\n        \
                 f => crate::ptr::direct_call({index}, f, |g: extern \"sysv64\" fn({}){ret}| g({})),\n    }}",
                types.join(", "),
                names.join(", ")
            )
        } else {
            format!("    {slow}")
        };
        let _ = writeln!(s, "pub extern \"system\" fn {name}({}){ret} {{\n{body}\n}}\n", params.join(", "));
        let owner = if wrapped { "crate::" } else { "" };
        let _ = writeln!(table, "        {index} => {owner}{name} as *const () as usize,");
    }
    let _ = writeln!(
        s,
        "/// The thunk of command `index`, 0 when it has none.\n\
         pub fn thunk(index: u16) -> usize {{\n    match index {{\n{table}        _ => 0,\n    }}\n}}"
    );
    s
}

/// `vulkan-1.dll`'s exports: the commands of Vulkan 1.0 to 1.4 and of the
/// WSI extensions, in table order.
fn render_def(r: &Registry, order: &[&str]) -> String {
    let mut s = format!(
        "; @generated by `cargo xtask vk-gen` from vk.xml {PIN_VERSION}. Do not edit.\n\
         ; Exports of our vulkan-1.dll (D754): the core commands of Vulkan 1.0\n\
         ; to 1.4 and the commands of {}, by name.\n\
         LIBRARY vulkan-1.dll\nEXPORTS\n",
        EXPORTED_EXTENSIONS.join(", ")
    );
    for name in order {
        if r.exported(name) {
            s.push_str(name);
            s.push('\n');
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<registry>
  <types>
    <type category="handle"><type>VK_DEFINE_HANDLE</type>(<name>VkCommandBuffer</name>)</type>
    <type category="handle"><type>VK_DEFINE_HANDLE</type>(<name>VkInstance</name>)</type>
    <type category="basetype">typedef <type>uint32_t</type> <name>VkFlags</name>;</type>
    <type category="bitmask">typedef <type>VkFlags</type> <name>VkThingFlags</name>;</type>
    <type category="struct" name="VkThing">
      <member values="VK_STRUCTURE_TYPE_THING"><type>VkStructureType</type> <name>sType</name></member>
      <member>const <type>void</type>* <name>pNext</name></member>
      <member><type>VkThingFlags</type> <name>flags</name></member>
      <member><type>char</type> <name>name</name>[<enum>VK_MAX_X</enum>]</member>
      <member><type>uint32_t</type> <name>a</name>:24</member>
      <member><type>uint32_t</type> <name>b</name>:8</member>
      <member><type>uint64_t</type> <name>c</name><comment>[not an array]</comment></member>
    </type>
    <type name="VkStructureType" category="enum"/>
    <type category="funcpointer">
      <proto><type>void</type> <name>PFN_vkNotify</name></proto>
      <param><type>void</type>* <name>pUserData</name></param>
    </type>
    <type category="struct" name="VkCallbackThing">
      <member values="VK_STRUCTURE_TYPE_CALLBACK_THING"><type>VkStructureType</type> <name>sType</name></member>
      <member><type>PFN_vkNotify</type> <name>pfnNotify</name></member>
    </type>
  </types>
  <enums name="API Constants"><enum type="uint32_t" value="5" name="VK_MAX_X"/></enums>
  <enums name="VkStructureType" type="enum"><enum value="7" name="VK_STRUCTURE_TYPE_THING"/><enum value="8" name="VK_STRUCTURE_TYPE_CALLBACK_THING"/></enums>
  <commands>
    <command><proto><type>VkResult</type> <name>vkCreateInstance</name></proto>
      <param>const <type>VkInstanceCreateInfo</type>* <name>pCreateInfo</name></param>
      <param>const <type>VkAllocationCallbacks</type>* <name>pAllocator</name></param>
      <param><type>VkInstance</type>* <name>pInstance</name></param></command>
    <command api="vulkan"><proto><type>void</type> <name>vkCmdSetDepthBias</name></proto>
      <param><type>VkCommandBuffer</type> <name>commandBuffer</name></param>
      <param><type>float</type> <name>a</name></param>
      <param><type>float</type> <name>b</name></param>
      <param><type>float</type> <name>c</name></param></command>
    <command api="vulkansc"><proto><type>void</type> <name>vkCmdSetDepthBias</name></proto>
      <param><type>VkCommandBuffer</type> <name>commandBuffer</name></param></command>
    <command><proto><type>void</type> <name>vkCmdSetBlendConstants</name></proto>
      <param><type>VkCommandBuffer</type> <name>commandBuffer</name></param>
      <param>const <type>float</type> <name>blendConstants</name>[4]</param></command>
    <command><proto><type>VkResult</type> <name>vkCreateWin32SurfaceKHR</name></proto>
      <param><type>VkInstance</type> <name>instance</name></param></command>
    <command><proto><type>void</type> <name>vkUnused</name></proto></command>
    <command name="vkCmdSetDepthBiasEXT" alias="vkCmdSetDepthBias"/>
  </commands>
  <feature api="vulkan,vulkansc" name="VK_VERSION_1_0" number="1.0">
    <require><command name="vkCreateInstance"/><command name="vkCmdSetDepthBias"/><command name="vkCmdSetBlendConstants"/></require>
  </feature>
  <feature api="vulkansc" name="VKSC_VERSION_1_0" number="1.0"><require><command name="vkUnused"/></require></feature>
  <extensions>
    <extension name="VK_KHR_win32_surface" number="10" type="instance" platform="win32" supported="vulkan,vulkansc">
      <require><command name="vkCreateWin32SurfaceKHR"/></require></extension>
    <extension name="VK_EXT_depth_bias_x" number="11" type="device" supported="vulkan">
      <require><command name="vkCmdSetDepthBiasEXT"/></require></extension>
    <extension name="VK_EXT_off" number="12" type="device" supported="disabled">
      <require><command name="vkUnused"/></require></extension>
  </extensions>
</registry>"#;

    #[test]
    fn parses_shapes_origins_and_aliases() {
        let r = Registry::parse(SAMPLE).unwrap();
        assert_eq!(
            r.order,
            [
                "vkCreateInstance",
                "vkCmdSetDepthBias",
                "vkCmdSetBlendConstants",
                "vkCreateWin32SurfaceKHR",
                "vkCmdSetDepthBiasEXT"
            ]
        );
        assert_eq!(
            r.shapes["vkCreateInstance"],
            Shape {
                params: 3,
                floats: 0,
                ret: "I32",
                dispatch: "Global",
                classes: Some(vec![Class::U64; 3]),
                allocator: 0b10
            }
        );
        assert_eq!(
            r.shapes["vkCmdSetDepthBias"],
            Shape {
                params: 4,
                floats: 0b1110,
                ret: "Void",
                dispatch: "CommandBuffer",
                classes: Some(vec![Class::U64, Class::F32, Class::F32, Class::F32]),
                allocator: 0
            }
        );
        assert_eq!(r.shapes["vkCmdSetBlendConstants"].floats, 0);
        assert_eq!(r.shapes["vkCmdSetDepthBiasEXT"], r.shapes["vkCmdSetDepthBias"]);
        assert!(r.exported("vkCreateWin32SurfaceKHR"));
        assert!(!r.exported("vkCmdSetDepthBiasEXT"));
        assert_eq!(r.extensions.len(), 2);
        // sType 4 + pad 4, pNext 8, flags 4, name 5, pad 3, bits 4, pad 4, c 8.
        // A function pointer named in its <proto> (1.4 registries) is 8 bytes.
        assert_eq!(r.structures, [(7, 40, "VkThing".to_string()), (8, 16, "VkCallbackThing".to_string())]);
        assert_eq!(r.shapes["vkCmdSetDepthBias"].classes, Some(vec![Class::U64, Class::F32, Class::F32, Class::F32]));
        assert_eq!(r.shapes["vkCreateInstance"].classes, Some(vec![Class::U64; 3]));
    }

    #[test]
    fn keeps_indexes_and_appends() {
        let r = Registry::parse(SAMPLE).unwrap();
        let first = render(&r, &order(&r, &[]).unwrap()).unwrap();
        let previous = previous_order(&first);
        assert_eq!(previous, r.order);
        let mut reordered = previous.clone();
        reordered.swap(0, 1);
        let again = render(&r, &order(&r, &reordered[..2]).unwrap()).unwrap();
        assert_eq!(previous_order(&again)[..2], reordered[..2]);
        assert_eq!(previous_order(&again).len(), r.order.len());
        assert!(order(&r, &["vkGone".to_string()]).is_err());
    }

    /// D827: a command buffer's command asks for a direct call first, with
    /// its own parameter types; an instance's command only takes the gate.
    #[test]
    fn command_buffer_thunks_try_a_direct_call() {
        let r = Registry::parse(SAMPLE).unwrap();
        let t = render_thunks(&r, &r.order.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(t.contains(
            "pub extern \"system\" fn vkCmdSetDepthBias(a0: u64, a1: f32, a2: f32, a3: f32) {\n    \
             match crate::ptr::direct(a0, 1) {\n        \
             0 => { call(1, &[a0, u64::from(a1.to_bits()), u64::from(a2.to_bits()), u64::from(a3.to_bits())]); }\n        \
             f => crate::ptr::direct_call(1, f, |g: extern \"sysv64\" fn(u64, f32, f32, f32)| g(a0, a1, a2, a3)),\n    }\n}"
        ), "{t}");
        assert!(t.contains("pub extern \"system\" fn vkCreateInstance(a0: u64, a1: u64, a2: u64) -> i32 {\n    call(0, &[a0, a1, a2]) as u32 as i32\n}"), "{t}");
    }

    /// A device's commands ask for a direct call too; one with a
    /// `pAllocator` asks only when it is NULL (a NULL handle never goes
    /// direct), so a non-NULL one reaches the gate, which clears it.
    #[test]
    fn device_thunks_try_a_direct_call_with_a_null_allocator_only() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<registry>
  <types>
    <type category="handle"><type>VK_DEFINE_HANDLE</type>(<name>VkDevice</name>)</type>
    <type category="handle"><type>VK_DEFINE_HANDLE</type>(<name>VkPhysicalDevice</name>)</type>
    <type category="handle"><type>VK_DEFINE_NON_DISPATCHABLE_HANDLE</type>(<name>VkThing</name>)</type>
  </types>
  <commands>
    <command><proto><type>VkResult</type> <name>vkResetThing</name></proto>
      <param><type>VkDevice</type> <name>device</name></param>
      <param><type>uint32_t</type> <name>count</name></param>
      <param>const <type>VkThing</type>* <name>pThings</name></param></command>
    <command><proto><type>void</type> <name>vkDestroyThing</name></proto>
      <param><type>VkDevice</type> <name>device</name></param>
      <param><type>VkThing</type> <name>thing</name></param>
      <param>const <type>VkAllocationCallbacks</type>* <name>pAllocator</name></param></command>
    <command><proto><type>void</type> <name>vkGetPhysicalThing</name></proto>
      <param><type>VkPhysicalDevice</type> <name>physicalDevice</name></param>
      <param><type>VkThing</type>* <name>pThing</name></param></command>
  </commands>
  <feature api="vulkan" name="VK_VERSION_1_0" number="1.0">
    <require><command name="vkResetThing"/><command name="vkDestroyThing"/><command name="vkGetPhysicalThing"/></require>
  </feature>
  <extensions/>
</registry>"#;
        let r = Registry::parse(xml).unwrap();
        assert_eq!(r.shapes["vkDestroyThing"].allocator, 0b100);
        let t = render_thunks(&r, &r.order.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(t.contains(
            "pub extern \"system\" fn vkResetThing(a0: u64, a1: u32, a2: u64) -> i32 {\n    \
             match crate::ptr::direct(a0, 0) {\n        \
             0 => { call(0, &[a0, u64::from(a1), a2]) as u32 as i32 }\n        \
             f => crate::ptr::direct_call(0, f, |g: extern \"sysv64\" fn(u64, u32, u64) -> i32| g(a0, a1, a2)),\n    }\n}"
        ), "{t}");
        assert!(
            t.contains(
                "pub extern \"system\" fn vkDestroyThing(a0: u64, a1: u64, a2: u64) {\n    \
             match crate::ptr::direct(if a2 == 0 { a0 } else { 0 }, 1) {\n        \
             0 => { call(1, &[a0, a1, a2]); }\n        \
             f => crate::ptr::direct_call(1, f, |g: extern \"sysv64\" fn(u64, u64, u64)| g(a0, a1, a2)),\n    }\n}"
            ),
            "{t}"
        );
        assert!(
            t.contains("pub extern \"system\" fn vkGetPhysicalThing(a0: u64, a1: u64) {\n    call(2, &[a0, a1]);\n}"),
            "{t}"
        );
    }

    /// D948: a wrapped command's thunk is neither exported nor in the
    /// table; `lib.rs`'s wrapper of the same name is.
    #[test]
    fn a_wrapped_command_leaves_its_export_to_lib_rs() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<registry>
  <types>
    <type category="handle"><type>VK_DEFINE_HANDLE</type>(<name>VkPhysicalDevice</name>)</type>
    <type category="handle"><type>VK_DEFINE_HANDLE</type>(<name>VkDevice</name>)</type>
  </types>
  <commands>
    <command><proto><type>VkResult</type> <name>vkCreateDevice</name></proto>
      <param><type>VkPhysicalDevice</type> <name>physicalDevice</name></param>
      <param>const <type>VkDeviceCreateInfo</type>* <name>pCreateInfo</name></param>
      <param>const <type>VkAllocationCallbacks</type>* <name>pAllocator</name></param>
      <param><type>VkDevice</type>* <name>pDevice</name></param></command>
    <command><proto><type>void</type> <name>vkDestroyDevice</name></proto>
      <param><type>VkDevice</type> <name>device</name></param>
      <param>const <type>VkAllocationCallbacks</type>* <name>pAllocator</name></param></command>
  </commands>
  <feature api="vulkan" name="VK_VERSION_1_0" number="1.0">
    <require><command name="vkCreateDevice"/><command name="vkDestroyDevice"/></require>
  </feature>
  <extensions/>
</registry>"#;
        let r = Registry::parse(xml).unwrap();
        assert!(r.exported("vkCreateDevice"));
        let t = render_thunks(&r, &r.order.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(
            t.contains(
                "\npub extern \"system\" fn vkCreateDevice(a0: u64, a1: u64, a2: u64, a3: u64) -> i32 {\n    \
                 call(0, &[a0, a1, a2, a3]) as u32 as i32\n}"
            ),
            "{t}"
        );
        assert!(!t.contains("#[unsafe(no_mangle)]\npub extern \"system\" fn vkCreateDevice"), "{t}");
        assert!(t.contains("        0 => crate::vkCreateDevice as *const () as usize,"), "{t}");
        assert!(t.contains("#[unsafe(no_mangle)]\npub extern \"system\" fn vkDestroyDevice"), "{t}");
        assert!(t.contains("        1 => vkDestroyDevice as *const () as usize,"), "{t}");
        assert!(render_def(&r, &r.order.iter().map(String::as_str).collect::<Vec<_>>()).contains("\nvkCreateDevice\n"));
    }
}
