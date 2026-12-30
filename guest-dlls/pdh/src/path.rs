//! Counter paths, `[\\machine]\object[(instance)]\counter` (Learn, "Specifying
//! a Counter Path"), and the counters that minwine has.

use alloc::vec::Vec;

use guest_common::ptr::GuestPtr;

use crate::PdhStatus;
use crate::imports::{self, ProcessHeap};

pub type Text = Vec<u16, ProcessHeap>;

/// A copy of `units`; `None` without memory.
pub fn copied(units: &[u16]) -> Option<Text> {
    let mut text = Vec::new_in(ProcessHeap::new());
    text.try_reserve_exact(units.len()).ok()?;
    text.extend_from_slice(units);
    Some(text)
}

fn lower(c: u16) -> u16 {
    u8::try_from(c).map_or(c, |c| c.to_ascii_lowercase().into())
}

/// The same name, whatever the case of its ASCII letters?
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| lower(a) == lower(b))
}

fn is(name: &[u16], text: &str) -> bool {
    name.len() == text.len() && name.iter().zip(text.bytes()).all(|(&a, b)| lower(a) == b.to_ascii_lowercase().into())
}

const fn unit(c: u8) -> u16 {
    c as u16
}

/// Which part of a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// All but the idle time.
    Busy,
    User,
    Privileged,
    Idle,
}

/// A counter that minwine has.
#[derive(Debug)]
pub enum What {
    /// `\Processor(n)` and `\Processor Information(0,n)`: a share of one
    /// processor's time, or of all of them (`_Total`, `None`).
    Processor(Option<u32>, Part),
    /// `\Process(name)`: a share of this process's time.
    ProcessTime(Text, Part),
    ProcessCount(Text, Count),
    SystemProcesses,
    SystemThreads,
    /// An instance that is not there, which the values tell (Learn).
    NoInstance,
}

/// What `\Process(name)` counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Threads,
    Handles,
    Id,
}

/// Is `name` this machine?
fn is_here(name: &[u16]) -> bool {
    let mut own = [0u16; 64];
    let mut len = own.len() as u32;
    imports::GetComputerNameW(GuestPtr::of(&mut own).cast(), GuestPtr::of(&mut len)) != 0
        && own.get(..len as usize).is_some_and(|own| same(own, name))
}

/// The counter that `path` names.
pub fn parse(path: &[u16]) -> Result<What, PdhStatus> {
    const BAD: PdhStatus = PdhStatus::BAD_COUNTERNAME;
    const SEPARATOR: u16 = unit(b'\\');
    if path.is_empty() {
        return Err(PdhStatus::NO_COUNTERNAME);
    }
    let mut rest = path;
    if let Some(remote) = path.strip_prefix(&[SEPARATOR, SEPARATOR]) {
        let end = remote.iter().position(|&c| c == SEPARATOR).ok_or(BAD)?;
        if !is_here(&remote[..end]) {
            return Err(PdhStatus::NO_MACHINE);
        }
        rest = &remote[end..];
    }
    let rest = rest.strip_prefix(&[SEPARATOR]).ok_or(BAD)?;
    let end = rest.iter().position(|&c| c == SEPARATOR || c == unit(b'(')).ok_or(BAD)?;
    let (object, rest) = rest.split_at(end);
    let (instance, counter) = if let Some(rest) = rest.strip_prefix(&[unit(b'(')]) {
        // An instance's name can have both characters in it.
        let end = rest.windows(2).rposition(|w| w == [unit(b')'), SEPARATOR]).ok_or(BAD)?;
        (Some(&rest[..end]), &rest[end + 2..])
    } else {
        (None, &rest[1..])
    };
    if object.is_empty() || counter.is_empty() || instance.is_some_and(<[u16]>::is_empty) {
        return Err(BAD);
    }
    if [instance.unwrap_or(&[]), counter].iter().any(|name| name.contains(&unit(b'*'))) {
        // Several counters at once, whose values only the functions for arrays give.
        return Err(PdhStatus::NOT_IMPLEMENTED);
    }
    counter_of(object, instance, counter)
}

fn time_part(counter: &[u16]) -> Option<Part> {
    let parts = [
        ("% Processor Time", Part::Busy),
        ("% User Time", Part::User),
        ("% Privileged Time", Part::Privileged),
        ("% Idle Time", Part::Idle),
    ];
    parts.into_iter().find(|(name, _)| is(counter, name)).map(|(_, part)| part)
}

fn counter_of(object: &[u16], instance: Option<&[u16]>, counter: &[u16]) -> Result<What, PdhStatus> {
    const NO_COUNTER: PdhStatus = PdhStatus::NO_COUNTER;
    let information = is(object, "Processor Information");
    if information || is(object, "Processor") {
        let part = time_part(counter).ok_or(NO_COUNTER)?;
        let mut name = instance.ok_or(PdhStatus::BAD_COUNTERNAME)?;
        if information && !is(name, "_Total") {
            // "group,processor": minwine has one group.
            match name.strip_prefix(&[unit(b'0'), unit(b',')]) {
                Some(number) => name = number,
                None => return Ok(What::NoInstance),
            }
        }
        if is(name, "_Total") {
            return Ok(What::Processor(None, part));
        }
        return Ok(number(name).map_or(What::NoInstance, |n| What::Processor(Some(n), part)));
    }
    if is(object, "System") {
        return match counter {
            c if is(c, "Processes") => Ok(What::SystemProcesses),
            c if is(c, "Threads") => Ok(What::SystemThreads),
            _ => Err(NO_COUNTER),
        };
    }
    if is(object, "Process") {
        let time = time_part(counter).filter(|&part| part != Part::Idle);
        let counts = [("Thread Count", Count::Threads), ("Handle Count", Count::Handles), ("ID Process", Count::Id)];
        let count = counts.into_iter().find(|(name, _)| is(counter, name));
        if time.is_none() && count.is_none() {
            return Err(NO_COUNTER);
        }
        let name = instance.ok_or(PdhStatus::BAD_COUNTERNAME)?;
        // "name#0" is "name", the first of them.
        let name = name.strip_suffix(&[unit(b'#'), unit(b'0')]).unwrap_or(name);
        let name = copied(name).ok_or(PdhStatus::MEMORY_ALLOCATION_FAILURE)?;
        return match (time, count) {
            (Some(part), _) => Ok(What::ProcessTime(name, part)),
            (None, Some((_, count))) => Ok(What::ProcessCount(name, count)),
            (None, None) => Err(NO_COUNTER),
        };
    }
    Err(PdhStatus::NO_OBJECT)
}

/// A decimal number of up to four digits.
fn number(text: &[u16]) -> Option<u32> {
    if text.is_empty() || text.len() > 4 {
        return None;
    }
    text.iter().try_fold(0, |n, &c| Some(10 * n + char::from_u32(c.into())?.to_digit(10)?))
}
