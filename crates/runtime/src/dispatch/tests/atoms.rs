//! M11 (D862): window-bridge operation 120, ATOM, through the gate's
//! decoding: the local and global tables, integer atoms, names, bad
//! pointers and the global table shared with window properties (D378).
use super::*;
use guest_mem::GuestPtr;
use nt_types::window::{self as op, WindowCall, WindowResult, atom as sel};

/// The bridge's value and Win32 error for `args`.
fn bridge(t: &T, args: &[u64]) -> (u64, u32) {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut call = WindowCall::default();
    call.args[..args.len()].copy_from_slice(args);
    t.mem.write_pod(GuestPtr::new(at), &call).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(op::ATOM), at, out])), NtStatus::SUCCESS);
    let r = t.mem.read_pod(GuestPtr::<WindowResult>::new(out)).unwrap();
    (r.value, r.error)
}

/// `s` as UTF-16 at +0x800; its address and length.
fn text(t: &T, s: &str) -> [u64; 2] {
    let at = t.page + 0x800;
    let b: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
    t.mem.write(at, &b).unwrap();
    [at, b.len() as u64 / 2]
}

/// The name NAME writes at +0xA00.
fn name(t: &T, table: u64, atom: u64) -> Result<String, u32> {
    let buf = t.page + 0xA00;
    match bridge(t, &[sel::NAME, table, atom, buf]) {
        (n, 0) => {
            let b = t.mem.read_vec(buf, 2 * n as usize + 2).unwrap();
            let u: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            assert_eq!(u[n as usize], 0, "a NUL follows");
            Ok(String::from_utf16(&u[..n as usize]).unwrap())
        }
        (_, e) => Err(e),
    }
}

#[test]
fn atoms_are_counted_per_table_and_global_ones_name_properties() {
    let t = T::new("window-atoms");
    let [p, n] = text(&t, "MfcAtom");
    let (g, e) = bridge(&t, &[sel::ADD, sel::GLOBAL, p, n]);
    assert_eq!((g & 0xC000, e), (0xC000, 0));
    assert_eq!(name(&t, sel::GLOBAL, g), Ok("MfcAtom".into()));
    // The local table is another table.
    assert_eq!(bridge(&t, &[sel::FIND, sel::LOCAL, p, n]), (0, 2));
    let (l, _) = bridge(&t, &[sel::ADD, sel::LOCAL, p, n]);
    assert_eq!(name(&t, sel::LOCAL, l), Ok("MfcAtom".into()));
    // Case aside, the same atom; two references, then gone.
    let [p2, n2] = text(&t, "MFCATOM");
    assert_eq!(bridge(&t, &[sel::ADD, sel::GLOBAL, p2, n2]), (g, 0));
    assert_eq!(bridge(&t, &[sel::DELETE, sel::GLOBAL, g]), (0, 0));
    assert_eq!(bridge(&t, &[sel::FIND, sel::GLOBAL, p2, n2]), (g, 0));
    assert_eq!(bridge(&t, &[sel::DELETE, sel::GLOBAL, g]), (0, 0));
    assert_eq!(bridge(&t, &[sel::FIND, sel::GLOBAL, p2, n2]), (0, 2));
    assert_eq!(bridge(&t, &[sel::DELETE, sel::GLOBAL, g]), (0, 6));
    assert_eq!(name(&t, sel::GLOBAL, g), Err(6));
    // Integer atoms: "#1234", MAKEINTATOM, their names.
    let [p3, n3] = text(&t, "#1234");
    assert_eq!(bridge(&t, &[sel::ADD, sel::LOCAL, p3, n3]), (1234, 0));
    assert_eq!(bridge(&t, &[sel::ADD, sel::GLOBAL, 0x10]), (0x10, 0));
    assert_eq!(bridge(&t, &[sel::ADD, sel::GLOBAL, 0]), (0, 87));
    assert_eq!(bridge(&t, &[sel::DELETE, sel::GLOBAL, 1234]), (0, 0));
    assert_eq!(name(&t, sel::GLOBAL, 1234), Ok("#1234".into()));
    assert_eq!(name(&t, sel::LOCAL, 0), Err(87));
    // Bad arguments: a table, a selector, a name pointer, a buffer.
    assert_eq!(bridge(&t, &[sel::ADD, 2, p, n]), (0, 87));
    assert_eq!(bridge(&t, &[9, sel::LOCAL]), (0, 87));
    assert_eq!(bridge(&t, &[sel::ADD, sel::LOCAL, 0xdead_0000, 4]), (0, 998));
    assert_eq!(bridge(&t, &[sel::NAME, sel::LOCAL, l, 0xdead_0000]), (0, 998));
    // A property's name is a global atom (D378), and never removed.
    let [p4, n4] = text(&t, "Prop");
    lock(&t.rt.windows).windows.set_prop(0x1_0010, 0x1_0010, &nt_layer::windows::PropName::Text(w("Prop")), 5).unwrap();
    let (a, e) = bridge(&t, &[sel::FIND, sel::GLOBAL, p4, n4]);
    assert_eq!(e, 0);
    assert_eq!(bridge(&t, &[sel::DELETE, sel::GLOBAL, a]), (0, 0));
    assert_eq!(bridge(&t, &[sel::FIND, sel::GLOBAL, p4, n4]), (a, 0));
    assert_eq!(bridge(&t, &[sel::FIND, sel::LOCAL, p4, n4]), (0, 2));
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
