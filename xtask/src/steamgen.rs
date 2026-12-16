//! `cargo xtask steam-gen [--check]`: the Steam client bridge's tables
//! (D787) from minwine's own description, `api/steam/interfaces.txt`.
//!
//! It writes the shared table (`steam_abi`, D837), the guest DLL's thunks
//! and its `exports.def`. Interfaces and slots keep the order of the file:
//! an interface's index is its position, so a new version is appended.
//! Callback structs (D788) get both layouts: 8-byte packing (Windows) and
//! 4-byte packing (Linux).

use std::fmt::Write as _;
use std::path::Path;

use crate::util::{self, Result};

pub const INPUT: &str = "api/steam/interfaces.txt";
pub const TABLE: &str = "crates/steam-abi/src/table.rs";
pub const THUNKS: &str = "guest-dlls/steamclient64/src/thunks.rs";
pub const DEF: &str = "guest-dlls/steamclient64/exports.def";

/// The most arguments after `this` (`steam_abi::MAX_METHOD_ARGS`).
const MAX_ARGS: usize = 14;

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let check = match args {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => return Err(format!("usage: steam-gen [--check], not {args:?}")),
    };
    let desc = parse(&util::read(&root.join(INPUT))?)?;
    let outputs = [(TABLE, render_table(&desc)), (THUNKS, render_thunks(&desc)), (DEF, render_def(&desc))];
    if check {
        for (path, text) in &outputs {
            if util::read(&root.join(path)).unwrap_or_default() != *text {
                return Err(format!("{path} is stale: run `cargo xtask steam-gen`"));
            }
        }
        println!("steam-gen: {TABLE}, {THUNKS} and {DEF} up to date");
        return Ok(());
    }
    for (path, text) in &outputs {
        util::write(&root.join(path), text)?;
    }
    println!(
        "steam-gen: {} interfaces, {} exports, {} callbacks written",
        desc.interfaces.len(),
        desc.exports.len(),
        desc.callbacks.len()
    );
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Desc {
    exports: Vec<(String, &'static str)>,
    interfaces: Vec<Iface>,
    callbacks: Vec<Callback>,
}

#[derive(Debug, PartialEq)]
struct Callback {
    id: i32,
    name: String,
    windows_size: u16,
    linux_size: u16,
    /// Windows offset, Linux offset, size, role.
    fields: Vec<(u16, u16, u16, &'static str)>,
}

/// A member kind's element size, natural alignment and converter role. A
/// `CSteamID` is 1-byte aligned on both sides (D915).
fn member(kind: &str) -> Option<(u16, u16, &'static str)> {
    Some(match kind {
        "u8" | "bool" => (1, 1, "Plain"),
        "i16" | "u16" => (2, 2, "Plain"),
        "i32" | "u32" | "enum" | "f32" => (4, 4, "Plain"),
        "u64" | "i64" | "f64" | "ptr" => (8, 8, "Plain"),
        "steamid" => (8, 1, "Plain"),
        "callback-id" => (4, 4, "CallbackId"),
        "callback-size" => (4, 4, "CallbackSize"),
        _ => return None,
    })
}

fn align(v: u16, a: u16) -> u16 {
    v.div_ceil(a) * a
}

/// A callback line's struct: each member at its natural alignment, capped
/// at 8 (Windows) or 4 (Linux); the size rounded to the largest; an empty
/// struct is 1 byte, as C++ makes it.
fn layout(id: i32, name: &str, members: &[&str]) -> std::result::Result<Callback, &'static str> {
    let (mut w, mut l, mut wmax, mut lmax) = (0u16, 0u16, 1u16, 1u16);
    let mut fields = Vec::new();
    let (mut has_id, mut has_size) = (false, false);
    for m in members {
        let (_, kind) = m.split_once(':').ok_or("<member>:<kind>")?;
        let (kind, count) = match kind.split_once('*') {
            Some((k, n)) => (k, n.parse::<u16>().ok().filter(|&n| n > 0).ok_or("bad count")?),
            None => (kind, 1),
        };
        let (size, natural, role) = member(kind).ok_or("unknown member kind")?;
        if role != "Plain" && count != 1 {
            return Err("a callback-id or callback-size member is one value");
        }
        has_id |= role == "CallbackId";
        has_size |= role == "CallbackSize";
        let (wa, la) = (natural.min(8), natural.min(4));
        w = align(w, wa);
        l = align(l, la);
        let total = size.checked_mul(count).ok_or("too large")?;
        fields.push((w, l, total, role));
        w = w.checked_add(total).ok_or("too large")?;
        l = l.checked_add(total).ok_or("too large")?;
        wmax = wmax.max(wa);
        lmax = lmax.max(la);
    }
    if has_id != has_size {
        return Err("callback-id and callback-size come together");
    }
    let (windows_size, linux_size) = if fields.is_empty() { (1, 1) } else { (align(w, wmax), align(l, lmax)) };
    Ok(Callback { id, name: name.into(), windows_size, linux_size, fields })
}

#[derive(Debug, PartialEq)]
struct Iface {
    version: String,
    slots: u16,
    methods: Vec<Method>,
}

#[derive(Debug, PartialEq)]
struct Method {
    slot: u16,
    linux: u16,
    name: String,
    conv: &'static str,
    ret: String,
    args: Vec<String>,
}

fn conv(word: &str) -> Option<&'static str> {
    Some(match word {
        "forward" => "Forward",
        "refuse" => "Refuse",
        "callback-check" => "CallbackCheck",
        "unbridged" => "Unbridged",
        "warning-hook" => "WarningHook",
        "release-request" => "ReleaseRequest",
        "cancel-query" => "CancelQuery",
        "local-file-change" => "LocalFileChange",
        _ => return None,
    })
}

