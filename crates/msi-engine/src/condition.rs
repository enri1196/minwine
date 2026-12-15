//! Conditional statements (Microsoft's "Conditional Statement Syntax"):
//! the Condition columns of the sequence, Component, Condition and
//! LaunchCondition tables, and `MsiEvaluateCondition`.
//!
//! The documented rules:
//! - Logical operators, high to low precedence: `NOT`, `AND`, `OR`,
//!   `XOR`, `EQV`, `IMP` ("the same as in the BASIC and SQL languages").
//!   Parentheses override precedence.
//! - Comparisons `=`, `<>`, `>`, `>=`, `<`, `<=` occur only between two
//!   values. Between two strings, `><` is "contains", `<<` "starts with",
//!   `>>` "ends with"; between two integers `><` is a bitwise AND that is
//!   true when any bit is shared, `<<` compares the left integer's high 16
//!   bits and `>>` its low 16 bits with the right integer.
//! - A `~` before a comparison operator makes a string comparison not case
//!   sensitive. Operators are not case sensitive; symbol names and values
//!   are.
//! - Values: a property, `%environment`, `$component` (action state),
//!   `?component` (installed state), `&feature` (action state), `!feature`
//!   (installed state), an integer, or `"literal text"` (no escape for a
//!   quotation mark).
//! - A nonexistent property is an empty string. Comparing an integer with
//!   a string, or with a property value that cannot be converted to an
//!   integer, is false, except `<>`, which is true.
//! - A state symbol read where states are not available makes the whole
//!   statement false (the Condition table's rule).
//!
//! Inferred, not stated (D888):
//! - A value alone is true when it is a property or environment variable
//!   with a non-empty value, a non-empty literal, or a non-zero integer or
//!   state.
//! - A property or environment value converts to an integer when it is
//!   an optional `-` and decimal digits within 32 bits; a literal is
//!   always a string.
//! - Integer literals are 32-bit; a larger one is a syntax error.
//! - Strings order by code point; `~` folds case with Unicode lowercase.
//! - Blanks between tokens are spaces, tabs and line breaks. Names are
//!   identifiers (letters, digits, `_`, `.`).

use crate::{Env, State, Symbol};

/// `MSICONDITION`: what `MsiEvaluateCondition` returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// `MSICONDITION_FALSE` (0).
    False,
    /// `MSICONDITION_TRUE` (1).
    True,
    /// `MSICONDITION_NONE` (2): the statement is empty.
    None,
    /// `MSICONDITION_ERROR` (3): the statement is not valid.
    Error,
}

impl Outcome {
    pub const fn value(self) -> u32 {
        match self {
            Outcome::False => 0,
            Outcome::True => 1,
            Outcome::None => 2,
            Outcome::Error => 3,
        }
    }
}

/// Evaluate `statement` against `env`.
pub fn evaluate(statement: &str, env: &dyn Env) -> Outcome {
    if statement.trim_matches(is_blank).is_empty() {
        return Outcome::None;
    }
    let mut parser = Parser { lexer: Lexer { text: statement, at: 0 }, peeked: None, env, unavailable: false };
    let result = parser.expression().and_then(|value| match parser.next()? {
        Token::End => Ok(value),
        _ => Err(Invalid),
    });
    match result {
        Err(Invalid) => Outcome::Error,
        Ok(_) if parser.unavailable => Outcome::False,
        Ok(true) => Outcome::True,
        Ok(false) => Outcome::False,
    }
}

