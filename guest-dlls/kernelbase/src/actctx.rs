//! The Win32 activation-context functions (D315) over ntdll's `Rtl*`
//! ones. `CreateActCtxW` parses and compiles the manifest here, in the
//! guest (D313), and hands the compiled context to
//! `RtlCreateActivationContext`.

use alloc::vec::Vec;
use core::mem::{ManuallyDrop, offset_of};
use core::ops::Range;

use guest_common::field;
use manifest::blob::{ASM_PRIVATE, ASM_STORE, Blob};
use manifest::compile::{self, Ident, Source};
use manifest::{Error, installed, schema, store, text};
use nt_types::abi::{ActCtxA, ActCtxSectionKeyedData, ActCtxW, Guid, Peb, Teb, UnicodeString};
use nt_types::file::info_class as ic;
use nt_types::{NtStatus, Ptr, narrow, wide};
use pe_core::resource_file;

use crate::answer::*;
use crate::file_version::read_whole;
use crate::fileops::{attributes, full_path};
use crate::find::Files;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::nt::{self, imports as ntdll};
use crate::ptr::{self, GuestPtr};
use crate::text::*;
use crate::touch;

/// The compiled context `PEB.ActivationContextData` names (D314), viewed
/// for the process's life as ntdll views it (`ptr::peb_activation_context`,
/// D689): the PEB's contexts are never freed or changed.
pub fn process_blob() -> Option<Blob<'static>> {
    let a = wide(field!(ptr::peb(), Peb.activation_context_data).read());
    if a == 0 {
        return None;
    }
    Blob::new(ptr::peb_activation_context(a, ptr::activation_context_total(a) as usize)).ok()
}

/// This process's `processorArchitecture` in the assembly store (D1153).
const ARCH: &str = if cfg!(target_arch = "x86") { store::X86 } else { store::AMD64 };

/// `ACTCTX_FLAG_*`.
const FLAG_RESOURCE_NAME_VALID: u32 = 0x8;
const FLAG_SET_PROCESS_DEFAULT: u32 = 0x10;
const FLAG_ASSEMBLY_DIRECTORY_VALID: u32 = 0x4;
const FLAG_HMODULE_VALID: u32 = 0x80;
const FLAGS_KNOWN: u32 = 0xFF;
/// The fields that need a flag, and the size with which the structure has them.
const OPTIONAL_FIELDS: [(u32, usize); 6] = [
    (0x1, offset_of!(ActCtxW, lang_id)),
    (0x2, offset_of!(ActCtxW, assembly_directory)),
    (FLAG_ASSEMBLY_DIRECTORY_VALID, offset_of!(ActCtxW, resource_name)),
    (FLAG_RESOURCE_NAME_VALID, offset_of!(ActCtxW, application_name)),
    (0x20, offset_of!(ActCtxW, module)),
    (FLAG_HMODULE_VALID, size_of::<ActCtxW>()),
];

/// `RT_MANIFEST`.
const RT_MANIFEST: u32 = 24;

const RESOURCE_DATA_NOT_FOUND: Win32 = Win32(1812);
const RESOURCE_TYPE_NOT_FOUND: Win32 = Win32(1813);
const RESOURCE_NAME_NOT_FOUND: Win32 = Win32(1814);
const SXS_PROCESS_DEFAULT_ALREADY_SET: Win32 = Win32(14011);
const SXS_KEY_NOT_FOUND: Win32 = Win32(14007);
/// The highest `PROCESSOR_ARCHITECTURE_*`; Windows refuses 77 (run B29).
const ARCHITECTURES: u16 = 14;
const ARCHITECTURE_UNKNOWN: u16 = 0xFFFF;

/// Assemblies one `CreateActCtx` loads (a bound of this implementation).
const MAX_ITEMS: usize = 16;

fn no_memory(_: Win32) -> Error {
    Error::TooMany
}

fn as_str(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("")
}

