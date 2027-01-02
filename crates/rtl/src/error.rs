//! `RtlNtStatusToDosError`: NTSTATUS to Win32 error codes.
//!
//! The mapping is Windows' for the statuses this project returns, plus
//! the common ones programs test for; every entry is compared with the
//! oracle by `ntdll_rtl`, `m11_b_p08_acl` and `k32_file_mapping_probe` (the latter also
//! checked against the recorded Windows probe, D174). Customer statuses (bit 29)
//! come back unchanged, and statuses not in the table give
//! `ERROR_MR_MID_NOT_FOUND`, as on Windows.

/// `ERROR_MR_MID_NOT_FOUND`: no Win32 code for that status.
pub const ERROR_MR_MID_NOT_FOUND: u32 = 317;

/// (NTSTATUS, Win32 error), sorted by status.
const TABLE: &[(u32, u32)] = &[
    (0x0000_0000, 0),           // SUCCESS
    (0x0000_0102, 1460),        // TIMEOUT -> ERROR_TIMEOUT
    (0x0000_0103, 997),         // PENDING -> ERROR_IO_PENDING
    (0x0000_0105, 234),         // MORE_ENTRIES -> ERROR_MORE_DATA (D1308)
    (0x0000_0106, 1300),        // NOT_ALL_ASSIGNED (D1301)
    (0x0000_0107, 1301),        // SOME_NOT_MAPPED
    (0x0000_010B, 745),         // NOTIFY_CLEANUP -> ERROR_NOTIFY_CLEANUP (D297)
    (0x0000_010C, 1022),        // NOTIFY_ENUM_DIR -> ERROR_NOTIFY_ENUM_DIR (D297)
    (0x4000_0000, 698),         // OBJECT_NAME_EXISTS
    (0x4000_0003, 700),         // IMAGE_NOT_AT_BASE -> ERROR_IMAGE_NOT_AT_BASE (D445)
    (0x4000_000E, 706),         // IMAGE_MACHINE_TYPE_MISMATCH -> ERROR_IMAGE_MACHINE_TYPE_MISMATCH
    (0x8000_0002, 998),         // DATATYPE_MISALIGNMENT -> ERROR_NOACCESS
    (0x8000_0005, 234),         // BUFFER_OVERFLOW -> ERROR_MORE_DATA
    (0x8000_0006, 18),          // NO_MORE_FILES
    (0x8000_000D, 299),         // PARTIAL_COPY -> ERROR_PARTIAL_COPY
    (0x8000_0013, 254),         // INVALID_EA_NAME (D1413, from the names)
    (0x8000_0014, 255),         // EA_LIST_INCONSISTENT (D1413, from the names)
    (0x8000_001A, 259),         // NO_MORE_ENTRIES -> ERROR_NO_MORE_ITEMS
    (0xC000_0001, 31),          // UNSUCCESSFUL -> ERROR_GEN_FAILURE
    (0xC000_0002, 1),           // NOT_IMPLEMENTED -> ERROR_INVALID_FUNCTION
    (0xC000_0003, 87),          // INVALID_INFO_CLASS -> ERROR_INVALID_PARAMETER
    (0xC000_0004, 24),          // INFO_LENGTH_MISMATCH -> ERROR_BAD_LENGTH
    (0xC000_0005, 998),         // ACCESS_VIOLATION -> ERROR_NOACCESS
    (0xC000_0006, 999),         // IN_PAGE_ERROR -> ERROR_SWAPERROR
    (0xC000_0008, 6),           // INVALID_HANDLE
    (0xC000_000B, 87),          // INVALID_CID
    (0xC000_000D, 87),          // INVALID_PARAMETER
    (0xC000_000E, 433),         // NO_SUCH_DEVICE
    (0xC000_000F, 2),           // NO_SUCH_FILE -> ERROR_FILE_NOT_FOUND
    (0xC000_0010, 1),           // INVALID_DEVICE_REQUEST -> ERROR_INVALID_FUNCTION
    (0xC000_0011, 38),          // END_OF_FILE -> ERROR_HANDLE_EOF
    (0xC000_0017, 8),           // NO_MEMORY -> ERROR_NOT_ENOUGH_MEMORY
    (0xC000_0018, 487),         // CONFLICTING_ADDRESSES -> ERROR_INVALID_ADDRESS
    (0xC000_0019, 487),         // NOT_MAPPED_VIEW -> ERROR_INVALID_ADDRESS
    (0xC000_001A, 87),          // UNABLE_TO_FREE_VM
    (0xC000_001B, 87),          // UNABLE_TO_DELETE_SECTION
    (0xC000_001D, 0xC000_001D), // ILLEGAL_INSTRUCTION: unchanged
    (0xC000_001F, 5),           // INVALID_VIEW_SIZE -> ERROR_ACCESS_DENIED
    (0xC000_0020, 193),         // INVALID_FILE_FOR_SECTION -> ERROR_BAD_EXE_FORMAT
    (0xC000_0022, 5),           // ACCESS_DENIED
    (0xC000_0023, 122),         // BUFFER_TOO_SMALL -> ERROR_INSUFFICIENT_BUFFER
    (0xC000_0024, 6),           // OBJECT_TYPE_MISMATCH -> ERROR_INVALID_HANDLE
    (0xC000_002A, 158),         // NOT_LOCKED -> ERROR_NOT_LOCKED
    (0xC000_002D, 487),         // NOT_COMMITTED -> ERROR_INVALID_ADDRESS
    (0xC000_0030, 87),          // INVALID_PARAMETER_MIX
    (0xC000_0033, 123),         // OBJECT_NAME_INVALID -> ERROR_INVALID_NAME
    (0xC000_0034, 2),           // OBJECT_NAME_NOT_FOUND -> ERROR_FILE_NOT_FOUND
    (0xC000_0035, 183),         // OBJECT_NAME_COLLISION -> ERROR_ALREADY_EXISTS
    (0xC000_0039, 161),         // OBJECT_PATH_INVALID -> ERROR_BAD_PATHNAME
    (0xC000_003A, 3),           // OBJECT_PATH_NOT_FOUND -> ERROR_PATH_NOT_FOUND
    (0xC000_003B, 161),         // OBJECT_PATH_SYNTAX_BAD -> ERROR_BAD_PATHNAME
    (0xC000_0040, 8),           // SECTION_TOO_BIG -> ERROR_NOT_ENOUGH_MEMORY
    (0xC000_0043, 32),          // SHARING_VIOLATION
    (0xC000_0045, 87),          // INVALID_PAGE_PROTECTION -> ERROR_INVALID_PARAMETER
    (0xC000_0046, 288),         // MUTANT_NOT_OWNED -> ERROR_NOT_OWNER
    (0xC000_0047, 298),         // SEMAPHORE_LIMIT_EXCEEDED -> ERROR_TOO_MANY_POSTS
    (0xC000_0048, 87),          // PORT_ALREADY_SET -> ERROR_INVALID_PARAMETER (D1326)
    (0xC000_004A, 156),         // SUSPEND_COUNT_EXCEEDED -> ERROR_SIGNAL_REFUSED
    (0xC000_004B, 5),           // THREAD_IS_TERMINATING -> ERROR_ACCESS_DENIED
    (0xC000_004E, 87),          // SECTION_PROTECTION -> ERROR_INVALID_PARAMETER
    (0xC000_004F, 282),         // EAS_NOT_SUPPORTED (D1413, from the names)
    (0xC000_0050, 255),         // EA_TOO_LARGE -> ERROR_EA_LIST_INCONSISTENT (D1413)
    (0xC000_0054, 33),          // FILE_LOCK_CONFLICT -> ERROR_LOCK_VIOLATION
    (0xC000_0055, 33),          // LOCK_NOT_GRANTED -> ERROR_LOCK_VIOLATION
    (0xC000_0056, 5),           // DELETE_PENDING -> ERROR_ACCESS_DENIED
    (0xC000_0058, 1305),        // UNKNOWN_REVISION (D1281)
    (0xC000_0059, 1306),        // REVISION_MISMATCH
    (0xC000_005A, 1307),        // INVALID_OWNER -> ERROR_INVALID_OWNER (D844)
    (0xC000_005B, 1308),        // INVALID_PRIMARY_GROUP (D1281)
    (0xC000_005C, 1309),        // NO_IMPERSONATION_TOKEN (D909)
    (0xC000_005D, 1310),        // CANT_DISABLE_MANDATORY (D1301, inferred from the names)
    (0xC000_005F, 1312),        // NO_SUCH_LOGON_SESSION (D1327)
    (0xC000_0060, 1313),        // NO_SUCH_PRIVILEGE (D1281)
    (0xC000_0061, 1314),        // PRIVILEGE_NOT_HELD
    (0xC000_0073, 1332),        // NONE_MAPPED (D1308)
    (0xC000_0077, 1336),        // INVALID_ACL -> ERROR_INVALID_ACL (D307)
    (0xC000_0078, 1337),        // INVALID_SID -> ERROR_INVALID_SID (D307)
    (0xC000_0079, 1338),        // INVALID_SECURITY_DESCR -> ERROR_INVALID_SECURITY_DESCR (D307)
    (0xC000_007A, 127),         // PROCEDURE_NOT_FOUND -> ERROR_PROC_NOT_FOUND
    (0xC000_007B, 193),         // INVALID_IMAGE_FORMAT -> ERROR_BAD_EXE_FORMAT
    (0xC000_007C, 1008),        // NO_TOKEN -> ERROR_NO_TOKEN (D909)
    (0xC000_007D, 1340),        // BAD_INHERITANCE_ACL (D1281)
    (0xC000_007E, 158),         // RANGE_NOT_LOCKED -> ERROR_NOT_LOCKED
    (0xC000_007F, 112),         // DISK_FULL
    (0xC000_0086, 154),         // INVALID_VOLUME_LABEL -> ERROR_LABEL_TOO_LONG (D1304, inferred from the names)
    (0xC000_0088, 487),         // NOT_MAPPED_DATA -> ERROR_INVALID_ADDRESS
    (0xC000_0089, 1812),        // RESOURCE_DATA_NOT_FOUND
    (0xC000_008A, 1813),        // RESOURCE_TYPE_NOT_FOUND
    (0xC000_008B, 1814),        // RESOURCE_NAME_NOT_FOUND
    (0xC000_0094, 0xC000_0094), // INTEGER_DIVIDE_BY_ZERO: unchanged
    (0xC000_0095, 534),         // INTEGER_OVERFLOW -> ERROR_ARITHMETIC_OVERFLOW (D1417)
    (0xC000_0098, 1006),        // FILE_INVALID -> ERROR_FILE_INVALID (D313)
    (0xC000_0099, 1344),        // ALLOTTED_SPACE_EXCEEDED (D1281)
    (0xC000_009A, 1450),        // INSUFFICIENT_RESOURCES -> ERROR_NO_SYSTEM_RESOURCES
    (0xC000_009D, 1167),        // DEVICE_NOT_CONNECTED (D1412, inferred from the names)
    (0xC000_009F, 487),         // FREE_VM_NOT_AT_BASE -> ERROR_INVALID_ADDRESS
    (0xC000_00A0, 487),         // MEMORY_NOT_ALLOCATED -> ERROR_INVALID_ADDRESS
    (0xC000_00A1, 1453),        // WORKING_SET_QUOTA -> ERROR_WORKING_SET_QUOTA
    (0xC000_00A3, 21),          // DEVICE_NOT_READY -> ERROR_NOT_READY (D294)
    (0xC000_00A4, 1345),        // INVALID_GROUP_ATTRIBUTES (D1281)
    (0xC000_00A5, 1346),        // BAD_IMPERSONATION_LEVEL (D909)
    (0xC000_00A6, 1347),        // CANT_OPEN_ANONYMOUS (D909)
    (0xC000_00A8, 1349),        // BAD_TOKEN_TYPE (D909)
    (0xC000_00AB, 231),         // INSTANCE_NOT_AVAILABLE -> ERROR_PIPE_BUSY (observed, D284)
    (0xC000_00AC, 231),         // PIPE_NOT_AVAILABLE -> ERROR_PIPE_BUSY
    (0xC000_00AD, 230),         // INVALID_PIPE_STATE -> ERROR_BAD_PIPE (observed, D284)
    (0xC000_00AE, 231),         // PIPE_BUSY -> ERROR_PIPE_BUSY (observed, D284)
    (0xC000_00AF, 1),           // ILLEGAL_FUNCTION -> ERROR_INVALID_FUNCTION (observed, D284)
    (0xC000_00B0, 233),         // PIPE_DISCONNECTED -> ERROR_PIPE_NOT_CONNECTED (observed, D284)
    (0xC000_00B1, 232),         // PIPE_CLOSING -> ERROR_NO_DATA (observed, D282)
    (0xC000_00B2, 535),         // PIPE_CONNECTED -> ERROR_PIPE_CONNECTED (observed, D284)
    (0xC000_00B3, 536),         // PIPE_LISTENING -> ERROR_PIPE_LISTENING (observed, D284)
    (0xC000_00B5, 121),         // IO_TIMEOUT -> ERROR_SEM_TIMEOUT (observed, D284)
    (0xC000_00BA, 5),           // FILE_IS_A_DIRECTORY -> ERROR_ACCESS_DENIED
    (0xC000_00BB, 50),          // NOT_SUPPORTED
    (0xC000_00CD, 68),          // TOO_MANY_NAMES (D1308)
    (0xC000_00D4, 17),          // NOT_SAME_DEVICE
    (0xC000_00D9, 232),         // PIPE_EMPTY -> ERROR_NO_DATA (observed, D282)
    (0xC000_00DB, 555),         // CANT_TERMINATE_SELF -> ERROR_CANT_TERMINATE_SELF
    (0xC000_00E4, 1358),        // INTERNAL_DB_CORRUPTION (D1308)
    (0xC000_00E5, 1359),        // INTERNAL_ERROR
    (0xC000_00E6, 1360),        // GENERIC_NOT_MAPPED (D909)
    (0xC000_00E7, 1361),        // BAD_DESCRIPTOR_FORMAT (D1281)
    (0xC000_00EF, 87),          // INVALID_PARAMETER_1
    (0xC000_00F0, 87),
    (0xC000_00F1, 87),
    (0xC000_00F2, 87),
    (0xC000_00F3, 87),
    (0xC000_00F4, 87),
    (0xC000_00F5, 87),
    (0xC000_00F6, 87),
    (0xC000_00F7, 87),
    (0xC000_00F8, 87),
    (0xC000_00F9, 87),
    (0xC000_00FA, 87),    // INVALID_PARAMETER_12
    (0xC000_00FD, 1001),  // STACK_OVERFLOW
    (0xC000_0100, 203),   // VARIABLE_NOT_FOUND -> ERROR_ENVVAR_NOT_FOUND
    (0xC000_0101, 145),   // DIRECTORY_NOT_EMPTY -> ERROR_DIR_NOT_EMPTY
    (0xC000_0103, 267),   // NOT_A_DIRECTORY -> ERROR_DIRECTORY
    (0xC000_0106, 206),   // NAME_TOO_LONG -> ERROR_FILENAME_EXCED_RANGE
    (0xC000_010A, 5),     // PROCESS_IS_TERMINATING -> ERROR_ACCESS_DENIED
    (0xC000_010D, 1368),  // CANNOT_IMPERSONATE -> ERROR_CANNOT_IMPERSONATE (D1281)
    (0xC000_011E, 1006),  // MAPPED_FILE_SIZE_ZERO -> ERROR_FILE_INVALID
    (0xC000_011F, 4),     // TOO_MANY_OPENED_FILES
    (0xC000_0120, 995),   // CANCELLED -> ERROR_OPERATION_ABORTED
    (0xC000_0121, 5),     // CANNOT_DELETE -> ERROR_ACCESS_DENIED
    (0xC000_0123, 5),     // FILE_DELETED -> ERROR_ACCESS_DENIED
    (0xC000_0128, 38),    // FILE_CLOSED -> ERROR_HANDLE_EOF (D1401)
    (0xC000_0129, 565),   // TOO_MANY_THREADS -> ERROR_TOO_MANY_THREADS
    (0xC000_012F, 216),   // INVALID_IMAGE_NOT_MZ -> ERROR_EXE_MACHINE_TYPE_MISMATCH (D281)
    (0xC000_0135, 126),   // DLL_NOT_FOUND -> ERROR_MOD_NOT_FOUND
    (0xC000_0138, 182),   // ORDINAL_NOT_FOUND -> ERROR_INVALID_ORDINAL
    (0xC000_0139, 127),   // ENTRYPOINT_NOT_FOUND -> ERROR_PROC_NOT_FOUND
    (0xC000_013B, 64),    // LOCAL_DISCONNECT -> ERROR_NETNAME_DELETED (D1657, with the other ends of a
    (0xC000_013C, 64),    // REMOTE_DISCONNECT; connection, inferred from the names)
    (0xC000_0141, 59),    // INVALID_ADDRESS -> ERROR_UNEXP_NET_ERR
    (0xC000_0142, 1114),  // DLL_INIT_FAILED
    (0xC000_014B, 109),   // PIPE_BROKEN -> ERROR_BROKEN_PIPE
    (0xC000_014C, 1015),  // REGISTRY_CORRUPT -> ERROR_BADDB (D307)
    (0xC000_014D, 1016),  // REGISTRY_IO_FAILED -> ERROR_REGISTRY_IO_FAILED (D307)
    (0xC000_015C, 1017),  // NOT_REGISTRY_FILE -> ERROR_NOT_REGISTRY_FILE (D307)
    (0xC000_017C, 1018),  // KEY_DELETED -> ERROR_KEY_DELETED (D307)
    (0xC000_017E, 1389),  // TOO_MANY_SIDS (D1308)
    (0xC000_0180, 1020),  // KEY_HAS_CHILDREN -> ERROR_KEY_HAS_CHILDREN (D307)
    (0xC000_0181, 1021),  // CHILD_MUST_BE_VOLATILE (D307)
    (0xC000_0185, 1117),  // IO_DEVICE_ERROR
    (0xC000_0191, 587),   // MUTANT_LIMIT_EXCEEDED -> ERROR_MUTANT_LIMIT_EXCEEDED
    (0xC000_01A1, 307),   // INVALID_LOCK_RANGE
    (0xC000_0204, 1815),  // RESOURCE_LANG_NOT_FOUND
    (0xC000_0206, 1784),  // INVALID_BUFFER_SIZE -> ERROR_INVALID_USER_BUFFER (D942)
    (0xC000_020C, 64),    // CONNECTION_DISCONNECTED
    (0xC000_020D, 64),    // CONNECTION_RESET
    (0xC000_0220, 1132),  // MAPPED_ALIGNMENT
    (0xC000_0225, 1168),  // NOT_FOUND
    (0xC000_0235, 6),     // HANDLE_NOT_CLOSABLE -> ERROR_INVALID_HANDLE
    (0xC000_0236, 1225),  // CONNECTION_REFUSED
    (0xC000_023C, 1231),  // NETWORK_UNREACHABLE
    (0xC000_023D, 1232),  // HOST_UNREACHABLE
    (0xC000_023F, 1234),  // PORT_UNREACHABLE
    (0xC000_0241, 1236),  // CONNECTION_ABORTED
    (0xC000_0243, 1224),  // USER_MAPPED_FILE
    (0xC000_0264, 288),   // RESOURCE_NOT_OWNED -> ERROR_NOT_OWNER
    (0xC000_0275, 4390),  // NOT_A_REPARSE_POINT (D302)
    (0xC000_0276, 4393),  // IO_REPARSE_TAG_INVALID -> ERROR_REPARSE_TAG_INVALID (D833)
    (0xC000_0277, 4394),  // IO_REPARSE_TAG_MISMATCH -> ERROR_REPARSE_TAG_MISMATCH (D1304, inferred from the names)
    (0xC000_0278, 4392),  // IO_REPARSE_DATA_INVALID -> ERROR_INVALID_REPARSE_DATA (D833)
    (0xC000_02B3, 629),   // CANT_ENABLE_DENY_ONLY (D1301, inferred from the names)
    (0xC000_0353, 642),   // PORT_NOT_SET (D1326, inferred from the names)
    (0xC000_0354, 1284),  // DEBUGGER_INACTIVE (D1326, inferred from the names)
    (0xC000_0446, 1299),  // INVALID_LABEL (D1301, inferred from the names)
    (0xC000_050B, 4395),  // REPARSE_POINT_ENCOUNTERED (D1120, inferred from the names)
    (0xC000_0716, 123),   // INVALID_IDN_NORMALIZATION -> ERROR_INVALID_NAME (D1116, inferred)
    (0xC000_0717, 1113),  // NO_UNICODE_TRANSLATION -> ERROR_NO_UNICODE_TRANSLATION (D1116, inferred)
    (0xC002_0017, 1722),  // RPC_NT_SERVER_UNAVAILABLE -> RPC_S_SERVER_UNAVAILABLE (D1308)
    (0xC00B_0001, 15100), // MUI_FILE_NOT_FOUND (D668, run r2 of m9_mui_probe)
    (0xC00B_0002, 15101), // MUI_INVALID_FILE ([MS-ERREF])
    (0xC00B_0006, 15105), // MUI_FILE_NOT_LOADED (D668, run r2 of m9_mui_probe)
    (0xC015_0001, 14000), // SXS_SECTION_NOT_FOUND (D315)
    (0xC015_0002, 14001), // SXS_CANT_GEN_ACTCTX (D314, D315)
    (0xC015_0003, 14002), // SXS_INVALID_ACTCTXDATA_FORMAT (D315)
    (0xC015_0008, 14007), // SXS_KEY_NOT_FOUND (D315, run r2)
    (0xC015_000F, 14084), // SXS_EARLY_DEACTIVATION (D315)
    (0xC015_0010, 14085), // SXS_INVALID_DEACTIVATION (D315)
    (0xC019_0002, 6700),  // INVALID_TRANSACTION -> ERROR_INVALID_TRANSACTION (D307)
];