/// The `Arg` expression of an argument word.
fn arg(word: &str) -> Option<String> {
    Some(match word {
        "int" => "Int".into(),
        "ptr" => "Ptr".into(),
        "str" => "Str".into(),
        "fnptr" => "FnPtr".into(),
        "path" => "Path".into(),
        "bool" => "Bool".into(),
        "u8" => "U8".into(),
        "u16" => "U16".into(),
        "list-response" => "Response(Responder::List)".into(),
        "ping-response" => "Response(Responder::Ping)".into(),
        "players-response" => "Response(Responder::Players)".into(),
        "rules-response" => "Response(Responder::Rules)".into(),
        w => {
            let n = w.strip_prefix("mem-")?.parse::<u8>().ok().filter(|n| (17..=64).contains(n))?;
            format!("Mem({n})")
        }
    })
}

/// How many integer slots the System V call takes for `args` after `this`
/// (D915): the first five integers in registers, then every `Mem` struct's
/// eight-byte words and the integers past the fifth on the stack, the
/// registers padded to five when the stack is used.
fn linux_slots(args: &[String]) -> usize {
    let (mut regs, mut stack) = (0usize, 0usize);
    for a in args {
        match a.strip_prefix("Mem(").and_then(|n| n.strip_suffix(')')).and_then(|n| n.parse::<usize>().ok()) {
            Some(n) => stack += n.div_ceil(8),
            None if regs < 5 => regs += 1,
            None => stack += 1,
        }
    }
    if stack == 0 { regs } else { 5 + stack }
}

/// The `Ret` expression of a return word.
fn ret(word: &str) -> Option<String> {
    Some(match word {
        "void" => "Void".into(),
        "bool" => "Bool".into(),
        "i32" => "I32".into(),
        "u32" => "U32".into(),
        "u64" => "U64".into(),
        "sret-u64" => "SretU64".into(),
        w if w.starts_with("sret-") => {
            let n = w["sret-".len()..].parse::<u8>().ok().filter(|n| (1..=64).contains(n))?;
            format!("Sret({n})")
        }
        _ => format!("Interface({})", word.strip_prefix("interface:")?.parse::<u8>().ok()?),
    })
}

