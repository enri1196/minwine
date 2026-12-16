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
#[derive(Clone, Copy)]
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
    /// Print `__ptr64` (D913: `UNDNAME_NO_MS_KEYWORDS` drops it).
    ptr64: bool,
    /// Print calling conventions (`UNDNAME_NO_MS_KEYWORDS` and
    /// `UNDNAME_NO_ALLOCATION_LANGUAGE` drop them).
    cc: bool,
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
        self.qualified(refs).map(|(t, _)| t)
    }

    /// [`Parser::name`]'s text and its innermost fragment (D913: a
    /// constructor's or destructor's class name).
    fn qualified(&mut self, refs: &mut Refs) -> Option<(Text, Text)> {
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
        Some((out, parts[0]))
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
        if ptr64 && self.ptr64 {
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
        let cc = self.convention()?;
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
                    if !cc.is_empty() {
                        d.put(b" ")?;
                    }
                    d.put(decl)?;
                }
            }
        }
        // The parameters, then the exception specification `Z`.
        let ret_cv = if self.eat(b"?") { self.cv()? } else { 0 };
        // The return type is parsed before the parameters but printed
        // around them, so it is read into a separate parser state first.
        let ret_at = self.i;
        let _ = self.ty(&mut Refs::new(), b"", ret_cv)?;
        let params = self.params(refs)?;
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

    /// A calling convention's letter: its keyword, or nothing when
    /// conventions are not printed (D913).
    fn convention(&mut self) -> Option<&'static [u8]> {
        let cc: &'static [u8] = match self.next()? {
            b'A' | b'B' => b"__cdecl",
            b'C' | b'D' => b"__pascal",
            b'E' | b'F' => b"__thiscall",
            b'G' | b'H' => b"__stdcall",
            b'I' | b'J' => b"__fastcall",
            b'Q' => b"__vectorcall",
            _ => return None,
        };
        Some(if self.cc { cc } else { b"" })
    }

    /// The parameters in parentheses: `X` alone is (void), `Z` alone
    /// (...); else types up to `@`, or up to `Z` for a trailing `...`.
    fn params(&mut self, refs: &mut Refs) -> Option<Text> {
        let mut args = Refs::new();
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
        Some(params)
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
    let mut p = Parser { s, i: 0, depth: 0, ptr64: true, cc: true };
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

// ---------------------------------------------------------------------------
// Whole decorated names (D913): what `__unDName` and `__unDNameEx` print.

/// The longest text [`symbol`] builds.
pub const SYMBOL_CAP: usize = CAP;

/// `UNDNAME_*` flags (`dbghelp.h`) [`symbol`] honours.
pub mod flags {
    /// `UNDNAME_NO_MS_KEYWORDS`: no calling conventions, no `__ptr64`.
    pub const NO_MS_KEYWORDS: u32 = 0x0002;
    /// `UNDNAME_NO_FUNCTION_RETURNS`: no return type.
    pub const NO_FUNCTION_RETURNS: u32 = 0x0004;
    /// `UNDNAME_NO_ALLOCATION_MODEL`: near/far, nothing on x64.
    pub const NO_ALLOCATION_MODEL: u32 = 0x0008;
    /// `UNDNAME_NO_ALLOCATION_LANGUAGE`: no calling conventions.
    pub const NO_ALLOCATION_LANGUAGE: u32 = 0x0010;
    /// `UNDNAME_NO_MS_THISTYPE`: no `__ptr64` after a member's parameters.
    pub const NO_MS_THISTYPE: u32 = 0x0020;
    /// `UNDNAME_NO_CV_THISTYPE`: no `const`/`volatile` there.
    pub const NO_CV_THISTYPE: u32 = 0x0040;
    /// `UNDNAME_NO_ACCESS_SPECIFIERS`: no `public:` and the like.
    pub const NO_ACCESS_SPECIFIERS: u32 = 0x0080;
    /// `UNDNAME_NO_RETURN_UDT_MODEL`: nothing on x64.
    pub const NO_RETURN_UDT_MODEL: u32 = 0x0400;
    /// `UNDNAME_32_BIT_DECODE`: the names read are x64's either way.
    pub const DECODE_32_BIT: u32 = 0x0800;
    /// `UNDNAME_NAME_ONLY`: the qualified name alone.
    pub const NAME_ONLY: u32 = 0x1000;
    /// `UNDNAME_NO_ARGUMENTS`: no parameter list.
    pub const NO_ARGUMENTS: u32 = 0x2000;
    /// `UNDNAME_NO_MEMBER_TYPE`: no `static` or `virtual`.
    pub const NO_MEMBER_TYPE: u32 = 0x0200;
    /// Every flag [`super::symbol`] reads; any other makes it give `None`
    /// (`limit undname-flags`).
    pub const SUPPORTED: u32 = NO_MS_KEYWORDS
        | NO_FUNCTION_RETURNS
        | NO_ALLOCATION_MODEL
        | NO_ALLOCATION_LANGUAGE
        | NO_MS_THISTYPE
        | NO_CV_THISTYPE
        | NO_ACCESS_SPECIFIERS
        | NO_MEMBER_TYPE
        | NO_RETURN_UDT_MODEL
        | DECODE_32_BIT
        | NAME_ONLY
        | NO_ARGUMENTS;
}

/// A special name's code after `??`.
enum Special {
    Ctor,
    Dtor,
    Named(&'static [u8]),
}

/// The operator and special names `?<code>` and `?_<code>` stand for.
fn special(c: u8, under: bool) -> Option<Special> {
    let t: &'static [u8] = match (under, c) {
        (false, b'0') => return Some(Special::Ctor),
        (false, b'1') => return Some(Special::Dtor),
        (false, b'2') => b"operator new",
        (false, b'3') => b"operator delete",
        (false, b'4') => b"operator=",
        (false, b'5') => b"operator>>",
        (false, b'6') => b"operator<<",
        (false, b'7') => b"operator!",
        (false, b'8') => b"operator==",
        (false, b'9') => b"operator!=",
        (false, b'A') => b"operator[]",
        (false, b'C') => b"operator->",
        (false, b'D') => b"operator*",
        (false, b'E') => b"operator++",
        (false, b'F') => b"operator--",
        (false, b'G') => b"operator-",
        (false, b'H') => b"operator+",
        (false, b'I') => b"operator&",
        (false, b'J') => b"operator->*",
        (false, b'K') => b"operator/",
        (false, b'L') => b"operator%",
        (false, b'M') => b"operator<",
        (false, b'N') => b"operator<=",
        (false, b'O') => b"operator>",
        (false, b'P') => b"operator>=",
        (false, b'Q') => b"operator,",
        (false, b'R') => b"operator()",
        (false, b'S') => b"operator~",
        (false, b'T') => b"operator^",
        (false, b'U') => b"operator|",
        (false, b'V') => b"operator&&",
        (false, b'W') => b"operator||",
        (false, b'X') => b"operator*=",
        (false, b'Y') => b"operator+=",
        (false, b'Z') => b"operator-=",
        (true, b'0') => b"operator/=",
        (true, b'1') => b"operator%=",
        (true, b'2') => b"operator>>=",
        (true, b'3') => b"operator<<=",
        (true, b'4') => b"operator&=",
        (true, b'5') => b"operator|=",
        (true, b'6') => b"operator^=",
        (true, b'7') => b"`vftable'",
        (true, b'8') => b"`vbtable'",
        (true, b'9') => b"`vcall'",
        (true, b'A') => b"`typeof'",
        (true, b'B') => b"`local static guard'",
        (true, b'D') => b"`vbase destructor'",
        (true, b'E') => b"`vector deleting destructor'",
        (true, b'F') => b"`default constructor closure'",
        (true, b'G') => b"`scalar deleting destructor'",
        (true, b'H') => b"`vector constructor iterator'",
        (true, b'I') => b"`vector destructor iterator'",
        (true, b'J') => b"`vector vbase constructor iterator'",
        (true, b'K') => b"`virtual displacement map'",
        (true, b'L') => b"`eh vector constructor iterator'",
        (true, b'M') => b"`eh vector destructor iterator'",
        (true, b'N') => b"`eh vector vbase constructor iterator'",
        (true, b'O') => b"`copy constructor closure'",
        (true, b'U') => b"operator new[]",
        (true, b'V') => b"operator delete[]",
        _ => return None,
    };
    Some(Special::Named(t))
}

impl Parser<'_> {
    /// The symbol's qualified name, its leading `?` already read.
    fn symbol_name(&mut self, refs: &mut Refs) -> Option<(Text, bool)> {
        let special = if self.eat(b"?") {
            if self.peek() == Some(b'$') {
                // A template function: `?$name@args@` is the first fragment.
                self.i -= 1;
                None
            } else {
                let under = self.eat(b"_");
                Some(special(self.next()?, under)?)
            }
        } else {
            None
        };
        let Some(sp) = special else {
            return Some((self.name(refs)?, false));
        };
        let scope = if self.eat(b"@") { None } else { Some(self.qualified(refs)?) };
        let mut out = Text::new();
        let structor = matches!(sp, Special::Ctor | Special::Dtor);
        match (sp, scope) {
            (Special::Named(t), None) => out.put(t)?,
            (Special::Named(t), Some((s, _))) => {
                out.put(s.get())?;
                out.put(b"::")?;
                out.put(t)?;
            }
            (Special::Ctor | Special::Dtor, None) => return None,
            (sp, Some((s, class))) => {
                out.put(s.get())?;
                out.put(if matches!(sp, Special::Dtor) { b"::~" } else { b"::" })?;
                out.put(class.get())?;
            }
        }
        Some((out, structor))
    }

    /// A whole decorated name after its `?` (D913).
    fn symbol(&mut self, refs: &mut Refs, flags: u32) -> Option<Text> {
        use flags::*;
        let (name, structor) = self.symbol_name(refs)?;
        let only = flags & NAME_ONLY != 0;
        let access_of = |c: u8| -> &'static [u8] {
            if flags & NO_ACCESS_SPECIFIERS != 0 {
                return b"";
            }
            match c {
                0 => b"private: ",
                1 => b"protected: ",
                _ => b"public: ",
            }
        };
        let code = self.next()?;
        match code {
            // Data: a static member (private, protected, public) or a
            // global; the type, then the storage's `E` and cv.
            b'0'..=b'3' => {
                if only {
                    self.ty(refs, b"", 0)?;
                    self.eat(b"E");
                    self.cv()?;
                    return Some(name);
                }
                let at = self.i;
                let kind = self.peek()?;
                self.ty(&mut refs.clone(), b"", 0)?;
                self.eat(b"E");
                let cv = self.cv()?;
                let end = self.i;
                self.i = at;
                let pointer = matches!(kind, b'P' | b'Q' | b'R' | b'S' | b'A' | b'B');
                let mut decl = Text::new();
                if pointer {
                    if cv & 1 != 0 {
                        decl.put(b"const ")?;
                    }
                    if cv & 2 != 0 {
                        decl.put(b"volatile ")?;
                    }
                }
                decl.put(name.get())?;
                let t = self.ty(refs, decl.get(), if pointer { 0 } else { cv })?;
                self.i = end;
                let mut out = Text::new();
                if code != b'3' {
                    out.put(access_of(code - b'0'))?;
                    if flags & NO_MEMBER_TYPE == 0 {
                        out.put(b"static ")?;
                    }
                }
                out.put(t.get())?;
                Some(out)
            }
            // A virtual table: its cv, then `{for ...}` scopes to `@`.
            b'6' | b'7' => {
                let cv = self.cv()?;
                let mut out = Text::new();
                if !only && cv & 1 != 0 {
                    out.put(b"const ")?;
                }
                if !only && cv & 2 != 0 {
                    out.put(b"volatile ")?;
                }
                out.put(name.get())?;
                while !self.eat(b"@") {
                    let n = self.name(refs)?;
                    if !only {
                        out.put(b"{for `")?;
                        out.put(n.get())?;
                        out.put(b"'}")?;
                    }
                }
                Some(out)
            }
            _ => self.function_symbol(refs, flags, code, name, structor),
        }
    }

    /// A function's encoding after its name: `code` its access and kind.
    fn function_symbol(&mut self, refs: &mut Refs, flags: u32, code: u8, name: Text, structor: bool) -> Option<Text> {
        use flags::*;
        // (access: 0 private, 1 protected, 2 public, 3 none; kind: 0
        // member, 1 static, 2 virtual, 3 global). Thunks (`G`, `H`, `O`,
        // `P`, `W`, `X`) are not read.
        let (access, kind) = match code {
            b'A' | b'B' => (0, 0),
            b'C' | b'D' => (0, 1),
            b'E' | b'F' => (0, 2),
            b'I' | b'J' => (1, 0),
            b'K' | b'L' => (1, 1),
            b'M' | b'N' => (1, 2),
            b'Q' | b'R' => (2, 0),
            b'S' | b'T' => (2, 1),
            b'U' | b'V' => (2, 2),
            b'Y' | b'Z' => (3, 3),
            _ => return None,
        };
        // A member's `this`: `E` for `__ptr64`, then its cv.
        let mut this = Text::new();
        if kind == 0 || kind == 2 {
            let ptr64 = self.eat(b"E");
            let cv = self.cv()?;
            if flags & NO_CV_THISTYPE == 0 {
                if cv & 1 != 0 {
                    this.put(b"const")?;
                }
                if cv & 2 != 0 {
                    this.put(if this.n > 0 { b" volatile" } else { b"volatile" })?;
                }
            }
            if ptr64 && self.ptr64 && flags & NO_MS_THISTYPE == 0 {
                this.put(b" __ptr64")?;
            }
        }
        let cc = self.convention()?;
        // The return type: none (`@`) for a constructor or destructor.
        let ret_cv = if structor {
            if !self.eat(b"@") {
                return None;
            }
            None
        } else {
            let cv = if self.eat(b"?") { self.cv()? } else { 0 };
            let at = self.i;
            self.ty(refs, b"", cv)?;
            Some((at, cv))
        };
        let params = self.params(refs)?;
        if !self.eat(b"Z") {
            return None;
        }
        let end = self.i;
        if flags & NAME_ONLY != 0 {
            return Some(name);
        }
        let mut d = Text::new();
        if !cc.is_empty() {
            d.put(cc)?;
            d.put(b" ")?;
        }
        d.put(name.get())?;
        if flags & NO_ARGUMENTS == 0 {
            d.put(params.get())?;
            d.put(this.get())?;
        }
        let body = match ret_cv {
            Some((at, cv)) if flags & NO_FUNCTION_RETURNS == 0 => {
                self.i = at;
                let mut scratch = *refs;
                let t = self.ty(&mut scratch, d.get(), cv)?;
                self.i = end;
                t
            }
            _ => d,
        };
        let mut out = Text::new();
        if access != 3 && flags & NO_ACCESS_SPECIFIERS == 0 {
            out.put(match access {
                0 => b"private: " as &[u8],
                1 => b"protected: ",
                _ => b"public: ",
            })?;
        }
        if flags & NO_MEMBER_TYPE == 0 {
            match kind {
                1 => out.put(b"static ")?,
                2 => out.put(b"virtual ")?,
                _ => {}
            }
        }
        out.put(body.get())?;
        Some(out)
    }
}

