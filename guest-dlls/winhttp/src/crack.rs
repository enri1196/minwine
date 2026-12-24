//! `WinHttpCrackUrl` (D750 item 12): `inet::winhttp::crack` over the URL in
//! guest memory, the components returned as Learn describes (D737's rules,
//! shared with wininet's `InternetCrackUrlW`), with WinHTTP's own: only
//! `http` and `https`, its scheme numbers, the query and fragment in the
//! path when no extra information is asked for, and `ICU_REJECT_USERPWD`.

use guest_common::ptr::{self, GuestPtr};
use inet::{Part, Text, Unit, Want};
use nt_types::Ptr;
use nt_types::abi::{Plain, UrlComponents};

use crate::{ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER};

/// `ICU_DECODE`, `ICU_ESCAPE`, `ICU_REJECT_USERPWD` (SDK).
const ICU_DECODE: u32 = 0x1000_0000;
const ICU_ESCAPE: u32 = 0x8000_0000;
const ICU_REJECT_USERPWD: u32 = 0x4000;

/// A URL in guest memory: `len` UTF-16 units from `at`.
struct Url {
    at: u64,
    len: usize,
}

impl Text for Url {
    type U = u16;
    fn len(&self) -> usize {
        self.len
    }
    fn at(&self, i: usize) -> u16 {
        GuestPtr::<u16>::new(self.at).add(i).read()
    }
}

/// One component: `(pointer, length)` fields of the structure.
fn component(url: &Url, part: Part, decode: bool, pointer: &mut Ptr, length: &mut u32) -> bool {
    match inet::want(*pointer == 0, *length) {
        Want::Nothing => true,
        Want::Pointer => {
            *pointer = nt_types::narrow(url.at + (part.start * 2) as u64);
            *length = part.len as u32;
            true
        }
        Want::Copy(cap) => {
            let n = if decode { inet::decode(url, part, |_| {}) } else { part.len };
            if let Err(need) = inet::fit(cap, n) {
                *length = need;
                return false;
            }
            let out = GuestPtr::<u16>::new(nt_types::wide(*pointer));
            let mut i = 0;
            if decode {
                inet::decode(url, part, |c| {
                    out.add(i).write(c);
                    i += 1;
                });
            } else {
                for k in 0..part.len {
                    out.add(k).write(url.at(part.start + k));
                }
                i = part.len;
            }
            out.add(i).write(u16::from_byte(0));
            *length = i as u32;
            true
        }
    }
}

pub fn crack(url: u64, len: u32, flags: u32, uc: u64) -> u32 {
    if url == 0 || uc == 0 || flags & !(ICU_DECODE | ICU_ESCAPE | ICU_REJECT_USERPWD) != 0 {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let p = GuestPtr::<UrlComponents>::new(uc);
    let mut c = p.read();
    if c.struct_size as usize != UrlComponents::SIZE {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let text = Url { at: url, len: if len == 0 { ptr::wcslen(url) } else { len as usize } };
    let mut parts = match inet::winhttp::crack(&text, flags & ICU_REJECT_USERPWD != 0) {
        Ok(parts) => parts,
        Err(e) => {
            ptr::set_last_error(e);
            return 0;
        }
    };
    // Learn: with no extra information asked for, the path carries the
    // query and fragment.
    if inet::want(c.extra_info == 0, c.extra_info_length) == Want::Nothing {
        parts.path.len += parts.extra.len;
    }
    let decode = flags & (ICU_DECODE | ICU_ESCAPE) != 0;
    let mut ok = component(&text, parts.scheme, false, &mut c.scheme, &mut c.scheme_length);
    ok &= component(&text, parts.host, decode, &mut c.host_name, &mut c.host_name_length);
    ok &= component(&text, parts.user, decode, &mut c.user_name, &mut c.user_name_length);
    ok &= component(&text, parts.password, decode, &mut c.password, &mut c.password_length);
    ok &= component(&text, parts.path, decode, &mut c.url_path, &mut c.url_path_length);
    ok &= component(&text, parts.extra, decode, &mut c.extra_info, &mut c.extra_info_length);
    c.n_scheme = parts.scheme_id;
    c.port = parts.port;
    p.write(c);
    if !ok {
        ptr::set_last_error(ERROR_INSUFFICIENT_BUFFER);
        return 0;
    }
    1
}
