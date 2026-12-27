//! The messages of edit controls, list boxes, combo boxes and scroll bars whose
//! parameters are pointers. A message below WM_USER with a pointer cannot be
//! posted, nor sent without waiting: PostMessage, PostThreadMessage,
//! SendNotifyMessage and SendMessageCallback fail with
//! ERROR_MESSAGE_SYNC_ONLY (Learn, PostMessage; D1104).

use crate::boxtext as b;
use crate::edittext as e;

const EM_GETSEL: u32 = 0xB0;
const EM_GETRECT: u32 = 0xB2;
const EM_SETRECT: u32 = 0xB3;
const EM_SETRECTNP: u32 = 0xB4;
const EM_SETTABSTOPS: u32 = 0xCB;
const SBM_GETRANGE: u32 = 0xE3;
const SBM_SETSCROLLINFO: u32 = 0xE9;
const SBM_GETSCROLLINFO: u32 = 0xEA;
const SBM_GETSCROLLBARINFO: u32 = 0xEB;
const CB_GETEDITSEL: u32 = 0x140;
const CB_GETDROPPEDCONTROLRECT: u32 = 0x152;
const CB_GETCOMBOBOXINFO: u32 = 0x164;
const LB_GETSELITEMS: u32 = 0x191;
const LB_SETTABSTOPS: u32 = 0x192;
const LB_GETITEMRECT: u32 = 0x198;

/// Does control message `msg` carry a pointer, by its documentation? The
/// number alone decides: not the pointer's value, nor whether a box keeps
/// strings.
pub fn has_pointer(msg: u32) -> bool {
    matches!(
        msg,
        EM_GETSEL | EM_GETRECT | EM_SETRECT | EM_SETRECTNP | e::EM_REPLACESEL | e::EM_GETLINE | EM_SETTABSTOPS
    ) || matches!(msg, SBM_GETRANGE | SBM_SETSCROLLINFO | SBM_GETSCROLLINFO | SBM_GETSCROLLBARINFO)
        || matches!(
            msg,
            CB_GETEDITSEL
                | b::CB_ADDSTRING
                | b::CB_DIR
                | b::CB_GETLBTEXT
                | b::CB_INSERTSTRING
                | b::CB_FINDSTRING
                | b::CB_SELECTSTRING
                | CB_GETDROPPEDCONTROLRECT
                | b::CB_FINDSTRINGEXACT
                | CB_GETCOMBOBOXINFO
        )
        || matches!(
            msg,
            b::LB_ADDSTRING
                | b::LB_INSERTSTRING
                | b::LB_GETTEXT
                | b::LB_SELECTSTRING
                | b::LB_DIR
                | b::LB_FINDSTRING
                | LB_GETSELITEMS
                | LB_SETTABSTOPS
                | b::LB_ADDFILE
                | LB_GETITEMRECT
                | b::LB_FINDSTRINGEXACT
        )
}

/// Is `msg` LB_DIR or CB_DIR, which DDL_POSTMSGS posts all the same (D1314)?
pub fn is_directory(msg: u32) -> bool {
    matches!(msg, b::LB_DIR | b::CB_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_that_takes_or_fills_a_string_has_a_pointer() {
        for m in 0..0x400 {
            if matches!(b::text_of(m, || 0), Some(b::Text::In { .. } | b::Text::Out { .. })) {
                assert!(has_pointer(m), "{m:#x}");
            }
        }
        assert!(has_pointer(e::EM_REPLACESEL) && has_pointer(e::EM_GETLINE));
    }

    #[test]
    fn the_messages_without_one_can_be_posted() {
        // EM_SETSEL, EM_LINELENGTH, EM_LIMITTEXT, EM_SETPASSWORDCHAR,
        // SBM_SETPOS, SBM_SETRANGE, BM_CLICK, CB_GETCOUNT, CB_GETLBTEXTLEN,
        // CB_RESETCONTENT, CB_SETCURSEL, CB_SETITEMDATA, LB_SETSEL,
        // LB_RESETCONTENT, LB_SETCURSEL, LB_GETTEXTLEN, LB_SETITEMDATA,
        // LB_ITEMFROMPOINT.
        for m in [
            0xB1, 0xC1, 0xC5, 0xCC, 0xE0, 0xE2, 0xF5, 0x146, 0x149, 0x14B, 0x14E, 0x151, 0x185, 0x184, 0x186, 0x18A,
            0x19A, 0x1A9,
        ] {
            assert!(!has_pointer(m), "{m:#x}");
        }
        // Outside the controls' ranges the caller's own list decides.
        assert_eq!((0..0xB0).chain(0xEC..0x140).chain(0x1B4..0x1000).find(|&m| has_pointer(m)), None);
    }
}
