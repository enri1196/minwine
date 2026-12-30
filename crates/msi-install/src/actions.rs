//! The install: the session's properties, the `InstallExecuteSequence`,
//! the standard actions and the engine's own custom action types (D925).
//!
//! Each standard action is in one of three groups (D921, D925):
//! implemented; no effect under minwine (logged with the reason); or, when
//! its tables have rows, a visible failure of the install (1603, logged by
//! name). One whose tables are absent or empty does nothing, as on Windows.

use alloc::vec::Vec;

use msi_engine::State as InstallState;
use msi_engine::cost::{self, ComponentRow, ConditionRow, FeatureComponent, FeatureRow, Selection, Tables};
use msi_engine::sequence::{self, Step};

use crate::custom::{CA_ASYNC, CA_CONTINUE};
use crate::registry;
use crate::script::{self, Op, RegKey, Source};
use crate::session::{
    Assembly, COMPONENT_64BIT, Component, Costed, Directory, Feature, File, Init, Session, State, int_at, str_at,
};
use crate::{
    Alloc, ERROR_FUNCTION_NOT_CALLED, ERROR_INSTALL_FAILURE, ERROR_INVALID_COMMAND_LINE, ERROR_SUCCESS, Machine,
    Package, Root, Table, Text, as_str, text, version,
};

/// Why an action stopped the install.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop(pub u32);

pub(crate) type Done = Result<(), Stop>;

pub(crate) fn fail() -> Stop {
    Stop(ERROR_INSTALL_FAILURE)
}

/// Standard actions minwine does not implement yet, with the tables whose
/// rows would give them work (Microsoft's "Standard Actions Reference").
/// With no rows they do nothing, as on Windows; with rows the install
/// fails visibly.
const BY_TABLE: &[(&str, &[&str])] = &[
    ("BindImage", &["BindImage"]),
    ("CCPSearch", &["CCPSearch"]),
    ("RMCCPSearch", &["CCPSearch"]),
    ("CreateShortcuts", &["Shortcut"]),
    ("RemoveShortcuts", &["Shortcut"]),
    ("DeleteServices", &["ServiceControl"]),
    ("StartServices", &["ServiceControl"]),
    ("StopServices", &["ServiceControl"]),
    ("InstallServices", &["ServiceInstall"]),
    ("MsiConfigureServices", &["MsiServiceConfig", "MsiServiceConfigFailureActions"]),
    ("DuplicateFiles", &["DuplicateFile"]),
    ("RemoveDuplicateFiles", &["DuplicateFile"]),
    ("InstallODBC", &["ODBCDriver", "ODBCTranslator", "ODBCDataSource"]),
    ("RemoveODBC", &["ODBCDriver", "ODBCTranslator", "ODBCDataSource"]),
    ("SetODBCFolders", &["ODBCDriver", "ODBCTranslator"]),
    ("InstallSFPCatalogFile", &["FileSFPCatalog"]),
    ("IsolateComponents", &["IsolatedComponent"]),
    ("MoveFiles", &["MoveFile"]),
    ("PatchFiles", &["Patch"]),
    ("PublishComponents", &["PublishComponent"]),
    ("UnpublishComponents", &["PublishComponent"]),
    ("RegisterClassInfo", &["Class"]),
    ("UnregisterClassInfo", &["Class"]),
    ("RegisterComPlus", &["Complus"]),
    ("UnregisterComPlus", &["Complus"]),
    ("RegisterExtensionInfo", &["Extension"]),
    ("UnregisterExtensionInfo", &["Extension"]),
    ("RegisterFonts", &["Font"]),
    ("UnregisterFonts", &["Font"]),
    ("RegisterMIMEInfo", &["MIME"]),
    ("UnregisterMIMEInfo", &["MIME"]),
    ("RegisterProgIdInfo", &["ProgId"]),
    ("UnregisterProgIdInfo", &["ProgId"]),
    ("RegisterTypeLibraries", &["TypeLib"]),
    ("UnregisterTypeLibraries", &["TypeLib"]),
    ("SelfRegModules", &["SelfReg"]),
    ("SelfUnregModules", &["SelfReg"]),
    ("WriteEnvironmentStrings", &["Environment"]),
    ("RemoveEnvironmentStrings", &["Environment"]),
    ("WriteIniValues", &["IniFile"]),
    ("RemoveIniValues", &["IniFile", "RemoveIniFile"]),
    ("MigrateFeatureStates", &[]),
];

/// Standard actions with no effect under minwine, and why.
const NO_EFFECT: &[(&str, &str)] = &[
    ("InstallValidate", "minwine checks no disk space and no files in use"),
    ("AllocateRegistrySpace", "the registry has no quota"),
    ("ExecuteAction", "it belongs to the UI sequence, which minwine does not run"),
    ("FileCost", "minwine keeps no disk cost"),
    ("ResolveSource", "SourceDir is the package's folder from the start"),
];

/// Standard actions that fail the install whenever they run.
const ALWAYS_FAIL: &[&str] = &[
    "ScheduleReboot",
    "ForceReboot",
    "DisableRollback",
    "InstallAdminPackage",
    "InstallExecute",
    "InstallExecuteAgain",
];

/// Install the package (`MsiInstallProduct`): the session set up from
/// `init`, then the `InstallExecuteSequence`. The Windows error code.
pub fn install<A: Alloc>(a: A, package: &mut dyn Package<A>, machine: &mut dyn Machine<A>, init: &Init<'_>) -> u32 {
    let mut s = Session::new(a, package, machine);
    match prepare(&mut s, init) {
        Ok(()) => {}
        Err(Stop(code)) => return code,
    }
    match run_sequence(&mut s, "InstallExecuteSequence") {
        Ok(()) => ERROR_SUCCESS,
        Err(Stop(code)) => {
            s.log(&["install: failed"]);
            code
        }
    }
}

