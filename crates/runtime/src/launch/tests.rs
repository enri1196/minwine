//! D278's creation-flag table and the exec error mapping.

use nt_types::NtStatus;
use nt_types::layout::create_process as cp;

use super::{attaches, check_flags, exec_status, has_pe_signature};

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
fn a_child_attaches_to_its_creators_console_without_a_console_flag() {
    // D651 item 1; the three console flags keep D280's and D328's handling.
    for f in [0, cp::CREATE_SUSPENDED, 0x200, cp::CREATE_UNICODE_ENVIRONMENT] {
        assert!(attaches(f), "{f:#x}");
    }
    for f in [cp::CREATE_NEW_CONSOLE, cp::DETACHED_PROCESS, cp::CREATE_NO_WINDOW, cp::CREATE_NO_WINDOW | 0x200] {
        assert!(!attaches(f), "{f:#x}");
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

/// D328's table, as Windows Server 2025 answered probe run 43875426758.
#[test]
fn the_standard_handle_rules() {
    use super::{Std, std_plan};
    use nt_abi::local::CreateProcess;
    use nt_types::Handle;
    let req = |startup_flags: u32, creation_flags: u32, std: [u64; 3]| CreateProcess {
        block: guest_mem::GuestPtr::new(0x1000),
        image: Vec::new(),
        command_line: Vec::new(),
        environment: vec![0, 0],
        current_directory: Vec::new(),
        creation_flags,
        startup_flags,
        flags: 0,
        handle_list: None,
        std_handles: std.map(Handle),
        pseudoconsole: None,
        runtime_data: None,
    };
    const USE: u32 = cp::STARTF_USESTDHANDLES;
    let v = [0, 0x24, 0x28];
    // STARTF_USESTDHANDLES: the values as they are, or NULL without
    // inheritance; DETACHED_PROCESS does not change that.
    assert_eq!(std_plan(&req(USE, 0, v), true), [Std::Null, Std::Value(0x24), Std::Value(0x28)]);
    assert_eq!(std_plan(&req(USE, 0, v), false), [Std::Null; 3]);
    assert_eq!(std_plan(&req(USE, cp::DETACHED_PROCESS, v), true), [Std::Null, Std::Value(0x24), Std::Value(0x28)]);
    // The creator's handles: as they are, or duplicated; NULL stays NULL.
    assert_eq!(std_plan(&req(0, 0, v), true), [Std::Null, Std::Value(0x24), Std::Value(0x28)]);
    assert_eq!(std_plan(&req(0, 0, v), false), [Std::Null, Std::Duplicate(Handle(0x24)), Std::Duplicate(Handle(0x28))]);
    // DETACHED_PROCESS: NULL; a new console (hidden or not): NULL, which
    // the child's new console fills with its own handles (D655 item 1).
    assert_eq!(std_plan(&req(0, cp::DETACHED_PROCESS, v), true), [Std::Null; 3]);
    assert_eq!(std_plan(&req(0, cp::CREATE_NEW_CONSOLE, v), false), [Std::Null; 3]);
    assert_eq!(std_plan(&req(0, cp::CREATE_NO_WINDOW, v), true), [Std::Null; 3]);
    // CREATE_NO_WINDOW with DETACHED_PROCESS is detached: NULL too.
    assert_eq!(std_plan(&req(0, cp::CREATE_NO_WINDOW | cp::DETACHED_PROCESS, v), true), [Std::Null; 3]);
}

/// D655 item 1: which children attach to their creator's console, which
/// get a new one, and which new ones are windowless (output mode 0x3).
#[test]
fn the_console_a_child_gets() {
    use super::{attaches, new_console, new_console_without_window};
    for (flags, attach, new, no_window) in [
        (0, true, false, false),
        (cp::CREATE_NEW_PROCESS_GROUP, true, false, false),
        (cp::CREATE_SUSPENDED, true, false, false),
        (cp::DETACHED_PROCESS, false, false, false),
        (cp::CREATE_NEW_CONSOLE, false, true, false),
        (cp::CREATE_NO_WINDOW, false, true, true),
        (cp::CREATE_NO_WINDOW | cp::CREATE_NEW_CONSOLE, false, true, false),
        (cp::CREATE_NO_WINDOW | cp::DETACHED_PROCESS, false, false, true),
        (cp::CREATE_NEW_CONSOLE | cp::CREATE_NEW_PROCESS_GROUP, false, true, false),
    ] {
        assert_eq!(attaches(flags), attach, "{flags:#x}");
        assert_eq!(new_console(flags), new, "{flags:#x}");
        if new {
            assert_eq!(new_console_without_window(flags), no_window, "{flags:#x}");
        }
    }
}
