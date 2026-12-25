//! Delay-load resolution (M9 Task 41 slice 5, D667 item 4): the documented
//! `IMAGE_DELAYLOAD_DESCRIPTOR` (`winnt.h`), the `DELAYLOAD_INFO` a failure
//! hook receives (`delayloadhandler.h`), and the rules by which 26100's
//! `LdrResolveDelayLoadedAPI` and `LdrResolveDelayLoadsFromDll` bind an
//! import, as native run r1 of `m9_delayload_probe` shows them
//! (`docs/m9-evidence/task41-delayload-r1-windows/`). ntdll runs them on
//! guest memory through [`Env`].
//!
//! - **A bind** ([`resolve`]). The thunk's index in the IAT picks the
//!   import name table's entry: an ordinal when its top bit is set, else
//!   the RVA of a hint/name entry. The module-handle slot is used when it
//!   holds a module; otherwise the DLL is loaded (and pinned: r1's 32
//!   `FreeLibrary` calls leave it loaded) and its handle stored in the
//!   slot. The import's address is written into the IAT slot and returned.
//! - **A failure** calls the DLL hook with a 72-byte `DELAYLOAD_INFO`,
//!   reason [`REASON_FAILURE`] (4), the module base (0 when the DLL did
//!   not load) and the Win32 error of the status (126, 127, 182). When the
//!   hook is absent or returns 0, the system hook gets the DLL name and the
//!   procedure (a name, or the ordinal as the pointer). Their value is the
//!   result; it is written into the IAT slot only for a missing ordinal
//!   (r1 `present-noordinal-stub`: `slot=stub`; `present-noname-stub` and
//!   `absent-dll-stub`: `slot=own`). With neither hook the result is 0 and
//!   nothing is raised. The thread's last error is never set (r1: `e=0`).
//! - **A whole DLL** ([`resolve_from_dll`]). Flags other than 0 give
//!   `STATUS_INVALID_PARAMETER` (r1 flags 1 and 2) before anything is
//!   read. The descriptor whose DLL name matches, without regard to ASCII
//!   case (r1 `present-upper`), has every import bound; a failure stops
//!   the walk with `STATUS_DELAY_LOAD_FAILED` (r1 `absent-0`:
//!   `0xc0000412`, nothing bound). No hook is called.
//!
//! Not observed by r1, and chosen here: a descriptor without the
//! `RvaBased` attribute (a 32-bit VA layout no x64 linker writes) resolves
//! nothing and returns 0; a DLL name no descriptor carries gives
//! `STATUS_DLL_NOT_FOUND`; a failing import of a DLL that did load stops
//! [`resolve_from_dll`] with `STATUS_DELAY_LOAD_FAILED` too; an ordinal
//! import of a DLL that did not load keeps its IAT slot, as a name does
//! (r1 has no such import): only a missing ordinal of a loaded DLL gets
//! the hooks' value; `Flags` is not read.

use core::convert::Infallible;
use core::mem::{offset_of, size_of};

use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, DelayloadInfo, DelayloadProcDescriptor, ImageDelayloadDescriptor};
use pe_core::image::{
    Format, IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, ImageHeaders, Infallibly,
    Reader,
};

use crate::error::dos_error;

/// `IMAGE_ORDINAL_FLAG64`.
pub const ORDINAL_FLAG: u64 = 1 << 63;
/// `IMAGE_ORDINAL_FLAG32`.
pub const ORDINAL_FLAG32: u64 = 1 << 31;
/// The hook's `NotificationReason` for a failed bind (r1: `reason=4`).
pub const REASON_FAILURE: u32 = 4;
/// Descriptors read at most (bounds a directory without a terminator).
const MAX_DESCRIPTORS: u64 = 4096;
/// Imports of one descriptor bound at most by [`resolve_from_dll`].
const MAX_IMPORTS: u64 = 65536;

/// The descriptor at `addr` in the image, read field by field through
/// [`Env`] (which reads `u32`s, not bytes), in field order.
pub fn read_descriptor<E: Env + ?Sized>(env: &E, addr: u64) -> ImageDelayloadDescriptor {
    type D = ImageDelayloadDescriptor;
    D {
        attributes: env.read_u32(addr + offset_of!(D, attributes) as u64),
        dll_name_rva: env.read_u32(addr + offset_of!(D, dll_name_rva) as u64),
        module_handle_rva: env.read_u32(addr + offset_of!(D, module_handle_rva) as u64),
        import_address_table_rva: env.read_u32(addr + offset_of!(D, import_address_table_rva) as u64),
        import_name_table_rva: env.read_u32(addr + offset_of!(D, import_name_table_rva) as u64),
        bound_import_address_table_rva: env.read_u32(addr + offset_of!(D, bound_import_address_table_rva) as u64),
        unload_information_table_rva: env.read_u32(addr + offset_of!(D, unload_information_table_rva) as u64),
        time_date_stamp: env.read_u32(addr + offset_of!(D, time_date_stamp) as u64),
    }
}