/// The session's properties: the system's, the package's Property table,
/// the command line's, and the ones the install itself sets.
pub fn prepare<A: Alloc>(s: &mut Session<'_, A>, init: &Init<'_>) -> Done {
    for (k, v) in init.system {
        s.state.set(k, v);
    }
    s.state.set_environment(init.environment);
    let a = s.state.a.clone();
    let rows = match s.table("Property") {
        Ok(Some(t)) => property_rows(t, &a),
        Ok(None) => Vec::new_in(s.state.a.clone()),
        Err(e) => return Err(Stop(e)),
    };
    for (k, v) in &rows {
        s.state.set(as_str(k), as_str(v));
    }
    for arg in msi_engine::command_line::arguments(init.command_line) {
        let Ok(arg) = arg else {
            s.log(&["command line: a quotation mark is not closed"]);
            return Err(Stop(ERROR_INVALID_COMMAND_LINE));
        };
        let Some((name, value)) = arg.property() else {
            s.log(&["command line: not a PROPERTY=VALUE pair: ", arg.raw]);
            return Err(Stop(ERROR_INVALID_COMMAND_LINE));
        };
        let mut upper = Vec::new_in(s.state.a.clone());
        msi_engine::command_line::write_name(name, &mut crate::Out(&mut upper));
        let mut v = Vec::new_in(s.state.a.clone());
        value.write(&mut crate::Out(&mut v));
        s.state.set(as_str(&upper), as_str(&v));
    }
    let path = init.package_path;
    s.state.set("OriginalDatabase", path);
    s.state.set("DATABASE", path);
    let folder = path.rfind('\\').map_or("", |i| &path[..=i]);
    s.state.set("SourceDir", folder);
    s.state.set("SOURCEDIR", folder);
    let mut code = Vec::new_in(s.state.a.clone());
    s.package.package_code(&mut code);
    s.state.set("PackageCode", as_str(&code));
    if s.state.get("ACTION").is_empty() {
        s.state.set("ACTION", "INSTALL");
    }
    s.state.set("EXECUTEACTION", "INSTALL");
    if s.state.get("ProductCode").is_empty() {
        s.log(&["install: the package has no ProductCode"]);
        return Err(fail());
    }
    // An installed product: `Installed` holds its install date (D926).
    let mut packed = Vec::new_in(a.clone());
    let product = text(&a, s.state.get("ProductCode"));
    let installed = crate::register::pack(as_str(&product), &mut packed)
        && crate::register::registered(&a, s.machine, as_str(&packed));
    if installed {
        let k =
            crate::register::key(&a, &[crate::register::USER_DATA, "Products", as_str(&packed), "InstallProperties"]);
        let date = crate::register::read_text(&a, s.machine, &k, "InstallDate").filter(|d| !d.is_empty());
        s.state.set("Installed", date.as_ref().map_or("1", as_str));
        s.state.set("ProductState", "5");
    } else {
        s.state.set("ProductState", "-1");
    }
    Ok(())
}

fn property_rows<A: Alloc>(t: &Table<A>, a: &A) -> Vec<(Text<A>, Text<A>), A> {
    let (k, v) = (t.column("Property"), t.column("Value"));
    let mut out = Vec::new_in(a.clone());
    for row in &t.rows {
        if let (Some(k), Some(v)) = (str_at(row, k), str_at(row, v)) {
            out.push((text(a, k), text(a, v)));
        }
    }
    out
}

/// A sequence table's rows, owned.
struct Row<A: Alloc> {
    action: Text<A>,
    condition: Option<Text<A>>,
    sequence: Option<i32>,
}

/// Run sequence table `name` in order.
pub fn run_sequence<A: Alloc>(s: &mut Session<'_, A>, name: &str) -> Done {
    let a = s.state.a.clone();
    let mut rows: Vec<Row<A>, A> = Vec::new_in(a.clone());
    match s.table(name) {
        Ok(Some(t)) => {
            let (ac, cc, sc) = (t.column("Action"), t.column("Condition"), t.column("Sequence"));
            for r in &t.rows {
                let Some(action) = str_at(r, ac) else { continue };
                rows.push(Row {
                    action: text(&a, action),
                    condition: str_at(r, cc).map(|c| text(&a, c)),
                    sequence: int_at(r, sc),
                });
            }
        }
        Ok(None) => {
            s.log(&["install: the package has no ", name]);
            return Err(fail());
        }
        Err(e) => return Err(Stop(e)),
    }
    let mut steps: Vec<Step<'_>, A> = Vec::new_in(a.clone());
    for r in &rows {
        steps.push(Step {
            action: as_str(&r.action),
            condition: r.condition.as_ref().map(as_str),
            sequence: r.sequence,
        });
    }
    if sequence::check(&steps).is_err() {
        s.log(&[name, ": a termination flag is used twice"]);
        return Err(fail());
    }
    let mut order: Vec<usize, A> = Vec::new_in(a.clone());
    order.resize(steps.len(), 0);
    let n = sequence::order(&steps, &mut order).unwrap_or(0);
    order.truncate(n);
    let result = (|| -> Done {
        for &i in order.iter() {
            let step = steps[i];
            match sequence::runs(&step, &s.state) {
                Ok(true) => {}
                Ok(false) => {
                    s.log(&["Action skipped: ", step.action, " (condition false)"]);
                    continue;
                }
                Err(_) => {
                    s.log(&["Action ", step.action, ": its condition is not valid"]);
                    return Err(fail());
                }
            }
            s.log(&["Action start: ", step.action, "."]);
            let r = action(s, step.action);
            s.log(&["Action ended: ", step.action, if r.is_ok() { ". Return value 1." } else { ". Return value 3." }]);
            if r == Err(Stop(crate::ERROR_NO_MORE_ITEMS)) {
                // A custom action's "skip the rest" (D930).
                s.log(&["Action ", step.action, " skips the rest of ", name, "."]);
                return Ok(());
            }
            r?;
        }
        Ok(())
    })();
    // Asynchronous EXE actions end with the sequence (D932, D933).
    crate::custom::wait_pending(s);
    if result.is_err() {
        s.script = None;
        if let Some(i) = sequence::terminal(&steps, sequence::Termination::Failure) {
            let step = steps[i];
            s.log(&["Action start: ", step.action, " (failure)."]);
            let _ = action(s, step.action);
        }
    }
    result
}

/// Run action `name`: a standard action, or a row of the CustomAction
/// table. An action that is neither fails the install.
pub fn action<A: Alloc>(s: &mut Session<'_, A>, name: &str) -> Done {
    find_action(s, name).map_err(|e| if e == NO_ACTION { fail() } else { e })
}

/// [`find_action`]'s answer when the package has no such action.
const NO_ACTION: Stop = Stop(ERROR_FUNCTION_NOT_CALLED);

/// [`action`], with `ERROR_FUNCTION_NOT_CALLED` for one that is neither.
pub(crate) fn find_action<A: Alloc>(s: &mut Session<'_, A>, name: &str) -> Done {
    match name {
        "LaunchConditions" => launch_conditions(s),
        "AppSearch" => app_search(s),
        "ValidateProductID" => validate_product_id(s),
        "CostInitialize" => cost_initialize(s),
        "CostFinalize" => cost_finalize(s),
        "InstallInitialize" => {
            s.script = Some(Vec::new_in(s.state.a.clone()));
            Ok(())
        }
        "CreateFolders" => folders(s, true),
        "RemoveFolders" => folders(s, false),
        "InstallFiles" => install_files(s),
        "RemoveFiles" => remove_files(s),
        "WriteRegistryValues" => registry_values(s, true),
        "RemoveRegistryValues" => registry_values(s, false),
        "FindRelatedProducts" => crate::register::find_related_products(s),
        "RemoveExistingProducts" => crate::register::remove_existing_products(s),
        "ProcessComponents" => crate::register::process_components(s),
        "MsiPublishAssemblies" => assemblies(s, name, InstallState::Local),
        "MsiUnpublishAssemblies" => assemblies(s, name, InstallState::Absent),
        "RegisterProduct" => crate::register::register_product(s),
        "PublishFeatures" => crate::register::publish_features(s),
        "UnpublishFeatures" => crate::register::unpublish_features(s),
        "PublishProduct" => crate::register::publish_product(s),
        "RegisterUser" => {
            s.log(&["RegisterUser: no effect under minwine: it registers no user information"]);
            Ok(())
        }
        "InstallFinalize" => install_finalize(s),
        _ => other(s, name),
    }
}

