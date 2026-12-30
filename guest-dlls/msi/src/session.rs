//! The session handle a DLL custom action gets (installer slice 4a, D930),
//! and the functions it calls on it, from Microsoft's documentation of each.
//!
//! While the action runs, the install's state (its properties, tables and
//! costing) sits in a session object of msi.dll's handle table, so the
//! exports reach it by handle; the install takes it back when the entry
//! point returns. A DLL of the other width runs in a server process
//! (`server.rs`, D1151), whose session object asks the installing process.

use msi_install::Machine;
use msi_install::driven::{self, CostTree};
use msi_install::script::When;
use msi_install::session::State;

use crate::handle::MsiHandle;
use crate::host::{self, Bytes, Package};
use crate::imports::ProcessHeap;
use crate::install::{NtMachine, as_str, log_line};
use crate::object::{OBJECTS, Object, Session, SessionState, close_session, insert};
use crate::ptr::GuestPtr;
use crate::server;
use crate::text::{self, Char, TextOut, Wide, text_in, text_or_none};
use crate::{
    ERROR_FUNCTION_FAILED, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_ITEMS, ERROR_NOT_ENOUGH_MEMORY,
    ERROR_SUCCESS, ERROR_UNKNOWN_COMPONENT, ERROR_UNKNOWN_FEATURE, MSICONDITION_ERROR, MSICONDITION_NONE,
    MSICONDITION_TRUE, code, result,
};

pub(crate) type Install = State<ProcessHeap>;

/// `ERROR_DIRECTORY`.
const ERROR_DIRECTORY: u32 = 267;
/// `INSTALLSTATE_LOCAL`.
const INSTALLSTATE_LOCAL: u32 = 3;
/// `MSICONDITION_FALSE`.
const MSICONDITION_FALSE: u32 = 0;

/// Open a session over `package` and move `state` into it: its handle, or
/// `ERROR_NOT_ENOUGH_MEMORY` (the state untouched) when the handle table is
/// full.
pub(crate) fn open(state: &mut Install, package: Option<Package>) -> Result<MsiHandle, u32> {
    let h = insert(Object::Session(Session { package, state: SessionState::Here(None), opened: None }))?;
    let taken = core::mem::replace(state, State::new(ProcessHeap::new()));
    if let Ok(session) = OBJECTS.lock().session(h) {
        session.state = SessionState::Here(Some(taken));
    }
    Ok(h)
}

