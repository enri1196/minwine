//! The system message texts behind `FORMAT_MESSAGE_FROM_SYSTEM` (D1115).
//!
//! All of the texts are in one generated file, `table.rs`
//! (`cargo xtask message-table`), and [`text`] is the only way to them. The
//! texts come from Microsoft's documentation and stay under its licence,
//! CC BY 4.0: `docs/third-party/win32-messages/`. To remove them, give
//! `MESSAGES` no entries: every lookup then finds nothing, and
//! `FormatMessage` reports ERROR_MR_MID_NOT_FOUND.
#![no_std]

#[rustfmt::skip]
mod table;

/// The high word of `HRESULT_FROM_WIN32`.
const FACILITY_WIN32: u32 = 0x8007;

/// The text of the system message `id`, a Win32 error code or an `HRESULT`,
/// without the line end Windows' texts have.
///
/// `HRESULT_FROM_WIN32(code)` gives the code's own text. That the code comes
/// before a text the source has for the same `HRESULT` (`E_ACCESSDENIED`) is
/// inferred, not observed.
pub fn text(id: u32) -> Option<&'static str> {
    let find = |id: u32| {
        let i = table::MESSAGES.binary_search_by_key(&id, |m| m.0).ok()?;
        table::MESSAGES.get(i).map(|m| m.1)
    };
    let win32 = (id >> 16 == FACILITY_WIN32).then(|| find(id & 0xFFFF)).flatten();
    win32.or_else(|| find(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_and_every_text_is_plain_ascii() {
        assert!(table::MESSAGES.windows(2).all(|w| w[0].0 < w[1].0));
        for (id, text) in table::MESSAGES {
            assert!(!text.is_empty() && text.trim() == *text, "{id:#x}");
            assert!(text.bytes().all(|b| (0x20..0x7F).contains(&b)), "{id:#x}");
        }
    }

    #[test]
    fn a_code_and_its_hresult_have_one_text() {
        assert!(text(5).is_some());
        assert_eq!(text(0x8007_0005), text(5));
        // An HRESULT of its own, and codes the source does not have.
        assert!(text(0x8000_4005).is_some());
        assert_eq!(text(0xC000_0005), None);
        assert_eq!(text(0x8007_FFFF), None);
        assert_eq!(text(u32::MAX), None);
    }
}
