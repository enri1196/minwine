//! Which messages of list boxes and combo boxes carry text, and how, for
//! user32 to convert it between ANSI and Unicode senders and procedures.

/// The messages with text of a list box.
pub const LB_ADDSTRING: u32 = 0x180;
pub const LB_INSERTSTRING: u32 = 0x181;
pub const LB_GETTEXT: u32 = 0x189;
pub const LB_GETTEXTLEN: u32 = 0x18A;
pub const LB_SELECTSTRING: u32 = 0x18C;
pub const LB_DIR: u32 = 0x18D;
pub const LB_FINDSTRING: u32 = 0x18F;
pub const LB_ADDFILE: u32 = 0x196;
pub const LB_FINDSTRINGEXACT: u32 = 0x1A2;

/// The messages with text of a combo box.
pub const CB_ADDSTRING: u32 = 0x143;
pub const CB_DIR: u32 = 0x145;
pub const CB_GETLBTEXT: u32 = 0x148;
pub const CB_GETLBTEXTLEN: u32 = 0x149;
pub const CB_INSERTSTRING: u32 = 0x14A;
pub const CB_FINDSTRING: u32 = 0x14C;
pub const CB_SELECTSTRING: u32 = 0x14D;
pub const CB_FINDSTRINGEXACT: u32 = 0x158;

/// LB_ERR and CB_ERR, LB_ERRSPACE and CB_ERRSPACE.
pub const ERR: u64 = u64::MAX;
pub const ERRSPACE: u64 = u64::MAX - 1;

/// The owner-draw bits, FIXED and VARIABLE, of LBS_* and of CBS_* alike.
const OWNER_DRAW: u32 = 0x10 | 0x20;
const LBS_HASSTRINGS: u32 = 0x40;
const CBS_HASSTRINGS: u32 = 0x200;

/// Does a list box of `style` keep strings? An owner-drawn one without
/// LBS_HASSTRINGS keeps the program's own values (Learn, LB_ADDSTRING).
pub fn list_has_strings(style: u32) -> bool {
    style & OWNER_DRAW == 0 || style & LBS_HASSTRINGS != 0
}

/// Does a combo box of `style` keep strings?
pub fn combo_has_strings(style: u32) -> bool {
    style & OWNER_DRAW == 0 || style & CBS_HASSTRINGS != 0
}

/// Where a message has its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    /// The string at lParam goes to the box; `no_memory` is the message's
    /// answer when there is no room for it.
    In { no_memory: u64 },
    /// Item wParam's text comes back in the buffer at lParam, which holds as
    /// much as the message `length` says and a NUL.
    Out { length: u32 },
    /// The length of item wParam's text, which the message `text` gives.
    Length { text: u32 },
}

/// The text of message `msg` to a window whose style `style` gives, asked for
/// these messages alone. `None` for the others, and for a box that keeps no
/// strings: its lParam is a value or a buffer for one.
pub fn text_of(msg: u32, style: impl FnOnce() -> u32) -> Option<Text> {
    let text = match msg {
        LB_ADDSTRING | LB_INSERTSTRING | LB_DIR | LB_ADDFILE | CB_ADDSTRING | CB_INSERTSTRING | CB_DIR => {
            Text::In { no_memory: ERRSPACE }
        }
        LB_FINDSTRING | LB_FINDSTRINGEXACT | LB_SELECTSTRING | CB_FINDSTRING | CB_FINDSTRINGEXACT | CB_SELECTSTRING => {
            Text::In { no_memory: ERR }
        }
        LB_GETTEXT => Text::Out { length: LB_GETTEXTLEN },
        CB_GETLBTEXT => Text::Out { length: CB_GETLBTEXTLEN },
        LB_GETTEXTLEN => Text::Length { text: LB_GETTEXT },
        CB_GETLBTEXTLEN => Text::Length { text: CB_GETLBTEXT },
        _ => return None,
    };
    let has_strings = if msg < LB_ADDSTRING { combo_has_strings } else { list_has_strings };
    has_strings(style()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTS: [(u32, u32); 9] = [
        (LB_ADDSTRING, CB_ADDSTRING),
        (LB_INSERTSTRING, CB_INSERTSTRING),
        (LB_DIR, CB_DIR),
        (LB_FINDSTRING, CB_FINDSTRING),
        (LB_FINDSTRINGEXACT, CB_FINDSTRINGEXACT),
        (LB_SELECTSTRING, CB_SELECTSTRING),
        (LB_GETTEXT, CB_GETLBTEXT),
        (LB_GETTEXTLEN, CB_GETLBTEXTLEN),
        (LB_ADDFILE, CB_ADDSTRING),
    ];

    #[test]
    fn owner_drawn_boxes_have_text_only_with_their_own_hasstrings() {
        for (lb, cb) in LISTS {
            for draw in [0x10, 0x20] {
                assert_eq!(text_of(lb, || draw), None);
                assert_eq!(text_of(cb, || draw), None);
                assert!(text_of(lb, || draw | LBS_HASSTRINGS).is_some());
                assert!(text_of(cb, || draw | CBS_HASSTRINGS).is_some());
                // LBS_HASSTRINGS is CBS_AUTOHSCROLL, CBS_HASSTRINGS is
                // LBS_MULTICOLUMN.
                assert_eq!(text_of(lb, || draw | CBS_HASSTRINGS), None);
                assert_eq!(text_of(cb, || draw | LBS_HASSTRINGS), None);
            }
            assert!(text_of(lb, || 0).is_some());
            assert!(text_of(cb, || 0).is_some());
        }
    }

    #[test]
    fn each_message_has_its_kind_of_text() {
        assert_eq!(text_of(LB_ADDSTRING, || 0), Some(Text::In { no_memory: ERRSPACE }));
        assert_eq!(text_of(CB_INSERTSTRING, || 0), Some(Text::In { no_memory: ERRSPACE }));
        assert_eq!(text_of(LB_SELECTSTRING, || 0), Some(Text::In { no_memory: ERR }));
        assert_eq!(text_of(CB_FINDSTRINGEXACT, || 0), Some(Text::In { no_memory: ERR }));
        assert_eq!(text_of(LB_GETTEXT, || 0), Some(Text::Out { length: LB_GETTEXTLEN }));
        assert_eq!(text_of(CB_GETLBTEXT, || 0), Some(Text::Out { length: CB_GETLBTEXTLEN }));
        assert_eq!(text_of(LB_GETTEXTLEN, || 0), Some(Text::Length { text: LB_GETTEXT }));
        assert_eq!(text_of(CB_GETLBTEXTLEN, || 0), Some(Text::Length { text: CB_GETLBTEXT }));
    }

    #[test]
    fn other_messages_have_none_and_do_not_ask_for_the_style() {
        let with_text = LISTS.map(|(lb, _)| lb);
        let combo = LISTS.map(|(_, cb)| cb);
        for m in (0..0x400).filter(|m| !with_text.contains(m) && !combo.contains(m)) {
            assert_eq!(text_of(m, || panic!("message {m:#x}")), None);
        }
    }
}
