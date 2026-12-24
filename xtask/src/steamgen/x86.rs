//! The 32-bit half of `steam-gen` (D1180): the thunks of the 32-bit
//! `steamclient.dll`, the 32-bit layout of the callbacks with pointers, and the
//! comparison of every layout with a compiler's.
//!
//! A C++ method is `__thiscall` there: `this` in ECX, the arguments on the stack,
//! which the method pops. So a thunk's parameters must be exactly as wide as the
//! method's, where x64 passes every one in eight bytes; that is what the words
//! `i64` and `int` tell apart.

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

use super::{Desc, HEADER, Iface, Method, align, member, past, sized};
use crate::util::{self, Result};

/// The 32-bit Windows layout of a callback with pointers.
#[derive(Debug, PartialEq)]
pub(super) struct Layout {
    pub(super) size: u16,
    /// x64 Windows offset, x86 offset, size on x86, kind.
    pub(super) fields: Vec<(u16, u16, u16, &'static str)>,
}

/// The kind of a pointer member, `None` for every other member.
fn pointer(kind: &str) -> Option<&'static str> {
    match kind {
        "text" => Some("Text"),
        "bgra" => Some("Bgra"),
        _ => None,
    }
}

/// The x86 layout of `members`, `None` when no member is a pointer: 8-byte
/// packing as on x64, so that nothing else differs.
pub(super) fn layout(members: &[&str], structs: &[super::Layout]) -> std::result::Result<Option<Layout>, &'static str> {
    let kinds: Vec<&str> = members.iter().filter_map(|m| m.split_once(':')).map(|(_, k)| k).collect();
    if !kinds.iter().any(|k| pointer(k).is_some()) {
        return Ok(None);
    }
    let (mut w, mut x, mut max) = (0u16, 0u16, 1u16);
    let mut fields = Vec::new();
    for (i, k) in kinds.iter().enumerate() {
        let (kind, count) = match k.split_once('*') {
            Some((k, n)) => (k, n.parse::<u16>().map_err(|_| "bad count")?),
            None => (*k, 1),
        };
        if structs.iter().any(|s| s.name == kind) {
            return Err("a callback with a pointer has no struct member");
        }
        let (size, natural, role) = member(kind).ok_or("unknown member kind")?;
        if role != "Plain" {
            return Err("a callback with a pointer names no other callback");
        }
        if kind == "bgra" && kinds.get(i + 1..i + 3) != Some(&["u32", "u32"]) {
            return Err("a bgra member is followed by its width and height, u32 each");
        }
        let here = if pointer(kind).is_some() { 4 } else { natural };
        let there = if pointer(kind).is_some() { 4 } else { size.checked_mul(count).ok_or("too large")? };
        w = align(w, natural);
        x = align(x, here);
        fields.push((w, x, there, pointer(kind).unwrap_or("Plain")));
        (w, x) = (past(w, size.checked_mul(count).ok_or("too large")?)?, past(x, there)?);
        max = max.max(here);
    }
    Ok(Some(Layout { size: align(x, max), fields }))
}

/// The argument words that are converted on their way to the client: `(argument,
/// Fix)`.
fn fixes(args: &[String]) -> Vec<String> {
    let fix = |(i, w): (usize, &String)| {
        Some(match w.as_str() {
            "handle" => format!("Fix::Handle({i})"),
            "strings" => format!("Fix::Strings({i})"),
            "text-out" => format!("Fix::TextOut({i})"),
            w => match (w.strip_prefix("pointers:"), w.strip_prefix("net-options:")) {
                (Some(n), _) => format!("Fix::Pointers({i}, {n})"),
                (_, Some(n)) => format!("Fix::Options({i}, {n})"),
                _ => return None,
            },
        })
    };
    args.iter().enumerate().filter_map(fix).collect()
}

/// What becomes of the client's answer: `None` for one that is the same there.
fn back(ret: &str) -> Option<String> {
    Some(match ret {
        "text" | "host-path" => "Back::Text".into(),
        "handle" => "Back::Handle".into(),
        w => format!("Back::Data({})", w.strip_prefix("data-")?),
    })
}

