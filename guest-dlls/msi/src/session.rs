//! The session handle a DLL custom action gets (installer slice 4a, D930),
//! and the functions it calls on it, from Microsoft's documentation of each.
//!
//! While the action runs, the install's state (its properties, tables and
//! costing) sits in a session object of msi.dll's handle table, so the
//! exports reach it by handle; the install takes it back when the entry
//! point returns. A DLL of the other width runs in a server process
//! (`server.rs`, D1151), whose session object asks the installing process.

use guest_common::ptr;
use msi_install::script::When;
use msi_install::session::State;
use nt_types::Ptr;

use crate::host::Bytes;
use crate::imports::ProcessHeap;
use crate::install::{log_line, package_of_install};
use crate::server::{self, Link};
use crate::text::{self, Wide};
use crate::{
    ERROR_FUNCTION_FAILED, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, ERROR_SUCCESS,
    ERROR_UNKNOWN_COMPONENT, ERROR_UNKNOWN_FEATURE, MSICONDITION_ERROR, MSICONDITION_NONE, MSICONDITION_TRUE, Object,
    close_session, field_text, insert, with,
};

pub(crate) type Install = State<ProcessHeap>;

/// `ERROR_DIRECTORY`.
const ERROR_DIRECTORY: u32 = 267;
/// `MSICONDITION_FALSE`.
const MSICONDITION_FALSE: u32 = 0;

