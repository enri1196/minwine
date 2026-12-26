//! The rules of the service control manager's database (M11, D1308): what
//! `CreateService` and `ChangeServiceConfig` take, which access a control
//! needs, and the values under a service's key that hold more than a number
//! or a string. Learn's "Service Security and Access Rights",
//! `CreateServiceW`, `ChangeServiceConfigW` and `ControlServiceExW` state
//! the rules; those marked inferred are not in them.

use crate::case::upcase;
use crate::secdesc::Mapping;

pub const ERROR_INVALID_DATA: u32 = 13;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_INVALID_NAME: u32 = 123;
pub const ERROR_INVALID_SERVICE_CONTROL: u32 = 1052;
pub const ERROR_SERVICE_NOT_ACTIVE: u32 = 1062;

/// `SERVICE_NO_CHANGE`.
pub const NO_CHANGE: u32 = u32::MAX;
/// Learn: names and display names are at most 256 characters.
pub const MAX_NAME: usize = 256;

pub const KERNEL_DRIVER: u32 = 0x1;
pub const FILE_SYSTEM_DRIVER: u32 = 0x2;
pub const ADAPTER: u32 = 0x4;
pub const RECOGNIZER_DRIVER: u32 = 0x8;
/// `SERVICE_DRIVER`: every driver type.
pub const DRIVER: u32 = 0xB;
pub const WIN32: u32 = 0x30;
/// `SERVICE_USER_SERVICE`, `SERVICE_USERSERVICE_INSTANCE`.
const USER_SERVICE: u32 = 0x40;
const USER_INSTANCE: u32 = 0x80;
pub const INTERACTIVE: u32 = 0x100;
/// `SERVICE_PKG_SERVICE`: a packaged application's, which only the system's
/// deployment makes (inferred: `CreateService`'s page does not list it).
const PKG_SERVICE: u32 = 0x200;
/// `SERVICE_TYPE_ALL` (`winnt.h`).
pub const TYPE_ALL: u32 = DRIVER | ADAPTER | WIN32 | USER_SERVICE | USER_INSTANCE | INTERACTIVE | PKG_SERVICE;

pub const DISABLED: u32 = 4;

/// `SC_MANAGER_*` and `SERVICE_*` access rights (Learn).
pub const MANAGER_CONNECT: u32 = 0x1;
pub const MANAGER_CREATE: u32 = 0x2;
pub const MANAGER_ENUMERATE: u32 = 0x4;
pub const MANAGER_LOCK: u32 = 0x8;
pub const MANAGER_QUERY_LOCK: u32 = 0x10;
pub const QUERY_CONFIG: u32 = 0x1;
pub const CHANGE_CONFIG: u32 = 0x2;
pub const QUERY_STATUS: u32 = 0x4;
pub const ENUMERATE_DEPENDENTS: u32 = 0x8;
pub const START: u32 = 0x10;
pub const STOP: u32 = 0x20;
pub const PAUSE_CONTINUE: u32 = 0x40;
pub const INTERROGATE: u32 = 0x80;
pub const USER_DEFINED: u32 = 0x100;
pub const DELETE: u32 = 0x1_0000;

/// The generic rights of the manager and of a service (Learn).
pub const MANAGER_MAPPING: Mapping = Mapping { read: 0x2_0014, write: 0x2_0022, execute: 0x2_0009, all: 0xF_003F };
pub const SERVICE_MAPPING: Mapping = Mapping { read: 0x2_008D, write: 0x2_0002, execute: 0x2_0170, all: 0xF_01FF };

/// `MAXIMUM_ALLOWED`.
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;

/// The access a handle opened for `desired` has. Every right asked for is
/// granted: the user is the prefix's administrator.
pub fn granted(desired: u32, m: &Mapping) -> u32 {
    let mapped = crate::secdesc::map_generic(desired, m);
    if desired & MAXIMUM_ALLOWED != 0 { mapped & !MAXIMUM_ALLOWED | m.all } else { mapped }
}

/// Is `name` a service name (Learn: up to 256 characters, no slashes)? An
/// empty one is not (inferred).
pub fn valid_name(name: &[u16]) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME && !name.iter().any(|&u| u == b'/' as u16 || u == b'\\' as u16)
}

/// Case ignored (Learn: comparisons of both names are).
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| upcase(x) == upcase(y))
}

fn is(a: &[u16], s: &str) -> bool {
    a.len() == s.len() && a.iter().zip(s.bytes()).all(|(&x, y)| upcase(x) == u16::from(y.to_ascii_uppercase()))
}

pub fn is_driver(ty: u32) -> bool {
    ty & (DRIVER | ADAPTER) != 0
}