/// One import: by name (the address of its NUL-terminated name, after the
/// hint) or by ordinal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Import {
    Name(u64),
    Ordinal(u16),
}

impl Import {
    /// The import an import-name-table entry of the image at `base` names.
    pub fn of_entry(format: Format, base: u64, entry: u64) -> Import {
        let flag = match format {
            Format::Pe32 => ORDINAL_FLAG32,
            Format::Pe32Plus => ORDINAL_FLAG,
        };
        if entry & flag != 0 { Import::Ordinal(entry as u16) } else { Import::Name(base + u64::from(entry as u32) + 2) }
    }

    /// The procedure argument of the system hook (and of `GetProcAddress`):
    /// the name's address, or the ordinal as the pointer.
    pub fn proc_arg(self) -> u64 {
        match self {
            Import::Name(a) => a,
            Import::Ordinal(o) => u64::from(o),
        }
    }
}

/// `DELAYLOAD_INFO` (`delayloadhandler.h`), as the DLL hook receives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub descriptor: u64,
    pub thunk: u64,
    pub dll_name: u64,
    pub import: Import,
    pub module: u64,
    pub last_error: u32,
}

impl Info {
    /// The `DELAYLOAD_INFO` the hook gets: `Size` 72, the procedure as
    /// `ImportDescribedByName` and the name's address or the ordinal,
    /// `Unused` and every hole 0.
    pub fn delayload_info(&self) -> DelayloadInfo {
        DelayloadInfo {
            size: size_of::<DelayloadInfo>() as u32,
            delayload_descriptor: nt_types::narrow(self.descriptor),
            thunk_address: nt_types::narrow(self.thunk),
            target_dll_name: nt_types::narrow(self.dll_name),
            target_api_descriptor: DelayloadProcDescriptor {
                import_described_by_name: u32::from(matches!(self.import, Import::Name(_))),
                description: nt_types::narrow(self.import.proc_arg()),
                ..DelayloadProcDescriptor::default()
            },
            target_module_base: nt_types::narrow(self.module),
            last_error: self.last_error,
            ..DelayloadInfo::default()
        }
    }
}

/// What resolution needs of the process: its memory, its loader and the
/// hooks' calls.
pub trait Env {
    /// The format of the process' images, which gives the width of an
    /// `IMAGE_THUNK_DATA` and of the module-handle slot (D1151).
    const FORMAT: Format;
    fn read_u8(&self, addr: u64) -> u8;
    fn read_u32(&self, addr: u64) -> u32;
    /// The pointer-sized value at `addr`.
    fn read_ptr(&self, addr: u64) -> u64;
    /// Load the DLL whose ANSI name is at `name` and pin it.
    fn load(&mut self, name: u64) -> Result<u64, NtStatus>;
    /// The address of `import` in the module at `module`.
    fn procedure(&mut self, module: u64, import: Import) -> Result<u64, NtStatus>;
    /// Store `module` in the module-handle slot at `slot` unless another
    /// thread stored one first; the module the slot then holds.
    fn store_module(&mut self, slot: u64, module: u64) -> u64;
    /// Write `value` into the IAT slot at `slot`, making it writable for
    /// the write when its page is not.
    fn write_slot(&mut self, slot: u64, value: u64);
    /// Call the DLL hook `PVOID (WINAPI *)(ULONG, PDELAYLOAD_INFO)`.
    fn dll_hook(&mut self, hook: u64, reason: u32, info: &Info) -> u64;
    /// Call the system hook `PVOID (WINAPI *)(PCSTR, PCSTR)`.
    fn system_hook(&mut self, hook: u64, dll_name: u64, proc: u64) -> u64;
}

/// The address of entry `i` of the import address or name table at
/// `table`, an array of `IMAGE_THUNK_DATA` (one pointer): `table + i` in
/// C, wrapping as C's pointer arithmetic does (an IAT slot below the table
/// gives a huge index).
fn thunk_at(format: Format, table: u64, i: u64) -> u64 {
    table.wrapping_add(i.wrapping_mul(thunk_size(format)))
}

