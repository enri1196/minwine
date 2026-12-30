//! Process structures (M2): the bytes of the PEB, the TEB,
//! `RTL_USER_PROCESS_PARAMETERS`, the environment block and
//! `KUSER_SHARED_DATA`.
//!
//! Everything here is a pure function from values to bytes, laid out with
//! `nt_types::abi`'s structs. The runtime allocates guest memory through the VA
//! manager, asks for the bytes for that address and writes them (D28).
//!
//! Also here: the process environment of plan §4.4 (command line, image
//! path, environment variables) and the image checks.

use nt_types::Handle;
use nt_types::abi::{
    BuffPtr, ClientId, Curdir, KuserSharedData, Peb, Plain, RtlUserProcessParameters, Teb, UnicodeString,
};
use nt_types::layout;
use nt_types::memory::PROCESSOR_ARCHITECTURE_AMD64;
use pe::Image;

use crate::LoadError;

/// Where the guest finds its own executable (plan §4.4: `C:\app\` is the
/// directory containing the exe).
pub const APP_DIR: &str = r"C:\app\";
/// The writable per-run directory, which is also the current directory.
pub const WORK_DIR: &str = r"C:\work\";
pub const SYSTEM_ROOT: &str = r"C:\Windows";

/// Longest command line Windows accepts, in UTF-16 units, without the NUL.
pub const MAX_COMMAND_LINE: usize = 32766;
/// Bound on the environment block, in bytes.
pub const MAX_ENVIRONMENT: usize = 1 << 20;

/// Prefix defaults for the fallback user minwine. The CLI supplies the
/// selected prefix user; --env overrides come last. Host variables stay host-side.
/// The known folders' variables are Windows' (M9 Task 22, D326).
pub const BASE_ENVIRONMENT: [(&str, &str); 26] = [
    ("ALLUSERSPROFILE", r"C:\ProgramData"),
    ("APPDATA", r"C:\Users\minwine\AppData\Roaming"),
    ("CommonProgramFiles", r"C:\Program Files\Common Files"),
    ("CommonProgramFiles(x86)", r"C:\Program Files (x86)\Common Files"),
    ("CommonProgramW6432", r"C:\Program Files\Common Files"),
    ("COMPUTERNAME", "MINWINE"),
    ("HOMEDRIVE", "C:"),
    ("HOMEPATH", r"\Users\minwine"),
    ("LOCALAPPDATA", r"C:\Users\minwine\AppData\Local"),
    ("OS", "Windows_NT"),
    ("PATH", r"C:\Windows\System32;C:\Windows"),
    ("PATHEXT", ".COM;.EXE;.BAT;.CMD"),
    ("PROCESSOR_ARCHITECTURE", "AMD64"),
    ("ProgramData", r"C:\ProgramData"),
    ("ProgramFiles", r"C:\Program Files"),
    ("ProgramFiles(x86)", r"C:\Program Files (x86)"),
    ("ProgramW6432", r"C:\Program Files"),
    ("PUBLIC", r"C:\Users\Public"),
    ("SystemDrive", "C:"),
    ("SystemRoot", SYSTEM_ROOT),
    ("TEMP", r"C:\Users\minwine\AppData\Local\Temp"),
    ("TMP", r"C:\Users\minwine\AppData\Local\Temp"),
    ("USERDOMAIN", "MINWINE"),
    ("USERNAME", "minwine"),
    ("USERPROFILE", r"C:\Users\minwine"),
    ("windir", SYSTEM_ROOT),
];

/// Reject images that cannot be loaded, before anything is mapped: an
/// executable where a DLL is expected or the other way round. A managed
/// (.NET) executable loads as a library too: the runtime opens assemblies
/// that way, whatever their extension (D1621). Static TLS is supported from
/// M4 (D29 is superseded).
pub fn check_image(image: &Image, name: &str, dll: bool) -> Result<(), LoadError> {
    match (dll, image.is_dll) {
        (false, true) => Err(LoadError::NotAnExecutable),
        (true, false) if image.dirs.clr.is_none() => Err(LoadError::NotADll(name.to_string())),
        _ => Ok(()),
    }
}

