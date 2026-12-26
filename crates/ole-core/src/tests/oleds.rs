//! The streams in an OLE object's storage: written and read back, and read
//! damaged.

use std::alloc::System;
use std::vec::Vec;

use com::hr;

use super::w;
use crate::oleds::{
    CompObj, FLAG_CONVERT, FLAG_LINK, Format, Link, Ole, Presentation, UserType, presentation_name, write_comp_obj,
};

const CLSID: [u8; 16] = [7; 16];

fn comp_obj(format: &Format<&[u8]>, wide: &Format<&[u16]>, prog: &str) -> Vec<u8> {
    let (user, id) = (w("Ledger page"), w(prog));
    write_comp_obj(&System, &CLSID, (b"Ledger page", format, prog.as_bytes()), (&user, wide, &id)).unwrap().to_vec()
}

#[test]
fn user_type_and_format_come_back() {
    let name = w("Ledger rows");
    for prog in ["", "Ledger.Page.1", "A.Program.Identifier.That.Is.Too.Long.For.The.Field"] {
        let b = comp_obj(&Format::Named(b"Ledger rows"), &Format::Named(&name), prog);
        let c = CompObj::parse(&System, &b).unwrap();
        assert!(matches!(&c.user_type, UserType::Wide(t) if t[..] == w("Ledger page")), "{prog}: {c:?}");
        assert!(matches!(&c.format, Format::Named(n) if n[..] == *b"Ledger rows"), "{prog}: {c:?}");
    }
    let b = comp_obj(&Format::Standard(1), &Format::Standard(1), "");
    assert!(matches!(CompObj::parse(&System, &b).unwrap().format, Format::Standard(1)));
    let b = comp_obj(&Format::None, &Format::None, "");
    assert!(matches!(CompObj::parse(&System, &b).unwrap().format, Format::None));
}

#[test]
fn an_old_stream_has_the_ansi_text_only() {
    let mut b = comp_obj(&Format::None, &Format::None, "");
    // Header, the counted text, the format: the reserved text is cut off.
    b.truncate(28 + 4 + 12 + 4);
    let c = CompObj::parse(&System, &b).unwrap();
    assert!(matches!(&c.user_type, UserType::Ansi(t) if t[..] == *b"Ledger page"), "{c:?}");
}

#[test]
fn a_format_name_that_is_too_long_is_refused() {
    let mut b = comp_obj(&Format::None, &Format::None, "");
    b.truncate(28 + 4 + 12);
    b.extend(0x191u32.to_le_bytes());
    b.extend([b'x'; 0x191]);
    assert_eq!(CompObj::parse(&System, &b).unwrap_err(), hr::DV_E_CLIPFORMAT);
}

#[test]
fn ole_stream_of_an_embedded_object() {
    let o = Ole { flags: FLAG_CONVERT, ..Ole::default() };
    let b = o.write(&System).unwrap();
    assert_eq!(b.len(), 20);
    assert_eq!(Ole::parse(&b).unwrap(), o);
}

#[test]
fn ole_stream_of_a_link() {
    let name: Vec<u8> = w("C:\\ledger.txt").iter().flat_map(|c| c.to_le_bytes()).collect();
    let link =
        Link { relative: None, absolute: Some(&[9; 40]), clsid: CLSID, display_name: &name, times: [1, 2, 1 << 40] };
    let o = Ole { flags: FLAG_LINK, update: 3, reserved: Some(&[1; 17]), link: Some(link) };
    assert_eq!(Ole::parse(&o.write(&System).unwrap()).unwrap(), o);
}

#[test]
fn ole_stream_of_another_version() {
    let mut b = Ole::default().write(&System).unwrap();
    b[0] = 2;
    assert_eq!(Ole::parse(&b).unwrap_err(), hr::DV_E_CLIPFORMAT);
}

#[test]
fn a_presentation_comes_back() {
    let p = Presentation {
        format: Format::Standard(8),
        target: Some(&[1, 2, 3]),
        aspect: 1,
        lindex: -1,
        advf: 2,
        extent: [640, 480],
        data: &[5; 99],
    };
    assert_eq!(Presentation::parse(&p.write(&System).unwrap()).unwrap(), p);
    let metafile = Presentation { format: Format::Standard(3), target: None, ..p.clone() };
    let b = metafile.write(&System).unwrap();
    assert_eq!(Presentation::parse(&b).unwrap(), metafile);
    let bitmap = Presentation { format: Format::Standard(2), ..p };
    assert_eq!(Presentation::parse(&bitmap.write(&System).unwrap()).unwrap_err(), hr::DV_E_CLIPFORMAT);
    assert_eq!(presentation_name(7).to_vec(), w("\u{2}OlePres007"));
}

/// Any prefix and any changed byte is an answer, never a panic or a read
/// past the end.
#[test]
fn damaged_streams_are_answered() {
    let name = w("Ledger rows");
    let link = Link { absolute: Some(&[9; 20]), ..Link::default() };
    let samples = [
        comp_obj(&Format::Named(b"Ledger rows"), &Format::Named(&name), "Ledger.Page.1"),
        Ole { flags: FLAG_LINK, link: Some(link), ..Ole::default() }.write(&System).unwrap().to_vec(),
        Presentation {
            format: Format::Named(b"Ledger rows"),
            target: Some(&[1; 9]),
            aspect: 1,
            lindex: -1,
            advf: 0,
            extent: [1, 1],
            data: &[5; 30],
        }
        .write(&System)
        .unwrap()
        .to_vec(),
    ];
    let parse = |b: &[u8]| {
        let _ = CompObj::parse(&System, b);
        let _ = Ole::parse(b);
        let _ = Presentation::parse(b);
    };
    for s in &samples {
        for n in 0..s.len() {
            parse(&s[..n]);
            for v in [0, 1, 0x7F, 0x80, 0xFF] {
                let mut b = s.clone();
                b[n] = v;
                parse(&b);
            }
        }
    }
}
