//! The 32-bit structures of a process whose exe is i386 (WoW64; D1124,
//! D1125, D1128): `RTL_USER_PROCESS_PARAMETERS`, the `PEB` and the `TEB` as
//! 32-bit code reads them, at the x86 offsets `nt_types::abi` gives each
//! field (D1127). Every address is a `u32`: the runtime places these
//! structures below the process's 32-bit limit, and converts each address
//! with a checked cast before it gets here.

use nt_types::abi::{ClientId32, Peb, Plain, RtlUserProcessParameters, Teb, UnicodeString32};
use nt_types::layout;

use super::{Field, PebInfo, ProcessParams, align8, strings};
use crate::LoadError;

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// Where a laid-out string's `UNICODE_STRING` sits in the 32-bit
/// parameters.
fn field_offset(f: Field) -> usize {
    match f {
        // `CURDIR.DosPath` is the `CURDIR`'s first field.
        Field::CurrentDirectory => RtlUserProcessParameters::x86_offset("current_directory"),
        Field::ImagePathName => RtlUserProcessParameters::x86_offset("image_path_name"),
        Field::CommandLine => RtlUserProcessParameters::x86_offset("command_line"),
        Field::WindowTitle => RtlUserProcessParameters::x86_offset("window_title"),
        Field::RuntimeData => RtlUserProcessParameters::x86_offset("runtime_data"),
    }
}

/// Size in bytes of [`process_parameters`]' output.
pub fn process_parameters_len(p: &ProcessParams) -> Result<usize, LoadError> {
    Ok(strings(p)?.iter().fold(RtlUserProcessParameters::X86_SIZE, |off, s| align8(off) + s.capacity))
}

/// The 32-bit `RTL_USER_PROCESS_PARAMETERS` for address `base`, as
/// [`super::process_parameters`] lays out the 64-bit one: normalized, the
/// structure followed by its string buffers, every pointer absolute. Handles
/// are sign-extended values truncated to 32 bits, as a 32-bit `HANDLE`
/// holds them (D1127). `environment` is the block's 32-bit address.
pub fn process_parameters(p: &ProcessParams, base: u32, environment: u32) -> Result<Vec<u8>, LoadError> {
    let strs = strings(p)?;
    let len = process_parameters_len(p)?;
    let mut b = vec![0u8; len];
    let at = RtlUserProcessParameters::x86_offset;
    put32(&mut b, at("maximum_length"), len as u32);
    put32(&mut b, at("length"), len as u32);
    put32(&mut b, at("flags"), RtlUserProcessParameters::FLAG_NORMALIZED);
    put32(&mut b, at("console_handle"), p.console_handle as u32);
    put32(&mut b, at("console_flags"), p.console_flags);
    put32(&mut b, at("window_flags"), super::window_flags(p));
    put32(&mut b, at("show_window_flags"), p.show_window.map_or(0, u32::from));
    put32(&mut b, at("standard_input"), p.std_handles[0].0 as u32);
    put32(&mut b, at("standard_output"), p.std_handles[1].0 as u32);
    put32(&mut b, at("standard_error"), p.std_handles[2].0 as u32);
    // `CURDIR.Handle` follows its `UNICODE_STRING`.
    put32(&mut b, at("current_directory") + UnicodeString32::SIZE, p.current_directory_handle.0 as u32);
    put32(&mut b, at("environment"), environment);
    put32(&mut b, at("environment_size"), p.environment_size as u32);
    let mut off = RtlUserProcessParameters::X86_SIZE;
    for s in &strs {
        off = align8(off);
        let f = field_offset(s.field);
        let string = UnicodeString32 {
            length: s.text.len() as u16,
            maximum_length: s.capacity as u16,
            buffer: base + off as u32,
        };
        string.write_to(&mut b[f..]);
        b[off..off + s.text.len()].copy_from_slice(&s.text);
        off += s.capacity;
    }
    Ok(b)
}