/// `C:\app\<file_name>`. The name must be a valid Windows file name.
pub fn image_path(file_name: &str) -> Result<String, LoadError> {
    let bad = file_name.is_empty()
        || file_name.len() > 255
        || file_name.ends_with(['.', ' '])
        || file_name.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c));
    if bad {
        return Err(LoadError::BadFileName(file_name.to_string()));
    }
    Ok(format!("{APP_DIR}{file_name}"))
}

/// Quote one argument so `CommandLineToArgvW` gives it back unchanged.
fn quote_arg(out: &mut String, arg: &str) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\x0b', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                // Backslashes before a quote are doubled, and the quote is
                // escaped.
                out.extend(std::iter::repeat_n('\\', 2 * backslashes + 1));
                out.push('"');
                backslashes = 0;
            }
            c => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    // Backslashes before the closing quote are doubled.
    out.extend(std::iter::repeat_n('\\', 2 * backslashes));
    out.push('"');
}

/// The command line for `argv`, quoted so that `CommandLineToArgvW` returns
/// `argv` again (plan §4.4). `argv[0]` is the image path. The parser reads
/// it without backslash escapes, so it is only wrapped in quotes when it
/// contains a space or tab. It cannot contain a quote, which
/// [`image_path`] guarantees.
pub fn command_line(argv: &[String]) -> Result<String, LoadError> {
    let mut out = String::new();
    if let Some((first, rest)) = argv.split_first() {
        if first.contains('"') {
            return Err(LoadError::BadFileName(first.clone()));
        }
        if first.is_empty() || first.contains([' ', '\t']) {
            out.push('"');
            out.push_str(first);
            out.push('"');
        } else {
            out.push_str(first);
        }
        for a in rest {
            out.push(' ');
            quote_arg(&mut out, a);
        }
    }
    if out.encode_utf16().count() > MAX_COMMAND_LINE {
        return Err(LoadError::CommandLineTooLong);
    }
    Ok(out)
}

/// [`BASE_ENVIRONMENT`], then `NUMBER_OF_PROCESSORS` (the same count the
/// PEB reports), then `extra`. A later entry replaces an earlier one with
/// the same name, compared case-insensitively as Windows does. The result is
/// sorted the way Windows sorts an environment block: by uppercased name.
pub fn environment(number_of_processors: u32, extra: &[(String, String)]) -> Result<Vec<(String, String)>, LoadError> {
    let mut vars: Vec<(String, String)> = Vec::new();
    let base = BASE_ENVIRONMENT.iter().map(|(k, v)| (k.to_string(), v.to_string()));
    let nproc = ("NUMBER_OF_PROCESSORS".to_string(), number_of_processors.to_string());
    for (k, v) in base.chain([nproc]).chain(extra.iter().cloned()) {
        if k.is_empty() || k.contains(['=', '\0']) || v.contains('\0') {
            return Err(LoadError::BadEnvironment(k));
        }
        match vars.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&k)) {
            Some(slot) => slot.1 = v,
            None => vars.push((k, v)),
        }
    }
    vars.sort_by_key(|(k, _)| k.to_ascii_uppercase());
    Ok(vars)
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// The environment block: `NAME=value\0` for each variable in UTF-16, then
/// a final `\0`.
pub fn environment_block(vars: &[(String, String)]) -> Result<Vec<u8>, LoadError> {
    let mut out = Vec::new();
    for (k, v) in vars {
        out.extend(utf16(&format!("{k}={v}\0")));
    }
    out.extend([0, 0]);
    if out.len() > MAX_ENVIRONMENT {
        return Err(LoadError::EnvironmentTooLarge);
    }
    Ok(out)
}

