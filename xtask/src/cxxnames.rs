//! `cxx-names`: the x86 names of a guest DLL's C++ functions (D1175).
//!
//! msvcp140's `exports.def` lists the names Microsoft's x64 compiler gives
//! the C++ library's members. Its x86 compiler gives the same declarations
//! other names: pointers lose the `E` of `__ptr64`, non-static members are
//! `__thiscall` (`E`) instead of `__cdecl` (`A`), `size_t` is `unsigned int`
//! (`I`) instead of `unsigned __int64` (`_K`), and the digits that refer
//! back to an earlier argument count again. This module reads each x64 name
//! by the grammar of the decoration, writes the x86 one, and commits the
//! pairs as `guest-dlls/<dll>/exports.x86.tsv`, with the calling convention,
//! the result and the arguments the name states. guest-build generates the
//! x86 entry of each function from that table, and check-guest-binaries
//! holds the table to `exports.def` and the built DLL to the table, so
//! neither list can drift. The functions whose names say nothing (the C
//! exports, and what the DLL only puts in its vftables and exception
//! records) are in the DLL's hand-written `signatures.x86.def`, which
//! guest-build reads too.
//!
//! What an x64 name does not say is given here: which `unsigned __int64`
//! is a `size_t` ([`SIZE_T`]), which callback is `__stdcall`
//! ([`STDCALL_CALLBACK`]), the size of each class passed by value
//! ([`CLASS_BYTES`]), and which classes have a virtual base
//! ([`VIRTUAL_BASE`]).

use std::path::Path;

use crate::defs;
use crate::util::{self, Result};

/// The guest DLL crates that export C++ names and have an x86 build.
pub const DLLS: [&str; 1] = ["msvcp140"];

/// The table's file name, next to the DLL's `exports.def`.
pub const TABLE: &str = "exports.x86.tsv";

/// The exports whose `unsigned __int64` is a `size_t` in the declaration
/// (`xlocale`, `xfacet`): `unsigned int` on x86. Every other `_K` is an
/// `unsigned long long` or a `uint64_t` on both.
const SIZE_T: &[&str] = &[
    "??0facet@locale@std@@",
    "??0?$codecvt@",
    "??Bid@locale@std@@",
    "?_Getcat@",
    "?_Locimp_Addfac@",
    "?_Addfac@_Locimp@",
];

/// The exports that take a `__stdcall` function (`_Execute_once`'s callback,
/// a `PINIT_ONCE_FN`; `<mutex>`): `A` on x64, `G` on x86.
const STDCALL_CALLBACK: &[&str] = &["?_Execute_once@std@@"];

/// The x86 size of each class an export takes by value: the caller copies
/// it onto the stack (x64 passes its address).
const CLASS_BYTES: &[(&str, u32)] =
    &[("?$fpos@", 24), ("?$ostreambuf_iterator@", 8), ("exception_ptr@", 8), ("?$function@", 40)];

/// The classes with a virtual base: their constructors take one more `int`
/// after the declared arguments, whether the object is the most derived.
const VIRTUAL_BASE: &[&str] = &["??0?$basic_ostream@", "??0?$basic_istream@", "??0?$basic_iostream@"];

/// How an x86 export is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Not a function.
    Data,
    /// A free function or a static member; the caller pops.
    Cdecl,
    /// A non-static member: `this` in ECX, the callee pops the rest.
    Thiscall,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Data => "data",
            Kind::Cdecl => "cdecl",
            Kind::Thiscall => "thiscall",
        }
    }
}

/// What an argument or a result is on x86.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Void,
    /// A pointer, a reference or a `size_t`.
    Pointer,
    /// `int`, `long` or an enumeration.
    Int,
    /// `unsigned int` or `unsigned long`.
    Unsigned,
    /// `char`, `unsigned char` or `bool`: the upper 24 bits of its stack
    /// slot are undefined.
    Byte,
    /// `wchar_t` or `unsigned short`, likewise.
    Half,
    /// `short`, likewise.
    Short,
    /// A 64-bit integer.
    Long,
    Float,
    /// `double` or `long double`.
    Double,
    /// A class of this many bytes, 0 when [`CLASS_BYTES`] lacks it.
    Class(u32),
}

