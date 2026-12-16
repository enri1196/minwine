//! The undecorated name of an RTTI type string, what
//! `__std_type_info_name` stores in a `type_info` (D897).
//!
//! The input is a `TypeDescriptor` name without its leading `.`, in
//! Microsoft's decorated-name grammar for types: the builtin codes (`H`
//! int, `_J` __int64, ...), `?AV`/`?AU`/`?AT`/`?AW4` class, struct, union
//! and enum names (fragments ending in `@`, outermost last, `@` closing the
//! name, `0`-`9` naming an earlier fragment), templates (`?$name@args@`),
//! pointers and references (`P`/`Q`/`R`/`S`/`A`/`B`, `E` for `__ptr64`,
//! then the pointee's `A`-`D` cv), function types and pointers (`6`, a
//! calling convention, the return type and the parameters), arrays
//! (`$$BY`) and `std::nullptr_t` (`$$T`). The text follows Windows' as r3
//! shows it (`int`, `class foo`, `char * __ptr64`, `struct ns::bar`, `enum
//! color`, `void (__cdecl*)(void)`, `class std::vector<int,class
//! std::allocator<int> >`); the other forms are spelled the same way
//! (inferred). A name outside this grammar gives `None`; the caller then
//! stores the decorated name without its `.` (D897, inferred).

/// The longest text built for one type.
const CAP: usize = 512;

/// A text of at most [`CAP`] bytes, without an allocator.
#[derive(Clone, Copy)]
struct Text {
    b: [u8; CAP],
    n: usize,
}

impl Text {
    fn new() -> Self {
        Text { b: [0; CAP], n: 0 }
    }

    fn of(s: &[u8]) -> Option<Self> {
        let mut t = Text::new();
        t.put(s)?;
        Some(t)
    }

    fn put(&mut self, s: &[u8]) -> Option<()> {
        let end = self.n.checked_add(s.len()).filter(|&e| e <= CAP)?;
        self.b[self.n..end].copy_from_slice(s);
        self.n = end;
        Some(())
    }

    fn get(&self) -> &[u8] {
        &self.b[..self.n]
    }

    fn last(&self) -> Option<u8> {
        self.n.checked_sub(1).map(|i| self.b[i])
    }
}

/// Up to ten earlier texts `0`-`9` name.
struct Refs {
    t: [Text; 10],
    n: usize,
}

impl Refs {
    fn new() -> Self {
        Refs { t: [Text::new(); 10], n: 0 }
    }

    fn add(&mut self, s: &Text) {
        if self.n < 10 && !self.t[..self.n].iter().any(|x| x.get() == s.get()) {
            self.t[self.n] = *s;
            self.n += 1;
        }
    }

    fn at(&self, i: usize) -> Option<Text> {
        (i < self.n).then(|| self.t[i])
    }
}