/// The 32-bit PEB ([`Peb::ALLOC_SIZE`] bytes), with the fields
/// [`super::peb`] fills in. `ProcessParameters` and `ImageBaseAddress` come
/// from `process_parameters` and `image_base`, which override `info`'s.
pub fn peb(info: &PebInfo, image_base: u32, process_parameters: u32) -> Vec<u8> {
    let mut b = vec![0u8; Peb::ALLOC_SIZE];
    let at = Peb::x86_offset;
    put32(&mut b, at("image_base_address"), image_base);
    put32(&mut b, at("process_parameters"), process_parameters);
    put32(&mut b, at("number_of_processors"), info.number_of_processors);
    put32(&mut b, at("os_major_version"), layout::OS_MAJOR);
    put32(&mut b, at("os_minor_version"), layout::OS_MINOR);
    put16(&mut b, at("os_build_number"), layout::OS_BUILD as u16);
    put32(&mut b, at("os_platform_id"), Peb::PLATFORM_WIN32_NT);
    put32(&mut b, at("image_subsystem"), u32::from(info.subsystem));
    put32(&mut b, at("image_subsystem_major_version"), u32::from(info.subsystem_version.0));
    put32(&mut b, at("image_subsystem_minor_version"), u32::from(info.subsystem_version.1));
    put32(&mut b, at("session_id"), nt_types::sync::SESSION_ID);
    b
}

/// Inputs for [`teb`], every address 32-bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TebInfo32 {
    /// The TEB32's own address (`NtTib.Self`).
    pub teb: u32,
    pub peb: u32,
    pub stack_base: u32,
    pub stack_limit: u32,
    pub deallocation_stack: u32,
    pub process_id: u32,
    pub thread_id: u32,
    /// The 32-bit entry of the transition page (`WOW32Reserved`, D1128).
    pub transition: u32,
}

/// `NtTib.ExceptionList` at thread start: the end of the chain.
pub const EXCEPTION_CHAIN_END: u32 = 0xFFFF_FFFF;

/// `TEB32.WOW32Reserved` (D1128: `+0xC0`).
pub const WOW32_RESERVED: usize = 0xC0;

/// `TEB.WowTebOffset`: `+0x180C` in the TEB64, `+0xFDC` in the TEB32
/// (D1128: `+0x2000` and `-0x2000`).
pub const WOW_TEB_OFFSET64: usize = 0x180C;
pub const WOW_TEB_OFFSET32: usize = 0xFDC;

/// The distance from a thread's TEB64 to its TEB32 (D1124).
pub const TEB32_OFFSET: u32 = 0x2000;

/// The distance from a thread's TEB64 to its thunk area, after the TEB32:
/// where the host widens what a 32-bit call points at (D1132).
pub const THUNK_OFFSET: u32 = 0x4000;

/// The thunk area's size: the largest converted output fits (D1132).
pub const THUNK_SIZE: u32 = 0x4_0000;

/// A WoW64 thread's TEB block: TEB64, TEB32 and thunk area.
pub const TEB_BLOCK_SIZE: usize = (THUNK_OFFSET + THUNK_SIZE) as usize;

/// The TEB32 ([`Teb::ALLOC_SIZE`] bytes): the NT_TIB with the end of the
/// SEH chain, the stack, `Self`, the client id, the PEB32, and the fields
/// D1128 observed.
pub fn teb(info: &TebInfo32) -> Vec<u8> {
    let mut b = vec![0u8; Teb::ALLOC_SIZE];
    let at = Teb::x86_offset;
    put32(&mut b, at("exception_list"), EXCEPTION_CHAIN_END);
    put32(&mut b, at("stack_base"), info.stack_base);
    put32(&mut b, at("stack_limit"), info.stack_limit);
    put32(&mut b, at("nt_tib_self"), info.teb);
    let client_id = ClientId32 { unique_process: info.process_id, unique_thread: info.thread_id };
    client_id.write_to(&mut b[at("client_id")..]);
    put32(&mut b, at("process_environment_block"), info.peb);
    put32(&mut b, at("current_locale"), Teb::DEFAULT_LOCALE);
    put32(&mut b, at("deallocation_stack"), info.deallocation_stack);
    put32(&mut b, WOW32_RESERVED, info.transition);
    put32(&mut b, WOW_TEB_OFFSET32, TEB32_OFFSET.wrapping_neg());
    b
}

/// What 32-bit code's environment has instead (D1128's native run): the
/// processor seen through WoW64, and the Program Files folders of 32-bit
/// programs. Applied over the whole environment, `--env` included, as
/// Windows sets them for every 32-bit process.
pub const WOW64_ENVIRONMENT: [(&str, &str); 4] = [
    ("PROCESSOR_ARCHITECTURE", "x86"),
    ("PROCESSOR_ARCHITEW6432", "AMD64"),
    ("ProgramFiles", r"C:\Program Files (x86)"),
    ("CommonProgramFiles", r"C:\Program Files (x86)\Common Files"),
];