impl Value {
    /// The bytes of an argument on the stack.
    fn bytes(self) -> u32 {
        match self {
            Value::Void => 0,
            Value::Long | Value::Double => 8,
            Value::Class(n) => n,
            _ => 4,
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Value::Void => "void",
            Value::Pointer => "ptr",
            Value::Int => "int",
            Value::Unsigned => "uint",
            Value::Byte => "byte",
            Value::Half => "half",
            Value::Short => "short",
            Value::Long => "long",
            Value::Float => "float",
            Value::Double => "double",
            Value::Class(n) => return write!(f, "{n}"),
        })
    }
}

/// One function or data object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    pub x64: String,
    pub x86: String,
    pub kind: Kind,
    pub result: Value,
    /// Its arguments but `this`: the address of a class result first.
    pub args: Vec<Value>,
}

impl Export {
    /// The bytes of the arguments on the x86 stack (`this` is in ECX).
    pub fn bytes(&self) -> u32 {
        self.args.iter().map(|a| a.bytes()).sum()
    }
}

/// An argument or result type: its x86 decoration and what it is.
#[derive(Clone, Debug)]
struct Type {
    text: String,
    value: Value,
}

/// A reader of one x64 name.
struct Reader<'a> {
    s: &'a [u8],
    i: usize,
    /// The name fragments so far, for the digits that refer to them.
    names: Vec<String>,
    /// The argument types longer than one character, in both decorations:
    /// what a digit in an argument list means on each side.
    args64: Vec<Type>,
    args32: Vec<String>,
    size_t: bool,
    stdcall_callback: bool,
}

