//! `cargo xtask steam-gen [--check|--report]`: the Steam client bridge's tables
//! (D787) from minwine's own description, `api/steam/interfaces.txt`.
//!
//! It writes the shared table (`steam_abi`, D837), the guest DLL's thunks
//! and its `exports.def`. Interfaces and slots keep the order of the file:
//! an interface's index is its position, so a new version is appended.
//! Callback structs (D788) and the structs of `struct` lines (D1045) get both
//! layouts: 8-byte packing (Windows) and 4-byte packing (Linux). `--report` counts the slots per interface and per
//! class of the `why=` tags (D1038); it writes nothing. `--layouts` compares
//! every layout with what a compiler makes of the same struct (D1180).
//!
//! The same description gives the 32-bit DLL's thunks (D1180, [`x86`]): an
//! argument's own word says how many stack words it takes there.

mod x86;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use crate::util::{self, Result};

pub const INPUT: &str = "api/steam/interfaces.txt";
pub const TABLE: &str = "crates/steam-abi/src/table.rs";
pub const THUNKS: &str = "guest-dlls/steamclient64/src/thunks.rs";
/// The 32-bit DLL's thunks (D1180).
pub const THUNKS_X86: &str = "guest-dlls/steamclient64/src/thunks_x86.rs";
pub const DEF: &str = "guest-dlls/steamclient64/exports.def";

/// The most arguments after `this` (`steam_abi::MAX_METHOD_ARGS`).
const MAX_ARGS: usize = 14;
/// `steam_abi::SYSV_INTS`, `SYSV_FLOATS` and `SYSV_STACK`: the registers of
/// each class after `this`, and the stack words, that the host's callers have.
const SYSV_INTS: usize = 5;
const SYSV_FLOATS: usize = 8;
const SYSV_STACK: usize = MAX_ARGS - SYSV_INTS;

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let (check, report) = match args {
        [] => (false, false),
        [flag] if flag == "--check" => (true, false),
        [flag] if flag == "--report" => (false, true),
        [flag] if flag == "--layouts" => {
            return x86::check_layouts(&root.join("target/steam-gen"), &parse(&util::read(&root.join(INPUT))?)?);
        }
        _ => return Err(format!("usage: steam-gen [--check|--report|--layouts], not {args:?}")),
    };
    let desc = parse(&util::read(&root.join(INPUT))?)?;
    if report {
        print!("{}", render_report(&desc));
        return Ok(());
    }
    let outputs = [
        (TABLE, render_table(&desc)),
        (THUNKS, render_thunks(&desc)),
        (THUNKS_X86, x86::render_thunks(&desc)),
        (DEF, render_def(&desc)),
    ];
    if check {
        for (path, text) in &outputs {
            if util::read(&root.join(path)).unwrap_or_default() != *text {
                return Err(format!("{path} is stale: run `cargo xtask steam-gen`"));
            }
        }
        println!("steam-gen: {TABLE}, {THUNKS}, {THUNKS_X86} and {DEF} up to date");
        return Ok(());
    }
    for (path, text) in &outputs {
        util::write(&root.join(path), text)?;
    }
    println!(
        "steam-gen: {} interfaces, {} exports, {} structs, {} callbacks written",
        desc.interfaces.len(),
        desc.exports.len(),
        desc.structs.len(),
        desc.callbacks.len()
    );
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Desc {
    exports: Vec<(String, &'static str)>,
    interfaces: Vec<Iface>,
    /// The `struct` lines (D1045); an argument names one by its index.
    structs: Vec<Layout>,
    callbacks: Vec<(i32, Layout)>,
}

/// A struct in both layouts.
#[derive(Debug, PartialEq)]
struct Layout {
    name: String,
    windows_size: u16,
    linux_size: u16,
    /// Its natural alignment: the largest of its members'.
    align: u16,
    /// Whether a member is off its natural alignment on Linux: System V passes
    /// such a struct by value in memory, whatever its size (D1058).
    unaligned: bool,
    /// Windows offset, Linux offset, size, role.
    fields: Vec<(u16, u16, u16, &'static str)>,
    /// The members and their kinds, as the line has them.
    members: Vec<String>,
    /// The 32-bit Windows layout of a callback with pointers (D1180); every
    /// other struct is laid out there as on x64.
    x86: Option<x86::Layout>,
}

/// A member kind's element size, natural alignment and converter role. A
/// `CSteamID` is 1-byte aligned on both sides (D915).
fn member(kind: &str) -> Option<(u16, u16, &'static str)> {
    Some(match kind {
        "u8" | "bool" => (1, 1, "Plain"),
        "i16" | "u16" => (2, 2, "Plain"),
        "i32" | "u32" | "enum" | "f32" => (4, 4, "Plain"),
        "u64" | "i64" | "f64" | "text" | "bgra" => (8, 8, "Plain"),
        "steamid" => (8, 1, "Plain"),
        "callback-id" => (4, 4, "CallbackId"),
        "callback-size" => (4, 4, "CallbackSize"),
        _ => return None,
    })
}

fn align(v: u16, a: u16) -> u16 {
    v.div_ceil(a) * a
}

/// `offset` moved on by `size`, with room left for the last alignment.
fn past(offset: u16, size: u16) -> std::result::Result<u16, &'static str> {
    offset.checked_add(size).filter(|&v| v <= u16::MAX - 7).ok_or("too large")
}

/// A callback or struct line's struct: each member at its natural alignment,
/// capped at 8 (Windows) or 4 (Linux); the size rounded to the largest; an
/// empty struct is 1 byte, as C++ makes it. A member whose kind is one of
/// `structs` is that struct's fields, at its place and with its alignment
/// (D1045).
fn layout(name: &str, members: &[&str], structs: &[Layout]) -> std::result::Result<Layout, &'static str> {
    let (mut w, mut l, mut max) = (0u16, 0u16, 1u16);
    let mut fields = Vec::new();
    let (mut has_id, mut has_size, mut unaligned) = (false, false, false);
    for m in members {
        let (_, kind) = m.split_once(':').ok_or("<member>:<kind>")?;
        let (kind, count) = match kind.split_once('*') {
            Some((k, n)) => (k, n.parse::<u16>().ok().filter(|&n| n > 0).ok_or("bad count")?),
            None => (kind, 1),
        };
        if let Some(inner) = structs.iter().find(|s| s.name == kind) {
            if count != 1 {
                return Err("a struct member is one struct, not an array");
            }
            (w, l) = (align(w, inner.align.min(8)), align(l, inner.align.min(4)));
            let start = (w, l);
            unaligned |= inner.unaligned || l % inner.align != 0;
            (w, l) = (past(w, inner.windows_size)?, past(l, inner.linux_size)?);
            fields.extend(inner.fields.iter().map(|&(fw, fl, n, role)| (start.0 + fw, start.1 + fl, n, role)));
            max = max.max(inner.align);
            continue;
        }
        let (size, natural, role) = member(kind).ok_or("unknown member kind")?;
        if role != "Plain" && count != 1 {
            return Err("a callback-id or callback-size member is one value");
        }
        has_id |= role == "CallbackId";
        has_size |= role == "CallbackSize";
        w = align(w, natural.min(8));
        l = align(l, natural.min(4));
        let total = size.checked_mul(count).ok_or("too large")?;
        fields.push((w, l, total, role));
        unaligned |= l % natural != 0;
        (w, l) = (past(w, total)?, past(l, total)?);
        max = max.max(natural);
    }
    if has_id != has_size {
        return Err("callback-id and callback-size come together");
    }
    let (windows_size, linux_size) =
        if fields.is_empty() { (1, 1) } else { (align(w, max.min(8)), align(l, max.min(4))) };
    let x86 = x86::layout(members, structs)?;
    let members = members.iter().map(ToString::to_string).collect();
    Ok(Layout { name: name.into(), windows_size, linux_size, align: max, unaligned, fields, members, x86 })
}

#[derive(Debug, PartialEq)]
struct Iface {
    version: String,
    slots: u16,
    methods: Vec<Method>,
}

#[derive(Clone, Debug, PartialEq)]
struct Method {
    slot: u16,
    linux: u16,
    name: String,
    conv: &'static str,
    ret: String,
    args: Vec<String>,
    /// The return word and the argument words themselves: what the 32-bit
    /// thunks go by (D1180).
    words: (String, Vec<String>),
    /// The `why=` tag: on every `unbridged` and `refuse` method, on no other
    /// (D1038).
    why: Option<String>,
    /// The `pump` flag (D1044): the queued calls the thunk runs after the
    /// method, as the guest DLL's `forward_pump` takes them.
    pump: Option<&'static str>,
    /// The `social` flag (D1046): the call reaches other people.
    social: bool,
    /// The guest DLL's function the thunk calls instead of `forward`, for a
    /// conversion made there (D1053).
    guest: Option<&'static str>,
}

/// The classes of the `why=` tags, in the report's order.
const CLASSES: [&str; 4] = ["forward", "convert", "user", "kept-out"];

/// The class of a `why=` tag (D1038): what the slot waits for. `None` for a
/// tag the description's header does not define.
fn why_class(tag: &str) -> Option<&'static str> {
    // Written as the plan numbers them: no sign, no leading zero.
    let number = |s: &str, max: u8| s.parse::<u8>().is_ok_and(|n| (1..=max).contains(&n) && n.to_string() == s);
    Some(match tag {
        "planned" | "unchecked-args" => "forward",
        "deprecated" | "windows-answer" | "sync-guest-call" | "bridge-objects" => "kept-out",
        _ => {
            if tag.strip_prefix("needs-c").is_some_and(|k| number(k, 11)) {
                "convert"
            } else if tag
                .strip_prefix('q')
                .is_some_and(|k| number(k, 22) || matches!(k, "11a" | "11b" | "11c" | "11d" | "11e" | "11f"))
            {
                "user"
            } else {
                return None;
            }
        }
    })
}

fn conv(word: &str) -> Option<&'static str> {
    Some(match word {
        "forward" => "Forward",
        "refuse" => "Refuse",
        "callback-check" => "CallbackCheck",
        "unbridged" => "Unbridged",
        "warning-hook" => "WarningHook",
        "action-event" => "ActionEvent",
        "release-request" => "ReleaseRequest",
        "cancel-query" => "CancelQuery",
        "local-file-change" => "LocalFileChange",
        "api-call-result" => "ApiCallResult",
        "net-debug" => "NetDebug",
        "net-config-set" => "NetConfigSet",
        "net-config-get" => "NetConfigGet",
        "net-receive" | "net-send" | "net-allocate" => "Forward",
        "destroys-this" => "Destroy",
        "release-pipe" => "ReleasePipe",
        _ => return None,
    })
}