/// What a 64-bit process that 32-bit code starts has again (Learn, "WOW64
/// Implementation Details"), beside no `PROCESSOR_ARCHITEW6432`.
const NATIVE_ENVIRONMENT: [(&str, &str); 3] = [
    ("PROCESSOR_ARCHITECTURE", "AMD64"),
    ("ProgramFiles", r"C:\Program Files"),
    ("CommonProgramFiles", r"C:\Program Files\Common Files"),
];

/// Mesa's driver choice (D1087), and where 32-bit code's environment keeps
/// what 64-bit code's says: Zink needs Vulkan, which 32-bit programs do not
/// have (D1149).
const GALLIUM: &str = "GALLIUM_DRIVER";
const GALLIUM64: &str = "GALLIUM_DRIVERW6432";

/// An environment block's strings, each `NAME=value` in UTF-16 without its
/// NUL. The block is a program's: any string is kept as it is.
struct Block(Vec<Vec<u16>>);

impl Block {
    fn new(block: &[u8]) -> Block {
        let units: Vec<u16> = block.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
        Block(units.split(|&u| u == 0).take_while(|s| !s.is_empty()).map(<[u16]>::to_vec).collect())
    }

    /// The end of a string's name. A name may start with `=` (`=C:`).
    fn name(s: &[u16]) -> &[u16] {
        let end = s.iter().skip(1).position(|&u| u == u16::from(b'='));
        end.map_or(s, |e| &s[..e + 1])
    }

    fn is(s: &[u16], name: &str) -> bool {
        let s = Self::name(s);
        s.len() == name.len()
            && s.iter().zip(name.bytes()).all(|(&u, b)| u8::try_from(u).is_ok_and(|u| u.eq_ignore_ascii_case(&b)))
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|s| Self::is(s, name))
    }

    fn get(&self, name: &str) -> Option<String> {
        self.position(name).map(|i| String::from_utf16_lossy(&self.0[i][name.len() + 1..]))
    }

    /// Set `name`, a new one before the first name after it in the block's
    /// order.
    fn set(&mut self, name: &str, value: &str) {
        let text = format!("{name}={value}").encode_utf16().collect();
        match self.position(name) {
            Some(i) => self.0[i] = text,
            None => {
                let upper = |s: &[u16]| String::from_utf16_lossy(Self::name(s)).to_ascii_uppercase();
                let key = name.to_ascii_uppercase();
                let at = self.0.iter().position(|s| upper(s) > key).unwrap_or(self.0.len());
                self.0.insert(at, text);
            }
        }
    }

    fn remove(&mut self, name: &str) {
        self.0.retain(|s| !Self::is(s, name));
    }

    fn bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|s| s.iter().chain([&0])).chain([&0]).flat_map(|u| u.to_le_bytes()).collect()
    }
}

/// The environment block of a 32-bit process whose creator gave `block`:
/// with [`WOW64_ENVIRONMENT`] set, and OpenGL on llvmpipe instead of Zink.
pub fn environment32(block: &[u8]) -> Vec<u8> {
    let mut b = Block::new(block);
    for (k, v) in WOW64_ENVIRONMENT {
        b.set(k, v);
    }
    if b.get(GALLIUM).is_some_and(|v| v == "zink") {
        b.set(GALLIUM, "llvmpipe");
        b.set(GALLIUM64, "zink");
    }
    b.bytes()
}

/// The environment block of a 64-bit process whose creator gave `block`:
/// what [`environment32`] set in it is undone if that was 32-bit code's.
pub fn environment64(block: Vec<u8>) -> Vec<u8> {
    let mut b = Block::new(&block);
    if b.position("PROCESSOR_ARCHITEW6432").is_none() {
        return block;
    }
    b.remove("PROCESSOR_ARCHITEW6432");
    for (k, v) in NATIVE_ENVIRONMENT {
        if b.position(k).is_some() {
            b.set(k, v);
        }
    }
    if let Some(native) = b.get(GALLIUM64) {
        b.remove(GALLIUM64);
        // Another value is the program's own.
        if b.get(GALLIUM).is_some_and(|v| v == "llvmpipe") {
            b.set(GALLIUM, &native);
        }
    }
    b.bytes()
}

#[cfg(test)]
mod tests;
