//! The install script: what the actions between `InstallInitialize` and
//! `InstallFinalize` queue, run at `InstallFinalize` with rollback (D925).
//!
//! Each operation records how to undo itself before it changes anything:
//! a file it replaces or deletes is moved into `<drive>\Config.Msi` (where
//! Windows keeps its rollback files), a value it replaces keeps its type and
//! data, a key or folder it creates is deleted again. When an operation
//! fails, the done ones are undone in reverse order. When all succeed, the
//! moved files are deleted.

use alloc::vec::Vec;

use crate::custom::in_script::Ran;
use crate::registry::{self, Combine};
use crate::version::{self, Mode, New};
use crate::{Alloc, FileSource, Key, Machine, Package, Root, Text, as_str, text, value_type};

/// A registry key with its own path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegKey<A: Alloc> {
    pub root: Root,
    pub path: Text<A>,
    pub wow64_32: bool,
}

impl<A: Alloc> RegKey<A> {
    pub fn key(&self) -> Key<'_> {
        Key { root: self.root, path: as_str(&self.path), wow64_32: self.wow64_32 }
    }
}

/// Where a file's bytes are, owned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source<A: Alloc> {
    Cabinet { cabinet: Text<A>, key: Text<A> },
    Uncompressed { path: Text<A> },
}

/// One operation of the script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op<A: Alloc> {
    /// Create a folder and its missing parents.
    CreateFolder { path: Text<A> },
    /// Copy a file from the package when the versioning rules allow.
    InstallFile { path: Text<A>, source: Source<A>, size: u64, version: Option<u64>, languages: Text<A> },
    /// Delete a file, if it is there.
    RemoveFile { path: Text<A> },
    /// Remove a folder, if it is there and empty.
    RemoveFolder { path: Text<A> },
    /// Write a value (combining a `REG_MULTI_SZ` row with what is there).
    WriteValue { key: RegKey<A>, name: Text<A>, value: registry::Value<A> },
    /// Delete a value, or for an appended or prepended `REG_MULTI_SZ` row,
    /// its strings.
    RemoveValue { key: RegKey<A>, name: Text<A>, multi: Option<Text<A>> },
    /// Create a key.
    CreateKey { key: RegKey<A> },
    /// Delete a key and its subkeys.
    RemoveKey { key: RegKey<A> },
    /// Delete a key if it has no values and no subkeys.
    RemoveEmptyKey { key: RegKey<A> },
    /// Copy a file whole (the cached package, D926).
    CopyFile { from: Text<A>, to: Text<A> },
    /// Record each folder this script has created so far as an empty
    /// `REG_SZ` of `key` named with its `\` (`Installer\Folders`, D926).
    RecordFolders { key: RegKey<A> },
    /// An in-script custom action (D934): a deferred one runs here, a
    /// rollback one is kept for the rollback, a commit one for the end.
    Action(Scheduled<A>),
}

/// When an in-script custom action runs (D934).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// `msidbCustomActionTypeInScript`: in script order.
    Deferred,
    /// With `msidbCustomActionTypeRollback`: when the script is undone.
    Rollback,
    /// With `msidbCustomActionTypeCommit`: after the script succeeded.
    Commit,
}

/// Where an in-script action's program is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramFile<A: Alloc> {
    /// A Binary table row, written to `MSI<n>.tmp` in `folder` when the
    /// action runs and deleted after.
    Binary { row: Text<A>, folder: Text<A> },
    /// A file on the machine.
    Path(Text<A>),
}

/// What an in-script action runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program<A: Alloc> {
    /// Types 1 and 17: a DLL's entry point (D930).
    Dll { file: ProgramFile<A>, entry: Text<A> },
    /// Types 2, 18, 34 and 50: a process (D932, D933). Without `program`
    /// (type 34), `arguments` is the whole command line.
    Exe { program: Option<ProgramFile<A>>, arguments: Text<A>, directory: Option<Text<A>> },
}

/// An in-script custom action with all it needs, taken when its sequence
/// row was reached (D934).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scheduled<A: Alloc> {
    pub name: Text<A>,
    pub when: When,
    pub program: Program<A>,
    /// `CustomActionData`: the property named after the action.
    pub data: Text<A>,
    pub product_code: Text<A>,
    pub user_sid: Text<A>,
    pub language: u16,
    /// `msidbCustomActionTypeContinue`: the return is ignored.
    pub ignore: bool,
    /// `msidbCustomActionTypeHideTarget`: the data stays out of the log.
    pub hide: bool,
    /// `msidbCustomActionTypeAsync` on a deferred EXE action (D935).
    pub asynchronous: bool,
}