fn other<A: Alloc>(s: &mut Session<'_, A>, name: &str) -> Done {
    if let Some((_, why)) = NO_EFFECT.iter().find(|(n, _)| *n == name) {
        s.log(&[name, ": no effect under minwine: ", why]);
        return Ok(());
    }
    if ALWAYS_FAIL.contains(&name) {
        s.log(&[name, ": not implemented in minwine; the install fails (D925)"]);
        return Err(fail());
    }
    if let Some((_, tables)) = BY_TABLE.iter().find(|(n, _)| *n == name) {
        for t in *tables {
            if s.has_rows(t).map_err(Stop)? {
                s.log(&[
                    name,
                    ": the ",
                    t,
                    " table has rows, which minwine does not apply yet; the install fails (D925)",
                ]);
                return Err(fail());
            }
        }
        s.log(&[name, ": nothing to do (its tables have no rows)"]);
        return Ok(());
    }
    custom_action(s, name)
}

// ---- custom actions -------------------------------------------------------

/// The scheduling bits and the in-script bits.
const CA_SCHEDULING: i32 = 0x300;
const CA_IN_SCRIPT: i32 = 0x400 | 0x800 | 0x1000 | 0x2000 | 0x4000;

fn custom_action<A: Alloc>(s: &mut Session<'_, A>, name: &str) -> Done {
    let a = s.state.a.clone();
    let found = match s.table("CustomAction").map_err(Stop)? {
        Some(t) => {
            let (ac, tc, sc, gc) = (t.column("Action"), t.column("Type"), t.column("Source"), t.column("Target"));
            t.rows.iter().find(|r| str_at(r, ac) == Some(name)).map(|r| {
                (int_at(r, tc).unwrap_or(0), str_at(r, sc).map(|v| text(&a, v)), str_at(r, gc).map(|v| text(&a, v)))
            })
        }
        None => None,
    };
    let Some((ty, source, target)) = found else {
        s.log(&["Action ", name, " is neither a standard action nor in the CustomAction table"]);
        return Err(NO_ACTION);
    };
    let source = source.as_ref().map(as_str).unwrap_or("");
    let target = target.as_ref().map(as_str).unwrap_or("");
    if ty & CA_IN_SCRIPT != 0 {
        // Queued in the script; 0x100 and 0x200 mean rollback and commit
        // there (D934).
        return crate::custom::in_script::schedule(s, name, ty, source, target);
    }
    let base = ty & 0x3F;
    let exe = matches!(base, 2 | 18 | 34 | 50);
    // Async is implemented for EXE actions only (D932).
    let options = CA_CONTINUE | CA_SCHEDULING | if exe { CA_ASYNC } else { 0 };
    if ty & !(0x3F | options) != 0 {
        s.log(&["custom action ", name, ": its type options are not implemented in minwine (slice 4, D925)"]);
        return Err(fail());
    }
    match base {
        19 => {
            let message = s.state.format(target);
            s.log(&["custom action ", name, " (error): ", as_str(&message)]);
            Err(fail())
        }
        51 => {
            let name_text = s.state.format(source);
            let value = s.state.format(target);
            s.state.set(as_str(&name_text), as_str(&value));
            Ok(())
        }
        35 => {
            let path = s.state.format(target);
            set_target_path(&mut s.state, source, as_str(&path));
            Ok(())
        }
        1 | 17 => crate::custom::dll(s, name, base, source, target, ty & CA_CONTINUE != 0),
        2 | 18 | 34 | 50 => crate::custom::exe(s, name, base, source, target, ty),
        _ => {
            s.log(&["custom action ", name, ": its type is not implemented in minwine (slice 4, D925)"]);
            Err(fail())
        }
    }
}

/// `MsiSetTargetPath`: directory `key` goes to `path`, and the directories
/// below it that `CostFinalize` placed follow it.
pub fn set_target_path<A: Alloc>(state: &mut State<A>, key: &str, path: &str) {
    // A directory property ends with `\`.
    let mut full = text(&state.a, path);
    if !path.is_empty() && !path.ends_with('\\') {
        full.push(b'\\');
    }
    state.set(key, as_str(&full));
    let Some(costed) = state.costed.as_ref() else { return };
    let a = state.a.clone();
    // The directories below `key`, in table order.
    let mut below: Vec<Text<A>, A> = Vec::new_in(a.clone());
    for d in &costed.directories {
        let mut at = d.parent.as_ref().map(as_str);
        let mut steps = 0;
        while let Some(p) = at {
            if p == key {
                if d.resolved {
                    below.push(d.key.clone());
                }
                break;
            }
            at = costed
                .directories
                .iter()
                .find(|x| x.key.as_slice() == p.as_bytes())
                .and_then(|x| x.parent.as_ref().map(as_str));
            steps += 1;
            if steps > costed.directories.len() {
                break;
            }
        }
    }
    for k in &below {
        state.set(as_str(k), "");
    }
    for k in &below {
        if let Some(p) = state.directory_path(as_str(k)) {
            state.set(as_str(k), as_str(&p));
        }
    }
}

// ---- the search and the conditions -----------------------------------------

fn launch_conditions<A: Alloc>(s: &mut Session<'_, A>) -> Done {
    let a = s.state.a.clone();
    let mut rows: Vec<(Text<A>, Text<A>), A> = Vec::new_in(a.clone());
    if let Some(t) = s.table("LaunchCondition").map_err(Stop)? {
        let (c, d) = (t.column("Condition"), t.column("Description"));
        for r in &t.rows {
            rows.push((text(&a, str_at(r, c).unwrap_or("")), text(&a, str_at(r, d).unwrap_or(""))));
        }
    }
    for (c, d) in &rows {
        match s.state.condition(Some(as_str(c))) {
            Ok(true) => {}
            Ok(false) | Err(_) => {
                let message = s.state.format(as_str(d));
                s.log(&["LaunchConditions: ", as_str(c), " is false: ", as_str(&message)]);
                return Err(fail());
            }
        }
    }
    Ok(())
}

/// Learn, "ValidateProductID Action": it sets `ProductID` once the user's
/// `PIDKEY` fits `PIDTemplate`, and succeeds whether or not it does. The fit
/// itself is not here, so a key leaves `ProductID` as one that does not fit.
fn validate_product_id<A: Alloc>(s: &mut Session<'_, A>) -> Done {
    let set = |s: &Session<'_, A>, name: &str| !s.state.get(name).is_empty();
    s.log(&[
        "ValidateProductID: ",
        if set(s, "ProductID") {
            "no effect: ProductID is set"
        } else if !set(s, "PIDTemplate") {
            "no effect: the package has no PIDTemplate"
        } else if !set(s, "PIDKEY") {
            "no effect: there is no PIDKEY to validate"
        } else {
            "minwine does not compare a PIDKEY with a PIDTemplate; ProductID stays unset (D1633)"
        },
    ]);
    Ok(())
}