/// `sizeof(IMAGE_THUNK_DATA)` of an image of `format`.
const fn thunk_size(format: Format) -> u64 {
    match format {
        Format::Pe32 => 4,
        Format::Pe32Plus => 8,
    }
}

/// The import the IAT slot `thunk` of descriptor `d` binds.
pub fn import_of<E: Env + ?Sized>(env: &E, base: u64, d: &ImageDelayloadDescriptor, thunk: u64) -> Import {
    let index = thunk.wrapping_sub(base + u64::from(d.import_address_table_rva)) / thunk_size(E::FORMAT);
    let entry = env.read_ptr(thunk_at(E::FORMAT, base + u64::from(d.import_name_table_rva), index));
    Import::of_entry(E::FORMAT, base, entry)
}

/// The module of descriptor `d`: the slot's, or the DLL loaded (pinned)
/// and stored in the slot.
fn module_of<E: Env + ?Sized>(env: &mut E, base: u64, d: &ImageDelayloadDescriptor) -> Result<u64, NtStatus> {
    let slot = base + u64::from(d.module_handle_rva);
    match env.read_ptr(slot) {
        0 => {
            let m = env.load(base + u64::from(d.dll_name_rva))?;
            Ok(env.store_module(slot, m))
        }
        m => Ok(m),
    }
}

/// `LdrResolveDelayLoadedAPI(ParentModuleBase, DelayloadDescriptor,
/// FailureDllHook, FailureSystemHook, ThunkAddress, Flags)`: the import's
/// address, or the hooks' value (see the module documentation).
pub fn resolve<E: Env + ?Sized>(
    env: &mut E,
    base: u64,
    descriptor: u64,
    dll_hook: u64,
    sys_hook: u64,
    thunk: u64,
) -> u64 {
    let d = read_descriptor(env, descriptor);
    if d.attributes & ImageDelayloadDescriptor::ATTRIBUTE_RVA_BASED == 0 {
        return 0;
    }
    let import = import_of(env, base, &d, thunk);
    let mut module = 0;
    let r = module_of(env, base, &d).and_then(|m| {
        module = m;
        env.procedure(m, import)
    });
    let status = match r {
        Ok(addr) => {
            env.write_slot(thunk, addr);
            return addr;
        }
        Err(s) => s,
    };
    let dll_name = base + u64::from(d.dll_name_rva);
    let info = Info { descriptor, thunk, dll_name, import, module, last_error: dos_error(status.to_raw()) };
    let mut v = if dll_hook != 0 { env.dll_hook(dll_hook, REASON_FAILURE, &info) } else { 0 };
    if v == 0 && sys_hook != 0 {
        v = env.system_hook(sys_hook, dll_name, import.proc_arg());
    }
    if v != 0 && matches!(import, Import::Ordinal(_)) && status == NtStatus::ORDINAL_NOT_FOUND {
        env.write_slot(thunk, v);
    }
    v
}

/// The image headers as `pe_core::image` reads them (D688 rule 5), through
/// [`Env`]'s reads, which cannot fail.
struct Headers<'e, E: ?Sized>(&'e E);

impl<E: Env + ?Sized> Reader for Headers<'_, E> {
    type Error = Infallible;

    /// [`Env`] has no 16-bit read: the low half of a 32-bit one, as
    /// [`descriptors`] has always read the optional header's `Magic`.
    fn read_u16(&self, at: u64) -> Result<u16, Infallible> {
        Ok(self.0.read_u32(at) as u16)
    }

    fn read_u32(&self, at: u64) -> Result<u32, Infallible> {
        Ok(self.0.read_u32(at))
    }
}

/// The delay-load descriptors of the image at `base`: their
/// addresses, in directory order, up to the terminator (a zero DLL name).
pub fn descriptors<E: Env + ?Sized>(env: &E, base: u64) -> impl Iterator<Item = u64> + '_ {
    let mut dir = 0;
    let r = Headers(env);
    if ImageHeaders::dos_magic(&r, base).infallible() == IMAGE_DOS_SIGNATURE {
        let h = ImageHeaders::new(&r, base + u64::from(ImageHeaders::e_lfanew(&r, base).infallible()));
        // "PE\0\0", the process' optional header, and enough data directories.
        if h.signature().infallible() == IMAGE_NT_SIGNATURE
            && Format::of(h.magic().infallible()) == Some(E::FORMAT)
            && h.number_of_rva_and_sizes(E::FORMAT).infallible() > IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT
        {
            dir = env.read_u32(h.data_directory_at(E::FORMAT, IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT));
        }
    }
    let first = base + u64::from(dir);
    (0..MAX_DESCRIPTORS).map(move |i| first + i * size_of::<ImageDelayloadDescriptor>() as u64).take_while(move |&a| {
        dir != 0 && env.read_u32(a + offset_of!(ImageDelayloadDescriptor, dll_name_rva) as u64) != 0
    })
}

