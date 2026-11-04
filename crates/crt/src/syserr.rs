//! The error texts and mappings behind msvcp140's `_Syserror_map` and
//! `_Winerror_map` (D169).
//!
//! - [`errc_message`]: the `std::errc` enumerator ([syserr], `xerrc.h`'s
//!   values, which are Microsoft's `errno` constants) whose value is `e`,
//!   with its underscores as spaces; "unknown error" otherwise. Microsoft's
//!   exact texts are open until observed (D169).
//! - [`winerror_to_errc`]: the Win32 errors (Microsoft Learn, "System Error
//!   Codes") whose meaning is a single POSIX condition, mapped to it; 0 ("no
//!   mapping") otherwise. Microsoft's table is open until observed.

/// `(value, enumerator)` of every `std::errc`, by value.
pub const ERRC: &[(i32, &str)] = &[
    (1, "operation_not_permitted"),
    (2, "no_such_file_or_directory"),
    (3, "no_such_process"),
    (4, "interrupted"),
    (5, "io_error"),
    (6, "no_such_device_or_address"),
    (7, "argument_list_too_long"),
    (8, "executable_format_error"),
    (9, "bad_file_descriptor"),
    (10, "no_child_process"),
    (11, "resource_unavailable_try_again"),
    (12, "not_enough_memory"),
    (13, "permission_denied"),
    (14, "bad_address"),
    (16, "device_or_resource_busy"),
    (17, "file_exists"),
    (18, "cross_device_link"),
    (19, "no_such_device"),
    (20, "not_a_directory"),
    (21, "is_a_directory"),
    (22, "invalid_argument"),
    (23, "too_many_files_open_in_system"),
    (24, "too_many_files_open"),
    (25, "inappropriate_io_control_operation"),
    (27, "file_too_large"),
    (28, "no_space_on_device"),
    (29, "invalid_seek"),
    (30, "read_only_file_system"),
    (31, "too_many_links"),
    (32, "broken_pipe"),
    (33, "argument_out_of_domain"),
    (34, "result_out_of_range"),
    (36, "resource_deadlock_would_occur"),
    (38, "filename_too_long"),
    (39, "no_lock_available"),
    (40, "function_not_supported"),
    (41, "directory_not_empty"),
    (42, "illegal_byte_sequence"),
    (100, "address_in_use"),
    (101, "address_not_available"),
    (102, "address_family_not_supported"),
    (103, "connection_already_in_progress"),
    (104, "bad_message"),
    (105, "operation_canceled"),
    (106, "connection_aborted"),
    (107, "connection_refused"),
    (108, "connection_reset"),
    (109, "destination_address_required"),
    (110, "host_unreachable"),
    (111, "identifier_removed"),
    (112, "operation_in_progress"),
    (113, "already_connected"),
    (114, "too_many_symbolic_link_levels"),
    (115, "message_size"),
    (116, "network_down"),
    (117, "network_reset"),
    (118, "network_unreachable"),
    (119, "no_buffer_space"),
    (121, "no_link"),
    (122, "no_message"),
    (123, "no_protocol_option"),
    (126, "not_connected"),
    (127, "state_not_recoverable"),
    (128, "not_a_socket"),
    (129, "not_supported"),
    (130, "operation_not_supported"),
    (132, "value_too_large"),
    (133, "owner_dead"),
    (134, "protocol_error"),
    (135, "protocol_not_supported"),
    (136, "wrong_protocol_type"),
    (138, "timed_out"),
    (139, "text_file_busy"),
    (140, "operation_would_block"),
];

/// The longest text [`errc_message`] writes.
pub const MESSAGE_MAX: usize = 40;

/// The text for `errc` value `e` into `out`; its length.
pub fn errc_message(e: i32, out: &mut [u8; MESSAGE_MAX]) -> usize {
    let name = ERRC.iter().find(|&&(v, _)| v == e).map(|&(_, n)| n).unwrap_or("unknown error");
    for (o, b) in out.iter_mut().zip(name.bytes()) {
        *o = if b == b'_' { b' ' } else { b };
    }
    name.len()
}