fn parse(text: &str) -> Result<Desc> {
    let mut desc = Desc { exports: Vec::new(), interfaces: Vec::new(), callbacks: Vec::new() };
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let bad = |why: &str| format!("{INPUT}:{}: {why}: {raw}", n + 1);
        let words: Vec<&str> = line.split_whitespace().collect();
        match words[0] {
            "export" => {
                let [_, name, kind] = words[..] else { return Err(bad("export <Name> <kind>")) };
                let kind = match kind {
                    "bridge" => "Bridge",
                    "stub" => "Stub",
                    "unbridged" => "Unbridged",
                    _ => return Err(bad("unknown export kind")),
                };
                if desc.exports.iter().any(|(e, _)| e == name) {
                    return Err(bad("export listed twice"));
                }
                desc.exports.push((name.to_string(), kind));
            }
            "callback" => {
                let [_, id, name, members @ ..] = &words[..] else { return Err(bad("callback <id> <Name> ...")) };
                let id = id.parse::<i32>().map_err(|_| bad("bad callback id"))?;
                if desc.callbacks.last().is_some_and(|c| c.id >= id) {
                    return Err(bad("callbacks go in increasing id order"));
                }
                desc.callbacks.push(layout(id, name, members).map_err(bad)?);
            }
            "interface" => {
                let [_, version, slots] = words[..] else { return Err(bad("interface <version> <slots>")) };
                let slots = slots.parse::<u16>().map_err(|_| bad("bad slot count"))?;
                if desc.interfaces.iter().any(|i| i.version == version) || version.len() >= 64 {
                    return Err(bad("interface listed twice or too long"));
                }
                desc.interfaces.push(Iface { version: version.into(), slots, methods: Vec::new() });
            }
            _ => {
                let iface = desc.interfaces.last_mut().ok_or_else(|| bad("a slot before any interface"))?;
                let [slot, name, c, r, rest @ ..] = &words[..] else { return Err(bad("<slot> <Name> <conv> <ret>")) };
                let slot = slot.parse::<u16>().map_err(|_| bad("bad slot"))?;
                if slot >= iface.slots || iface.methods.last().is_some_and(|m| m.slot >= slot) {
                    return Err(bad("slot out of range or out of order"));
                }
                let conv = conv(c).ok_or_else(|| bad("unknown conversion"))?;
                let ret = ret(r).ok_or_else(|| bad("unknown return kind"))?;
                let mut linux = slot;
                let mut args = Vec::new();
                for w in rest {
                    if let Some(l) = w.strip_prefix("linux=") {
                        linux = l.parse().map_err(|_| bad("bad linux slot"))?;
                    } else {
                        args.push(arg(w).ok_or_else(|| bad("unknown argument kind"))?);
                    }
                }
                // A struct return's guest pointer takes one more block slot.
                if args.len() + usize::from(ret.starts_with("Sret(")) > MAX_ARGS || linux_slots(&args) > MAX_ARGS {
                    return Err(bad("too many arguments"));
                }
                if let Some(i) = r.strip_prefix("interface:").and_then(|i| i.parse::<usize>().ok())
                    && args.get(i).map(String::as_str) != Some("Str")
                {
                    return Err(bad("an interface return names a str argument"));
                }
                let fn_ok = matches!(conv, "Refuse" | "CallbackCheck" | "Unbridged" | "WarningHook");
                if args.iter().any(|a| a == "FnPtr") && !fn_ok {
                    return Err(bad("a guest function pointer is never forwarded"));
                }
                if matches!(conv, "CallbackCheck" | "WarningHook") && args != ["FnPtr"] {
                    return Err(bad("callback-check and warning-hook take one fnptr"));
                }
                let responses = args.iter().filter(|a| a.starts_with("Response(")).count();
                if responses > 1 || (responses == 1 && !matches!(conv, "Forward" | "Unbridged")) {
                    return Err(bad("one response object, in a forwarded method"));
                }
                if responses == 1 && !matches!(ret.as_str(), "U64" | "I32") {
                    return Err(bad("a response object's method returns its request (u64) or query (i32)"));
                }
                if matches!(conv, "ReleaseRequest" | "CancelQuery") && (args != ["Int"] || ret != "Void") {
                    return Err(bad("release-request and cancel-query take one int and return void"));
                }
                if conv == "LocalFileChange" && (args != ["Int", "Ptr", "Ptr"] || ret != "U64") {
                    return Err(bad("local-file-change is u64 int ptr ptr"));
                }
                iface.methods.push(Method { slot, linux, name: name.to_string(), conv, ret, args });
            }
        }
    }
    let mut sorted: Vec<String> = desc.exports.iter().map(|(e, _)| e.to_ascii_lowercase()).collect();
    sorted.sort();
    if sorted != desc.exports.iter().map(|(e, _)| e.to_ascii_lowercase()).collect::<Vec<_>>() {
        return Err(format!("{INPUT}: exports must be in case-insensitive order"));
    }
    Ok(desc)
}

