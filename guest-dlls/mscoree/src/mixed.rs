//! Managed images that hold native code too ("mixed mode", C++/CLI). They are
//! loaded as any DLL, with their imports and relocations, and their entry
//! point calls [`_CorDllMain`](crate::_CorDllMain). Native code calls their
//! managed methods through v-table slots (ECMA-335 II.25.3.3.3).
//!
//! The runtime is not asked for anything while the loader calls the entry
//! points: a slot asks for its method at its first call ([`resolve`]), which
//! starts the runtime in a native process. A program that names such an
//! assembly gets it through [`preload`]: Mono opens files, and an image with
//! native code runs only as a loaded module.

use alloc::vec::Vec;
use core::mem::ManuallyDrop;

use assembly::{Arch, FOLDERS, Key, Name};
use guest_common::log::log;
use guest_common::ptr::{FnPtr, GuestFn, fn_addr};
use nt_types::memory::PAGE_READWRITE;
use pe_core::clr::{self, ImageCor20Header, VtFixup};

use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::mono::{self, Assembly, AssemblyName, Image};
use crate::program;
use crate::text::{NoMemory, Utf8, Wide};
use crate::{GuestPtr, HModule, Handle};

type DllMain = extern "system" fn(HModule, u32, GuestPtr<u8>) -> u32;

const DLL_PROCESS_ATTACH: u32 = 1;

/// A loaded image with native code. It stays for the rest of the process, as
/// its code does: Windows does not unload such a DLL either.
#[derive(Clone, Copy)]
struct Module {
    base: HModule,
    /// Mono's view of it, NULL before it was needed.
    image: GuestPtr<Image>,
    assembly: GuestPtr<Assembly>,
}

/// A v-table slot of a [`Module`], known by its base.
#[derive(Clone, Copy)]
struct Slot {
    base: HModule,
    at: GuestPtr<nt_types::Ptr>,
    token: u32,
    kind: u16,
}

/// The loaded images, and their slots: a stub holds its slot's place in the
/// list. Nothing else runs while a lock is held.
struct Loaded {
    modules: Vec<Module, ProcessHeap>,
    slots: Vec<Slot, ProcessHeap>,
}

static LOADED: RwLock<Option<Loaded>> = RwLock::new(None);

fn add<T>(to: &mut Vec<T, ProcessHeap>, value: T) -> Result<(), NoMemory> {
    to.try_reserve(1).map_err(|_| NoMemory)?;
    to.push(value);
    Ok(())
}

fn known(base: HModule) -> Option<Module> {
    LOADED.read().as_ref()?.modules.iter().find(|m| m.base == base).copied()
}

/// The CLR header of a loaded or mapped image.
pub fn header(base: HModule) -> Option<ImageCor20Header> {
    const MAPPED: u8 = 1;
    let mut size = 0u32;
    let at = k::RtlImageDirectoryEntryToData(
        base,
        MAPPED,
        clr::IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR,
        GuestPtr::of(&mut size),
    );
    (!at.is_null()).then(|| at.cast::<ImageCor20Header>().read())
}

/// Does the image hold native code beside its IL?
pub fn has_native_code(base: HModule) -> bool {
    header(base).is_some_and(|h| h.flags & clr::ILONLY == 0)
}

fn at<T>(base: HModule, rva: u32) -> GuestPtr<T> {
    GuestPtr::new(base.wide() + u64::from(rva))
}

/// `_CorDllMain`: what the loader's call of an image's entry point does.
pub fn dll_main(base: HModule, reason: u32, reserved: GuestPtr<u8>) -> u32 {
    let Some(h) = header(base) else { return 0 };
    if reason == DLL_PROCESS_ATTACH && known(base).is_none() {
        match attach(base, &h) {
            Ok(true) => {}
            Ok(false) => {
                log(&[b"mscoree.dll: a DLL has method slots of another width than the process's"]);
                return 0;
            }
            Err(NoMemory) => return 0,
        }
    }
    if h.flags & clr::NATIVE_ENTRYPOINT != 0 && h.entry_point != 0 {
        return GuestFn::<DllMain>::new(at::<u8>(base, h.entry_point).addr()).call((base, reason, reserved));
    }
    if h.entry_point != 0 && reason == DLL_PROCESS_ATTACH {
        log(&[b"mscoree.dll: limit mscoree-managed-dllmain: a DLL's managed DllMain is not called"]);
    }
    1
}