/// `parts` one after another, in UTF-8.
fn joined(parts: &[&str]) -> Result<Bytes, Error> {
    let mut all = with_room(parts.iter().map(|part| part.len()).sum()).map_err(no_memory)?;
    parts.iter().for_each(|part| all.extend_from_slice(part.as_bytes()));
    Ok(all)
}

/// `units` as UTF-8.
fn utf8(units: &[u16]) -> R<Bytes> {
    let mut all: Bytes = with_room(3 * units.len())?;
    for c in char::decode_utf16(units.iter().copied()) {
        let mut t = [0u8; 4];
        all.extend_from_slice(c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut t).as_bytes());
    }
    Ok(all)
}

/// The whole file at a UTF-8 DOS path.
fn read(path: &[u8]) -> R<Bytes> {
    let mut units = with_room(path.len() + 1)?;
    units.extend(as_str(path).encode_utf16());
    read_whole(Text::ended(units))
}

/// A manifest's text, with the DOS paths it came with.
struct Item {
    block: Bytes,
    /// Where in `block` the text is.
    text: Range<usize>,
    /// Where the assembly's files are.
    directory: Bytes,
    manifest: Bytes,
    flags: u32,
}

impl Item {
    /// The manifest whose file or resource holds `bytes`.
    fn new(bytes: &[u8], directory: &str, manifest: &str, flags: u32) -> Result<Item, Error> {
        let (block, text) = decoded(bytes)?;
        Ok(Item { block, text, directory: joined(&[directory])?, manifest: joined(&[manifest])?, flags })
    }

    fn text(&self) -> &str {
        as_str(&self.block[self.text.clone()])
    }
}

/// Decode a manifest's bytes: a block, and where the text is in it.
fn decoded(bytes: &[u8]) -> Result<(Bytes, Range<usize>), Error> {
    text::check_size(bytes.len())?;
    let scratch = text::scratch_len(bytes);
    let mut own: Bytes = zeroed(scratch.max(bytes.len())).map_err(no_memory)?;
    if scratch == 0 {
        own[..bytes.len()].copy_from_slice(bytes);
        let s = text::decode(&own[..bytes.len()], &mut [])?;
        let start = s.as_ptr() as usize - own.as_ptr() as usize;
        let text = start..start + s.len();
        return Ok((own, text));
    }
    let length = text::decode(bytes, &mut own)?.len();
    Ok((own, 0..length))
}

/// The files of the side-by-side store's manifest directory (D1195).
struct Installed;

impl installed::Store for Installed {
    fn list(&mut self, prefix: &str, f: &mut dyn FnMut(&str)) {
        let Ok(pattern) = joined(&[store::DIR, "\\", prefix, "*"]) else { return };
        let Ok(mut units) = with_room(pattern.len()) else { return };
        units.extend(as_str(&pattern).encode_utf16());
        let class = ic::FILE_FULL_DIRECTORY_INFORMATION;
        let Ok((mut files, mut file)) = Files::new(&units, class) else { return };
        loop {
            let Ok(name) = utf8(file.name()) else { return };
            f(as_str(&name));
            file = match files.next() {
                Ok(next) => next,
                Err(_) => return,
            };
        }
    }

    fn text(&mut self, name: &str, f: &mut dyn FnMut(&str) -> Result<(), Error>) -> Result<(), Error> {
        let path = joined(&[store::DIR, "\\", name])?;
        let bytes = read(&path).map_err(|_| Error::MissingDependency)?;
        let (own, text) = decoded(&bytes)?;
        f(as_str(&own[text]))
    }
}

/// The manifests of one context: the program's own first.
struct GuestSource {
    items: Vec<Item, ProcessHeap>,
    /// Where private assemblies are looked for.
    app: Bytes,
}