/// The undecorated text of a whole decorated name (`?` first) under the
/// `UNDNAME_*` `flags` into `out` (D913): its length, or `None` for a name
/// outside the grammar this module reads (thunks, RTTI descriptors, local
/// scopes, conversion operators, ...), a flag outside [`flags::SUPPORTED`],
/// or a text longer than [`SYMBOL_CAP`]. The spelling follows the type
/// names r3 shows (D897); the symbol forms around them (access, `static`,
/// `virtual`, the `this` qualifiers after the parameters) are Microsoft's
/// documented undecorated forms, inferred, not observed.
pub fn symbol(decorated: &[u8], flags: u32, out: &mut [u8]) -> Option<usize> {
    if flags & !flags::SUPPORTED != 0 {
        return None;
    }
    let s = decorated.strip_prefix(b"?")?;
    let keywords = flags & flags::NO_MS_KEYWORDS == 0;
    let cc = keywords && flags & flags::NO_ALLOCATION_LANGUAGE == 0;
    let mut p = Parser { s, i: 0, depth: 0, ptr64: keywords, cc };
    let mut refs = Refs::new();
    let t = p.symbol(&mut refs, flags)?;
    if p.i != s.len() || t.n > out.len() {
        return None;
    }
    out[..t.n].copy_from_slice(t.get());
    Some(t.n)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;

    fn sym(d: &str, flags: u32) -> Option<String> {
        let mut out = [0u8; SYMBOL_CAP];
        symbol(d.as_bytes(), flags, &mut out).map(|n| String::from_utf8(out[..n].to_vec()).unwrap())
    }

    /// Whole names (D913), in Microsoft's documented undecorated forms
    /// (inferred).
    #[test]
    fn whole_names() {
        for (d, t) in [
            ("?f@C@@QEAAXXZ", "public: void __cdecl C::f(void) __ptr64"),
            (
                "?what@exception@std@@UEBAPEBDXZ",
                "public: virtual char const * __ptr64 __cdecl std::exception::what(void)const __ptr64",
            ),
            ("??0C@@QEAA@XZ", "public: __cdecl C::C(void) __ptr64"),
            ("??1C@@UEAA@XZ", "public: virtual __cdecl C::~C(void) __ptr64"),
            ("?g@@YAHH@Z", "int __cdecl g(int)"),
            ("?s@C@@SAXXZ", "public: static void __cdecl C::s(void)"),
            ("?p@C@@AEAAXXZ", "private: void __cdecl C::p(void) __ptr64"),
            ("?q@C@@IEBAHXZ", "protected: int __cdecl C::q(void)const __ptr64"),
            ("?x@@3HA", "int x"),
            ("?x@@3HB", "int const x"),
            ("?x@C@@2HA", "public: static int C::x"),
            ("?p@@3PEAHEA", "int * __ptr64 p"),
            ("??_7C@@6B@", "const C::`vftable'"),
            ("??_7D@@6BB@@@", "const D::`vftable'{for `B'}"),
            ("??2@YAPEAX_K@Z", "void * __ptr64 __cdecl operator new(unsigned __int64)"),
            (
                "??4C@@QEAAAEAV0@AEBV0@@Z",
                "public: class C & __ptr64 __cdecl C::operator=(class C const & __ptr64) __ptr64",
            ),
            (
                "??$max@H@std@@YAAEBHAEBH0@Z",
                "int const & __ptr64 __cdecl std::max<int>(int const & __ptr64,int const & __ptr64)",
            ),
            ("?h@@YAXP6AHH@Z@Z", "void __cdecl h(int (__cdecl*)(int))"),
        ] {
            assert_eq!(sym(d, 0).as_deref(), Some(t), "{d}");
        }
    }

    #[test]
    fn whole_names_under_flags() {
        use flags::*;
        let f = "?what@exception@std@@UEBAPEBDXZ";
        assert_eq!(sym(f, NAME_ONLY).as_deref(), Some("std::exception::what"));
        assert_eq!(
            sym(f, NO_MS_KEYWORDS).as_deref(),
            Some("public: virtual char const * std::exception::what(void)const")
        );
        assert_eq!(
            sym(f, NO_ACCESS_SPECIFIERS | NO_MEMBER_TYPE).as_deref(),
            Some("char const * __ptr64 __cdecl std::exception::what(void)const __ptr64")
        );
        assert_eq!(
            sym(f, NO_FUNCTION_RETURNS).as_deref(),
            Some("public: virtual __cdecl std::exception::what(void)const __ptr64")
        );
        assert_eq!(
            sym(f, NO_THISTYPE_BOTH).as_deref(),
            Some("public: virtual char const * __ptr64 __cdecl std::exception::what(void)")
        );
        assert_eq!(
            sym(f, NO_ARGUMENTS).as_deref(),
            Some("public: virtual char const * __ptr64 __cdecl std::exception::what")
        );
        assert_eq!(
            sym(f, NO_ALLOCATION_LANGUAGE).as_deref(),
            Some("public: virtual char const * __ptr64 std::exception::what(void)const __ptr64")
        );
        assert_eq!(sym("?x@C@@2HA", NAME_ONLY).as_deref(), Some("C::x"));
        assert_eq!(sym("??_7C@@6B@", NAME_ONLY).as_deref(), Some("C::`vftable'"));
    }

    const NO_THISTYPE_BOTH: u32 = flags::NO_MS_THISTYPE | flags::NO_CV_THISTYPE;

    #[test]
    fn unreadable_whole_names() {
        for d in ["", "f", "?", "?f@@", "?f@@YAXXZjunk", "??_R0?AVC@@@8", "?f@C@@WEAAXXZ", "??BC@@QEAAHXZ", "?f@@YAX"] {
            assert_eq!(sym(d, 0), None, "{d}");
        }
        // UNDNAME_NO_LEADING_UNDERSCORES (1) and UNDNAME_NO_SPECIAL_SYMS
        // (0x4000) are not read.
        assert_eq!(sym("?g@@YAHH@Z", 1), None);
        assert_eq!(sym("?g@@YAHH@Z", 0x4000), None);
    }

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