/// The Win32 error for `status`.
pub fn dos_error(status: u32) -> u32 {
    if status & 0x2000_0000 != 0 {
        return status;
    }
    // NTSTATUS values that wrap a Win32 error (FACILITY_WIN32, as warning
    // or error) carry it in the low word.
    if status & 0x3FFF_0000 == 0x0007_0000 && status & 0x8000_0000 != 0 {
        return status & 0xFFFF;
    }
    match TABLE.binary_search_by_key(&status, |&(s, _)| s) {
        Ok(i) => TABLE[i].1,
        Err(_) => ERROR_MR_MID_NOT_FOUND,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted() {
        assert!(TABLE.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn mappings() {
        assert_eq!(dos_error(0), 0);
        assert_eq!(dos_error(0xC000_0034), 2);
        assert_eq!(dos_error(0xC000_003A), 3);
        assert_eq!(dos_error(0xC000_0022), 5);
        assert_eq!(dos_error(0xC000_012F), 216, "a non-image file (D281)");
        assert_eq!(dos_error(0xC000_00A3), 21, "an unusable share catalog (D294)");
        assert_eq!(dos_error(0xC000_0278), 4392, "an empty symlink target (D833)");
        assert_eq!(dos_error(0xC000_009D), 1167, "a serial port that is gone (D1412)");
        assert_eq!(dos_error(0xC000_0056), 5, "a delete pending (D292)");
        assert_eq!(dos_error(0xC000_0095), 534, "more than there can be (D1417)");
        assert_eq!(dos_error(0xC000_005D), 1310, "a mandatory group disabled (D1301)");
        assert_eq!(dos_error(0xC000_005F), 1312, "no linked token (D1327)");
        assert_eq!(dos_error(0xC000_0048), 87, "a debugger already (D1326)");
        assert_eq!(dos_error(0xC000_0353), 642, "no debugger (D1326)");
        assert_eq!(dos_error(0xC000_02B3), 629, "a deny-only group enabled (D1301)");
        assert_eq!(dos_error(0xC000_0128), 38, "a mailslot whose server went (D1401)");
        assert_eq!(dos_error(0xC000_020D), 64, "a connection that was reset (D1657)");
        assert_eq!(dos_error(0x8000_0014), 255, "a wrong list of extended attributes (D1413)");
        assert_eq!(dos_error(0x0000_010B), 745, "a notify request cleaned up (D297)");
        assert_eq!(dos_error(0x0000_010C), 1022, "a notify overflow (D297)");
        assert_eq!(dos_error(0xC007_0005), 5, "FACILITY_WIN32 error");
        assert_eq!(dos_error(0x8007_0057), 87, "FACILITY_WIN32 warning");
        assert_eq!(dos_error(0xC015_0002), 14001, "a context that cannot be generated (D314)");
        assert_eq!(dos_error(0xC00B_0001), 15100, "no satellite (m9_mui_probe r2)");
        assert_eq!(dos_error(0xC00B_0006), 15105, "a satellite not loaded (m9_mui_probe r2)");
        assert_eq!(dos_error(0xC015_0008), 14007, "a key not in the context (D315, run r2)");
        assert_eq!(dos_error(0xC007_3719), 14105, "a manifest too big, as FACILITY_WIN32 (D313)");
        assert_eq!(dos_error(0xC0FF_EE00), ERROR_MR_MID_NOT_FOUND);
        assert_eq!(dos_error(0xE000_0001), 0xE000_0001, "customer statuses pass through");
    }
}