/// `msidbLocatorType*`.
const LOCATOR_DIRECTORY: i32 = 0;
const LOCATOR_FILE: i32 = 1;
const LOCATOR_RAW: i32 = 2;
const LOCATOR_64BIT: i32 = 0x10;

fn root_of<A: Alloc>(s: &Session<'_, A>, root: i32) -> Option<Root> {
    Some(match root {
        -1 => {
            if all_users(s) {
                Root::LocalMachine
            } else {
                Root::CurrentUser
            }
        }
        0 => Root::ClassesRoot,
        1 => Root::CurrentUser,
        2 => Root::LocalMachine,
        3 => Root::Users,
        _ => return None,
    })
}

/// Whether the install is per-machine: `ALLUSERS` 1, or 2 (minwine's
/// user can write the machine's keys, D89).
fn all_users<A: Alloc>(s: &Session<'_, A>) -> bool {
    matches!(s.state.get("ALLUSERS"), "1" | "2")
}

fn app_search<A: Alloc>(s: &mut Session<'_, A>) -> Done {
    let a = s.state.a.clone();
    let mut searches: Vec<(Text<A>, Text<A>), A> = Vec::new_in(a.clone());
    if let Some(t) = s.table("AppSearch").map_err(Stop)? {
        let (p, g) = (t.column("Property"), t.column("Signature_"));
        for r in &t.rows {
            if let (Some(p), Some(g)) = (str_at(r, p), str_at(r, g)) {
                searches.push((text(&a, p), text(&a, g)));
            }
        }
    }
    for (property, signature) in &searches {
        let found = reg_locator(s, as_str(signature))?;
        match found {
            Some(Some(value)) => s.state.set(as_str(property), as_str(&value)),
            Some(None) => {}
            None => {
                for t in ["CompLocator", "IniLocator", "DrLocator"] {
                    let used = match s.table(t).map_err(Stop)? {
                        Some(t) => {
                            let c = t.column("Signature_");
                            t.rows.iter().any(|r| str_at(r, c) == Some(as_str(signature)))
                        }
                        None => false,
                    };
                    if used {
                        s.log(&["AppSearch: ", t, " is not implemented in minwine; the install fails (D925)"]);
                        return Err(fail());
                    }
                }
            }
        }
    }
    Ok(())
}

/// The RegLocator search for `signature`: `None` without a row,
/// `Some(None)` with a row and nothing found, `Some(Some(value))` found.
fn reg_locator<A: Alloc>(s: &mut Session<'_, A>, signature: &str) -> Result<Option<Option<Text<A>>>, Stop> {
    let a = s.state.a.clone();
    let row = match s.table("RegLocator").map_err(Stop)? {
        Some(t) => {
            let (g, r, k, n, ty) =
                (t.column("Signature_"), t.column("Root"), t.column("Key"), t.column("Name"), t.column("Type"));
            t.rows.iter().find(|row| str_at(row, g) == Some(signature)).map(|row| {
                (
                    int_at(row, r).unwrap_or(-2),
                    text(&a, str_at(row, k).unwrap_or("")),
                    str_at(row, n).map(|v| text(&a, v)),
                    int_at(row, ty).unwrap_or(LOCATOR_FILE),
                )
            })
        }
        None => None,
    };
    let Some((root, key, name, ty)) = row else { return Ok(None) };
    let Some(root) = root_of(s, root) else {
        s.log(&["AppSearch: RegLocator ", signature, " has an unknown Root"]);
        return Err(fail());
    };
    let key = s.state.format(as_str(&key));
    let name = name.map(|n| s.state.format(as_str(&n)));
    let key = Key64::new(root, as_str(&key), ty & LOCATOR_64BIT == 0);
    let mut data = Vec::new_in(a.clone());
    let Some(vt) = s.machine.read_value(key.key(), name.as_ref().map_or("", |n| as_str(n)), &mut data) else {
        return Ok(Some(None));
    };
    match ty & 0x0F {
        LOCATOR_RAW => Ok(Some(registry::raw(&a, vt, &data))),
        LOCATOR_DIRECTORY => {
            let path = registry::string_of(&a, &data);
            let trimmed = as_str(&path).trim_end_matches('\\');
            if !trimmed.is_empty() && s.machine.dir_exists(trimmed) {
                let mut v = text(&a, trimmed);
                v.push(b'\\');
                return Ok(Some(Some(v)));
            }
            Ok(Some(None))
        }
        _ => {
            s.log(&[
                "AppSearch: RegLocator ",
                signature,
                ": file searches are not implemented in minwine; the install fails (D925)",
            ]);
            Err(fail())
        }
    }
}

/// A key's root, path and view, for a borrowed path.
struct Key64<'k> {
    root: Root,
    path: &'k str,
    wow64_32: bool,
}

impl<'k> Key64<'k> {
    fn new(root: Root, path: &'k str, wow64_32: bool) -> Key64<'k> {
        Key64 { root, path: path.trim_matches('\\'), wow64_32 }
    }

    fn key(&self) -> crate::Key<'k> {
        crate::Key { root: self.root, path: self.path, wow64_32: self.wow64_32 }
    }
}

// ---- costing ------------------------------------------------------------------