const HEADER: &str = "@generated by `cargo xtask steam-gen` from api/steam/interfaces.txt. Do not edit.";

fn render_table(d: &Desc) -> String {
    let mut s = format!("// {HEADER}\n");
    s.push_str("//! The interfaces, exports and callbacks of `api/steam/interfaces.txt`\n//! (D787, D788).\n\n");
    s.push_str(
        "use super::{Arg, Callback, Conv, Export, ExportKind, Field, Interface, Method, Responder, Ret, Role};\n\n",
    );
    s.push_str("pub static EXPORTS: &[Export] = &[\n");
    for (name, kind) in &d.exports {
        let _ = writeln!(s, "    Export {{ name: \"{name}\", kind: ExportKind::{kind} }},");
    }
    s.push_str("];\n\npub static INTERFACES: &[Interface] = &[\n");
    for i in &d.interfaces {
        let _ = writeln!(s, "    Interface {{ version: \"{}\", slots: {}, methods: &[", i.version, i.slots);
        for m in &i.methods {
            let args: Vec<String> = m.args.iter().map(|a| format!("Arg::{a}")).collect();
            let _ = writeln!(
                s,
                "        Method {{ slot: {}, linux: {}, name: \"{}\", conv: Conv::{}, ret: Ret::{}, args: &[{}] }},",
                m.slot,
                m.linux,
                m.name,
                m.conv,
                m.ret,
                args.join(", ")
            );
        }
        s.push_str("    ] },\n");
    }
    s.push_str("];\n\npub static CALLBACKS: &[Callback] = &[\n");
    for c in &d.callbacks {
        let _ = writeln!(
            s,
            "    Callback {{ id: {}, name: \"{}\", windows_size: {}, linux_size: {}, fields: &[",
            c.id, c.name, c.windows_size, c.linux_size
        );
        for (w, l, size, role) in &c.fields {
            let _ = writeln!(s, "        Field {{ windows: {w}, linux: {l}, size: {size}, role: Role::{role} }},");
        }
        s.push_str("    ] },\n");
    }
    s.push_str("];\n");
    s
}

/// A thunk's parameters and argument list for `n` arguments.
fn params(n: usize) -> (String, String) {
    let p: Vec<String> = (0..n).map(|i| format!(", a{i}: u64")).collect();
    let a: Vec<String> = (0..n).map(|i| format!("a{i}")).collect();
    (p.concat(), a.join(", "))
}