impl GuestSource {
    /// The number of `item`, or of the one that is there from the same file.
    fn add(&mut self, item: Item) -> Result<usize, Error> {
        if let Some(i) = self.items.iter().position(|have| have.manifest.eq_ignore_ascii_case(&item.manifest)) {
            return Ok(i);
        }
        if self.items.len() == MAX_ITEMS {
            return Err(Error::TooMany);
        }
        self.items.try_reserve(1).map_err(|_| Error::TooMany)?;
        self.items.push(item);
        Ok(self.items.len() - 1)
    }

    /// The assembly `id` of the manifest at `path`, if it is that one's.
    fn private(&mut self, path: &[u8], id: &Ident) -> Result<Option<usize>, Error> {
        struct Own(Option<Ident>);
        impl<'a> schema::Visitor<'a> for Own {
            fn identity(&mut self, id: &schema::Identity<'a>) -> Result<(), Error> {
                self.0 = Some(Ident::of(id, false)?);
                Ok(())
            }
        }
        let Ok(bytes) = read(path) else { return Ok(None) };
        let path = as_str(path);
        let item = Item::new(&bytes, path.rsplit_once('\\').map_or("", |(d, _)| d), path, ASM_PRIVATE)?;
        let mut own = Own(None);
        schema::parse(item.text(), &mut own)?;
        let is_it = own.0.is_some_and(|o| {
            o.name.as_str().eq_ignore_ascii_case(id.name.as_str()) && (id.version.is_none() || o.version == id.version)
        });
        // Another assembly's is not added; it may be there already as what it is.
        if is_it { self.add(item).map(Some) } else { Ok(None) }
    }
}

impl Source for GuestSource {
    fn text(&self, i: usize) -> &str {
        self.items[i].text()
    }
    fn dir(&self, i: usize) -> &str {
        as_str(&self.items[i].directory)
    }
    fn manifest_path(&self, i: usize) -> &str {
        as_str(&self.items[i].manifest)
    }
    fn flags(&self, i: usize) -> u32 {
        self.items[i].flags
    }

    fn load(&mut self, _from: usize, id: &Ident) -> Result<Option<usize>, Error> {
        let mut buf = [0u8; 512];
        if let Some(name) = store::file_name(id, ARCH, &mut buf) {
            let path = joined(&[store::DIR, "\\", name])?;
            let known = store::FILES.iter().find(|(file, _)| *file == name);
            let of = |bytes: &[u8]| Item::new(bytes, store::FILES_DIR, as_str(&path), ASM_STORE);
            if let Ok(bytes) = read(&path) {
                return self.add(of(&bytes)?).map(Some);
            }
            if let Some((_, text)) = known {
                return self.add(of(text.as_bytes())?).map(Some);
            }
        }
        // An assembly an installer put into the store (D1195).
        if let Some(file) = installed::resolve(&mut Installed, id, ARCH)? {
            let path = joined(&[store::DIR, "\\", file.as_str()])?;
            let bytes = read(&path).map_err(|_| Error::MissingDependency)?;
            let directory = joined(&[installed::ROOT, "\\", installed::entry_of(file.as_str())])?;
            return self.add(Item::new(&bytes, as_str(&directory), as_str(&path), ASM_STORE)?).map(Some);
        }
        let name = id.name.as_str();
        if name.is_empty() || name.contains(['\\', '/', ':']) || name == "." || name == ".." {
            return Ok(None);
        }
        // In the program's directory, then in one with the assembly's name.
        for parts in [&["\\", name, ".manifest"][..], &["\\", name, "\\", name, ".manifest"]] {
            let mut path = joined(&[as_str(&self.app)])?;
            path.extend_from_slice(&joined(parts)?);
            if let Some(i) = self.private(&path, id)? {
                return Ok(Some(i));
            }
        }
        // One that minwine has built in (D1637).
        let Some((file, text)) = store::fallback(id, ARCH) else { return Ok(None) };
        let path = joined(&[store::DIR, "\\", file])?;
        self.add(Item::new(text.as_bytes(), store::FILES_DIR, as_str(&path), ASM_STORE)?).map(Some)
    }
}