/// Do the NUL-terminated ANSI string at `addr` and `name` match without
/// regard to ASCII case?
fn same_name<E: Env + ?Sized>(env: &E, addr: u64, name: &[u8]) -> bool {
    let text = BuffPtr::<u8>::new(addr);
    for (i, &c) in name.iter().enumerate() {
        let b = env.read_u8(text.add(i).addr());
        if b == 0 || !b.eq_ignore_ascii_case(&c) {
            return false;
        }
    }
    env.read_u8(text.add(name.len()).addr()) == 0
}

/// The descriptor of the image at `base` naming the DLL `name`.
fn descriptor_of<E: Env + ?Sized>(env: &E, base: u64, name: &[u8]) -> Option<u64> {
    let dll_name =
        |a: u64| base + u64::from(env.read_u32(a + offset_of!(ImageDelayloadDescriptor, dll_name_rva) as u64));
    descriptors(env, base).find(|&a| same_name(env, dll_name(a), name))
}

/// `LdrQueryOptionalDelayLoadedAPI(ParentModuleBase, DllName, ProcedureName,
/// Flags)`: does the DLL `name`, which the image at `base` delay-loads, have
/// the function whose name is at `procedure`? The DLL is loaded for it as a
/// call would (D1277).
pub fn query<E: Env + ?Sized>(env: &mut E, base: u64, name: &[u8], procedure: u64, flags: u32) -> NtStatus {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    let Some(at) = descriptor_of(env, base, name) else { return NtStatus::DLL_NOT_FOUND };
    let d = read_descriptor(env, at);
    let found = module_of(env, base, &d).and_then(|m| env.procedure(m, Import::Name(procedure)));
    found.map_or_else(|s| s, |_| NtStatus::SUCCESS)
}

