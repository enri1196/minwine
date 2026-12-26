//! DPAPI (M11, D959 to D961): `CryptProtectData`, `CryptUnprotectData`,
//! `CryptProtectMemory` and `CryptUnprotectMemory` over `crates/dpapi`.
//!
//! - A user's master keys live where Windows keeps them (the user's call,
//!   2026-12-18, D959): `%APPDATA%\Microsoft\Protect\<SID>\<GUID>`, with
//!   the `Preferred` file beside them. `%APPDATA%` is the roaming AppData
//!   folder of the user's profile (the `AppData` User Shell Folders value,
//!   its `%USERPROFILE%` the ProfileList profile, else the profile's
//!   `AppData\Roaming`), the SID the token's user.
//! - The machine's (`CRYPTPROTECT_LOCAL_MACHINE`) live under
//!   `%WINDIR%\System32\Microsoft\Protect\S-1-5-18\`, wrapped under the
//!   `DPAPI_SYSTEM` secret, which minwine keeps in the prefix registry at
//!   `HKLM\SECURITY\Policy\Secrets\DPAPI_SYSTEM\CurrVal` (D961).
//! - The first key is made once per user and prefix: written under its
//!   own name, then published by renaming a temporary file to `Preferred`
//!   without replacing. A process that loses that race deletes its key and
//!   reads the winner's (D961).
//! - Randomness is bcrypt.dll's system RNG.

use dpapi::blob::{self, Seal};
use dpapi::masterkey::{self, MasterKey, SystemSecret};
use dpapi::memory::{self, Scope};
use dpapi::text::{self, Guid, SID_TEXT_UNITS};
use dpapi::{preferred, wipe};
use guest_common::sync::SpinLock;
use nt_types::Ptr;
use nt_types::abi::{CryptBlob, Plain};

use crate::handle::{HBcryptAlg, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, Handle, INVALID_HANDLE_VALUE, Owned, RegKey};
use crate::imports::{self as k, LocalBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, read_struct, set_last_error, start_of, start_of_mut};
use crate::{Bytes, Units, bytes, copy_in, fail, now, read_file};

const ERROR_SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_WRITE_FAULT: u32 = 29;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_FILE_EXISTS: u32 = 80;
const ERROR_ALREADY_EXISTS: u32 = 183;
const NTE_FAIL: u32 = 0x8009_0020;
const GENERIC_WRITE: u32 = 0x4000_0000;
const CREATE_NEW: u32 = 1;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const KEY_QUERY_VALUE: u32 = 0x1;
const KEY_SET_VALUE: u32 = 0x2;
const REG_OPTION_NON_VOLATILE: u32 = 0;
const REG_OPTION_VOLATILE: u32 = 1;
const REG_CREATED_NEW_KEY: u32 = 1;
const REG_BINARY: u32 = 3;
const RRF_RT_REG_SZ: u32 = 0x2;
const RRF_RT_REG_EXPAND_SZ: u32 = 0x4;
const RRF_NOEXPAND: u32 = 0x1000_0000;
/// The variable a User Shell Folders value starts with for a folder in
/// the profile.
const USERPROFILE_VAR: &str = "%USERPROFILE%";
const TOKEN_QUERY: u32 = 0x8;
const TOKEN_USER: u32 = 1;
const CURRENT_PROCESS: Handle = Handle::from_wide(u64::MAX);
const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 2;
const BACKSLASH: u16 = b'\\' as u16;
/// `CRYPTPROTECT_PROMPT_ON_UNPROTECT`, `_ON_PROTECT`, `_STRONG`, `_REQUIRE_STRONG`.
const PROMPT_FLAGS: u32 = 0x1 | 0x2 | 0x8 | 0x10;
/// The largest data or blob taken.
const MAX_DATA: usize = 1 << 30;
/// The longest description taken, in units.
const MAX_DESCRIPTION: usize = 1 << 16;
/// The longest registry string read, in units.
const MAX_REG_STRING: usize = 1024;
/// How long a process waits for another to finish writing a shared secret.
const SECRET_WAIT_TRIES: u32 = 500;
const SECRET_WAIT_MS: u32 = 10;
/// The largest SID a token gives.
const MAX_SID: usize = 8 + 4 * 15;

