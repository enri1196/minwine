//! URLs in guest memory, and the `URL_COMPONENTS` that `InternetCrackUrl` and
//! `WinHttpCrackUrl` fill in (D737, D750 item 12).

use guest_common::ptr::{GuestPtr, GuestSlice, Pod};
use inet::{Cracked, Part, Text, Unit, Want};
use nt_types::Ptr;
use nt_types::abi::{Plain, UrlComponents};

use crate::{ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER};

/// A URL, or another text, in guest memory.
#[derive(Clone, Copy, Debug)]
pub struct Url<U>(pub GuestSlice<U>);

impl<U: Unit + Pod> Text for Url<U> {
    type U = U;
    fn len(&self) -> usize {
        self.0.len()
    }
    fn at(&self, i: usize) -> U {
        self.0.get(i)
    }
}

/// The program's structure, if its `dwStructSize` is right.
pub fn components(at: GuestPtr<UrlComponents>) -> Result<UrlComponents, u32> {
    let c = at.read();
    if c.struct_size as usize == UrlComponents::SIZE { Ok(c) } else { Err(ERROR_INVALID_PARAMETER) }
}

impl<U: Unit + Pod> Url<U> {
    /// Fill `c` in with the `parts` that it asks for, `%xx` as the characters
    /// they stand for if `decode`, and store it at `at`.
    pub fn fill(
        self,
        parts: &Cracked,
        decode: bool,
        mut c: UrlComponents,
        at: GuestPtr<UrlComponents>,
    ) -> Result<(), u32> {
        let mut ok = self.component(parts.scheme, false, &mut c.scheme, &mut c.scheme_length);
        ok &= self.component(parts.host, decode, &mut c.host_name, &mut c.host_name_length);
        ok &= self.component(parts.user, decode, &mut c.user_name, &mut c.user_name_length);
        ok &= self.component(parts.password, decode, &mut c.password, &mut c.password_length);
        ok &= self.component(parts.path, decode, &mut c.url_path, &mut c.url_path_length);
        ok &= self.component(parts.extra, decode, &mut c.extra_info, &mut c.extra_info_length);
        c.n_scheme = parts.scheme_id;
        c.port = parts.port;
        at.write(c);
        if ok { Ok(()) } else { Err(ERROR_INSUFFICIENT_BUFFER) }
    }

    /// One component: the pointer and length fields of the structure. False if
    /// the program's buffer is too small.
    fn component(self, part: Part, decode: bool, pointer: &mut Ptr, length: &mut u32) -> bool {
        match inet::want(*pointer == 0, *length) {
            Want::Nothing => true,
            Want::Pointer => {
                *pointer = self.0.ptr().add(part.start).arg();
                *length = part.len as u32;
                true
            }
            Want::Copy(cap) => {
                let n = if decode { inet::decode(&self, part, |_| {}) } else { part.len };
                if let Err(need) = inet::fit(cap, n) {
                    *length = need;
                    return false;
                }
                let out = GuestPtr::<U>::new(nt_types::wide(*pointer));
                let mut i = 0;
                let mut put = |c| {
                    out.add(i).write(c);
                    i += 1;
                };
                if decode {
                    inet::decode(&self, part, &mut put);
                } else {
                    (part.start..part.start + part.len).for_each(|k| put(self.at(k)));
                }
                put(U::from_byte(0));
                *length = n as u32;
                true
            }
        }
    }
}