/// Open a session whose state is the installing process's, with `package`
/// opened here: its handle, or `ERROR_NOT_ENOUGH_MEMORY` when the handle table
/// is full.
pub(crate) fn open_remote(package: Option<Package>) -> Result<MsiHandle, u32> {
    insert(Object::Session(Session { package, state: SessionState::Installer, opened: None }))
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
    /// The states a feature can be given, as bits.
    ValidStates(&'a str),
    /// What a feature costs: the `MSICOSTTREE` and the `INSTALLSTATE`, in the
    /// high and the low half.
    FeatureCost(&'a str, u32),
    /// What a component costs in an `INSTALLSTATE`: the number, and the drive.
    ComponentCost(&'a str, u32),
}

pub(crate) struct Answer {
    pub(crate) code: u32,
    pub(crate) text: Bytes,
}

impl Answer {
    /// The code of an answer that is a Windows error.
    fn done(&self) -> Result<(), u32> {
        result(self.code)
    }
}

/// `ask` answered over `state`, here or for the server.
pub(crate) fn answer(state: &mut Install, ask: Ask<'_>) -> Answer {
    let mut text = host::bytes();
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

        // An in-script action's session has no selection, as it has no
        // property or table (D935, inferred for these two).
        Ask::Feature(_)
        | Ask::Component(_)
        | Ask::TargetPath(_)
        | Ask::SetTargetPath(..)
        | Ask::SetFeature(..)
        | Ask::ValidStates(_)
        | Ask::FeatureCost(..)
        | Ask::ComponentCost(..)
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
        Ask::SetFeature(key, wanted) => driven::set_feature_state(state, key, wanted as i32),
        Ask::ValidStates(key) => number(&mut text, driven::valid_states(state, key)),
        Ask::FeatureCost(key, how) => {
            // MSICOSTTREE.
            let tree = match how >> 16 {
                0 => Ok(CostTree::SelfOnly),
                1 => Ok(CostTree::Children),
                2 => Ok(CostTree::Parents),
                _ => Err(ERROR_INVALID_PARAMETER),
            };
            let cost = tree.and_then(|t| driven::feature_cost(state, key, t, i32::from(how as i16)));
            number(&mut text, cost.map(|c| c as u32))
        }
        Ask::ComponentCost(key, wanted) => match driven::component_cost(state, key, wanted as i32) {
            Ok((drive, cost)) => {
                text.extend_from_slice(&cost.to_le_bytes());
                text.extend_from_slice(&drive);
                ERROR_SUCCESS
            }
            Err(e) => e,
        },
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

/// A number as an answer's text, or the error.
fn number(text: &mut Bytes, n: Result<u32, u32>) -> u32 {
    n.map_or_else(
        |e| e,
        |n| {
            text.extend_from_slice(&n.to_le_bytes());
            ERROR_SUCCESS
        },
    )
}

/// The number of [`number`], and what is behind it.
fn number_in(text: &[u8]) -> Result<(u32, &[u8]), u32> {
    text.split_first_chunk::<4>().map(|(n, rest)| (u32::from_le_bytes(*n), rest)).ok_or(ERROR_FUNCTION_FAILED)
}

/// The two states of [`states`].
fn states_in(text: &[u8]) -> Option<(i32, i32)> {
    let (installed, action) = text.split_first_chunk::<4>()?;
    Some((i32::from_le_bytes(*installed), i32::from_le_bytes(*action.first_chunk::<4>()?)))
}

/// The answer of session `h`; `ERROR_INVALID_HANDLE` when it is no session.
fn ask(h: MsiHandle, ask: Ask<'_>) -> Result<Answer, u32> {
    if let Some(answer) = with_state(h, |state| answer(state, ask))? {
        return Ok(answer);
    }
    server::ask(ask).ok_or(ERROR_INVALID_HANDLE)
}

/// `f` on the state behind session handle `h`; `None` when it is the
/// installing process's.
fn with_state<R>(h: MsiHandle, f: impl FnOnce(&mut Install) -> R) -> Result<Option<R>, u32> {
    let mut objects = OBJECTS.lock();
    let session = objects.session(h)?;
    if let SessionState::Installer = session.state {
        return Ok(None);
    }
    session.here().map(|state| Some(f(state)))
}

/// `w`, a string of the program's, in UTF-8.
fn utf8(w: Result<Wide, u32>) -> Result<Bytes, u32> {
    text::utf8_of(&w?).ok_or(ERROR_NOT_ENOUGH_MEMORY)
}

fn get_property<C: Char>(h: MsiHandle, name: GuestPtr<C>, out: TextOut<C>) -> Result<(), u32> {
    let name = utf8(text_in(name))?;
    out.check()?;
    let value = ask(h, Ask::Get(as_str(&name)))?;
    out.write(&text::wide_of_utf8(&value.text).ok_or(ERROR_NOT_ENOUGH_MEMORY)?)
}

/// `UINT MsiGetPropertyW(MSIHANDLE hInstall, LPCWSTR szName, LPWSTR
/// szValueBuf, LPDWORD pcchValueBuf)`: the property's value, empty when it
/// is not set, with the `ERROR_MORE_DATA` protocol (Learn).
pub extern "system" fn MsiGetPropertyW(
    h: MsiHandle,
    name: GuestPtr<u16>,
    buf: GuestPtr<u16>,
    count: GuestPtr<u32>,
) -> u32 {
    code(get_property(h, name, TextOut { buf, count }))
}

/// `MsiGetPropertyA`: [`MsiGetPropertyW`] with ANSI strings.
pub extern "system" fn MsiGetPropertyA(
    h: MsiHandle,
    name: GuestPtr<u8>,
    buf: GuestPtr<u8>,
    count: GuestPtr<u32>,
) -> u32 {
    code(get_property(h, name, TextOut { buf, count }))
}

fn set_property<C: Char>(h: MsiHandle, name: GuestPtr<C>, value: GuestPtr<C>) -> Result<(), u32> {
    let (name, value) = (text_in(name), text_or_none(value));
    let name = utf8(name)?;
    // A NULL value deletes the property, as an empty one does (Learn).
    let value = match value? {
        Some(v) => text::utf8_of(&v).ok_or(ERROR_NOT_ENOUGH_MEMORY)?,
        None => host::bytes(),
    };
    if name.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    ask(h, Ask::Set(as_str(&name), as_str(&value)))?.done()
}

/// `UINT MsiSetPropertyW(MSIHANDLE hInstall, LPCWSTR szName, LPCWSTR
/// szValue)`: set the property; an empty or NULL value removes it (Learn).
/// `ERROR_INVALID_HANDLE` in an in-script action's session (D935).
pub extern "system" fn MsiSetPropertyW(h: MsiHandle, name: GuestPtr<u16>, value: GuestPtr<u16>) -> u32 {
    code(set_property(h, name, value))
}

/// `MsiSetPropertyA`: [`MsiSetPropertyW`] with ANSI strings.
pub extern "system" fn MsiSetPropertyA(h: MsiHandle, name: GuestPtr<u8>, value: GuestPtr<u8>) -> u32 {
    code(set_property(h, name, value))
}

/// `MSIHANDLE MsiGetActiveDatabase(MSIHANDLE hInstall)`: a read-only
/// database handle over the session's package; 0 for a handle that is not
/// a session (Learn), and for an in-script action's session (run
/// 49816191734, D935).
pub extern "system" fn MsiGetActiveDatabase(h: MsiHandle) -> MsiHandle {
    active_database(h).unwrap_or(MsiHandle::NULL)
}

fn active_database(h: MsiHandle) -> Result<MsiHandle, u32> {
    if ask(h, Ask::InScript)?.code != 0 {
        return Err(ERROR_INVALID_HANDLE);
    }
    let package = OBJECTS.lock().session(h)?.package.clone();
    insert(Object::Database(package.ok_or(ERROR_INVALID_HANDLE)?))
}

/// `BOOL MsiGetMode(MSIHANDLE hInstall, MSIRUNMODE eRunMode)` (Learn). An
/// immediate action under minwine is never scheduled, in rollback or in
/// commit; rollback is enabled; logging is reported off (inferred: the
/// log belongs to the install, not the action). Maintenance is "the
/// product is installed". An in-script action's session answers TRUE only
/// for its own mode: SCHEDULED, ROLLBACK or COMMIT (Learn, D934).
pub extern "system" fn MsiGetMode(h: MsiHandle, mode: u32) -> u32 {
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
pub extern "system" fn MsiGetLanguage(h: MsiHandle) -> u16 {
    ask(h, Ask::Language).map_or(0, |a| a.code as u16)
}

/// Record `record` formatted: field 0 as the template with `[n]` taken
/// from field n, then the session's properties when `h` is one. With field
/// 0 null, "n: value" for each field that is not (Learn, MsiFormatRecord).
fn format(h: MsiHandle, record: MsiHandle) -> Result<Bytes, u32> {
    let count = OBJECTS.lock().record(record)?.count();
    // A field without a text is empty.
    let field = |i: u32| {
        let text = OBJECTS.lock().record(record).and_then(|r| r.text(i));
        text.ok().and_then(|w| text::utf8_of(&w)).unwrap_or_else(host::bytes)
    };
    let mut out = host::bytes();
    let template = field(0);
    if template.is_empty() {
        for i in 1..=count {
            if OBJECTS.lock().record(record).is_ok_and(|r| r.is_null(i)) {
                continue;
            }
            let mut n = [0u8; 10];
            let digits = decimal(i, &mut n);
            out.extend_from_slice(digits);
            out.extend_from_slice(b": ");
            out.extend_from_slice(&field(i));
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
                    out.extend_from_slice(&field(i));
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
    if let Ok(formatted) = ask(h, Ask::Format(as_str(&out))) {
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

fn format_record<C: Char>(h: MsiHandle, record: MsiHandle, out: TextOut<C>) -> Result<(), u32> {
    out.check()?;
    // In an in-script action's session Windows gives nothing back and
    // returns 6 (runs 49816191734 and 49822832112, D935).
    if ask(h, Ask::InScript).is_ok_and(|a| a.code != 0) {
        return Err(ERROR_INVALID_HANDLE);
    }
    let text = format(h, record)?;
    out.write(&text::wide_of_utf8(&text).ok_or(ERROR_NOT_ENOUGH_MEMORY)?)
}

/// `UINT MsiFormatRecordW(MSIHANDLE hInstall, MSIHANDLE hRecord, LPWSTR
/// szResultBuf, LPDWORD pcchResultBuf)` (Learn).
pub extern "system" fn MsiFormatRecordW(
    h: MsiHandle,
    record: MsiHandle,
    buf: GuestPtr<u16>,
    count: GuestPtr<u32>,
) -> u32 {
    code(format_record(h, record, TextOut { buf, count }))
}

/// `MsiFormatRecordA`: [`MsiFormatRecordW`] with an ANSI result.
pub extern "system" fn MsiFormatRecordA(
    h: MsiHandle,
    record: MsiHandle,
    buf: GuestPtr<u8>,
    count: GuestPtr<u32>,
) -> u32 {
    code(format_record(h, record, TextOut { buf, count }))
}

/// `int MsiProcessMessage(MSIHANDLE hInstall, INSTALLMESSAGE eMessageType,
/// MSIHANDLE hRecord)`: the formatted record goes to the install's log,
/// and the answer is 0, no action taken: under minwine no UI answers
/// (D930, inferred). -1 for a handle that is not a session (Learn).
pub extern "system" fn MsiProcessMessage(h: MsiHandle, _kind: u32, record: MsiHandle) -> i32 {
    match process_message(h, record) {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

fn process_message(h: MsiHandle, record: MsiHandle) -> Result<(), u32> {
    ask(h, Ask::InScript)?;
    let text = format(h, record)?;
    // Written once the table is unlocked.
    match with_state(h, |_| ())? {
        Some(()) => {
            log_line(as_str(&text));
            Ok(())
        }
        None => server::log(as_str(&text)).ok_or(ERROR_INVALID_HANDLE),
    }
}

/// The states `ask` names, to `installed` and `action`.
fn selection<C: Char>(
    h: MsiHandle,
    name: GuestPtr<C>,
    installed: GuestPtr<i32>,
    action: GuestPtr<i32>,
    what: fn(&str) -> Ask<'_>,
) -> Result<(), u32> {
    let name = utf8(text_in(name))?;
    if installed.is_null() || action.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let answer = ask(h, what(as_str(&name)))?;
    answer.done()?;
    let (i, a) = states_in(&answer.text).ok_or(ERROR_FUNCTION_FAILED)?;
    installed.write(i);
    action.write(a);
    Ok(())
}

/// `UINT MsiGetFeatureStateW(MSIHANDLE hInstall, LPCWSTR szFeature,
/// INSTALLSTATE *piInstalled, INSTALLSTATE *piAction)` (Learn): the
/// feature's current state and the one it is being given.
/// `ERROR_UNKNOWN_FEATURE` for no such feature, and before `CostFinalize`
/// (inferred).
pub extern "system" fn MsiGetFeatureStateW(
    h: MsiHandle,
    feature: GuestPtr<u16>,
    installed: GuestPtr<i32>,
    action: GuestPtr<i32>,
) -> u32 {
    code(selection(h, feature, installed, action, |n| Ask::Feature(n)))
}

/// `MsiGetFeatureStateA`: [`MsiGetFeatureStateW`] with an ANSI name.
pub extern "system" fn MsiGetFeatureStateA(
    h: MsiHandle,
    feature: GuestPtr<u8>,
    installed: GuestPtr<i32>,
    action: GuestPtr<i32>,
) -> u32 {
    code(selection(h, feature, installed, action, |n| Ask::Feature(n)))
}

/// `UINT MsiGetComponentStateW(MSIHANDLE hInstall, LPCWSTR szComponent,
/// INSTALLSTATE *piInstalled, INSTALLSTATE *piAction)` (Learn): as
/// [`MsiGetFeatureStateW`], with `ERROR_UNKNOWN_COMPONENT`.
pub extern "system" fn MsiGetComponentStateW(
    h: MsiHandle,
    component: GuestPtr<u16>,
    installed: GuestPtr<i32>,
    action: GuestPtr<i32>,
) -> u32 {
    code(selection(h, component, installed, action, |n| Ask::Component(n)))
}

/// `MsiGetComponentStateA`: [`MsiGetComponentStateW`] with an ANSI name.
pub extern "system" fn MsiGetComponentStateA(
    h: MsiHandle,
    component: GuestPtr<u8>,
    installed: GuestPtr<i32>,
    action: GuestPtr<i32>,
) -> u32 {
    code(selection(h, component, installed, action, |n| Ask::Component(n)))
}

fn target_path<C: Char>(h: MsiHandle, folder: GuestPtr<C>, out: TextOut<C>) -> Result<(), u32> {
    let folder = utf8(text_in(folder))?;
    out.check()?;
    let path = ask(h, Ask::TargetPath(as_str(&folder)))?;
    path.done()?;
    out.write(&text::wide_of_utf8(&path.text).ok_or(ERROR_NOT_ENOUGH_MEMORY)?)
}

/// `UINT MsiGetTargetPathW(MSIHANDLE hInstall, LPCWSTR szFolder, LPWSTR
/// szPathBuf, LPDWORD pcchPathBuf)`: where a folder of the Directory table
/// is installed, with its `\`, with the `ERROR_MORE_DATA` protocol (Learn).
/// `ERROR_DIRECTORY` for a folder the table lacks, and before
/// `CostFinalize` (inferred).
pub extern "system" fn MsiGetTargetPathW(
    h: MsiHandle,
    folder: GuestPtr<u16>,
    buf: GuestPtr<u16>,
    count: GuestPtr<u32>,
) -> u32 {
    code(target_path(h, folder, TextOut { buf, count }))
}

/// `MsiGetTargetPathA`: [`MsiGetTargetPathW`] with ANSI strings.
pub extern "system" fn MsiGetTargetPathA(
    h: MsiHandle,
    folder: GuestPtr<u8>,
    buf: GuestPtr<u8>,
    count: GuestPtr<u32>,
) -> u32 {
    code(target_path(h, folder, TextOut { buf, count }))
}

fn set_target_path<C: Char>(h: MsiHandle, folder: GuestPtr<C>, path: GuestPtr<C>) -> Result<(), u32> {
    let (folder, path) = (text_in(folder), text_in(path));
    let (folder, path) = (utf8(folder)?, utf8(path)?);
    ask(h, Ask::SetTargetPath(as_str(&folder), as_str(&path)))?.done()
}

/// `UINT MsiSetTargetPathW(MSIHANDLE hInstall, LPCWSTR szFolder, LPCWSTR
/// szFolderPath)`: move a folder of the Directory table, and the ones below
/// it (Learn). `ERROR_DIRECTORY` as for [`MsiGetTargetPathW`]. Whether the
/// path can be written is not checked (D1198).
pub extern "system" fn MsiSetTargetPathW(h: MsiHandle, folder: GuestPtr<u16>, path: GuestPtr<u16>) -> u32 {
    code(set_target_path(h, folder, path))
}

/// `MsiSetTargetPathA`: [`MsiSetTargetPathW`] with ANSI strings.
pub extern "system" fn MsiSetTargetPathA(h: MsiHandle, folder: GuestPtr<u8>, path: GuestPtr<u8>) -> u32 {
    code(set_target_path(h, folder, path))
}

fn set_feature_state<C: Char>(h: MsiHandle, feature: GuestPtr<C>, state: i32) -> Result<(), u32> {
    let feature = utf8(text_in(feature))?;
    ask(h, Ask::SetFeature(as_str(&feature), state as u32))?.done()
}

/// `UINT MsiSetFeatureStateW(MSIHANDLE hInstall, LPCWSTR szFeature,
/// INSTALLSTATE iState)`: ask for a state of a feature; its components and
/// the features above and below it follow (Learn). `ERROR_UNKNOWN_FEATURE`
/// as for [`MsiGetFeatureStateW`].
pub extern "system" fn MsiSetFeatureStateW(h: MsiHandle, feature: GuestPtr<u16>, state: i32) -> u32 {
    code(set_feature_state(h, feature, state))
}

/// `MsiSetFeatureStateA`: [`MsiSetFeatureStateW`] with an ANSI name.
pub extern "system" fn MsiSetFeatureStateA(h: MsiHandle, feature: GuestPtr<u8>, state: i32) -> u32 {
    code(set_feature_state(h, feature, state))
}

/// The `MSICONDITION` of `condition` in session `h`.
fn valid_states<C: Char>(h: MsiHandle, feature: GuestPtr<C>, out: GuestPtr<u32>) -> Result<(), u32> {
    let feature = utf8(text_in(feature))?;
    if out.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let answer = ask(h, Ask::ValidStates(as_str(&feature)))?;
    answer.done()?;
    out.write(number_in(&answer.text)?.0);
    Ok(())
}

/// `UINT MsiGetFeatureValidStatesW(MSIHANDLE hInstall, LPCWSTR szFeature,
/// LPDWORD lpInstallStates)` (Learn; D1633): a bit for each `INSTALLSTATE` the
/// feature can be given.
pub extern "system" fn MsiGetFeatureValidStatesW(h: MsiHandle, feature: GuestPtr<u16>, out: GuestPtr<u32>) -> u32 {
    code(valid_states(h, feature, out))
}

/// `MsiGetFeatureValidStatesA`: [`MsiGetFeatureValidStatesW`] with an ANSI name.
pub extern "system" fn MsiGetFeatureValidStatesA(h: MsiHandle, feature: GuestPtr<u8>, out: GuestPtr<u32>) -> u32 {
    code(valid_states(h, feature, out))
}

fn feature_cost<C: Char>(
    h: MsiHandle,
    feature: GuestPtr<C>,
    tree: u32,
    state: i32,
    out: GuestPtr<i32>,
) -> Result<(), u32> {
    let feature = utf8(text_in(feature))?;
    let (Ok(tree), Ok(state)) = (u16::try_from(tree), i16::try_from(state)) else {
        return Err(ERROR_INVALID_PARAMETER);
    };
    if out.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let answer = ask(h, Ask::FeatureCost(as_str(&feature), u32::from(tree) << 16 | u32::from(state as u16)))?;
    answer.done()?;
    out.write(number_in(&answer.text)?.0 as i32);
    Ok(())
}

/// `UINT MsiGetFeatureCostW(MSIHANDLE hInstall, LPCWSTR szFeature, MSICOSTTREE
/// iCostTree, INSTALLSTATE iState, LPINT piCost)` (Learn; D1633): in units of
/// 512 bytes.
pub extern "system" fn MsiGetFeatureCostW(
    h: MsiHandle,
    feature: GuestPtr<u16>,
    tree: u32,
    state: i32,
    out: GuestPtr<i32>,
) -> u32 {
    code(feature_cost(h, feature, tree, state, out))
}

/// `MsiGetFeatureCostA`: [`MsiGetFeatureCostW`] with an ANSI name.
pub extern "system" fn MsiGetFeatureCostA(
    h: MsiHandle,
    feature: GuestPtr<u8>,
    tree: u32,
    state: i32,
    out: GuestPtr<i32>,
) -> u32 {
    code(feature_cost(h, feature, tree, state, out))
}

/// The two numbers `MsiEnumComponentCosts` gives.
#[derive(Clone, Copy)]
struct Costs {
    last: GuestPtr<i32>,
    meanwhile: GuestPtr<i32>,
}

impl Costs {
    fn write(self, last: i32, meanwhile: i32) {
        self.last.write(last);
        self.meanwhile.write(meanwhile);
    }
}

fn component_costs<C: Char>(
    h: MsiHandle,
    component: GuestPtr<C>,
    index: u32,
    state: i32,
    drive: TextOut<C>,
    costs: Costs,
) -> Result<(), u32> {
    let component = utf8(text_or_none(component).map(|c| c.unwrap_or_else(text::wide)))?;
    if drive.buf.is_null() || drive.count.is_null() || costs.last.is_null() || costs.meanwhile.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    costs.write(0, 0);
    // The installer's own: on the drive of Windows, its copy of the package.
    let (cost, meanwhile, answered) = if component.is_empty() {
        // No component is named so: that is the answer once all is costed.
        let costed = ask(h, Ask::ComponentCost("", INSTALLSTATE_LOCAL))?;
        if costed.code != ERROR_UNKNOWN_COMPONENT {
            costed.done()?;
        }
        let answer = ask(h, Ask::Get("OriginalDatabase"))?;
        let size = NtMachine::quiet().file_info(as_str(&answer.text)).map_or(0, |f| f.size);
        let package = size.div_ceil(512);
        (0, i32::try_from(package).unwrap_or(i32::MAX), ask(h, Ask::Get("WindowsFolder"))?.text)
    } else {
        let answer = ask(h, Ask::ComponentCost(as_str(&component), state as u32))?;
        answer.done()?;
        (number_in(&answer.text)?.0 as i32, 0, answer.text)
    };
    if index != 0 {
        return Err(ERROR_NO_MORE_ITEMS);
    }
    let place = if component.is_empty() { &answered[..] } else { number_in(&answered)?.1 };
    let place = text::wide_of_utf8(place.get(..2).ok_or(ERROR_FUNCTION_FAILED)?).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    drive.write(&place)?;
    costs.write(cost, meanwhile);
    Ok(())
}

/// `UINT MsiEnumComponentCostsW(MSIHANDLE hInstall, LPCWSTR szComponent, DWORD
/// dwIndex, INSTALLSTATE iState, LPWSTR szDriveBuf, LPDWORD pcchDriveBuf, LPINT
/// piCost, LPINT piTempCost)` (Learn; D1633), in units of 512 bytes. A
/// component's files are on one drive, that of its directory. Without a
/// component it is what the installer takes itself, for as long as it runs: the
/// copy of the package (inferred: Learn names it and the script, without
/// numbers).
pub extern "system" fn MsiEnumComponentCostsW(
    h: MsiHandle,
    component: GuestPtr<u16>,
    index: u32,
    state: i32,
    buf: GuestPtr<u16>,
    count: GuestPtr<u32>,
    last: GuestPtr<i32>,
    meanwhile: GuestPtr<i32>,
) -> u32 {
    code(component_costs(h, component, index, state, TextOut { buf, count }, Costs { last, meanwhile }))
}

/// `MsiEnumComponentCostsA`: [`MsiEnumComponentCostsW`] in ANSI.
pub extern "system" fn MsiEnumComponentCostsA(
    h: MsiHandle,
    component: GuestPtr<u8>,
    index: u32,
    state: i32,
    buf: GuestPtr<u8>,
    count: GuestPtr<u32>,
    last: GuestPtr<i32>,
    meanwhile: GuestPtr<i32>,
) -> u32 {
    code(component_costs(h, component, index, state, TextOut { buf, count }, Costs { last, meanwhile }))
}

fn evaluate<C: Char>(h: MsiHandle, condition: GuestPtr<C>) -> u32 {
    let Ok(c) = utf8(text_in(condition)) else { return MSICONDITION_NONE };
    if as_str(&c).trim().is_empty() {
        return MSICONDITION_NONE;
    }
    ask(h, Ask::Condition(as_str(&c))).map_or(MSICONDITION_ERROR, |a| a.code)
}

/// `MSICONDITION MsiEvaluateConditionW(MSIHANDLE hInstall, LPCWSTR
/// szCondition)`: NONE for an empty condition, ERROR for a bad one or a
/// handle that is not a session (Learn).
pub extern "system" fn MsiEvaluateConditionW(h: MsiHandle, condition: GuestPtr<u16>) -> u32 {
    evaluate(h, condition)
}

/// `MsiEvaluateConditionA`: [`MsiEvaluateConditionW`] with ANSI text.
pub extern "system" fn MsiEvaluateConditionA(h: MsiHandle, condition: GuestPtr<u8>) -> u32 {
    evaluate(h, condition)
}

/// End session `h` and give its state back, if it is here.
pub(crate) fn finish(h: MsiHandle) -> Option<Install> {
    match close_session(h)?.state {
        SessionState::Here(state) => state,
        SessionState::Installer => None,
    }
}