const USER_SHELL_FOLDERS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders";
const PROFILE_LIST: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList\\";
const DPAPI_SYSTEM: &str = "SECURITY\\Policy\\Secrets\\DPAPI_SYSTEM\\CurrVal";
/// The per-boot key of `CryptProtectMemory` (D961): a volatile key, gone
/// with the boot.
const BOOT_KEY_PARENT: &str = "SECURITY\\minwine";
const BOOT_KEY: &str = "SECURITY\\minwine\\CryptProtectMemory";

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 0x10, plain)]
    /// `CRYPTPROTECT_PROMPTSTRUCT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PromptStruct {
        pub cb_size: u32 = 0 | 0x0,
        pub prompt_flags: u32 = 4 | 0x4,
        pub hwnd_app: Ptr = 8 | 0x8,
        pub prompt: Ptr = 16 | 0xc,
    }
}

// ------------------------------------------------------------ helpers

fn oom<T>(v: Option<T>) -> Result<T, u32> {
    v.ok_or(ERROR_NOT_ENOUGH_MEMORY)
}

/// `N` random bytes.
fn random<const N: usize>() -> Result<[u8; N], u32> {
    let mut b = [0u8; N];
    let st = k::BCryptGenRandom(HBcryptAlg::NULL, start_of_mut(&mut b), N as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG);
    if st != 0 { Err(NTE_FAIL) } else { Ok(b) }
}

/// The UTF-16 units of the parts, one after another.
fn join(parts: &[&[u16]]) -> Result<Units, u32> {
    let mut v = Units::new_in(ProcessHeap::new());
    let n = parts.iter().map(|p| p.len()).sum::<usize>();
    v.try_reserve_exact(n + 1).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    for p in parts {
        v.extend_from_slice(p);
    }
    Ok(v)
}

/// ASCII text as UTF-16.
fn wide(s: &str) -> Result<Units, u32> {
    let mut v = Units::new_in(ProcessHeap::new());
    v.try_reserve_exact(s.len() + 1).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    v.extend(s.encode_utf16());
    Ok(v)
}

/// The parts as a NUL-terminated string.
fn z(parts: &[&[u16]]) -> Result<Units, u32> {
    let mut v = join(parts)?;
    v.push(0);
    Ok(v)
}

/// A registry string value, expanded.
fn reg_string(root: Handle, sub: &[u16], name: &str) -> Option<Units> {
    reg_value(root, sub, name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ)
}

/// A registry string value, read with `RegGetValueW`'s `flags`.
fn reg_value(root: Handle, sub: &[u16], name: &str, flags: u32) -> Option<Units> {
    let sub = z(&[sub]).ok()?;
    let name = z(&[&wide(name).ok()?]).ok()?;
    let mut buf = Units::new_in(ProcessHeap::new());
    buf.try_reserve_exact(MAX_REG_STRING).ok()?;
    buf.resize(MAX_REG_STRING, 0);
    let mut size = (2 * MAX_REG_STRING) as u32;
    let mut ty = 0u32;
    let r = k::RegGetValueW(
        root,
        start_of(&sub),
        start_of(&name),
        flags,
        GuestPtr::of(&mut ty),
        start_of_mut(&mut buf),
        GuestPtr::of(&mut size),
    );
    if r != 0 {
        return None;
    }
    let n = (size as usize / 2).min(MAX_REG_STRING);
    let len = buf[..n].iter().position(|&c| c == 0).unwrap_or(n);
    buf.truncate(len);
    (len > 0).then_some(buf)
}

/// Does `s` start with the ASCII text `prefix`, case ignored?
fn starts_with_ignore_case(s: &[u16], prefix: &str) -> bool {
    s.len() >= prefix.len()
        && s.iter().zip(prefix.bytes()).all(|(&a, b)| a < 0x80 && (a as u8).eq_ignore_ascii_case(&b))
}