/// Whether a line's words can be converted on x86: `conv` is its conversion word,
/// `other` whether the thunk has a path or a pump to see to.
pub(super) fn fits(
    conv: &str,
    (ret, args): &(String, Vec<String>),
    other: bool,
) -> std::result::Result<(), &'static str> {
    let converted = !fixes(args).is_empty() || back(ret).is_some();
    if converted
        && (other || !matches!(conv, "forward" | "refuse" | "unbridged" | "release-request" | "local-file-change"))
    {
        return Err("a handle, text, data, strings, text-out, pointers or net-options word goes on a plain forward");
    }
    for n in args.iter().filter_map(|a| a.strip_prefix("pointers:")) {
        if n.parse::<usize>().ok().and_then(|n| args.get(n)).map(String::as_str) != Some("int") {
            return Err("the count of pointers:<n> is the int argument <n>");
        }
    }
    if args.iter().any(|a| a == "list-response") && ret != "handle" {
        return Err("a list-response method returns the request's handle");
    }
    Ok(())
}

/// The stack words an argument takes.
fn words(d: &Desc, arg: &str) -> usize {
    let bytes = |n: usize| n.div_ceil(4);
    match arg {
        "i64" | "f64" => 2,
        a => match (a.strip_prefix("mem-"), a.strip_prefix("mem:")) {
            (Some(n), _) => bytes(n.parse().unwrap_or(0)),
            (_, Some(name)) => {
                bytes(d.structs.iter().find(|s| s.name == name).map_or(0, |s| usize::from(s.windows_size)))
            }
            _ => 1,
        },
    }
}

/// How many bytes the method pops: its arguments and the hidden pointer of a
/// struct it returns.
#[cfg(test)]
fn popped(d: &Desc, m: &Method) -> usize {
    let hidden = usize::from(m.ret == "SretU64" || sized(&m.ret, "Sret(").is_some());
    4 * (hidden + m.words.1.iter().map(|a| words(d, a)).sum::<usize>())
}

/// A thunk's parameters, and its arguments as the host takes them: every one in
/// eight bytes, a struct by value as its address.
fn params(d: &Desc, args: &[String]) -> (String, String) {
    let (mut p, mut a) = (String::new(), Vec::new());
    for (i, w) in args.iter().enumerate() {
        let (ty, word) = match w.as_str() {
            "i64" => ("u64".into(), format!("a{i}")),
            "f32" => ("f32".into(), format!("u64::from(a{i}.to_bits())")),
            "f64" => ("f64".into(), format!("a{i}.to_bits()")),
            w if w.starts_with("mem") => (format!("Mem<{}>", words(d, w)), format!("a{i}.addr()")),
            _ => ("u32".to_string(), format!("u64::from(a{i})")),
        };
        let _ = write!(p, ", a{i}: {ty}");
        a.push(word);
    }
    (p, a.join(", "))
}

/// One thunk.
fn thunk(d: &Desc, n: usize, slot: u16, m: Option<&Method>) -> String {
    let head = format!("pub extern \"thiscall\" fn s{n}_{slot}(");
    let Some(m) = m else {
        return format!("{head}_this: u32) -> u32 {{\n    unbridged({n}, {slot}) as u32\n}}");
    };
    let (p, a) = params(d, &m.words.1);
    let (ty, wrap): (&str, fn(String) -> String) = match m.ret.as_str() {
        "F32" => ("f32", |c| format!("f32::from_bits({c} as u32)")),
        "U64" if back(&m.words.0).is_none() && m.guest.is_none() => ("u64", |c| c),
        _ => ("u32", |c| format!("{c} as u32")),
    };
    if m.conv == "Unbridged" {
        let p = p.replace(", a", ", _a");
        return format!("{head}_this: u32{p}) -> {ty} {{\n    {}\n}}", wrap(format!("unbridged({n}, {slot})")));
    }
    let call = |f: &str| format!("{f}({n}, {slot}, u64::from(this), &[{a}])");
    if m.ret == "SretU64" {
        return format!(
            "{head}this: u32, ret: u32{p}) -> u32 {{\n    sret({n}, {slot}, u64::from(this), u64::from(ret), &[{a}]) as u32\n}}"
        );
    }
    if let Some(size) = sized(&m.ret, "Sret(") {
        return format!(
            "{head}this: u32, ret: u32{p}) -> u32 {{\n    sret_struct({n}, {slot}, u64::from(this), u64::from(ret), {size}, &[{a}]) as u32\n}}"
        );
    }
    let fixes = fixes(&m.words.1);
    let back = back(&m.words.0);
    let body = if let Some(kinds) = m.pump {
        format!("forward_pump({n}, {slot}, u64::from(this), {kinds}, &[{a}])")
    } else if m.ret.starts_with("Interface(") || m.ret.starts_with("Object(") {
        call("interface")
    } else if !fixes.is_empty() || back.is_some() {
        let back = back.unwrap_or("Back::Value".into());
        format!("convert({n}, {slot}, u64::from(this), &[{a}], &[{}], {back})", fixes.join(", "))
    } else {
        call(match m.conv {
            "NetConfigSet" => "net_config_set",
            "NetConfigGet" => "net_config_get",
            _ if m.args.iter().any(|a| a.starts_with("PathIn")) => "forward_paths",
            _ => m.guest.unwrap_or("forward"),
        })
    };
    format!("{head}this: u32{p}) -> {ty} {{\n    {}\n}}", wrap(body))
}