/// The compiled context of the manifest `bytes`, whose file is at `path`.
fn compiled(bytes: &[u8], path: &[u8], app: Bytes) -> Result<Bytes, Error> {
    let first = Item::new(bytes, as_str(&app), as_str(path), 0)?;
    let mut source = GuestSource { items: Vec::new_in(ProcessHeap::new()), app };
    source.add(first)?;
    let roster = compile::roster(&mut source)?;
    let size = compile::compile(&source, &roster, &mut [])?;
    let mut out = zeroed(size).map_err(no_memory)?;
    compile::compile(&source, &roster, &mut out)?;
    Ok(out)
}

/// `CreateActCtx` with the structure `asked`: `ACTCTXA`'s layout is `ACTCTXW`'s. A
/// field counts when its flag is given, which the structure's size must reach (run B29),
/// and is read once.
fn create<T: Char>(asked: GuestPtr<ActCtxW>) -> R<HActCtx> {
    let size = field!(given(asked)?, ActCtxW.cb_size).read();
    let flags = field!(asked, ActCtxW.flags).read();
    let is = |flag| flags & flag != 0;
    let needed = OPTIONAL_FIELDS.iter().filter(|&&(flag, _)| is(flag)).map(|&(_, end)| end).max();
    let needed = needed.unwrap_or(offset_of!(ActCtxW, processor_architecture));
    if (size as usize) < needed || flags & !FLAGS_KNOWN != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    if is(0x1) {
        let architecture = field!(asked, ActCtxW.processor_architecture).read();
        if architecture > ARCHITECTURES && architecture != ARCHITECTURE_UNKNOWN {
            return Err(Win32::INVALID_PARAMETER);
        }
    }
    let source = GuestPtr::<T>::new(wide(field!(asked, ActCtxW.source).read()));
    if source.is_null() {
        // Without a source: a module's resource is 126 (run r2), a module
        // alone 14001 (fixture run r1), nothing at all 87.
        return Err(match (is(FLAG_HMODULE_VALID), is(FLAG_RESOURCE_NAME_VALID)) {
            (true, true) => MOD_NOT_FOUND,
            (true, false) => Win32(manifest::ERROR_SXS_CANT_GEN_ACTCTX),
            _ => Win32::INVALID_PARAMETER,
        });
    }
    let directory = match is(FLAG_ASSEMBLY_DIRECTORY_VALID) {
        true => given(GuestPtr::<T>::new(wide(field!(asked, ActCtxW.assembly_directory).read())))?,
        false => GuestPtr::null(),
    };
    let resource = is(FLAG_RESOURCE_NAME_VALID).then(|| wide(field!(asked, ActCtxW.resource_name).read()));
    touch!(source, directory);

    let (source, directory) = (Text::new(source)?, Text::optional(directory)?);
    // What Windows says of an empty name, an empty directory and one that is missing (run B29).
    if source.units().is_empty() {
        return Err(Win32::NOT_ENOUGH_MEMORY);
    }
    if let Some(directory) = &directory {
        if directory.units().is_empty() {
            return Err(Win32::INVALID_PARAMETER);
        }
        attributes(directory.ptr()).map_err(|_| Win32::PATH_NOT_FOUND)?;
    }
    let path = Text::ended(full_path(source.ptr())?.0);
    let name = utf8(path.units())?;
    let file = read_whole(path)?;
    let manifest: &[u8] = match resource {
        // Resource names that are strings are not supported (D315).
        Some(id) if id >> 16 != 0 => return Err(RESOURCE_NAME_NOT_FOUND),
        Some(id) => match resource_file::resource(&file, RT_MANIFEST, id as u32) {
            Ok(Some(manifest)) => manifest,
            Ok(None) => return Err(RESOURCE_NAME_NOT_FOUND),
            Err(_) => return Err(RESOURCE_DATA_NOT_FOUND),
        },
        None if file.starts_with(b"MZ") => return Err(RESOURCE_TYPE_NOT_FOUND),
        None => &file,
    };
    // Where private assemblies are: the directory that is given, or the source's.
    let directory = directory.map(|directory| utf8(directory.units())).transpose()?;
    let app = match &directory {
        Some(directory) => as_str(directory).trim_end_matches('\\'),
        None => as_str(&name).rsplit_once('\\').map_or("", |(directory, _)| directory),
    };
    let app = joined(&[app]).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    let blob = compiled(manifest, &name, app)
        .map_err(|e| if e == Error::TooMany { Win32::NOT_ENOUGH_MEMORY } else { Win32(e.win32()) })?;
    if is(FLAG_SET_PROCESS_DEFAULT) {
        set_default(&blob)?;
        return Ok(HActCtx::NULL);
    }
    let mut context = HActCtx::NULL;
    let (data, at) = (ptr::start_of(&blob), GuestPtr::of(&mut context));
    check(ntdll::RtlCreateActivationContext(0, data, 0, GuestPtr::null(), GuestPtr::null(), at))?;
    Ok(context)
}

