//! M11 P05 (D1300): the token, object, atom, extended attribute, state change
//! and session calls. Calls go through the real decoder over mock memory.

use super::*;

mod debug;
mod ea;
mod inherit;
mod mailslot;
mod names;
mod objects;
mod suspend;
mod tokens;

/// Slots of the `BUF` page: inputs, information, lengths and small results.
const IN: u64 = BUF + 0x1000;
const INFO: u64 = BUF + 0x3000;
const LEN: u64 = BUF + 0x7000;
const RESULT: u64 = BUF + 0x7010;
/// An address nothing is mapped at, and one whose buffer runs past the page.
const UNMAPPED: u64 = 0xDEAD_0000;
const PAST: u64 = BUF + 0xFFF8;
const STALE: u64 = 0x7770;
const ME: u64 = u64::MAX;
const MY_THREAD: u64 = u64::MAX - 1;

impl T {
    /// A call of `nr`.
    fn nt(&mut self, nr: Sysno, a: &[u64]) -> NtStatus {
        self.call(RawCall::new(nr, a))
    }

    /// A call that must give a handle at `OUT`.
    fn new_handle(&mut self, nr: Sysno, a: &[u64]) -> u64 {
        self.m.write_u64(OUT, 0).unwrap();
        assert_eq!(self.nt(nr, a), NtStatus::SUCCESS, "{nr:?}");
        self.m.read_u64(OUT).unwrap()
    }

    fn poke(&self, at: u64, bytes: &[u8]) -> u64 {
        self.m.write(at, bytes).unwrap();
        at
    }

    fn put_words(&self, at: u64, words: &[u32]) -> u64 {
        self.poke(at, &words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>())
    }

    fn word(&self, at: u64) -> u32 {
        self.m.read_u32(at).unwrap()
    }

    /// `OBJECT_ATTRIBUTES` naming `name` relative to `root`.
    fn oa_under(&self, root: u64, name: &str, attributes: u32) -> u64 {
        let units = name.encode_utf16().count();
        let text: Vec<u8> = name.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        self.poke(NAME + 16, &text);
        self.string(NAME, units, NAME + 16);
        let oa = nt_types::abi::ObjectAttributes {
            root_directory: root,
            attributes,
            ..nt_types::abi::ObjectAttributes::new(NAME, attributes)
        };
        self.poke(OA, &guest_mem::to_bytes(&oa))
    }

    /// The `UNICODE_STRING` of `units` units at `buffer`.
    fn string(&self, at: u64, units: usize, buffer: u64) -> u64 {
        self.put_words(at, &[(2 * units as u32) * 0x1_0001]);
        self.poke(at + 8, &buffer.to_le_bytes());
        at
    }

    /// An event, for the calls that want another type.
    fn an_event(&mut self) -> u64 {
        self.new_handle(Sysno::NtCreateEvent, &[OUT, 0x001F_0003, 0, 0, 0])
    }
}