/// Inputs for [`process_parameters`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessParams {
    /// From [`image_path`].
    pub image_path: String,
    /// From [`command_line`].
    pub command_line: String,
    /// The current directory with its trailing backslash (`C:\work\`).
    pub current_directory: String,
    /// Address and size in bytes of the environment block.
    pub environment: u64,
    pub environment_size: u64,
    /// The broker's std handles (plan §4.4).
    pub std_handles: [Handle; 3],
    /// The broker's handle for the current directory.
    pub current_directory_handle: Handle,
    /// `ConsoleHandle`: NULL without a console, else
    /// `nt_types::console::CONNECTION_MARKER` (D651 item 1).
    pub console_handle: u64,
    /// `ConsoleFlags`: bit 0, `CTRL_C_EVENT` ignored, inherited from the
    /// creator and set for a `CREATE_NEW_PROCESS_GROUP` child on its
    /// creator's console (D654 item 2, D662 item 1).
    pub console_flags: u32,
    /// `WindowFlags` with `STARTF_USESHOWWINDOW` and `ShowWindowFlags`, the
    /// creator's `STARTUPINFO.wShowWindow` (D1138); `None`: both 0.
    pub show_window: Option<u16>,
    /// `RuntimeData`: a child's creator's `STARTUPINFO.lpReserved2` bytes
    /// (D674 item 7), at most 65,535; `None` leaves it empty.
    pub runtime_data: Option<Vec<u8>>,
}

impl ProcessParams {
    /// The parameters plan §4.4 gives a process: `C:\work\` as the current
    /// directory and the std handles 4, 8 and 12. The current directory's
    /// handle is NULL until the caller sets the broker's.
    pub fn new(image_path: String, command_line: String, environment: u64, environment_size: u64) -> Self {
        ProcessParams {
            image_path,
            command_line,
            current_directory: WORK_DIR.to_string(),
            environment,
            environment_size,
            std_handles: [Handle::STD_INPUT, Handle::STD_OUTPUT, Handle::STD_ERROR],
            current_directory_handle: Handle::NULL,
            console_handle: 0,
            console_flags: 0,
            show_window: None,
            runtime_data: None,
        }
    }
}

/// `WindowFlags` of `p`.
fn window_flags(p: &ProcessParams) -> u32 {
    if p.show_window.is_some() { nt_types::create_process::STARTF_USESHOWWINDOW } else { 0 }
}

/// The `UNICODE_STRING`s of the parameters laid out after the structure.
#[derive(Clone, Copy)]
enum Field {
    CurrentDirectory,
    ImagePathName,
    CommandLine,
    WindowTitle,
    RuntimeData,
}

impl Field {
    fn of(self, p: &mut RtlUserProcessParameters) -> &mut UnicodeString {
        match self {
            Field::CurrentDirectory => &mut p.current_directory.dos_path,
            Field::ImagePathName => &mut p.image_path_name,
            Field::CommandLine => &mut p.command_line,
            Field::WindowTitle => &mut p.window_title,
            Field::RuntimeData => &mut p.runtime_data,
        }
    }
}

/// A `UNICODE_STRING` to lay out after the structure: its field, its text
/// and the capacity of its buffer in bytes (at least the text plus a NUL
/// for a string; exactly the bytes for `RuntimeData`).
struct Str {
    field: Field,
    text: Vec<u8>,
    capacity: usize,
}

/// The longest `RuntimeData`: `cbReserved2` is a WORD.
pub const MAX_RUNTIME_DATA: usize = 65_535;