/// A statement that is not valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Invalid;

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.'
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Compare {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// `><`
    Contains,
    /// `<<`
    Starts,
    /// `>>`
    Ends,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prefix {
    Environment,
    State(Symbol),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token<'a> {
    Open,
    Close,
    Not,
    And,
    Or,
    Xor,
    Eqv,
    Imp,
    /// The operator and whether `~` came before it.
    Compare(Compare, bool),
    Name(Option<Prefix>, &'a str),
    Integer(i32),
    Literal(&'a str),
    End,
}

struct Lexer<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn take_while(&mut self, f: impl Fn(char) -> bool) -> &'a str {
        let rest = self.rest();
        let len = rest.find(|c| !f(c)).unwrap_or(rest.len());
        self.at += len;
        &rest[..len]
    }

    fn next(&mut self) -> Result<Token<'a>, Invalid> {
        self.take_while(is_blank);
        let rest = self.rest();
        let Some(c) = rest.chars().next() else {
            return Ok(Token::End);
        };
        let two = rest.get(..2).unwrap_or("");
        match c {
            '(' => {
                self.at += 1;
                Ok(Token::Open)
            }
            ')' => {
                self.at += 1;
                Ok(Token::Close)
            }
            '"' => {
                let end = rest[1..].find('"').ok_or(Invalid)?;
                self.at += end + 2;
                Ok(Token::Literal(&rest[1..1 + end]))
            }
            '~' => {
                self.at += 1;
                match self.compare()? {
                    Some(op) => Ok(Token::Compare(op, true)),
                    None => Err(Invalid),
                }
            }
            '<' | '>' | '=' => Ok(Token::Compare(self.compare()?.ok_or(Invalid)?, false)),
            '%' | '$' | '?' | '&' | '!' => {
                self.at += 1;
                let prefix = match c {
                    '%' => Prefix::Environment,
                    '$' => Prefix::State(Symbol::ComponentAction),
                    '?' => Prefix::State(Symbol::ComponentInstalled),
                    '&' => Prefix::State(Symbol::FeatureAction),
                    _ => Prefix::State(Symbol::FeatureInstalled),
                };
                let name = self.take_while(is_name_char);
                if name.is_empty() {
                    return Err(Invalid);
                }
                Ok(Token::Name(Some(prefix), name))
            }
            '-' if two.as_bytes().get(1).is_some_and(u8::is_ascii_digit) => self.integer(),
            '0'..='9' => self.integer(),
            c if c.is_ascii_alphabetic() || c == '_' => {
                let name = self.take_while(is_name_char);
                let keyword = [
                    ("NOT", Token::Not),
                    ("AND", Token::And),
                    ("OR", Token::Or),
                    ("XOR", Token::Xor),
                    ("EQV", Token::Eqv),
                    ("IMP", Token::Imp),
                ];
                Ok(keyword
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(name))
                    .map_or(Token::Name(None, name), |&(_, t)| t))
            }
            _ => Err(Invalid),
        }
    }

    /// A comparison operator at the cursor, longest first.
    fn compare(&mut self) -> Result<Option<Compare>, Invalid> {
        let rest = self.rest();
        let ops = [
            ("<>", Compare::Ne),
            ("<=", Compare::Le),
            (">=", Compare::Ge),
            ("><", Compare::Contains),
            ("<<", Compare::Starts),
            (">>", Compare::Ends),
            ("<", Compare::Lt),
            (">", Compare::Gt),
            ("=", Compare::Eq),
        ];
        Ok(ops.iter().find(|(text, _)| rest.starts_with(text)).map(|&(text, op)| {
            self.at += text.len();
            op
        }))
    }

    fn integer(&mut self) -> Result<Token<'a>, Invalid> {
        let start = self.at;
        if self.rest().starts_with('-') {
            self.at += 1;
        }
        self.take_while(|c| c.is_ascii_digit());
        // `12abc` is neither an integer nor a name.
        if self.rest().starts_with(is_name_char) {
            return Err(Invalid);
        }
        to_integer(&self.text[start..self.at]).map(Token::Integer).ok_or(Invalid)
    }
}

/// `text` as an integer: an optional `-` and decimal digits within 32
/// bits (inferred).
pub fn to_integer(text: &str) -> Option<i32> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value<'a> {
    Integer(i32),
    String(&'a str),
}

/// A value, and what it is alone.
#[derive(Clone, Copy)]
struct Operand<'a> {
    value: Value<'a>,
    alone: bool,
}

struct Parser<'a, 'e> {
    lexer: Lexer<'a>,
    peeked: Option<Token<'a>>,
    env: &'e dyn Env,
    unavailable: bool,
}

