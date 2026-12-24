//! What differs for a 32-bit game (D1180): the client is the host's 64-bit one,
//! which answers with 8-byte pointers into memory above 4 GiB that a 32-bit
//! program cannot name. The 32-bit `steamclient.dll` keeps copies in the game's
//! heap; this file says where the pointers are and how a struct with them is
//! laid out there. Everything else is laid out as on x64: both Windows
//! compilers pack Steam's structs to 8 bytes.

pub mod requests;

use crate::net_config;
pub use crate::table::X86_CALLBACKS;

/// What a member of a callback with pointers is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The same bytes.
    Plain,
    /// A `const char *` the client owns: NULL, or a NUL-terminated text.
    Text,
    /// `HTML_NeedsPaint_t`'s bitmap: 4 bytes for each pixel of the width and
    /// height in the two members after it.
    Bgra,
}

/// One member.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// Its offset on x64.
    pub x64: u16,
    /// Its offset on x86.
    pub x86: u16,
    /// Its size on x86: 4 for a pointer.
    pub size: u16,
    pub kind: Kind,
}

/// A callback with pointers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Callback {
    pub id: i32,
    /// The struct's size on x86.
    pub size: u16,
    pub fields: &'static [Field],
}

/// The callback `id`, if it has pointers.
pub fn callback(id: i32) -> Option<&'static Callback> {
    X86_CALLBACKS.binary_search_by_key(&id, |c| c.id).ok().map(|i| &X86_CALLBACKS[i])
}

fn word(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// What a pointer of the client's points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointee {
    /// The text at this address.
    Text(u64),
    /// So many bytes at this address.
    Bytes(u64, u32),
}

impl Callback {
    /// Whether `size` bytes are the x64 struct. The host passes a struct of another
    /// size than the description's as the client laid it out: nobody knows where
    /// its pointers are (D1183).
    pub fn is_known(&self, size: usize) -> bool {
        crate::callback(self.id).is_some_and(|c| usize::from(c.windows_size) == size)
    }

    /// The members of `bytes` whose place is known: every one of the x64 struct, and
    /// those before the first pointer of any other.
    fn members(&'static self, bytes: &[u8]) -> impl Iterator<Item = &'static Field> + use<> {
        let known = self.is_known(bytes.len());
        self.fields.iter().take_while(move |f| known || f.kind == Kind::Plain)
    }

    /// The pointers in the x64 struct `bytes` that are not NULL: the member's
    /// offset on x86, and what it points to.
    pub fn pointers<'a>(&'static self, bytes: &'a [u8]) -> impl Iterator<Item = (u16, Pointee)> + 'a {
        self.members(bytes).filter_map(move |f| {
            let at = usize::from(f.x64);
            let address = u64::from(word(bytes, at)) | u64::from(word(bytes, at + 4)) << 32;
            let pointee = match f.kind {
                Kind::Plain => return None,
                Kind::Text => Pointee::Text(address),
                Kind::Bgra => {
                    let pixels = word(bytes, at + 8).checked_mul(word(bytes, at + 12));
                    // No browser is as large as an address space: such a bitmap is none.
                    Pointee::Bytes(address, pixels.and_then(|p| p.checked_mul(4)).unwrap_or(0))
                }
            };
            (address != 0).then_some((f.x86, pointee))
        })
    }

    /// The members of the x64 struct `bytes` that are no pointers: the offset on
    /// x86 and the bytes.
    pub fn plain<'a>(&'static self, bytes: &'a [u8]) -> impl Iterator<Item = (u16, &'a [u8])> + 'a {
        self.members(bytes).filter(|f| f.kind == Kind::Plain).filter_map(move |f| {
            Some((f.x86, bytes.get(usize::from(f.x64)..usize::from(f.x64) + usize::from(f.size))?))
        })
    }
}

/// The size of `CallbackMsg_t` as a 32-bit `steam_api.dll` reads it: the user
/// (i32), the callback's id (i32), `m_pubParam` (4 bytes) and `m_cubParam` (i32).
pub const CALLBACK_MSG: usize = 16;

/// The words of that struct.
pub const fn callback_msg(user: i32, id: i32, param: u32, size: i32) -> [u32; CALLBACK_MSG / 4] {
    [user as u32, id as u32, param, size as u32]
}

/// `k_ESteamNetworkingConfig_String`: the data type of a text's address.
pub const TYPE_STRING: i32 = 4;

/// A `SteamNetworkingConfigValue_t` of a 32-bit game for the client: the
/// addresses are the first four bytes of the eight of a value, and the game
/// leaves the others as they were.
pub const fn option(words: [u64; net_config::OPTION_WORDS]) -> [u64; net_config::OPTION_WORDS] {
    let kind = (words[0] >> 32) as i32;
    if kind == TYPE_STRING || kind == net_config::TYPE_PTR { [words[0], words[1] & 0xFFFF_FFFF] } else { words }
}

/// What a 32-bit game gets of the client's 8-byte answer to `GetConfigValue` for a
/// value that is a function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FunctionValue {
    pub result: i32,
    /// The size for the game's `size_t`; `None` leaves it as it is.
    pub size: Option<u32>,
    /// Whether the game's buffer gets the address.
    pub address: bool,
}