pub(super) fn render_thunks(d: &Desc) -> String {
    let mut s = format!("// {HEADER}\n");
    s.push_str(
        "//! The vtable thunks and the unbridged exports of the 32-bit\n\
         //! steamclient.dll (D1180): `__thiscall`, each with parameters as wide as\n\
         //! its method's.\n\n\
         #![allow(non_snake_case, clippy::too_many_arguments)]\n\n\
         use steam_abi::client_call;\n\n\
         use crate::x86::{\n    \
         Back, Fix, Mem, allocate_message, convert, net_config_get, net_config_set, receive_messages, send_messages,\n\
         };\n\
         use crate::{\n    \
         callback_check, destroy_object, forward, forward_paths, forward_pump, interface, release_pipe, sret,\n    \
         sret_struct, stub_export, unbridged, unbridged_export,\n\
         };\n\n",
    );
    let method = |i: &'_ Iface, slot: u16| i.methods.iter().position(|m| m.slot == slot);
    for (n, i) in d.interfaces.iter().enumerate() {
        let _ = writeln!(s, "// {} ({n})\n", i.version);
        for slot in 0..i.slots {
            s.push_str(&thunk(d, n, slot, method(i, slot).map(|m| &i.methods[m])));
            s.push_str("\n\n");
        }
    }
    s.push_str(&super::render_thunk_table(d));
    s.push_str(&super::render_exports(d));
    s
}

/// The callbacks with pointers, for the table.
pub(super) fn render_callbacks(d: &Desc) -> String {
    let mut s = "\npub static X86_CALLBACKS: &[x86::Callback] = &[\n".to_string();
    for (id, l) in d.callbacks.iter().filter_map(|(id, l)| Some((id, l.x86.as_ref()?))) {
        let _ = writeln!(s, "    x86::Callback {{ id: {id}, size: {}, fields: &[", l.size);
        for (x64, x86, size, kind) in &l.fields {
            let _ =
                writeln!(s, "        x86::Field {{ x64: {x64}, x86: {x86}, size: {size}, kind: x86::Kind::{kind} }},");
        }
        s.push_str("    ] },\n");
    }
    s.push_str("];\n");
    s
}

// ------------------------------------------------------------- a compiler's layouts