/// How to undo one change.
#[derive(Clone, Debug)]
enum Undo<A: Alloc> {
    DeleteFile(Text<A>),
    /// Move the backup back over the path.
    RestoreFile {
        backup: Text<A>,
        path: Text<A>,
    },
    RemoveDir(Text<A>),
    CreateDir(Text<A>),
    DeleteValue {
        key: RegKey<A>,
        name: Text<A>,
    },
    RestoreValue {
        key: RegKey<A>,
        name: Text<A>,
        ty: u32,
        data: Vec<u8, A>,
    },
    DeleteKey(RegKey<A>),
    CreateKey(RegKey<A>),
    /// A rollback custom action (D934).
    Action(Scheduled<A>),
}

/// What the script reads besides its operations.
#[derive(Clone, Copy, Debug)]
pub struct Settings<'a> {
    /// `REINSTALLMODE`.
    pub reinstall_mode: &'a str,
    /// `ProductLanguage`.
    pub product_language: u16,
}

/// A failed operation: its index and the Windows error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failed {
    pub op: usize,
    pub error: u32,
}

struct Run<'r, 'm, A: Alloc> {
    a: A,
    machine: &'r mut dyn Machine<A>,
    package: &'r mut dyn Package<A>,
    undo: Vec<Undo<A>, A>,
    /// Backups made, deleted after success.
    backups: Vec<Text<A>, A>,
    /// The `Config.Msi` folders this run created.
    rollback_dirs: Vec<Text<A>, A>,
    next_backup: u32,
    settings: Settings<'m>,
    /// The commit custom actions reached, in order (D934).
    commits: Vec<Scheduled<A>, A>,
    /// Asynchronous deferred EXE actions' processes (D935).
    pending: Vec<crate::session::Pending<A>, A>,
    /// A deferred action returned `ERROR_NO_MORE_ITEMS` (D935).
    skip_rest: bool,
}

/// The folder part of `path` (no trailing `\`), if it has one below a root.
fn parent(path: &str) -> Option<&str> {
    let i = path.rfind('\\')?;
    (i > 2).then(|| &path[..i])
}

/// The volume root of `path` (`C:`).
fn volume(path: &str) -> &str {
    path.get(..2).unwrap_or("C:")
}

impl<A: Alloc> Run<'_, '_, A> {
    fn log(&mut self, parts: &[&str]) {
        let mut line = Vec::new_in(self.a.clone());
        for p in parts {
            line.extend_from_slice(p.as_bytes());
        }
        self.machine.log(as_str(&line));
    }

    /// Create `path` and its missing parents, recording each.
    fn make_dirs(&mut self, path: &str) -> Result<(), u32> {
        if path.len() <= 3 || self.machine.dir_exists(path) {
            return Ok(());
        }
        if let Some(p) = parent(path) {
            self.make_dirs(p)?;
        }
        self.machine.create_dir(path)?;
        self.undo.push(Undo::RemoveDir(text(&self.a, path)));
        Ok(())
    }

    /// Move `path` aside into its volume's `Config.Msi`, recording how to
    /// put it back.
    fn back_up(&mut self, path: &str) -> Result<(), u32> {
        let mut dir = text(&self.a, volume(path));
        dir.extend_from_slice(b"\\Config.Msi");
        if !self.machine.dir_exists(as_str(&dir)) {
            self.machine.create_dir(as_str(&dir))?;
            self.rollback_dirs.push(dir.clone());
        }
        let mut backup = dir;
        loop {
            let mut name = text(&self.a, "\\");
            registry::push_decimal(&mut name, u64::from(self.next_backup));
            name.extend_from_slice(b".rbf");
            self.next_backup += 1;
            let mut candidate = backup.clone();
            candidate.extend_from_slice(&name);
            if self.machine.file_info(as_str(&candidate)).is_none() {
                backup = candidate;
                break;
            }
        }
        self.machine.move_file(path, as_str(&backup))?;
        self.backups.push(backup.clone());
        self.undo.push(Undo::RestoreFile { backup, path: text(&self.a, path) });
        Ok(())
    }

