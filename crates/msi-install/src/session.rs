//! The install session: its properties, the package's tables it has read,
//! and, from `CostFinalize`, the features', components' and files' states
//! and paths. [`State`] is what `msi_engine`'s grammars read (its `Env`);
//! [`Session`] adds the package, the machine and the script.

use alloc::vec::Vec;

use msi_engine::cost::Selection;
use msi_engine::{Env, Sink, State as InstallState, Symbol};

use crate::script::Op;
use crate::{Alloc, Field, Machine, Package, Table, Text, as_str, text};

/// What the caller gives the session.
#[derive(Clone, Copy, Debug, Default)]
pub struct Init<'a> {
    /// The system properties (Microsoft's "Property Reference": the
    /// folders, `VersionNT`, `ALLUSERS` defaults and the rest), set before
    /// the package's Property table, which they do not override.
    pub system: &'a [(&'a str, &'a str)],
    /// The process environment, for `[%NAME]`.
    pub environment: &'a [(&'a str, &'a str)],
    /// `MsiInstallProduct`'s `szCommandLine`.
    pub command_line: &'a str,
    /// The package's full path (`OriginalDatabase`).
    pub package_path: &'a str,
}

/// A feature of the Feature table, with its states.
#[derive(Clone, Debug)]
pub struct Feature<A: Alloc> {
    pub key: Text<A>,
    pub parent: Option<Text<A>>,
    pub level: i32,
    pub attributes: u32,
    pub selection: Selection,
}

/// A component of the Component table, with its states.
#[derive(Clone, Debug)]
pub struct Component<A: Alloc> {
    pub key: Text<A>,
    pub guid: Option<Text<A>>,
    pub directory: Text<A>,
    pub attributes: u32,
    pub condition: Option<Text<A>>,
    pub key_path: Option<Text<A>>,
    /// Its MsiAssembly row's, if it has one.
    pub assembly: Option<Assembly<A>>,
    pub selection: Selection,
}

/// What a component's MsiAssembly row makes of it (D1195).
#[derive(Clone, Debug)]
pub enum Assembly<A: Alloc> {
    /// A shared Win32 assembly or publisher policy: its entry in the
    /// side-by-side store and the File key of its manifest.
    Shared { entry: Text<A>, manifest: Text<A> },
    /// A .NET assembly, one private to an application, or one whose
    /// identity names no entry. Not implemented.
    Unsupported,
}

/// A row of the File table.
#[derive(Clone, Debug)]
pub struct File<A: Alloc> {
    pub key: Text<A>,
    /// Index into [`Costed::components`].
    pub component: usize,
    /// `short|long`, or one name.
    pub name: Text<A>,
    pub size: i32,
    pub version: Option<Text<A>>,
    pub language: Option<Text<A>>,
    pub attributes: i32,
    pub sequence: i32,
}

impl<A: Alloc> File<A> {
    /// Whether it is in a cabinet; `package` is whether the package's files are.
    pub(crate) fn is_compressed(&self, package: bool) -> bool {
        /// `msidbFileAttributesNoncompressed`.
        const NONCOMPRESSED: i32 = 0x2000;
        /// `msidbFileAttributesCompressed`.
        const COMPRESSED: i32 = 0x4000;
        self.attributes & COMPRESSED != 0 || self.attributes & NONCOMPRESSED == 0 && package
    }
}

/// A row of the Directory table.
#[derive(Clone, Debug)]
pub struct Directory<A: Alloc> {
    pub key: Text<A>,
    pub parent: Option<Text<A>>,
    pub default_dir: Text<A>,
    /// Whether `CostFinalize` set its property (rather than the caller or
    /// the command line), so that a new path for a parent moves it.
    pub resolved: bool,
}

/// The states and rows `CostInitialize` reads and `CostFinalize` sets.
#[derive(Clone, Debug)]
pub struct Costed<A: Alloc> {
    pub features: Vec<Feature<A>, A>,
    pub components: Vec<Component<A>, A>,
    pub files: Vec<File<A>, A>,
    pub directories: Vec<Directory<A>, A>,
    /// Whether the package keeps its files in cabinets, those that do not say.
    pub compressed: bool,
    /// Whether `CostFinalize` has run: states are readable.
    pub finalized: bool,
}

/// `msidbComponentAttributes64bit`.
pub const COMPONENT_64BIT: u32 = 0x100;
/// `msidbComponentAttributesRegistryKeyPath`.
pub const COMPONENT_REGISTRY_KEY_PATH: u32 = 0x4;