fn render_thunks(d: &Desc) -> String {
    let mut s = format!("// {HEADER}\n");
    s.push_str(
        "//! The interfaces' vtable thunks and the unbridged exports (D787):\n\
         //! each thunk makes one Steam extension call (D837) or logs.\n\n\
         #![allow(non_snake_case, clippy::too_many_arguments)]\n\n\
         use crate::{forward, interface, sret, sret_struct, stub_export, unbridged, unbridged_export};\n\n",
    );
    for (n, i) in d.interfaces.iter().enumerate() {
        let _ = writeln!(s, "// {} ({n})\n", i.version);
        for slot in 0..i.slots {
            let f = format!("s{n}_{slot}");
            let m = i.methods.iter().find(|m| m.slot == slot);
            let body = match m {
                None => format!("pub extern \"system\" fn {f}(_this: u64) -> u64 {{\n    unbridged({n}, {slot})\n}}"),
                Some(m) if m.conv == "Unbridged" => {
                    format!("pub extern \"system\" fn {f}(_this: u64) -> u64 {{\n    unbridged({n}, {slot})\n}}")
                }
                Some(m) => {
                    let (p, a) = params(m.args.len());
                    if m.ret == "SretU64" {
                        format!(
                            "pub extern \"system\" fn {f}(this: u64, ret: u64{p}) -> u64 {{\n    sret({n}, {slot}, this, ret, &[{a}])\n}}"
                        )
                    } else if let Some(size) = m.ret.strip_prefix("Sret(").and_then(|r| r.strip_suffix(')')) {
                        format!(
                            "pub extern \"system\" fn {f}(this: u64, ret: u64{p}) -> u64 {{\n    sret_struct({n}, {slot}, this, ret, {size}, &[{a}])\n}}"
                        )
                    } else if m.ret.starts_with("Interface") {
                        format!(
                            "pub extern \"system\" fn {f}(this: u64{p}) -> u64 {{\n    interface({n}, {slot}, this, &[{a}])\n}}"
                        )
                    } else {
                        format!(
                            "pub extern \"system\" fn {f}(this: u64{p}) -> u64 {{\n    forward({n}, {slot}, this, &[{a}])\n}}"
                        )
                    }
                }
            };
            s.push_str(&body);
            s.push_str("\n\n");
        }
    }
    s.push_str("/// The thunk of `slot` of interface `index`, or 0.\npub fn thunk(index: u16, slot: u16) -> u64 {\n    match (index, slot) {\n");
    for (n, i) in d.interfaces.iter().enumerate() {
        for slot in 0..i.slots {
            let _ = writeln!(s, "        ({n}, {slot}) => guest_common::fn_addr!(s{n}_{slot}),");
        }
    }
    s.push_str("        _ => 0,\n    }\n}\n");
    for (e, (name, kind)) in d.exports.iter().enumerate() {
        let call = match *kind {
            "Stub" => "stub_export",
            "Unbridged" => "unbridged_export",
            _ => continue,
        };
        let _ = write!(s, "\n#[unsafe(no_mangle)]\npub extern \"system\" fn {name}() -> u64 {{\n    {call}({e})\n}}\n");
    }
    s
}