    /// Create the first missing key of `key`'s path and below, recording
    /// the first one created.
    fn make_key(&mut self, key: &RegKey<A>) -> Result<(), u32> {
        if self.machine.key_exists(key.key()) {
            return Ok(());
        }
        let path = as_str(&key.path);
        let mut first_missing = path.len();
        for (i, _) in path.match_indices('\\').chain(core::iter::once((path.len(), ""))) {
            let prefix = RegKey { root: key.root, path: text(&self.a, &path[..i]), wow64_32: key.wow64_32 };
            if !self.machine.key_exists(prefix.key()) {
                first_missing = i;
                break;
            }
        }
        self.machine.create_key(key.key())?;
        let created = RegKey { root: key.root, path: text(&self.a, &path[..first_missing]), wow64_32: key.wow64_32 };
        self.undo.push(Undo::DeleteKey(created));
        Ok(())
    }

    /// Record the current value `name` of `key` so that it comes back.
    fn remember_value(&mut self, key: &RegKey<A>, name: &str) -> Option<(u32, Vec<u8, A>)> {
        let mut old = Vec::new_in(self.a.clone());
        match self.machine.read_value(key.key(), name, &mut old) {
            Some(ty) => {
                self.undo.push(Undo::RestoreValue {
                    key: key.clone(),
                    name: text(&self.a, name),
                    ty,
                    data: old.clone(),
                });
                Some((ty, old))
            }
            None => {
                self.undo.push(Undo::DeleteValue { key: key.clone(), name: text(&self.a, name) });
                None
            }
        }
    }

    /// Record every value and subkey of `key` (depth-first) so that a
    /// deleted key comes back.
    fn remember_tree(&mut self, key: &RegKey<A>, depth: usize) {
        if depth > 32 || !self.machine.key_exists(key.key()) {
            return;
        }
        self.undo.push(Undo::CreateKey(key.clone()));
        let mut names = Vec::new_in(self.a.clone());
        self.machine.names(key.key(), false, &mut names);
        for n in &names {
            let mut data = Vec::new_in(self.a.clone());
            if let Some(ty) = self.machine.read_value(key.key(), as_str(n), &mut data) {
                self.undo.push(Undo::RestoreValue { key: key.clone(), name: n.clone(), ty, data });
            }
        }
        let mut subkeys = Vec::new_in(self.a.clone());
        self.machine.names(key.key(), true, &mut subkeys);
        for s in &subkeys {
            let mut path = key.path.clone();
            path.push(b'\\');
            path.extend_from_slice(s);
            self.remember_tree(&RegKey { root: key.root, path, wow64_32: key.wow64_32 }, depth + 1);
        }
    }