/// The properties, environment, tables and states.
#[derive(Debug)]
pub struct State<A: Alloc> {
    pub(crate) a: A,
    /// Sorted by name (case sensitive, as property names are).
    props: Vec<(Text<A>, Text<A>), A>,
    environment: Vec<(Text<A>, Text<A>), A>,
    tables: Vec<(Text<A>, Option<Table<A>>), A>,
    pub costed: Option<Costed<A>>,
    /// Set for an in-script custom action's session (D934): what
    /// `MsiGetMode` and `MsiGetLanguage` answer there.
    pub deferred: Option<Deferred>,
}

/// An in-script custom action's session (D934).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deferred {
    pub when: crate::script::When,
    /// The product's language, for `MsiGetLanguage`.
    pub language: u16,
}

impl<A: Alloc> State<A> {
    pub fn new(a: A) -> State<A> {
        State {
            props: Vec::new_in(a.clone()),
            environment: Vec::new_in(a.clone()),
            tables: Vec::new_in(a.clone()),
            costed: None,
            deferred: None,
            a,
        }
    }

    fn find(&self, name: &str) -> Result<usize, usize> {
        self.props.binary_search_by(|(k, _)| k.as_slice().cmp(name.as_bytes()))
    }

    /// Property `name`'s value; empty when it is not set.
    pub fn get(&self, name: &str) -> &str {
        self.find(name).map_or("", |i| as_str(&self.props[i].1))
    }

    /// Set property `name`; an empty value deletes it.
    pub fn set(&mut self, name: &str, value: &str) {
        match (self.find(name), value.is_empty()) {
            (Ok(i), true) => {
                self.props.remove(i);
            }
            (Ok(i), false) => self.props[i].1 = text(&self.a, value),
            (Err(_), true) => {}
            (Err(i), false) => self.props.insert(i, (text(&self.a, name), text(&self.a, value))),
        }
    }

    /// The set properties, sorted by name.
    pub fn properties(&self) -> impl Iterator<Item = (&str, &str)> {
        self.props.iter().map(|(k, v)| (as_str(k), as_str(v)))
    }

    pub(crate) fn set_environment(&mut self, environment: &[(&str, &str)]) {
        for (k, v) in environment {
            self.environment.push((text(&self.a, k), text(&self.a, v)));
        }
    }

    /// Format `template` (a Formatted column) into a new text.
    pub fn format(&self, template: &str) -> Text<A> {
        self.format_with(template, msi_engine::format::Options::default())
    }

    pub fn format_with(&self, template: &str, options: msi_engine::format::Options) -> Text<A> {
        let mut out = Vec::new_in(self.a.clone());
        msi_engine::format::format(template, self, None, options, &mut crate::Out(&mut out));
        out
    }

    /// Whether condition `statement` holds: an empty one does; an invalid
    /// one is `Err`.
    pub fn condition(&self, statement: Option<&str>) -> Result<bool, BadCondition> {
        use msi_engine::condition::Outcome;
        match msi_engine::condition::evaluate(statement.unwrap_or(""), self) {
            Outcome::True | Outcome::None => Ok(true),
            Outcome::False => Ok(false),
            Outcome::Error => Err(BadCondition),
        }
    }

    /// Table `name` if it has been loaded and exists.
    pub fn table(&self, name: &str) -> Option<&Table<A>> {
        self.tables.iter().find(|(n, _)| n.as_slice() == name.as_bytes()).and_then(|(_, t)| t.as_ref())
    }

    pub(crate) fn loaded(&self, name: &str) -> bool {
        self.tables.iter().any(|(n, _)| n.as_slice() == name.as_bytes())
    }

    pub(crate) fn store_table(&mut self, name: &str, table: Option<Table<A>>) {
        self.tables.push((text(&self.a, name), table));
    }

    /// The features' and the components' selections; empty before
    /// `CostInitialize`.
    pub(crate) fn selections(&self) -> (Vec<Selection, A>, Vec<Selection, A>) {
        let (mut f, mut c) = (Vec::new_in(self.a.clone()), Vec::new_in(self.a.clone()));
        if let Some(costed) = self.costed.as_ref() {
            f.extend(costed.features.iter().map(|x| x.selection));
            c.extend(costed.components.iter().map(|x| x.selection));
        }
        (f, c)
    }

