//! The games the class was told of (D1209): a key for each under
//! `Software\Microsoft\Windows\CurrentVersion\GameUX`, of the machine for
//! `GIS_ALL_USERS` and of the user for `GIS_CURRENT_USER`, named by the
//! game's instance ID, with the path of the file that holds its game
//! definition and its installation folder.

use alloc::vec::Vec;

use guest_common::ptr::{GuestPtr, addr_of, wcslen};
use nt_types::abi::Guid;

use crate::imports::{self as k, ProcessHeap};
use crate::{E_FAIL, E_OUTOFMEMORY, S_OK, from_win32};

pub const GIS_CURRENT_USER: u32 = 2;
pub const GIS_ALL_USERS: u32 = 3;

const HKEY_CURRENT_USER: u64 = 0xFFFF_FFFF_8000_0001;
const HKEY_LOCAL_MACHINE: u64 = 0xFFFF_FFFF_8000_0002;
/// `KEY_READ | KEY_WOW64_64KEY`: one list for programs of either width.
const READ: u32 = 0x2_0119;
/// `KEY_ALL_ACCESS | KEY_WOW64_64KEY`.
const ALL: u32 = 0xF_013F;
const KEY_WOW64_64KEY: u32 = 0x100;
const REG_SZ: u32 = 1;
const RRF_RT_REG_SZ: u32 = 2;
const FILE_NOT_FOUND: u32 = 2;
const MORE_DATA: u32 = 234;
/// A GUID in braces, with its NUL.
const GUID_UNITS: usize = 39;

type Text = Vec<u16, ProcessHeap>;

/// `s` in UTF-16 with a NUL.
pub const fn w<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    assert!(b.len() + 1 == N);
    let mut o = [0u16; N];
    let mut i = 0;
    while i < b.len() {
        o[i] = b[i] as u16;
        i += 1;
    }
    o
}

static GAMES: [u16; 55] = w(r"Software\Microsoft\Windows\CurrentVersion\GameUX\Games");
static GDF_PATH: [u16; 20] = w("ConfigGDFBinaryPath");
static APP_PATH: [u16; 22] = w("ConfigApplicationPath");

/// An open registry key.
struct Key(u64);