impl Reader<'_> {
    fn err<T>(&self, what: &str) -> Result<T> {
        Err(format!("{}: {what} at {}", String::from_utf8_lossy(self.s), self.i))
    }

    fn peek(&self) -> u8 {
        self.s.get(self.i).copied().unwrap_or(0)
    }

    fn next(&mut self) -> u8 {
        let c = self.peek();
        self.i += 1;
        c
    }

    fn eat(&mut self, text: &str) -> bool {
        let found = self.s[self.i.min(self.s.len())..].starts_with(text.as_bytes());
        if found {
            self.i += text.len();
        }
        found
    }

    fn remember(&mut self, name: &str) {
        if self.names.len() < 10 && !self.names.iter().any(|n| n == name) {
            self.names.push(name.to_string());
        }
    }

    /// `name@`, the `@` included.
    fn fragment(&mut self) -> Result<String> {
        let rest = &self.s[self.i..];
        let Some(end) = rest.iter().position(|&c| c == b'@') else { return self.err("unended name") };
        if end == 0 || !rest[..end].iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_') {
            return self.err("not a name");
        }
        self.i += end + 1;
        Ok(String::from_utf8_lossy(&rest[..=end]).into_owned())
    }

    /// A qualified name with its closing `@`: its decoration and its first
    /// fragment.
    fn name(&mut self) -> Result<(String, String)> {
        let (mut text, mut first) = (String::new(), None);
        loop {
            let c = self.peek();
            let part = if c == b'@' {
                self.i += 1;
                text.push('@');
                return Ok((text, first.unwrap_or_default()));
            } else if c.is_ascii_digit() {
                self.i += 1;
                text.push(c as char);
                match self.names.get(usize::from(c - b'0')) {
                    Some(n) => n.clone(),
                    None => return self.err("reference to no name"),
                }
            } else {
                let part = if self.eat("?$") { self.template()? } else { self.fragment()? };
                text.push_str(&part);
                self.remember(&part);
                part
            };
            first.get_or_insert(part);
        }
    }

    /// The rest of a template name after `?$`; its references are its own.
    fn template(&mut self) -> Result<String> {
        let names = std::mem::take(&mut self.names);
        let args = (std::mem::take(&mut self.args64), std::mem::take(&mut self.args32));
        let own = self.fragment()?;
        self.remember(&own);
        let mut text = format!("?${own}");
        while self.peek() != b'@' {
            text.push_str(&self.argument()?.text);
        }
        self.i += 1;
        text.push('@');
        self.names = names;
        (self.args64, self.args32) = args;
        Ok(text)
    }

    /// A type outside an argument list, where no digit stands for one.
    fn ty(&mut self) -> Result<Type> {
        let plain = |text: &str, value| Ok(Type { text: text.to_string(), value });
        let c = self.next();
        let basic = |value| plain(&(c as char).to_string(), value);
        match c {
            b'X' => basic(Value::Void),
            b'C' | b'D' | b'E' => basic(Value::Byte),
            b'F' => basic(Value::Short),
            b'G' => basic(Value::Half),
            b'H' | b'J' => basic(Value::Int),
            b'I' | b'K' => basic(Value::Unsigned),
            b'M' => basic(Value::Float),
            b'N' | b'O' => basic(Value::Double),
            b'_' => match self.next() {
                b'N' => plain("_N", Value::Byte),
                b'W' => plain("_W", Value::Half),
                b'J' => plain("_J", Value::Long),
                b'K' if self.size_t => plain("I", Value::Pointer),
                b'K' => plain("_K", Value::Long),
                _ => self.err("unknown basic type"),
            },
            b'P' | b'Q' | b'A' => {
                let c = c as char;
                if self.eat("6") {
                    let f = self.function_type()?;
                    return plain(&format!("{c}6{f}"), Value::Pointer);
                }
                if !self.eat("E") {
                    return self.err("a pointer that is not __ptr64");
                }
                let cv = self.next();
                if !matches!(cv, b'A'..=b'D') {
                    return self.err("unknown pointee qualifier");
                }
                let to = self.ty()?;
                plain(&format!("{c}{}{}", cv as char, to.text), Value::Pointer)
            }
            b'U' | b'V' => {
                let (text, first) = self.name()?;
                let bytes = CLASS_BYTES.iter().find(|(n, _)| first.starts_with(n)).map_or(0, |c| c.1);
                Ok(Type { text: format!("{}{text}", c as char), value: Value::Class(bytes) })
            }
            b'W' if self.eat("4") => {
                let (text, _) = self.name()?;
                plain(&format!("W4{text}"), Value::Int)
            }
            b'$' if self.eat("$A6") => {
                let f = self.function_type()?;
                plain(&format!("$$A6{f}"), Value::Void)
            }
            _ => self.err("unknown type"),
        }
    }

    /// A function type after its `6`: convention, result, arguments, `Z`.
    fn function_type(&mut self) -> Result<String> {
        if !self.eat("A") {
            return self.err("a function type that is not __cdecl");
        }
        let result = self.ty()?.text;
        let (args, _) = self.arguments()?;
        Ok(format!("{}{result}{args}", if self.stdcall_callback { 'G' } else { 'A' }))
    }

    /// One argument: a type, or the digit of an earlier one.
    fn argument(&mut self) -> Result<Type> {
        let c = self.peek();
        let mut t = if c.is_ascii_digit() {
            self.i += 1;
            match self.args64.get(usize::from(c - b'0')) {
                Some(t) => t.clone(),
                None => return self.err("reference to no argument"),
            }
        } else {
            let start = self.i;
            let t = self.ty()?;
            if self.i - start > 1 && self.args64.len() < 10 {
                self.args64.push(t.clone());
            }
            t
        };
        if t.text.len() > 1 {
            match self.args32.iter().position(|a| *a == t.text) {
                Some(n) => t.text = n.to_string(),
                None if self.args32.len() < 10 => self.args32.push(t.text.clone()),
                None => {}
            }
        }
        Ok(t)
    }

    /// An argument list with its `Z` (no exception specification): its
    /// decoration, and each argument.
    fn arguments(&mut self) -> Result<(String, Vec<Value>)> {
        let (mut text, mut values) = (String::new(), Vec::new());
        if self.eat("X") {
            text.push('X');
        } else {
            while !self.eat("@") {
                let t = self.argument()?;
                if t.value.bytes() == 0 {
                    return self.err("a class by value whose size CLASS_BYTES lacks");
                }
                text.push_str(&t.text);
                values.push(t.value);
            }
            text.push('@');
        }
        if !self.eat("Z") {
            return self.err("an argument list without its Z");
        }
        text.push('Z');
        Ok((text, values))
    }
}

