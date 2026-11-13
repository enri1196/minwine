//! D278's creation-flag table and the exec error mapping.

use nt_types::NtStatus;
use nt_types::layout::create_process as cp;

use super::{check_flags, exec_status, has_pe_signature};

#[test]
fn the_creation_flag_table() {
    // Supported, or accepted with no effect.
    for f in [
        0,
        cp::CREATE_SUSPENDED,
        cp::CREATE_UNICODE_ENVIRONMENT,
        cp::EXTENDED_STARTUPINFO_PRESENT,
        cp::CREATE_NO_WINDOW,
        cp::CREATE_NEW_CONSOLE,
        cp::DETACHED_PROCESS,
        0x200,       // CREATE_NEW_PROCESS_GROUP
        0x20 | 0x80, // two priority classes
        0x400_0000,  // CREATE_DEFAULT_ERROR_MODE
        0x100_0000,  // CREATE_BREAKAWAY_FROM_JOB
        0x1_0000,    // INHERIT_PARENT_AFFINITY
        0x1000_0000, // PROFILE_USER
    ] {
        assert_eq!(check_flags(f), Ok(()), "{f:#x}");
    }
    // Refused, before anything is created.
    for f in [cp::DEBUG_PROCESS, cp::DEBUG_ONLY_THIS_PROCESS, cp::CREATE_PROTECTED_PROCESS, cp::CREATE_SECURE_PROCESS] {
        assert_eq!(check_flags(f | cp::CREATE_SUSPENDED), Err(NtStatus::NOT_SUPPORTED), "{f:#x}");
    }
    // Conflicting console flags and unknown bits.
    assert_eq!(check_flags(cp::CREATE_NEW_CONSOLE | cp::DETACHED_PROCESS), Err(NtStatus::INVALID_PARAMETER));
    for bit in [0x2000, 0x2_0000, 0x10_0000, 0x20_0000, 0x80_0000] {
        assert_eq!(check_flags(bit), Err(NtStatus::INVALID_PARAMETER), "{bit:#x}");
    }
}

#[test]
fn exec_errors_map_to_creation_statuses() {
    assert_eq!(exec_status(2), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(exec_status(13), NtStatus::ACCESS_DENIED);
    assert_eq!(exec_status(8), NtStatus::UNSUCCESSFUL);
}

#[test]
fn a_pe_signature_is_found_only_where_e_lfanew_names_it() {
    // A header with the signature at 0x80, as native Windows probes build it.
    let mut pe = vec![0u8; 0x200];
    pe[0] = b'M';
    pe[1] = b'Z';
    pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    assert!(has_pe_signature(&pe));
    // MZ alone, text, and a short file: 216 on Windows.
    assert!(!has_pe_signature(b"MZ"));
    assert!(!has_pe_signature(b"not an image\r\n"));
    // MZ with e_lfanew 0, a huge e_lfanew, or no signature there.
    let mut zero = pe.clone();
    zero[0x3C..0x40].copy_from_slice(&0u32.to_le_bytes());
    assert!(!has_pe_signature(&zero));
    let mut huge = pe.clone();
    huge[0x3C..0x40].copy_from_slice(&0x7FFF_FF00u32.to_le_bytes());
    assert!(!has_pe_signature(&huge));
    let mut nosig = pe.clone();
    nosig[0x80..0x84].copy_from_slice(&[0; 4]);
    assert!(!has_pe_signature(&nosig));
}