    /// Set what [`State::selections`] gives.
    pub(crate) fn store_selections(&mut self, features: &[Selection], components: &[Selection]) {
        let Some(costed) = self.costed.as_mut() else { return };
        for (f, sel) in costed.features.iter_mut().zip(features) {
            f.selection = *sel;
        }
        for (c, sel) in costed.components.iter_mut().zip(components) {
            c.selection = *sel;
        }
    }

    /// Read these tables again when they are next asked for: a custom action
    /// may have added temporary rows to them (D1197). Rows added to a table
    /// that costing has read are not seen.
    pub(crate) fn after_custom_action(&mut self) {
        self.tables.retain(|(n, _)| !matches!(n.as_slice(), b"Registry" | b"CreateFolder"));
    }

    /// The target path of directory `key` (with its `\`), as its property
    /// or the Directory table says.
    pub fn directory_path(&self, key: &str) -> Option<Text<A>> {
        let costed = self.costed.as_ref()?;
        let rows: Vec<msi_engine::directory::DirectoryRow<'_>, A> = {
            let mut v = Vec::new_in(self.a.clone());
            for d in &costed.directories {
                v.push(msi_engine::directory::DirectoryRow {
                    key: as_str(&d.key),
                    parent: d.parent.as_ref().map(as_str),
                    default_dir: as_str(&d.default_dir),
                });
            }
            v
        };
        let mut out = Vec::new_in(self.a.clone());
        msi_engine::directory::target(&rows, key, self, &mut crate::Out(&mut out)).ok()?;
        Some(out)
    }

    /// The component of `key`.
    pub fn component(&self, key: &str) -> Option<(usize, &Component<A>)> {
        let c = self.costed.as_ref()?;
        c.components.iter().enumerate().find(|(_, c)| c.key.as_slice() == key.as_bytes())
    }

    /// The file of `key`.
    pub fn file(&self, key: &str) -> Option<&File<A>> {
        self.costed.as_ref()?.files.iter().find(|f| f.key.as_slice() == key.as_bytes())
    }

    /// A file's name in its directory: the long name, or the short one
    /// under `SHORTFILENAMES`.
    pub fn file_name<'f>(&self, file: &'f File<A>) -> &'f str {
        let name = as_str(&file.name);
        let short = !self.get("SHORTFILENAMES").is_empty();
        match name.split_once('|') {
            Some((s, l)) => {
                if short {
                    s
                } else {
                    l
                }
            }
            None => name,
        }
    }

    /// Where `file` is or goes: its component's directory, or its place in
    /// the side-by-side store when the component is a shared assembly
    /// (D1195). `None` when the directory has no target path.
    pub fn target_path(&self, file: &File<A>, name: &str) -> Option<Text<A>> {
        let component = &self.costed.as_ref()?.components[file.component];
        let Some(Assembly::Shared { entry, manifest }) = &component.assembly else {
            let mut path = self.directory_path(as_str(&component.directory))?;
            path.extend_from_slice(name.as_bytes());
            return Some(path);
        };
        let mut path = self.assembly_store();
        // Manifests and catalogs are kept apart from the assembly's files.
        let catalog = name.len() >= 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".cat");
        let (folder, suffix) = match (file.key == *manifest, catalog) {
            (true, _) => ("Manifests\\", ".manifest"),
            (_, true) => ("Catalogs\\", ".cat"),
            _ => ("", ""),
        };
        path.extend_from_slice(folder.as_bytes());
        path.extend_from_slice(entry);
        if suffix.is_empty() {
            path.push(b'\\');
            path.extend_from_slice(name.as_bytes());
        } else {
            path.extend_from_slice(suffix.as_bytes());
        }
        Some(path)
    }

    /// The side-by-side store, with its `\`.
    pub(crate) fn assembly_store(&self) -> Text<A> {
        let mut path = text(&self.a, self.get("WindowsFolder").trim_end_matches('\\'));
        path.extend_from_slice(b"\\WinSxS\\");
        path
    }

    /// Where a component is or will be: its directory when its action
    /// (or, with no action, its installed state) is local.
    fn component_local(&self, c: &Component<A>) -> bool {
        let s = c.selection;
        if s.action != InstallState::Unknown {
            s.action == InstallState::Local
        } else {
            s.installed == InstallState::Local
        }
    }
}

impl<A: Alloc> Env for State<A> {
    fn property(&self, name: &str) -> Option<&str> {
        Some(self.get(name)).filter(|v| !v.is_empty())
    }

    fn environment(&self, name: &str) -> Option<&str> {
        self.environment.iter().find(|(k, _)| msi_engine::text::eq_ignore_case(as_str(k), name)).map(|(_, v)| as_str(v))
    }

