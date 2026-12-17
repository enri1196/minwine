//! icacls's command line (D951): the C runtime's argument split and the
//! options, as native run 50122810967 showed them (`usage-*`, `error-*`).

use crate::perm::{self, eq_ignore_case};

/// The most arguments, actions and substitutions taken
/// (`limit icacls-arguments`).
pub const MAX_ARGS: usize = 256;
pub const MAX_ACTIONS: usize = 64;
pub const MAX_SUBS: usize = 32;

/// Split command line `line` the C runtime's way into `buf`, each
/// argument's range in `ranges`; returns the count. The program name
/// (first) ends at the first space or tab outside quotes and keeps its
/// backslashes; then `2n` backslashes before a quote are `n` and the
/// quote toggles quoting, `2n+1` are `n` and a literal quote, other
/// backslashes are themselves, and `""` inside quotes is a literal quote.
pub fn split(line: &[u16], buf: &mut [u16], ranges: &mut [(usize, usize)]) -> usize {
    const Q: u16 = b'"' as u16;
    const BS: u16 = b'\\' as u16;
    let space = |u: u16| u == u16::from(b' ') || u == u16::from(b'\t');
    let (mut i, mut o, mut n) = (0, 0, 0);
    let mut put = |o: &mut usize, u: u16| {
        if let Some(slot) = buf.get_mut(*o) {
            *slot = u;
            *o += 1;
        }
    };
    // The program name.
    let start = o;
    let mut quoted = false;
    while i < line.len() && (quoted || !space(line[i])) {
        if line[i] == Q {
            quoted = !quoted;
        } else {
            put(&mut o, line[i]);
        }
        i += 1;
    }
    if let Some(r) = ranges.get_mut(n) {
        *r = (start, o);
        n += 1;
    }
    loop {
        while i < line.len() && space(line[i]) {
            i += 1;
        }
        if i >= line.len() || n >= ranges.len() {
            return n;
        }
        let start = o;
        let mut quoted = false;
        while i < line.len() && (quoted || !space(line[i])) {
            let mut slashes = 0;
            while i < line.len() && line[i] == BS {
                slashes += 1;
                i += 1;
            }
            if i < line.len() && line[i] == Q {
                for _ in 0..slashes / 2 {
                    put(&mut o, BS);
                }
                if slashes % 2 == 1 {
                    put(&mut o, Q);
                } else if quoted && line.get(i + 1) == Some(&Q) {
                    put(&mut o, Q);
                    i += 1;
                } else {
                    quoted = !quoted;
                }
                i += 1;
            } else {
                for _ in 0..slashes {
                    put(&mut o, BS);
                }
                if i < line.len() && (quoted || !space(line[i])) {
                    put(&mut o, line[i]);
                    i += 1;
                }
            }
        }
        ranges[n] = (start, o);
        n += 1;
    }
}

/// What a command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Display,
    Modify,
    SetOwner,
    FindSid,
    Verify,
    Reset,
    Save,
    Restore,
}

/// One edit of a modifying command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action<'a> {
    Grant {
        trustee: &'a [u16],
        flags: u8,
        mask: u32,
        replace: bool,
    },
    Deny {
        trustee: &'a [u16],
        flags: u8,
        mask: u32,
    },
    Remove {
        trustee: &'a [u16],
        allows: bool,
        denies: bool,
    },
    /// `e`, `d` or `r`.
    Inheritance(u8),
    /// The level spec, checked when it is applied.
    Integrity(&'a [u16]),
}

/// A command line read.
#[derive(Debug)]
pub struct Command<'a> {
    pub name: &'a [u16],
    pub mode: Mode,
    pub tree: bool,
    pub continue_on_error: bool,
    pub link: bool,
    pub quiet: bool,
    pub actions: [Option<Action<'a>>; MAX_ACTIONS],
    pub n_actions: usize,
    /// `/setowner`'s user, `/findsid`'s SID, `/save`'s and `/restore`'s file.
    pub arg: &'a [u16],
    pub subs: [(&'a [u16], &'a [u16]); MAX_SUBS],
    pub n_subs: usize,
}

/// A command line that is not a command.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal<'a> {
    /// The usage text on stdout, with this exit code (160 for no
    /// arguments, 0 for `/?`).
    Usage(u32),
    /// An option first: the usage text and
    /// `First parameter must be a file name pattern or "/?"`, exit 87.
    FirstParameter,
    /// `Invalid parameter "<arg>"`, exit 87.
    Invalid(&'a [u16]),
    /// `/substitute` without `/restore`: the summary and
    /// `what?  Flags == 10000000`, exit -1.
    SubstituteAlone,
}

fn is_option(a: &[u16]) -> bool {
    a.first() == Some(&u16::from(b'/'))
}

