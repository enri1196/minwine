//! The manifest elements this crate understands (D313, D314, D316), as
//! [`Visitor`] callbacks. The root must be asm.v1's `assembly` with
//! `manifestVersion="1.0"`; an asm.v1 element outside [`KNOWN`] is refused,
//! elements of other namespaces are skipped (run r1).

use nt_types::abi::Guid;

use crate::Error;
use crate::xml::{self, Attrs, Handler};

pub const ASM_V1: &str = "urn:schemas-microsoft-com:asm.v1";
pub const ASM_V2: &str = "urn:schemas-microsoft-com:asm.v2";
pub const ASM_V3: &str = "urn:schemas-microsoft-com:asm.v3";
pub const COMPAT_V1: &str = "urn:schemas-microsoft-com:compatibility.v1";
/// `QueryActCtxSettingsW`'s namespace when it is given NULL.
pub const WS_2005: &str = "http://schemas.microsoft.com/SMI/2005/WindowsSettings";
pub const WS_2016: &str = "http://schemas.microsoft.com/SMI/2016/WindowsSettings";
pub const WS_2019: &str = "http://schemas.microsoft.com/SMI/2019/WindowsSettings";

/// The asm.v1 element names of Microsoft's manifest schemas ("Application
/// manifests", "Assembly manifests", Microsoft Learn).
pub const KNOWN: &[&str] = &[
    "assembly",
    "assemblyIdentity",
    "compatibility",
    "application",
    "supportedOS",
    "maxversiontested",
    "dependency",
    "dependentAssembly",
    "file",
    "comClass",
    "typelib",
    "comInterfaceExternalProxyStub",
    "comInterfaceProxyStub",
    "windowClass",
    "progid",
    "noInherit",
    "noInheritable",
    "description",
    "trustInfo",
    "security",
    "requestedPrivileges",
    "requestedExecutionLevel",
    "windowsSettings",
    "activeCodePage",
    "autoElevate",
    "disableTheming",
    "disableWindowFiltering",
    "dpiAware",
    "dpiAwareness",
    "gdiScaling",
    "highResolutionScrollingAware",
    "longPathAware",
    "printerDriverIsolation",
    "ultraHighResolutionScrollingAware",
    "heapType",
    "clrClass",
    "clrSurrogate",
    "bindingRedirect",
    "msix",
    "supportedArchitectures",
];

/// An `assemblyIdentity`'s attributes, raw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Identity<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub version: &'a str,
    pub arch: &'a str,
    pub token: &'a str,
    pub language: &'a str,
}

impl<'a> Identity<'a> {
    fn of(a: &Attrs<'a>) -> Self {
        let g = |n| a.get(n).unwrap_or("");
        Identity {
            name: g("name"),
            kind: g("type"),
            version: g("version"),
            arch: g("processorArchitecture"),
            token: g("publicKeyToken"),
            language: g("language"),
        }
    }
}

/// A version `a.b.c.d`.
pub fn parse_version(s: &str) -> Option<[u16; 4]> {
    let mut v = [0u16; 4];
    let mut it = s.split('.');
    for x in &mut v {
        *x = it.next()?.trim().parse().ok()?;
    }
    if it.next().is_some() { None } else { Some(v) }
}

/// A GUID `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}` (braces optional) in
/// Windows' memory layout.
pub fn parse_guid(s: &str) -> Option<[u8; 16]> {
    let s = s.trim();
    let s = s.strip_prefix('{').and_then(|t| t.strip_suffix('}')).unwrap_or(s);
    let b = s.as_bytes();
    if b.len() != 36 || b[8] != b'-' || b[13] != b'-' || b[18] != b'-' || b[23] != b'-' {
        return None;
    }
    let hex = |r: core::ops::Range<usize>| u64::from_str_radix(&s[r], 16).ok();
    let mut g = Guid { data1: hex(0..8)? as u32, data2: hex(9..13)? as u16, data3: hex(14..18)? as u16, data4: [0; 8] };
    let tail = [19, 21, 24, 26, 28, 30, 32, 34];
    for (b, &p) in g.data4.iter_mut().zip(&tail) {
        *b = hex(p..p + 2)? as u8;
    }
    Some(g.to_bytes())
}