fn cost_initialize<A: Alloc>(s: &mut Session<'_, A>) -> Done {
    let a = s.state.a.clone();
    let mut costed = Costed {
        features: Vec::new_in(a.clone()),
        components: Vec::new_in(a.clone()),
        files: Vec::new_in(a.clone()),
        directories: Vec::new_in(a.clone()),
        compressed: s.package.word_count() & 2 != 0,
        finalized: false,
    };
    if let Some(t) = s.table("Directory").map_err(Stop)? {
        let (k, p, d) = (t.column("Directory"), t.column("Directory_Parent"), t.column("DefaultDir"));
        for r in &t.rows {
            let Some(key) = str_at(r, k) else { continue };
            costed.directories.push(Directory {
                key: text(&a, key),
                parent: str_at(r, p).filter(|p| *p != key).map(|p| text(&a, p)),
                default_dir: text(&a, str_at(r, d).unwrap_or("")),
                resolved: false,
            });
        }
    }
    if let Some(t) = s.table("Feature").map_err(Stop)? {
        let (k, p, l, at) =
            (t.column("Feature"), t.column("Feature_Parent"), t.column("Level"), t.column("Attributes"));
        for r in &t.rows {
            let Some(key) = str_at(r, k) else { continue };
            costed.features.push(Feature {
                key: text(&a, key),
                parent: str_at(r, p).map(|p| text(&a, p)),
                level: int_at(r, l).unwrap_or(0),
                attributes: int_at(r, at).unwrap_or(0) as u32,
                selection: Selection::default(),
            });
        }
    }
    if let Some(t) = s.table("Component").map_err(Stop)? {
        let (k, g, d, at, c, kp) = (
            t.column("Component"),
            t.column("ComponentId"),
            t.column("Directory_"),
            t.column("Attributes"),
            t.column("Condition"),
            t.column("KeyPath"),
        );
        for r in &t.rows {
            let Some(key) = str_at(r, k) else { continue };
            costed.components.push(Component {
                key: text(&a, key),
                guid: str_at(r, g).map(|v| text(&a, v)),
                directory: text(&a, str_at(r, d).unwrap_or("")),
                attributes: int_at(r, at).unwrap_or(0) as u32,
                condition: str_at(r, c).map(|v| text(&a, v)),
                key_path: str_at(r, kp).map(|v| text(&a, v)),
                assembly: None,
                selection: Selection::default(),
            });
        }
    }
    cost_assemblies(s, &mut costed)?;
    if let Some(t) = s.table("File").map_err(Stop)? {
        let (k, c, n, sz, v, l, at, sq) = (
            t.column("File"),
            t.column("Component_"),
            t.column("FileName"),
            t.column("FileSize"),
            t.column("Version"),
            t.column("Language"),
            t.column("Attributes"),
            t.column("Sequence"),
        );
        for r in &t.rows {
            let (Some(key), Some(comp)) = (str_at(r, k), str_at(r, c)) else { continue };
            let Some(component) = costed.components.iter().position(|x| x.key.as_slice() == comp.as_bytes()) else {
                s.machine.log("CostInitialize: a File row names a component the Component table lacks");
                return Err(fail());
            };
            costed.files.push(File {
                key: text(&a, key),
                component,
                name: text(&a, str_at(r, n).unwrap_or("")),
                size: int_at(r, sz).unwrap_or(0),
                version: str_at(r, v).map(|x| text(&a, x)),
                language: str_at(r, l).map(|x| text(&a, x)),
                attributes: int_at(r, at).unwrap_or(0),
                sequence: int_at(r, sq).unwrap_or(0),
            });
        }
    }
    // Make sure the tables costing reads later are loaded.
    for t in ["FeatureComponents", "Condition", "Media"] {
        s.table(t).map_err(Stop)?;
    }
    s.state.costed = Some(costed);
    Ok(())
}

/// `msidbAssemblyAttributesWin32`.
const ASSEMBLY_WIN32: i32 = 1;

/// The components with an MsiAssembly row (D1195): a shared Win32
/// assembly's entry name comes from its MsiAssemblyName rows.
fn cost_assemblies<A: Alloc>(s: &mut Session<'_, A>, costed: &mut Costed<A>) -> Done {
    if !s.has_rows("MsiAssembly").map_err(Stop)? {
        return Ok(());
    }
    s.table("MsiAssemblyName").map_err(Stop)?;
    let a = s.state.a.clone();
    let names = s.state.table("MsiAssemblyName");
    // Attribute `name` of component `c`'s assembly.
    let attribute = |c: &str, name: &str| -> &str {
        let Some(t) = names else { return "" };
        let (cc, nc, vc) = (t.column("Component_"), t.column("Name"), t.column("Value"));
        let row = t.rows.iter().find(|r| {
            str_at(r, cc) == Some(c) && str_at(r, nc).is_some_and(|n| msi_engine::text::eq_ignore_case(n, name))
        });
        row.and_then(|r| str_at(r, vc)).unwrap_or("")
    };
    let Some(t) = s.state.table("MsiAssembly") else { return Ok(()) };
    let (cc, mc, pc, ac) =
        (t.column("Component_"), t.column("File_Manifest"), t.column("File_Application"), t.column("Attributes"));
    for r in &t.rows {
        let Some(c) = str_at(r, cc) else { continue };
        let Some(component) = costed.components.iter_mut().find(|x| x.key.as_slice() == c.as_bytes()) else { continue };
        let shared = || -> Option<Assembly<A>> {
            let manifest = str_at(r, mc)?;
            let win32 = int_at(r, ac).unwrap_or(0) == ASSEMBLY_WIN32
                && matches!(attribute(c, "type"), "win32" | "win32-policy")
                && matches!(attribute(c, "language"), "" | "*" | "neutral");
            if !win32 || str_at(r, pc).is_some() {
                return None;
            }
            let version = manifest::schema::parse_version(attribute(c, "version"))?;
            let (arch, token) = (attribute(c, "processorArchitecture"), attribute(c, "publicKeyToken"));
            let entry = manifest::installed::entry_name(arch, attribute(c, "name"), token, version)?;
            Some(Assembly::Shared { entry: text(&a, entry.as_str()), manifest: text(&a, manifest) })
        };
        component.assembly = Some(shared().unwrap_or(Assembly::Unsupported));
    }
    Ok(())
}

/// `MsiPublishAssemblies` and `MsiUnpublishAssemblies`: a shared Win32
/// assembly is its files, which `InstallFiles` and `RemoveFiles` place
/// (D1195); any other kind fails the install.
fn assemblies<A: Alloc>(s: &mut Session<'_, A>, name: &str, state: InstallState) -> Done {
    for i in components_to(s, state) {
        if matches!(component(s, i).assembly, Some(Assembly::Unsupported)) {
            let key = component(s, i).key.clone();
            s.log(&[
                name,
                ": component ",
                as_str(&key),
                " is a .NET or a private assembly, which minwine does not install yet; the install fails (D1195)",
            ]);
            return Err(fail());
        }
    }
    Ok(())
}

fn cost_finalize<A: Alloc>(s: &mut Session<'_, A>) -> Done {
    if s.state.costed.is_none() {
        cost_initialize(s)?;
    }
    let a = s.state.a.clone();
    // The directories' properties.
    let keys: Vec<Text<A>, A> = {
        let mut v = Vec::new_in(a.clone());
        for d in &s.state.costed.as_ref().expect("costed").directories {
            v.push(d.key.clone());
        }
        v
    };
    {
        let rows = directory_rows(&s.state.costed.as_ref().expect("costed").directories, &a);
        if let Err((e, row)) = msi_engine::directory::check(&rows) {
            let _ = (e, row);
            s.log(&["CostFinalize: the Directory table is not valid"]);
            return Err(fail());
        }
    }
    for (i, k) in keys.iter().enumerate() {
        if !s.state.get(as_str(k)).is_empty() {
            continue;
        }
        let Some(path) = s.state.directory_path(as_str(k)) else {
            s.log(&["CostFinalize: directory ", as_str(k), " has no target path"]);
            return Err(fail());
        };
        s.state.set(as_str(k), as_str(&path));
        s.state.costed.as_mut().expect("costed").directories[i].resolved = true;
    }
    installed_directories(s);
    // The states.
    let (mut features, mut components) = {
        let costed = s.state.costed.as_ref().expect("costed");
        let mut f: Vec<Selection, A> = Vec::new_in(a.clone());
        let mut c: Vec<Selection, A> = Vec::new_in(a.clone());
        for x in &costed.components {
            c.push(Selection { installed: installed_component(&a, s.machine, &s.state, x), ..x.selection });
        }
        for x in &costed.features {
            f.push(Selection { installed: installed_feature(&s.state, as_str(&x.key), &c), ..x.selection });
        }
        (f, c)
    };
    let result = with_tables(&s.state, |tables, env| cost::cost(tables, env, &mut features, &mut components));
    if let Err(e) = result {
        let why = match e {
            cost::CostError::Unsupported { property } => property,
            cost::CostError::UnknownRequest { property } => property,
            cost::CostError::UnknownKey { table, .. } | cost::CostError::BadCondition { table, .. } => table,
            cost::CostError::TooDeep { .. } => "Feature (too deep)",
            cost::CostError::Mismatch => "selections",
        };
        s.log(&["CostFinalize: costing failed: ", why]);
        return Err(fail());
    }
    s.state.store_selections(&features, &components);
    s.state.costed.as_mut().expect("costed").finalized = true;
    // Run 49606840429: CostFinalize sets INSTALLLEVEL when it is unset.
    if s.state.get("INSTALLLEVEL").is_empty() {
        s.state.set("INSTALLLEVEL", "1");
    }
    s.state.set("CostingComplete", "1");
    Ok(())
}