/// Take the image in, and point its slots at stubs. `false` if they have
/// another width than the process's pointers.
pub fn attach(base: HModule, h: &ImageCor20Header) -> Result<bool, NoMemory> {
    let table = at::<VtFixup>(base, h.vtable_fixups.virtual_address);
    let entries = h.vtable_fixups.size as usize / size_of::<VtFixup>();
    let fixups = || (0..entries).map(|i| table.add(i).read());
    if !fixups().all(|f| f.fits(size_of::<nt_types::Ptr>())) {
        return Ok(false);
    }
    let slots: usize = fixups().map(|f| usize::from(f.count)).sum();
    let mut code = GuestPtr::null();
    if slots != 0 {
        code = k::code_pages(slots * clr::STUB);
        if code.is_null() {
            return Err(NoMemory);
        }
    }
    let heap = ProcessHeap::new;
    let mut loaded = LOADED.write();
    let loaded = loaded.get_or_insert_with(|| Loaded { modules: Vec::new_in(heap()), slots: Vec::new_in(heap()) });
    add(&mut loaded.modules, Module { base, image: GuestPtr::null(), assembly: GuestPtr::null() })?;
    let mut stub = code.cast::<[u8; clr::STUB]>();
    for f in fixups() {
        let first = at::<nt_types::Ptr>(base, f.rva);
        for i in 0..usize::from(f.count) {
            let at = first.add(i);
            let token = nt_types::wide(at.read()) as u32;
            stub.write(stub_of(loaded.slots.len()));
            add(&mut loaded.slots, Slot { base, at, token, kind: f.kind })?;
            set(at, stub.addr());
            stub = stub.add(1);
        }
    }
    Ok(true)
}

/// The stub of the `slot`th slot.
fn stub_of(slot: usize) -> [u8; clr::STUB] {
    let resolve = fn_addr(resolve as *const ());
    #[cfg(target_arch = "x86")]
    return clr::stub32(resolve as u32, slot as u32);
    #[cfg(not(target_arch = "x86"))]
    clr::stub64(resolve, slot as u64)
}

/// Write a slot, which may be in a section the program cannot write.
fn set(at: GuestPtr<nt_types::Ptr>, to: u64) {
    let size = size_of::<nt_types::Ptr>();
    let mut old = 0u32;
    k::VirtualProtect(at.cast(), size, PAGE_READWRITE, GuestPtr::of(&mut old));
    at.write(nt_types::narrow(to));
    k::VirtualProtect(at.cast(), size, old, GuestPtr::of(&mut old));
}

/// The first call of a slot's method: the address to call it at, which the
/// slot holds from now on. Two threads here at once get one each, and either
/// is good.
extern "system" fn resolve(slot: usize) -> nt_types::Ptr {
    let slot = LOADED.read().as_ref().and_then(|l| l.slots.get(slot).copied());
    let method = slot.map_or(Ok(None), method);
    let (Some(slot), Ok(Some(at))) = (slot, method) else {
        log(&[b"mscoree.dll: native code called a managed method that the runtime does not give"]);
        program::exit(program::EXCEPTION_COMPLUS)
    };
    set(slot.at, at);
    nt_types::narrow(at)
}

fn method(slot: Slot) -> Result<Option<u64>, NoMemory> {
    if !program::ready()? {
        return Ok(None);
    }
    if mono::domain().is_null() {
        mono::attach_thread(mono::root_domain());
    }
    if assembly_of(slot.base)?.is_null() {
        return Ok(None);
    }
    let Some(module) = known(slot.base) else { return Ok(None) };
    let at = mono::slot_method(module.image, slot.token, slot.kind);
    Ok((!at.is_null()).then(|| at.addr()))
}

/// Mono's assembly of a loaded image, NULL if Mono refuses it. Mono returns
/// the one it has when two threads ask.
fn assembly_of(base: HModule) -> Result<GuestPtr<Assembly>, NoMemory> {
    if let Some(m) = known(base).filter(|m| !m.assembly.is_null()) {
        return Ok(m.assembly);
    }
    /// The image has an entry point the loader called: Mono does not own the
    /// module.
    const LOADED_IMAGE: i32 = 1;
    // The image keeps its name's memory.
    let name = ManuallyDrop::new(Wide::module(base)?.utf8()?);
    let mut status = 0i32;
    let image = mono::image_of_module(base, name.at(), LOADED_IMAGE, GuestPtr::of(&mut status));
    if image.is_null() {
        log(&[b"mscoree.dll: the .NET runtime cannot open ", name.get()]);
        return Ok(GuestPtr::null());
    }
    // Known before the assembly: loading that may call the module's methods.
    let keep = |assembly| {
        if let Some(m) = LOADED.write().as_mut().and_then(|l| l.modules.iter_mut().find(|m| m.base == base)) {
            (m.image, m.assembly) = (image, assembly);
        }
    };
    keep(GuestPtr::null());
    let assembly = mono::assembly_of_image(image, name.at(), GuestPtr::of(&mut status));
    keep(assembly);
    Ok(assembly)
}

/// The assembly of the program itself when it holds native code: `None` for
/// one that Mono opens from its file.
pub fn program() -> Result<Option<GuestPtr<Assembly>>, NoMemory> {
    let base = k::GetModuleHandleW(GuestPtr::null());
    let Some(h) = header(base).filter(|h| h.flags & clr::ILONLY == 0) else { return Ok(None) };
    if !attach(base, &h)? {
        return Ok(Some(GuestPtr::null()));
    }
    assembly_of(base).map(Some)
}