/// The token user's SID: its bytes and length.
fn user_sid() -> Result<([u8; MAX_SID], usize), u32> {
    let mut token = Handle::NULL;
    if k::OpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, GuestPtr::of(&mut token)) == 0 {
        return Err(ptr::last_error());
    }
    let token = Owned(token);
    // `TOKEN_USER`: a `SID_AND_ATTRIBUTES` whose SID follows it.
    let mut info = [0u64; 16];
    let mut ret = 0u32;
    let (at, n) = (start_of_mut(&mut info).cast(), size_of_val(&info) as u32);
    let ok = k::GetTokenInformation(token.0, TOKEN_USER, at, n, GuestPtr::of(&mut ret));
    let e = ptr::last_error();
    drop(token);
    if ok == 0 {
        return Err(e);
    }
    // Its first field, `PSID Sid`.
    let sid = GuestPtr::of(&mut info).cast::<GuestPtr<u8>>().read();
    let mut head = [0u8; 8];
    GuestSlice::new(sid, 8).read_into(&mut head);
    let n = 8 + 4 * usize::from(head[1]);
    if n > MAX_SID {
        return Err(NTE_FAIL);
    }
    let mut out = [0u8; MAX_SID];
    GuestSlice::new(sid, n).read_into(&mut out[..n]);
    Ok((out, n))
}

/// Create `dir` and its missing parents.
fn make_dirs(dir: &[u16]) -> Result<(), u32> {
    for end in (3..=dir.len()).filter(|&i| i == dir.len() || dir[i] == BACKSLASH) {
        let p = z(&[&dir[..end]])?;
        if k::CreateDirectoryW(start_of(&p), 0) == 0 {
            let e = ptr::last_error();
            if e != ERROR_ALREADY_EXISTS && end == dir.len() {
                return Err(e);
            }
        }
    }
    Ok(())
}

/// Write a new file (failing if it exists) with `data`.
fn write_new(path: &Units, data: &[u8]) -> Result<(), u32> {
    let h = k::CreateFileW(start_of(path), GENERIC_WRITE, 0, 0, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, Handle::NULL);
    let file = Handle::from_wide(h);
    if file == INVALID_HANDLE_VALUE {
        return Err(ptr::last_error());
    }
    let file = Owned(file);
    let mut done = 0u32;
    let wrote = k::WriteFile(file.0, start_of(data), data.len() as u32, GuestPtr::of(&mut done), 0) != 0;
    let e = if !wrote {
        ptr::last_error()
    } else if done as usize != data.len() {
        ERROR_WRITE_FAULT
    } else if k::FlushFileBuffers(file.0) == 0 {
        ptr::last_error()
    } else {
        ERROR_SUCCESS
    };
    drop(file);
    if e != ERROR_SUCCESS {
        k::DeleteFileW(start_of(path));
        return Err(e);
    }
    Ok(())
}

fn not_found(e: u32) -> bool {
    e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND
}

// ------------------------------------------------------------ secrets

/// A secret shared by the prefix's processes, in the default value of the
/// HKLM key `path`: made by the process that creates the key, read by the
/// others, which wait for its value while it is being written (D961).
fn shared_secret<const N: usize>(
    path: &str,
    options: u32,
    make: impl FnOnce() -> Result<[u8; N], u32>,
) -> Result<[u8; N], u32> {
    let name = z(&[&wide(path)?])?;
    let mut key = Handle::NULL;
    let mut disposition = 0u32;
    let r = k::RegCreateKeyExW(
        HKEY_LOCAL_MACHINE,
        start_of(&name),
        0,
        GuestPtr::null(),
        options,
        KEY_QUERY_VALUE | KEY_SET_VALUE,
        0,
        GuestPtr::of(&mut key),
        GuestPtr::of(&mut disposition),
    );
    if r != 0 {
        return Err(r);
    }
    let key = RegKey(key);
    if disposition == REG_CREATED_NEW_KEY {
        make().and_then(|mut v| {
            let r = k::RegSetValueExW(key.0, GuestPtr::null(), 0, REG_BINARY, start_of(&v), N as u32);
            if r != 0 {
                wipe(&mut v);
                return Err(r);
            }
            Ok(v)
        })
    } else {
        let mut got = Err(NTE_FAIL);
        for _ in 0..SECRET_WAIT_TRIES {
            let mut v = [0u8; N];
            let mut cb = N as u32;
            let mut ty = 0u32;
            let (kind, data, size) = (GuestPtr::of(&mut ty), start_of_mut(&mut v), GuestPtr::of(&mut cb));
            let r = k::RegQueryValueExW(key.0, GuestPtr::null(), 0, kind, data, size);
            if r == 0 && ty == REG_BINARY && cb as usize == N {
                got = Ok(v);
                break;
            }
            k::Sleep(SECRET_WAIT_MS);
        }
        got
    }
}

