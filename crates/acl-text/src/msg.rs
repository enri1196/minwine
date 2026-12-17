//! icacls's texts (D951): the usage text and the system messages, as
//! native run 50122810967 printed them (English Windows Server 2025).

/// The usage text, one line per line, printed with CRLF line ends
/// (`usage-none` in run 50122810967, copied with its line ends dropped).
pub const USAGE: &str = include_str!("usage.txt");

/// The message of Win32 error `code`, for the codes the run showed.
/// Others are written as minwine's own `Error <code>.` (`limit
/// icacls-messages`: Windows takes the text from its message table).
pub fn error_text(code: u32) -> Option<&'static str> {
    Some(match code {
        2 => "The system cannot find the file specified.",
        3 => "The system cannot find the path specified.",
        5 => "Access is denied.",
        87 => "The parameter is incorrect.",
        123 => "The filename, directory name, or volume label syntax is incorrect.",
        267 => "The directory name is invalid.",
        1332 => "No mapping between account names and security IDs was done.",
        1336 => "The access control list (ACL) structure is invalid.",
        1337 => "The security ID structure is invalid.",
        _ => return None,
    })
}

pub const FIRST_PARAMETER: &str = "First parameter must be a file name pattern or \"/?\"";
pub const NO_SUCH_FILE: &str = "No such file or directory";
pub const NO_PERMISSIONS: &str = " No permissions are set. All users have full control.";
pub const NOT_CANONICAL: &str = ": Ace entries not in canonical order.";
pub const BAD_LENGTH: &str = ": Acl length is incorrect.";
pub const NO_SID_FOUND: &str = "No files with a matching SID was found";
pub const SUBSTITUTE_ALONE: &str = "what?  Flags == 10000000";
pub const PROCESSED: &str = "processed file: ";
