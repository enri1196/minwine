//! `cargo xtask steam-gen [--check]`: the Steam client bridge's tables
//! (D787) from minwine's own description, `api/steam/interfaces.txt`.
//!
//! It writes the shared table (`nt_types::steam`), the guest DLL's thunks
//! and its `exports.def`. Interfaces and slots keep the order of the file:
//! an interface's index is its position, so a new version is appended.

use std::fmt::Write as _;
use std::path::Path;

use crate::util::{self, Result};

pub const INPUT: &str = "api/steam/interfaces.txt";
pub const TABLE: &str = "crates/nt-types/src/steam/table.rs";
pub const THUNKS: &str = "guest-dlls/steamclient64/src/thunks.rs";
pub const DEF: &str = "guest-dlls/steamclient64/exports.def";

/// The most arguments after `this` (`nt_types::steam::MAX_METHOD_ARGS`).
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
    println!("steam-gen: {} interfaces, {} exports written", desc.interfaces.len(), desc.exports.len());
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Desc {
    exports: Vec<(String, &'static str)>,
    interfaces: Vec<Iface>,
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
    args: Vec<&'static str>,
}

fn conv(word: &str) -> Option<&'static str> {
    Some(match word {
        "forward" => "Forward",
        "refuse" => "Refuse",
        "callback-check" => "CallbackCheck",
        "unbridged" => "Unbridged",
        _ => return None,
    })
}

fn arg(word: &str) -> Option<&'static str> {
    Some(match word {
        "int" => "Int",
        "ptr" => "Ptr",
        "str" => "Str",
        "fnptr" => "FnPtr",
        _ => return None,
    })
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
        _ => format!("Interface({})", word.strip_prefix("interface:")?.parse::<u8>().ok()?),
    })
}

fn parse(text: &str) -> Result<Desc> {
    let mut desc = Desc { exports: Vec::new(), interfaces: Vec::new() };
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
                if args.len() > MAX_ARGS {
                    return Err(bad("too many arguments"));
                }
                if let Some(i) = r.strip_prefix("interface:").and_then(|i| i.parse::<usize>().ok())
                    && args.get(i) != Some(&"Str")
                {
                    return Err(bad("an interface return names a str argument"));
                }
                let fn_ok = matches!(conv, "Refuse" | "CallbackCheck" | "Unbridged");
                if args.contains(&"FnPtr") && !fn_ok {
                    return Err(bad("a guest function pointer is never forwarded"));
                }
                if conv == "CallbackCheck" && args != ["FnPtr"] {
                    return Err(bad("callback-check takes one fnptr"));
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
    s.push_str("//! The interfaces and exports of `api/steam/interfaces.txt` (D787).\n\n");
    s.push_str("use super::{Arg, Conv, Export, ExportKind, Interface, Method, Ret};\n\n");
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
         //! each thunk makes one `MinwineSteam` call or logs.\n\n\
         #![allow(non_snake_case, clippy::too_many_arguments)]\n\n\
         use crate::{forward, interface, sret, stub_export, unbridged, unbridged_export};\n\n",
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