/// A service's type, start type and error control as `CreateService` and
/// `ChangeServiceConfig` take them together (Learn): boot and system start
/// are for drivers, an interactive service runs as LocalSystem.
pub fn valid_config(ty: u32, start: u32, error: u32, local_system: bool) -> bool {
    let kind = ty & !INTERACTIVE;
    let kind_ok = matches!(kind, KERNEL_DRIVER | FILE_SYSTEM_DRIVER | ADAPTER | RECOGNIZER_DRIVER)
        || matches!(kind & !(USER_SERVICE | USER_INSTANCE), 0x10 | 0x20);
    kind_ok
        && (ty & INTERACTIVE == 0 || (!is_driver(ty) && local_system))
        && start <= DISABLED
        && (start > 1 || is_driver(ty))
        && error <= 3
}

/// The accounts a service runs in that every system has (Learn).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Account {
    LocalSystem,
    /// LocalService, NetworkService and `NT SERVICE\` accounts.
    BuiltIn,
    /// Any other, which must exist.
    Other,
}

pub fn account(name: &[u16]) -> Account {
    if name.is_empty() || ["LocalSystem", ".\\LocalSystem", "NT AUTHORITY\\SYSTEM"].iter().any(|s| is(name, s)) {
        return Account::LocalSystem;
    }
    let virt = "NT SERVICE\\";
    let services = ["LocalService", "Local Service", "NetworkService", "Network Service"];
    let authority = "NT AUTHORITY\\";
    let after = |p: &str| (name.len() > p.len() && is(&name[..p.len()], p)).then(|| &name[p.len()..]);
    if after(virt).is_some() || after(authority).is_some_and(|n| services.iter().any(|s| is(n, s))) {
        return Account::BuiltIn;
    }
    Account::Other
}

/// The strings of a list in which each ends with a NUL.
pub fn strings(list: &[u16]) -> impl Iterator<Item = &[u16]> {
    list.split(|&u| u == 0).filter(|s| !s.is_empty())
}

/// `SC_GROUP_IDENTIFIER`: a dependency on a group starts with it.
pub const GROUP: u16 = b'+' as u16;

/// `ERROR_INVALID_PARAMETER` when a dependency is neither a service's name
/// nor `+` and a group's (inferred).
pub fn check_dependencies(list: &[u16]) -> Result<(), u32> {
    let ok = strings(list).all(|s| match s.strip_prefix(&[GROUP]) {
        Some(group) => !group.is_empty(),
        None => valid_name(s),
    });
    if ok { Ok(()) } else { Err(ERROR_INVALID_PARAMETER) }
}

/// The right a control code needs (Learn), or the error of a code that no
/// program may send: `ERROR_INVALID_PARAMETER` for one that is undefined,
/// and for the notifications only the manager sends (inferred).
pub fn control_access(control: u32) -> Result<u32, u32> {
    match control {
        1 => Ok(STOP),
        4 => Ok(INTERROGATE),
        2 | 3 | 6..=10 => Ok(PAUSE_CONTINUE),
        128..=255 => Ok(USER_DEFINED),
        _ => Err(ERROR_INVALID_PARAMETER),
    }
}

/// Is `reason` a `SERVICE_STOP_REASON_*` combination: one general code
/// (unplanned, custom, planned), a major and a minor reason (Learn)?
pub fn valid_stop_reason(reason: u32) -> bool {
    matches!(reason >> 28, 1 | 2 | 4) && reason & 0x0F00_0000 == 0 && reason & 0xFF_0000 != 0 && reason & 0xFFFF != 0
}

/// Is `s` a `SERVICE_STATUS` a service may report (`SetServiceStatus`:
/// `ERROR_INVALID_DATA`)? The type may name a shared process or be
/// interactive; the state is one of the seven; the controls accepted are the
/// defined ones.
pub fn valid_status(ty: u32, state: u32, accepted: u32) -> bool {
    let kind = ty & !INTERACTIVE;
    kind != 0 && kind & !(TYPE_ALL & !INTERACTIVE) == 0 && (1..=7).contains(&state) && accepted & !0x0F7F == 0
}

/// The tag a service gets in its group: one more than the largest there
/// (Learn asks for one unique in the group).
pub fn next_tag(tags: impl Iterator<Item = u32>) -> u32 {
    tags.filter(|&t| t != u32::MAX).max().unwrap_or(0) + 1
}

/// The most failure actions kept and read.
pub const MAX_ACTIONS: usize = 64;
/// Bytes before the actions of the `FailureActions` value.
pub const ACTIONS_HEADER: usize = 20;

/// `FailureActions` in the registry: the reset period, two words that say
/// whether there is a reboot message and a command, the number of actions
/// and the offset of the first (20), then each action's type and delay.
/// Known from what registry editors show; Learn names only the value.
pub fn failure_header(reset: u32, message: bool, command: bool, count: u32) -> [u8; ACTIONS_HEADER] {
    let mut b = [0; ACTIONS_HEADER];
    let words = [reset, message.into(), command.into(), count, ACTIONS_HEADER as u32];
    for (b, w) in b.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *b = w.to_le_bytes();
    }
    b
}