/// Read `args` (without the program name).
pub fn parse<'a>(args: &[&'a [u16]]) -> Result<Command<'a>, Refusal<'a>> {
    let Some(&name) = args.first() else { return Err(Refusal::Usage(160)) };
    if eq_ignore_case(name, "/?") {
        return Err(Refusal::Usage(0));
    }
    if is_option(name) {
        return Err(Refusal::FirstParameter);
    }
    let mut c = Command {
        name,
        mode: Mode::Display,
        tree: false,
        continue_on_error: false,
        link: false,
        quiet: false,
        actions: [None; MAX_ACTIONS],
        n_actions: 0,
        arg: &[],
        subs: [(&[], &[]); MAX_SUBS],
        n_subs: 0,
    };
    let mut i = 1;
    // A mode once set can only be joined by options of the same mode.
    let set_mode = |c: &mut Command<'a>, m: Mode, opt: &'a [u16]| -> Result<(), Refusal<'a>> {
        if c.mode != Mode::Display && c.mode != m {
            return Err(Refusal::Invalid(opt));
        }
        c.mode = m;
        Ok(())
    };
    let push = |c: &mut Command<'a>, a: Action<'a>, opt: &'a [u16]| -> Result<(), Refusal<'a>> {
        let slot = c.actions.get_mut(c.n_actions).ok_or(Refusal::Invalid(opt))?;
        *slot = Some(a);
        c.n_actions += 1;
        Ok(())
    };
    let mut substitute_seen = false;
    while i < args.len() {
        let a = args[i];
        i += 1;
        if !is_option(a) {
            return Err(Refusal::Invalid(a));
        }
        // The values that follow an option: arguments up to the next option.
        let values_end = args[i..].iter().position(|v| is_option(v)).map_or(args.len(), |p| i + p);
        let values = &args[i..values_end];
        if eq_ignore_case(a, "/t") {
            c.tree = true;
        } else if eq_ignore_case(a, "/c") {
            c.continue_on_error = true;
        } else if eq_ignore_case(a, "/l") {
            c.link = true;
        } else if eq_ignore_case(a, "/q") {
            c.quiet = true;
        } else if eq_ignore_case(a, "/grant") || eq_ignore_case(a, "/grant:r") || eq_ignore_case(a, "/deny") {
            set_mode(&mut c, Mode::Modify, a)?;
            if values.is_empty() {
                return Err(Refusal::Invalid(a));
            }
            let deny = eq_ignore_case(a, "/deny");
            for &spec in values {
                let (trustee, p) = perm::split_spec(spec).ok_or(Refusal::Invalid(spec))?;
                let (flags, mask) = perm::parse(p, deny).map_err(|perm::Bad| Refusal::Invalid(spec))?;
                let act = if deny {
                    Action::Deny { trustee, flags, mask }
                } else {
                    Action::Grant { trustee, flags, mask, replace: a.len() == 8 }
                };
                push(&mut c, act, a)?;
            }
            i = values_end;
        } else if starts_ignore_case(a, "/remove") && matches!(&a[7..], [] | [0x3A, 0x67] | [0x3A, 0x64]) {
            // `:g` and `:d` in lower case only (`/REMOVE:G` was refused).
            set_mode(&mut c, Mode::Modify, a)?;
            if values.is_empty() {
                return Err(Refusal::Invalid(a));
            }
            let (allows, denies) = match a.get(8) {
                Some(&0x67) => (true, false),
                Some(_) => (false, true),
                None => (true, true),
            };
            for &trustee in values {
                push(&mut c, Action::Remove { trustee, allows, denies }, a)?;
            }
            i = values_end;
        } else if starts_ignore_case(a, "/inheritance:") && a.len() == 14 {
            let which = a[13] | 0x20;
            if ![u16::from(b'e'), u16::from(b'd'), u16::from(b'r')].contains(&which) {
                return Err(Refusal::Invalid(a));
            }
            set_mode(&mut c, Mode::Modify, a)?;
            push(&mut c, Action::Inheritance(which as u8), a)?;
        } else if eq_ignore_case(a, "/setintegritylevel") {
            set_mode(&mut c, Mode::Modify, a)?;
            if values.is_empty() {
                return Err(Refusal::Invalid(a));
            }
            for &v in values {
                push(&mut c, Action::Integrity(v), a)?;
            }
            i = values_end;
        } else if let Some(m) = [("/setowner", Mode::SetOwner), ("/findsid", Mode::FindSid), ("/save", Mode::Save)]
            .iter()
            .find(|(n, _)| eq_ignore_case(a, n))
            .map(|&(_, m)| m)
        {
            set_mode(&mut c, m, a)?;
            match values {
                [] => return Err(Refusal::Invalid(a)),
                [v] => c.arg = v,
                [_, extra, ..] => return Err(Refusal::Invalid(extra)),
            }
            i = values_end;
        } else if eq_ignore_case(a, "/restore") {
            set_mode(&mut c, Mode::Restore, a)?;
            match values {
                [] => return Err(Refusal::Invalid(a)),
                [v] => c.arg = v,
                [_, extra, ..] => return Err(Refusal::Invalid(extra)),
            }
            i = values_end;
        } else if eq_ignore_case(a, "/substitute") {
            if c.mode != Mode::Display && c.mode != Mode::Restore {
                return Err(Refusal::Invalid(a));
            }
            if values.is_empty() || !values.len().is_multiple_of(2) {
                return Err(Refusal::Invalid(a));
            }
            for pair in values.chunks(2) {
                let slot = c.subs.get_mut(c.n_subs).ok_or(Refusal::Invalid(a))?;
                *slot = (pair[0], pair[1]);
                c.n_subs += 1;
            }
            substitute_seen = true;
            i = values_end;
        } else if let Some(m) = [("/verify", Mode::Verify), ("/reset", Mode::Reset)]
            .iter()
            .find(|(n, _)| eq_ignore_case(a, n))
            .map(|&(_, m)| m)
        {
            set_mode(&mut c, m, a)?;
        } else {
            return Err(Refusal::Invalid(a));
        }
    }
    if substitute_seen && c.mode != Mode::Restore {
        return Err(Refusal::SubstituteAlone);
    }
    Ok(c)
}

fn starts_ignore_case(a: &[u16], prefix: &str) -> bool {
    a.len() >= prefix.len() && eq_ignore_case(&a[..prefix.len()], prefix)
}

impl Command<'_> {
    pub fn actions(&self) -> impl Iterator<Item = &Action<'_>> {
        self.actions[..self.n_actions].iter().flatten()
    }
}
