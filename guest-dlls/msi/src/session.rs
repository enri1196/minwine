//! The session handle a DLL custom action gets (installer slice 4a, D930),
//! and the functions it calls on it, from Microsoft's documentation of each.
//!
//! While the action runs, the install's state (its properties, tables and
//! costing) sits in a session object of msi.dll's handle table, so the
//! exports reach it by handle; the install takes it back when the entry
//! point returns.

use msi_install::script::When;
use msi_install::session::State;

use crate::imports::ProcessHeap;
use crate::install::{log_line, package_of_install};
use crate::text::{self, Wide};
use crate::{
    ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, ERROR_SUCCESS, MSICONDITION_ERROR,
    MSICONDITION_NONE, MSICONDITION_TRUE, Object, close_session, field_text, insert, with,
};

pub(crate) type Install = State<ProcessHeap>;

/// `MSICONDITION_FALSE`.
const MSICONDITION_FALSE: u32 = 0;

/// Open a session and move `state` into it: its handle, or `None` (the
/// state untouched) when the handle table is full.
pub(crate) fn open(state: &mut Install) -> Option<u32> {
    let package = package_of_install();
    let h = insert(Object::Session { package, state: None });
    if h == 0 {
        return None;
    }
    let taken = core::mem::replace(state, State::new(ProcessHeap::new()));
    with(h, |o| {
        if let Object::Session { state: slot, .. } = o {
            *slot = Some(taken);
        }
    });
    Some(h)
}

/// `f` on the state behind session handle `h`.
fn with_state<R>(h: u32, f: impl FnOnce(&mut Install) -> R) -> Option<R> {
    with(h, |o| match o {
        Object::Session { state: Some(s), .. } => Some(f(s)),
        _ => None,
    })
    .flatten()
}

fn utf8(w: Option<Wide>) -> Result<crate::host::Bytes, u32> {
    let w = w.ok_or(ERROR_INVALID_PARAMETER)?;
    text::utf8_of(&w).ok_or(ERROR_NOT_ENOUGH_MEMORY)
}

fn as_str(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("")
}

fn get_property(h: u32, name: Option<Wide>, buf: u64, count: u64, ansi: bool) -> u32 {
    let name = match utf8(name) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if buf != 0 && count == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(value) = with_state(h, |s| text::wide_of_utf8(s.get(as_str(&name)).as_bytes())) else {
        return ERROR_INVALID_HANDLE;
    };
    let Some(w) = value else { return ERROR_NOT_ENOUGH_MEMORY };
    if ansi { text::out_a(&w, buf, count) } else { text::out_w(&w, buf, count) }
}

/// `UINT MsiGetPropertyW(MSIHANDLE hInstall, LPCWSTR szName, LPWSTR
/// szValueBuf, LPDWORD pcchValueBuf)`: the property's value, empty when it
/// is not set, with the `ERROR_MORE_DATA` protocol (Learn).
pub extern "system" fn MsiGetPropertyW(h: u32, name: u64, buf: u64, count: u64) -> u32 {
    get_property(h, text::wide_in(name), buf, count, false)
}

/// `MsiGetPropertyA`: [`MsiGetPropertyW`] with ANSI strings.
pub extern "system" fn MsiGetPropertyA(h: u32, name: u64, buf: u64, count: u64) -> u32 {
    get_property(h, text::ansi_in(name), buf, count, true)
}

fn set_property(h: u32, name: Option<Wide>, value: Option<Wide>) -> u32 {
    let name = match utf8(name) {
        Ok(n) => n,
        Err(e) => return e,
    };
    // A NULL value deletes the property, as an empty one does (Learn).
    let value = match value {
        Some(v) => match text::utf8_of(&v) {
            Some(v) => v,
            None => return ERROR_NOT_ENOUGH_MEMORY,
        },
        None => crate::host::bytes(),
    };
    if name.is_empty() {
        return ERROR_INVALID_PARAMETER;
    }
    // An in-script action's session takes no property: 6 in run
    // 49816191734 (D935).
    with_state(h, |s| {
        if s.deferred.is_some() {
            return ERROR_INVALID_HANDLE;
        }
        s.set(as_str(&name), as_str(&value));
        ERROR_SUCCESS
    })
    .unwrap_or(ERROR_INVALID_HANDLE)
}