/// `(Win32 error, errc)`.
const WINERROR: &[(i32, i32)] = &[
    (2, 2),      // ERROR_FILE_NOT_FOUND: no_such_file_or_directory
    (3, 2),      // ERROR_PATH_NOT_FOUND
    (4, 24),     // ERROR_TOO_MANY_OPEN_FILES: too_many_files_open
    (5, 13),     // ERROR_ACCESS_DENIED: permission_denied
    (6, 9),      // ERROR_INVALID_HANDLE: bad_file_descriptor
    (8, 12),     // ERROR_NOT_ENOUGH_MEMORY: not_enough_memory
    (14, 12),    // ERROR_OUTOFMEMORY
    (15, 19),    // ERROR_INVALID_DRIVE: no_such_device
    (17, 18),    // ERROR_NOT_SAME_DEVICE: cross_device_link
    (19, 30),    // ERROR_WRITE_PROTECT: read_only_file_system
    (32, 13),    // ERROR_SHARING_VIOLATION: permission_denied
    (33, 39),    // ERROR_LOCK_VIOLATION: no_lock_available
    (39, 28),    // ERROR_HANDLE_DISK_FULL: no_space_on_device
    (50, 129),   // ERROR_NOT_SUPPORTED: not_supported
    (80, 17),    // ERROR_FILE_EXISTS: file_exists
    (87, 22),    // ERROR_INVALID_PARAMETER: invalid_argument
    (109, 32),   // ERROR_BROKEN_PIPE: broken_pipe
    (112, 28),   // ERROR_DISK_FULL
    (120, 40),   // ERROR_CALL_NOT_IMPLEMENTED: function_not_supported
    (145, 41),   // ERROR_DIR_NOT_EMPTY: directory_not_empty
    (170, 16),   // ERROR_BUSY: device_or_resource_busy
    (183, 17),   // ERROR_ALREADY_EXISTS
    (206, 38),   // ERROR_FILENAME_EXCED_RANGE: filename_too_long
    (267, 20),   // ERROR_DIRECTORY: not_a_directory
    (995, 105),  // ERROR_OPERATION_ABORTED: operation_canceled
    (998, 14),   // ERROR_NOACCESS: bad_address
    (1131, 36),  // ERROR_POSSIBLE_DEADLOCK: resource_deadlock_would_occur
    (1460, 138), // ERROR_TIMEOUT: timed_out
];

/// The `errc` of Win32 error `e`, or 0 when it has none.
pub fn winerror_to_errc(e: i32) -> i32 {
    WINERROR.iter().find(|&&(w, _)| w == e).map(|&(_, c)| c).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(e: i32) -> ([u8; MESSAGE_MAX], usize) {
        let mut b = [0u8; MESSAGE_MAX];
        let n = errc_message(e, &mut b);
        (b, n)
    }

    fn is(e: i32, want: &str) -> bool {
        let (b, n) = text(e);
        &b[..n] == want.as_bytes()
    }

    #[test]
    fn errc_texts_are_the_enumerator_names() {
        assert!(is(36, "resource deadlock would occur"));
        assert!(is(2, "no such file or directory"));
        assert!(is(140, "operation would block"));
        assert!(is(0, "unknown error"));
        assert!(is(15, "unknown error"));
        assert!(ERRC.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(ERRC.iter().all(|&(_, n)| n.len() <= MESSAGE_MAX));
    }

    #[test]
    fn win32_errors_map_to_their_condition() {
        assert_eq!(winerror_to_errc(2), 2);
        assert_eq!(winerror_to_errc(5), 13);
        assert_eq!(winerror_to_errc(0), 0);
        assert_eq!(winerror_to_errc(1), 0);
        assert!(WINERROR.iter().all(|&(_, c)| ERRC.iter().any(|&(v, _)| v == c)));
    }
}
