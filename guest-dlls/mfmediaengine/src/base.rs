//! The clock, events, functions found at run time, and the log.

use core::ffi::CStr;
use core::fmt;

use guest_common::com::Guid;
use guest_common::log::{Once, log};
use guest_common::object::Answer;
use guest_common::ptr::{self, GuestFn, Signature};
use mfcore::hr;

use crate::imports as k;
use crate::{GuestPtr, HModule, Handle};

/// The interrupt time in 100-ns units: the clock that pictures and sound are
/// played by.
pub fn now() -> u64 {
    k::RtlGetInterruptTimePrecise(GuestPtr::null())
}

/// An event object.
pub struct Event(Handle);

impl Event {
    /// An event that resets itself, or one that stays set.
    pub fn new(stays: bool) -> Result<Event, u32> {
        let event = k::CreateEventW(GuestPtr::null(), u32::from(stays), 0, GuestPtr::null());
        if event.is_null() { Err(hr::E_OUTOFMEMORY) } else { Ok(Event(event)) }
    }

    pub fn set(&self) {
        k::SetEvent(self.0);
    }

    /// Wait for it, `ms` at the most; was it set?
    pub fn wait(&self, ms: u32) -> bool {
        k::WaitForSingleObject(self.0, ms) == 0
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

/// The function `name` of `dll`, which is loaded for it.
pub fn function<F: Signature>(dll: &str, name: &CStr) -> Option<GuestFn<F>> {
    let mut wide = [0u16; 24];
    for (to, b) in wide.iter_mut().zip(dll.bytes()) {
        *to = u16::from(b);
    }
    let module = k::LoadLibraryW(ptr::start_of(&wide));
    if module.is_null() {
        return None;
    }
    match k::GetProcAddress(module, GuestPtr::new(name.as_ptr() as u64)) {
        0 => None,
        at => Some(GuestFn::new(at)),
    }
}

/// Keep the DLL loaded for the rest of the process: `code`, a function of its
/// own, runs on a thread.
pub fn pin(code: u64) {
    const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;
    let mut module = HModule::NULL;
    k::GetModuleHandleExW(PIN_FROM_ADDRESS, code, GuestPtr::of(&mut module));
}

/// Make the calling thread one of COM's multithreaded apartment: one of
/// minwine's own, whose apartment is not the program's (D561).
pub fn join_com() {
    type Internal = extern "system" fn();
    type Initialize = extern "system" fn(reserved: GuestPtr<u8>, kind: u32) -> u32;
    const MULTITHREADED: u32 = 0;
    if let Some(internal) = function::<Internal>("combase.dll", c"minwine_com_internal_thread") {
        internal.call(());
    }
    if let Some(initialize) = function::<Initialize>("combase.dll", c"CoInitializeEx") {
        initialize.call((GuestPtr::null(), MULTITHREADED));
    }
}

/// What is said once per process.
#[derive(Clone, Copy)]
pub enum Note {
    NoDevice,
    Rate,
    StableState,
    TextureFormat,
    TextureUse,
    NotATexture,
    NoStop,
    NoPicture,
    BadArea,
    WindowMode,
}

static NOTED: Once = Once::new();

/// Is it the first time that there is this to say?
pub fn first(what: Note) -> bool {
    NOTED.first(1 << what as u32)
}

/// Log `parts`, the first time only.
pub fn note(what: Note, parts: &[&[u8]]) {
    NOTED.log(1 << what as u32, parts);
}

static ABSENT: Once = Once::new();

/// The answer of a method that is not built, and its line in the log. `bit`
/// is its own.
pub fn absent(bit: u32, method: &str) -> Answer {
    ABSENT.log(1 << bit, &[b"mfmediaengine: limit ", method.as_bytes(), b" is not built (D1660); E_NOTIMPL"]);
    Err(hr::E_NOTIMPL)
}

/// A line of the log, which is cut where the room ends.
struct Line {
    text: [u8; 256],
    len: usize,
}

impl fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let n = s.len().min(self.text.len() - self.len);
        self.text[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

/// One line in the log: `say(format_args!("…"))`.
pub fn say(what: fmt::Arguments<'_>) {
    let mut line = Line { text: [0; 256], len: 0 };
    // It cannot fail: what does not fit is left out.
    let _ = fmt::write(&mut line, format_args!("mfmediaengine: {what}"));
    log(&[&line.text[..line.len]]);
}

/// A GUID as the SDK's headers write it.
pub struct Named<'a>(pub &'a Guid);

impl fmt::Display for Named<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let g = self.0;
        write!(f, "{:08x}", u32::from_le_bytes([g[0], g[1], g[2], g[3]]))?;
        write!(f, "-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-", g[5], g[4], g[7], g[6], g[8], g[9])?;
        g[10..].iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

static REFUSED: Once = Once::new();

/// The answer for an interface that an object has not got, and its line in the
/// log. Two that fall on one bit share the line of the first.
pub fn no_interface(of: &str, iid: &Guid) -> u32 {
    if REFUSED.first(1 << (iid.iter().fold(0u8, |sum, b| sum.wrapping_mul(31).wrapping_add(*b)) & 63)) {
        say(format_args!("the program asked {of} for the interface {}, which it has not got (D1660)", Named(iid)));
    }
    hr::E_NOINTERFACE
}