/// `UINT MsiSetPropertyW(MSIHANDLE hInstall, LPCWSTR szName, LPCWSTR
/// szValue)`: set the property; an empty or NULL value removes it (Learn).
/// `ERROR_INVALID_HANDLE` in an in-script action's session (D935).
pub extern "system" fn MsiSetPropertyW(h: u32, name: u64, value: u64) -> u32 {
    set_property(h, text::wide_in(name), text::wide_in(value))
}

/// `MsiSetPropertyA`: [`MsiSetPropertyW`] with ANSI strings.
pub extern "system" fn MsiSetPropertyA(h: u32, name: u64, value: u64) -> u32 {
    set_property(h, text::ansi_in(name), text::ansi_in(value))
}

/// `MSIHANDLE MsiGetActiveDatabase(MSIHANDLE hInstall)`: a read-only
/// database handle over the session's package; 0 for a handle that is not
/// a session (Learn), and for an in-script action's session (run
/// 49816191734, D935).
pub extern "system" fn MsiGetActiveDatabase(h: u32) -> u32 {
    let package = with(h, |o| match o {
        Object::Session { package, state } if !state.as_ref().is_some_and(|s| s.deferred.is_some()) => Some(*package),
        _ => None,
    })
    .flatten();
    match package {
        Some(package) if package != 0 => insert(Object::Database { package }),
        _ => 0,
    }
}

/// `BOOL MsiGetMode(MSIHANDLE hInstall, MSIRUNMODE eRunMode)` (Learn). An
/// immediate action under minwine is never scheduled, in rollback or in
/// commit; rollback is enabled; logging is reported off (inferred: the
/// log belongs to the install, not the action). Maintenance is "the
/// product is installed". An in-script action's session answers TRUE only
/// for its own mode: SCHEDULED, ROLLBACK or COMMIT (Learn, D934).
pub extern "system" fn MsiGetMode(h: u32, mode: u32) -> u32 {
    with_state(h, |s| {
        if let Some(d) = s.deferred {
            let own = match d.when {
                When::Deferred => MSIRUNMODE_SCHEDULED,
                When::Rollback => MSIRUNMODE_ROLLBACK,
                When::Commit => MSIRUNMODE_COMMIT,
            };
            return u32::from(mode == own);
        }
        match mode {
            // MSIRUNMODE_MAINTENANCE.
            2 => u32::from(!s.get("Installed").is_empty()),
            // MSIRUNMODE_ROLLBACKENABLED.
            3 => u32::from(s.get("RollbackDisabled").is_empty()),
            // MSIRUNMODE_TARGETSHORTNAMES.
            10 => u32::from(!s.get("SHORTFILENAMES").is_empty()),
            _ => 0,
        }
    })
    .unwrap_or(0)
}

/// `MSIRUNMODE_SCHEDULED`, `_ROLLBACK` and `_COMMIT`.
const MSIRUNMODE_SCHEDULED: u32 = 16;
const MSIRUNMODE_ROLLBACK: u32 = 17;
const MSIRUNMODE_COMMIT: u32 = 18;

/// `LANGID MsiGetLanguage(MSIHANDLE hInstall)`: `ProductLanguage`, or in
/// an in-script action's session the product's language it was given
/// (D934); 0 for a handle that is not a session (Learn).
pub extern "system" fn MsiGetLanguage(h: u32) -> u16 {
    with_state(h, |s| match s.deferred {
        Some(d) => d.language,
        None => s.get("ProductLanguage").parse::<u16>().unwrap_or(0),
    })
    .unwrap_or(0)
}

/// Record `record` formatted: field 0 as the template with `[n]` taken
/// from field n, then the session's properties when `h` is one. With field
/// 0 null, "n: value" for each field that is not (Learn, MsiFormatRecord).
fn format(h: u32, record: u32) -> Result<crate::host::Bytes, u32> {
    let count = crate::MsiRecordGetFieldCount(record);
    if count == u32::MAX {
        return Err(ERROR_INVALID_HANDLE);
    }
    let field = |i: u32| field_text(record, i).ok().and_then(|w| text::utf8_of(&w));
    let mut out = crate::host::bytes();
    let template = field(0).unwrap_or_else(crate::host::bytes);
    if template.is_empty() {
        for i in 1..=count {
            if crate::MsiRecordIsNull(record, i) != 0 {
                continue;
            }
            let mut n = [0u8; 10];
            let digits = decimal(i, &mut n);
            out.extend_from_slice(digits);
            out.extend_from_slice(b": ");
            out.extend_from_slice(&field(i).unwrap_or_else(crate::host::bytes));
            out.push(b' ');
        }
        return Ok(out);
    }
    let mut rest = template.as_slice();
    while let Some(open) = rest.iter().position(|&c| c == b'[') {
        out.extend_from_slice(&rest[..open]);
        let after = &rest[open + 1..];
        let close = after.iter().position(|&c| c == b']');
        let index = close.and_then(|c| as_str(&after[..c]).parse::<u32>().ok());
        match (close, index) {
            (Some(c), Some(i)) => {
                if i <= count {
                    out.extend_from_slice(&field(i).unwrap_or_else(crate::host::bytes));
                }
                rest = &after[c + 1..];
            }
            _ => {
                out.push(b'[');
                rest = after;
            }
        }
    }
    out.extend_from_slice(rest);
    if let Some(formatted) = with_state(h, |s| {
        let f = s.format(as_str(&out));
        let mut b = crate::host::bytes();
        b.extend_from_slice(&f);
        b
    }) {
        return Ok(formatted);
    }
    Ok(out)
}