/// What a manifest says, element by element. Every callback defaults to
/// doing nothing.
pub trait Visitor<'a> {
    /// The manifest's own `assemblyIdentity`.
    fn identity(&mut self, _id: &Identity<'a>) -> Result<(), Error> {
        Ok(())
    }
    fn dependency(&mut self, _id: &Identity<'a>, _optional: bool) -> Result<(), Error> {
        Ok(())
    }
    /// A `bindingRedirect` of the dependency `id`, its versions as text
    /// (publisher policies, D1195).
    fn binding_redirect(&mut self, _id: &Identity<'a>, _old: &'a str, _new: &'a str) -> Result<(), Error> {
        Ok(())
    }
    fn file(&mut self, _name: &'a str) -> Result<(), Error> {
        Ok(())
    }
    /// A `windowClass` of `file`; `class` is raw text.
    fn window_class(&mut self, _file: &'a str, _class: &'a str, _versioned: bool) -> Result<(), Error> {
        Ok(())
    }
    fn com_class(
        &mut self,
        _file: &'a str,
        _clsid: [u8; 16],
        _progid: &'a str,
        _threading: &'a str,
    ) -> Result<(), Error> {
        Ok(())
    }
    /// A `progid` element's text inside a `comClass`.
    fn progid(&mut self, _clsid: [u8; 16], _progid: &'a str) -> Result<(), Error> {
        Ok(())
    }
    fn supported_os(&mut self, _guid: [u8; 16]) -> Result<(), Error> {
        Ok(())
    }
    /// `maxversiontested` as `a << 48 | b << 32 | c << 16 | d`.
    fn max_version_tested(&mut self, _v: u64) -> Result<(), Error> {
        Ok(())
    }
    /// A `windowsSettings` child: namespace, name, raw text.
    fn setting(&mut self, _ns: &'a str, _name: &'a str, _value: &'a str) -> Result<(), Error> {
        Ok(())
    }
    /// `requestedExecutionLevel`: 1 asInvoker, 2 highestAvailable, 3
    /// requireAdministrator, 0 anything else.
    fn run_level(&mut self, _level: u32, _ui_access: bool) -> Result<(), Error> {
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ctx {
    Other,
    Assembly,
    Dependency,
    DependentAssembly,
    File,
    ComClass,
    ComProgid,
    WindowClass,
    Compat,
    CompatApp,
    Application,
    WindowsSettings,
    Setting,
    TrustInfo,
    Security,
    Privileges,
}

/// Contexts tracked by depth; deeper elements are [`Ctx::Other`].
const TRACKED: usize = 8;

struct Schema<'a, 'v, V: Visitor<'a>> {
    v: &'v mut V,
    ctx: [Ctx; TRACKED + 1],
    seen_identity: bool,
    dependency_optional: bool,
    file: &'a str,
    clsid: [u8; 16],
    setting: (&'a str, &'a str),
    text: Option<&'a str>,
    /// The `assemblyIdentity` of the `dependentAssembly` being read.
    dependent: Option<Identity<'a>>,
    versioned: bool,
}

fn is_asm(ns: &str) -> bool {
    ns == ASM_V1 || ns == ASM_V2 || ns == ASM_V3
}