/// The guest DLL's function for a conversion word whose work is done there
/// (D1053): the host forwards the method, or forgets its object or its pipe's; for
/// the callback check the DLL keeps the game's function (D1057).
fn guest_conv(word: &str) -> Option<&'static str> {
    Some(match word {
        "net-receive" => "receive_messages",
        "net-send" => "send_messages",
        "net-allocate" => "allocate_message",
        "destroys-this" => "destroy_object",
        "release-pipe" => "release_pipe",
        "callback-check" => "callback_check",
        _ => return None,
    })
}

/// The parts of an `in:<Name>` or `out:<Name>` word, with or without
/// `*<count argument>` (D1045): whether it is out, the name and the argument.
fn struct_word(word: &str) -> Option<(bool, &str, Option<u8>)> {
    let (out, rest) = match word.strip_prefix("out:") {
        Some(rest) => (true, rest),
        None => (false, word.strip_prefix("in:")?),
    };
    Some(match rest.split_once('*') {
        Some((name, count)) => (out, name, Some(count.parse().ok()?)),
        None => (out, rest, None),
    })
}

/// The `Arg` expression of an argument word; `structs` are the ones described
/// before it.
fn arg(word: &str, structs: &[Layout]) -> Option<String> {
    if let Some((out, name, count)) = struct_word(word) {
        let layout = u8::try_from(structs.iter().position(|s| s.name == name)?).ok()?;
        return Some(format!("Struct {{ layout: {layout}, count: {count:?}, out: {out} }}"));
    }
    if let Some(name) = word.strip_prefix("mem:") {
        let n = structs.iter().position(|s| s.name == name)?;
        // By address on Windows, on the stack on Linux.
        let s = &structs[n];
        let passed = !matches!(s.windows_size, 1 | 2 | 4 | 8) && (s.linux_size > 16 || s.unaligned);
        return passed.then(|| u8::try_from(n).ok().map(|n| format!("MemStruct({n})")))?;
    }
    Some(match word {
        // One word or two on x86's stack, one register on x64 (D1180).
        "int" | "i64" | "handle" => "Int".into(),
        "ptr" | "strings" | "text-out" => "Ptr".into(),
        w if w.starts_with("pointers:") => {
            w["pointers:".len()..].parse::<u8>().ok()?;
            "Ptr".into()
        }
        "str" => "Str".into(),
        "fnptr" => "FnPtr".into(),
        "path-in" => "PathIn".into(),
        "path-in-array" => "PathInArray".into(),
        "key" => "Key".into(),
        "bool" => "Bool".into(),
        "u8" => "U8".into(),
        "u16" => "U16".into(),
        "i8" => "I8".into(),
        "i16" => "I16".into(),
        "f32" => "F32".into(),
        "f64" => "F64".into(),
        "list-response" => "Response(Responder::List)".into(),
        "ping-response" => "Response(Responder::Ping)".into(),
        "players-response" => "Response(Responder::Players)".into(),
        "rules-response" => "Response(Responder::Rules)".into(),
        "friends-response" => "Response(Responder::Friends)".into(),
        w if w.starts_with("path-out:") => format!("PathOut({})", w["path-out:".len()..].parse::<u8>().ok()?),
        w if w.starts_with("net-options:") => {
            format!("NetOptions({})", w["net-options:".len()..].parse::<u8>().ok()?)
        }
        w => {
            let n = w.strip_prefix("mem-")?.parse::<u8>().ok().filter(|n| (17..=64).contains(n))?;
            format!("Mem({n})")
        }
    })
}

/// The calls a `pump` word asks for (D1044): every kind, or those of one call.
fn pump(word: &str) -> Option<&'static str> {
    match word {
        "pump" => Some("client_call::EVERY"),
        "pump=action-event" => Some("client_call::of(client_call::ACTION_EVENT)"),
        "pump=net-callbacks" => {
            Some("client_call::of(client_call::NET_CALLBACK) | client_call::of(client_call::NET_DEBUG)")
        }
        _ => None,
    }
}

/// The number in `word` between `prefix` and a `)`.
fn sized(word: &str, prefix: &str) -> Option<usize> {
    word.strip_prefix(prefix)?.strip_suffix(')')?.parse().ok()
}

/// How many stack words the System V call of a method returning `ret` takes
/// for `args` after `this` (D915, D1042): the eight-byte words of every struct
/// by value (`structs` are the described ones, D1058), and the integers and floats that find no register of their class
/// left. A struct of more than 16 bytes comes back through a hidden pointer,
/// which takes an integer register.
fn stack_words(ret: &str, args: &[String], structs: &[Layout]) -> usize {
    let room = SYSV_INTS - usize::from(sized(ret, "Sret(").is_some_and(|n| n > 16));
    let (mut ints, mut floats, mut stack) = (0usize, 0usize, 0usize);
    for a in args {
        let (class, room) = match a.as_str() {
            "F32" | "F64" => (&mut floats, SYSV_FLOATS),
            _ => (&mut ints, room),
        };
        let described = || Some(usize::from(structs.get(sized(a, "MemStruct(")?)?.linux_size));
        match sized(a, "Mem(").or_else(described) {
            Some(n) => stack += n.div_ceil(8),
            None if *class < room => *class += 1,
            None => stack += 1,
        }
    }
    stack
}

/// The `Ret` expression of a return word; `interfaces` are the ones described
/// before it.
fn ret(word: &str, interfaces: &[Iface]) -> Option<String> {
    if let Some(version) = word.strip_prefix("object:") {
        return Some(format!("Object({})", interfaces.iter().position(|i| i.version == version)?));
    }
    Some(match word {
        "void" => "Void".into(),
        "bool" => "Bool".into(),
        "u8" => "U8".into(),
        "u16" => "U16".into(),
        "i16" => "I16".into(),
        "i32" => "I32".into(),
        "u32" => "U32".into(),
        "u64" | "text" | "handle" => "U64".into(),
        w if w.starts_with("data-") => {
            w["data-".len()..].parse::<u16>().ok().filter(|&n| n > 0)?;
            "U64".into()
        }
        "f32" => "F32".into(),
        "sret-u64" => "SretU64".into(),
        "host-path" => "HostPath".into(),
        w if w.starts_with("sret-") => {
            let n = w["sret-".len()..].parse::<u8>().ok().filter(|n| (1..=64).contains(n))?;
            format!("Sret({n})")
        }
        _ => format!("Interface({})", word.strip_prefix("interface:")?.parse::<u8>().ok()?),
    })
}

/// A `<first>[-<last>] same <version> <slot>` line (D1182): the last interface
/// gets the methods of an earlier one, from its `slot` on, at its own slots.
fn same(words: &[&str], interfaces: &mut [Iface]) -> std::result::Result<(), &'static str> {
    let shape = "<first>[-<last>] same <version> <slot>";
    let [slots, _, version, from] = words[..] else { return Err(shape) };
    let (first, last) = slots.split_once('-').unwrap_or((slots, slots));
    let number = |n: &str| n.parse::<u16>().map_err(|_| shape);
    let (first, last, from) = (number(first)?, number(last)?, number(from)?);
    let (iface, earlier) = interfaces.split_last_mut().ok_or("a slot before any interface")?;
    let source = earlier.iter().find(|i| i.version == version).ok_or("no interface of that version above")?;
    if first > last || last >= iface.slots || iface.methods.last().is_some_and(|m| m.slot >= first) {
        return Err("slot out of range or out of order");
    }
    for slot in first..=last {
        let there = u32::from(from) + u32::from(slot - first);
        let method = source.methods.iter().find(|m| u32::from(m.slot) == there);
        let mut m = method.ok_or("the other version does not name every one of these slots")?.clone();
        // An overload's Linux slot lies as far from its Windows one as there.
        let linux = i32::from(m.linux) - i32::from(m.slot) + i32::from(slot);
        m.linux = u16::try_from(linux).map_err(|_| "a linux slot below 0")?;
        m.slot = slot;
        iface.methods.push(m);
    }
    Ok(())
}