    fn op(&mut self, op: &Op<A>) -> Result<(), u32> {
        match op {
            Op::Action(action) => match action.when {
                When::Deferred => match crate::custom::in_script::run(&self.a, self.machine, self.package, action)? {
                    Ran::Done => Ok(()),
                    Ran::SkipRest => {
                        self.skip_rest = true;
                        Ok(())
                    }
                    Ran::Started { process, temporary } => {
                        self.pending.push(crate::session::Pending { action: action.name.clone(), process, temporary });
                        Ok(())
                    }
                },
                When::Rollback => {
                    self.undo.push(Undo::Action(action.clone()));
                    Ok(())
                }
                When::Commit => {
                    self.commits.push(action.clone());
                    Ok(())
                }
            },
            Op::CreateFolder { path } => self.make_dirs(as_str(path)),
            Op::InstallFile { path, source, size, version: v, languages } => {
                let path = as_str(path);
                let existing = self.machine.file_info(path);
                let new = New { version: *v, languages: as_str(languages) };
                if !version::copies(
                    new,
                    existing,
                    Mode::parse(self.settings.reinstall_mode),
                    self.settings.product_language,
                ) {
                    self.log(&["InstallFiles: kept the existing ", path, " (file versioning rules)"]);
                    return Ok(());
                }
                let mut bytes = Vec::new_in(self.a.clone());
                let src = match source {
                    Source::Cabinet { cabinet, key } => {
                        FileSource::Cabinet { cabinet: as_str(cabinet), key: as_str(key) }
                    }
                    Source::Uncompressed { path } => FileSource::Uncompressed { path: as_str(path) },
                };
                self.package.file(src, &mut bytes)?;
                if bytes.len() as u64 != *size {
                    self.log(&["InstallFiles: ", path, ": the package's bytes differ from its FileSize"]);
                }
                if let Some(dir) = parent(path) {
                    self.make_dirs(dir)?;
                }
                if existing.is_some() {
                    self.back_up(path)?;
                } else {
                    self.undo.push(Undo::DeleteFile(text(&self.a, path)));
                }
                self.machine.write_file(path, &bytes)
            }
            Op::RemoveFile { path } => {
                let path = as_str(path);
                if self.machine.file_info(path).is_some() {
                    self.back_up(path)?;
                }
                Ok(())
            }
            Op::RemoveFolder { path } => {
                let path = as_str(path);
                if self.machine.dir_exists(path) && self.machine.dir_is_empty(path) {
                    self.machine.remove_dir(path)?;
                    self.undo.push(Undo::CreateDir(text(&self.a, path)));
                }
                Ok(())
            }
            Op::WriteValue { key, name, value } => {
                self.make_key(key)?;
                let old = self.remember_value(key, as_str(name));
                if value.ty == value_type::MULTI_SZ && value.combine != Combine::Replace {
                    let old = old.filter(|(ty, _)| *ty == value_type::MULTI_SZ).map(|(_, d)| d);
                    let data =
                        registry::combine_multi(&self.a, old.as_deref().unwrap_or(&[]), &value.data, value.combine);
                    return self.machine.write_value(key.key(), as_str(name), value_type::MULTI_SZ, &data);
                }
                self.machine.write_value(key.key(), as_str(name), value.ty, &value.data)
            }
            Op::RemoveValue { key, name, multi } => {
                let Some((ty, old)) = self.remember_value(key, as_str(name)) else {
                    self.undo.pop();
                    return Ok(());
                };
                match multi {
                    Some(strings) if ty == value_type::MULTI_SZ => {
                        let left = registry::remove_multi(&self.a, &old, strings);
                        if left.len() > 2 {
                            return self.machine.write_value(key.key(), as_str(name), ty, &left);
                        }
                        self.machine.delete_value(key.key(), as_str(name))
                    }
                    _ => self.machine.delete_value(key.key(), as_str(name)),
                }?;
                // A key the removal leaves empty goes too (D926).
                self.drop_if_empty(key)
            }
            Op::CreateKey { key } => self.make_key(key),
            Op::RemoveKey { key } => {
                if !self.machine.key_exists(key.key()) {
                    return Ok(());
                }
                self.remember_tree(key, 0);
                self.machine.delete_key(key.key())
            }
            Op::CopyFile { from, to } => {
                let to = as_str(to);
                if let Some(dir) = parent(to) {
                    self.make_dirs(dir)?;
                }
                self.machine.copy_file(as_str(from), to)?;
                self.undo.push(Undo::DeleteFile(text(&self.a, to)));
                Ok(())
            }
            Op::RecordFolders { key } => {
                let mut dirs = Vec::new_in(self.a.clone());
                for u in &self.undo {
                    if let Undo::RemoveDir(p) = u {
                        dirs.push(p.clone());
                    }
                }
                if dirs.is_empty() {
                    return Ok(());
                }
                self.make_key(key)?;
                for mut d in dirs {
                    d.push(b'\\');
                    self.remember_value(key, as_str(&d));
                    self.machine.write_value(key.key(), as_str(&d), value_type::SZ, &[0, 0])?;
                }
                Ok(())
            }
            Op::RemoveEmptyKey { key } => self.drop_if_empty(key),
        }
    }

    /// Delete `key` if it exists with no values and no subkeys.
    fn drop_if_empty(&mut self, key: &RegKey<A>) -> Result<(), u32> {
        let mut names = Vec::new_in(self.a.clone());
        if !self.machine.names(key.key(), false, &mut names) || !names.is_empty() {
            return Ok(());
        }
        if self.machine.names(key.key(), true, &mut names) && names.is_empty() {
            self.undo.push(Undo::CreateKey(key.clone()));
            return self.machine.delete_key(key.key());
        }
        Ok(())
    }