/// The x86 form of the x64 name `x64`, which begins with `?`.
pub fn export(x64: &str) -> Result<Export> {
    let listed = |l: &[&str]| l.iter().any(|p| x64.starts_with(p));
    let mut r = Reader {
        s: x64.as_bytes(),
        i: 1,
        names: Vec::new(),
        args64: Vec::new(),
        args32: Vec::new(),
        size_t: listed(SIZE_T),
        stdcall_callback: listed(STDCALL_CALLBACK),
    };
    let mut x86 = String::from("?");
    if r.eat("?") {
        // A constructor, destructor, operator or a special table.
        let op = r.next();
        x86.push('?');
        x86.push(op as char);
        if op == b'_' {
            x86.push(r.next() as char);
        }
    }
    x86.push_str(&r.name()?.0);
    let access = r.next();
    x86.push(access as char);
    let done = |r: &Reader<'_>, x86: String, kind, result, args| {
        if r.i != r.s.len() {
            return r.err("text after the name");
        }
        Ok(Export { x64: x64.to_string(), x86, kind, result, args })
    };
    match access {
        // A static data member or a global: its type and qualifiers.
        b'0'..=b'3' => {
            let t = r.ty()?;
            x86.push_str(&t.text);
            r.eat("E");
            x86.push(r.next() as char);
            return done(&r, x86, Kind::Data, Value::Void, Vec::new());
        }
        // A vftable, for no particular base.
        b'6' => {
            if !r.eat("B@") {
                return r.err("a table that is not a plain vftable");
            }
            x86.push_str("B@");
            return done(&r, x86, Kind::Data, Value::Void, Vec::new());
        }
        _ => {}
    }
    let kind = match access {
        b'A' | b'B' | b'E' | b'F' | b'I' | b'J' | b'M' | b'N' | b'Q' | b'R' | b'U' | b'V' => Kind::Thiscall,
        b'C' | b'D' | b'K' | b'L' | b'S' | b'T' | b'Y' | b'Z' => Kind::Cdecl,
        _ => return r.err("unknown access"),
    };
    if kind == Kind::Thiscall {
        if !r.eat("E") {
            return r.err("a member that is not __ptr64");
        }
        x86.push(r.next() as char);
    }
    if !r.eat("A") {
        return r.err("a function that is not __cdecl");
    }
    x86.push(if kind == Kind::Thiscall { 'E' } else { 'A' });
    let mut args = Vec::new();
    let result = if r.eat("@") {
        x86.push('@');
        // MSVC's constructors return `this`, its destructors nothing.
        if x64.starts_with("??0") { Value::Pointer } else { Value::Void }
    } else {
        if r.eat("?A") {
            x86.push_str("?A");
        }
        let t = r.ty()?;
        x86.push_str(&t.text);
        if matches!(t.value, Value::Class(_)) {
            // Every class these return has a constructor or more than 8
            // bytes, or a member returns it: the caller passes its address
            // first, and the function returns that.
            args.push(Value::Pointer);
            Value::Pointer
        } else {
            t.value
        }
    };
    let (text, values) = r.arguments()?;
    x86.push_str(&text);
    args.extend(values);
    if listed(VIRTUAL_BASE) {
        args.push(Value::Int);
    }
    done(&r, x86, kind, result, args)
}

/// The x86 forms of an `exports.def`'s C++ names, in its order.
fn exports(def: &str) -> Result<Vec<Export>> {
    defs::parse(def).exports.iter().filter(|e| e.name.starts_with('?')).map(|e| export(&e.name)).collect()
}

fn render(dll: &str, exports: &[Export]) -> String {
    let mut s = format!(
        "# The x86 names of {dll}'s C++ exports. Generated from exports.def by `cargo xtask cxx-names`\n\
         # (D1175): do not edit. The x64 name, the x86 name, the convention, the result, and the arguments\n\
         # but `this` (a class result's address first, a class by its bytes).\n"
    );
    for e in exports {
        let args: Vec<String> = e.args.iter().map(Value::to_string).collect();
        s.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", e.x64, e.x86, e.kind.as_str(), e.result, args.join(",")));
    }
    s
}

/// The exports of `dll` as its `exports.def` gives them now.
pub fn table(root: &Path, dll: &str) -> Result<Vec<Export>> {
    exports(&util::read(&root.join("guest-dlls").join(dll).join("exports.def"))?)
}