/// Open a session and move `state` into it: its handle, or `None` (the
/// state untouched) when the handle table is full.
pub(crate) fn open(state: &mut Install) -> Option<u32> {
    let package = package_of_install();
    let h = insert(Object::Session { package, state: None, link: None, opened: None });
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

/// Open a session whose state is the installing process's, over `link`,
/// with `package` opened here: its handle, or `None` when the handle table
/// is full.
pub(crate) fn open_remote(link: Link, package: u64) -> Option<u32> {
    let h = insert(Object::Session { package, state: None, link: Some(link), opened: None });
    (h != 0).then_some(h)
}

/// What the exports ask of a session's state.
#[derive(Clone, Copy)]
pub(crate) enum Ask<'a> {
    /// Whether it is an in-script action's: code 1.
    InScript,
    /// A property's value.
    Get(&'a str),
    /// Set a property: the Windows error.
    Set(&'a str, &'a str),
    /// `MsiGetMode`'s answer.
    Mode(u32),
    /// `MsiGetLanguage`'s answer.
    Language,
    /// A Formatted text.
    Format(&'a str),
    /// An `MSICONDITION`.
    Condition(&'a str),
    /// A line for the install's log.
    Log(&'a str),
    /// A feature's installed and action states, as [`states_in`] reads them.
    Feature(&'a str),
    /// A component's, the same.
    Component(&'a str),
    /// A directory's target path.
    TargetPath(&'a str),
    /// Move a directory: the Windows error.
    SetTargetPath(&'a str, &'a str),
    /// Ask for an `INSTALLSTATE` of a feature: the Windows error.
    SetFeature(&'a str, u32),
}

pub(crate) struct Answer {
    pub(crate) code: u32,
    pub(crate) text: Bytes,
}

/// `ask` answered over `state`, here or for the server.
pub(crate) fn answer(state: &mut Install, ask: Ask<'_>) -> Answer {
    let mut text = crate::host::bytes();
    let code = match ask {
        Ask::InScript => u32::from(state.deferred.is_some()),
        Ask::Get(name) => {
            text.extend_from_slice(state.get(name).as_bytes());
            ERROR_SUCCESS
        }
        // An in-script action's session takes no property: 6 in run
        // 49816191734 (D935).
        Ask::Set(..) if state.deferred.is_some() => ERROR_INVALID_HANDLE,
        Ask::Set(name, value) => {
            state.set(name, value);
            ERROR_SUCCESS
        }
        Ask::Mode(mode) => mode_of(state, mode),
        Ask::Language => u32::from(match state.deferred {
            Some(d) => d.language,
            None => state.get("ProductLanguage").parse::<u16>().unwrap_or(0),
        }),
        Ask::Format(template) => {
            text.extend_from_slice(&state.format(template));
            ERROR_SUCCESS
        }
        Ask::Condition(statement) => match state.condition(Some(statement)) {
            Ok(true) => MSICONDITION_TRUE,
            Ok(false) => MSICONDITION_FALSE,
            Err(_) => MSICONDITION_ERROR,
        },
        Ask::Log(line) => {
            log_line(line);
            ERROR_SUCCESS
        }
        // An in-script action's session has no selection, as it has no
        // property or table (D935, inferred for these two).
        Ask::Feature(_) | Ask::Component(_) | Ask::TargetPath(_) | Ask::SetTargetPath(..) | Ask::SetFeature(..)
            if state.deferred.is_some() =>
        {
            ERROR_INVALID_HANDLE
        }
        Ask::Feature(key) => {
            let costed = state.costed.as_ref().filter(|c| c.finalized);
            let row = costed.and_then(|c| c.features.iter().find(|f| f.key.as_slice() == key.as_bytes()));
            let s = row.map(|f| (f.selection.installed.value(), f.selection.action.value()));
            states(&mut text, s, ERROR_UNKNOWN_FEATURE)
        }
        Ask::Component(key) => {
            let costed = state.costed.as_ref().filter(|c| c.finalized);
            let row = costed.and_then(|c| c.components.iter().find(|r| r.key.as_slice() == key.as_bytes()));
            let s = row.map(|c| (c.selection.installed.value(), c.selection.action.value()));
            states(&mut text, s, ERROR_UNKNOWN_COMPONENT)
        }
        Ask::TargetPath(key) => match state.directory_path(key).filter(|_| has_directory(state, key)) {
            Some(path) => {
                text.extend_from_slice(&path);
                ERROR_SUCCESS
            }
            None => ERROR_DIRECTORY,
        },
        Ask::SetTargetPath(key, path) if has_directory(state, key) => {
            msi_install::actions::set_target_path(state, key, path);
            ERROR_SUCCESS
        }
        Ask::SetTargetPath(..) => ERROR_DIRECTORY,
        Ask::SetFeature(key, wanted) => msi_install::driven::set_feature_state(state, key, wanted as i32),
    };
    Answer { code, text }
}

/// Whether the Directory table has `key`, after `CostFinalize`.
fn has_directory(state: &Install, key: &str) -> bool {
    let costed = state.costed.as_ref().filter(|c| c.finalized);
    costed.is_some_and(|c| c.directories.iter().any(|d| d.key.as_slice() == key.as_bytes()))
}

/// A selection as an answer's text: the installed state and the action,
/// two little-endian `INSTALLSTATE`s; `missing` when there is no row.
fn states(text: &mut Bytes, selection: Option<(i32, i32)>, missing: u32) -> u32 {
    let Some((installed, action)) = selection else { return missing };
    text.extend_from_slice(&installed.to_le_bytes());
    text.extend_from_slice(&action.to_le_bytes());
    ERROR_SUCCESS
}

/// The two states of [`states`].
fn states_in(text: &[u8]) -> Option<(i32, i32)> {
    let (installed, action) = text.split_first_chunk::<4>()?;
    Some((i32::from_le_bytes(*installed), i32::from_le_bytes(*action.first_chunk::<4>()?)))
}

/// The answer of session `h`, `None` when it is no session.
fn ask(h: u32, ask: Ask<'_>) -> Option<Answer> {
    let link = with(h, |o| match o {
        Object::Session { link, .. } => *link,
        _ => None,
    })?;
    match link {
        Some(link) => server::ask(link, ask),
        None => with_state(h, |s| answer(s, ask)),
    }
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
    let Some(value) = ask(h, Ask::Get(as_str(&name))) else { return ERROR_INVALID_HANDLE };
    let Some(w) = text::wide_of_utf8(&value.text) else { return ERROR_NOT_ENOUGH_MEMORY };
    if ansi { text::out_a(&w, buf, count) } else { text::out_w(&w, buf, count) }
}

/// `UINT MsiGetPropertyW(MSIHANDLE hInstall, LPCWSTR szName, LPWSTR
/// szValueBuf, LPDWORD pcchValueBuf)`: the property's value, empty when it
/// is not set, with the `ERROR_MORE_DATA` protocol (Learn).
pub extern "system" fn MsiGetPropertyW(h: u32, name: Ptr, buf: Ptr, count: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    get_property(h, text::wide_in(name), buf, count, false)
}

/// `MsiGetPropertyA`: [`MsiGetPropertyW`] with ANSI strings.
pub extern "system" fn MsiGetPropertyA(h: u32, name: Ptr, buf: Ptr, count: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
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
    ask(h, Ask::Set(as_str(&name), as_str(&value))).map_or(ERROR_INVALID_HANDLE, |a| a.code)
}

/// `UINT MsiSetPropertyW(MSIHANDLE hInstall, LPCWSTR szName, LPCWSTR
/// szValue)`: set the property; an empty or NULL value removes it (Learn).
/// `ERROR_INVALID_HANDLE` in an in-script action's session (D935).
pub extern "system" fn MsiSetPropertyW(h: u32, name: Ptr, value: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let value = nt_types::wide(value);
    set_property(h, text::wide_in(name), text::wide_in(value))
}

/// `MsiSetPropertyA`: [`MsiSetPropertyW`] with ANSI strings.
pub extern "system" fn MsiSetPropertyA(h: u32, name: Ptr, value: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let value = nt_types::wide(value);
    set_property(h, text::ansi_in(name), text::ansi_in(value))
}

/// `MSIHANDLE MsiGetActiveDatabase(MSIHANDLE hInstall)`: a read-only
/// database handle over the session's package; 0 for a handle that is not
/// a session (Learn), and for an in-script action's session (run
/// 49816191734, D935).
pub extern "system" fn MsiGetActiveDatabase(h: u32) -> u32 {
    if ask(h, Ask::InScript).is_none_or(|a| a.code != 0) {
        return 0;
    }
    let package = with(h, |o| match o {
        Object::Session { package, .. } => Some(*package),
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
    ask(h, Ask::Mode(mode)).map_or(0, |a| a.code)
}

fn mode_of(state: &Install, mode: u32) -> u32 {
    if let Some(d) = state.deferred {
        let own = match d.when {
            When::Deferred => MSIRUNMODE_SCHEDULED,
            When::Rollback => MSIRUNMODE_ROLLBACK,
            When::Commit => MSIRUNMODE_COMMIT,
        };
        return u32::from(mode == own);
    }
    match mode {
        // MSIRUNMODE_MAINTENANCE.
        2 => u32::from(!state.get("Installed").is_empty()),
        // MSIRUNMODE_ROLLBACKENABLED.
        3 => u32::from(state.get("RollbackDisabled").is_empty()),
        // MSIRUNMODE_TARGETSHORTNAMES.
        10 => u32::from(!state.get("SHORTFILENAMES").is_empty()),
        _ => 0,
    }
}

/// `MSIRUNMODE_SCHEDULED`, `_ROLLBACK` and `_COMMIT`.
const MSIRUNMODE_SCHEDULED: u32 = 16;
const MSIRUNMODE_ROLLBACK: u32 = 17;
const MSIRUNMODE_COMMIT: u32 = 18;

/// `LANGID MsiGetLanguage(MSIHANDLE hInstall)`: `ProductLanguage`, or in
/// an in-script action's session the product's language it was given
/// (D934); 0 for a handle that is not a session (Learn).
pub extern "system" fn MsiGetLanguage(h: u32) -> u16 {
    ask(h, Ask::Language).map_or(0, |a| a.code as u16)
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
    if let Some(formatted) = ask(h, Ask::Format(as_str(&out))) {
        return Ok(formatted.text);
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
    if ask(h, Ask::InScript).is_some_and(|a| a.code != 0) {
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
pub extern "system" fn MsiFormatRecordW(h: u32, record: u32, buf: Ptr, count: Ptr) -> u32 {
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    format_record(h, record, buf, count, false)
}

/// `MsiFormatRecordA`: [`MsiFormatRecordW`] with an ANSI result.
pub extern "system" fn MsiFormatRecordA(h: u32, record: u32, buf: Ptr, count: Ptr) -> u32 {
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    format_record(h, record, buf, count, true)
}

/// `int MsiProcessMessage(MSIHANDLE hInstall, INSTALLMESSAGE eMessageType,
/// MSIHANDLE hRecord)`: the formatted record goes to the install's log,
/// and the answer is 0, no action taken: under minwine no UI answers
/// (D930, inferred). -1 for a handle that is not a session (Learn).
pub extern "system" fn MsiProcessMessage(h: u32, _kind: u32, record: u32) -> i32 {
    if ask(h, Ask::InScript).is_none() {
        return -1;
    }
    match format(h, record) {
        Ok(text) => ask(h, Ask::Log(as_str(&text))).map_or(-1, |_| 0),
        Err(_) => -1,
    }
}

/// The states `ask` names, to `installed` and `action`.
fn selection(h: u32, name: Option<Wide>, installed: Ptr, action: Ptr, what: fn(&str) -> Ask<'_>) -> u32 {
    let (installed, action) = (nt_types::wide(installed), nt_types::wide(action));
    let name = match utf8(name) {
        Ok(n) if installed != 0 && action != 0 => n,
        Ok(_) => return ERROR_INVALID_PARAMETER,
        Err(e) => return e,
    };
    let Some(a) = ask(h, what(as_str(&name))) else { return ERROR_INVALID_HANDLE };
    if a.code != ERROR_SUCCESS {
        return a.code;
    }
    let Some((i, act)) = states_in(&a.text) else { return ERROR_FUNCTION_FAILED };
    ptr::write_u32(installed, i as u32);
    ptr::write_u32(action, act as u32);
    ERROR_SUCCESS
}

/// `UINT MsiGetFeatureStateW(MSIHANDLE hInstall, LPCWSTR szFeature,
/// INSTALLSTATE *piInstalled, INSTALLSTATE *piAction)` (Learn): the
/// feature's current state and the one it is being given.
/// `ERROR_UNKNOWN_FEATURE` for no such feature, and before `CostFinalize`
/// (inferred).
pub extern "system" fn MsiGetFeatureStateW(h: u32, feature: Ptr, installed: Ptr, action: Ptr) -> u32 {
    selection(h, text::wide_in(nt_types::wide(feature)), installed, action, |n| Ask::Feature(n))
}

/// `MsiGetFeatureStateA`: [`MsiGetFeatureStateW`] with an ANSI name.
pub extern "system" fn MsiGetFeatureStateA(h: u32, feature: Ptr, installed: Ptr, action: Ptr) -> u32 {
    selection(h, text::ansi_in(nt_types::wide(feature)), installed, action, |n| Ask::Feature(n))
}

/// `UINT MsiGetComponentStateW(MSIHANDLE hInstall, LPCWSTR szComponent,
/// INSTALLSTATE *piInstalled, INSTALLSTATE *piAction)` (Learn): as
/// [`MsiGetFeatureStateW`], with `ERROR_UNKNOWN_COMPONENT`.
pub extern "system" fn MsiGetComponentStateW(h: u32, component: Ptr, installed: Ptr, action: Ptr) -> u32 {
    selection(h, text::wide_in(nt_types::wide(component)), installed, action, |n| Ask::Component(n))
}

/// `MsiGetComponentStateA`: [`MsiGetComponentStateW`] with an ANSI name.
pub extern "system" fn MsiGetComponentStateA(h: u32, component: Ptr, installed: Ptr, action: Ptr) -> u32 {
    selection(h, text::ansi_in(nt_types::wide(component)), installed, action, |n| Ask::Component(n))
}

fn target_path(h: u32, folder: Option<Wide>, buf: u64, count: u64, ansi: bool) -> u32 {
    let folder = match utf8(folder) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if buf != 0 && count == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(path) = ask(h, Ask::TargetPath(as_str(&folder))) else { return ERROR_INVALID_HANDLE };
    if path.code != ERROR_SUCCESS {
        return path.code;
    }
    let Some(w) = text::wide_of_utf8(&path.text) else { return ERROR_NOT_ENOUGH_MEMORY };
    if ansi { text::out_a(&w, buf, count) } else { text::out_w(&w, buf, count) }
}

/// `UINT MsiGetTargetPathW(MSIHANDLE hInstall, LPCWSTR szFolder, LPWSTR
/// szPathBuf, LPDWORD pcchPathBuf)`: where a folder of the Directory table
/// is installed, with its `\`, with the `ERROR_MORE_DATA` protocol (Learn).
/// `ERROR_DIRECTORY` for a folder the table lacks, and before
/// `CostFinalize` (inferred).
pub extern "system" fn MsiGetTargetPathW(h: u32, folder: Ptr, buf: Ptr, count: Ptr) -> u32 {
    target_path(h, text::wide_in(nt_types::wide(folder)), nt_types::wide(buf), nt_types::wide(count), false)
}

/// `MsiGetTargetPathA`: [`MsiGetTargetPathW`] with ANSI strings.
pub extern "system" fn MsiGetTargetPathA(h: u32, folder: Ptr, buf: Ptr, count: Ptr) -> u32 {
    target_path(h, text::ansi_in(nt_types::wide(folder)), nt_types::wide(buf), nt_types::wide(count), true)
}

fn set_target_path(h: u32, folder: Option<Wide>, path: Option<Wide>) -> u32 {
    let (folder, path) = match (utf8(folder), utf8(path)) {
        (Ok(f), Ok(p)) => (f, p),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    ask(h, Ask::SetTargetPath(as_str(&folder), as_str(&path))).map_or(ERROR_INVALID_HANDLE, |a| a.code)
}

/// `UINT MsiSetTargetPathW(MSIHANDLE hInstall, LPCWSTR szFolder, LPCWSTR
/// szFolderPath)`: move a folder of the Directory table, and the ones below
/// it (Learn). `ERROR_DIRECTORY` as for [`MsiGetTargetPathW`]. Whether the
/// path can be written is not checked (D1198).
pub extern "system" fn MsiSetTargetPathW(h: u32, folder: Ptr, path: Ptr) -> u32 {
    set_target_path(h, text::wide_in(nt_types::wide(folder)), text::wide_in(nt_types::wide(path)))
}

/// `MsiSetTargetPathA`: [`MsiSetTargetPathW`] with ANSI strings.
pub extern "system" fn MsiSetTargetPathA(h: u32, folder: Ptr, path: Ptr) -> u32 {
    set_target_path(h, text::ansi_in(nt_types::wide(folder)), text::ansi_in(nt_types::wide(path)))
}

fn set_feature_state(h: u32, feature: Option<Wide>, state: i32) -> u32 {
    match utf8(feature) {
        Ok(f) => ask(h, Ask::SetFeature(as_str(&f), state as u32)).map_or(ERROR_INVALID_HANDLE, |a| a.code),
        Err(e) => e,
    }
}

/// `UINT MsiSetFeatureStateW(MSIHANDLE hInstall, LPCWSTR szFeature,
/// INSTALLSTATE iState)`: ask for a state of a feature; its components and
/// the features above and below it follow (Learn). `ERROR_UNKNOWN_FEATURE`
/// as for [`MsiGetFeatureStateW`].
pub extern "system" fn MsiSetFeatureStateW(h: u32, feature: Ptr, state: i32) -> u32 {
    set_feature_state(h, text::wide_in(nt_types::wide(feature)), state)
}

/// `MsiSetFeatureStateA`: [`MsiSetFeatureStateW`] with an ANSI name.
pub extern "system" fn MsiSetFeatureStateA(h: u32, feature: Ptr, state: i32) -> u32 {
    set_feature_state(h, text::ansi_in(nt_types::wide(feature)), state)
}

fn evaluate(h: u32, condition: Option<Wide>) -> u32 {
    let Some(c) = condition.and_then(|w| text::utf8_of(&w)) else { return MSICONDITION_NONE };
    if as_str(&c).trim().is_empty() {
        return MSICONDITION_NONE;
    }
    ask(h, Ask::Condition(as_str(&c))).map_or(MSICONDITION_ERROR, |a| a.code)
}

/// `MSICONDITION MsiEvaluateConditionW(MSIHANDLE hInstall, LPCWSTR
/// szCondition)`: NONE for an empty condition, ERROR for a bad one or a
/// handle that is not a session (Learn).
pub extern "system" fn MsiEvaluateConditionW(h: u32, condition: Ptr) -> u32 {
    let condition = nt_types::wide(condition);
    evaluate(h, text::wide_in(condition))
}

/// `MsiEvaluateConditionA`: [`MsiEvaluateConditionW`] with ANSI text.
pub extern "system" fn MsiEvaluateConditionA(h: u32, condition: Ptr) -> u32 {
    let condition = nt_types::wide(condition);
    evaluate(h, text::ansi_in(condition))
}

/// Close session `h` and give its state back.
pub(crate) fn finish(h: u32) -> Option<Install> {
    close_session(h)
}