    fn roll_back(&mut self) {
        while let Some(u) = self.undo.pop() {
            let ok = match &u {
                Undo::DeleteFile(p) => self.machine.delete_file(as_str(p)).is_ok(),
                Undo::RestoreFile { backup, path } => {
                    let _ = self.machine.delete_file(as_str(path));
                    let moved = self.machine.move_file(as_str(backup), as_str(path)).is_ok();
                    self.backups.retain(|b| b != backup);
                    moved
                }
                Undo::RemoveDir(p) => self.machine.remove_dir(as_str(p)).is_ok(),
                Undo::CreateDir(p) => self.machine.create_dir(as_str(p)).is_ok(),
                Undo::DeleteValue { key, name } => self.machine.delete_value(key.key(), as_str(name)).is_ok(),
                Undo::RestoreValue { key, name, ty, data } => {
                    self.machine.write_value(key.key(), as_str(name), *ty, data).is_ok()
                }
                Undo::DeleteKey(k) => self.machine.delete_key(k.key()).is_ok(),
                Undo::CreateKey(k) => self.machine.create_key(k.key()).is_ok(),
                // Its return is logged and changes nothing (D934).
                Undo::Action(action) => {
                    let _ = crate::custom::in_script::run(&self.a, self.machine, self.package, action);
                    true
                }
            };
            if !ok {
                self.log(&["rollback: an undo step failed; the machine may keep part of the install"]);
            }
        }
    }

    /// Wait for the asynchronous actions' processes; their exit codes are
    /// logged and ignored, as for immediate ones (D933, D935).
    fn wait_pending(&mut self) {
        let pending = core::mem::replace(&mut self.pending, Vec::new_in(self.a.clone()));
        for crate::session::Pending { action: name, process, temporary } in &pending {
            let mut code = Vec::new_in(self.a.clone());
            match self.machine.wait_process(*process) {
                Ok(c) => {
                    registry::push_decimal(&mut code, u64::from(c));
                    self.log(&["custom action ", as_str(name), ": its program exited with ", as_str(&code)]);
                }
                Err(e) => {
                    registry::push_decimal(&mut code, u64::from(e));
                    self.log(&[
                        "custom action ",
                        as_str(name),
                        ": its program could not be waited for (error ",
                        as_str(&code),
                        ")",
                    ]);
                }
            }
            if let Some(path) = temporary {
                let _ = self.machine.delete_file(as_str(path));
            }
        }
    }

    fn clean_up(&mut self) {
        let backups = core::mem::replace(&mut self.backups, Vec::new_in(self.a.clone()));
        for b in &backups {
            let _ = self.machine.delete_file(as_str(b));
        }
        let dirs = core::mem::replace(&mut self.rollback_dirs, Vec::new_in(self.a.clone()));
        for d in &dirs {
            let _ = self.machine.remove_dir(as_str(d));
        }
    }
}

/// Run `ops`. On a failure the done operations are undone and the failure
/// is returned.
pub fn run<A: Alloc>(
    a: &A,
    machine: &mut dyn Machine<A>,
    package: &mut dyn Package<A>,
    ops: &[Op<A>],
    settings: Settings<'_>,
) -> Result<(), Failed> {
    let mut r = Run {
        a: a.clone(),
        machine,
        package,
        undo: Vec::new_in(a.clone()),
        backups: Vec::new_in(a.clone()),
        rollback_dirs: Vec::new_in(a.clone()),
        next_backup: 1,
        settings,
        commits: Vec::new_in(a.clone()),
        pending: Vec::new_in(a.clone()),
        skip_rest: false,
    };
    for (i, op) in ops.iter().enumerate() {
        if r.skip_rest {
            r.log(&["script: a custom action skips the rest of the script"]);
            break;
        }
        if let Err(error) = r.op(op) {
            let mut code = Vec::new_in(a.clone());
            registry::push_decimal(&mut code, u64::from(error));
            r.log(&["script: operation failed with error ", as_str(&code), "; rolling back"]);
            r.wait_pending();
            r.roll_back();
            r.clean_up();
            return Err(Failed { op: i, error });
        }
    }
    r.wait_pending();
    // Commit actions run once the script has succeeded; a failing one
    // starts the rollback of every rollback action written so far (Learn,
    // "Commit Custom Actions", run 49816191734, D934, D935).
    let commits = core::mem::replace(&mut r.commits, Vec::new_in(a.clone()));
    for action in &commits {
        if let Err(error) = crate::custom::in_script::run(a, r.machine, r.package, action) {
            r.log(&["script: commit custom action ", as_str(&action.name), " failed; rolling back"]);
            r.roll_back();
            r.clean_up();
            return Err(Failed { op: ops.len(), error });
        }
    }
    r.clean_up();
    Ok(())
}

#[cfg(test)]
mod tests;