/// The deepest nesting followed (templates, pointers, functions).
const DEPTH: u32 = 16;

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: u32,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }

    fn eat(&mut self, p: &[u8]) -> bool {
        if self.s[self.i..].starts_with(p) {
            self.i += p.len();
            true
        } else {
            false
        }
    }

    fn enter(&mut self) -> Option<()> {
        self.depth += 1;
        (self.depth <= DEPTH).then_some(())
    }

    /// A number: `0`-`9` for 1 to 10, else hex digits `A`-`P` ending in
    /// `@`; `?` first for a negative one.
    fn number(&mut self) -> Option<i64> {
        let neg = self.eat(b"?");
        let c = self.next()?;
        let v = if c.is_ascii_digit() {
            i64::from(c - b'0') + 1
        } else {
            let mut v: i64 = 0;
            let mut c = c;
            loop {
                if c == b'@' {
                    break;
                }
                if !(b'A'..=b'P').contains(&c) {
                    return None;
                }
                v = v.checked_mul(16)?.checked_add(i64::from(c - b'A'))?;
                c = self.next()?;
            }
            v
        };
        Some(if neg { -v } else { v })
    }

    /// A simple fragment: the bytes to the next `@`.
    fn ident(&mut self) -> Option<Text> {
        let start = self.i;
        while self.peek()? != b'@' {
            let c = self.next()?;
            if !(c.is_ascii_alphanumeric() || c == b'_' || c == b'$') {
                return None;
            }
        }
        let t = Text::of(&self.s[start..self.i])?;
        self.i += 1;
        (t.n > 0).then_some(t)
    }

    /// A qualified name: fragments up to the closing `@`, printed
    /// outermost first, joined by `::`.
    fn name(&mut self, refs: &mut Refs) -> Option<Text> {
        let mut parts: [Text; 8] = [Text::new(); 8];
        let mut k = 0;
        loop {
            if self.eat(b"@") {
                break;
            }
            if k == parts.len() {
                return None;
            }
            let c = self.peek()?;
            parts[k] = if c.is_ascii_digit() {
                self.i += 1;
                refs.at(usize::from(c - b'0'))?
            } else if self.eat(b"?$") {
                let t = self.template()?;
                refs.add(&t);
                t
            } else if self.eat(b"?A") {
                // An anonymous namespace: `?A0x<hex>@`.
                self.ident()?;
                Text::of(b"`anonymous namespace'")?
            } else if c == b'?' {
                return None;
            } else {
                let t = self.ident()?;
                refs.add(&t);
                t
            };
            k += 1;
        }
        if k == 0 {
            return None;
        }
        let mut out = Text::new();
        for (j, p) in parts[..k].iter().rev().enumerate() {
            if j > 0 {
                out.put(b"::")?;
            }
            out.put(p.get())?;
        }
        Some(out)
    }

    /// `?$` already read: the template's name, then its arguments to the
    /// closing `@`, each argument list with its own fragments.
    fn template(&mut self) -> Option<Text> {
        self.enter()?;
        let mut out = self.ident()?;
        out.put(b"<")?;
        let mut refs = Refs::new();
        let mut first = true;
        while !self.eat(b"@") {
            if !first {
                out.put(b",")?;
            }
            first = false;
            if self.eat(b"$0") {
                let v = self.number()?;
                put_int(&mut out, v)?;
            } else {
                let t = self.ty(&mut refs, b"", 0)?;
                out.put(t.get())?;
            }
        }
        if out.last() == Some(b'>') {
            out.put(b" ")?;
        }
        out.put(b">")?;
        self.depth -= 1;
        Some(out)
    }

    /// The `A`-`D` cv letter of a pointee or a class return type.
    fn cv(&mut self) -> Option<u8> {
        let c = self.next()?;
        (b'A'..=b'D').contains(&c).then(|| c - b'A')
    }

    /// A type rendered around the declarator `decl` (what stands where a
    /// variable's name would), with `cv` (bit 0 const, bit 1 volatile).
    fn ty(&mut self, refs: &mut Refs, decl: &[u8], cv: u8) -> Option<Text> {
        self.enter()?;
        let c = self.next()?;
        let base: &[u8] = match c {
            b'C' => b"signed char",
            b'D' => b"char",
            b'E' => b"unsigned char",
            b'F' => b"short",
            b'G' => b"unsigned short",
            b'H' => b"int",
            b'I' => b"unsigned int",
            b'J' => b"long",
            b'K' => b"unsigned long",
            b'M' => b"float",
            b'N' => b"double",
            b'O' => b"long double",
            b'X' => b"void",
            b'_' => match self.next()? {
                b'D' => b"__int8",
                b'E' => b"unsigned __int8",
                b'F' => b"__int16",
                b'G' => b"unsigned __int16",
                b'H' => b"__int32",
                b'I' => b"unsigned __int32",
                b'J' => b"__int64",
                b'K' => b"unsigned __int64",
                b'L' => b"__int128",
                b'M' => b"unsigned __int128",
                b'N' => b"bool",
                b'Q' => b"char8_t",
                b'S' => b"char16_t",
                b'U' => b"char32_t",
                b'W' => b"wchar_t",
                _ => return None,
            },
            b'T' | b'U' | b'V' => {
                let kind: &[u8] = match c {
                    b'T' => b"union ",
                    b'U' => b"struct ",
                    _ => b"class ",
                };
                let mut t = Text::of(kind)?;
                let n = self.name(refs)?;
                t.put(n.get())?;
                let out = finish(t, decl, cv)?;
                self.depth -= 1;
                return Some(out);
            }
            b'W' => {
                if self.next()? != b'4' {
                    return None;
                }
                let mut t = Text::of(b"enum ")?;
                let n = self.name(refs)?;
                t.put(n.get())?;
                let out = finish(t, decl, cv)?;
                self.depth -= 1;
                return Some(out);
            }
            b'P' | b'Q' | b'R' | b'S' | b'A' | b'B' => {
                let out = self.pointer(refs, c, decl)?;
                self.depth -= 1;
                return Some(out);
            }
            b'$' => {
                let out = if self.eat(b"$T") {
                    finish(Text::of(b"std::nullptr_t")?, decl, cv)?
                } else if self.eat(b"$Q") {
                    self.pointer(refs, b'Q' | 0x80, decl)?
                } else if self.eat(b"$BY") {
                    self.array(refs, decl)?
                } else if self.eat(b"$A6") {
                    self.function(refs, None, decl)?
                } else {
                    return None;
                };
                self.depth -= 1;
                return Some(out);
            }
            b'Y' => {
                let out = self.array(refs, decl)?;
                self.depth -= 1;
                return Some(out);
            }
            _ => return None,
        };
        let out = finish(Text::of(base)?, decl, cv)?;
        self.depth -= 1;
        Some(out)
    }

    /// `P` pointer, `Q` const pointer, `R` volatile pointer, `S` const
    /// volatile pointer, `A` reference, `B` volatile reference, or (with the
    /// high bit) `$$Q` an rvalue reference; then `E` for `__ptr64`, then
    /// the pointee: a function (`6`), or its cv and type.
    fn pointer(&mut self, refs: &mut Refs, kind: u8, decl: &[u8]) -> Option<Text> {
        let mut d = Text::new();
        d.put(match kind {
            b'A' | b'B' => b"&",
            0xd1 => b"&&",
            _ => b"*",
        })?;
        let ptr64 = self.eat(b"E");
        if ptr64 {
            d.put(b" __ptr64")?;
        }
        if matches!(kind, b'Q' | b'S') {
            d.put(b" const")?;
        }
        if matches!(kind, b'R' | b'S' | b'B') {
            d.put(b" volatile")?;
        }
        if !decl.is_empty() {
            d.put(b" ")?;
            d.put(decl)?;
        }
        if self.eat(b"6") {
            return self.function(refs, Some(d), b"");
        }
        let cv = self.cv()?;
        // A pointer to an array: the declarator in parentheses.
        if self.peek() == Some(b'Y') {
            let mut p = Text::of(b"(")?;
            p.put(d.get())?;
            p.put(b")")?;
            self.i += 1;
            return self.array(refs, p.get());
        }
        self.ty(refs, d.get(), cv)
    }

    /// `Y` already read: the dimension count, the dimensions, the element.
    fn array(&mut self, refs: &mut Refs, decl: &[u8]) -> Option<Text> {
        let n = self.number()?;
        if !(1..=8).contains(&n) {
            return None;
        }
        let mut d = Text::of(decl)?;
        for _ in 0..n {
            d.put(b"[")?;
            let v = self.number()?;
            put_int(&mut d, v)?;
            d.put(b"]")?;
        }
        self.ty(refs, d.get(), 0)
    }

    /// `6` already read: a calling convention, the return type and the
    /// parameters. `ptr` is the declarator of a pointer to the function
    /// (`(__cdecl*)`), `None` for a function type (`__cdecl`).
    fn function(&mut self, refs: &mut Refs, ptr: Option<Text>, decl: &[u8]) -> Option<Text> {
        let cc: &[u8] = match self.next()? {
            b'A' | b'B' => b"__cdecl",
            b'C' | b'D' => b"__pascal",
            b'E' | b'F' => b"__thiscall",
            b'G' | b'H' => b"__stdcall",
            b'I' | b'J' => b"__fastcall",
            b'Q' => b"__vectorcall",
            _ => return None,
        };
        let mut d = Text::new();
        match ptr {
            Some(p) => {
                d.put(b"(")?;
                d.put(cc)?;
                d.put(p.get())?;
                d.put(b")")?;
            }
            None => {
                d.put(cc)?;
                if !decl.is_empty() {
                    d.put(b" ")?;
                    d.put(decl)?;
                }
            }
        }
        // The parameters: `X` alone is (void), `Z` alone (...); else types
        // up to `@`, or up to `Z` for a trailing `...`; then the exception
        // specification `Z`.
        let ret_cv = if self.eat(b"?") { self.cv()? } else { 0 };
        let mut args = Refs::new();
        // The return type is parsed before the parameters but printed
        // around them, so it is read into a separate parser state first.
        let ret_at = self.i;
        let _ = self.ty(&mut Refs::new(), b"", ret_cv)?;
        let mut params = Text::of(b"(")?;
        if self.eat(b"X") {
            params.put(b"void")?;
        } else if self.eat(b"Z") {
            params.put(b"...")?;
        } else {
            let mut first = true;
            loop {
                if self.eat(b"@") {
                    break;
                }
                if self.eat(b"Z") {
                    params.put(b",...")?;
                    break;
                }
                if !first {
                    params.put(b",")?;
                }
                first = false;
                let c = self.peek()?;
                let t = if c.is_ascii_digit() {
                    self.i += 1;
                    args.at(usize::from(c - b'0'))?
                } else {
                    let at = self.i;
                    let t = self.ty(refs, b"", 0)?;
                    if self.i - at > 1 {
                        args.add(&t);
                    }
                    t
                };
                params.put(t.get())?;
            }
        }
        params.put(b")")?;
        // The exception specification: `Z`, none.
        if !self.eat(b"Z") {
            return None;
        }
        let after = self.i;
        d.put(params.get())?;
        // The return type around the declarator and the parameters.
        self.i = ret_at;
        let mut scratch = Refs::new();
        let out = self.ty(&mut scratch, d.get(), ret_cv)?;
        self.i = after;
        Some(out)
    }
}

