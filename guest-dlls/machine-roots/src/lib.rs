//! winhttp.dll's, wininet.dll's and wintrust.dll's shared code: the
//! certificates of the prefix's machine root stores (D739 item 5), as the
//! `Blob` values of
//! `HKLM\SOFTWARE\Microsoft\SystemCertificates\<store>\Certificates\<SHA-1>`.
//!
//! - [`for_each_blob`] gives a store's values as they are, for wintrust's
//!   trusted roots (D1362).
//! - [`for_each_server_root`] gives the certificates of the `ROOT` store that
//!   may authenticate servers, for TLS (D750 item 7, D835): the caller hands
//!   them to its session with `ADD_ROOT`, besides the host's CA bundle.
//!
//! Each DLL links its own copy. Nothing here is `#[no_mangle]` (D11).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use alloc::vec::Vec;

use guest_common::handle::Handle;
use guest_common::ptr::{GuestPtr, start_of_mut};
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, KeyBasicInformation, KeyValuePartialInformation, ObjectAttributes, Plain, UnicodeString};

use imports as k;
use imports::ProcessHeap;

type Bytes = Vec<u8, ProcessHeap>;

const OBJ_CASE_INSENSITIVE: u32 = 0x40;
const KEY_READ: u32 = 0x2_0019;
const KEY_BASIC_INFORMATION: u32 = 0;
const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;
/// Entries read from a store, and the largest `Blob` taken.
const MAX_ROOTS: u32 = 1024;
const MAX_BLOB: usize = 1 << 16;
/// The DER of OID 1.3.6.1.5.5.7.3.1 (server authentication).
const SERVER_AUTH: [u8; 10] = [0x06, 0x08, 0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01];

const fn wide<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    assert!(b.len() == N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < N {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
}

static ROOT: [u16; 73] = wide(r"\Registry\Machine\SOFTWARE\Microsoft\SystemCertificates\ROOT\Certificates");
static AUTH_ROOT: [u16; 77] = wide(r"\Registry\Machine\SOFTWARE\Microsoft\SystemCertificates\AuthRoot\Certificates");
static BLOB: [u16; 4] = wide("Blob");

/// One of the machine's root stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    /// `ROOT`: what an administrator trusts (D739 item 5).
    Root,
    /// `AuthRoot`: the host's CA bundle, which `minwine run` puts there (D863).
    AuthRoot,
}

impl Store {
    fn path(self) -> &'static [u16] {
        match self {
            Store::Root => &ROOT,
            Store::AuthRoot => &AUTH_ROOT,
        }
    }
}

/// An open registry key, closed when dropped.
struct Key(Handle);

impl Drop for Key {
    fn drop(&mut self) {
        let _ = k::NtClose(self.0);
    }
}

impl Key {
    fn open(root: Handle, name: &[u16]) -> Option<Key> {
        let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
        let mut oa = ObjectAttributes::new(GuestPtr::of(&mut us).addr(), OBJ_CASE_INSENSITIVE);
        oa.root_directory = nt_types::narrow(root.wide());
        let mut key = Handle::NULL;
        let status = k::NtOpenKey(GuestPtr::of(&mut key), KEY_READ, GuestPtr::of(&mut oa));
        status.is_success().then_some(Key(key))
    }

    /// The name of subkey `index`, `None` past the last one.
    fn subkey(&self, index: u32) -> Option<Vec<u16, ProcessHeap>> {
        let info = query(|out, length, got| k::NtEnumerateKey(self.0, index, KEY_BASIC_INFORMATION, out, length, got))?;
        let head = KeyBasicInformation::read_from(&info)?;
        let at = KeyBasicInformation::SIZE;
        let raw = info.get(at..at + head.name_length as usize)?;
        let mut name = Vec::new_in(ProcessHeap::new());
        name.try_reserve_exact(raw.len() / 2).ok()?;
        name.extend(raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)));
        Some(name)
    }

    /// `f` on the key's `Blob` value, if it has one.
    fn with_blob(&self, f: impl FnOnce(&[u8])) {
        let mut name = UnicodeString::counted(BuffPtr::of(&BLOB), BLOB.len());
        let name = GuestPtr::of(&mut name);
        let Some(v) =
            query(|out, length, got| k::NtQueryValueKey(self.0, name, KEY_VALUE_PARTIAL_INFORMATION, out, length, got))
        else {
            return;
        };
        let Some(head) = KeyValuePartialInformation::read_from(&v) else { return };
        let at = KeyValuePartialInformation::SIZE;
        if let Some(data) = v.get(at..at + head.data_length as usize) {
            f(data);
        }
    }
}

fn sized(n: usize) -> Option<Bytes> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

/// A registry query, `call(buffer, its length, the length it takes)`, into a
/// buffer that grows to the size asked for.
fn query(call: impl Fn(GuestPtr<u8>, u32, GuestPtr<u32>) -> NtStatus) -> Option<Bytes> {
    let mut buf = sized(512)?;
    loop {
        let mut got = 0u32;
        let length = buf.len() as u32;
        match call(start_of_mut(&mut buf), length, GuestPtr::of(&mut got)) {
            s if s.is_success() => return Some(buf),
            NtStatus::BUFFER_OVERFLOW | NtStatus::BUFFER_TOO_SMALL
                if got > length && (got as usize) <= MAX_BLOB + 64 =>
            {
                buf = sized(got as usize)?;
            }
            _ => return None,
        }
    }
}

/// `f` on the `Blob` value of each certificate in `store`: a serialized
/// certificate element (`certs::roots::store_element`).
pub fn for_each_blob(store: Store, mut f: impl FnMut(&[u8])) {
    let Some(certificates) = Key::open(Handle::NULL, store.path()) else { return };
    for i in 0..MAX_ROOTS {
        let Some(name) = certificates.subkey(i) else { break };
        if let Some(entry) = Key::open(certificates.0, &name) {
            entry.with_blob(&mut f);
        }
    }
}

/// `f` on the DER of each server-authentication root of the machine store.
pub fn for_each_server_root(mut f: impl FnMut(&[u8])) {
    for_each_blob(Store::Root, |blob| {
        let Some((cert, usage)) = certs::roots::store_element(blob) else { return };
        if usage.is_none_or(|u| u.windows(SERVER_AUTH.len()).any(|w| w == SERVER_AUTH)) {
            f(cert);
        }
    });
}