/// Make `blob` the process default, when the process has none: NULL, error 0
/// (runs r2 and fixture r1). One already set is 14011 (not measured).
fn set_default(blob: &[u8]) -> R<()> {
    let default = field!(ptr::peb(), Peb.activation_context_data);
    if default.read() != 0 {
        return Err(SXS_PROCESS_DEFAULT_ALREADY_SET);
    }
    let length = ptr::activation_context_total(ptr::start_of(blob).addr()) as usize;
    let keep = HeapBlock::from_bytes(&blob[..length]).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    if !default.compare_exchange(0, narrow(keep.addr())) {
        return Err(SXS_PROCESS_DEFAULT_ALREADY_SET);
    }
    // The PEB's for the rest of the process.
    keep.into_raw();
    Ok(())
}

/// The context, the last error then 0, or `INVALID_HANDLE_VALUE`.
fn created(context: R<HActCtx>) -> HActCtx {
    or(context.inspect(|_| set_last(Win32::SUCCESS)), HActCtx::INVALID)
}

/// `HANDLE CreateActCtxW(PCACTCTXW pActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateActCtxW(actctx: GuestPtr<ActCtxW>) -> HActCtx {
    created(create::<u16>(actctx))
}

/// `HANDLE CreateActCtxA(PCACTCTXA pActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateActCtxA(actctx: GuestPtr<ActCtxA>) -> HActCtx {
    const { assert!(size_of::<ActCtxA>() == size_of::<ActCtxW>()) };
    created(create::<u8>(actctx.cast()))
}

/// `void AddRefActCtx(HANDLE hActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn AddRefActCtx(context: HActCtx) {
    ntdll::RtlAddRefActivationContext(context);
}

/// `void ReleaseActCtx(HANDLE hActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseActCtx(context: HActCtx) {
    ntdll::RtlReleaseActivationContext(context);
}

/// `BOOL ZombifyActCtx(HANDLE hActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn ZombifyActCtx(context: HActCtx) -> u32 {
    boolean(check(ntdll::RtlZombifyActivationContext(context)))
}

/// `BOOL ActivateActCtx(HANDLE hActCtx, ULONG_PTR *lpCookie)`
#[unsafe(no_mangle)]
pub extern "system" fn ActivateActCtx(context: HActCtx, cookie: GuestPtr<Cookie>) -> u32 {
    boolean(check(ntdll::RtlActivateActivationContext(0, context, cookie)))
}

