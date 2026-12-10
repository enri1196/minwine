//! The host's running Steam client, as a game's `steam_api64.dll` finds it
//! (M11, D787 §3).
//!
//! `SteamAPI_Init` reads `HKCU\Software\Valve\Steam\ActiveProcess`: `pid`,
//! which must name a live process (`OpenProcess(PROCESS_QUERY_INFORMATION)`
//! and `GetExitCodeProcess` = `STILL_ACTIVE`), and `SteamClientDll64`, the
//! client DLL it loads. [`NtLayer::publish_steam_client`] gives the host's
//! Steam client a Windows process id and writes those values;
//! `NtOpenProcess` of that id gives a query-only process object over the
//! client's pidfd ([`open`]), whose exit status is `STATUS_PENDING` while
//! it runs. The 32-bit view's `HKLM\SOFTWARE\Valve\Steam` gets
//! `InstallPath`, the folder of our client DLL (D789).

use std::sync::Arc;

use nt_types::NtStatus;
use nt_types::file::access::SYNCHRONIZE;
use nt_types::registry::value_type;
use nt_types::sync::process as pr;
use registry::{HiveKind, ROOT, flags};

use crate::NtLayer;
use crate::process::ChildProcess;
use crate::registry::{HiveRef, wow64};

/// Where our `steamclient64.dll` is installed in the prefix (Steam's
/// default Windows folder; inferred, D787 §3).
pub const CLIENT_DIR: &str = r"C:\Program Files (x86)\Steam";
/// The client DLL's file name in [`CLIENT_DIR`]: the bridge (D787), or a
/// copy of the user's Valve-signed DLL (D790).
pub const CLIENT_DLL: &str = "steamclient64.dll";
/// The bridge's file name in [`CLIENT_DIR`] when [`CLIENT_DLL`] is Valve's
/// copy (D790): its own module name, beside Valve's.
pub const BRIDGE_DLL: &str = "minwine_steamclient64.dll";

/// `C:\Program Files (x86)\Steam\<name>`.
pub fn client_dir_path(name: &str) -> String {
    format!(r"{CLIENT_DIR}\{name}")
}

/// The rights a Steam client process object grants: queries and waits.
/// Every other right is `STATUS_ACCESS_DENIED` (inferred: the client is
/// not this program's to change, D787 §3).
pub const RIGHTS: u32 = pr::QUERY_INFORMATION | pr::QUERY_LIMITED_INFORMATION | SYNCHRONIZE;

/// The host's Steam client, as this process names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SteamClient {
    /// Its Windows process id.
    pub pid: u32,
    host_pid: i32,
    /// Its start time when found: a reused host pid is not the client.
    start_time: u64,
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn sz(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

impl NtLayer {
    /// Name the host's Steam client `host_pid` with a new Windows process
    /// id and write the `ActiveProcess` values (D787 §3): `pid`,
    /// `SteamClientDll64` and `SteamClientDll`, in a volatile key below
    /// persistent `Software\Valve\Steam`. Nothing of the user's account is
    /// written. Returns the id.
    pub fn publish_steam_client(&mut self, host_pid: i32) -> Result<u32, NtStatus> {
        let start_time = sys::process::start_time_of(host_pid).map_err(|_| NtStatus::INVALID_PARAMETER)?;
        let pid = u32::try_from(self.client_ids.allocate()?).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        self.steam_client = Some(SteamClient { pid, host_pid, start_time });
        self.registry.write(HiveRef::Store(HiveKind::User), |txn| {
            let mut key = ROOT;
            for name in ["Software", "Valve", "Steam"] {
                key = txn.create_key(key, &utf16(name), None, 0)?.0;
            }
            let active = txn.create_key(key, &utf16("ActiveProcess"), None, flags::VOLATILE)?.0;
            txn.set_value(active, &utf16("pid"), value_type::DWORD, &pid.to_le_bytes())?;
            let dll64 = client_dir_path(CLIENT_DLL);
            txn.set_value(active, &utf16("SteamClientDll64"), value_type::SZ, &sz(&dll64))?;
            let dll = format!(r"{CLIENT_DIR}\steamclient.dll");
            txn.set_value(active, &utf16("SteamClientDll"), value_type::SZ, &sz(&dll))
        })?;
        // The 32-bit view's Steam key, as Steam's (32-bit) Windows installer
        // leaves it: God of War Ragnarok's SteamStub opens it with
        // KEY_WOW64_32KEY after loading the client and ends the process
        // when it is missing (D789, observed under minwine; the value name
        // is inferred).
        self.registry.write(HiveRef::Store(HiveKind::Machine), |txn| {
            let mut key = ROOT;
            for name in ["SOFTWARE", wow64::NODE, "Valve", "Steam"] {
                key = txn.create_key(key, &utf16(name), None, 0)?.0;
            }
            txn.set_value(key, &utf16("InstallPath"), value_type::SZ, &sz(CLIENT_DIR))
        })?;
        Ok(pid)
    }

    /// The Steam client this process published, if any.
    pub fn steam_client(&self) -> Option<SteamClient> {
        self.steam_client
    }
}

/// `NtOpenProcess` of the Steam client's id: a process object over a
/// fresh pidfd, or `None` when `pid` is not the client's. Rights beyond
/// [`RIGHTS`] are `STATUS_ACCESS_DENIED`; a client that has ended (or whose
/// host pid now names another process) is `STATUS_INVALID_PARAMETER`, the
/// answer for an id that names nothing.
pub(crate) fn open(b: &mut NtLayer, pid: u64, access: u32) -> Result<Option<Arc<ChildProcess>>, NtStatus> {
    let Some(s) = b.steam_client.filter(|s| u64::from(s.pid) == pid) else { return Ok(None) };
    if access & !RIGHTS != 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let pidfd = sys::process::pidfd_open(s.host_pid).map_err(|_| NtStatus::INVALID_PARAMETER)?;
    if sys::process::start_time_of(s.host_pid).ok() != Some(s.start_time) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let p = Arc::new(ChildProcess::of_host_process(&b.engine, s.pid, s.host_pid, pidfd, s.start_time)?);
    // Watched like a family member's, so waits end when the client does.
    b.member_watches.push(p.clone());
    Ok(Some(p))
}