/// `LdrResolveDelayLoadsFromDll(ParentModuleBase, TargetDllName, Flags)`:
/// bind every import of the descriptor naming `name` (its bytes, without
/// the NUL).
pub fn resolve_from_dll<E: Env + ?Sized>(env: &mut E, base: u64, name: &[u8], flags: u32) -> NtStatus {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    let Some(at) = descriptor_of(env, base, name) else { return NtStatus::DLL_NOT_FOUND };
    let d = read_descriptor(env, at);
    if d.attributes & ImageDelayloadDescriptor::ATTRIBUTE_RVA_BASED == 0 {
        return NtStatus::DELAY_LOAD_FAILED;
    }
    let (iat, int) = (base + u64::from(d.import_address_table_rva), base + u64::from(d.import_name_table_rva));
    for i in 0..MAX_IMPORTS {
        let entry = env.read_ptr(thunk_at(E::FORMAT, int, i));
        if entry == 0 {
            break;
        }
        let r = module_of(env, base, &d).and_then(|m| env.procedure(m, Import::of_entry(E::FORMAT, base, entry)));
        match r {
            Ok(addr) => env.write_slot(thunk_at(E::FORMAT, iat, i), addr),
            Err(_) => return NtStatus::DELAY_LOAD_FAILED,
        }
    }
    NtStatus::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use nt_types::abi::Plain;
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    /// A DLL the loader finds: name, base, exports by name, exports by
    /// ordinal.
    type Dll = (&'static str, u64, Vec<(&'static str, u64)>, Vec<(u16, u64)>);

    /// A process with one image at BASE and DLLs the loader finds by name.
    struct Fake {
        mem: Vec<u8>,
        dlls: Vec<Dll>,
        loads: Vec<u64>,
        hook_calls: Vec<Info>,
        sys_calls: Vec<(u64, u64)>,
        dll_value: u64,
        sys_value: u64,
    }

    const BASE: u64 = 0x1_4000_0000;
    const DESC: u64 = 0x400; // RVA of the directory
    const IAT: u32 = 0x800;
    const INT: u32 = 0x900;
    const MODSLOT: u32 = 0xA00;
    const NAMES: u32 = 0xB00;

    impl Fake {
        fn put(&mut self, rva: u64, b: &[u8]) {
            self.mem[rva as usize..rva as usize + b.len()].copy_from_slice(b);
        }
        fn put_u32(&mut self, rva: u64, v: u32) {
            self.put(rva, &v.to_le_bytes());
        }
        fn put_u64(&mut self, rva: u64, v: u64) {
            self.put(rva, &v.to_le_bytes());
        }
        fn get_u64(&self, rva: u64) -> u64 {
            u64::from_le_bytes(self.mem[rva as usize..rva as usize + 8].try_into().unwrap())
        }

        /// An image delay-loading "present.dll" (add, #7, value) and, when
        /// `two`, "absent.dll" (fn) after it.
        fn new(two: bool) -> Fake {
            let mut f = Fake {
                mem: vec![0; 0x2000],
                dlls: vec![(
                    "present.dll",
                    0x7000_0000,
                    vec![("add", 0x7000_1000), ("value", 0x7000_2000)],
                    vec![(7, 0x7000_3000)],
                )],
                loads: Vec::new(),
                hook_calls: Vec::new(),
                sys_calls: Vec::new(),
                dll_value: 0,
                sys_value: 0,
            };
            f.put(0, b"MZ");
            f.put_u32(0x3C, 0x80);
            f.put_u32(0x80, 0x4550);
            f.put_u32(0x80 + 24, 0x20B);
            f.put_u32(0x80 + 24 + 108, 16);
            f.put_u32(0x80 + 24 + 112 + 8 * 13, DESC as u32);
            f.put_u32(0x80 + 24 + 112 + 8 * 13 + 4, 3 * 32);
            f.put(u64::from(NAMES), b"present.dll\0");
            f.put(u64::from(NAMES) + 0x20, b"\0\0add\0");
            f.put(u64::from(NAMES) + 0x30, b"\0\0value\0");
            f.put(u64::from(NAMES) + 0x40, b"absent.dll\0");
            f.put(u64::from(NAMES) + 0x50, b"\0\0fn\0");
            f.put(u64::from(NAMES) + 0x60, b"\0\0nosuch\0");
            let d = |f: &mut Fake, at: u64, name: u32, slot: u32, iat: u32, int: u32| {
                for (i, v) in [ImageDelayloadDescriptor::ATTRIBUTE_RVA_BASED, name, slot, iat, int, 0, 0, 0]
                    .into_iter()
                    .enumerate()
                {
                    f.put_u32(at + 4 * i as u64, v);
                }
            };
            d(&mut f, DESC, NAMES, MODSLOT, IAT, INT);
            f.put_u64(u64::from(INT), u64::from(NAMES) + 0x20);
            f.put_u64(u64::from(INT) + 8, ORDINAL_FLAG | 7);
            f.put_u64(u64::from(INT) + 16, u64::from(NAMES) + 0x30);
            for i in 0..3 {
                f.put_u64(u64::from(IAT) + 8 * i, BASE + 0x100 + i);
            }
            if two {
                d(&mut f, DESC + 32, NAMES + 0x40, MODSLOT + 8, IAT + 0x40, INT + 0x40);
                f.put_u64(u64::from(INT) + 0x40, u64::from(NAMES) + 0x50);
                f.put_u64(u64::from(IAT) + 0x40, BASE + 0x200);
            }
            f
        }

        fn name_at(&self, addr: u64) -> Vec<u8> {
            let mut out = Vec::new();
            let mut a = addr;
            while self.read_u8(a) != 0 {
                out.push(self.read_u8(a));
                a += 1;
            }
            out
        }
    }

    impl Env for Fake {
        const FORMAT: Format = Format::Pe32Plus;
        fn read_u8(&self, addr: u64) -> u8 {
            self.mem[(addr - BASE) as usize]
        }
        fn read_u32(&self, addr: u64) -> u32 {
            let a = (addr - BASE) as usize;
            u32::from_le_bytes(self.mem[a..a + 4].try_into().unwrap())
        }
        fn read_ptr(&self, addr: u64) -> u64 {
            self.get_u64(addr - BASE)
        }
        fn load(&mut self, name: u64) -> Result<u64, NtStatus> {
            let n = self.name_at(name);
            let d =
                self.dlls.iter().find(|d| d.0.as_bytes().eq_ignore_ascii_case(&n)).ok_or(NtStatus::DLL_NOT_FOUND)?;
            let b = d.1;
            self.loads.push(b);
            Ok(b)
        }
        fn procedure(&mut self, module: u64, import: Import) -> Result<u64, NtStatus> {
            let d = self.dlls.iter().find(|d| d.1 == module).expect("a loaded module");
            match import {
                Import::Name(a) => {
                    let n = self.name_at(a);
                    d.2.iter().find(|e| e.0.as_bytes() == n).map(|e| e.1).ok_or(NtStatus::PROCEDURE_NOT_FOUND)
                }
                Import::Ordinal(o) => d.3.iter().find(|e| e.0 == o).map(|e| e.1).ok_or(NtStatus::ORDINAL_NOT_FOUND),
            }
        }
        fn store_module(&mut self, slot: u64, module: u64) -> u64 {
            self.put_u64(slot - BASE, module);
            module
        }
        fn write_slot(&mut self, slot: u64, value: u64) {
            self.put_u64(slot - BASE, value);
        }
        fn dll_hook(&mut self, _hook: u64, reason: u32, info: &Info) -> u64 {
            assert_eq!(reason, REASON_FAILURE);
            self.hook_calls.push(*info);
            self.dll_value
        }
        fn system_hook(&mut self, _hook: u64, dll_name: u64, proc: u64) -> u64 {
            self.sys_calls.push((dll_name, proc));
            self.sys_value
        }
    }

    fn iat(f: &Fake, i: u64) -> u64 {
        f.get_u64(u64::from(IAT) + 8 * i)
    }

    #[test]
    fn the_descriptor_walk_stops_at_the_terminator() {
        let f = Fake::new(true);
        let all: Vec<u64> = descriptors(&f, BASE).collect();
        assert_eq!(all, [BASE + DESC, BASE + DESC + 32]);
        let d = read_descriptor(&f, all[1]);
        assert_eq!(f.name_at(BASE + u64::from(d.dll_name_rva)), b"absent.dll");
        assert_eq!(d.attributes, 1);
        let one = Fake::new(false);
        assert_eq!(descriptors(&one, BASE).count(), 1);
    }

    #[test]
    fn an_image_without_a_delay_directory_has_no_descriptors() {
        let mut f = Fake::new(true);
        f.put_u32(0x80 + 24 + 112 + 8 * 13, 0);
        assert_eq!(descriptors(&f, BASE).count(), 0);
        let mut f = Fake::new(true);
        f.put(0, b"XX");
        assert_eq!(descriptors(&f, BASE).count(), 0);
        assert_eq!(resolve_from_dll(&mut f, BASE, b"present.dll", 0), NtStatus::DLL_NOT_FOUND);
    }

    /// An i386 image, whose thunks and module slot are 4 bytes.
    struct Fake32(Fake);

    impl Env for Fake32 {
        const FORMAT: Format = Format::Pe32;
        fn read_u8(&self, addr: u64) -> u8 {
            self.0.read_u8(addr)
        }
        fn read_u32(&self, addr: u64) -> u32 {
            self.0.read_u32(addr)
        }
        fn read_ptr(&self, addr: u64) -> u64 {
            u64::from(self.0.read_u32(addr))
        }
        fn load(&mut self, name: u64) -> Result<u64, NtStatus> {
            self.0.load(name)
        }
        fn procedure(&mut self, module: u64, import: Import) -> Result<u64, NtStatus> {
            self.0.procedure(module, import)
        }
        fn store_module(&mut self, slot: u64, module: u64) -> u64 {
            self.0.put_u32(slot - BASE, module as u32);
            module
        }
        fn write_slot(&mut self, slot: u64, value: u64) {
            self.0.put_u32(slot - BASE, value as u32);
        }
        fn dll_hook(&mut self, hook: u64, reason: u32, info: &Info) -> u64 {
            self.0.dll_hook(hook, reason, info)
        }
        fn system_hook(&mut self, hook: u64, dll_name: u64, proc: u64) -> u64 {
            self.0.system_hook(hook, dll_name, proc)
        }
    }

    #[test]
    fn a_pe32_image_binds_4_byte_thunks() {
        let mut f = Fake32(Fake::new(false));
        f.0.put_u32(0x80 + 24, 0x10B);
        f.0.put_u32(0x80 + 24 + 92, 16);
        f.0.put_u32(0x80 + 24 + 96 + 8 * 13, DESC as u32);
        f.0.put_u32(u64::from(INT) + 4, ORDINAL_FLAG32 as u32 | 7);
        f.0.put_u32(u64::from(INT) + 8, NAMES + 0x30);
        f.0.put_u32(u64::from(INT) + 12, 0);
        // Neighbours of the slots, which a 64-bit write would change.
        f.0.put_u32(u64::from(IAT) + 12, 0x5555_5555);
        f.0.put_u32(u64::from(MODSLOT) + 4, 0x6666_6666);
        assert_eq!(descriptors(&f, BASE).count(), 1);
        let slot = |i: u64| BASE + u64::from(IAT) + 4 * i;
        assert_eq!(resolve(&mut f, BASE, BASE + DESC, 0, 0, slot(1)), 0x7000_3000);
        assert_eq!(f.read_u32(slot(1)), 0x7000_3000);
        assert_eq!(resolve_from_dll(&mut f, BASE, b"present.dll", 0), NtStatus::SUCCESS);
        assert_eq!([0, 1, 2, 3].map(|i| f.read_u32(slot(i))), [0x7000_1000, 0x7000_3000, 0x7000_2000, 0x5555_5555]);
        assert_eq!(f.0.get_u64(u64::from(MODSLOT)), 0x6666_6666_7000_0000);
        // Loaded once.
        assert_eq!(f.0.loads.len(), 1);
    }

    #[test]
    fn the_thunk_index_picks_a_name_or_an_ordinal() {
        let f = Fake::new(false);
        let d = read_descriptor(&f, BASE + DESC);
        assert_eq!(import_of(&f, BASE, &d, BASE + u64::from(IAT)), Import::Name(BASE + u64::from(NAMES) + 0x22));
        assert_eq!(import_of(&f, BASE, &d, BASE + u64::from(IAT) + 8), Import::Ordinal(7));
    }

    #[test]
    fn a_bind_loads_stores_the_module_and_writes_the_slot() {
        let mut f = Fake::new(false);
        let r = resolve(&mut f, BASE, BASE + DESC, 0, 0, BASE + u64::from(IAT));
        assert_eq!(r, 0x7000_1000);
        assert_eq!(iat(&f, 0), 0x7000_1000);
        assert_eq!(f.get_u64(u64::from(MODSLOT)), 0x7000_0000);
        assert_eq!(f.loads, [0x7000_0000]);
        // The slot's module is used: no second load.
        let r = resolve(&mut f, BASE, BASE + DESC, 0, 0, BASE + u64::from(IAT) + 8);
        assert_eq!(r, 0x7000_3000);
        assert_eq!(iat(&f, 1), 0x7000_3000);
        assert_eq!(f.loads.len(), 1);
        assert_eq!(iat(&f, 2), BASE + 0x102);
    }

    #[test]
    fn without_hooks_a_failure_is_null_and_leaves_the_slot() {
        let mut f = Fake::new(true);
        let r = resolve(&mut f, BASE, BASE + DESC + 32, 0, 0, BASE + u64::from(IAT) + 0x40);
        assert_eq!(r, 0);
        assert_eq!(f.get_u64(u64::from(IAT) + 0x40), BASE + 0x200);
        assert_eq!(f.get_u64(u64::from(MODSLOT) + 8), 0);
    }

    /// An image whose descriptor names imports present.dll lacks.
    fn missing() -> Fake {
        let mut f = Fake::new(false);
        f.put_u64(u64::from(INT), u64::from(NAMES) + 0x60);
        f.put_u64(u64::from(INT) + 8, ORDINAL_FLAG | 999);
        f
    }

    #[test]
    fn the_dll_hook_gets_r1s_info_and_its_value_reaches_the_slot_only_for_an_ordinal() {
        let mut f = missing();
        f.dll_value = 0x5157;
        let r = resolve(&mut f, BASE, BASE + DESC, 1, 0, BASE + u64::from(IAT));
        assert_eq!(r, 0x5157);
        assert_eq!(iat(&f, 0), BASE + 0x100, "a missing name leaves the slot");
        let i = f.hook_calls[0];
        assert_eq!(
            (i.descriptor, i.thunk, i.module, i.last_error),
            (BASE + DESC, BASE + u64::from(IAT), 0x7000_0000, 127)
        );
        assert_eq!(i.dll_name, BASE + u64::from(NAMES));
        let r = resolve(&mut f, BASE, BASE + DESC, 1, 0, BASE + u64::from(IAT) + 8);
        assert_eq!(r, 0x5157);
        assert_eq!(iat(&f, 1), 0x5157, "a missing ordinal gets the hook's value");
        assert_eq!((f.hook_calls[1].import, f.hook_calls[1].last_error), (Import::Ordinal(999), 182));
        assert!(f.sys_calls.is_empty());
    }

    #[test]
    fn the_system_hook_follows_a_null_dll_hook() {
        let mut f = missing();
        f.sys_value = 0x5152;
        let r = resolve(&mut f, BASE, BASE + DESC, 1, 2, BASE + u64::from(IAT) + 8);
        assert_eq!(r, 0x5152);
        assert_eq!(iat(&f, 1), 0x5152);
        assert_eq!(f.hook_calls.len(), 1);
        assert_eq!(f.sys_calls, [(BASE + u64::from(NAMES), 999)]);
        // A null value from both: null, the slot left.
        let mut f = missing();
        assert_eq!(resolve(&mut f, BASE, BASE + DESC, 1, 2, BASE + u64::from(IAT) + 8), 0);
        assert_eq!(iat(&f, 1), BASE + 0x101);
    }

    #[test]
    fn an_absent_dll_reports_base_null_and_error_126() {
        let mut f = Fake::new(true);
        f.dll_value = 0x5157;
        let r = resolve(&mut f, BASE, BASE + DESC + 32, 1, 0, BASE + u64::from(IAT) + 0x40);
        assert_eq!(r, 0x5157);
        assert_eq!(f.get_u64(u64::from(IAT) + 0x40), BASE + 0x200);
        let i = f.hook_calls[0];
        assert_eq!((i.module, i.last_error, i.import), (0, 126, Import::Name(BASE + u64::from(NAMES) + 0x52)));
    }

    #[test]
    fn a_descriptor_without_rva_based_resolves_nothing() {
        let mut f = Fake::new(false);
        f.put_u32(DESC, 0);
        assert_eq!(resolve(&mut f, BASE, BASE + DESC, 1, 2, BASE + u64::from(IAT)), 0);
        assert!(f.loads.is_empty() && f.hook_calls.is_empty());
        assert_eq!(resolve_from_dll(&mut f, BASE, b"present.dll", 0), NtStatus::DELAY_LOAD_FAILED);
    }

    #[test]
    fn info_has_the_documented_x64_layout() {
        let i = Info {
            descriptor: 0x1111,
            thunk: 0x2222,
            dll_name: 0x3333,
            import: Import::Ordinal(999),
            module: 0x4444,
            last_error: 182,
        };
        let mut b = [0xAAu8; 72];
        i.delayload_info().write_to(&mut b);
        let q = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), 72);
        assert_eq!(
            (q(8), q(16), q(24), q(32), q(40), q(48), q(56), q(64)),
            (0x1111, 0x2222, 0x3333, 0, 999, 0x4444, 0, 182)
        );
        Info { import: Import::Name(0x5555), ..i }.delayload_info().write_to(&mut b);
        assert_eq!((b[32], u64::from_le_bytes(b[40..48].try_into().unwrap())), (1, 0x5555));
    }

    #[test]
    fn a_whole_dll_binds_every_import_by_case_insensitive_name() {
        let mut f = Fake::new(true);
        assert_eq!(resolve_from_dll(&mut f, BASE, b"PRESENT.DLL", 0), NtStatus::SUCCESS);
        assert_eq!([iat(&f, 0), iat(&f, 1), iat(&f, 2)], [0x7000_1000, 0x7000_3000, 0x7000_2000]);
        assert_eq!(f.get_u64(u64::from(MODSLOT)), 0x7000_0000);
        assert_eq!(f.loads.len(), 1);
    }

    #[test]
    fn a_whole_dll_checks_flags_first_and_fails_closed() {
        let mut f = Fake::new(true);
        for flags in [1, 2, 0x8000_0000] {
            assert_eq!(resolve_from_dll(&mut f, BASE, b"present.dll", flags), NtStatus::INVALID_PARAMETER);
        }
        assert!(f.loads.is_empty());
        assert_eq!(iat(&f, 0), BASE + 0x100);
        assert_eq!(resolve_from_dll(&mut f, BASE, b"absent.dll", 0), NtStatus::DELAY_LOAD_FAILED);
        assert_eq!(f.get_u64(u64::from(IAT) + 0x40), BASE + 0x200);
        assert_eq!(resolve_from_dll(&mut f, BASE, b"present", 0), NtStatus::DLL_NOT_FOUND);
        assert_eq!(resolve_from_dll(&mut f, BASE, b"present.dll.x", 0), NtStatus::DLL_NOT_FOUND);
        let mut f = missing();
        assert_eq!(resolve_from_dll(&mut f, BASE, b"present.dll", 0), NtStatus::DELAY_LOAD_FAILED);
        assert!(f.hook_calls.is_empty());
    }
}