/// `BOOL DeactivateActCtx(DWORD dwFlags, ULONG_PTR ulCookie)`: an earlier
/// frame's or an unknown cookie raises (D315).
#[unsafe(no_mangle)]
pub extern "system" fn DeactivateActCtx(flags: u32, cookie: Cookie) -> u32 {
    if flags & !1 != 0 {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    ntdll::RtlDeactivateActivationContext(flags, cookie);
    1
}

/// `BOOL GetCurrentActCtx(HANDLE *lphActCtx)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentActCtx(out: GuestPtr<HActCtx>) -> u32 {
    boolean(given(out).and_then(|out| check(ntdll::RtlGetActiveActivationContext(out))))
}

/// `QUERY_ACTCTX_FLAG_*` to ntdll's.
fn query_flags(f: u32) -> R<u32> {
    const NO_ADDREF: u32 = 0x8000_0000;
    /// `USE_ACTIVE_ACTCTX`, `ACTCTX_IS_HMODULE` and `ACTCTX_IS_ADDRESS`: ntdll's 1, 2 and 4.
    const OF: u32 = 0x4 | 0x8 | 0x10;
    if f & !(OF | NO_ADDREF) != 0 { Err(Win32::INVALID_PARAMETER) } else { Ok(f & NO_ADDREF | (f & OF) >> 2) }
}

/// `BOOL QueryActCtxW(DWORD dwFlags, HANDLE hActCtx, PVOID pvSubInstance, ULONG ulInfoClass,
/// PVOID pvBuffer, SIZE_T cbBuffer, SIZE_T *pcbWrittenOrRequired)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryActCtxW(
    flags: u32,
    context: HActCtx,
    part: GuestPtr<u32>,
    class: u32,
    buffer: GuestPtr<u8>,
    size: usize,
    needed: GuestPtr<usize>,
) -> u32 {
    boolean(query_flags(flags).and_then(|flags| {
        let query = ntdll::RtlQueryInformationActivationContext;
        check(query(flags, context, part, class, buffer, size, needed)).map_err(|e| match e {
            // A buffer that is too short needs a place for its size (run B29).
            Win32::INSUFFICIENT_BUFFER if needed.is_null() => Win32::INVALID_PARAMETER,
            e => e,
        })
    }))
}

/// `BOOL QueryActCtxSettingsW(DWORD dwFlags, HANDLE hActCtx, PCWSTR settingsNameSpace,
/// PCWSTR settingName, PWSTR pvBuffer, SIZE_T dwBuffer, SIZE_T *pdwWrittenOrRequired)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryActCtxSettingsW(
    flags: u32,
    context: HActCtx,
    namespace: GuestPtr<u16>,
    name: GuestPtr<u16>,
    buffer: GuestPtr<u16>,
    size: usize,
    needed: GuestPtr<usize>,
) -> u32 {
    boolean(check(ntdll::RtlQueryActivationContextApplicationSettings(
        flags, context, namespace, name, buffer, size, needed,
    )))
}

/// The entry of `key` in a section of strings, to `data`.
fn find_string<T: Char>(
    flags: u32,
    extension: GuestPtr<Guid>,
    section: u32,
    key: GuestPtr<T>,
    data: GuestPtr<ActCtxSectionKeyedData>,
) -> R<()> {
    touch_out(data.cast::<u32>());
    let key = Text::new(given(key)?)?;
    // No section has a name that is too long for one (run B29).
    let mut name: UnicodeString = nt::string(key.units()).map_err(|_| SXS_KEY_NOT_FOUND)?;
    check(ntdll::RtlFindActivationContextSectionString(flags, extension, section, GuestPtr::of(&mut name), data))
}

/// `BOOL FindActCtxSectionStringW(DWORD dwFlags, const GUID *lpExtensionGuid, ULONG ulSectionId,
/// LPCWSTR lpStringToFind, PACTCTX_SECTION_KEYED_DATA ReturnedData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindActCtxSectionStringW(
    flags: u32,
    extension: GuestPtr<Guid>,
    section: u32,
    key: GuestPtr<u16>,
    data: GuestPtr<ActCtxSectionKeyedData>,
) -> u32 {
    boolean(find_string(flags, extension, section, key, data))
}