/// The reset period and the actions' bytes (`SC_ACTION`s) of a
/// `FailureActions` value; `None` for one that is damaged.
pub fn failure_actions(b: &[u8]) -> Option<(u32, &[u8])> {
    let word = |i: usize| b.get(4 * i..4 * i + 4).and_then(|w| w.try_into().ok()).map(u32::from_le_bytes);
    let (reset, count, at) = (word(0)?, word(3)? as usize, word(4)? as usize);
    if count > MAX_ACTIONS || at < ACTIONS_HEADER {
        return None;
    }
    Some((reset, b.get(at..at.checked_add(8 * count)?)?))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn names() {
        assert!(valid_name(&u("Spooler")));
        assert!(valid_name(&u(&"x".repeat(256))));
        for bad in ["", "a/b", "a\\b", &"x".repeat(257)] {
            assert!(!valid_name(&u(bad)), "{bad}");
        }
        assert!(same(&u("SpOOler"), &u("sPooler")) && !same(&u("a"), &u("ab")));
    }

    #[test]
    fn types_and_starts() {
        assert_eq!(TYPE_ALL, 0x3FF);
        assert!(valid_config(0x10, 3, 1, true) && valid_config(0x20, 2, 0, false));
        assert!(valid_config(1, 0, 3, false) && valid_config(2, 1, 1, false));
        assert!(valid_config(0x110, 3, 1, true), "interactive as LocalSystem");
        for (ty, start, error) in [
            (0x110, 3, 1), // interactive in another account
            (0x10, 0, 1),  // boot start is a driver's
            (0x10, 1, 1),
            (0x10, 5, 1),
            (0x10, 3, 4),
            (0, 3, 1),
            (0x30, 3, 1), // one of the two
            (0x11, 3, 1),
            (0x101, 3, 1),
            (0x200, 3, 1),
            (NO_CHANGE, 3, 1),
        ] {
            assert!(!valid_config(ty, start, error, false), "{ty:#x} {start} {error}");
        }
    }

    #[test]
    fn accounts() {
        assert_eq!(account(&u("")), Account::LocalSystem);
        assert_eq!(account(&u("localsystem")), Account::LocalSystem);
        assert_eq!(account(&u("NT AUTHORITY\\LocalService")), Account::BuiltIn);
        assert_eq!(account(&u("nt service\\Mine")), Account::BuiltIn);
        assert_eq!(account(&u("NT SERVICE\\")), Account::Other);
        assert_eq!(account(&u(".\\someone")), Account::Other);
    }

    #[test]
    fn dependencies() {
        let l = u("One\0+Group\0Two\0");
        assert_eq!(strings(&l).count(), 3);
        assert_eq!(check_dependencies(&l), Ok(()));
        assert_eq!(check_dependencies(&u("a/b\0")), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(check_dependencies(&u("+\0")), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(check_dependencies(&[]), Ok(()));
    }

    #[test]
    fn rights() {
        assert_eq!(granted(0x8000_0000, &SERVICE_MAPPING), 0x2_008D);
        assert_eq!(granted(0x1000_0000, &MANAGER_MAPPING), 0xF_003F);
        assert_eq!(granted(MAXIMUM_ALLOWED, &SERVICE_MAPPING), 0xF_01FF);
        assert_eq!(granted(0, &SERVICE_MAPPING), 0);
        assert_eq!(control_access(1), Ok(STOP));
        assert_eq!(control_access(200), Ok(USER_DEFINED));
        for c in [0, 5, 11, 127, 256] {
            assert_eq!(control_access(c), Err(ERROR_INVALID_PARAMETER));
        }
    }

    #[test]
    fn statuses() {
        assert!(valid_status(0x10, 4, 1) && valid_status(0x120, 1, 0) && valid_status(0x210, 4, 1));
        assert!(!valid_status(0, 4, 1) && !valid_status(0x10, 0, 0) && !valid_status(0x10, 8, 0));
        assert!(!valid_status(0x1000, 4, 0) && !valid_status(0x10, 4, 0x8000_0000));
    }

    #[test]
    fn stop_reasons() {
        assert!(valid_stop_reason(0x4005_0002) && valid_stop_reason(0x1001_0001) && valid_stop_reason(0x2040_0100));
        for r in [0, 0x5005_0002, 0x0005_0002, 0x4000_0002, 0x4005_0000, 0x8005_0002, u32::MAX] {
            assert!(!valid_stop_reason(r), "{r:#x}");
        }
    }

    #[test]
    fn tags() {
        assert_eq!(next_tag([].into_iter()), 1);
        assert_eq!(next_tag([4, 2, u32::MAX].into_iter()), 5);
    }

    #[test]
    fn failure_actions_are_bounded() {
        let mut v = failure_header(86400, false, true, 2).to_vec();
        v.extend([1u32, 60000, 0, 0].iter().flat_map(|w| w.to_le_bytes()));
        let (reset, actions) = failure_actions(&v).unwrap();
        assert_eq!((reset, actions.len()), (86400, 16));
        assert!(failure_actions(&v[..30]).is_none(), "cut short");
        assert!(failure_actions(&[]).is_none());
        let mut many = v.clone();
        many[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(failure_actions(&many).is_none());
        let mut far = v;
        far[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(failure_actions(&far).is_none());
    }
}