fn decimal(mut n: u32, buf: &mut [u8; 10]) -> &[u8] {
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            return &buf[i..];
        }
    }
}

fn format_record(h: u32, record: u32, buf: u64, count: u64, ansi: bool) -> u32 {
    if buf != 0 && count == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    // In an in-script action's session Windows gives nothing back and
    // returns 6 (runs 49816191734 and 49822832112, D935).
    if with_state(h, |s| s.deferred.is_some()) == Some(true) {
        return ERROR_INVALID_HANDLE;
    }
    let text = match format(h, record) {
        Ok(t) => t,
        Err(e) => return e,
    };
    let Some(w) = text::wide_of_utf8(&text) else { return ERROR_NOT_ENOUGH_MEMORY };
    if ansi { text::out_a(&w, buf, count) } else { text::out_w(&w, buf, count) }
}

/// `UINT MsiFormatRecordW(MSIHANDLE hInstall, MSIHANDLE hRecord, LPWSTR
/// szResultBuf, LPDWORD pcchResultBuf)` (Learn).
pub extern "system" fn MsiFormatRecordW(h: u32, record: u32, buf: u64, count: u64) -> u32 {
    format_record(h, record, buf, count, false)
}

/// `MsiFormatRecordA`: [`MsiFormatRecordW`] with an ANSI result.
pub extern "system" fn MsiFormatRecordA(h: u32, record: u32, buf: u64, count: u64) -> u32 {
    format_record(h, record, buf, count, true)
}

/// `int MsiProcessMessage(MSIHANDLE hInstall, INSTALLMESSAGE eMessageType,
/// MSIHANDLE hRecord)`: the formatted record goes to the install's log,
/// and the answer is 0, no action taken: under minwine no UI answers
/// (D930, inferred). -1 for a handle that is not a session (Learn).
pub extern "system" fn MsiProcessMessage(h: u32, _kind: u32, record: u32) -> i32 {
    if with_state(h, |_| ()).is_none() {
        return -1;
    }
    match format(h, record) {
        Ok(text) => {
            log_line(as_str(&text));
            0
        }
        Err(_) => -1,
    }
}

fn evaluate(h: u32, condition: Option<Wide>) -> u32 {
    let Some(c) = condition.and_then(|w| text::utf8_of(&w)) else { return MSICONDITION_NONE };
    if as_str(&c).trim().is_empty() {
        return MSICONDITION_NONE;
    }
    match with_state(h, |s| s.condition(Some(as_str(&c)))) {
        None => MSICONDITION_ERROR,
        Some(Ok(true)) => MSICONDITION_TRUE,
        Some(Ok(false)) => MSICONDITION_FALSE,
        Some(Err(_)) => MSICONDITION_ERROR,
    }
}

/// `MSICONDITION MsiEvaluateConditionW(MSIHANDLE hInstall, LPCWSTR
/// szCondition)`: NONE for an empty condition, ERROR for a bad one or a
/// handle that is not a session (Learn).
pub extern "system" fn MsiEvaluateConditionW(h: u32, condition: u64) -> u32 {
    evaluate(h, text::wide_in(condition))
}

/// `MsiEvaluateConditionA`: [`MsiEvaluateConditionW`] with ANSI text.
pub extern "system" fn MsiEvaluateConditionA(h: u32, condition: u64) -> u32 {
    evaluate(h, text::ansi_in(condition))
}

/// Close session `h` and give its state back.
pub(crate) fn finish(h: u32) -> Option<Install> {
    close_session(h)
}