/// `BOOL FindActCtxSectionStringA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FindActCtxSectionStringA(
    flags: u32,
    extension: GuestPtr<Guid>,
    section: u32,
    key: GuestPtr<u8>,
    data: GuestPtr<ActCtxSectionKeyedData>,
) -> u32 {
    boolean(find_string(flags, extension, section, key, data))
}

/// `BOOL FindActCtxSectionGuid(DWORD dwFlags, const GUID *lpExtensionGuid, ULONG ulSectionId,
/// const GUID *lpGuidToFind, PACTCTX_SECTION_KEYED_DATA ReturnedData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindActCtxSectionGuid(
    flags: u32,
    extension: GuestPtr<Guid>,
    section: u32,
    guid: GuestPtr<Guid>,
    data: GuestPtr<ActCtxSectionKeyedData>,
) -> u32 {
    boolean(check(ntdll::RtlFindActivationContextSectionGuid(flags, extension, section, guid, data)))
}

guest_common::handle_types! {
    /// `HANDLE` of an activation context, which is no kernel object's.
    HActCtx;
}

impl HActCtx {
    /// `INVALID_HANDLE_VALUE`, which `CreateActCtx` fails with.
    const INVALID: HActCtx = HActCtx::from_wide(u64::MAX);
}

/// What an activation is ended with (`ULONG_PTR`), ntdll's own number.
#[derive(Clone, Copy, Debug, Default)]
#[repr(transparent)]
pub struct Cookie(Ptr);

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for Cookie {}

/// `RTL_ACTIVATE_ACTIVATION_CONTEXT_EX_FLAG_RELEASE_ON_STACK_DEALLOCATION`.
const RELEASE_ON_STACK_DEALLOCATION: u32 = 1;

/// A reference to an activation context, for `QueueUserAPC` and new threads (D315).
#[derive(Debug)]
pub struct Context(HActCtx);

impl Drop for Context {
    fn drop(&mut self) {
        ntdll::RtlReleaseActivationContext(self.0);
    }
}

impl Context {
    /// The calling thread's active context, if it has one.
    pub fn active() -> Option<Context> {
        let mut h = HActCtx::NULL;
        let status = ntdll::RtlGetActiveActivationContext(GuestPtr::of(&mut h));
        if status == NtStatus::SUCCESS { Context::handed(h) } else { None }
    }

    /// The reference that [`Context::into_handle`] gave away; NULL is none.
    pub fn handed(h: HActCtx) -> Option<Context> {
        (!h.is_null()).then_some(Context(h))
    }

    pub fn handle(&self) -> HActCtx {
        self.0
    }

    /// The handle, whose reference is who gets it's.
    pub fn into_handle(self) -> HActCtx {
        ManuallyDrop::new(self).0
    }

    /// Activate it in a frame on the stack of the suspended thread `teb`, which
    /// releases it when it goes (D685).
    pub fn start_with(self, teb: GuestPtr<Teb>) -> NtStatus {
        let (mut cookie, flags) = (Cookie::default(), RELEASE_ON_STACK_DEALLOCATION);
        let status = ntdll::RtlActivateActivationContextEx(flags, teb, self.0, GuestPtr::of(&mut cookie));
        if status == NtStatus::SUCCESS {
            self.into_handle();
        }
        status
    }

    /// Run `f` with it active: a user APC's (D689 §5). It is deactivated after that
    /// (which raises on an early deactivation, D315) if it could be activated, then
    /// released.
    pub fn run(self, f: impl FnOnce()) {
        let mut cookie = Cookie::default();
        let status = ntdll::RtlActivateActivationContext(0, self.0, GuestPtr::of(&mut cookie));
        f();
        if status == NtStatus::SUCCESS {
            ntdll::RtlDeactivateActivationContext(0, cookie);
        }
    }
}