/// A target's compiler triple, its packing, and the size and member offsets the
/// generator gives a struct there.
type Target = (&'static str, u16, fn(&super::Layout) -> (u16, Vec<u16>));

const TARGETS: [Target; 3] = [
    ("x86_64-w64-mingw32", 8, |l| (l.windows_size, l.fields.iter().map(|f| f.0).collect())),
    ("i686-w64-mingw32", 8, |l| match &l.x86 {
        Some(x) => (x.size, x.fields.iter().map(|f| f.1).collect()),
        None => (l.windows_size, l.fields.iter().map(|f| f.0).collect()),
    }),
    ("x86_64-unknown-linux-gnu", 4, |l| (l.linux_size, l.fields.iter().map(|f| f.1).collect())),
];

/// The structs in C++, each with what the generator says of it on `target`.
fn declarations(d: &Desc, (_, pack, says): &Target) -> String {
    let mut s = String::from("#pragma pack(push, 1)\nstruct steamid { unsigned char id[8]; };\n#pragma pack(pop)\n");
    let _ = writeln!(s, "#pragma pack(push, {pack})");
    for l in d.structs.iter().chain(d.callbacks.iter().map(|(_, l)| l)) {
        let (size, offsets) = says(l);
        let mut checks = format!("static_assert(sizeof({}) == {size}, \"size\");\n", l.name);
        let _ = writeln!(s, "struct {} {{", l.name);
        let mut field = 0;
        for (i, m) in l.members.iter().enumerate() {
            let kind = m.split_once(':').map_or("", |(_, k)| k);
            let (kind, count) = kind.split_once('*').map_or((kind, String::new()), |(k, n)| (k, format!("[{n}]")));
            let ty = match kind {
                "u8" => "unsigned char",
                "bool" => "bool",
                "i16" => "short",
                "u16" => "unsigned short",
                "i32" | "enum" | "callback-id" => "int",
                "u32" | "callback-size" => "unsigned",
                "f32" => "float",
                "f64" => "double",
                "u64" => "unsigned long long",
                "i64" => "long long",
                "text" | "bgra" => "const char *",
                name => name,
            };
            let _ = writeln!(s, "    {ty} m{i}{count};");
            let _ =
                writeln!(checks, "static_assert(__builtin_offsetof({}, m{i}) == {}, \"{m}\");", l.name, offsets[field]);
            // A struct member is its own fields in the generator's list.
            field += d.structs.iter().find(|s| s.name == kind).map_or(1, |s| s.fields.len());
        }
        let _ = writeln!(s, "}};\n{checks}");
    }
    s.push_str("#pragma pack(pop)\n");
    s
}

/// `--layouts`: compile the structs for the three targets with llvm-mingw's
/// clang, which must be on PATH, with an assertion for every size and offset.
pub(super) fn check_layouts(dir: &Path, d: &Desc) -> Result<()> {
    for t in &TARGETS {
        let file = dir.join(format!("layouts-{}.cpp", t.0));
        util::write(&file, &declarations(d, t))?;
        let out = Command::new("clang")
            .args(["-target", t.0, "-fsyntax-only", "-std=c++17", "-Wall", "-Werror", "-nostdinc"])
            .arg(&file)
            .output()
            .map_err(|e| format!("clang (llvm-mingw's, on PATH): {e}"))?;
        if !out.status.success() {
            return Err(format!("{}: {}", t.0, String::from_utf8_lossy(&out.stderr)));
        }
        println!("steam-gen: {}: {} structs as the compiler lays them out", t.0, d.structs.len() + d.callbacks.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{INPUT, parse};
    use super::*;

    /// The thunks' own widths, and what is converted (D1180).
    #[test]
    fn the_thunks_are_as_wide_as_their_methods() {
        let d = parse(
            "struct Loc_t a:enum b:u64\n\
             interface A 12\n\
             0 Kick forward bool i64 int u16 social\n\
             1 Id forward sret-u64\n\
             2 Place forward sret-20 i64 mem-20 bool\n\
             3 Rate forward f32 i64 f32 f64\n\
             4 Name forward text i64\n\
             5 Loc forward u64 mem:Loc_t ptr int\n\
             6 List forward handle int pointers:2 int list-response\n\
             7 Drop release-request void handle\n\
             8 Tags forward bool i64 strings text-out\n\
             9 Item forward data-372 handle int\n\
             10 Later unbridged bool i64 f64 why=planned\n",
        )
        .unwrap();
        let thunks = render_thunks(&d);
        for want in [
            "fn s0_0(this: u32, a0: u64, a1: u32, a2: u32) -> u32 {\n    forward(0, 0, u64::from(this), &[a0, u64::from(a1), u64::from(a2)]) as u32\n}",
            "fn s0_1(this: u32, ret: u32) -> u32 {\n    sret(0, 1, u64::from(this), u64::from(ret), &[]) as u32\n}",
            "fn s0_2(this: u32, ret: u32, a0: u64, a1: Mem<5>, a2: u32) -> u32 {\n    sret_struct(0, 2, u64::from(this), u64::from(ret), 20, &[a0, a1.addr(), u64::from(a2)]) as u32",
            "fn s0_3(this: u32, a0: u64, a1: f32, a2: f64) -> f32 {\n    f32::from_bits(forward(0, 3, u64::from(this), &[a0, u64::from(a1.to_bits()), a2.to_bits()]) as u32)\n}",
            "fn s0_4(this: u32, a0: u64) -> u32 {\n    convert(0, 4, u64::from(this), &[a0], &[], Back::Text) as u32\n}",
            "fn s0_5(this: u32, a0: Mem<4>, a1: u32, a2: u32) -> u64 {\n    forward(0, 5, ",
            "&[Fix::Pointers(1, 2)], Back::Handle) as u32",
            "&[Fix::Handle(0)], Back::Value) as u32",
            "&[Fix::Strings(1), Fix::TextOut(2)], Back::Value) as u32",
            "&[Fix::Handle(0)], Back::Data(372)) as u32",
            "fn s0_10(_this: u32, _a0: u64, _a1: f64) -> u32 {\n    unbridged(0, 10) as u32\n}",
            "fn s0_11(_this: u32) -> u32 {\n    unbridged(0, 11) as u32\n}",
        ] {
            assert!(thunks.contains(want), "{want}\n{thunks}");
        }
        let pops: Vec<usize> = d.interfaces[0].methods.iter().map(|m| popped(&d, m)).collect();
        assert_eq!(pops, [16, 4, 4 + 8 + 20 + 4, 8 + 4 + 8, 8, 16 + 8, 16, 4, 16, 8, 16]);
        for bad in [
            "forward void pointers:1 u16",
            "forward void pointers int",
            "forward handle path-in",
            "forward text path-in",
            "forward data-0",
            "forward void strings pump",
            "forward u64 int list-response",
            "cancel-query void handle",
            "net-receive i32 pointers:1 int",
        ] {
            assert!(parse(&format!("interface A 1\n0 X {bad}\n")).is_err(), "{bad}");
        }
    }

    /// The callbacks with pointers, and only those, have a layout of their own.
    #[test]
    fn pointers_move_what_follows() {
        let d = parse(
            "callback 5 Paint_t a:u32 b:bgra w:u32 h:u32\n\
             callback 6 Text_t a:bool b:text c:u64 d:text e:bool\n\
             callback 7 Plain_t a:u32 b:u64\n",
        )
        .unwrap();
        let x = |n: usize| d.callbacks[n].1.x86.as_ref();
        let paint = x(0).unwrap();
        assert_eq!(paint.fields, [(0, 0, 4, "Plain"), (8, 4, 4, "Bgra"), (16, 8, 4, "Plain"), (20, 12, 4, "Plain")]);
        assert_eq!(paint.size, 16);
        let text = x(1).unwrap();
        assert_eq!(
            text.fields.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>(),
            [(0, 0), (8, 4), (16, 8), (24, 16), (32, 20)]
        );
        assert_eq!(text.size, 24);
        assert!(x(2).is_none());
        for bad in ["a:bgra", "a:bgra w:u32", "a:text*2 b:Paint_t", "a:text b:callback-id c:callback-size"] {
            assert!(parse(&format!("callback 5 A {bad}\n")).is_err(), "{bad}");
        }
        assert!(parse("struct A a:text\n").is_err(), "an argument struct is the same on both Windows");
    }

    /// Every method pops what the method of Valve's 32-bit steamclient.dll at its
    /// slot pops, but for the exceptions the evidence file names.
    #[test]
    fn the_thunks_pop_what_valves_do() {
        let root = util::root();
        let d = parse(&util::read(&root.join(INPUT)).unwrap()).unwrap();
        let text = util::read(&root.join("docs/m11-evidence/steam-layer/steamclient32-pops.txt")).unwrap();
        let mut seen = Vec::new();
        let mut wrong = Vec::new();
        for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let w: Vec<&str> = line.split_whitespace().collect();
            let Some(i) = d.interfaces.iter().find(|i| i.version == w[0]) else { panic!("{}: not described", w[0]) };
            seen.push(w[0]);
            assert_eq!(w.len() - 1, usize::from(i.slots), "{}", w[0]);
            for m in &i.methods {
                let valve = w[1 + usize::from(m.slot)];
                if valve != "-" && valve != popped(&d, m).to_string() {
                    wrong.push(format!("{} {} {}: {} there, {} here", w[0], m.slot, m.name, valve, popped(&d, m)));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        for i in &d.interfaces {
            let listed = seen.contains(&i.version.as_str()) || text.contains(&format!("# no table: {}\n", i.version));
            assert!(listed, "{}", i.version);
        }
    }
}