/// `f` on the tables costing reads, after `CostInitialize`, and the state.
pub(crate) fn with_tables<A: Alloc, R>(state: &State<A>, f: impl FnOnce(&Tables<'_, '_>, &State<A>) -> R) -> R {
    let a = &state.a;
    let costed = state.costed.as_ref().expect("costed");
    let mut feature_rows: Vec<FeatureRow<'_>, A> = Vec::new_in(a.clone());
    for f in &costed.features {
        feature_rows.push(FeatureRow {
            key: as_str(&f.key),
            parent: f.parent.as_ref().map(as_str),
            level: f.level,
            attributes: f.attributes,
        });
    }
    let mut component_rows: Vec<ComponentRow<'_>, A> = Vec::new_in(a.clone());
    for c in &costed.components {
        component_rows.push(ComponentRow {
            key: as_str(&c.key),
            attributes: c.attributes,
            condition: c.condition.as_ref().map(as_str),
        });
    }
    let mut links: Vec<FeatureComponent<'_>, A> = Vec::new_in(a.clone());
    if let Some(t) = state.table("FeatureComponents") {
        let (f, c) = (t.column("Feature_"), t.column("Component_"));
        for r in &t.rows {
            if let (Some(f), Some(c)) = (str_at(r, f), str_at(r, c)) {
                links.push(FeatureComponent { feature: f, component: c });
            }
        }
    }
    let mut conditions: Vec<ConditionRow<'_>, A> = Vec::new_in(a.clone());
    if let Some(t) = state.table("Condition") {
        let (f, l, c) = (t.column("Feature_"), t.column("Level"), t.column("Condition"));
        for r in &t.rows {
            if let (Some(f), Some(l)) = (str_at(r, f), int_at(r, l)) {
                conditions.push(ConditionRow { feature: f, level: l, condition: str_at(r, c).unwrap_or("") });
            }
        }
    }
    let tables =
        Tables { features: &feature_rows, conditions: &conditions, components: &component_rows, links: &links };
    f(&tables, state)
}

fn directory_rows<'d, A: Alloc>(dirs: &'d [Directory<A>], a: &A) -> Vec<msi_engine::directory::DirectoryRow<'d>, A> {
    let mut v = Vec::new_in(a.clone());
    for d in dirs {
        v.push(msi_engine::directory::DirectoryRow {
            key: as_str(&d.key),
            parent: d.parent.as_ref().map(as_str),
            default_dir: as_str(&d.default_dir),
        });
    }
    v
}

/// A feature's installed state: local when one of its components is
/// installed (D926: minwine keeps no component lists of its own).
fn installed_feature<A: Alloc>(state: &crate::session::State<A>, key: &str, components: &[Selection]) -> InstallState {
    let (Some(costed), Some(t)) = (state.costed.as_ref(), state.table("FeatureComponents")) else {
        return InstallState::Absent;
    };
    let (fc, cc) = (t.column("Feature_"), t.column("Component_"));
    let local = t.rows.iter().filter(|r| str_at(r, fc) == Some(key)).any(|r| {
        costed
            .components
            .iter()
            .zip(components)
            .any(|(c, sel)| Some(as_str(&c.key)) == str_at(r, cc) && sel.installed == InstallState::Local)
    });
    if local { InstallState::Local } else { InstallState::Absent }
}

/// A component's installed state: local when it is registered for the
/// product with a key path (D926).
fn installed_component<A: Alloc>(
    a: &A,
    machine: &mut dyn crate::Machine<A>,
    state: &crate::session::State<A>,
    c: &Component<A>,
) -> InstallState {
    let mut product = Vec::new_in(a.clone());
    let (Some(guid), true) = (c.guid.as_ref(), crate::register::pack(state.get("ProductCode"), &mut product)) else {
        return InstallState::Absent;
    };
    match crate::register::component_value(a, machine, as_str(guid), as_str(&product)) {
        Some(v) if !v.is_empty() => InstallState::Local,
        _ => InstallState::Absent,
    }
}

/// An installed component's directory is where its key path file is
/// (D926: the run's uninstall resolves `DATADIR` to where `SetDataDir`
/// put it, though `SetDataDir` does not run).
fn installed_directories<A: Alloc>(s: &mut Session<'_, A>) {
    let a = s.state.a.clone();
    let mut product = Vec::new_in(a.clone());
    if !crate::register::pack(s.state.get("ProductCode"), &mut product) {
        return;
    }
    let count = s.state.costed.as_ref().map_or(0, |c| c.components.len());
    for i in 0..count {
        let (guid, directory, attributes, key_path) = {
            let c = &s.state.costed.as_ref().expect("costed").components[i];
            if c.assembly.is_some() {
                // Its files are not in its directory (D1195).
                continue;
            }
            (c.guid.clone(), c.directory.clone(), c.attributes, c.key_path.clone())
        };
        let (Some(guid), Some(key_path)) = (guid, key_path) else { continue };
        if attributes & crate::session::COMPONENT_REGISTRY_KEY_PATH != 0 || s.state.file(as_str(&key_path)).is_none() {
            continue;
        }
        let Some(path) = crate::register::component_value(&a, s.machine, as_str(&guid), as_str(&product)) else {
            continue;
        };
        let Some(end) = as_str(&path).rfind('\\') else { continue };
        let folder = &as_str(&path)[..=end];
        if s.state.get(as_str(&directory)) != folder {
            let folder = text(&a, folder);
            set_target_path(&mut s.state, as_str(&directory), as_str(&folder));
        }
    }
}

// ---- the script -----------------------------------------------------------

pub(crate) fn queue<A: Alloc>(s: &mut Session<'_, A>, op: Op<A>) -> Done {
    match s.script.as_mut() {
        Some(script) => {
            script.push(op);
            Ok(())
        }
        None => {
            s.log(&["an action that writes ran outside InstallInitialize and InstallFinalize"]);
            Err(fail())
        }
    }
}

