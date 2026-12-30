//! The rows of `nt_types::classes` against native run 52788880156 (D1645):
//! every answer the run has for the child without administrators group, in
//! both widths. What the table does not say is named in `UNSAID`.

use std::collections::BTreeMap;

use nt_types::NtStatus;
use nt_types::classes::{Call, Fit, Order, Row, Then, row, unknown};

const X64: &str = include_str!("../../../docs/m11-evidence/ntclasses/run-52788880156/m11_ntclasses_probe-stdout.txt");
const X86: &str =
    include_str!("../../../docs/m11-evidence/ntclasses/run-52788880156/m11_wow64_ntclasses_probe-stdout.txt");

/// The logical processors of the machine the run was on.
const PROCESSORS: u32 = 4;

/// (wow64, call, class) whose lengths depend on what the zeroed buffer says,
/// with how the run differs from the row.
const UNSAID: &[(bool, Call, u32, &str)] = &[
    (false, Call::System, 31, "below 4 bytes INVALID_PARAMETER with 0 told"),
    (true, Call::System, 31, "below 4 bytes INVALID_PARAMETER with 0 told"),
    (false, Call::System, 53, "the buffer names another one, whose length is told"),
    (true, Call::System, 53, "the buffer names another one, whose length is told"),
    (false, Call::System, 76, "the firmware provider is in the buffer, 0 is NOT_IMPLEMENTED"),
    (true, Call::System, 76, "the firmware provider is in the buffer, 0 is NOT_IMPLEMENTED"),
    (false, Call::System, 103, "a structure that starts with its size"),
    (true, Call::System, 103, "a structure that starts with its size"),
    (false, Call::System, 139, "below 4 bytes INVALID_BUFFER_SIZE with 0 told"),
    (true, Call::System, 139, "below 4 bytes INVALID_BUFFER_SIZE with 0 told"),
    (false, Call::Process, 52, "the policy asked for is in the buffer, 0 is NOT_SUPPORTED"),
    (true, Call::Process, 52, "the policy asked for is in the buffer, 0 is NOT_SUPPORTED"),
    (false, Call::Thread, 49, "a version in the buffer"),
    (true, Call::System, 42, "NO_MEMORY for some lengths"),
    (true, Call::System, 90, "succeeds from 20 bytes on"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ret {
    Unwritten,
    /// The length given.
    Same,
    Number(u32),
    Large,
}

fn ret(s: &str) -> Ret {
    match s {
        "-" => Ret::Unwritten,
        "=" => Ret::Same,
        ">4096" => Ret::Large,
        n => Ret::Number(n.parse().unwrap()),
    }
}

fn answer(s: &str) -> (NtStatus, Ret) {
    let mut parts = s.split('/');
    (NtStatus(u32::from_str_radix(parts.next().unwrap(), 16).unwrap()), ret(parts.next().unwrap()))
}

/// Whether the return length `told` is the run's. WOW64 leaves lengths past
/// 4 GiB less a structure, or 0, where the x64 call wrote none.
fn same(told: Option<u32>, seen: Ret, length: u32, wow64: bool) -> bool {
    match (told, seen) {
        (None, Ret::Unwritten) => true,
        (None, Ret::Large | Ret::Number(0) | Ret::Same) => wow64,
        (None, Ret::Number(n)) => wow64 && n > 1 << 31,
        (Some(t), Ret::Same) => t == length,
        (Some(t), Ret::Number(n)) => t == n || wow64 && n > 1 << 31,
        (Some(0), Ret::Unwritten) => wow64,
        _ => false,
    }
}

fn shapes(line: &str) -> BTreeMap<&str, &str> {
    line.split(' ').filter_map(|p| p.split_once('=')).collect()
}

/// (first, last, answer) of a sweep.
fn runs(sweep: &str) -> impl Iterator<Item = (u32, u32, (NtStatus, Ret))> {
    sweep.split(',').filter(|r| *r != "cut").map(|r| {
        let (lengths, a) = r.split_once(':').unwrap();
        let (from, to) = lengths.split_once('-').unwrap_or((lengths, lengths));
        (from.parse().unwrap(), to.parse().unwrap(), answer(a))
    })
}

fn lengths(r: &Row, call: Call, wow64: bool, seen: &BTreeMap<&str, &str>) -> Result<(), String> {
    const ALIGNED: u64 = 0x10000;
    let one = |length: u32, (status, told): (NtStatus, Ret)| {
        let expected = match (r.check(call, ALIGNED, length, PROCESSORS), r.then) {
            (Err(refused), _) => refused,
            (Ok(()), Then::Refuses(s, t)) => (s, t),
            (Ok(()), _) if r.fit == Fit::Own || status.is_success() => return Ok(()),
            // Counted, or a debug object's: a status with data.
            (Ok(()), _) if status == NtStatus::PORT_NOT_SET => return Ok(()),
            (Ok(()), _) => return Err(format!("{length} bytes: {status:?}, the row takes them")),
        };
        if status != expected.0 || !same(expected.1, told, length, wow64) {
            return Err(format!("{length} bytes: {status:?} {told:?}, the row says {expected:?}"));
        }
        Ok(())
    };
    for (from, to, a) in runs(seen["sweep"]) {
        (from..=to).try_for_each(|n| one(n, a))?;
    }
    one(4 << 20, answer(seen["big"]))
}

/// At 1, 2 and 4 bytes past an aligned address, with the first length that
/// succeeds and with 4 MB.
fn alignment(r: &Row, seen: &BTreeMap<&str, &str>) -> Result<(), String> {
    let mut lengths = vec![("big", 4 << 20)];
    if let Some((.., first)) = seen
        .contains_key("first.1")
        .then(|| runs(seen["sweep"]).find(|(.., (status, _))| status.is_success()))
        .flatten()
        .map(|(from, to, _)| (to, from))
    {
        // The probe's first length is not 0.
        lengths.push(("first", first.max(1)));
    }
    for (shape, length) in lengths {
        for at in [1u64, 2, 4] {
            let status = answer(seen[format!("{shape}.{at}").as_str()]).0;
            let refused = r.check_align(0x10000 + at, length).is_err();
            if refused != (status == NtStatus::DATATYPE_MISALIGNMENT) {
                return Err(format!("{length} bytes, {at} past an aligned address: {status:?}, the row: {refused}"));
            }
        }
    }
    Ok(())
}

/// The handles with fewer rights, the ones of another type and the ones of
/// nothing, with a length the class takes.
fn handles(r: &Row, seen: &BTreeMap<&str, &str>) -> Result<(), String> {
    let status = |name: &str| {
        let s = seen[name].split(',').next().unwrap();
        NtStatus(u32::from_str_radix(s, 16).unwrap())
    };
    // The run asked with 8 bytes where no length succeeds: not a length the
    // class takes.
    let refused = [r.short, NtStatus::DATATYPE_MISALIGNMENT];
    if r.order == Order::NoHandle || refused.contains(&status("h.query")) {
        return Ok(());
    }
    if r.order == Order::Own {
        let all = ["h.limited", "h.query", "h.null", "h.event"];
        return match all.iter().all(|n| status(n) == NtStatus::INVALID_PARAMETER) {
            true => Ok(()),
            false => Err("a handle other than the pseudo handle is not INVALID_PARAMETER".into()),
        };
    }
    let (limited, query) = match seen.contains_key("h.context") {
        true => (0x0800, 0x0840),
        false => (0x1000, 0x1400),
    };
    for (name, rights) in [("h.limited", limited), ("h.query", query)] {
        let (denied, enough) = (status(name) == NtStatus::ACCESS_DENIED, rights & r.rights == r.rights);
        if denied == enough && r.then != Then::Refuses(NtStatus::ACCESS_DENIED, None) {
            return Err(format!("{name} is {:?}, the row needs {:#x}", status(name), r.rights));
        }
    }
    Ok(())
}

fn compare(text: &str, wow64: bool) -> Vec<String> {
    let calls = [("sys", Call::System), ("proc", Call::Process), ("thread", Call::Thread)];
    let mut wrong = Vec::new();
    let mut classes = 0;
    for line in text.lines() {
        let Some((name, rest)) = line.strip_prefix("observe user-").and_then(|l| l.split_once(' ')) else { continue };
        let Some((call, class)) = name.rsplit_once('-') else { continue };
        let Some(&(_, call)) = calls.iter().find(|c| c.0 == call) else { continue };
        let class: u32 = class.parse().unwrap();
        classes += 1;
        let seen = shapes(rest);
        let result = match row(call, class, wow64) {
            None => {
                let status = |at: u64| unknown(call, wow64, at, 4 << 20);
                let all = runs(seen["sweep"]).all(|(.., a)| a == (NtStatus::INVALID_INFO_CLASS, Ret::Unwritten));
                match all && answer(seen["big.1"]).0 == status(1) && answer(seen["big.4"]).0 == status(4) {
                    true => Ok(()),
                    false => Err(format!("no row: {}", seen["sweep"])),
                }
            }
            Some(r) => {
                let unsaid = UNSAID.iter().any(|u| (u.0, u.1, u.2) == (wow64, call, class));
                let fits = lengths(&r, call, wow64, &seen);
                let fits = match unsaid {
                    true if fits.is_ok() => Err("named in UNSAID, and equal".into()),
                    true => Ok(()),
                    false => fits,
                };
                fits.and_then(|()| alignment(&r, &seen))
                    .and_then(|()| if call == Call::System { Ok(()) } else { handles(&r, &seen) })
            }
        };
        if let Err(e) = result {
            wrong.push(format!("{call:?} {class}: {e}"));
        }
    }
    assert!(classes > 440, "{classes} classes in the run");
    wrong
}

/// The Ex call: the input's lengths, and the output of a large buffer.
fn compare_ex(text: &str, wow64: bool) -> Vec<String> {
    let mut wrong = Vec::new();
    for line in text.lines() {
        let Some((class, rest)) = line.strip_prefix("observe user-sysex-").and_then(|l| l.split_once(' ')) else {
            continue;
        };
        let class: u32 = class.parse().unwrap();
        let seen = shapes(rest);
        for (from, to, (status, _)) in runs(seen["in.big"]) {
            let expected = |n: u32| match row(Call::SystemEx, class, wow64) {
                None if n == 0 && !wow64 => Some(NtStatus::INVALID_PARAMETER),
                None => Some(NtStatus::INVALID_INFO_CLASS),
                Some(r) if n == 0 && r.input.0 > 0 => Some(NtStatus::INVALID_PARAMETER),
                Some(r) if !(r.input.0..=r.input.1).contains(&n) => Some(r.bad_input),
                Some(r) => match (r.check(Call::SystemEx, 0, 4 << 20, PROCESSORS), r.then) {
                    (Err((s, _)), _) | (Ok(()), Then::Refuses(s, _)) => Some(s),
                    _ if r.fit == Fit::Own => None,
                    _ => Some(NtStatus::SUCCESS),
                },
            };
            if let Some(n) = (from..=to).find(|&n| expected(n).is_some_and(|e| e != status)) {
                wrong.push(format!("SystemEx {class}, input {n}: {status:?}, the row says {:?}", expected(n)));
            }
        }
    }
    wrong
}

#[test]
fn every_row_is_what_the_run_shows() {
    let mut wrong = Vec::new();
    for (width, text, wow64) in [("x64", X64, false), ("x86", X86, true)] {
        let all = compare(text, wow64).into_iter().chain(compare_ex(text, wow64));
        wrong.extend(all.map(|w| format!("{width} {w}")));
    }
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.join("\n"));
}
