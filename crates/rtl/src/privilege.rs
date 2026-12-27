//! Privilege names and their LUIDs (D798), for `LookupPrivilegeValueA/W`.
//!
//! The values are the SDK's `SE_*_PRIVILEGE` constants (`winnt.h`'s
//! `SE_MIN_WELL_KNOWN_PRIVILEGE` 2 to `SE_MAX_WELL_KNOWN_PRIVILEGE` 36),
//! with the `SE_*_NAME` strings. That a local lookup answers these LUIDs
//! (the high part 0) is inferred from the SDK's constants, not observed.
//! `SeUnsolicitedInputPrivilege` (6, an old alias of the machine-account
//! privilege's number) is not a name Windows looks up (inferred).

/// (name, LUID low part), by LUID.
pub const PRIVILEGES: &[(&str, u32)] = &[
    ("SeCreateTokenPrivilege", 2),
    ("SeAssignPrimaryTokenPrivilege", 3),
    ("SeLockMemoryPrivilege", 4),
    ("SeIncreaseQuotaPrivilege", 5),
    ("SeMachineAccountPrivilege", 6),
    ("SeTcbPrivilege", 7),
    ("SeSecurityPrivilege", 8),
    ("SeTakeOwnershipPrivilege", 9),
    ("SeLoadDriverPrivilege", 10),
    ("SeSystemProfilePrivilege", 11),
    ("SeSystemtimePrivilege", 12),
    ("SeProfileSingleProcessPrivilege", 13),
    ("SeIncreaseBasePriorityPrivilege", 14),
    ("SeCreatePagefilePrivilege", 15),
    ("SeCreatePermanentPrivilege", 16),
    ("SeBackupPrivilege", 17),
    ("SeRestorePrivilege", 18),
    ("SeShutdownPrivilege", 19),
    ("SeDebugPrivilege", 20),
    ("SeAuditPrivilege", 21),
    ("SeSystemEnvironmentPrivilege", 22),
    ("SeChangeNotifyPrivilege", 23),
    ("SeRemoteShutdownPrivilege", 24),
    ("SeUndockPrivilege", 25),
    ("SeSyncAgentPrivilege", 26),
    ("SeEnableDelegationPrivilege", 27),
    ("SeManageVolumePrivilege", 28),
    ("SeImpersonatePrivilege", 29),
    ("SeCreateGlobalPrivilege", 30),
    ("SeTrustedCredManAccessPrivilege", 31),
    ("SeRelabelPrivilege", 32),
    ("SeIncreaseWorkingSetPrivilege", 33),
    ("SeTimeZonePrivilege", 34),
    ("SeCreateSymbolicLinkPrivilege", 35),
    ("SeDelegateSessionUserImpersonatePrivilege", 36),
];

/// What `LookupPrivilegeDisplayName` says of each of [`PRIVILEGES`], in their
/// order: the "User Right" of Learn's "Privilege Constants", without the full
/// stop (inferred: that page says these are the strings Windows shows).
const DISPLAY: [&str; PRIVILEGES.len()] = [
    "Create a token object",
    "Replace a process-level token",
    "Lock pages in memory",
    "Adjust memory quotas for a process",
    "Add workstations to domain",
    "Act as part of the operating system",
    "Manage auditing and security log",
    "Take ownership of files or other objects",
    "Load and unload device drivers",
    "Profile system performance",
    "Change the system time",
    "Profile single process",
    "Increase scheduling priority",
    "Create a pagefile",
    "Create permanent shared objects",
    "Back up files and directories",
    "Restore files and directories",
    "Shut down the system",
    "Debug programs",
    "Generate security audits",
    "Modify firmware environment values",
    "Bypass traverse checking",
    "Force shutdown from a remote system",
    "Remove computer from docking station",
    "Synchronize directory service data",
    "Enable computer and user accounts to be trusted for delegation",
    "Perform volume maintenance tasks",
    "Impersonate a client after authentication",
    "Create global objects",
    "Access Credential Manager as a trusted caller",
    "Modify an object label",
    "Increase a process working set",
    "Change the time zone",
    "Create symbolic links",
    "Impersonate other users",
];

/// The name of the privilege whose LUID is `low` and `high` (D1281).
pub fn name(low: u32, high: i32) -> Option<&'static str> {
    PRIVILEGES.iter().find(|&&(_, luid)| luid == low && high == 0).map(|&(name, _)| name)
}

/// The display name, in English, of the privilege named by `units`, which is
/// compared as [`lookup`] does (D1281).
pub fn display(units: impl Iterator<Item = u16> + Clone) -> Option<&'static str> {
    PRIVILEGES.iter().position(|(name, _)| same(name, units.clone())).map(|i| DISPLAY[i])
}

/// The LUID of the privilege named by `units` (UTF-16, no NUL), compared
/// without regard to ASCII case (inferred: Windows' lookup ignores case).
pub fn lookup(units: impl Iterator<Item = u16> + Clone) -> Option<u32> {
    PRIVILEGES.iter().find(|(name, _)| same(name, units.clone())).map(|&(_, luid)| luid)
}

fn same(name: &str, mut units: impl Iterator<Item = u16>) -> bool {
    let fold = |c: u16| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c };
    name.bytes().all(|b| units.next().map(fold) == Some(fold(u16::from(b)))) && units.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> impl Iterator<Item = u16> + Clone + '_ {
        s.encode_utf16()
    }

    #[test]
    fn names_map_to_their_luids() {
        assert_eq!(lookup(w("SeDebugPrivilege")), Some(20));
        assert_eq!(lookup(w("sedebugprivilege")), Some(20));
        assert_eq!(lookup(w("SeShutdownPrivilege")), Some(19));
        assert_eq!(lookup(w("SeLockMemoryPrivilege")), Some(4));
        assert_eq!(lookup(w("SeDelegateSessionUserImpersonatePrivilege")), Some(36));
        assert_eq!(lookup(w("SeDebugPrivilegeX")), None);
        assert_eq!(lookup(w("SeDebugPrivileg")), None);
        assert_eq!(lookup(w("SeUnsolicitedInputPrivilege")), None);
        assert_eq!(lookup(w("")), None);
        // The table is by LUID, one each from 2 to 36.
        assert!(PRIVILEGES.iter().enumerate().all(|(i, &(_, l))| l == i as u32 + 2));
        assert_eq!(PRIVILEGES.len(), 35);
    }

    #[test]
    fn names_and_display_names() {
        assert_eq!(name(20, 0), Some("SeDebugPrivilege"));
        assert_eq!(name(20, 1), None);
        assert_eq!((name(0, 0), name(1, 0), name(37, 0)), (None, None, None));
        let shown = |s: &str| display(s.encode_utf16());
        assert_eq!(shown("SeRemoteShutdownPrivilege"), Some("Force shutdown from a remote system"));
        assert_eq!(shown("sedebugprivilege"), Some("Debug programs"));
        assert_eq!(shown("SeDelegateSessionUserImpersonatePrivilege"), Some("Impersonate other users"));
        assert_eq!(shown("SeNoSuchPrivilege"), None);
    }
}