fn strings(p: &ProcessParams) -> Result<Vec<Str>, LoadError> {
    let s = |field, text: &str, min_capacity: usize| -> Result<Str, LoadError> {
        let text = utf16(text);
        let units = text.len() / 2;
        if units > MAX_COMMAND_LINE {
            return Err(LoadError::CommandLineTooLong);
        }
        Ok(Str { field, text, capacity: 2 * (units + 1).max(min_capacity) })
    };
    let dir_chars = RtlUserProcessParameters::CURRENT_DIRECTORY_CHARS;
    if p.current_directory.encode_utf16().count() >= dir_chars {
        return Err(LoadError::BadFileName(p.current_directory.clone()));
    }
    let mut out = vec![
        s(Field::CurrentDirectory, &p.current_directory, dir_chars)?,
        s(Field::ImagePathName, &p.image_path, 0)?,
        s(Field::CommandLine, &p.command_line, 0)?,
        // A console program started from a console sees its image path as
        // the window title.
        s(Field::WindowTitle, &p.image_path, 0)?,
    ];
    // The C runtime's bytes, as Windows places `cbReserved2` and
    // `lpReserved2` (D674 item 7): Length and MaximumLength the byte count.
    if let Some(d) = p.runtime_data.as_ref().filter(|d| !d.is_empty()) {
        if d.len() > MAX_RUNTIME_DATA {
            return Err(LoadError::RuntimeDataTooLarge);
        }
        out.push(Str { field: Field::RuntimeData, text: d.clone(), capacity: d.len() });
    }
    Ok(out)
}

fn align8(n: usize) -> usize {
    n.next_multiple_of(8)
}

/// Size in bytes of [`process_parameters`]' output, so the runtime can
/// allocate before it knows the address.
pub fn process_parameters_len(p: &ProcessParams) -> Result<usize, LoadError> {
    Ok(strings(p)?.iter().fold(RtlUserProcessParameters::SIZE, |off, s| align8(off) + s.capacity))
}

/// A normalized `RTL_USER_PROCESS_PARAMETERS` for address `base`: the
/// structure followed by its string buffers, all pointers absolute.
/// `DllPath`, `DesktopInfo` and `ShellInfo` are empty; `RuntimeData` is
/// [`ProcessParams::runtime_data`] (D674 item 7), else empty.
/// `ConsoleHandle` is NULL without a console, and minwine's connection
/// marker with one (D651 item 1).
pub fn process_parameters(p: &ProcessParams, base: u64) -> Result<Vec<u8>, LoadError> {
    let strs = strings(p)?;
    let len = process_parameters_len(p)?;
    let mut b = vec![0u8; len];
    let mut params = RtlUserProcessParameters {
        maximum_length: len as u32,
        length: len as u32,
        flags: RtlUserProcessParameters::FLAG_NORMALIZED,
        standard_input: p.std_handles[0].0,
        standard_output: p.std_handles[1].0,
        standard_error: p.std_handles[2].0,
        current_directory: Curdir { handle: p.current_directory_handle.0, ..Curdir::default() },
        console_handle: p.console_handle,
        console_flags: p.console_flags,
        window_flags: window_flags(p),
        show_window_flags: p.show_window.map_or(0, u32::from),
        environment: p.environment,
        environment_size: p.environment_size,
        ..RtlUserProcessParameters::default()
    };
    let mut off = RtlUserProcessParameters::SIZE;
    for s in &strs {
        off = align8(off);
        *s.field.of(&mut params) = UnicodeString {
            length: s.text.len() as u16,
            maximum_length: s.capacity as u16,
            buffer: BuffPtr::new(base + off as u64),
        };
        b[off..off + s.text.len()].copy_from_slice(&s.text);
        off += s.capacity;
    }
    params.write_to(&mut b);
    Ok(b)
}

/// Inputs for [`peb`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PebInfo {
    pub image_base: u64,
    pub process_parameters: u64,
    pub number_of_processors: u32,
    /// `IMAGE_OPTIONAL_HEADER.Subsystem`.
    pub subsystem: u16,
    /// Its `MajorSubsystemVersion` and `MinorSubsystemVersion` (D791).
    pub subsystem_version: (u16, u16),
}