/// `DPAPI_SYSTEM`, made once per prefix.
fn system_secret() -> Result<SystemSecret, u32> {
    let b = shared_secret::<{ masterkey::SYSTEM_SECRET_LEN }>(DPAPI_SYSTEM, REG_OPTION_NON_VOLATILE, || {
        Ok(SystemSecret { machine: random()?, user: random()? }.to_bytes())
    })?;
    SystemSecret::parse(&b).map_err(|e| e.win32())
}

// ------------------------------------------------------------ key stores

/// Where a set of master keys lives and how its keys are wrapped.
struct Store {
    /// The folder, without a trailing separator.
    dir: Units,
    prekey: [u8; 20],
    /// A user's: the SID text, for the backup record.
    sid: Option<([u16; SID_TEXT_UNITS], usize)>,
}

impl Drop for Store {
    fn drop(&mut self) {
        wipe(&mut self.prekey);
    }
}

/// The current user's store.
fn user_store() -> Result<Store, u32> {
    let (sid, n) = user_sid()?;
    let mut text = [0u16; SID_TEXT_UNITS];
    let len = text::sid_text(&sid[..n], &mut text).ok_or(NTE_FAIL)?;
    let sid_text = &text[..len];
    // The roaming AppData folder of the user's profile, as the LSA sees it
    // (D959): `%USERPROFILE%` in the User Shell Folders value is the
    // profile ProfileList names, not the calling process's variable.
    let key = join(&[&wide(PROFILE_LIST)?, sid_text])?;
    let profile = reg_string(HKEY_LOCAL_MACHINE, &key, "ProfileImagePath");
    let shell_folders = wide(USER_SHELL_FOLDERS)?;
    let raw =
        reg_value(HKEY_CURRENT_USER, &shell_folders, "AppData", RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND);
    let appdata = match (raw, profile) {
        (Some(r), Some(p)) if starts_with_ignore_case(&r, USERPROFILE_VAR) => join(&[&p, &r[USERPROFILE_VAR.len()..]])?,
        (Some(_), _) => reg_string(HKEY_CURRENT_USER, &shell_folders, "AppData").ok_or(ERROR_PATH_NOT_FOUND)?,
        (None, Some(p)) => join(&[&p, &wide("\\AppData\\Roaming")?])?,
        (None, None) => return Err(ERROR_PATH_NOT_FOUND),
    };
    let dir = join(&[&appdata, &wide("\\Microsoft\\Protect\\")?, sid_text])?;
    let prekey = masterkey::user_prekey(sid_text, &masterkey::empty_password_hash());
    Ok(Store { dir, prekey, sid: Some((text, len)) })
}

/// The machine's store.
fn machine_store() -> Result<Store, u32> {
    let mut sys = [0u16; 260];
    let n = k::GetSystemDirectoryW(start_of_mut(&mut sys), 260) as usize;
    if n == 0 || n >= sys.len() {
        return Err(ERROR_PATH_NOT_FOUND);
    }
    // One store for both widths, as in Windows, where a 64-bit service keeps
    // it: 32-bit code reaches the real System32 as Sysnative (D1128).
    let parent = sys[..n].iter().rposition(|&c| c == BACKSLASH).unwrap_or(0);
    let native = join(&[&sys[..parent], &wide("\\Sysnative")?])?;
    let system: &[u16] = if cfg!(target_pointer_width = "32") { &native } else { &sys[..n] };
    let dir = join(&[system, &wide("\\Microsoft\\Protect\\")?, &wide(masterkey::SYSTEM_SID)?])?;
    let secret = system_secret()?;
    Ok(Store { dir, prekey: secret.machine, sid: None })
}

impl Store {
    fn path(&self, name: &[u16]) -> Result<Units, u32> {
        z(&[&self.dir, &[BACKSLASH], name])
    }

    /// The master key `guid`; any failure is `NTE_BAD_KEY_STATE`
    /// (inferred, D960).
    fn load(&self, guid: &Guid) -> Result<MasterKey, u32> {
        let bad = dpapi::NTE_BAD_KEY_STATE;
        let b = read_file(start_of(&self.path(&guid.text())?)).map_err(|_| bad)?;
        let f = masterkey::parse_file(&b).map_err(|_| bad)?;
        if f.guid != *guid {
            return Err(bad);
        }
        let key = masterkey::unwrap(f.master, &self.prekey).map_err(|_| bad)?;
        Ok(MasterKey { guid: *guid, key })
    }

