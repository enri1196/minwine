//! The debug object calls of D1326 from 32-bit code.

use super::tests::{OUT, mem, rd, tr};
use super::*;

#[test]
fn a_client_id_and_a_handle_have_their_x86_size() {
    let m = mem();
    m.write(OUT, &[8u32.to_le_bytes(), 12u32.to_le_bytes()].concat()).unwrap();
    let t = tr(Sysno::NtDebugContinue, &[4, OUT, 0x1_0002], &m).unwrap();
    assert_eq!(rd(&m, t.call.args[1], 16), [8u64.to_le_bytes(), 12u64.to_le_bytes()].concat());
    assert_eq!((t.call.args[0], t.call.args[2]), (4, 0x1_0002));
    // A pointer that cannot be read stays for the handler to refuse.
    let bad = tr(Sysno::NtDebugContinue, &[4, 0x100, 0x1_0002], &m).map(|t| t.call.args[1]);
    assert!(matches!(bad, Ok(0x100) | Err(NtStatus::ACCESS_VIOLATION)), "{bad:?}");

    let t = tr(Sysno::NtCreateDebugObject, &[OUT, 0x1F_000F, 0, 1], &m).unwrap();
    assert_ne!(t.call.args[0], OUT, "8 bytes do not fit there");
    // The event's form is ntdll's to make.
    let t = tr(Sysno::NtWaitForDebugEvent, &[4, 1, 0, OUT], &m).unwrap();
    assert_eq!(t.call.args[3], OUT);
}
