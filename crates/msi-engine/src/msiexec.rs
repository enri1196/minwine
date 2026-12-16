//! msiexec's command line (Learn, "Command-Line Options" and "Standard
//! Installer Command-Line Options"), parsed for minwine's `msiexec.exe`
//! (installer slice 3d, D927).
//!
//! The documented forms:
//! - `/i` or `/package` and `/x` or `/uninstall`, each followed by a
//!   package path or a product code; the product code may follow the option
//!   without a blank (`/I{…}`, the form of the `UninstallString` value
//!   Windows Installer writes, run 49606840429).
//! - `/quiet`, `/passive` and `/q` with a level letter (`n`, `b`, `r`, `f`)
//!   and an optional `+`, `-` or `!`: the user interface level.
//! - `/norestart`, `/promptrestart` and `/forcerestart`.
//! - `/l` with its mode letters and `/log`, each followed by the log file.
//! - `PROPERTY=VALUE` pairs, passed on to the install.
//! - Options are not case sensitive, and may start with `-` as well as `/`.
//!
//! The other documented actions (`/a`, `/j`, `/p`, `/f`, `/update`, `/y`,
//! `/z`) are [`Bad::Unsupported`]: slice 3d installs and removes products
//! only. Anything else is [`Bad::Invalid`], msiexec's
//! `ERROR_INVALID_COMMAND_LINE`.

use crate::command_line::{Argument, Value, arguments};

/// What to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Install,
    Uninstall,
}

/// The package or the product an action names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target<'a> {
    /// A package path, as written (its quotation marks included).
    Package(Value<'a>),
    /// A product code.
    Product(&'a str),
}

/// The user interface level the options ask for (`INSTALLUILEVEL`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ui {
    None,
    Basic,
    Reduced,
    Full,
}

impl Ui {
    /// The `INSTALLUILEVEL` value.
    pub fn level(self) -> u32 {
        match self {
            Ui::None => 2,
            Ui::Basic => 3,
            Ui::Reduced => 4,
            Ui::Full => 5,
        }
    }
}

/// A parsed command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command<'a> {
    pub action: Action,
    pub target: Target<'a>,
    pub ui: Ui,
    /// The log file, as written.
    pub log: Option<Value<'a>>,
    line: &'a str,
}

impl<'a> Command<'a> {
    /// The `PROPERTY=VALUE` arguments, as written, in order.
    pub fn properties(&self) -> impl Iterator<Item = &'a str> {
        arguments(self.line).filter_map(|a| a.ok().filter(|a| a.property().is_some()).map(|a| a.raw))
    }
}

/// A command line msiexec refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad<'a> {
    /// Not a command line msiexec takes (`ERROR_INVALID_COMMAND_LINE`).
    Invalid,
    /// A documented option minwine does not carry out.
    Unsupported(&'a str),
}

/// Whether `s` is a product code: a GUID in braces.
pub fn is_product_code(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 38
        && b[0] == b'{'
        && b[37] == b'}'
        && b[1..37]
            .iter()
            .enumerate()
            .all(|(i, &c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() })
}

fn target(text: Argument<'_>) -> Target<'_> {
    if is_product_code(text.raw) { Target::Product(text.raw) } else { Target::Package(text.value()) }
}

/// The level of a `/q` option's rest (`n`, `b+`, …), if it is one.
fn quiet(rest: &str) -> Option<Ui> {
    let rest = rest.strip_suffix(['+', '-', '!']).unwrap_or(rest);
    match rest {
        "" | "n" => Some(Ui::None),
        "b" => Some(Ui::Basic),
        "r" => Some(Ui::Reduced),
        "f" => Some(Ui::Full),
        _ => None,
    }
}

/// Whether `rest` (after `l`) is a log mode: `i w e a r u c m o p v x + ! *`.
fn log_mode(rest: &str) -> bool {
    rest.bytes().all(|c| b"iwearucmopvx+!*".contains(&c))
}

/// Parse msiexec's arguments (its command line after the program name).
pub fn parse(line: &str) -> Result<Command<'_>, Bad<'_>> {
    let mut action = None;
    let mut ui = Ui::Full;
    let mut log = None;
    let mut args = arguments(line);
    while let Some(arg) = args.next() {
        let arg = arg.map_err(|_| Bad::Invalid)?;
        if arg.property().is_some() {
            continue;
        }
        let Some(option) = arg.option() else { return Err(Bad::Invalid) };
        let lower = |s: &str| {
            let mut b = [0u8; 16];
            let n = s.len().min(16);
            b[..n].copy_from_slice(&s.as_bytes()[..n]);
            b.make_ascii_lowercase();
            (b, n)
        };
        let (bytes, n) = lower(option);
        let name = core::str::from_utf8(&bytes[..n]).unwrap_or("");
        let long = option.len() > 16;
        // `/I{…}`: the product code joined to its option.
        if let Some(i) = option.find('{') {
            let (head, code) = option.split_at(i);
            let a = match head {
                "i" | "I" => Action::Install,
                "x" | "X" => Action::Uninstall,
                _ => return Err(Bad::Invalid),
            };
            if action.is_some() || !is_product_code(code) {
                return Err(Bad::Invalid);
            }
            action = Some((a, Target::Product(code)));
            continue;
        }
        match (name, long) {
            ("i" | "package", false) | ("x" | "uninstall", false) => {
                let a = if matches!(name, "i" | "package") { Action::Install } else { Action::Uninstall };
                let Some(Ok(t)) = args.next() else { return Err(Bad::Invalid) };
                if action.is_some() || t.option().is_some() {
                    return Err(Bad::Invalid);
                }
                action = Some((a, target(t)));
            }
            ("quiet", false) => ui = Ui::None,
            ("passive", false) => ui = Ui::Basic,
            ("norestart" | "promptrestart" | "forcerestart", false) => {}
            ("log", false) => {
                let Some(Ok(file)) = args.next() else { return Err(Bad::Invalid) };
                log = Some(file.value());
            }
            ("a" | "j" | "ju" | "jm" | "p" | "update" | "y" | "z", false) => return Err(Bad::Unsupported(option)),
            (n, false) if n.starts_with('f') && n[1..].bytes().all(|c| b"pecmsouav".contains(&c)) => {
                return Err(Bad::Unsupported(option));
            }
            (n, false) if n.starts_with('q') => ui = quiet(&n[1..]).ok_or(Bad::Invalid)?,
            (n, false) if n.starts_with('l') && log_mode(&n[1..]) => {
                let Some(Ok(file)) = args.next() else { return Err(Bad::Invalid) };
                log = Some(file.value());
            }
            _ => return Err(Bad::Invalid),
        }
    }
    let (action, target) = action.ok_or(Bad::Invalid)?;
    Ok(Command { action, target, ui, log, line })
}

#[cfg(test)]
mod tests;
