//! The services in the registry. They are reached through [`Database`], which
//! holds the lock of the stores: a service is not made twice, a list has every
//! service that is there all the time, and a configuration is one that somebody
//! wrote.

use alloc::vec::Vec;

use rtl::scm::{self, Account};

use super::{
    CIRCULAR_DEPENDENCY, DUPLICATE_SERVICE_NAME, INVALID_SERVICE_ACCOUNT, SERVICE_DOES_NOT_EXIST,
    SERVICE_MARKED_FOR_DELETE, Service,
};
use crate::account::Names;
use crate::error::Win32;
use crate::exclusive::Exclusive;
use crate::handle::HKey;
use crate::imports::ProcessHeap;
use crate::store::{self, Key, Part, REG_MULTI_SZ, Units};

const SERVICES: &str = "SYSTEM\\CurrentControlSet\\Services";
const HKLM: HKey = HKey::LOCAL_MACHINE;

pub struct Config {
    pub ty: u32,
    pub start: u32,
    pub error: u32,
    pub tag: u32,
    pub path: Units,
    pub group: Units,
    /// Services, then groups with `+`, each with its NUL.
    pub dependencies: Units,
    pub account: Units,
    pub display: Units,
}

pub struct Entry {
    /// Its place among the keys.
    pub index: u32,
    pub name: Units,
    pub config: Config,
}

/// Run `f` with the path of the service `name`'s key, or of the key `below` it.
pub fn at<T>(name: &[u16], below: &str, f: impl FnOnce(&[Part]) -> T) -> T {
    f(&[Part::Text(SERVICES), Part::Text("\\"), Part::Units(name), Part::Text(below)])
}

fn key(name: &[u16], write: bool) -> Result<Key, Win32> {
    match at(name, "", |path| Key::open(HKLM, path, write)) {
        Err(Win32::FILE_NOT_FOUND | Win32::PATH_NOT_FOUND) => Err(SERVICE_DOES_NOT_EXIST),
        r => r,
    }
}

/// The error for a service whose handle is open: gone when another handle
/// deleted it.
fn gone(e: Win32) -> Win32 {
    if e == SERVICE_DOES_NOT_EXIST { SERVICE_MARKED_FOR_DELETE } else { e }
}

fn valid_type(k: &Key) -> Result<u32, Win32> {
    k.dword("Type")?.filter(|&t| t != 0 && t & !scm::TYPE_ALL == 0).ok_or(SERVICE_DOES_NOT_EXIST)
}

/// The service's type now: every handle sees a change of it at once (native run
/// 52144912557, D1421). It is one value, which needs no lock.
pub fn type_of(service: &Service) -> Result<u32, Win32> {
    match key(&service.name, false).and_then(|k| valid_type(&k)) {
        Err(SERVICE_DOES_NOT_EXIST) => Ok(service.ty),
        r => r,
    }
}

fn or_empty(s: Option<Units>) -> Units {
    s.unwrap_or_else(store::new_units)
}

fn dependencies(k: &Key) -> Result<Units, Win32> {
    let mut v = or_empty(k.strings("DependOnService")?);
    if let Some(groups) = k.strings("DependOnGroup")? {
        for g in scm::strings(&groups) {
            v.try_reserve(g.len() + 2).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            v.push(scm::GROUP);
            v.extend_from_slice(g);
            v.push(0);
        }
    }
    Ok(v)
}

/// The configuration under `k`; `ERROR_SERVICE_DOES_NOT_EXIST` for a key
/// that is no service's.
fn read(name: &[u16], k: &Key) -> Result<Config, Win32> {
    let ty = valid_type(k)?;
    let account = match k.string("ObjectName")? {
        Some(a) => a,
        None if scm::is_driver(ty) => store::new_units(),
        None => local_system()?,
    };
    Ok(Config {
        ty,
        start: k.dword("Start")?.unwrap_or(3),
        error: k.dword("ErrorControl")?.unwrap_or(1),
        tag: k.dword("Tag")?.unwrap_or(0),
        path: or_empty(k.string("ImagePath")?),
        group: or_empty(k.string("Group")?),
        dependencies: dependencies(k)?,
        account,
        display: match k.string("DisplayName")? {
            Some(d) if !d.is_empty() => d,
            _ => store::copy_units(name)?,
        },
    })
}

pub fn local_system() -> Result<Units, Win32> {
    store::copy_units(&b"LocalSystem".map(u16::from))
}