/// The components whose action is `state`: their indexes. One to remove
/// that another product has too stays.
fn components_to<A: Alloc>(s: &mut Session<'_, A>, state: InstallState) -> Vec<usize, A> {
    let a = s.state.a.clone();
    let mut out = Vec::new_in(a.clone());
    let mut product = Vec::new_in(a.clone());
    crate::register::pack(s.state.get("ProductCode"), &mut product);
    if let Some(c) = s.state.costed.as_ref() {
        for (i, x) in c.components.iter().enumerate() {
            let kept = |machine: &mut dyn Machine<A>| {
                state == InstallState::Absent
                    && x.guid
                        .as_ref()
                        .is_some_and(|g| crate::register::shared(&a, machine, as_str(g), as_str(&product)))
            };
            if x.selection.action == state && !kept(s.machine) {
                out.push(i);
            }
        }
    }
    out
}

fn component<'s, A: Alloc>(s: &'s Session<'_, A>, i: usize) -> &'s Component<A> {
    &s.state.costed.as_ref().expect("costed").components[i]
}

fn folders<A: Alloc>(s: &mut Session<'_, A>, create: bool) -> Done {
    let a = s.state.a.clone();
    let mut paths: Vec<Text<A>, A> = Vec::new_in(a.clone());
    let wanted = components_to(s, if create { InstallState::Local } else { InstallState::Absent });
    if let Some(t) = s.state.table("CreateFolder").or(None) {
        let (d, c) = (t.column("Directory_"), t.column("Component_"));
        for r in &t.rows {
            let (Some(d), Some(c)) = (str_at(r, d), str_at(r, c)) else { continue };
            if wanted.iter().any(|&i| component(s, i).key.as_slice() == c.as_bytes())
                && let Some(p) = s.state.directory_path(d)
            {
                paths.push(p);
            }
        }
    } else if !s.state.loaded("CreateFolder") {
        s.table("CreateFolder").map_err(Stop)?;
        return folders(s, create);
    }
    for mut p in paths {
        if p.last() == Some(&b'\\') {
            p.pop();
        }
        queue(s, if create { Op::CreateFolder { path: p } } else { Op::RemoveFolder { path: p } })?;
    }
    Ok(())
}

/// The Media row that holds sequence `seq`: its cabinet.
fn cabinet_for<A: Alloc>(s: &Session<'_, A>, seq: i32) -> Option<Text<A>> {
    let t = s.state.table("Media")?;
    let (last, cab) = (t.column("LastSequence"), t.column("Cabinet"));
    let mut best: Option<(i32, Option<&str>)> = None;
    for r in &t.rows {
        let l = int_at(r, last).unwrap_or(0);
        if l >= seq && best.is_none_or(|(b, _)| l < b) {
            best = Some((l, str_at(r, cab)));
        }
    }
    best.and_then(|(_, c)| c).map(|c| text(&s.state.a, c))
}

fn install_files<A: Alloc>(s: &mut Session<'_, A>) -> Done {
    let a = s.state.a.clone();
    let short_source = s.package.word_count() & 1 != 0;
    let local = components_to(s, InstallState::Local);
    let mut ops: Vec<Op<A>, A> = Vec::new_in(a.clone());
    {
        let costed = s.state.costed.as_ref().expect("costed");
        let mut files: Vec<(usize, &File<A>), A> = Vec::new_in(a.clone());
        for (i, f) in costed.files.iter().enumerate() {
            if local.contains(&f.component) {
                files.push((i, f));
            }
        }
        // In place: a stable sort of more than a few elements takes its
        // buffer from the global allocator, which guest DLLs refuse. The
        // table index keeps the stable order among equal sequences.
        files.sort_unstable_by_key(|&(i, f)| (f.sequence, i));
        for (_, f) in files {
            let comp = &costed.components[f.component];
            let Some(path) = s.state.target_path(f, s.state.file_name(f)) else {
                s.machine.log("InstallFiles: a component's directory has no target path");
                return Err(fail());
            };
            let source = if f.is_compressed(costed.compressed) {
                let Some(cabinet) = cabinet_for(s, f.sequence) else {
                    s.machine.log("InstallFiles: no Media row with a cabinet holds a file's sequence");
                    return Err(fail());
                };
                Source::Cabinet { cabinet, key: f.key.clone() }
            } else {
                let rows = directory_rows(&costed.directories, &a);
                let mut src = Vec::new_in(a.clone());
                let mut env_root = crate::session::State::new(a.clone());
                env_root.set("SourceDir", "\\");
                if msi_engine::directory::source(
                    &rows,
                    as_str(&comp.directory),
                    &env_root,
                    short_source,
                    &mut crate::Out(&mut src),
                )
                .is_err()
                {
                    s.machine.log("InstallFiles: a component's directory has no source path");
                    return Err(fail());
                }
                let name = as_str(&f.name);
                let name = match name.split_once('|') {
                    Some((short, long)) => {
                        if short_source {
                            short
                        } else {
                            long
                        }
                    }
                    None => name,
                };
                let mut rel = text(&a, as_str(&src).trim_start_matches('\\'));
                rel.extend_from_slice(name.as_bytes());
                Source::Uncompressed { path: rel }
            };
            // A Version that names another File row is a companion file:
            // its version decides (Microsoft's "Companion Files").
            let version = f.version.as_ref().and_then(|v| {
                let v = as_str(v);
                version::parse(v).or_else(|| {
                    costed
                        .files
                        .iter()
                        .find(|x| x.key.as_slice() == v.as_bytes())?
                        .version
                        .as_ref()
                        .and_then(|cv| version::parse(as_str(cv)))
                })
            });
            ops.push(Op::InstallFile {
                path,
                source,
                size: u64::try_from(f.size).unwrap_or(0),
                version,
                languages: f.language.clone().unwrap_or_else(|| Vec::new_in(a.clone())),
            });
        }
    }
    for op in ops {
        queue(s, op)?;
    }
    // The folders created so far, by this action and CreateFolders, are
    // recorded in `Installer\Folders` (D926).
    if all_users(s) && !crate::register::removing_product(s) {
        let key = crate::register::folders_key(&s.state.a);
        queue(s, Op::RecordFolders { key })?;
    }
    Ok(())
}

fn remove_files<A: Alloc>(s: &mut Session<'_, A>) -> Done {
    let a = s.state.a.clone();
    if s.has_rows("RemoveFile").map_err(Stop)? {
        s.log(&[
            "RemoveFiles: the RemoveFile table has rows, which minwine does not apply yet; the install fails (D925)",
        ]);
        return Err(fail());
    }
    let absent = components_to(s, InstallState::Absent);
    let mut ops: Vec<Op<A>, A> = Vec::new_in(a.clone());
    {
        let costed = s.state.costed.as_ref().expect("costed");
        for f in &costed.files {
            if !absent.contains(&f.component) {
                continue;
            }
            let Some(path) = s.state.target_path(f, s.state.file_name(f)) else { continue };
            ops.push(Op::RemoveFile { path });
        }
    }
    for op in ops {
        queue(s, op)?;
    }
    if crate::register::removing_product(s) {
        remove_recorded_folders(s)?;
    }
    Ok(())
}