    fn state(&self, symbol: Symbol, key: &str) -> Option<InstallState> {
        let costed = self.costed.as_ref()?;
        if !costed.finalized {
            return None;
        }
        let selection = match symbol {
            Symbol::ComponentAction | Symbol::ComponentInstalled => {
                costed.components.iter().find(|c| c.key.as_slice() == key.as_bytes()).map(|c| c.selection)
            }
            Symbol::FeatureAction | Symbol::FeatureInstalled => {
                costed.features.iter().find(|f| f.key.as_slice() == key.as_bytes()).map(|f| f.selection)
            }
        };
        let Some(s) = selection else { return Some(InstallState::Unknown) };
        Some(match symbol {
            Symbol::ComponentAction | Symbol::FeatureAction => s.action,
            _ => s.installed,
        })
    }

    fn file_path(&self, key: &str, short: bool, out: &mut dyn Sink) {
        let Some(file) = self.file(key) else { return };
        let Some(costed) = self.costed.as_ref() else { return };
        let component = &costed.components[file.component];
        if !costed.finalized || !self.component_local(component) {
            return;
        }
        let name = as_str(&file.name);
        let name = match name.split_once('|') {
            Some((s, l)) => {
                if short {
                    s
                } else {
                    l
                }
            }
            None => name,
        };
        if let Some(path) = self.target_path(file, name) {
            out.push_str(as_str(&path));
        }
    }

    fn component_directory(&self, key: &str, out: &mut dyn Sink) {
        let Some((_, c)) = self.component(key) else { return };
        if !self.costed.as_ref().is_some_and(|c| c.finalized) || !self.component_local(c) {
            return;
        }
        if let Some(dir) = self.directory_path(as_str(&c.directory)) {
            out.push_str(as_str(&dir));
        }
    }
}

/// The install session.
/// A condition that is not valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadCondition;

pub struct Session<'m, A: Alloc> {
    pub state: State<A>,
    pub package: &'m mut dyn Package<A>,
    pub machine: &'m mut dyn Machine<A>,
    /// The script, from `InstallInitialize` to `InstallFinalize`.
    pub script: Option<Vec<Op<A>, A>>,
    /// Asynchronous EXE custom actions the running sequence waits for at
    /// its end (D932).
    pub pending: Vec<Pending<A>, A>,
}

/// An asynchronous EXE custom action that has not been waited for (D932).
#[derive(Debug)]
pub struct Pending<A: Alloc> {
    pub action: Text<A>,
    /// The machine's token for the process.
    pub process: u64,
    /// A type 2 action's temporary file, deleted once the process ends.
    pub temporary: Option<Text<A>>,
}

impl<A: Alloc> core::fmt::Debug for Session<'_, A> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Session")
            .field("script", &self.script.as_ref().map(|s| s.len()))
            .field("pending", &self.pending.len())
            .finish_non_exhaustive()
    }
}

impl<'m, A: Alloc> Session<'m, A> {
    pub fn new(a: A, package: &'m mut dyn Package<A>, machine: &'m mut dyn Machine<A>) -> Session<'m, A> {
        Session { state: State::new(a.clone()), package, machine, script: None, pending: Vec::new_in(a) }
    }

    /// Load table `name` (once) and return it; `Ok(None)` when the package
    /// has no such table.
    pub fn table(&mut self, name: &str) -> Result<Option<&Table<A>>, u32> {
        if !self.state.loaded(name) {
            let t = self.package.table(name)?;
            self.state.store_table(name, t);
        }
        Ok(self.state.table(name))
    }

    /// Whether table `name` has rows.
    pub fn has_rows(&mut self, name: &str) -> Result<bool, u32> {
        Ok(self.table(name)?.is_some_and(|t| !t.rows.is_empty()))
    }

    /// One log line, as `parts` joined.
    pub fn log(&mut self, parts: &[&str]) {
        let mut line = Vec::new_in(self.state.a.clone());
        for p in parts {
            line.extend_from_slice(p.as_bytes());
        }
        self.machine.log(as_str(&line));
    }
}

/// A string field of `row` at column `col`, if both exist.
pub fn str_at<A: Alloc>(row: &[Field<A>], col: Option<usize>) -> Option<&str> {
    row.get(col?)?.str()
}

/// An integer field of `row` at column `col`.
pub fn int_at<A: Alloc>(row: &[Field<A>], col: Option<usize>) -> Option<i32> {
    row.get(col?)?.int()
}