fn parse(text: &str) -> Result<Desc> {
    let mut desc = Desc { exports: Vec::new(), interfaces: Vec::new(), structs: Vec::new(), callbacks: Vec::new() };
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
                if desc.callbacks.last().is_some_and(|c| c.0 >= id) {
                    return Err(bad("callbacks go in increasing id order"));
                }
                desc.callbacks.push((id, layout(name, members, &desc.structs).map_err(bad)?));
            }
            "struct" => {
                let [_, name, members @ ..] = &words[..] else { return Err(bad("struct <Name> <member>:<kind> ...")) };
                if members.is_empty() || name.contains([':', '*']) || member(name).is_some() {
                    return Err(bad("struct <Name> <member>:<kind> ..."));
                }
                if desc.structs.iter().any(|s| s.name == *name) {
                    return Err(bad("struct listed twice"));
                }
                let s = layout(name, members, &desc.structs).map_err(bad)?;
                if s.fields.iter().any(|f| f.3 != "Plain") || s.x86.is_some() {
                    return Err(bad("callback-id, callback-size, text and bgra belong to a callback"));
                }
                desc.structs.push(s);
            }
            "interface" => {
                let [_, version, slots] = words[..] else { return Err(bad("interface <version> <slots>")) };
                let slots = slots.parse::<u16>().map_err(|_| bad("bad slot count"))?;
                if desc.interfaces.iter().any(|i| i.version == version) || version.len() >= 64 {
                    return Err(bad("interface listed twice or too long"));
                }
                desc.interfaces.push(Iface { version: version.into(), slots, methods: Vec::new() });
            }
            _ if words.get(1) == Some(&"same") => same(&words, &mut desc.interfaces).map_err(bad)?,
            _ => {
                let [slot, name, c, r, rest @ ..] = &words[..] else { return Err(bad("<slot> <Name> <conv> <ret>")) };
                let ret = ret(r, &desc.interfaces).ok_or_else(|| bad("unknown return kind"))?;
                let iface = desc.interfaces.last_mut().ok_or_else(|| bad("a slot before any interface"))?;
                let slot = slot.parse::<u16>().map_err(|_| bad("bad slot"))?;
                if slot >= iface.slots || iface.methods.last().is_some_and(|m| m.slot >= slot) {
                    return Err(bad("slot out of range or out of order"));
                }
                let guest = guest_conv(c);
                let conv = conv(c).ok_or_else(|| bad("unknown conversion"))?;
                let mut linux = slot;
                let mut args = Vec::new();
                let mut arg_words = Vec::new();
                let mut why = None;
                let mut pumped = None;
                let mut social = false;
                for w in rest {
                    if let Some(l) = w.strip_prefix("linux=") {
                        linux = l.parse().map_err(|_| bad("bad linux slot"))?;
                    } else if let Some(tag) = w.strip_prefix("why=") {
                        why_class(tag).ok_or_else(|| bad("unknown why= tag"))?;
                        if why.replace(tag.to_string()).is_some() {
                            return Err(bad("two why= tags"));
                        }
                    } else if w.starts_with("pump") {
                        let kinds = pump(w).ok_or_else(|| bad("pump, pump=action-event or pump=net-callbacks"))?;
                        if pumped.replace(kinds).is_some() {
                            return Err(bad("one pump flag"));
                        }
                    } else if *w == "social" {
                        if std::mem::replace(&mut social, true) {
                            return Err(bad("one social flag"));
                        }
                    } else {
                        args.push(arg(w, &desc.structs).ok_or_else(|| bad("unknown argument kind"))?);
                        arg_words.push(w.to_string());
                    }
                }
                if why.is_some() != matches!(conv, "Unbridged" | "Refuse") {
                    return Err(bad("an unbridged or refuse method takes one why=<tag>, and no other method does"));
                }
                // A struct return's guest pointer takes one more block slot.
                if args.len() + usize::from(ret.starts_with("Sret(")) > MAX_ARGS
                    || stack_words(&ret, &args, &desc.structs) > SYSV_STACK
                {
                    return Err(bad("too many arguments"));
                }
                if let Some(i) = r.strip_prefix("interface:").and_then(|i| i.parse::<usize>().ok())
                    && args.get(i).map(String::as_str) != Some("Str")
                {
                    return Err(bad("an interface return names a str argument"));
                }
                let fn_ok = matches!(
                    conv,
                    "Refuse" | "CallbackCheck" | "Unbridged" | "WarningHook" | "ActionEvent" | "NetDebug"
                );
                if args.iter().any(|a| a == "FnPtr") && !fn_ok {
                    return Err(bad("a guest function pointer is never forwarded"));
                }
                if matches!(conv, "CallbackCheck" | "WarningHook") && args != ["FnPtr"] {
                    return Err(bad("callback-check and warning-hook take one fnptr"));
                }
                if conv == "ActionEvent" && (args != ["FnPtr"] || ret != "Void") {
                    return Err(bad("action-event is void fnptr"));
                }
                // The networking conversions' one shape each (D1052).
                let (net, shape, returns) = match conv {
                    "NetDebug" => ("net-debug is void int fnptr", &["Int", "FnPtr"][..], "Void"),
                    "NetConfigSet" => {
                        ("net-config-set is bool int int int int ptr", &["Int", "Int", "Int", "Int", "Ptr"][..], "Bool")
                    }
                    "NetConfigGet" => (
                        "net-config-get is i32 int int int ptr ptr ptr",
                        &["Int", "Int", "Int", "Ptr", "Ptr", "Ptr"][..],
                        "I32",
                    ),
                    _ => ("", &[][..], ""),
                };
                if !net.is_empty() && (args != shape || ret != returns) {
                    return Err(bad(net));
                }
                // The messages' conversions (D1053): what the guest DLL's function
                // finds its arguments by.
                let shape: Vec<&str> = args.iter().map(String::as_str).collect();
                let fits = match *c {
                    "net-receive" => ret == "I32" && matches!(shape[..], ["Ptr", "Int"] | ["Int", "Ptr", "Int"]),
                    "net-send" => {
                        ret == "Void" && matches!(shape[..], ["Int", "Ptr", "Ptr"] | ["Int", "Ptr", "Ptr", "Bool"])
                    }
                    "net-allocate" => ret == "U64" && shape == ["Int"],
                    "destroys-this" => ret == "Void" && shape.is_empty(),
                    _ => true,
                };
                if !fits {
                    return Err(bad("net-receive is i32 [int] ptr int, net-send void int ptr ptr [bool], \
                                    net-allocate u64 int, destroys-this void"));
                }
                if ret.starts_with("Object(") && !matches!(conv, "Forward" | "Unbridged") {
                    return Err(bad("an object is a forwarded method's return"));
                }
                let mut options = args.iter().filter_map(|a| sized(a, "NetOptions("));
                if let Some(n) = options.next()
                    && (options.next().is_some()
                        || args.get(n).map(String::as_str) != Some("Int")
                        || !matches!(conv, "Forward" | "Unbridged" | "Refuse"))
                {
                    return Err(bad("one net-options:<n> in a forwarded method, counted by the int argument <n>"));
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
                if conv == "ReleasePipe" && (args != ["Int"] || ret != "Bool") {
                    return Err(bad("release-pipe is bool int"));
                }
                if conv == "LocalFileChange" && (args != ["Int", "Ptr", "Ptr"] || ret != "U64") {
                    return Err(bad("local-file-change is u64 int ptr ptr"));
                }
                if conv == "ApiCallResult" && (args != ["Int", "Ptr", "Int", "Int", "Ptr"] || ret != "Bool") {
                    return Err(bad("api-call-result is bool int ptr int int ptr"));
                }
                if ret == "HostPath" && !matches!(conv, "Forward" | "Unbridged") {
                    return Err(bad("host-path is a forwarded method's return"));
                }
                let paths = args.iter().filter(|a| a.starts_with("PathIn") || a.starts_with("PathOut(")).count();
                let plain = !["Sret", "Interface(", "Object("].iter().any(|r| ret.starts_with(r)) && ret != "F32";
                if paths > 0 && !(plain && matches!(conv, "Forward" | "Unbridged")) {
                    return Err(bad("a path goes to a forwarded method with a plain return"));
                }
                let mut outs = args.iter().filter_map(|a| sized(a, "PathOut("));
                if let Some(n) = outs.next()
                    && (outs.next().is_some()
                        || args.get(n).map(String::as_str) != Some("Int")
                        || !matches!(ret.as_str(), "Bool" | "U32" | "I32"))
                {
                    return Err(bad(
                        "one path-out:<n>, whose size is the int argument <n>, returning bool, u32 or i32",
                    ));
                }
                let mut structs = rest.iter().filter_map(|w| struct_word(w)).peekable();
                if structs.peek().is_some()
                    && !(plain
                        && ret != "HostPath"
                        && paths + responses == 0
                        && matches!(conv, "Forward" | "Unbridged"))
                {
                    return Err(bad(
                        "a struct argument goes to a forwarded method with a plain return, no path and no response object",
                    ));
                }
                if structs
                    .any(|(_, _, n)| n.is_some_and(|n| args.get(usize::from(n)).map(String::as_str) != Some("Int")))
                {
                    return Err(bad("the count of in:<Name>*<n> and out:<Name>*<n> is the int argument <n>"));
                }
                if pumped.is_some() && !(conv == "Forward" && ret == "Void" && paths == 0 && guest.is_none()) {
                    return Err(bad("pump goes on a forwarded method that returns void and takes no path"));
                }
                if social && conv != "Forward" {
                    return Err(bad("social goes on a forwarded method"));
                }
                let words = (r.to_string(), arg_words);
                x86::fits(c, &words, paths > 0 || pumped.is_some()).map_err(bad)?;
                iface.methods.push(Method {
                    slot,
                    linux,
                    name: name.to_string(),
                    conv,
                    ret,
                    args,
                    words,
                    why,
                    pump: pumped,
                    social,
                    guest,
                });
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

/// The described interface versions a game asks for by name, in the file's order
/// (steam-check's `--bridge`, D1039): not the ones only a method's `object:`
/// return gives (D1053).
pub fn versions(root: &Path) -> Result<Vec<String>> {
    Ok(asked_for(parse(&util::read(&root.join(INPUT))?)?))
}

fn asked_for(d: Desc) -> Vec<String> {
    let given: Vec<usize> =
        d.interfaces.iter().flat_map(|i| &i.methods).filter_map(|m| sized(&m.ret, "Object(")).collect();
    let named = d.interfaces.into_iter().enumerate().filter(|(n, _)| !given.contains(n));
    named.map(|(_, i)| i.version).collect()
}

const HEADER: &str = "@generated by `cargo xtask steam-gen` from api/steam/interfaces.txt. Do not edit.";

fn render_table(d: &Desc) -> String {
    let mut s = format!("// {HEADER}\n");
    s.push_str("//! The interfaces, exports, structs and callbacks of\n//! `api/steam/interfaces.txt` (D787, D788, D1045).\n\n");
    s.push_str(
        "use super::{Arg, Callback, Conv, Export, ExportKind, Field, Interface, Layout, Method, Responder, Ret, Role, x86};\n\n",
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
    s.push_str("];\n\npub static SOCIAL: &[(u16, u16)] = &[\n");
    for (n, i) in d.interfaces.iter().enumerate() {
        for m in i.methods.iter().filter(|m| m.social) {
            let _ = writeln!(s, "    ({n}, {}), // {}::{}", m.slot, i.version, m.name);
        }
    }
    s.push_str("];\n\npub static STRUCTS: &[Layout] = &[\n");
    for l in &d.structs {
        let _ = writeln!(s, "    {},", render_layout(l));
    }
    s.push_str("];\n\npub static CALLBACKS: &[Callback] = &[\n");
    for (id, l) in &d.callbacks {
        let _ = writeln!(s, "    Callback {{ id: {id}, layout: {} }},", render_layout(l));
    }
    s.push_str("];\n");
    s.push_str(&x86::render_callbacks(d));
    s
}

/// The `Layout` expression of a struct.
fn render_layout(l: &Layout) -> String {
    let mut s = format!(
        "Layout {{ name: \"{}\", windows_size: {}, linux_size: {}, fields: &[\n",
        l.name, l.windows_size, l.linux_size
    );
    for (w, l, size, role) in &l.fields {
        let _ = writeln!(s, "        Field {{ windows: {w}, linux: {l}, size: {size}, role: Role::{role} }},");
    }
    s.push_str("    ] }");
    s
}

/// The slot counts of `--report` (D1038): one line per interface, the
/// totals, then each tag's count. A slot without a line is anonymous.
fn render_report(d: &Desc) -> String {
    // slots, bridged, unbridged, refuse, anonymous, then CLASSES.
    let mut total = [0usize; 9];
    let mut tags: BTreeMap<&str, usize> = BTreeMap::new();
    let mut s = format!("{:<44}", "interface");
    for head in ["slots", "bridged", "unbridged", "refuse", "anonymous"].iter().chain(&CLASSES) {
        let _ = write!(s, "{head:>10}");
    }
    s.push('\n');
    let line = |name: &str, n: &[usize; 9]| {
        let cells: String = n.iter().map(|c| format!("{c:>10}")).collect();
        format!("{name:<44}{cells}\n")
    };
    for i in &d.interfaces {
        let mut n = [0usize; 9];
        n[0] = usize::from(i.slots);
        n[4] = n[0] - i.methods.len();
        for m in &i.methods {
            n[match m.conv {
                "Unbridged" => 2,
                "Refuse" => 3,
                _ => 1,
            }] += 1;
            if let Some(tag) = &m.why {
                *tags.entry(tag).or_default() += 1;
                if let Some(c) = why_class(tag).and_then(|c| CLASSES.iter().position(|k| *k == c)) {
                    n[5 + c] += 1;
                }
            }
        }
        for (t, c) in total.iter_mut().zip(n) {
            *t += c;
        }
        s.push_str(&line(&i.version, &n));
    }
    s.push_str(&line(&format!("total ({} interfaces)", d.interfaces.len()), &total));
    s.push('\n');
    for (tag, n) in &tags {
        let _ = writeln!(s, "why={tag:<20}{:<10}{n:>4}", why_class(tag).unwrap_or("?"));
    }
    let exports = |kind: &str| d.exports.iter().filter(|(_, k)| *k == kind).count();
    let _ = writeln!(
        s,
        "\nexports: {} ({} bridge, {} stub, {} unbridged); callback layouts: {}; struct layouts: {}",
        d.exports.len(),
        exports("Bridge"),
        exports("Stub"),
        exports("Unbridged"),
        d.callbacks.len(),
        d.structs.len()
    );
    s
}

/// A thunk's parameters and argument list for `args`. A float parameter has
/// its own type, so that it is read from the XMM register of its position,
/// and goes on as its bits (D1042).
fn params(args: &[String]) -> (String, String) {
    let (mut p, mut a) = (String::new(), Vec::new());
    for (i, kind) in args.iter().enumerate() {
        let (ty, word) = match kind.as_str() {
            "F32" => ("f32", format!("u64::from(a{i}.to_bits())")),
            "F64" => ("f64", format!("a{i}.to_bits()")),
            _ => ("u64", format!("a{i}")),
        };
        let _ = write!(p, ", a{i}: {ty}");
        a.push(word);
    }
    (p, a.join(", "))
}

fn render_thunks(d: &Desc) -> String {
    let mut s = format!("// {HEADER}\n");
    s.push_str(
        "//! The interfaces' vtable thunks and the unbridged exports (D787):\n\
         //! each thunk makes one Steam extension call (D837) or logs.\n\n\
         #![allow(non_snake_case, clippy::too_many_arguments)]\n\n\
         use steam_abi::client_call;\n\n\
         use crate::{\n    \
         allocate_message, callback_check, destroy_object, forward, forward_paths, forward_pump, interface, \
         receive_messages, release_pipe, send_messages,\n    \
         sret, sret_struct, stub_export, unbridged, unbridged_export,\n\
         };\n\n",
    );
    for (n, i) in d.interfaces.iter().enumerate() {
        let _ = writeln!(s, "// {} ({n})\n", i.version);
        for slot in 0..i.slots {
            let f = format!("s{n}_{slot}");
            let m = i.methods.iter().find(|m| m.slot == slot);
            let body = match m {
                None => format!("pub extern \"system\" fn {f}(_this: u64) -> u64 {{\n    unbridged({n}, {slot})\n}}"),
                Some(m) if m.conv == "Unbridged" && m.ret == "F32" => format!(
                    "pub extern \"system\" fn {f}(_this: u64) -> f32 {{\n    f32::from_bits(unbridged({n}, {slot}) as u32)\n}}"
                ),
                Some(m) if m.conv == "Unbridged" => {
                    format!("pub extern \"system\" fn {f}(_this: u64) -> u64 {{\n    unbridged({n}, {slot})\n}}")
                }
                Some(m) => {
                    let (p, a) = params(&m.args);
                    if m.ret == "SretU64" {
                        format!(
                            "pub extern \"system\" fn {f}(this: u64, ret: u64{p}) -> u64 {{\n    sret({n}, {slot}, this, ret, &[{a}])\n}}"
                        )
                    } else if m.ret == "F32" {
                        // A float comes back in xmm0, not in rax.
                        format!(
                            "pub extern \"system\" fn {f}(this: u64{p}) -> f32 {{\n    f32::from_bits(forward({n}, {slot}, this, &[{a}]) as u32)\n}}"
                        )
                    } else if let Some(size) = sized(&m.ret, "Sret(") {
                        format!(
                            "pub extern \"system\" fn {f}(this: u64, ret: u64{p}) -> u64 {{\n    sret_struct({n}, {slot}, this, ret, {size}, &[{a}])\n}}"
                        )
                    } else if let Some(kinds) = m.pump {
                        format!(
                            "pub extern \"system\" fn {f}(this: u64{p}) -> u64 {{\n    forward_pump({n}, {slot}, this, {kinds}, &[{a}])\n}}"
                        )
                    } else if m.ret.starts_with("Interface(") || m.ret.starts_with("Object(") {
                        format!(
                            "pub extern \"system\" fn {f}(this: u64{p}) -> u64 {{\n    interface({n}, {slot}, this, &[{a}])\n}}"
                        )
                    } else {
                        // The guest makes a path-in name absolute (D1043), and
                        // each of a path-in-array (D1057).
                        let paths = m.args.iter().any(|a| a.starts_with("PathIn"));
                        let with = m.guest.unwrap_or(if paths { "forward_paths" } else { "forward" });
                        format!(
                            "pub extern \"system\" fn {f}(this: u64{p}) -> u64 {{\n    {with}({n}, {slot}, this, &[{a}])\n}}"
                        )
                    }
                }
            };
            s.push_str(&body);
            s.push_str("\n\n");
        }
    }
    s.push_str(&render_thunk_table(d));
    s.push_str(&render_exports(d));
    s
}

/// The lookup of a thunk.
fn render_thunk_table(d: &Desc) -> String {
    let mut s = String::from(
        "/// The thunk of `slot` of interface `index`, or 0.\npub fn thunk(index: u16, slot: u16) -> u64 {\n    match (index, slot) {\n",
    );
    for (n, i) in d.interfaces.iter().enumerate() {
        for slot in 0..i.slots {
            let _ = writeln!(s, "        ({n}, {slot}) => guest_common::fn_addr!(s{n}_{slot}),");
        }
    }
    s.push_str("        _ => 0,\n    }\n}\n");
    s
}

/// The exports without a body of their own: cdecl, which is x64's one
/// convention.
fn render_exports(d: &Desc) -> String {
    let mut s = String::new();
    for (e, (name, kind)) in d.exports.iter().enumerate() {
        let call = match *kind {
            "Stub" => "stub_export",
            "Unbridged" => "unbridged_export",
            _ => continue,
        };
        let _ = write!(s, "\n#[unsafe(no_mangle)]\npub extern \"C\" fn {name}() -> u64 {{\n    {call}({e})\n}}\n");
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
    use std::collections::BTreeSet;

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
        assert!(thunks.contains("    callback_check(0, 3, this, &[a0])"), "the DLL keeps the function (D1057)");
        assert!(thunks.contains("pub extern \"C\" fn beta() -> u64 {\n    stub_export(1)\n}"));
        assert!(!thunks.contains("fn Alpha"), "a bridged export is hand-written");
        let table = render_table(&d);
        assert!(table.contains("Method { slot: 3, linux: 3, name: \"Hook\", conv: Conv::CallbackCheck, ret: Ret::Void, args: &[Arg::FnPtr] },"));
        assert!(render_def(&d).ends_with("EXPORTS\nAlpha\nbeta\nGamma\n"));
        assert!(table.contains("Field { windows: 12, linux: 12, size: 4, role: Role::CallbackSize },"));
    }

    #[test]
    fn callback_layouts_follow_each_packing() {
        let d = parse(SMALL).unwrap();
        let [(_, done), (_, mixed), (_, text), (_, empty)] = &d.callbacks[..] else { panic!("four callbacks") };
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
             1 List forward handle int pointers:2 int list-response\n\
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
        // int, u16, bool in registers, and the struct's three words.
        assert_eq!(stack_words("U32", &m[0].args, &[]), 3);
        assert_eq!(stack_words("U64", &m[1].args, &[]), 0);
        let many: Vec<String> = (0..7).map(|_| "Int".to_string()).chain(["Mem(17)".to_string()]).collect();
        assert_eq!(stack_words("U64", &many, &[]), 2 + 3);
        assert!(render_table(&d).contains("args: &[Arg::Int, Arg::Mem(20), Arg::U16, Arg::Bool] }"));
        assert!(render_thunks(&d).contains("forward(0, 2, this, &[a0])"), "a converted slot has a thunk");
        let [(_, fail), (_, status)] = &d.callbacks[..] else { panic!("two callbacks") };
        assert_eq!((fail.windows_size, fail.linux_size), (9, 9));
        assert_eq!(status.fields[2], (12, 12, 4, "Plain"));
        assert_eq!((status.windows_size, status.linux_size), (16, 16));
        for bad in [
            "interface A 2\n0 X forward u64 int mem-16",
            "interface A 2\n0 X forward u64 int mem-65",
            "interface A 2\n0 X forward void list-response",
            "interface A 2\n0 X refuse u64 list-response why=planned",
            "interface A 2\n0 X forward u64 list-response ping-response",
            "interface A 2\n0 X release-request void int int",
            "interface A 2\n0 X cancel-query i32 int",
            "interface A 2\n0 X local-file-change u64 int ptr",
            "interface A 2\n0 X forward u64 mem-64 mem-64",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    /// D1058: a described struct by value, in the client's layout on its stack:
    /// only one that both conventions pass that way; and the friends response.
    #[test]
    fn a_described_struct_by_value() {
        let d = parse(
            "struct Loc_t a:enum b:u64\n\
             struct Three_t a:u64 b:u64 c:u8\n\
             struct Pad_t a:u32 b:Loc_t\n\
             interface A 4\n\
             0 Get forward bool mem:Loc_t int ptr int\n\
             1 Two forward void int int int int int int mem:Three_t mem:Loc_t\n\
             2 Friends forward i32 int u16 friends-response\n\
             3 Pad forward void mem:Pad_t\n",
        )
        .unwrap();
        let m = &d.interfaces[0].methods;
        assert_eq!(m[0].args, ["MemStruct(0)", "Int", "Ptr", "Int"]);
        assert_eq!(m[2].args[2], "Response(Responder::Friends)");
        assert_eq!(
            d.structs.iter().map(|s| (s.linux_size, s.unaligned)).collect::<Vec<_>>(),
            [(12, true), (20, false), (16, true)]
        );
        // 12 bytes are two words, 20 are three; the sixth integer is one more.
        for (m, words) in m.iter().zip([2, 1 + 3 + 2, 0, 2]) {
            assert_eq!(stack_words(&m.ret, &m.args, &d.structs), words, "{}", m.name);
        }
        assert!(render_table(&d).contains("args: &[Arg::MemStruct(0), Arg::Int, Arg::Ptr, Arg::Int] }"));
        assert!(render_thunks(&d).contains("    forward(0, 0, this, &[a0, a1, a2, a3])"));
        for bad in [
            // In registers on Linux; there and on Windows; not described.
            "struct S a:u64 b:u64\ninterface A 1\n0 X forward void mem:S",
            "struct S a:u64\ninterface A 1\n0 X forward void mem:S",
            "interface A 1\n0 X forward void mem:S",
            "struct S a:u8 b:u64\ninterface A 1\n0 X forward void mem:",
            "struct S a:u8*64\ninterface A 1\n0 X forward void mem:S mem:S",
            "interface A 1\n0 X forward void friends-response",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    /// D1044: the action-event callback's one shape, and the pump flag's
    /// thunk and its place.
    #[test]
    fn action_events_and_pumps() {
        let d = parse(
            "interface A 4\n\
             0 Enable action-event void fnptr\n\
             1 Input forward void bool pump=action-event\n\
             2 Frame forward void pump linux=3\n\
             3 Plain forward void\n",
        )
        .unwrap();
        let m = &d.interfaces[0].methods;
        assert_eq!((m[0].conv, m[2].linux, m[3].pump), ("ActionEvent", 3, None));
        assert!(render_table(&d).contains("conv: Conv::ActionEvent, ret: Ret::Void, args: &[Arg::FnPtr] }"));
        let thunks = render_thunks(&d);
        for want in [
            "fn s0_0(this: u64, a0: u64) -> u64 {\n    forward(0, 0, this, &[a0])\n}",
            "forward_pump(0, 1, this, client_call::of(client_call::ACTION_EVENT), &[a0])",
            "fn s0_2(this: u64) -> u64 {\n    forward_pump(0, 2, this, client_call::EVERY, &[])\n}",
            "forward(0, 3, this, &[])",
        ] {
            assert!(thunks.contains(want), "{want}");
        }
        for bad in [
            "action-event void",
            "action-event void ptr",
            "action-event void fnptr fnptr",
            "action-event void fnptr int",
            "action-event bool fnptr",
            "action-event void fnptr why=needs-c7",
            "action-event void fnptr pump",
            "forward void fnptr",
            "forward bool pump",
            "forward u64 int list-response pump",
            "forward void path-in pump",
            "forward sret-u64 pump",
            "forward void pump pump",
            "forward void pump pump=action-event",
            "forward void pump=warning-hook",
            "forward void pump=net-debug",
            "forward i32 pump=net-callbacks",
            "forward void pump=",
            "forward void pumps",
            "refuse void pump why=planned",
            "unbridged void pump why=needs-c7",
            "warning-hook void fnptr pump",
        ] {
            assert!(parse(&format!("interface A 1\n0 X {bad}")).is_err(), "{bad}");
        }
    }

    /// D1052: the networking conversions' one shape each, and their pump.
    #[test]
    fn networking_functions() {
        let d = parse(
            "interface A 4\n\
             0 Debug net-debug void int fnptr\n\
             1 Set net-config-set bool int int int int ptr\n\
             2 Get net-config-get i32 int int int ptr ptr ptr linux=3\n\
             3 Run forward void ptr pump=net-callbacks linux=2\n",
        )
        .unwrap();
        let m = &d.interfaces[0].methods;
        assert_eq!([m[0].conv, m[1].conv, m[2].conv], ["NetDebug", "NetConfigSet", "NetConfigGet"]);
        assert!(render_table(&d).contains("conv: Conv::NetDebug, ret: Ret::Void, args: &[Arg::Int, Arg::FnPtr] }"));
        let thunks = render_thunks(&d);
        for want in [
            "forward(0, 0, this, &[a0, a1])",
            "forward(0, 2, this, &[a0, a1, a2, a3, a4, a5])",
            "forward_pump(0, 3, this, client_call::of(client_call::NET_CALLBACK) | client_call::of(client_call::NET_DEBUG), &[a0])",
        ] {
            assert!(thunks.contains(want), "{want}");
        }
        for bad in [
            "net-debug void fnptr",
            "net-debug void fnptr int",
            "net-debug bool int fnptr",
            "net-debug void int ptr",
            "net-config-set bool int int int int",
            "net-config-set bool int int int int fnptr",
            "net-config-set void int int int int ptr",
            "net-config-get i32 int int int ptr ptr",
            "net-config-get bool int int int ptr ptr ptr",
            "net-config-get i32 int int int ptr ptr ptr social",
            "net-debug void int fnptr pump=net-callbacks",
            "net-debug void int fnptr why=needs-c7",
        ] {
            assert!(parse(&format!("interface A 1\n0 X {bad}\n")).is_err(), "{bad}");
        }
    }

    /// D1053: the messages' conversions, whose work the guest DLL does and which
    /// are plain forwards for the host; option arrays; an object that no version
    /// string asks for.
    #[test]
    fn networking_messages_and_objects() {
        let d = parse(
            "interface Port001 3\n\
             0 DestroyPort destroys-this void\n\
             1 Send forward i32 ptr ptr int int social\n\
             2 Receive net-receive i32 ptr int\n\
             interface Sockets001 7\n\
             0 Listen forward u32 ptr int net-options:1\n\
             1 SendAll net-send void int ptr ptr bool social\n\
             2 SendOld net-send void int ptr ptr\n\
             3 Receive net-receive i32 int ptr int\n\
             4 Allocate net-allocate u64 int\n\
             5 CreatePort forward object:Port001 int\n\
             6 Signal refuse u32 ptr int int net-options:2 why=sync-guest-call\n",
        )
        .unwrap();
        let table = render_table(&d);
        for want in [
            "name: \"DestroyPort\", conv: Conv::Destroy, ret: Ret::Void, args: &[] }",
            "name: \"Listen\", conv: Conv::Forward, ret: Ret::U32, args: &[Arg::Ptr, Arg::Int, Arg::NetOptions(1)] }",
            "name: \"SendAll\", conv: Conv::Forward, ret: Ret::Void, args: &[Arg::Int, Arg::Ptr, Arg::Ptr, Arg::Bool] }",
            "name: \"Receive\", conv: Conv::Forward, ret: Ret::I32, args: &[Arg::Int, Arg::Ptr, Arg::Int] }",
            "name: \"CreatePort\", conv: Conv::Forward, ret: Ret::Object(0), args: &[Arg::Int] }",
            "    (0, 1), // Port001::Send\n    (1, 1), // Sockets001::SendAll\n",
        ] {
            assert!(table.contains(want), "{want}");
        }
        let thunks = render_thunks(&d);
        for want in [
            "fn s0_0(this: u64) -> u64 {\n    destroy_object(0, 0, this, &[])\n}",
            "    receive_messages(0, 2, this, &[a0, a1])",
            "    forward(1, 0, this, &[a0, a1, a2])",
            "    send_messages(1, 1, this, &[a0, a1, a2, a3])",
            "    send_messages(1, 2, this, &[a0, a1, a2])",
            "    receive_messages(1, 3, this, &[a0, a1, a2])",
            "    allocate_message(1, 4, this, &[a0])",
            "    interface(1, 5, this, &[a0])",
        ] {
            assert!(thunks.contains(want), "{want}");
        }
        assert_eq!(asked_for(d), ["Sockets001"], "a game cannot ask for a port by name");
        for bad in [
            "net-receive i32 int ptr",
            "net-receive u32 ptr int",
            "net-receive i32 int int ptr int",
            "net-receive i32 int ptr u16",
            "net-send void int ptr",
            "net-send i32 int ptr ptr",
            "net-send void int ptr ptr int",
            "net-send void int ptr ptr bool pump",
            "net-send void int ptr ptr why=planned",
            "net-allocate u64",
            "net-allocate i32 int",
            "destroys-this void int",
            "destroys-this i32",
            "destroys-this void social",
            "destroys-this void pump",
            "release-pipe void int",
            "release-pipe bool",
            "release-pipe bool ptr",
            "release-pipe bool int int",
            "release-pipe bool int social",
            "forward object:B int",
            "forward object: int",
            "forward object:A path-in",
            "forward object:A in:S",
            "refuse object:A int why=planned",
            "forward u32 net-options",
            "forward u32 net-options:0",
            "forward u32 int net-options:2",
            "forward u32 u16 net-options:0",
            "forward u32 int net-options:0 net-options:0",
            "net-config-set bool int int int int net-options:0",
        ] {
            assert!(parse(&format!("struct S x:i32\ninterface A 1\n0 X {bad}\n")).is_err(), "{bad}");
        }
        assert!(parse("interface A 1\n0 X forward object:B\ninterface B 1").is_err(), "described after its use");
    }

    /// D1054: the release of a pipe, whose objects both sides let go of.
    #[test]
    fn the_release_of_a_pipe() {
        let d = parse("interface Client001 1\n0 Release release-pipe bool int\n").unwrap();
        let method = "name: \"Release\", conv: Conv::ReleasePipe, ret: Ret::Bool, args: &[Arg::Int] }";
        assert!(render_table(&d).contains(method));
        assert!(render_thunks(&d).contains("    release_pipe(0, 0, this, &[a0])"));
    }

    /// D1044: in the committed description every RunFrame that raises action
    /// events, runs in `SteamAPI_RunCallbacks` or is the same function of the client
    /// (ISteamClient's, D1054) pumps, nothing else does, and no method waits for
    /// this conversion.
    #[test]
    fn the_run_frames_pump() {
        let d = parse(&util::read(&util::root().join(INPUT)).unwrap()).unwrap();
        for i in &d.interfaces {
            // Versions 001 and 002 have no action events to give (D1182).
            let events = i.methods.iter().any(|m| m.name == "EnableActionEventCallbacks");
            for m in &i.methods {
                let want = match i.version.trim_end_matches(|c: char| c.is_ascii_digit()) {
                    "SteamInput" if m.name == "RunFrame" && events => pump("pump=action-event"),
                    "SteamUtils" | "SteamClient" if m.name == "RunFrame" => pump("pump"),
                    "SteamNetworkingSockets" if m.name == "RunCallbacks" => pump("pump=net-callbacks"),
                    _ => None,
                };
                assert_eq!(m.pump, want, "{} {}", i.version, m.name);
                assert_ne!(m.why.as_deref(), Some("needs-c7"), "{} {}", i.version, m.name);
            }
        }
        assert_eq!(d.interfaces.iter().flat_map(|i| &i.methods).filter(|m| m.pump.is_some()).count(), 3 + 8 + 17 + 4);
    }

    /// D1046: the flag of the calls that reach other people, in a list of its
    /// own, and its place.
    #[test]
    fn social_methods() {
        let d = parse(
            "interface A 1\n\
             0 Read forward void\n\
             interface B 4\n\
             1 Invite forward bool int str social\n\
             2 Frame forward void social pump linux=3\n\
             3 Track refuse bool bool why=deprecated\n",
        )
        .unwrap();
        let m = &d.interfaces[1].methods;
        assert_eq!([m[0].social, m[1].social, m[2].social], [true, true, false]);
        assert_eq!(m[0].args, ["Int", "Str"], "the flag is not an argument");
        assert!(render_table(&d).contains(
            "pub static SOCIAL: &[(u16, u16)] = &[\n    (1, 1), // B::Invite\n    (1, 2), // B::Frame\n];\n"
        ));
        assert!(!render_thunks(&d).contains("social"), "the host logs, not the guest");
        assert!(render_table(&parse(SMALL).unwrap()).contains("SOCIAL: &[(u16, u16)] = &[\n];\n"));
        for bad in [
            "forward void social social",
            "forward void social=1",
            "refuse void social why=deprecated",
            "unbridged void social why=planned",
            "cancel-query void int social",
            "forward void why=deprecated",
        ] {
            assert!(parse(&format!("interface A 1\n0 X {bad}\n")).is_err(), "{bad}");
        }
    }

    /// D1051: what the bridge does not forward has a technical reason; no
    /// method described here waits for an answer of the user's.
    #[test]
    fn what_is_not_forwarded_has_a_technical_reason() {
        let d = parse(&util::read(&util::root().join(INPUT)).unwrap()).unwrap();
        let methods = || d.interfaces.iter().flat_map(|i| &i.methods);
        let tags: BTreeSet<&str> = methods().filter_map(|m| m.why.as_deref()).collect();
        // Two of the oldest versions' (D1182) need a conversion no game has asked
        // for: a struct of pointers by value, and another response object.
        let known = ["bridge-objects", "deprecated", "needs-c4", "needs-c9", "sync-guest-call", "windows-answer"];
        assert!(tags.into_iter().eq(known));
        let refused: BTreeSet<&str> =
            methods().filter(|m| m.conv == "Refuse").filter_map(|m| m.why.as_deref()).collect();
        assert!(refused.into_iter().eq(["bridge-objects", "deprecated", "sync-guest-call"]));
    }

    /// D1040: the narrow argument and return kinds.
    #[test]
    fn narrow_kinds() {
        let d = parse(
            "interface A 4\n\
             0 W forward u8 u8 i8\n\
             1 X forward u16 u16 i16\n\
             2 Y forward i16 bool\n\
             3 Z refuse void why=bridge-objects\n",
        )
        .unwrap();
        let m = &d.interfaces[0].methods;
        assert_eq!([&m[0].ret, &m[1].ret, &m[2].ret], ["U8", "U16", "I16"]);
        assert_eq!(
            (&m[0].args[..], &m[1].args[..]),
            (&["U8", "I8"].map(String::from)[..], &["U16", "I16"].map(String::from)[..])
        );
        assert_eq!(stack_words("U8", &m[0].args, &[]), 0);
        assert!(render_table(&d).contains("ret: Ret::I16, args: &[Arg::Bool] }"));
        assert!(parse("interface A 1\n0 X forward i8").is_err(), "no method returns one");
    }

    /// D1042: floats: the thunk's own types and bits, the words past a
    /// class's registers, and what is refused.
    #[test]
    fn float_kinds() {
        let d = parse(
            "interface A 7\n\
             0 Rate forward bool str f32 f64 linux=1\n\
             1 Get forward f32\n\
             2 Show refuse f32 f32 int why=deprecated\n\
             3 Struct forward sret-20 mem-20 f32 int\n\
             4 Mixed forward sret-u64 int f64\n\
             5 Later unbridged f32 f32 why=needs-c4\n\
             6 Plain forward bool str int\n",
        )
        .unwrap();
        let table = render_table(&d);
        assert!(table.contains("ret: Ret::Bool, args: &[Arg::Str, Arg::F32, Arg::F64] }"));
        assert!(table.contains("name: \"Get\", conv: Conv::Forward, ret: Ret::F32, args: &[] }"));
        let thunks = render_thunks(&d);
        for want in [
            "fn s0_0(this: u64, a0: u64, a1: f32, a2: f64) -> u64 {\n    forward(0, 0, this, &[a0, u64::from(a1.to_bits()), a2.to_bits()])\n}",
            "fn s0_1(this: u64) -> f32 {\n    f32::from_bits(forward(0, 1, this, &[]) as u32)\n}",
            "fn s0_2(this: u64, a0: f32, a1: u64) -> f32 {\n    f32::from_bits(forward(0, 2, this, &[u64::from(a0.to_bits()), a1]) as u32)\n}",
            "fn s0_3(this: u64, ret: u64, a0: u64, a1: f32, a2: u64) -> u64 {\n    sret_struct(0, 3, this, ret, 20, &[a0, u64::from(a1.to_bits()), a2])\n}",
            "fn s0_4(this: u64, ret: u64, a0: u64, a1: f64) -> u64 {\n    sret(0, 4, this, ret, &[a0, a1.to_bits()])\n}",
            "fn s0_5(_this: u64) -> f32 {\n    f32::from_bits(unbridged(0, 5) as u32)\n}",
            "fn s0_6(this: u64, a0: u64, a1: u64) -> u64 {\n    forward(0, 6, this, &[a0, a1])\n}",
        ] {
            assert!(thunks.contains(want), "{want}");
        }
        // Each class has its registers, and what is left goes on the stack.
        let args = |s: &str| s.split_whitespace().map(|w| arg(w, &[]).unwrap()).collect::<Vec<_>>();
        for (ret, list, words) in [
            ("Bool", "str f32 f64 int int int int", 0),
            ("Bool", "f32 f32 f32 f32 f32 f32 f32 f32 int int int int int", 0),
            ("Bool", "f32 f32 f32 f32 f32 f32 f32 f32 f64", 1),
            ("Bool", "int int int int int int f32 mem-20", 1 + 3),
            // Up to 16 bytes come back in registers; past that the hidden
            // pointer takes one.
            ("Sret(16)", "int int int int int f32", 0),
            ("Sret(17)", "int int int int int f32", 1),
        ] {
            assert_eq!(stack_words(ret, &args(list), &[]), words, "{ret} {list}");
        }
        assert!(
            parse("interface A 1\n0 X forward void f32 mem-64 int int int int int int").is_ok(),
            "nine stack words"
        );
        for bad in [
            "forward void f32 mem-64 int int int int int int int",
            "forward sret-17 f32 mem-64 int int int int int int",
            "forward void f32 f32 f32 f32 f32 f32 f32 f32 f32 f32 f32 f32 f32 f32 f32",
            "forward f64",
            "forward sret-f32",
            "forward void f16",
            "forward interface:0 f32",
            "warning-hook void f32",
            "release-request void f32",
            "api-call-result bool int ptr f32 int ptr",
        ] {
            assert!(parse(&format!("interface A 1\n0 X {bad}\n")).is_err(), "{bad}");
        }
    }

    /// D1041: `api-call-result` is GetAPICallResult's shape and no other.
    #[test]
    fn an_api_call_result_has_one_shape() {
        let d = parse("interface A 2\n1 GetAPICallResult api-call-result bool int ptr int int ptr linux=0\n").unwrap();
        let m = &d.interfaces[0].methods[0];
        assert_eq!((m.conv, m.slot, m.linux), ("ApiCallResult", 1, 0));
        assert!(render_table(&d).contains(
            "conv: Conv::ApiCallResult, ret: Ret::Bool, args: &[Arg::Int, Arg::Ptr, Arg::Int, Arg::Int, Arg::Ptr] }"
        ));
        assert!(render_thunks(&d).contains("forward(0, 1, this, &[a0, a1, a2, a3, a4])"));
        for bad in [
            "void int ptr int int ptr",
            "i32 int ptr int int ptr",
            "u8 int ptr int int ptr",
            "bool int ptr int int",
            "bool int ptr int int ptr int",
            "bool ptr int int int ptr",
            "bool int str int int ptr",
            "bool int ptr u16 int ptr",
            "bool int ptr int int bool",
            "bool int int ptr int int ptr",
            "bool",
            "bool int ptr int int ptr why=needs-c5",
        ] {
            assert!(parse(&format!("interface A 1\n0 X api-call-result {bad}\n")).is_err(), "{bad}");
        }
    }

    /// D1043, D1057: file names both ways: the kinds, which thunks make a name
    /// absolute, and the shapes with no meaning; and a key, which none does.
    #[test]
    fn path_kinds() {
        let d = parse(
            "interface A 8\n\
             0 Check forward u64 path-in\n\
             1 Dir forward u32 int path-out:2 int\n\
             2 Glyph forward host-path int int\n\
             3 Both forward bool path-in path-out:2 int\n\
             4 Later unbridged bool path-in why=planned\n\
             5 Length forward i32 int path-out:2 int\n\
             6 List forward void int path-in-array\n\
             7 Key forward void int key int\n",
        )
        .unwrap();
        let table = render_table(&d);
        assert!(table.contains("ret: Ret::U32, args: &[Arg::Int, Arg::PathOut(2), Arg::Int] }"));
        assert!(table.contains("ret: Ret::I32, args: &[Arg::Int, Arg::PathOut(2), Arg::Int] }"));
        assert!(table.contains("ret: Ret::HostPath, args: &[Arg::Int, Arg::Int] }"));
        // D1057.
        assert!(table.contains("ret: Ret::Void, args: &[Arg::Int, Arg::PathInArray] }"));
        assert!(table.contains("ret: Ret::Void, args: &[Arg::Int, Arg::Key, Arg::Int] }"));
        let thunks = render_thunks(&d);
        for want in [
            "forward_paths(0, 0, this, &[a0])",
            "    forward(0, 1, this, &[a0, a1, a2])",
            "    forward(0, 2, this, &[a0, a1])",
            "forward_paths(0, 3, this, &[a0, a1, a2])",
            "    unbridged(0, 4)",
            "forward_paths(0, 6, this, &[a0, a1])",
            "    forward(0, 7, this, &[a0, a1, a2])",
        ] {
            assert!(thunks.contains(want), "{want}");
        }
        assert_eq!(stack_words("HostPath", &d.interfaces[0].methods[3].args, &[]), 0);
        for bad in [
            "forward u64 path",
            "forward path-in int",
            "forward bool path-out int",
            "forward bool path-out: int",
            "forward bool path-out:1",
            "forward bool path-out:0 int",
            "forward bool path-out:1 ptr",
            "forward u64 path-out:1 int",
            "forward i16 path-out:1 int",
            "forward bool path-out:2 path-out:2 int",
            "forward sret-20 path-in",
            "forward sret-u64 path-in",
            "forward interface:1 path-in str",
            "forward f32 path-in",
            "refuse bool path-in why=deprecated",
            "refuse host-path int why=deprecated",
            "api-call-result bool int path-in int int ptr",
            "forward void path-in-array:1 int",
            "forward sret-20 path-in-array",
            "forward void path-in-array pump",
            "refuse void path-in-array why=deprecated",
        ] {
            assert!(parse(&format!("interface A 1\n0 X {bad}\n")).is_err(), "{bad}");
        }
    }

    /// D1045: `struct` lines in both layouts, one inside another and inside a
    /// callback, and the arguments that name them.
    #[test]
    fn struct_layouts_and_arguments() {
        let d = parse(
            "struct Entry_t a:steamid b:i32*3 c:u64\n\
             struct Small_t a:u8 b:u16\n\
             struct Outer_t a:u8 b:Entry_t c:Small_t d:bool\n\
             interface A 5\n\
             0 Get forward bool int out:Entry_t ptr int\n\
             1 List forward i32 out:Outer_t*1 int\n\
             2 Set forward void in:Small_t in:Entry_t*2 int pump\n\
             3 Later unbridged bool out:Entry_t why=planned\n\
             4 Float forward bool f32 out:Entry_t\n\
             callback 7 Result_t a:i32 b:Outer_t c:u8\n",
        )
        .unwrap();
        let [entry, small, outer] = &d.structs[..] else { panic!("three structs") };
        assert_eq!(entry.fields, [(0, 0, 8, "Plain"), (8, 8, 12, "Plain"), (24, 20, 8, "Plain")]);
        assert_eq!((entry.windows_size, entry.linux_size, entry.align), (32, 28, 8));
        assert_eq!((small.windows_size, small.linux_size, small.align), (4, 4, 2));
        // The inner struct at its own alignment: 8 on Windows, 4 on Linux. Its
        // first member, a CSteamID, would go to 1 by itself.
        let want = [(0, 0, 1), (8, 4, 8), (16, 12, 12), (32, 24, 8), (40, 32, 1), (42, 34, 2), (44, 36, 1)];
        assert_eq!(outer.fields, want.map(|(w, l, n)| (w, l, n, "Plain")));
        assert_eq!((outer.windows_size, outer.linux_size), (48, 40));
        let (id, result) = &d.callbacks[0];
        assert_eq!((*id, result.windows_size, result.linux_size), (7, 64, 48));
        assert_eq!((result.fields[1].0, result.fields[1].1, result.fields.len()), (8, 4, 9));

        let table = render_table(&d);
        for want in [
            "args: &[Arg::Int, Arg::Struct { layout: 0, count: None, out: true }, Arg::Ptr, Arg::Int] }",
            "args: &[Arg::Struct { layout: 2, count: Some(1), out: true }, Arg::Int] }",
            "args: &[Arg::Struct { layout: 1, count: None, out: false }, Arg::Struct { layout: 0, count: Some(2), out: false }, Arg::Int] }",
            "pub static STRUCTS: &[Layout] = &[\n    Layout { name: \"Entry_t\", windows_size: 32, linux_size: 28, fields: &[\n",
            "    Callback { id: 7, layout: Layout { name: \"Result_t\", windows_size: 64, linux_size: 48, fields: &[\n",
        ] {
            assert!(table.contains(want), "{want}");
        }
        assert!(
            render_thunks(&d).contains("fn s0_0(this: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> u64 {\n    forward(")
        );
        assert_eq!(
            stack_words("Bool", &d.interfaces[0].methods[4].args, &d.structs),
            0,
            "a pointer takes one register"
        );
        assert!(render_report(&d).contains("callback layouts: 1; struct layouts: 3"));

        for bad in [
            "struct",
            "struct A",
            "struct A x:float",
            "struct A x",
            "struct A x:A",
            "struct A x:B\nstruct B x:i32",
            "struct A x:i32\nstruct A x:i32",
            "struct A x:i32\nstruct B x:A*2",
            "struct A x:callback-id y:callback-size",
            "struct u64 x:i32",
            "struct A:B x:i32",
            "struct A x:u8*65535 y:u8*65535",
            "struct A x:u8*65535 y:u64",
            "struct A x:u8*40000\nstruct B x:A y:A",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        for bad in [
            "forward bool out:B",
            "forward bool out:",
            "forward bool inout:S",
            "forward bool out:S*",
            "forward bool out:S*1",
            "forward bool out:S*1 ptr",
            "forward bool out:S*0 int",
            "forward bool out:S*1 u16",
            "forward bool out:S*256 int",
            "forward sret-20 out:S",
            "forward sret-u64 in:S",
            "forward f32 in:S",
            "forward host-path in:S",
            "forward interface:1 in:S str",
            "forward bool path-in out:S",
            "forward u64 in:S list-response",
            "refuse bool out:S why=deprecated",
            "release-request void in:S",
        ] {
            assert!(parse(&format!("struct S x:i32\ninterface A 1\n0 X {bad}\n")).is_err(), "{bad}");
        }
        assert!(parse("interface A 1\n0 X forward bool out:S\nstruct S x:i32").is_err(), "described after its use");
    }

    /// D1045: nothing in the committed description waits for this conversion
    /// by its first use's tag, and every struct is used.
    #[test]
    fn every_described_struct_is_used() {
        let text = util::read(&util::root().join(INPUT)).unwrap();
        let d = parse(&text).unwrap();
        let methods = || d.interfaces.iter().flat_map(|i| &i.methods);
        for m in methods().filter(|m| m.name == "GetDownloadedLeaderboardEntry") {
            assert_eq!((m.conv, m.why.as_deref()), ("Forward", None));
        }
        for (n, s) in d.structs.iter().enumerate() {
            let argument = format!("Struct {{ layout: {n}, ");
            let nested = text.lines().any(|l| {
                !l.starts_with('#') && l.split_whitespace().any(|w| w.split_once(':').is_some_and(|(_, k)| k == s.name))
            });
            assert!(nested || methods().any(|m| m.args.iter().any(|a| a.starts_with(&argument))), "{}", s.name);
        }
    }

    /// D1182: an old version's methods are an earlier described one's, at their own
    /// slots, with the overloads as far apart.
    #[test]
    fn a_version_takes_methods_of_another() {
        let start = "interface New 5\n0 A forward void\n1 B forward i32 int linux=2\n2 C forward f32 linux=1\n\
                     3 D refuse void int why=deprecated\ninterface Old 4\n";
        let d = parse(&format!("{start}0 Own forward void\n1-3 same New 1\n")).unwrap();
        let [new, old] = &d.interfaces[..] else { panic!("two interfaces") };
        assert_eq!(old.methods[0].name, "Own");
        assert_eq!(old.methods[1..], new.methods[1..]);
        let d = parse(&format!("{start}0-1 same New 1\n3 same New 3\n")).unwrap();
        let slots: Vec<_> = d.interfaces[1].methods.iter().map(|m| (m.slot, m.linux, m.name.as_str())).collect();
        assert_eq!(slots, [(0, 1, "B"), (1, 0, "C"), (3, 3, "D")]);
        for bad in [
            "0-1 same New",
            "0-1 same New 1 2",
            "0-x same New 1",
            "1-0 same New 1",
            "0-4 same New 0",
            "0 same Old 0",
            "0 same Newer 0",
            "0-1 same New 3",
            "0 same New 2",
            "1 same New 1\n1 same New 1",
        ] {
            assert!(parse(&format!("{start}{bad}\n")).is_err(), "{bad}");
        }
        assert!(parse("0 same New 0").is_err());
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
        assert_eq!(util::read(&root.join(THUNKS_X86)).unwrap(), x86::render_thunks(&d));
        assert_eq!(util::read(&root.join(DEF)).unwrap(), render_def(&d));
    }

    /// D1038: the `why=` tag is parsed, required on every unbridged or
    /// refused method and on no other, and known; it does not reach the
    /// generated files.
    #[test]
    fn every_unbridged_method_says_why() {
        let text = "interface A 5\n\
                    0 First unbridged u32 int why=planned\n\
                    1 Second refuse bool str linux=2 why=q11a\n\
                    2 Third unbridged void why=needs-c7 linux=1\n\
                    3 Fourth forward u32\n";
        let d = parse(text).unwrap();
        let whys: Vec<_> = d.interfaces[0].methods.iter().map(|m| m.why.as_deref()).collect();
        assert_eq!(whys, [Some("planned"), Some("q11a"), Some("needs-c7"), None]);
        assert_eq!((d.interfaces[0].methods[1].linux, d.interfaces[0].methods[2].linux), (2, 1));
        assert_eq!(d.interfaces[0].methods[0].args, ["Int"], "the tag is not an argument");
        for out in [render_table(&d), render_thunks(&d)] {
            assert!(!out.contains("why") && !out.contains("planned"));
        }
        for bad in [
            "0 X unbridged void",
            "0 X refuse void int",
            "0 X forward void why=planned",
            "0 X callback-check void fnptr why=planned",
            "0 X unbridged void why=",
            "0 X unbridged void why=later",
            "0 X unbridged void why=planned why=planned",
            "0 X unbridged void why=q0",
            "0 X unbridged void why=q23",
            "0 X unbridged void why=q01",
            "0 X unbridged void why=q+1",
            "0 X unbridged void why=q2a",
            "0 X unbridged void why=needs-c",
            "0 X unbridged void why=needs-c12",
        ] {
            assert!(parse(&format!("interface A 5\n{bad}\n")).is_err(), "{bad}");
        }
        assert!(parse("export A unbridged why=planned").is_err(), "an export takes no tag");
    }

    #[test]
    fn the_report_counts_every_slot_once() {
        let d = parse(
            "export A unbridged\n\
             interface One 6\n\
             0 A forward void\n\
             1 B unbridged void why=planned\n\
             2 C unbridged void why=needs-c3\n\
             4 D refuse void why=deprecated\n\
             5 F refuse u64 why=bridge-objects\n\
             interface Two 3\n\
             2 E unbridged void why=q2\n",
        )
        .unwrap();
        let report = render_report(&d);
        let row = |name: &str| -> Vec<usize> {
            let line = report.lines().find(|l| l.starts_with(name)).unwrap();
            line.split_whitespace().filter_map(|w| w.parse().ok()).collect()
        };
        // slots, bridged, unbridged, refuse, anonymous; forward, convert,
        // user, kept-out.
        assert_eq!(row("One"), [6, 1, 2, 2, 1, 1, 1, 0, 2]);
        assert_eq!(row("Two"), [3, 0, 1, 0, 2, 0, 0, 1, 0]);
        assert_eq!(row("total"), [9, 1, 3, 2, 3, 1, 1, 1, 2]);
        assert_eq!((row("why=needs-c3"), row("why=bridge-objects")), (vec![1], vec![1]));
        assert!(report.contains("1 unbridged); callback layouts: 0; struct layouts: 0"));
    }

    const EVIDENCE: &str = "docs/m11-evidence/steam-layer";

    /// What `flat-slot-versions.txt` says (its header has the format).
    #[derive(Default)]
    struct Map {
        /// Table name, and whether its slots are the Linux ones.
        tables: Vec<(String, bool)>,
        replaced: Vec<String>,
        /// Table, prefix, version (`None` for `unversioned`).
        prefixes: Vec<(String, String, Option<String>)>,
        /// Table, version, slot, name.
        excepts: Vec<(String, String, u16, String)>,
        /// Table, version, slots.
        longer: Vec<(String, String, u16)>,
        overloads: Vec<String>,
    }

    fn slot_map(text: &str) -> Map {
        let mut map = Map::default();
        for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let w: Vec<&str> = line.split(' ').collect();
            let s = |i: usize| w[i].to_string();
            let known = |t: &str| assert!(map.tables.iter().any(|(k, _)| k == t), "{line}: no such table");
            match w[..] {
                ["table", _, "windows" | "linux"] => map.tables.push((s(1), w[2] == "linux")),
                ["replaced", _, by, _, ..] => {
                    assert!(text.contains(&format!("\ntable {by} ")), "{line}");
                    map.replaced.push(s(1));
                }
                ["map", t, _, _] => {
                    known(t);
                    map.prefixes.push((s(1), s(2), Some(s(3))));
                }
                ["unversioned", t, _, _, ..] => {
                    known(t);
                    map.prefixes.push((s(1), s(2), None));
                }
                ["except", t, _, slot, _, _, ..] => {
                    known(t);
                    map.excepts.push((s(1), s(2), slot.parse().unwrap(), s(4)));
                }
                ["longer", t, _, slots, _, ..] => {
                    known(t);
                    map.longer.push((s(1), s(2), slots.parse().unwrap()));
                }
                ["overloads", _, _, ..] => map.overloads.push(s(1)),
                _ => panic!("flat-slot-versions.txt: {line}"),
            }
        }
        map
    }

    /// The differences between the description and the flat-slot tables that
    /// `map` does not list, and the listed ones that are not there.
    /// `read` gives a table's text.
    fn disagreements(d: &Desc, map: &Map, read: impl Fn(&str) -> String) -> Vec<String> {
        let mut out = Vec::new();
        let (mut excepts, mut longer) = (Vec::new(), Vec::new());
        let mut linux_checked = Vec::new();
        for (table, linux) in &map.tables {
            // Prefix, name, slot (`None` where the reader found none).
            let text = read(table);
            let rows: Vec<(&str, &str, Option<u16>)> = text
                .lines()
                .map(|l| {
                    let w: Vec<&str> = l.split_whitespace().collect();
                    let slot = if w[2] == "?" { None } else { Some(w[2].parse().unwrap()) };
                    (w[0], w[1], slot)
                })
                .collect();
            for (prefix, ..) in &rows {
                let n = map.prefixes.iter().filter(|(t, p, _)| t == table && p == prefix).count();
                if n != 1 {
                    out.push(format!("{table}: {prefix} is mapped {n} times"));
                }
            }
            for (_, prefix, version) in map.prefixes.iter().filter(|(t, ..)| t == table) {
                let rows: Vec<_> = rows.iter().filter(|(p, ..)| p == prefix).collect();
                if rows.is_empty() {
                    out.push(format!("{table}: no rows for {prefix}"));
                }
                let Some(i) = d.interfaces.iter().find(|i| Some(&i.version) == version.as_ref()) else { continue };
                if *linux {
                    linux_checked.push(&i.version);
                }
                let end = rows.iter().filter_map(|r| r.2).max().map_or(0, |s| s + 1);
                if end > i.slots {
                    longer.push((table.clone(), i.version.clone(), end));
                }
                for m in &i.methods {
                    let slot = if *linux { m.linux } else { m.slot };
                    if !rows.iter().any(|r| r.1 == m.name && r.2 == Some(slot)) {
                        excepts.push((table.clone(), i.version.clone(), m.slot, m.name.clone()));
                    }
                }
            }
        }
        for e in excepts.iter().filter(|e| !map.excepts.contains(e)) {
            out.push(format!("{} {} slot {} {}: not in the table there", e.0, e.1, e.2, e.3));
        }
        for e in map.excepts.iter().filter(|e| !excepts.contains(e)) {
            out.push(format!("except {} {} {} {}: not needed", e.0, e.1, e.2, e.3));
        }
        for l in longer.iter().filter(|l| !map.longer.contains(l)) {
            out.push(format!("{} {}: the table has {} slots", l.0, l.1, l.2));
        }
        for l in map.longer.iter().filter(|l| !longer.contains(l)) {
            out.push(format!("longer {} {} {}: not needed", l.0, l.1, l.2));
        }
        for i in &d.interfaces {
            let moved = i.methods.iter().any(|m| m.linux != m.slot);
            let listed = map.overloads.contains(&i.version);
            if listed != (moved && !linux_checked.contains(&&i.version)) {
                out.push(format!("{}: linux= slots, a Linux table and `overloads` do not fit", i.version));
            }
        }
        out
    }

    /// D1038: every named slot is where the shipped binaries' flat exports
    /// have it, but for the exceptions flat-slot-versions.txt lists.
    #[test]
    fn named_slots_agree_with_the_flat_tables() {
        let root = util::root();
        let dir = root.join(EVIDENCE);
        let d = parse(&util::read(&root.join(INPUT)).unwrap()).unwrap();
        let map = slot_map(&util::read(&dir.join("flat-slot-versions.txt")).unwrap());
        let out = disagreements(&d, &map, |t| util::read(&dir.join(format!("{t}-flat-slots.txt"))).unwrap());
        assert!(out.is_empty(), "{}", out.join("\n"));

        // No table lies unused.
        for f in std::fs::read_dir(&dir).unwrap() {
            let f = f.unwrap().file_name().into_string().unwrap();
            if let Some(t) = f.strip_suffix("-flat-slots.txt") {
                let used = map.tables.iter().any(|(k, _)| k == t);
                assert!(used != map.replaced.iter().any(|k| k == t), "{f} is neither a table nor replaced");
            }
        }
    }

    #[test]
    fn a_wrong_slot_or_a_stale_exception_is_found() {
        let d = parse(
            "interface Foo001 3\n\
             0 GetFloat forward void linux=1\n\
             1 GetInt forward void linux=0\n\
             2 Run forward void\n",
        )
        .unwrap();
        let windows = "SteamFoo GetFloat 0\nSteamFoo GetInt 1\n";
        let check = |map: &str, windows: &str, linux: &str| {
            disagreements(&d, &slot_map(map), |t| if t == "win" { windows.into() } else { linux.into() })
        };
        let base = "table win windows\nmap win SteamFoo Foo001\n";
        let good = format!("{base}except win Foo001 2 Run no flat export\noverloads Foo001 no Linux table\n");
        assert_eq!(check(&good, windows, ""), [""; 0]);
        // Not listed: the slot without a row, and the linux= slots.
        assert_eq!(check(base, windows, "").len(), 2);
        // A stale exception, a swapped pair, a longer table, an unknown prefix.
        assert_eq!(check(&good, "SteamFoo GetFloat 0\nSteamFoo GetInt 1\nSteamFoo Run 2\n", "").len(), 1);
        assert_eq!(check(&good, "SteamFoo GetFloat 1\nSteamFoo GetInt 0\n", "").len(), 2);
        assert_eq!(check(&good, &format!("{windows}SteamFoo New 3\n"), "").len(), 1);
        assert_eq!(check(&good, &format!("{windows}SteamBar New 0\n"), "").len(), 1);
        // A Linux table checks the linux= slots instead of the exception.
        let both = format!("{base}except win Foo001 2 Run no flat export\ntable so linux\nmap so SteamFoo Foo001\n");
        assert_eq!(check(&both, windows, "SteamFoo GetFloat 1\nSteamFoo GetInt 0\nSteamFoo Run 2\n"), [""; 0]);
        assert_eq!(check(&both, windows, "SteamFoo GetFloat 0\nSteamFoo GetInt 1\nSteamFoo Run 2\n").len(), 2);
    }
}