    /// The preferred master key, made if there is none yet.
    fn preferred(&self) -> Result<MasterKey, u32> {
        let name = wide("Preferred")?;
        for _ in 0..3 {
            match read_file(start_of(&self.path(&name)?)) {
                Ok(b) => {
                    let (guid, _expiry) = preferred::parse(&b).map_err(|_| dpapi::NTE_BAD_KEY_STATE)?;
                    // D961: one key, kept after its expiry.
                    return self.load(&guid);
                }
                Err(e) if not_found(e) => {
                    if let Some(mk) = self.create()? {
                        return Ok(mk);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Err(dpapi::NTE_BAD_KEY_STATE)
    }

    /// Make a key and publish it as `Preferred`; `None` when another
    /// process published one first.
    fn create(&self) -> Result<Option<MasterKey>, u32> {
        make_dirs(&self.dir)?;
        let mk = MasterKey { guid: Guid::random(random()?), key: random()? };
        let rec = masterkey::wrap(&mk.key, &self.prekey, &random()?, &random()?, masterkey::ROUNDS);
        let backup = match &self.sid {
            Some((t, n)) => {
                let mut pre = masterkey::backup_prekey(&t[..*n], &system_secret()?);
                let b = masterkey::wrap(&mk.key, &pre, &random()?, &random()?, masterkey::ROUNDS);
                wipe(&mut pre);
                Some(b)
            }
            None => None,
        };
        let flags = if self.sid.is_some() { masterkey::USER_FLAGS } else { masterkey::MACHINE_FLAGS };
        let mut file = oom(bytes(masterkey::file_len(backup.is_some())))?;
        masterkey::write_file(&mk.guid, flags, &rec, backup.as_ref(), &mut file);
        let key_path = self.path(&mk.guid.text())?;
        write_new(&key_path, &file)?;
        let now = now().ticks();
        let tmp = self.path(&join(&[&wide("Preferred.")?, &mk.guid.text(), &wide(".tmp")?])?)?;
        let target = self.path(&wide("Preferred")?)?;
        if let Err(e) = write_new(&tmp, &preferred::write(&mk.guid, now)) {
            k::DeleteFileW(start_of(&key_path));
            return Err(e);
        }
        if k::MoveFileExW(start_of(&tmp), start_of(&target), 0) == 0 {
            let e = ptr::last_error();
            k::DeleteFileW(start_of(&tmp));
            k::DeleteFileW(start_of(&key_path));
            return if e == ERROR_ALREADY_EXISTS || e == ERROR_FILE_EXISTS { Ok(None) } else { Err(e) };
        }
        Ok(Some(mk))
    }
}

// ------------------------------------------------------------ arguments

/// The bytes of a `DATA_BLOB` at `p` (NULL: none).
fn blob_in(p: GuestPtr<CryptBlob>) -> Result<Bytes, u32> {
    if p.is_null() {
        return oom(bytes(0));
    }
    let b = p.read();
    let n = b.cb_data as usize;
    if n > MAX_DATA {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    if n > 0 && b.pb_data == 0 {
        return Err(dpapi::ERROR_INVALID_PARAMETER);
    }
    oom(copy_in(GuestSlice::new(GuestPtr::new(nt_types::wide(b.pb_data)), n)))
}

/// A prompt struct must be the documented size; a prompt itself is not
/// supported (limit dpapi-prompt, D960).
fn check_prompt(p: GuestPtr<PromptStruct>) -> Result<(), u32> {
    if p.is_null() {
        return Ok(());
    }
    let s = read_struct(p).ok_or(dpapi::ERROR_INVALID_PARAMETER)?;
    if s.cb_size as usize != PromptStruct::SIZE {
        return Err(dpapi::ERROR_INVALID_PARAMETER);
    }
    if s.prompt_flags & PROMPT_FLAGS != 0 {
        return Err(ERROR_NOT_SUPPORTED);
    }
    Ok(())
}

/// A `LocalAlloc` block holding `b`, in a `DATA_BLOB` at `out`.
fn give(b: &[u8], out: GuestPtr<CryptBlob>) -> Result<(), u32> {
    let block = oom(LocalBlock::new(b.len().max(1) as u64))?;
    GuestSlice::new(GuestPtr::<u8>::new(block.addr()), b.len()).copy_from(b);
    out.write(CryptBlob { cb_data: b.len() as u32, pb_data: nt_types::narrow(block.into_raw()) });
    Ok(())
}

fn result(r: Result<(), u32>) -> i32 {
    match r {
        Ok(()) => {
            set_last_error(ERROR_SUCCESS);
            1
        }
        Err(e) => fail(e, 0),
    }
}

// ------------------------------------------------------------ exports

fn protect_data(
    data_in: GuestPtr<CryptBlob>,
    descr: GuestPtr<u16>,
    entropy: GuestPtr<CryptBlob>,
    prompt: GuestPtr<PromptStruct>,
    flags: u32,
    data_out: GuestPtr<CryptBlob>,
) -> Result<(), u32> {
    if data_in.is_null() || data_out.is_null() {
        return Err(dpapi::ERROR_INVALID_PARAMETER);
    }
    check_prompt(prompt)?;
    let mut data = blob_in(data_in)?;
    let mut entropy = blob_in(entropy)?;
    let description = if descr.is_null() {
        oom(Some(Units::new_in(ProcessHeap::new())))?
    } else {
        let s = ptr::wide_str(descr);
        if s.len() > MAX_DESCRIPTION {
            return Err(dpapi::ERROR_INVALID_PARAMETER);
        }
        let mut v = Units::new_in(ProcessHeap::new());
        v.try_reserve_exact(s.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        v.resize(s.len(), 0);
        s.read_into(&mut v);
        v
    };
    let store = if flags & blob::LOCAL_MACHINE != 0 { machine_store()? } else { user_store()? };
    let mk = store.preferred()?;
    let seal =
        Seal { master: &mk, flags, description: &description, entropy: &entropy, salt: random()?, hmac_key: random()? };
    let mut out = oom(bytes(blob::len(description.len(), data.len())))?;
    blob::protect(&seal, &data, &mut out);
    wipe(&mut data);
    wipe(&mut entropy);
    give(&out, data_out)
}

/// `BOOL CryptProtectData(DATA_BLOB *pDataIn, LPCWSTR szDataDescr, DATA_BLOB
/// *pOptionalEntropy, PVOID pvReserved, CRYPTPROTECT_PROMPTSTRUCT
/// *pPromptStruct, DWORD dwFlags, DATA_BLOB *pDataOut)` (D959, D960): a
/// blob under the user's (or with `CRYPTPROTECT_LOCAL_MACHINE` the
/// machine's) preferred master key, in a `LocalAlloc` block.
#[unsafe(no_mangle)]
pub extern "system" fn CryptProtectData(
    data_in: GuestPtr<CryptBlob>,
    descr: GuestPtr<u16>,
    entropy: GuestPtr<CryptBlob>,
    _reserved: Ptr,
    prompt: GuestPtr<PromptStruct>,
    flags: u32,
    data_out: GuestPtr<CryptBlob>,
) -> i32 {
    result(protect_data(data_in, descr, entropy, prompt, flags, data_out))
}

fn unprotect_data(
    data_in: GuestPtr<CryptBlob>,
    descr_out: GuestPtr<GuestPtr<u16>>,
    entropy: GuestPtr<CryptBlob>,
    prompt: GuestPtr<PromptStruct>,
    data_out: GuestPtr<CryptBlob>,
) -> Result<(), u32> {
    if data_in.is_null() || data_out.is_null() {
        return Err(dpapi::ERROR_INVALID_PARAMETER);
    }
    check_prompt(prompt)?;
    let input = blob_in(data_in)?;
    let mut entropy = blob_in(entropy)?;
    let b = blob::parse(&input).map_err(|e| e.win32())?;
    let store = if b.local_machine() { machine_store()? } else { user_store()? };
    let mk = store.load(&b.master_key)?;
    let mut plain = oom(bytes(b.data.len()))?;
    let n = blob::unprotect(&b, &mk.key, &entropy, &mut plain).map_err(|e| e.win32())?;
    wipe(&mut entropy);
    if !descr_out.is_null() {
        let Some(d) = LocalBlock::from_units(b.description_units()) else {
            wipe(&mut plain);
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        };
        descr_out.write(GuestPtr::new(d.into_raw()));
    }
    let r = give(&plain[..n], data_out);
    wipe(&mut plain);
    r
}

/// `BOOL CryptUnprotectData(DATA_BLOB *pDataIn, LPWSTR *ppszDataDescr,
/// DATA_BLOB *pOptionalEntropy, PVOID pvReserved, CRYPTPROTECT_PROMPTSTRUCT
/// *pPromptStruct, DWORD dwFlags, DATA_BLOB *pDataOut)` (D959, D960): the
/// data and the description, each in a `LocalAlloc` block. The blob says
/// whose key it is under; `CRYPTPROTECT_VERIFY_PROTECTION` never asks for
/// new protection, as minwine's keys do not roll (D961).
#[unsafe(no_mangle)]
pub extern "system" fn CryptUnprotectData(
    data_in: GuestPtr<CryptBlob>,
    descr_out: GuestPtr<GuestPtr<u16>>,
    entropy: GuestPtr<CryptBlob>,
    _reserved: Ptr,
    prompt: GuestPtr<PromptStruct>,
    _flags: u32,
    data_out: GuestPtr<CryptBlob>,
) -> i32 {
    result(unprotect_data(data_in, descr_out, entropy, prompt, data_out))
}

/// The process's key, random on first use.
static PROCESS_KEY: SpinLock<Option<[u8; 32]>> = SpinLock::new(None);
/// The boot's key, read once per process.
static BOOT_KEY_CACHE: SpinLock<Option<[u8; 32]>> = SpinLock::new(None);

fn process_key() -> Result<[u8; 32], u32> {
    let mut key = PROCESS_KEY.lock();
    if let Some(v) = *key {
        return Ok(v);
    }
    let v = random()?;
    *key = Some(v);
    Ok(v)
}

fn boot_key() -> Result<[u8; 32], u32> {
    let cached = *BOOT_KEY_CACHE.lock();
    if let Some(v) = cached {
        return Ok(v);
    }
    // The parent stays, so that the volatile key below it does not make it
    // volatile too.
    let parent = z(&[&wide(BOOT_KEY_PARENT)?])?;
    let mut key = Handle::NULL;
    let r = k::RegCreateKeyExW(
        HKEY_LOCAL_MACHINE,
        start_of(&parent),
        0,
        GuestPtr::null(),
        REG_OPTION_NON_VOLATILE,
        KEY_QUERY_VALUE,
        0,
        GuestPtr::of(&mut key),
        GuestPtr::null(),
    );
    if r != 0 {
        return Err(r);
    }
    drop(RegKey(key));
    let v = shared_secret::<32>(BOOT_KEY, REG_OPTION_VOLATILE, random::<32>)?;
    *BOOT_KEY_CACHE.lock() = Some(v);
    Ok(v)
}

fn crypt_memory(data: GuestPtr<u8>, cb: u32, flags: u32, encrypt: bool) -> Result<(), u32> {
    let scope = memory::check(cb, flags)?;
    if cb == 0 {
        return Ok(());
    }
    let mut key = match scope {
        Scope::Process => process_key()?,
        Scope::Boot => boot_key()?,
        Scope::Logon => {
            let (sid, n) = user_sid()?;
            memory::logon_key(&boot_key()?, &sid[..n])
        }
    };
    let mut buf = oom(copy_in(GuestSlice::new(data, cb as usize)))?;
    let r = memory::crypt(&key, &mut buf, encrypt).map_err(|e| e.win32());
    wipe(&mut key);
    if r.is_ok() {
        GuestSlice::new(data, buf.len()).copy_from(&buf);
    }
    wipe(&mut buf);
    r
}

/// `BOOL CryptProtectMemory(LPVOID pDataIn, DWORD cbDataIn, DWORD dwFlags)`
/// (D961): in place, AES-256 under the scope's key.
#[unsafe(no_mangle)]
pub extern "system" fn CryptProtectMemory(data: GuestPtr<u8>, cb: u32, flags: u32) -> i32 {
    result(crypt_memory(data, cb, flags, true))
}

/// `BOOL CryptUnprotectMemory(LPVOID pDataIn, DWORD cbDataIn, DWORD dwFlags)`
/// (D961).
#[unsafe(no_mangle)]
pub extern "system" fn CryptUnprotectMemory(data: GuestPtr<u8>, cb: u32, flags: u32) -> i32 {
    result(crypt_memory(data, cb, flags, false))
}