impl<'a, V: Visitor<'a>> Handler<'a> for Schema<'a, '_, V> {
    fn start(&mut self, depth: usize, ns: &'a str, local: &'a str, attrs: &Attrs<'a>) -> Result<(), Error> {
        if ns == ASM_V1 && !KNOWN.contains(&local) {
            return Err(Error::UnknownElement);
        }
        let parent = if depth >= 2 && depth - 1 <= TRACKED { self.ctx[depth - 1] } else { Ctx::Other };
        let asm = is_asm(ns);
        let ctx = if depth == 1 {
            if ns != ASM_V1 || local != "assembly" {
                return Err(Error::Root);
            }
            match attrs.get("manifestVersion") {
                Some(v) if xml::value_is(v, "1.0", false) => {}
                _ => return Err(Error::ManifestVersion),
            }
            Ctx::Assembly
        } else {
            match (parent, asm, local) {
                (Ctx::Assembly, true, "assemblyIdentity") => {
                    if !self.seen_identity {
                        self.seen_identity = true;
                        self.v.identity(&Identity::of(attrs))?;
                    }
                    Ctx::Other
                }
                (Ctx::Assembly, true, "dependency") => {
                    self.dependency_optional = attrs.get("optional").is_some_and(|o| xml::value_is(o, "yes", true));
                    Ctx::Dependency
                }
                (Ctx::Dependency, true, "dependentAssembly") => {
                    self.dependent = None;
                    Ctx::DependentAssembly
                }
                (Ctx::DependentAssembly, true, "assemblyIdentity") => {
                    if self.dependent.is_none() {
                        let id = Identity::of(attrs);
                        self.dependent = Some(id);
                        self.v.dependency(&id, self.dependency_optional)?;
                    }
                    Ctx::Other
                }
                (Ctx::DependentAssembly, true, "bindingRedirect") => {
                    if let Some(id) = &self.dependent {
                        let g = |n| attrs.get(n).unwrap_or("");
                        self.v.binding_redirect(id, g("oldVersion"), g("newVersion"))?;
                    }
                    Ctx::Other
                }
                (Ctx::Assembly, true, "file") => {
                    self.file = attrs.get("name").unwrap_or("");
                    self.v.file(self.file)?;
                    Ctx::File
                }
                (Ctx::File, true, "windowClass") => {
                    let versioned = !attrs.get("versioned").is_some_and(|o| xml::value_is(o, "no", true));
                    self.text = None;
                    self.versioned = versioned;
                    Ctx::WindowClass
                }
                (Ctx::File, true, "comClass") => {
                    let clsid = attrs.get("clsid").map(|c| parse_guid(c).ok_or(Error::BadGuid)).transpose()?;
                    let Some(clsid) = clsid else { return Err(Error::BadGuid) };
                    self.clsid = clsid;
                    let threading = attrs.get("threadingModel").unwrap_or("");
                    self.v.com_class(self.file, clsid, attrs.get("progid").unwrap_or(""), threading)?;
                    Ctx::ComClass
                }
                (Ctx::ComClass, true, "progid") => {
                    self.text = None;
                    Ctx::ComProgid
                }
                (Ctx::Assembly, _, "compatibility") if ns == COMPAT_V1 || asm => Ctx::Compat,
                (Ctx::Compat, _, "application") if ns == COMPAT_V1 || asm => Ctx::CompatApp,
                (Ctx::CompatApp, _, "supportedOS") if ns == COMPAT_V1 || asm => {
                    let id = attrs.get("Id").ok_or(Error::BadGuid)?;
                    self.v.supported_os(parse_guid(id).ok_or(Error::BadGuid)?)?;
                    Ctx::Other
                }
                (Ctx::CompatApp, _, "maxversiontested") if ns == COMPAT_V1 || asm => {
                    if let Some(v) = attrs.get("Id").and_then(parse_version) {
                        let p = |i: usize| v[i] as u64;
                        self.v.max_version_tested(p(0) << 48 | p(1) << 32 | p(2) << 16 | p(3))?;
                    }
                    Ctx::Other
                }
                (Ctx::Assembly, true, "application") => Ctx::Application,
                (Ctx::Application, true, "windowsSettings") => Ctx::WindowsSettings,
                (Ctx::WindowsSettings, _, _) => {
                    self.setting = (ns, local);
                    self.text = None;
                    Ctx::Setting
                }
                (Ctx::Assembly, true, "trustInfo") => Ctx::TrustInfo,
                (Ctx::TrustInfo, true, "security") => Ctx::Security,
                (Ctx::Security, true, "requestedPrivileges") => Ctx::Privileges,
                (Ctx::Privileges, true, "requestedExecutionLevel") => {
                    let level = match attrs.get("level") {
                        Some(l) if xml::value_is(l, "asInvoker", false) => 1,
                        Some(l) if xml::value_is(l, "highestAvailable", false) => 2,
                        Some(l) if xml::value_is(l, "requireAdministrator", false) => 3,
                        _ => 0,
                    };
                    let ui = attrs.get("uiAccess").is_some_and(|u| xml::value_is(u, "true", true));
                    self.v.run_level(level, ui)?;
                    Ctx::Other
                }
                _ => Ctx::Other,
            }
        };
        if depth <= TRACKED {
            self.ctx[depth] = ctx;
        }
        Ok(())
    }

    fn text(&mut self, depth: usize, text: &'a str, _cdata: bool) -> Result<(), Error> {
        if depth <= TRACKED
            && matches!(self.ctx[depth], Ctx::WindowClass | Ctx::Setting | Ctx::ComProgid)
            && self.text.is_none()
            && !text.trim().is_empty()
        {
            self.text = Some(text.trim());
        }
        Ok(())
    }

    fn end(&mut self, depth: usize) -> Result<(), Error> {
        if depth > TRACKED {
            return Ok(());
        }
        match self.ctx[depth] {
            Ctx::WindowClass => {
                if let Some(t) = self.text.take() {
                    self.v.window_class(self.file, t, self.versioned)?;
                }
            }
            Ctx::ComProgid => {
                if let Some(t) = self.text.take() {
                    self.v.progid(self.clsid, t)?;
                }
            }
            Ctx::Setting => {
                let (ns, name) = self.setting;
                self.v.setting(ns, name, self.text.take().unwrap_or(""))?;
            }
            _ => {}
        }
        self.ctx[depth] = Ctx::Other;
        Ok(())
    }
}

/// Parse `doc` (already decoded, [`crate::text`]) and report to `v`.
pub fn parse<'a>(doc: &'a str, v: &mut impl Visitor<'a>) -> Result<(), Error> {
    let mut s = Schema {
        v,
        ctx: [Ctx::Other; TRACKED + 1],
        seen_identity: false,
        dependency_optional: false,
        file: "",
        clsid: [0; 16],
        setting: ("", ""),
        text: None,
        dependent: None,
        versioned: true,
    };
    xml::walk(doc, &mut s)
}