fn render_def(d: &Desc) -> String {
    let mut s = format!("; {HEADER}\n");
    s.push_str(
        "; Exports of our steamclient64.dll (M11, D787): the 41 names Valve's\n\
         ; Windows steamclient64.dll exports.\n\
         LIBRARY steamclient64.dll\nEXPORTS\n",
    );
    for (name, _) in &d.exports {
        s.push_str(name);
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: &str = "\
export Alpha bridge
export beta stub  # a comment
export Gamma unbridged
interface Test001 4
0 First forward i32
2 Third forward interface:1 int str linux=3
3 Hook callback-check void fnptr
callback 5 Done_t a:u64 b:callback-id c:callback-size
callback 9 Mixed_t a:i32 b:u64 c:bool
callback 10 Text_t a:u8*3 b:u64*2
callback 11 Empty_t
";

    #[test]
    fn a_small_description() {
        let d = parse(SMALL).unwrap();
        assert_eq!(d.exports.len(), 3);
        assert_eq!(d.interfaces[0].methods[1].linux, 3);
        assert_eq!(d.interfaces[0].methods[1].ret, "Interface(1)");
        let thunks = render_thunks(&d);
        assert!(thunks.contains("pub extern \"system\" fn s0_1(_this: u64) -> u64 {\n    unbridged(0, 1)\n}"));
        assert!(thunks.contains("interface(0, 2, this, &[a0, a1])"));
        assert!(thunks.contains("pub extern \"system\" fn beta() -> u64 {\n    stub_export(1)\n}"));
        assert!(!thunks.contains("fn Alpha"), "a bridged export is hand-written");
        let table = render_table(&d);
        assert!(table.contains("Method { slot: 3, linux: 3, name: \"Hook\", conv: Conv::CallbackCheck, ret: Ret::Void, args: &[Arg::FnPtr] },"));
        assert!(render_def(&d).ends_with("EXPORTS\nAlpha\nbeta\nGamma\n"));
        assert!(table.contains("Field { windows: 12, linux: 12, size: 4, role: Role::CallbackSize },"));
    }

    #[test]
    fn callback_layouts_follow_each_packing() {
        let d = parse(SMALL).unwrap();
        let [done, mixed, text, empty] = &d.callbacks[..] else { panic!("four callbacks") };
        assert_eq!((done.windows_size, done.linux_size), (16, 16));
        // i32, then a u64: 8-aligned on Windows, 4-aligned on Linux.
        assert_eq!(mixed.fields, vec![(0, 0, 4, "Plain"), (8, 4, 8, "Plain"), (16, 12, 1, "Plain")]);
        assert_eq!((mixed.windows_size, mixed.linux_size), (24, 16));
        assert_eq!(text.fields, vec![(0, 0, 3, "Plain"), (8, 4, 16, "Plain")]);
        assert_eq!((text.windows_size, text.linux_size), (24, 20));
        assert_eq!((empty.windows_size, empty.linux_size, empty.fields.len()), (1, 1, 0));
    }

    /// D915: the argument kinds that are converted, the System V slot count
    /// of a struct by value, the response objects' rules, and a CSteamID's
    /// 1-byte alignment.
    #[test]
    fn converted_arguments_and_responses() {
        let d = parse(
            "interface Net001 4\n\
             0 Listen forward u32 int mem-20 u16 bool\n\
             1 List forward u64 int ptr int list-response\n\
             2 Release release-request void int\n\
             3 Change local-file-change u64 int ptr ptr\n\
             callback 7 Fail_t a:steamid b:u8\n\
             callback 8 Status_t a:u32 b:steamid c:i32\n",
        )
        .unwrap();
        let m = &d.interfaces[0].methods;
        assert_eq!(m[0].args, ["Int", "Mem(20)", "U16", "Bool"]);
        assert_eq!(m[1].args[3], "Response(Responder::List)");
        assert_eq!((m[2].conv, m[3].conv), ("ReleaseRequest", "LocalFileChange"));
        // int, u16, bool in registers, padded to five, then three words.
        assert_eq!(linux_slots(&m[0].args), 8);
        assert_eq!(linux_slots(&m[1].args), 4);
        let many: Vec<String> = (0..7).map(|_| "Int".to_string()).chain(["Mem(17)".to_string()]).collect();
        assert_eq!(linux_slots(&many), 5 + 2 + 3);
        assert!(render_table(&d).contains("args: &[Arg::Int, Arg::Mem(20), Arg::U16, Arg::Bool] }"));
        assert!(render_thunks(&d).contains("forward(0, 2, this, &[a0])"), "a converted slot has a thunk");
        let [fail, status] = &d.callbacks[..] else { panic!("two callbacks") };
        assert_eq!((fail.windows_size, fail.linux_size), (9, 9));
        assert_eq!(status.fields[2], (12, 12, 4, "Plain"));
        assert_eq!((status.windows_size, status.linux_size), (16, 16));
        for bad in [
            "interface A 2\n0 X forward u64 int mem-16",
            "interface A 2\n0 X forward u64 int mem-65",
            "interface A 2\n0 X forward void list-response",
            "interface A 2\n0 X refuse u64 list-response",
            "interface A 2\n0 X forward u64 list-response ping-response",
            "interface A 2\n0 X release-request void int int",
            "interface A 2\n0 X cancel-query i32 int",
            "interface A 2\n0 X local-file-change u64 int ptr",
            "interface A 2\n0 X forward u64 mem-64 mem-64",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn bad_descriptions_are_refused() {
        for bad in [
            "interface A 2\n2 X forward void",
            "interface A 2\n1 X forward void\n0 Y forward void",
            "interface A 2\n0 X forward interface:0 int",
            "interface A 2\n0 X forward void fnptr",
            "interface A 2\n0 X callback-check void int",
            "interface A 2\n0 X forward float",
            "0 X forward void",
            "export B bridge\nexport A bridge",
            "export A bridge\nexport A stub",
            "interface A 2\ninterface A 3",
            "interface A 2\n0 X warning-hook void int",
            "callback 5 A x:float",
            "callback 5 A x",
            "callback 5 A x:u8*0",
            "callback 5 A x:callback-id",
            "callback 6 A\ncallback 5 B",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_committed_files_are_current() {
        let root = util::root();
        let d = parse(&util::read(&root.join(INPUT)).unwrap()).unwrap();
        assert_eq!(util::read(&root.join(TABLE)).unwrap(), render_table(&d), "run `cargo xtask steam-gen`");
        assert_eq!(util::read(&root.join(THUNKS)).unwrap(), render_thunks(&d));
        assert_eq!(util::read(&root.join(DEF)).unwrap(), render_def(&d));
    }
}