/// The PEB ([`Peb::ALLOC_SIZE`] bytes). `Ldr` (M4) and `ProcessHeap` (M3)
/// are NULL in M2.
pub fn peb(info: &PebInfo) -> Vec<u8> {
    let mut b = vec![0u8; Peb::ALLOC_SIZE];
    Peb {
        image_base_address: info.image_base,
        process_parameters: info.process_parameters,
        number_of_processors: info.number_of_processors,
        os_major_version: layout::OS_MAJOR,
        os_minor_version: layout::OS_MINOR,
        os_build_number: layout::OS_BUILD as u16,
        os_platform_id: Peb::PLATFORM_WIN32_NT,
        image_subsystem: info.subsystem as u32,
        image_subsystem_major_version: info.subsystem_version.0 as u32,
        image_subsystem_minor_version: info.subsystem_version.1 as u32,
        session_id: nt_types::sync::SESSION_ID,
        ..Peb::default()
    }
    .write_to(&mut b);
    b
}

/// Inputs for [`teb`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TebInfo {
    /// The TEB's own address (`NtTib.Self`).
    pub teb: u64,
    pub peb: u64,
    /// Top of the guest stack (exclusive).
    pub stack_base: u64,
    /// Lowest committed address of the guest stack.
    pub stack_limit: u64,
    /// Start of the stack's reservation.
    pub deallocation_stack: u64,
    pub process_id: u64,
    pub thread_id: u64,
}

/// The TEB ([`Teb::ALLOC_SIZE`] bytes). `ThreadLocalStoragePointer` is NULL
/// here; the runtime sets it when it lays out static TLS (M4).
pub fn teb(info: &TebInfo) -> Vec<u8> {
    let mut b = vec![0u8; Teb::ALLOC_SIZE];
    Teb {
        stack_base: info.stack_base,
        stack_limit: info.stack_limit,
        nt_tib_self: info.teb,
        client_id: ClientId { unique_process: info.process_id, unique_thread: info.thread_id },
        thread_local_storage_pointer: 0,
        process_environment_block: info.peb,
        deallocation_stack: info.deallocation_stack,
        current_locale: Teb::DEFAULT_LOCALE,
        ..Teb::default()
    }
    .write_to(&mut b);
    b
}

/// The `KUSER_SHARED_DATA` page: the static fields only. Version 10.0.26100
/// (D587, D595), a workstation product on AMD64, `NtSystemRoot`
/// `C:\Windows`, `TestRetInstruction` and one processor group (D595);
/// the client edition's suite mask, mitigation policies and shared-data
/// flags (D604). The time and processor-feature fields are the runtime's, which keeps
/// them live (`runtime::clock`, D53).
pub fn kuser_shared_data() -> Vec<u8> {
    let mut b = vec![0u8; layout::PAGE_SIZE as usize];
    let mut nt_system_root = [0u16; 260];
    for (d, s) in nt_system_root.iter_mut().zip(SYSTEM_ROOT.encode_utf16()) {
        *d = s;
    }
    KuserSharedData {
        image_number_low: pe::MACHINE_AMD64,
        image_number_high: pe::MACHINE_AMD64,
        nt_system_root,
        nt_build_number: layout::OS_BUILD,
        nt_product_type: KuserSharedData::PRODUCT_WIN_NT,
        product_type_is_valid: 1,
        native_processor_architecture: PROCESSOR_ARCHITECTURE_AMD64,
        nt_major_version: layout::OS_MAJOR,
        nt_minor_version: layout::OS_MINOR,
        test_ret_instruction: KuserSharedData::TEST_RET_INSTRUCTION,
        active_group_count: 1,
        suite_mask: KuserSharedData::SUITE_MASK,
        mitigation_policies: KuserSharedData::MITIGATION_POLICIES,
        shared_data_flags: KuserSharedData::SHARED_DATA_FLAGS,
        ..KuserSharedData::default()
    }
    .write_to(&mut b);
    b
}

pub mod x86;

#[cfg(test)]
mod tests;
