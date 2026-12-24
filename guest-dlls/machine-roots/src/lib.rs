//! winhttp.dll's and wininet.dll's shared code: the prefix's machine root
//! store for TLS (D750 item 7, D835). Each
//! `HKLM\SOFTWARE\Microsoft\SystemCertificates\ROOT\Certificates\<SHA-1>`
//! `Blob` (D739 item 5) whose certificate may authenticate servers is
//! given to the caller, which hands it to its session with `ADD_ROOT`,
//! besides the host's CA bundle.
//!
//! Each DLL links its own copy. Nothing here is `#[no_mangle]` (D11).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use guest_common::ptr::addr_of;
use nt_types::abi::{BuffPtr, KeyBasicInformation, KeyValuePartialInformation, ObjectAttributes, Plain, UnicodeString};

use imports as k;
use imports::ProcessHeap;

type Bytes = alloc::vec::Vec<u8, ProcessHeap>;

fn bytes() -> Bytes {
    alloc::vec::Vec::new_in(ProcessHeap::new())
}

const OBJ_CASE_INSENSITIVE: u32 = 0x40;
const KEY_READ: u32 = 0x2_0019;
const KEY_BASIC_INFORMATION: u32 = 0;
const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;
const STATUS_BUFFER_OVERFLOW: u32 = 0x8000_0005;
const STATUS_BUFFER_TOO_SMALL: u32 = 0xC000_0023;
const MAX_ROOTS: u32 = 256;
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

static ROOT_STORE: [u16; 73] = wide(r"\Registry\Machine\SOFTWARE\Microsoft\SystemCertificates\ROOT\Certificates");
static BLOB: [u16; 4] = wide("Blob");

struct Key(u64);

impl Drop for Key {
    fn drop(&mut self) {
        k::NtClose(self.0);
    }
}

fn open_key(root: u64, name: &[u16]) -> Option<Key> {
    let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
    let mut oa = ObjectAttributes::new(addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    oa.root_directory = nt_types::narrow(root);
    let mut h = 0u64;
    (k::NtOpenKey(addr_of(&mut h), KEY_READ, addr_of(&mut oa)) == 0).then_some(Key(h))
}

fn sized(n: usize) -> Option<Bytes> {
    let mut v = bytes();
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

/// A registry query into a buffer that grows to the size asked for.
fn query(mut f: impl FnMut(&mut Bytes, &mut u32) -> u32) -> Option<Bytes> {
    let mut buf = sized(512)?;
    loop {
        let mut got = 0u32;
        match f(&mut buf, &mut got) {
            0 => return Some(buf),
            STATUS_BUFFER_OVERFLOW | STATUS_BUFFER_TOO_SMALL
                if (got as usize) > buf.len() && (got as usize) <= MAX_BLOB + 64 =>
            {
                buf = sized(got as usize)?;
            }
            _ => return None,
        }
    }
}

/// `f` on the DER of each server-authentication root of the machine store.
pub fn for_each_server_root(mut f: impl FnMut(&[u8])) {
    let Some(store) = open_key(0, &ROOT_STORE) else { return };
    for i in 0..MAX_ROOTS {
        let Some(info) = query(|b, got| {
            k::NtEnumerateKey(store.0, i, KEY_BASIC_INFORMATION, b.as_mut_ptr() as u64, b.len() as u32, addr_of(got))
        }) else {
            break;
        };
        let Some(head) = KeyBasicInformation::read_from(&info) else { break };
        let at = KeyBasicInformation::SIZE;
        let Some(raw) = info.get(at..at + head.name_length as usize) else { break };
        let mut name: alloc::vec::Vec<u16, ProcessHeap> = alloc::vec::Vec::new_in(ProcessHeap::new());
        if name.try_reserve_exact(raw.len() / 2).is_err() {
            break;
        }
        name.extend(raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)));
        let Some(entry) = open_key(store.0, &name) else { continue };
        let mut us = UnicodeString::counted(BuffPtr::of(&BLOB), BLOB.len());
        let Some(v) = query(|b, got| {
            k::NtQueryValueKey(
                entry.0,
                addr_of(&mut us),
                KEY_VALUE_PARTIAL_INFORMATION,
                b.as_mut_ptr() as u64,
                b.len() as u32,
                addr_of(got),
            )
        }) else {
            continue;
        };
        let Some(p) = KeyValuePartialInformation::read_from(&v) else { continue };
        let at = KeyValuePartialInformation::SIZE;
        let Some(data) = v.get(at..at + p.data_length as usize) else { continue };
        let Some((cert, usage)) = certs::roots::store_element(data) else { continue };
        if usage.is_some_and(|u| !u.windows(SERVER_AUTH.len()).any(|w| w == SERVER_AUTH)) {
            continue;
        }
        f(cert);
    }
}