/// That for the client's `result`, by whether the game has a `buffer` and the
/// `room` it says the buffer has: only an answer that names a size changes the
/// game's (D1183).
pub fn function_value(result: i32, buffer: bool, room: Option<u32>) -> FunctionValue {
    match result {
        net_config::OK | net_config::OK_INHERITED => {
            let small = buffer && room.is_some_and(|n| n < 4);
            let result = if small { net_config::BUFFER_TOO_SMALL } else { result };
            FunctionValue { result, size: Some(4), address: buffer && !small }
        }
        net_config::BUFFER_TOO_SMALL => FunctionValue { result, size: Some(4), address: false },
        _ => FunctionValue { result, size: None, address: false },
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;
    use std::{assert_eq, vec};

    use super::*;

    /// Every callback with pointers is one of the HTML surface's, and its x64
    /// layout is the one of `CALLBACKS`.
    #[test]
    fn the_layouts_belong_to_the_callbacks() {
        assert!(X86_CALLBACKS.is_sorted_by_key(|c| c.id));
        for c in X86_CALLBACKS {
            let x64 = crate::callback(c.id).unwrap();
            assert_eq!(c.fields.len(), x64.fields.len(), "{}", c.id);
            for (f, g) in c.fields.iter().zip(x64.fields) {
                assert_eq!(f.x64, g.windows);
                assert_eq!(g.size, if f.kind == Kind::Plain { f.size } else { 8 });
                assert!(f.x86 + f.size <= c.size);
            }
            assert!(c.fields.iter().any(|f| f.kind != Kind::Plain));
        }
        assert!(callback(4502).is_some() && callback(4501).is_none());
    }

    #[test]
    fn a_struct_is_its_members_and_its_pointees() {
        // HTML_NeedsPaint_t: the bitmap of 3 by 2 pixels at 0x7F00_0000_1000.
        let mut paint = vec![0u8; 56];
        paint[0] = 9;
        paint[8..16].copy_from_slice(&0x7F00_0000_1000u64.to_le_bytes());
        paint[16] = 3;
        paint[20] = 2;
        paint[52] = 0x55;
        let c = callback(4502).unwrap();
        assert_eq!(c.pointers(&paint).collect::<Vec<_>>(), [(4, Pointee::Bytes(0x7F00_0000_1000, 24))]);
        let plain: Vec<_> = c.plain(&paint).filter(|(_, b)| b[0] != 0).map(|(at, b)| (at, b[0], b.len())).collect();
        assert_eq!(plain, [(0, 9, 4), (8, 3, 4), (12, 2, 4), (44, 0x55, 4)]);
        paint[16..24].fill(0xFF);
        assert_eq!(c.pointers(&paint).collect::<Vec<_>>(), [(4, Pointee::Bytes(0x7F00_0000_1000, 0))]);

        // HTML_StartRequest_t with a NULL among its three texts.
        let mut request = vec![0u8; 40];
        request[8] = 1;
        request[24] = 2;
        request[32] = 1;
        let c = callback(4503).unwrap();
        assert_eq!(c.pointers(&request).collect::<Vec<_>>(), [(4, Pointee::Text(1)), (12, Pointee::Text(2))]);
        assert_eq!(c.plain(&request).last(), Some((16, &[1u8][..])));
    }

    /// D1183: a struct of another size is not taken apart at the offsets of this one.
    #[test]
    fn a_struct_of_another_size_has_no_pointers() {
        for c in X86_CALLBACKS {
            let size = usize::from(crate::callback(c.id).unwrap().windows_size);
            let first = c.fields.iter().position(|f| f.kind != Kind::Plain).unwrap();
            for n in [0, 4, size - 4, size - 1, size + 1, size + 8, 128] {
                let bytes = vec![1u8; n];
                assert!(!c.is_known(n));
                assert_eq!(c.pointers(&bytes).count(), 0, "{} with {n} bytes", c.id);
                let there = c.fields[..first].iter().filter(|f| usize::from(f.x64 + f.size) <= n).count();
                assert_eq!(c.plain(&bytes).count(), there, "{} with {n} bytes", c.id);
            }
            assert!(c.is_known(size) && c.pointers(&vec![1u8; size]).count() != 0);
            // Up to there every layout is the same.
            assert!(c.fields[..first].iter().all(|f| f.x64 == f.x86));
            let linux = crate::callback(c.id).unwrap().fields;
            assert!(linux[..first].iter().all(|f| f.windows == f.linux));
        }
    }

    /// D1183: what a 32-bit game gets of a config value that is a function.
    #[test]
    fn a_function_in_a_config_value() {
        use net_config::{BAD_SCOPE_OBJ, BUFFER_TOO_SMALL, OK, OK_INHERITED};
        let of = |result, buffer, room| {
            let a = function_value(result, buffer, room);
            (a.result, a.size, a.address)
        };
        for ok in [OK, OK_INHERITED] {
            assert_eq!(of(ok, true, Some(4)), (ok, Some(4), true));
            assert_eq!(of(ok, true, Some(64)), (ok, Some(4), true));
            assert_eq!(of(ok, true, None), (ok, Some(4), true));
            assert_eq!(of(ok, true, Some(3)), (BUFFER_TOO_SMALL, Some(4), false));
            assert_eq!(of(ok, false, Some(0)), (ok, Some(4), false));
        }
        assert_eq!(of(BUFFER_TOO_SMALL, false, Some(0)), (BUFFER_TOO_SMALL, Some(4), false));
        for failed in [BAD_SCOPE_OBJ, -1, 0] {
            assert_eq!(of(failed, true, Some(16)), (failed, None, false), "the game's size stays");
        }
    }

    #[test]
    fn words_of_a_message_and_an_option() {
        assert_eq!(callback_msg(-1, 1101, 0x8000_1000, 20), [u32::MAX, 1101, 0x8000_1000, 20]);
        let junk = 0xDEAD_BEEF_1234_5678u64;
        for (kind, data) in [(1, junk), (2, junk), (3, junk), (4, 0x1234_5678), (5, 0x1234_5678)] {
            assert_eq!(option([201 | kind << 32, junk]), [201 | kind << 32, data]);
        }
    }
}