impl<'a, 'e> Parser<'a, 'e>
where
    'e: 'a,
{
    fn peek(&mut self) -> Result<Token<'a>, Invalid> {
        if self.peeked.is_none() {
            self.peeked = Some(self.lexer.next()?);
        }
        Ok(self.peeked.expect("set above"))
    }

    fn next(&mut self) -> Result<Token<'a>, Invalid> {
        let token = self.peek()?;
        self.peeked = None;
        Ok(token)
    }

    /// One level of left-associative binary operators over `operand`.
    fn binary(
        &mut self,
        token: Token<'static>,
        operand: fn(&mut Self) -> Result<bool, Invalid>,
        combine: fn(bool, bool) -> bool,
    ) -> Result<bool, Invalid> {
        let mut left = operand(self)?;
        while self.peek()? == token {
            self.next()?;
            let right = operand(self)?;
            left = combine(left, right);
        }
        Ok(left)
    }

    fn expression(&mut self) -> Result<bool, Invalid> {
        self.binary(Token::Imp, Self::eqv, |a, b| !a || b)
    }

    fn eqv(&mut self) -> Result<bool, Invalid> {
        self.binary(Token::Eqv, Self::xor, |a, b| a == b)
    }

    fn xor(&mut self) -> Result<bool, Invalid> {
        self.binary(Token::Xor, Self::or, |a, b| a != b)
    }

    fn or(&mut self) -> Result<bool, Invalid> {
        self.binary(Token::Or, Self::and, |a, b| a || b)
    }

    fn and(&mut self) -> Result<bool, Invalid> {
        self.binary(Token::And, Self::not, |a, b| a && b)
    }

    fn not(&mut self) -> Result<bool, Invalid> {
        if self.peek()? == Token::Not {
            self.next()?;
            return Ok(!self.not()?);
        }
        self.term()
    }

    fn term(&mut self) -> Result<bool, Invalid> {
        if self.peek()? == Token::Open {
            self.next()?;
            let value = self.expression()?;
            return match self.next()? {
                Token::Close => Ok(value),
                _ => Err(Invalid),
            };
        }
        let left = self.operand()?;
        match self.peek()? {
            Token::Compare(op, fold) => {
                self.next()?;
                let right = self.operand()?;
                Ok(compare(left.value, op, fold, right.value))
            }
            _ => Ok(left.alone),
        }
    }

    fn operand(&mut self) -> Result<Operand<'a>, Invalid> {
        let text_operand = |text: Option<&'a str>| {
            let text = text.unwrap_or("");
            let value = to_integer(text).map_or(Value::String(text), Value::Integer);
            Operand { value, alone: !text.is_empty() }
        };
        match self.next()? {
            Token::Integer(i) => Ok(Operand { value: Value::Integer(i), alone: i != 0 }),
            Token::Literal(s) => Ok(Operand { value: Value::String(s), alone: !s.is_empty() }),
            Token::Name(None, name) => Ok(text_operand(self.env.property(name))),
            Token::Name(Some(Prefix::Environment), name) => Ok(text_operand(self.env.environment(name))),
            Token::Name(Some(Prefix::State(symbol)), key) => {
                let state = self.env.state(symbol, key).unwrap_or_else(|| {
                    self.unavailable = true;
                    State::Unknown
                });
                let value = state.value();
                Ok(Operand { value: Value::Integer(value), alone: value != 0 })
            }
            _ => Err(Invalid),
        }
    }
}

fn compare(left: Value<'_>, op: Compare, fold: bool, right: Value<'_>) -> bool {
    match (left, right) {
        (Value::Integer(a), Value::Integer(b)) => match op {
            Compare::Eq => a == b,
            Compare::Ne => a != b,
            Compare::Lt => a < b,
            Compare::Le => a <= b,
            Compare::Gt => a > b,
            Compare::Ge => a >= b,
            Compare::Contains => a & b != 0,
            Compare::Starts => ((a as u32) >> 16) as i32 == b,
            Compare::Ends => ((a as u32) & 0xFFFF) as i32 == b,
        },
        (Value::String(a), Value::String(b)) => {
            let order = || if fold { fold_cmp(a, b) } else { a.cmp(b) };
            match op {
                Compare::Eq => order().is_eq(),
                Compare::Ne => order().is_ne(),
                Compare::Lt => order().is_lt(),
                Compare::Le => order().is_le(),
                Compare::Gt => order().is_gt(),
                Compare::Ge => order().is_ge(),
                Compare::Contains => contains(a, b, fold),
                Compare::Starts => starts_with(a, b, fold),
                Compare::Ends => ends_with(a, b, fold),
            }
        }
        _ => op == Compare::Ne,
    }
}

fn fold_cmp(a: &str, b: &str) -> core::cmp::Ordering {
    a.chars().flat_map(char::to_lowercase).cmp(b.chars().flat_map(char::to_lowercase))
}

fn starts_with(a: &str, b: &str, fold: bool) -> bool {
    if !fold {
        return a.starts_with(b);
    }
    let mut a = a.chars().flat_map(char::to_lowercase);
    b.chars().flat_map(char::to_lowercase).all(|c| a.next() == Some(c))
}

fn ends_with(a: &str, b: &str, fold: bool) -> bool {
    if !fold {
        return a.ends_with(b);
    }
    let mut a = a.chars().rev().flat_map(|c| c.to_lowercase().rev());
    b.chars().rev().flat_map(|c| c.to_lowercase().rev()).all(|c| a.next() == Some(c))
}

fn contains(a: &str, b: &str, fold: bool) -> bool {
    if !fold {
        return a.contains(b);
    }
    a.char_indices().map(|(i, _)| &a[i..]).chain(core::iter::once("")).any(|tail| starts_with(tail, b, true))
}

#[cfg(test)]
mod tests;
