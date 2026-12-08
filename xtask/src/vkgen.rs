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

pub const TABLE: &str = "crates/nt-types/src/vulkan/table.rs";
const PIN_VERSION: &str = "1.3.275";
const PIN_HEADER: u32 = 275;
const PIN_SHA256: &str = "3d9a86fcf699a25bf240d1becfeaa063860254cf4eb06523d250c3e2dc4c7017";

/// The extensions whose commands `vulkan-1.dll` exports by name (D754).
const EXPORTED_EXTENSIONS: [&str; 5] =
    ["VK_KHR_surface", "VK_KHR_swapchain", "VK_KHR_display", "VK_KHR_display_swapchain", "VK_KHR_win32_surface"];

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let (input, check) = match args {
        [input] if !input.starts_with('-') => (input, false),
        [input, flag] if flag == "--check" => (input, true),
        _ => return Err(format!("usage: vk-gen <vk.xml> [--check], not {args:?}")),
    };
    let input = Path::new(input);
    let hash = crate::corpus::sha256(input)?;
    if hash != PIN_SHA256 {
        return Err(format!(
            "{}: SHA-256 {hash}, not the pinned {PIN_VERSION} registry's {PIN_SHA256}",
            input.display()
        ));
    }
    let registry = Registry::parse(&util::read(input)?)?;
    let out = root.join(TABLE);
    let previous = if out.exists() { previous_order(&util::read(&out)?) } else { Vec::new() };
    let text = render(&registry, &previous)?;
    if check {
        let current = util::read(&out)?;
        if current != text {
            return Err(format!("{TABLE} is stale: run `cargo xtask vk-gen {}`", input.display()));
        }
        println!("vk-gen: {TABLE} up to date");
        return Ok(());
    }
    util::write(&out, &text)?;
    println!("vk-gen: {} commands, {} extensions written to {TABLE}", registry.order.len(), registry.extensions.len());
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
                Node::Element(e) => e.collect_text(s),
            }
        }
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
            for p in c.elements("param").filter(|p| p.for_vulkan("api")) {
                let ty = p.element("type").ok_or_else(|| format!("{name}: param without <type>"))?.text();
                let text = p.text();
                let by_pointer = text.contains('*') || text.contains('[');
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
            shapes.insert(name.clone(), Shape { params, floats, ret: ret_kind(&ret)?, dispatch });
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
        Ok(Registry { order, shapes, origins, extensions })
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

/// The command names of the committed table, in index order.
fn previous_order(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim_start().strip_prefix("Command { name: \""))
        .filter_map(|l| l.split_once('"').map(|(n, _)| n.to_string()))
        .collect()
}

fn render(r: &Registry, previous: &[String]) -> Result<String> {
    // Indexes are stable: the committed order first, then new commands.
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
    let count = u16::try_from(order.len()).map_err(|_| "vk.xml: too many commands")?;

    let mut s = String::new();
    let _ = writeln!(
        s,
        "// @generated by `cargo xtask vk-gen` from vk.xml {PIN_VERSION} (SHA-256 {PIN_SHA256}). Do not edit.\n\
         // The Vulkan registry is Apache-2.0 OR MIT (Copyright 2015-2024 The Khronos Group Inc.).\n\
         \n\
         use super::{{Command, Dispatch, ExtKind, Extension, Origin, Ret}};\n\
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
    for name in &order {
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
            "    Command {{ name: \"{name}\", params: {}, floats: {:#b}, ret: Ret::{}, dispatch: Dispatch::{}, origin: {origin}, export: {} }},",
            shape.params,
            shape.floats,
            shape.ret,
            shape.dispatch,
            r.exported(name)
        );
    }
    let _ = writeln!(s, "];\n");

    let mut by_name: Vec<u16> = (0..count).collect();
    by_name.sort_by_key(|&i| order[usize::from(i)]);
    let _ = writeln!(s, "/// [`COMMANDS`]' indexes, sorted by name.\npub static BY_NAME: &[u16] = &[");
    for chunk in by_name.chunks(16) {
        let line: Vec<String> = chunk.iter().map(u16::to_string).collect();
        let _ = writeln!(s, "    {},", line.join(", "));
    }
    let _ = writeln!(s, "];");

    // Summary counts, for the scoping note.
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for name in &order {
        *counts.entry(r.shapes[*name].ret).or_default() += 1;
    }
    eprintln!("vk-gen: returns {counts:?}");
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<registry>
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
        assert_eq!(r.shapes["vkCreateInstance"], Shape { params: 3, floats: 0, ret: "I32", dispatch: "Global" });
        assert_eq!(
            r.shapes["vkCmdSetDepthBias"],
            Shape { params: 4, floats: 0b1110, ret: "Void", dispatch: "CommandBuffer" }
        );
        assert_eq!(r.shapes["vkCmdSetBlendConstants"].floats, 0);
        assert_eq!(r.shapes["vkCmdSetDepthBiasEXT"], r.shapes["vkCmdSetDepthBias"]);
        assert!(r.exported("vkCreateWin32SurfaceKHR"));
        assert!(!r.exported("vkCmdSetDepthBiasEXT"));
        assert_eq!(r.extensions.len(), 2);
    }

    #[test]
    fn keeps_indexes_and_appends() {
        let r = Registry::parse(SAMPLE).unwrap();
        let first = render(&r, &[]).unwrap();
        let previous = previous_order(&first);
        assert_eq!(previous, r.order);
        let mut reordered = previous.clone();
        reordered.swap(0, 1);
        let again = render(&r, &reordered[..2]).unwrap();
        assert_eq!(previous_order(&again)[..2], reordered[..2]);
        assert_eq!(previous_order(&again).len(), r.order.len());
        assert!(render(&r, &["vkGone".to_string()]).is_err());
    }
}