/// `MonoAssemblyPreLoadFunc`: the assembly `name` if it is in the global
/// assembly cache, or one with native code in the program's folder or in one of
/// `folders`. NULL lets Mono look for it.
pub extern "C" fn preload(
    name: GuestPtr<AssemblyName>,
    folders: GuestPtr<GuestPtr<u8>>,
    _data: GuestPtr<u8>,
) -> GuestPtr<Assembly> {
    let find = || -> Result<GuestPtr<Assembly>, NoMemory> {
        let cached = in_cache(name)?;
        if !cached.is_null() {
            return Ok(cached);
        }
        let name = Utf8::read(mono::simple_name(name))?;
        let program = Wide::program()?;
        let found = in_folder(program.split_path().0, name.get())?;
        if !found.is_null() || folders.is_null() {
            return Ok(found);
        }
        let list = (0..).map(|i| folders.add(i).read()).take_while(|f| !f.is_null());
        for folder in list {
            let mut wide = Wide::of(Utf8::read(folder)?.get())?;
            wide.push_str(r"\")?;
            let found = in_folder(wide.get(), name.get())?;
            if !found.is_null() {
                return Ok(found);
            }
        }
        Ok(GuestPtr::null())
    };
    find().unwrap_or_else(|NoMemory| GuestPtr::null())
}

/// An assembly with a key from the cache that fusion.dll installs it in
/// (D1634), where Windows looks first (Learn, "How the Runtime Locates
/// Assemblies"): that of the version asked for, of the process's width before
/// one of any.
fn in_cache(name: GuestPtr<AssemblyName>) -> Result<GuestPtr<Assembly>, NoMemory> {
    let (token, culture) = (mono::key_token(name), mono::culture(name));
    if token.is_null() {
        return Ok(GuestPtr::null());
    }
    let (mut minor, mut build, mut revision) = (0u16, 0u16, 0u16);
    let major = mono::version(name, GuestPtr::of(&mut minor), GuestPtr::of(&mut build), GuestPtr::of(&mut revision));
    let culture = if culture.is_null() { Wide::new()? } else { Wide::of(Utf8::read(culture)?.get())? };
    let said = Name {
        version: [major, minor, build, revision].map(Some),
        culture: Some(culture.get()),
        key: Key::parse(Wide::of(Utf8::read(token)?.get())?.get()),
        ..Name::default()
    };
    let mut leaf = Wide::new()?;
    if !said.folder(&mut |u| leaf.push(&[u]))? {
        return Ok(GuestPtr::null());
    }
    let simple = Utf8::read(mono::simple_name(name))?;
    let other_width = if cfg!(target_pointer_width = "64") { Arch::X86 } else { Arch::Amd64 };
    for (part, _) in FOLDERS.into_iter().filter(|f| f.1 != Some(other_width)) {
        let mut folder = Wide::windows()?;
        for more in [r"\assembly\", part, r"\"] {
            folder.push_str(more)?;
        }
        folder.push(Wide::of(simple.get())?.get())?;
        folder.push_str(r"\")?;
        folder.push(leaf.get())?;
        folder.push_str(r"\")?;
        let native = in_folder(folder.get(), simple.get())?;
        if !native.is_null() {
            return Ok(native);
        }
        folder.push(Wide::of(simple.get())?.get())?;
        folder.push_str(".dll")?;
        if k::GetFileAttributesW(folder.at()) != u32::MAX {
            return Ok(mono::assembly_open(mono::domain(), folder.utf8()?.at()));
        }
    }
    Ok(GuestPtr::null())
}

/// The assembly `<folder><name>.dll`, if that is an image with native code.
/// `folder` ends in a separator.
fn in_folder(folder: &[u16], name: &[u8]) -> Result<GuestPtr<Assembly>, NoMemory> {
    /// `LOAD_LIBRARY_AS_IMAGE_RESOURCE`: mapped, none of its code run.
    const TO_READ: u32 = 0x20;
    /// `LOAD_WITH_ALTERED_SEARCH_PATH`.
    const FROM_ITS_FOLDER: u32 = 0x8;
    let mut path = Wide::new()?;
    path.push(folder)?;
    path.push(Wide::of(name)?.get())?;
    path.push_str(".dll")?;
    let file = k::LoadLibraryExW(path.at(), Handle::NULL, TO_READ);
    if file.is_null() {
        return Ok(GuestPtr::null());
    }
    let native = has_native_code(file);
    k::FreeLibrary(file);
    if !native {
        return Ok(GuestPtr::null());
    }
    let base = k::LoadLibraryExW(path.at(), Handle::NULL, FROM_ITS_FOLDER);
    if known(base).is_some() {
        return assembly_of(base);
    }
    log(&[b"mscoree.dll: cannot load the DLL of managed and native code ", path.utf8()?.get()]);
    Ok(GuestPtr::null())
}

/// Have Mono ask [`preload`] first.
pub fn install() {
    mono::on_preload(FnPtr::of(preload as mono::Preload), GuestPtr::null());
}