/// `cxx-names [--check]`: write each DLL's table, or compare it.
pub fn run(root: &Path, check: bool) -> Result<()> {
    for dll in DLLS {
        let path = root.join("guest-dlls").join(dll).join(TABLE);
        let table = table(root, dll)?;
        let text = render(dll, &table);
        if !check {
            util::write(&path, &text)?;
        } else if util::read(&path)? != text {
            return Err(format!("{} is out of date: run `cargo xtask cxx-names`", path.display()));
        }
        println!("{}: {} C++ names", path.display(), table.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The x86 name and the signature of an x64 name.
    fn x86(x64: &str) -> (String, String) {
        let e = export(x64).unwrap();
        let args: Vec<String> = e.args.iter().map(Value::to_string).collect();
        (e.x86.clone(), format!("{} {}({}) {}", e.kind.as_str(), e.result, args.join(","), e.bytes()))
    }

    #[track_caller]
    fn same(x64: &str, name: &str, signature: &str) {
        assert_eq!(x86(x64), (name.to_string(), signature.to_string()));
    }

    /// The names clang gives the same declarations for
    /// `i686-pc-windows-msvc` (the `m11_wow64_msvcp140*` guest programs link
    /// against them), and Microsoft's x86 DLL exports.
    #[test]
    fn a_member_is_thiscall_and_its_pointers_lose_the_e() {
        same(
            "?setbuf@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAPEAV12@PEAD_J@Z",
            "?setbuf@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MAEPAV12@PAD_J@Z",
            "thiscall ptr(ptr,long) 12",
        );
        same(
            "?always_noconv@codecvt_base@std@@QEBA_NXZ",
            "?always_noconv@codecvt_base@std@@QBE_NXZ",
            "thiscall byte() 0",
        );
        same("??1facet@locale@std@@MEAA@XZ", "??1facet@locale@std@@MAE@XZ", "thiscall void() 0");
    }

    #[test]
    fn a_static_member_and_a_free_function_stay_cdecl() {
        same("?_Syserror_map@std@@YAPEBDH@Z", "?_Syserror_map@std@@YAPBDH@Z", "cdecl ptr(int) 4");
        same(
            "?_Init@locale@std@@CAPEAV_Locimp@12@_N@Z",
            "?_Init@locale@std@@CAPAV_Locimp@12@_N@Z",
            "cdecl ptr(byte) 4",
        );
        same(
            "?_Raise_handler@std@@3P6AXAEBVexception@stdext@@@ZEA",
            "?_Raise_handler@std@@3P6AXABVexception@stdext@@@ZA",
            "data void() 0",
        );
    }

    /// `size_t` is one character on x86, which no digit refers to; an
    /// `unsigned __int64` stays two.
    #[test]
    fn references_count_again() {
        same("?_MP_Mul@std@@YAXQEA_K_K1@Z", "?_MP_Mul@std@@YAXQA_K_K1@Z", "cdecl void(ptr,long,long) 20");
        same(
            "?_Locimp_Addfac@_Locimp@locale@std@@CAXPEAV123@PEAVfacet@23@_K@Z",
            "?_Locimp_Addfac@_Locimp@locale@std@@CAXPAV123@PAVfacet@23@I@Z",
            "cdecl void(ptr,ptr,ptr) 12",
        );
        same(
            "?_Execute_once@std@@YAHAEAUonce_flag@1@P6AHPEAX1PEAPEAX@Z1@Z",
            "?_Execute_once@std@@YAHAAUonce_flag@1@P6GHPAX1PAPAX@Z1@Z",
            "cdecl int(ptr,ptr,ptr) 12",
        );
    }

    /// A class argument is its bytes, a class result its address.
    #[test]
    fn classes_by_value_have_a_size() {
        same(
            "?seekpos@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA?AV?$fpos@U_Mbstatet@@@2@V32@H@Z",
            "?seekpos@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MAE?AV?$fpos@U_Mbstatet@@@2@V32@H@Z",
            "thiscall ptr(ptr,24,int) 32",
        );
        assert!(export("?f@@YAXVunknown@@@Z").is_err());
        assert!(export("?f@@YAXPAD@Z").is_err(), "an x86 name is not an x64 one");
    }

    /// The hidden "most derived" flag of a constructor with a virtual base.
    #[test]
    fn a_virtual_base_adds_an_argument() {
        same(
            "??0?$basic_iostream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z",
            "??0?$basic_iostream@DU?$char_traits@D@std@@@std@@QAE@PAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z",
            "thiscall ptr(ptr,int) 8",
        );
    }

    #[test]
    fn the_committed_tables_are_current() {
        run(&util::root(), true).unwrap();
    }
}