/// The services, locked: see [`Exclusive`] for what must not happen meanwhile.
pub struct Database(#[expect(dead_code, reason = "held until it drops")] Exclusive);

impl Database {
    pub fn lock() -> Result<Database, Win32> {
        Exclusive::lock().map(Database)
    }

    /// The configuration of the service `name`.
    pub fn config(&self, name: &[u16]) -> Result<Config, Win32> {
        read(name, &key(name, false)?)
    }

    /// The key of a service whose handle is open.
    pub fn held(&self, name: &[u16], write: bool) -> Result<Key, Win32> {
        let k = key(name, write).map_err(gone)?;
        if k.dword("Type")?.is_none() { Err(SERVICE_MARKED_FOR_DELETE) } else { Ok(k) }
    }

    /// The configuration of a service whose handle is open, and its key.
    pub fn held_config(&self, name: &[u16], write: bool) -> Result<(Config, Key), Win32> {
        let k = self.held(name, write)?;
        Ok((read(name, &k).map_err(gone)?, k))
    }

    /// The key for a new service, and whether it was made. A key may be there
    /// without being a service's: a driver's parameters, say. It keeps what it
    /// has.
    pub fn create(&self, name: &[u16]) -> Result<(Key, bool), Win32> {
        at(name, "", |path| Key::create(HKLM, path))
    }

    pub fn delete(&self, name: &[u16]) -> Result<(), Win32> {
        at(name, "", |path| store::delete_tree(HKLM, path))
    }

    /// Every service, in the registry's order.
    pub fn all(&self) -> Result<Vec<Entry, ProcessHeap>, Win32> {
        let mut v = Vec::new_in(ProcessHeap::new());
        let root = match Key::open(HKLM, &[Part::Text(SERVICES)], false) {
            Ok(k) => k,
            Err(Win32::FILE_NOT_FOUND | Win32::PATH_NOT_FOUND) => return Ok(v),
            Err(e) => return Err(e),
        };
        for index in 0.. {
            let name = match root.child(index) {
                Ok(name) => name,
                Err(Win32::NO_MORE_ITEMS) => break,
                Err(e) => return Err(e),
            };
            let config = match self.config(&name) {
                Ok(c) => c,
                Err(Win32::NOT_ENOUGH_MEMORY) => return Err(Win32::NOT_ENOUGH_MEMORY),
                Err(_) => continue,
            };
            v.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            v.push(Entry { index, name, config });
        }
        Ok(v)
    }
}

/// Does a service with `dependencies` name `target` itself? A dependency on
/// `target`'s group makes neither a dependent service nor a circle (native run
/// 52106714478, D1417).
fn depends(dependencies: &[u16], target: &[u16]) -> bool {
    scm::strings(dependencies).any(|d| scm::same(d, target))
}

/// The places in `all` of the services that depend on `target`, those that
/// start last first (Learn: the reverse of the start order).
pub fn dependents(all: &[Entry], target: &[u16]) -> Result<Vec<usize, ProcessHeap>, Win32> {
    let mut walk = Walk { seen: Vec::new_in(ProcessHeap::new()), order: Vec::new_in(ProcessHeap::new()) };
    walk.from(all, target, CHAIN)?;
    Ok(walk.order)
}

/// Each service is looked at once: a program may have written a circle into
/// the registry.
struct Walk {
    seen: Vec<usize, ProcessHeap>,
    order: Vec<usize, ProcessHeap>,
}

impl Walk {
    fn from(&mut self, all: &[Entry], target: &[u16], depth: u32) -> Result<(), Win32> {
        for (i, e) in all.iter().enumerate() {
            if depth == 0 || self.seen.contains(&i) || !depends(&e.config.dependencies, target) {
                continue;
            }
            self.seen.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            self.seen.push(i);
            self.from(all, &e.name, depth - 1)?;
            self.order.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            self.order.push(i);
        }
        Ok(())
    }
}

/// The longest chain of dependencies followed.
const CHAIN: u32 = 64;

/// `ERROR_CIRCULAR_DEPENDENCY` when a service `name` with `dependencies`
/// would depend on itself.
pub fn no_circle(all: &[Entry], name: &[u16], dependencies: &[u16]) -> Result<(), Win32> {
    let after = dependents(all, name)?;
    let circle = |d: &[u16]| scm::same(d, name) || after.iter().any(|&i| scm::same(&all[i].name, d));
    if scm::strings(dependencies).any(circle) { Err(CIRCULAR_DEPENDENCY) } else { Ok(()) }
}

/// `ERROR_DUPLICATE_SERVICE_NAME` when another service has `display` as its
/// name (Learn). Learn says so of another's display name too, but Windows makes
/// two services with one (native run 52106714478, D1417).
pub fn unique(all: &[Entry], name: &[u16], display: &[u16]) -> Result<(), Win32> {
    let taken = all.iter().any(|e| !scm::same(&e.name, name) && scm::same(&e.name, display));
    if taken { Err(DUPLICATE_SERVICE_NAME) } else { Ok(()) }
}

/// Does the account a service is to run in exist? `.\name` is a user of
/// this computer (Learn). `names` were read before the database was locked.
pub fn check_account(ty: u32, name: &[u16], names: &Names) -> Result<(), Win32> {
    let own = b".\\".map(u16::from);
    let known = || names.find(name.strip_prefix(&own).unwrap_or(name)).is_some();
    if scm::is_driver(ty) || scm::account(name) != Account::Other || known() {
        Ok(())
    } else {
        Err(INVALID_SERVICE_ACCOUNT)
    }
}

/// Store `list` as `DependOnService` and `DependOnGroup`.
pub fn write_dependencies(k: &Key, list: &[u16]) -> Result<(), Win32> {
    for (value, groups) in [("DependOnService", false), ("DependOnGroup", true)] {
        let mut v = store::new_units();
        v.try_reserve(list.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        // A `+` without a group's name is taken and names none.
        let names = scm::strings(list).filter(|s| s.starts_with(&[scm::GROUP]) == groups);
        for s in names.map(|s| if groups { &s[1..] } else { s }).filter(|s| !s.is_empty()) {
            v.extend_from_slice(s);
            v.push(0);
        }
        if v.is_empty() {
            k.remove(value)?;
        } else {
            k.set_text(value, REG_MULTI_SZ, &v)?;
        }
    }
    Ok(())
}

/// A string value, deleted when it is empty.
pub fn write_text(k: &Key, name: &str, ty: u32, s: &[u16]) -> Result<(), Win32> {
    if s.is_empty() { k.remove(name) } else { k.set_text(name, ty, s) }
}