/// `base` with its cv, then the declarator.
fn finish(mut t: Text, decl: &[u8], cv: u8) -> Option<Text> {
    if cv & 1 != 0 {
        t.put(b" const")?;
    }
    if cv & 2 != 0 {
        t.put(b" volatile")?;
    }
    if !decl.is_empty() {
        t.put(b" ")?;
        t.put(decl)?;
    }
    Some(t)
}

fn put_int(t: &mut Text, v: i64) -> Option<()> {
    let mut buf = [0u8; 24];
    let mut i = buf.len();
    let mut u = v.unsigned_abs();
    loop {
        i -= 1;
        buf[i] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if v < 0 {
        i -= 1;
        buf[i] = b'-';
    }
    t.put(&buf[i..])
}

/// The undecorated text of `decorated` (a `TypeDescriptor` name, its `.`
/// included) into `out`: its length, or `None` when the name is outside the
/// grammar this module reads or the text does not fit.
pub fn type_name(decorated: &[u8], out: &mut [u8]) -> Option<usize> {
    let s = decorated.strip_prefix(b".")?;
    let mut p = Parser { s, i: 0, depth: 0 };
    let mut refs = Refs::new();
    // A class type is `?AV...`: the `?A` before the type code.
    if p.eat(b"?A") {
        // Nothing: the type follows.
    }
    let t = p.ty(&mut refs, b"", 0)?;
    if p.i != s.len() || t.n > out.len() {
        return None;
    }
    out[..t.n].copy_from_slice(t.get());
    Some(t.n)
}

/// The buffer [`type_info_name`] needs for a decorated name of `len`
/// bytes: always enough for either text.
pub fn type_info_name_room(len: usize) -> usize {
    len.max(CAP)
}

/// What `__std_type_info_name` stores (D897): [`type_name`]'s text, or
/// for a name it cannot read (or whose text is longer than this module
/// builds) the decorated name without its leading `.` (inferred). The
/// length, or `None` when `out` is shorter than [`type_info_name_room`].
pub fn type_info_name(decorated: &[u8], out: &mut [u8]) -> Option<usize> {
    if let Some(n) = type_name(decorated, out) {
        return Some(n);
    }
    let raw = decorated.strip_prefix(b".").unwrap_or(decorated);
    let n = raw.len();
    out.get_mut(..n)?.copy_from_slice(raw);
    Some(n)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;

    fn name(d: &str) -> Option<String> {
        let mut out = [0u8; 2048];
        type_name(d.as_bytes(), &mut out).map(|n| String::from_utf8(out[..n].to_vec()).unwrap())
    }

    /// The seven names r3 shows (`typeinfo-plain-*`, D897).
    #[test]
    fn the_r3_names() {
        for (d, t) in [
            (".H", "int"),
            (".?AVfoo@@", "class foo"),
            (".PEAD", "char * __ptr64"),
            (".?AUbar@ns@@", "struct ns::bar"),
            (".?AW4color@@", "enum color"),
            (".P6AXXZ", "void (__cdecl*)(void)"),
            (".?AV?$vector@HV?$allocator@H@std@@@std@@", "class std::vector<int,class std::allocator<int> >"),
        ] {
            assert_eq!(name(d).as_deref(), Some(t), "{d}");
        }
    }

    /// Other forms, spelled as the r3 ones are (inferred).
    #[test]
    fn other_forms() {
        for (d, t) in [
            (".I", "unsigned int"),
            (".E", "unsigned char"),
            (".C", "signed char"),
            (".K", "unsigned long"),
            (".N", "double"),
            (".O", "long double"),
            (".X", "void"),
            ("._J", "__int64"),
            ("._K", "unsigned __int64"),
            ("._N", "bool"),
            ("._W", "wchar_t"),
            ("._S", "char16_t"),
            (".PEBD", "char const * __ptr64"),
            (".QEAH", "int * __ptr64 const"),
            (".PEAPEAD", "char * __ptr64 * __ptr64"),
            (".AEAH", "int & __ptr64"),
            (".PEAVfoo@@", "class foo * __ptr64"),
            (".PEBVfoo@@", "class foo const * __ptr64"),
            (".?ATu@@", "union u"),
            (".?AVc@b@a@@", "class a::b::c"),
            (".?AVinner@outer@@", "class outer::inner"),
            (
                ".?AV?$map@HV?$vector@HV?$allocator@H@std@@@std@@@std@@",
                "class std::map<int,class std::vector<int,class std::allocator<int> > >",
            ),
            (".?AV?$pair@HH@std@@", "class std::pair<int,int>"),
            (".?AV?$array@H$02@std@@", "class std::array<int,3>"),
            (".?AV?$box@$0BA@@@", "class box<16>"),
            (".P6AHH@Z", "int (__cdecl*)(int)"),
            (".P6AXHPEAD@Z", "void (__cdecl*)(int,char * __ptr64)"),
            (".P6AXPEADPEAD@Z", "void (__cdecl*)(char * __ptr64,char * __ptr64)"),
            (".P6AXPEAD0@Z", "void (__cdecl*)(char * __ptr64,char * __ptr64)"),
            (".P6AXHZZ", "void (__cdecl*)(int,...)"),
            (".P6AXZZ", "void (__cdecl*)(...)"),
            (".$$A6AXXZ", "void __cdecl(void)"),
            (".$$BY02H", "int [3]"),
            (".$$BY112H", "int [2][3]"),
            (".PEAY02H", "int (* __ptr64)[3]"),
            (".$$T", "std::nullptr_t"),
            (".$$QEAH", "int && __ptr64"),
            (".?AVfoo@?A0x1234abcd@@", "class `anonymous namespace'::foo"),
            (".?AVfoo@@", "class foo"),
        ] {
            assert_eq!(name(d).as_deref(), Some(t), "{d}");
        }
    }

    /// Names outside the grammar: `None`, and `type_info_name` stores the
    /// decorated name without its dot.
    #[test]
    fn unreadable_names_fall_back() {
        for d in [".", ".Z", ".?AV", ".?AVfoo@", ".P8foo@@EAAXXZ", "H", ".HH", ".?AV?$v@H"] {
            assert_eq!(name(d), None, "{d}");
        }
        let mut out = [0u8; 64];
        let n = type_info_name(b".P8foo@@EAAXXZ", &mut out).unwrap();
        assert_eq!(&out[..n], b"P8foo@@EAAXXZ");
        let n = type_info_name(b".H", &mut out).unwrap();
        assert_eq!(&out[..n], b"int");
        let mut none = [0u8; 0];
        assert_eq!(type_info_name(b".H", &mut none), None);
    }
}