impl Drop for Key {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

fn root(scope: u32) -> u64 {
    if scope == GIS_ALL_USERS { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }
}

fn open(scope: u32, access: u32) -> Option<Key> {
    let mut h = 0u64;
    let r = k::RegOpenKeyExW(root(scope), GAMES.as_ptr() as u64, 0, access, addr_of(&mut h));
    (r == 0).then_some(Key(h))
}

/// A game: the scope it is registered in, its key's name and its instance.
pub struct Game {
    scope: u32,
    name: [u16; GUID_UNITS],
    pub instance: Guid,
}

fn same(a: u64, b: u64) -> bool {
    /// `CSTR_EQUAL`.
    const EQUAL: i32 = 2;
    k::CompareStringOrdinal(a, -1, b, -1, 1) == EQUAL
}

/// String value `name` of `key`'s subkey `sub`, with its NUL.
fn value(key: &Key, sub: &[u16], name: &[u16]) -> Option<Text> {
    let mut bytes = 0u32;
    let read = |data: u64, bytes: &mut u32| {
        k::RegGetValueW(key.0, sub.as_ptr() as u64, name.as_ptr() as u64, RRF_RT_REG_SZ, 0, data, addr_of(bytes))
    };
    if !matches!(read(0, &mut bytes), 0 | MORE_DATA) {
        return None;
    }
    let mut t: Text = Vec::new_in(ProcessHeap::new());
    let units = bytes as usize / 2 + 1;
    t.try_reserve_exact(units).ok()?;
    t.resize(units, 0);
    bytes = (units * 2) as u32;
    (read(t.as_mut_ptr() as u64, &mut bytes) == 0).then_some(t)
}

/// The first game registered for which `wanted` says yes, given its GDF's
/// path and its folder.
fn find(mut wanted: impl FnMut(&Game, u64, u64) -> bool) -> Option<Game> {
    for scope in [GIS_CURRENT_USER, GIS_ALL_USERS] {
        let Some(key) = open(scope, READ) else { continue };
        for i in 0.. {
            let mut name = [0u16; GUID_UNITS];
            let mut cch = GUID_UNITS as u32;
            let r = k::RegEnumKeyExW(key.0, i, name.as_mut_ptr() as u64, addr_of(&mut cch), 0, 0, 0, 0);
            if r == MORE_DATA {
                continue;
            }
            if r != 0 {
                break;
            }
            let mut instance = Guid::default();
            if k::IIDFromString(name.as_ptr() as u64, GuestPtr::of(&mut instance).addr()) != S_OK {
                continue;
            }
            let g = Game { scope, name, instance };
            let (Some(gdf), Some(dir)) = (value(&key, &name, &GDF_PATH), value(&key, &name, &APP_PATH)) else {
                continue;
            };
            if wanted(&g, gdf.as_ptr() as u64, dir.as_ptr() as u64) {
                return Some(g);
            }
        }
    }
    None
}

/// The game with instance ID `id`.
pub fn by_instance(id: &Guid) -> Option<Game> {
    find(|g, _, _| g.instance == *id)
}

/// The game whose definition is in the file `gdf`.
pub fn by_gdf(gdf: u64) -> Option<Game> {
    find(|_, path, _| same(path, gdf))
}

fn put(key: &Key, name: &[u16], text: u64) -> u32 {
    let bytes = 2 * (wcslen(text) + 1);
    k::RegSetValueExW(key.0, name.as_ptr() as u64, 0, REG_SZ, text, bytes as u32)
}

/// Register the game of `gdf` in `dir`: its instance if it is there already.
/// A zero `id` is given one; with another game's nothing is done. Each is S_OK,
/// where Learn has S_FALSE for the first (native run 51756426351, D1264); that
/// Windows registers nothing then is inferred.
pub fn add(gdf: u64, dir: u64, scope: u32, id: &mut Guid) -> u32 {
    if let Some(g) = find(|_, path, folder| same(path, gdf) && same(folder, dir)) {
        *id = g.instance;
        return S_OK;
    }
    if *id == Guid::default() {
        if k::CoCreateGuid(GuestPtr::of(id).addr()) != S_OK {
            return E_FAIL;
        }
    } else if by_instance(id).is_some() {
        return S_OK;
    }
    let mut name = [0u16; GUID_UNITS];
    if k::StringFromGUID2(GuestPtr::of(id).addr(), name.as_mut_ptr() as u64, GUID_UNITS as i32) == 0 {
        return E_FAIL;
    }
    let create = |key: u64, sub: u64| {
        let mut h = 0u64;
        match k::RegCreateKeyExW(key, sub, 0, 0, 0, ALL, 0, addr_of(&mut h), 0) {
            0 => Ok(Key(h)),
            e => Err(e),
        }
    };
    let games = match create(root(scope), GAMES.as_ptr() as u64) {
        Ok(key) => key,
        Err(e) => return from_win32(e),
    };
    let r = match create(games.0, name.as_ptr() as u64) {
        Ok(key) => match put(&key, &GDF_PATH, gdf) {
            0 => put(&key, &APP_PATH, dir),
            e => e,
        },
        Err(e) => return from_win32(e),
    };
    if r != 0 {
        k::RegDeleteKeyExW(games.0, name.as_ptr() as u64, KEY_WOW64_64KEY, 0);
        return from_win32(r);
    }
    S_OK
}

/// Forget `game`.
pub fn remove(game: &Game) -> u32 {
    let Some(key) = open(game.scope, ALL) else { return from_win32(FILE_NOT_FOUND) };
    match k::RegDeleteKeyExW(key.0, game.name.as_ptr() as u64, KEY_WOW64_64KEY, 0) {
        0 => S_OK,
        e => from_win32(e),
    }
}

/// The folder of the file at `path`, with a NUL.
pub fn folder_of(path: u64) -> Result<Text, u32> {
    const BACKSLASH: u16 = b'\\' as u16;
    let p = guest_common::ptr::wide_str(GuestPtr::new(path));
    let end = p.iter().enumerate().filter(|&(_, c)| c == BACKSLASH).map(|(i, _)| i).last().unwrap_or(0);
    let mut t: Text = Vec::new_in(ProcessHeap::new());
    t.try_reserve_exact(end + 1).map_err(|_| E_OUTOFMEMORY)?;
    t.extend(p.iter().take(end));
    t.push(0);
    Ok(t)
}