/// The folders `Installer\Folders` records that hold a removed
/// component's folder go, deepest first, when the uninstall leaves them
/// empty, and so do their records (D926).
fn remove_recorded_folders<A: Alloc>(s: &mut Session<'_, A>) -> Done {
    let a = s.state.a.clone();
    let k = crate::register::folders_key(&a);
    let mut recorded = Vec::new_in(a.clone());
    s.machine.names(k.key(), false, &mut recorded);
    let mut dirs: Vec<Text<A>, A> = Vec::new_in(a.clone());
    let absent = components_to(s, InstallState::Absent);
    for &i in absent.iter() {
        let c = component(s, i);
        let path = match &c.assembly {
            Some(Assembly::Shared { entry, .. }) => {
                for folder in ["Manifests", "Catalogs"] {
                    let mut p = s.state.assembly_store();
                    p.extend_from_slice(folder.as_bytes());
                    p.push(b'\\');
                    dirs.push(p);
                }
                let mut p = s.state.assembly_store();
                p.extend_from_slice(entry);
                p.push(b'\\');
                Some(p)
            }
            _ => s.state.directory_path(as_str(&c.directory)),
        };
        if let Some(p) = path {
            dirs.push(p);
        }
    }
    let mut chosen: Vec<(usize, Text<A>), A> = Vec::new_in(a.clone());
    for r in &recorded {
        let held = dirs.iter().any(|d| d.len() >= r.len() && d[..r.len()].eq_ignore_ascii_case(r));
        if held && !chosen.iter().any(|(_, c)| c == r) {
            chosen.push((chosen.len(), r.clone()));
        }
    }
    // Deepest first, in place (see install_files); ties keep their order.
    chosen.sort_unstable_by_key(|(i, r)| (core::cmp::Reverse(r.len()), *i));
    for (_, r) in chosen {
        let mut path = r.clone();
        if path.last() == Some(&b'\\') {
            path.pop();
        }
        queue(s, Op::RemoveFolder { path })?;
        queue(s, Op::RemoveValue { key: k.clone(), name: r, multi: None })?;
    }
    Ok(())
}

/// A Registry row as the table holds it: root, key, name, value and the
/// component's index.
type RawRow<A> = (i32, Text<A>, Option<Text<A>>, Option<Text<A>>, usize);

/// A Registry row, formatted.
struct RegRow<A: Alloc> {
    key: RegKey<A>,
    name: Option<Text<A>>,
    value: Option<Text<A>>,
}

fn registry_values<A: Alloc>(s: &mut Session<'_, A>, write: bool) -> Done {
    let a = s.state.a.clone();
    let wanted = components_to(s, if write { InstallState::Local } else { InstallState::Absent });
    let mut rows: Vec<RegRow<A>, A> = Vec::new_in(a.clone());
    if s.table("Registry").map_err(Stop)?.is_none() {
        return Ok(());
    }
    let Some(t) = s.state.table("Registry") else { return Ok(()) };
    let (rc, kc, nc, vc, cc) =
        (t.column("Root"), t.column("Key"), t.column("Name"), t.column("Value"), t.column("Component_"));
    let mut raw: Vec<RawRow<A>, A> = Vec::new_in(a.clone());
    for r in &t.rows {
        let Some(comp) = str_at(r, cc) else { continue };
        let Some(&ci) = wanted
            .iter()
            .find(|&&i| s.state.costed.as_ref().expect("costed").components[i].key.as_slice() == comp.as_bytes())
        else {
            continue;
        };
        raw.push((
            int_at(r, rc).unwrap_or(-2),
            text(&a, str_at(r, kc).unwrap_or("")),
            str_at(r, nc).map(|v| text(&a, v)),
            str_at(r, vc).map(|v| text(&a, v)),
            ci,
        ));
    }
    let options = msi_engine::format::Options { short_file_paths: true };
    for (root, key, name, value, ci) in &raw {
        let Some(root) = root_of(s, *root) else {
            s.log(&["Registry: a row has an unknown Root"]);
            return Err(fail());
        };
        let (root, prefix) = match root {
            Root::ClassesRoot => {
                if all_users(s) {
                    (Root::LocalMachine, "Software\\Classes\\")
                } else {
                    (Root::CurrentUser, "Software\\Classes\\")
                }
            }
            r => (r, ""),
        };
        let formatted = s.state.format(as_str(key));
        let mut path = text(&a, prefix);
        path.extend_from_slice(as_str(&formatted).trim_matches('\\').as_bytes());
        let wow64_32 = component(s, *ci).attributes & COMPONENT_64BIT == 0;
        rows.push(RegRow {
            key: RegKey { root, path, wow64_32 },
            name: name.as_ref().map(|n| s.state.format(as_str(n))),
            value: value.as_ref().map(|v| s.state.format_with(as_str(v), options)),
        });
    }
    for r in rows {
        let name = r.name.as_ref().map(as_str);
        let special = r.value.is_none() && matches!(name, Some("+" | "-" | "*") | None);
        let op = if write {
            if special {
                // A `-` row creates nothing at install time (D926).
                if name == Some("-") {
                    continue;
                }
                Op::CreateKey { key: r.key }
            } else {
                let value = r.value.as_ref().map(as_str).unwrap_or("");
                let Ok(value) = registry::encode(&a, value) else {
                    s.log(&["WriteRegistryValues: a #x value has a digit that is not hexadecimal"]);
                    return Err(fail());
                };
                Op::WriteValue { key: r.key, name: r.name.unwrap_or_else(|| Vec::new_in(a.clone())), value }
            }
        } else if special {
            match name {
                Some("-" | "*") => Op::RemoveKey { key: r.key },
                // A `+` key stays after the uninstall (D926).
                Some("+") => continue,
                _ => Op::RemoveEmptyKey { key: r.key },
            }
        } else {
            let value = r.value.as_ref().map(as_str).unwrap_or("");
            let multi = registry::encode(&a, value)
                .ok()
                .filter(|v| v.ty == crate::value_type::MULTI_SZ && v.combine != registry::Combine::Replace)
                .map(|v| v.data);
            Op::RemoveValue { key: r.key, name: r.name.unwrap_or_else(|| Vec::new_in(a.clone())), multi }
        };
        queue(s, op)?;
    }
    Ok(())
}

fn install_finalize<A: Alloc>(s: &mut Session<'_, A>) -> Done {
    let Some(ops) = s.script.take() else {
        s.log(&["InstallFinalize: InstallInitialize did not run"]);
        return Err(fail());
    };
    let a = s.state.a.clone();
    let mode = text(&a, s.state.get("REINSTALLMODE"));
    let language = s.state.get("ProductLanguage").parse::<u16>().unwrap_or(0);
    let settings = script::Settings { reinstall_mode: as_str(&mode), product_language: language };
    match script::run(&a, s.machine, s.package, &ops, settings) {
        Ok(()) => Ok(()),
        Err(_) => Err(fail()),
    }
}
