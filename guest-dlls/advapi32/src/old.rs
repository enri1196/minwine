//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//! advapi32's registry functions of `api-ms-win-core-registry-l2` are built
//! on kernelbase's l1 ones, as Windows' are (D307).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn RtlDosPathNameToNtPathName_U_WithStatus(name: Ptr, nt: Ptr, file_part: Ptr, rel: Ptr) -> u32;
    fn RtlFreeUnicodeString(s: Ptr) -> ();
    fn NtReplaceKey(new_file: Ptr, key: SPtr, old_file: Ptr) -> u32;
    fn NtOpenProcessToken(process: SPtr, access: u32, token: Ptr) -> u32;
    fn NtQueryInformationToken(token: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtQuerySecurityObject(handle: SPtr, info: u32, sd: Ptr, length: u32, needed: Ptr) -> u32;
    fn NtSetSecurityObject(handle: SPtr, info: u32, sd: Ptr) -> u32;
    fn NtFsControlFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, code: u32, input: Ptr, input_len: u32, output: Ptr, output_len: u32) -> u32;
    fn NtRenameKey(key: SPtr, name: Ptr) -> u32;
    fn EtwRegisterTraceGuidsW(request: Ptr, context: Ptr, control: Ptr, count: u32, guids: Ptr, image: Ptr, resource: Ptr, out: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetComputerNameW(out: Ptr, size: Ptr) -> u32;
    fn RegOpenKeyExW(key: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegCreateKeyExW(key: SPtr, sub: Ptr, reserved: u32, class: Ptr, options: u32, sam: u32, sa: Ptr, out: Ptr, disposition: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn RegDeleteKeyExW(key: SPtr, sub: Ptr, sam: u32, reserved: u32) -> u32;
    fn RegDeleteKeyExA(key: SPtr, sub: Ptr, sam: u32, reserved: u32) -> u32;
    fn RegEnumKeyExW(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, class: Ptr, cch_class: Ptr, time: Ptr) -> u32;
    fn RegEnumKeyExA(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, class: Ptr, cch_class: Ptr, time: Ptr) -> u32;
    fn RegQueryValueExW(key: SPtr, name: Ptr, reserved: Ptr, ty: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegQueryValueExA(key: SPtr, name: Ptr, reserved: Ptr, ty: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegSetValueExW(key: SPtr, name: Ptr, reserved: u32, ty: u32, data: Ptr, size: u32) -> u32;
    fn RegSetValueExA(key: SPtr, name: Ptr, reserved: u32, ty: u32, data: Ptr, size: u32) -> u32;
    fn RegQueryInfoKeyW(key: SPtr, class: Ptr, cch_class: Ptr, reserved: Ptr, subkeys: Ptr, max_sub: Ptr, max_class: Ptr, values: Ptr, max_name: Ptr, max_data: Ptr, sd: Ptr, time: Ptr) -> u32;
    fn RegCopyTreeW(src: SPtr, sub: Ptr, dst: SPtr) -> u32;
    fn RegSaveKeyExW(key: SPtr, file: Ptr, sa: Ptr, flags: u32) -> u32;
    fn RegSaveKeyExA(key: SPtr, file: Ptr, sa: Ptr, flags: u32) -> u32;
    fn SetLastError(e: u32) -> ();
    fn RegDeleteValueW(key: SPtr, name: Ptr) -> u32;
    fn RegDeleteTreeW(key: SPtr, sub: Ptr) -> u32;
    fn ExpandEnvironmentStringsW(src: Ptr, dst: Ptr, size: u32) -> u32;
    fn OpenThread(access: u32, inherit: u32, id: u32) -> u64;
    fn GetCurrentThreadId() -> u32;
    fn QueueUserAPC(apc: Ptr, thread: SPtr, param: Ptr) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn WaitForSingleObject(h: SPtr, ms: u32) -> u32;
    fn Sleep(ms: u32) -> ();
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> u64;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn LocalAlloc(flags: u32, size: Ptr) -> u64;
    fn LocalFree(mem: Ptr) -> u64;
    fn GetEnvironmentVariableW(name: Ptr, out: Ptr, size: u32) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, w: Ptr, wn: i32, out: Ptr, n: i32, default: Ptr, used: Ptr) -> i32;
    fn RegGetKeySecurity(key: SPtr, info: u32, sd: Ptr, size: Ptr) -> u32;
    fn RegSetKeySecurity(key: SPtr, info: u32, sd: Ptr) -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> u64;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn CreateProcessW(app: Ptr, command: Ptr, process: Ptr, thread: Ptr, inherit: u32, flags: u32, env: Ptr, dir: Ptr, startup: Ptr, info: Ptr) -> u32;
    fn CreateProcessA(app: Ptr, command: Ptr, process: Ptr, thread: Ptr, inherit: u32, flags: u32, env: Ptr, dir: Ptr, startup: Ptr, info: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, size: u32, out: Ptr, file_part: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn GetSystemTimeAsFileTime(out: Ptr) -> ();
    fn GetSystemWindowsDirectoryW(out: Ptr, size: u32) -> u32;
    fn CreateDirectoryW(name: Ptr, sa: Ptr) -> u32;
    fn GetFileSizeEx(file: SPtr, size: Ptr) -> u32;
    fn SetFilePointerEx(file: SPtr, to: u64, now: Ptr, from: u32) -> u32;
    fn ReadFile(file: SPtr, buf: Ptr, size: u32, got: Ptr, overlapped: Ptr) -> u32;
    fn WriteFile(file: SPtr, buf: Ptr, size: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn FlushFileBuffers(file: SPtr) -> u32;
    fn MoveFileExW(from: Ptr, to: Ptr, flags: u32) -> u32;
    fn PulseEvent(event: SPtr) -> u32;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> u64;
    fn FindNextFileW(find: SPtr, data: Ptr) -> u32;
    fn FindClose(find: SPtr) -> u32;
    fn GetFileSecurityW(name: Ptr, info: u32, sd: Ptr, length: u32, needed: Ptr) -> u32;
    fn SetFileSecurityW(name: Ptr, info: u32, sd: Ptr) -> u32;
    fn AccessCheckAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, desired: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) -> u32;
    fn AccessCheckByTypeAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) -> u32;
    fn AccessCheckByTypeResultListAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) -> u32;
    fn AccessCheckByTypeResultListAndAuditAlarmByHandleW(subsystem: Ptr, id: Ptr, token: SPtr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) -> u32;
    fn ObjectOpenAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, token: SPtr, desired: u32, granted: u32, privileges: Ptr, creation: u32, allowed: u32, on_close: Ptr) -> u32;
    fn ObjectCloseAuditAlarmW(subsystem: Ptr, id: Ptr, on_close: u32) -> u32;
    fn ObjectDeleteAuditAlarmW(subsystem: Ptr, id: Ptr, on_close: u32) -> u32;
    fn ObjectPrivilegeAuditAlarmW(subsystem: Ptr, id: Ptr, token: SPtr, desired: u32, privileges: Ptr, allowed: u32) -> u32;
}

// D738 item 6: the random-number part of the CryptoAPI and RtlGenRandom
// take their bytes from bcryptprimitives (D737's `\Device\CNG` path).
guest_common::imports! { "minwine_bcryptprimitives", raw_bcryptprimitives;
    fn ProcessPrng(data: Ptr, len: Ptr) -> u32;
}

pub use crate::imports::{LocalBlock, ProcessHeap};

/// What the files not yet converted take from the converted ones, with plain
/// numbers (goes with the last of them).
pub mod store {
    use crate::engine::Secret;
    pub use crate::error::Win32;
    use crate::handle::HKey;
    use crate::imports::LocalBlock;
    use crate::ptr::{GuestPtr, GuestSlice};
    use crate::store::{self as new, Text};
    pub use crate::store::{
        Bytes, Pack, Part, REG_BINARY, REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ, Units, hashed, new_bytes, new_units,
    };

    pub const HKCU: HKey = HKey::CURRENT_USER;
    pub const HKLM: HKey = HKey::LOCAL_MACHINE;
    pub const NO_MEMORY: u32 = 8;

    pub fn fail(e: u32) -> u32 {
        crate::error::fail(Win32(e))
    }
    pub fn done(r: Result<(), u32>) -> u32 {
        crate::error::done(r.map_err(Win32))
    }
    pub fn copy_units(s: &[u16]) -> Result<Units, u32> {
        new::copy_units(s).map_err(|e| e.0)
    }
    pub fn units(p: u64, n: usize) -> Result<Units, u32> {
        chars(p, false, n)
    }
    pub fn chars(p: u64, ansi: bool, n: usize) -> Result<Units, u32> {
        Text::of(GuestPtr::<u8>::new(p), ansi).chars(n).map_err(|e| e.0)
    }
    pub fn secret_chars(p: u64, ansi: bool, n: usize) -> Result<Secret, u32> {
        Text::of(GuestPtr::<u8>::new(p), ansi).secret(n).map_err(|e| e.0)
    }
    pub fn text(p: u64, ansi: bool, max: usize, long: u32) -> Result<Option<Units>, u32> {
        Text::of(GuestPtr::<u8>::new(p), ansi).copy(max, Win32(long)).map_err(|e| e.0)
    }
    pub fn list(p: u64, ansi: bool, long: u32) -> Result<Option<Units>, u32> {
        Text::of(GuestPtr::<u8>::new(p), ansi).list(Win32(long)).map_err(|e| e.0)
    }
    pub fn bytes(p: u64, n: usize) -> Result<Bytes, u32> {
        new::bytes(GuestSlice::new(GuestPtr::new(p), n)).map_err(|e| e.0)
    }
    pub fn delete_tree(root: HKey, path: &[Part]) -> Result<(), u32> {
        new::delete_tree(root, path).map_err(|e| e.0)
    }
    pub fn answer(pack: &Pack, buf: u64, size: u32, needed: u64) -> Result<(), u32> {
        pack.answer(GuestPtr::new(buf), size, GuestPtr::new(needed)).map_err(|e| e.0)
    }
    pub fn give(pack: &Pack) -> Result<LocalBlock, u32> {
        pack.give().map_err(|e| e.0)
    }

    pub struct Key(new::Key);

    impl Key {
        pub fn open(root: HKey, path: &[Part], write: bool) -> Result<Key, u32> {
            new::Key::open(root, path, write).map(Key).map_err(|e| e.0)
        }
        pub fn create(root: HKey, path: &[Part]) -> Result<(Key, bool), u32> {
            new::Key::create(root, path).map(|(k, n)| (Key(k), n)).map_err(|e| e.0)
        }
        pub fn create_volatile(root: HKey, path: &[Part]) -> Result<Key, u32> {
            new::Key::create_volatile(root, path).map(Key).map_err(|e| e.0)
        }
        pub fn dword(&self, name: &str) -> Option<u32> {
            self.0.dword(name)
        }
        pub fn string(&self, name: &str) -> Option<Units> {
            self.0.string(name)
        }
        pub fn strings(&self, name: &str) -> Option<Units> {
            self.0.strings(name)
        }
        pub fn binary(&self, name: &str) -> Option<Bytes> {
            self.0.binary(name)
        }
        pub fn set(&self, name: &str, ty: u32, data: &[u8]) -> Result<(), u32> {
            self.0.set(name, ty, data).map_err(|e| e.0)
        }
        pub fn set_dword(&self, name: &str, v: u32) -> Result<(), u32> {
            self.0.set_dword(name, v).map_err(|e| e.0)
        }
        pub fn set_text(&self, name: &str, ty: u32, s: &[u16]) -> Result<(), u32> {
            self.0.set_text(name, ty, s).map_err(|e| e.0)
        }
        pub fn remove(&self, name: &str) -> Result<(), u32> {
            self.0.remove(name).map_err(|e| e.0)
        }
        pub fn child(&self, i: u32) -> Option<Units> {
            self.0.child(i).ok()
        }
    }
}

/// An ANSI argument in UTF-16, by its address.
pub struct Wide(crate::store::Wide);

impl Wide {
    pub fn from_ansi(s: u64) -> Option<Wide> {
        crate::store::Wide::from_ansi(crate::ptr::GuestPtr::new(s)).ok().map(Wide)
    }
    pub fn ptr(&self) -> u64 {
        self.0.ptr().addr()
    }
}

pub fn local(machine: u64) -> bool {
    let p = crate::ptr::GuestPtr::<u16>::new(machine);
    crate::store::this_computer(p.into()).unwrap_or(false)
}

pub mod security {
    pub use crate::trustee::current_user;

    pub fn read_sid(p: u64) -> Option<crate::descriptor::SidBytes> {
        crate::descriptor::sid(crate::ptr::GuestPtr::new(p))
    }
}

pub mod objsec {
    use crate::objsec as new;
    pub use crate::objsec::PARTS;
    use crate::ptr::GuestPtr;
    use crate::store::{Bytes, Part};

    pub struct Secured<'a> {
        pub key: &'a [Part<'a>],
        pub default: &'a str,
        pub mapping: &'a rtl::secdesc::Mapping,
    }

    impl Secured<'_> {
        fn typed(&self) -> new::Secured<'_> {
            new::Secured { key: self.key, default: self.default, mapping: self.mapping }
        }
        pub fn query(&self, info: u32) -> Result<Bytes, u32> {
            self.typed().query(info).map_err(|e| e.0)
        }
        pub fn change(&self, info: u32, sd: u64) -> Result<(), u32> {
            self.typed().change(info, GuestPtr::new(sd)).map_err(|e| e.0)
        }
    }
}
