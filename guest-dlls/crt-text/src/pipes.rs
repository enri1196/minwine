//! Pipes between a program and itself, and to a command (M9 Task 42; D674, D675, D679,
//! D1328): `_pipe`, `_popen` and `_pclose`, observed on Windows.

use crt::fileinfo::oflag;
use crt::spawn::{self, Text};
use guest_common::handle::{FileHandle, Handle};
use guest_common::ptr::GuestPtr;
use nt_types::abi::SecurityAttributes;

use crate::environ::EnvUnit;
use crate::errno::{self, EBADF, EINVAL};
use crate::imports::*;
use crate::invalid;
use crate::lowio::{self, EMFILE, Files, Flags, OwnedFile, Refusal};
use crate::process::{P_NOWAIT, cwait, interpret, widen};
use crate::runtime::Runtime;
use crate::stdio::{FilePtr, Streams, close_child_stream, fclose_in, open_child_stream, set_child};
use crate::unit::Unit;

/// A new pipe: the end to read from and the end to write to. `None` with the error in
/// `st`.
fn create(st: impl Files, size: u32, attributes: GuestPtr<SecurityAttributes>) -> Option<(OwnedFile, OwnedFile)> {
    let (mut read, mut write) = (Handle::NULL, Handle::NULL);
    if CreatePipe(GuestPtr::of(&mut read), GuestPtr::of(&mut write), attributes, size) == 0 {
        st.os_error(GetLastError());
        return None;
    }
    Some((OwnedFile::new(FileHandle::of(read))?, OwnedFile::new(FileHandle::of(write))?))
}

/// Whether a file is text: as its mode says, or as `_fmode` does.
fn is_text(st: impl Files, mode: Option<bool>) -> bool {
    mode.unwrap_or(st.fmode() & oflag::BINARY == 0)
}

/// `_pipe` (D675 item 8): `fds` is -1, -1 first; the ends take the two lowest free
/// descriptors, in text mode if that or `_fmode` says so (D888). 0, or -1.
pub fn pipe_in(st: impl Files, fds: GuestPtr<i32>, size: u32, mode: i32) -> i32 {
    if fds.is_null() {
        return Refusal::Before.with(st, EINVAL, -1);
    }
    let store = |[read, write]: [i32; 2]| {
        fds.write(read);
        fds.add(1).write(write);
    };
    store([-1, -1]);
    let Some(mode) = spawn::pipe_mode(mode) else { return Refusal::Before.with(st, EINVAL, -1) };
    let flags = Flags::PIPE.with_if(is_text(st, mode.text), Flags::TEXT).with_if(!mode.inherit, Flags::PRIVATE);
    let mut attributes = lowio::inheritance(mode.inherit);
    let Some((read, write)) = create(st, size, GuestPtr::of(&mut attributes)) else { return -1 };
    let Some(read) = lowio::allocate(st, read, flags) else { return -1 };
    let Some(write) = lowio::allocate(st, write, flags) else {
        lowio::close_in(st, read);
        errno::set_in(st, EMFILE);
        return -1;
    };
    store([read, write]);
    0
}

/// A mode string, its length measured once.
struct Mode<U> {
    text: GuestPtr<U>,
    len: usize,
}

impl<U: Unit> Text for Mode<U> {
    fn len(&self) -> usize {
        self.len
    }

    fn unit(&self, i: usize) -> u16 {
        self.text.add(i).read().code()
    }
}

/// A duplicate of `h` that a child inherits; `options` may close `h`.
fn inheritable(h: Handle, options: u32) -> Option<OwnedFile> {
    const DUPLICATE_SAME_ACCESS: u32 = 2;
    let me = GetCurrentProcess();
    let mut new = Handle::NULL;
    let done = DuplicateHandle(me, h, me, GuestPtr::of(&mut new), 0, 1, DUPLICATE_SAME_ACCESS | options);
    if done == 0 { None } else { OwnedFile::new(FileHandle::of(new)) }
}

/// What the child has as its standard handle `i`: the file of descriptor `i`, or this
/// process's standard handle; and the duplicate to close, unless there is none.
fn standard(st: impl Files, i: usize) -> (Handle, Option<OwnedFile>) {
    const STD_INPUT_HANDLE: i32 = -10;
    let open = st.peek(i as i32).filter(|(file, _)| *file != lowio::NO_FILE).map(|(file, _)| Handle::from(file));
    let h = open.unwrap_or_else(|| GetStdHandle(STD_INPUT_HANDLE - i as i32));
    if h.is_null() || FileHandle::of(h).is_invalid() {
        return (h, None);
    }
    let duplicate = inheritable(h, 0);
    (duplicate.as_ref().map_or(h, |file| file.handle().into()), duplicate)
}

/// `_popen` and `_wpopen` (D674 item 9, D675 item 8): the command interpreter runs
/// `command` with one end of a pipe as its standard output (`r`) or input (`w`) and the
/// other standard handles as they are; the stream over the other end, which no child
/// inherits, remembers the process for `_pclose`. NULL on failure.
pub fn popen_in<R: Runtime + Streams, U: EnvUnit>(st: R, command: GuestPtr<U>, mode: GuestPtr<U>) -> FilePtr {
    let nothing = FilePtr::null();
    if command.is_null() || mode.is_null() {
        return invalid::fail_in(st, nothing);
    }
    let Some(mode) = spawn::popen_mode(&Mode { text: mode, len: U::length(mode) }) else {
        return invalid::fail_in(st, nothing);
    };
    if mode.stray && !R::LEGACY_TEXT {
        // r3 popen-rplus: the handler runs, and the stream is still made.
        invalid::fail_in(st, ());
    }
    let Some(command) = widen(st, command) else { return nothing };
    let before = errno::get_in(st);
    let Some((read, write)) = create(st, 0, GuestPtr::null()) else { return nothing };
    let (ours, theirs) = if mode.write { (write, read) } else { (read, write) };
    // The child's end becomes inheritable; ours stays private, so that no child holds it
    // and the reader sees the end of the pipe.
    const DUPLICATE_CLOSE_SOURCE: u32 = 1;
    let Some(theirs) = inheritable(theirs.into_raw().into(), DUPLICATE_CLOSE_SOURCE) else {
        st.os_error(GetLastError());
        return nothing;
    };
    let flags = Flags::PIPE.with(Flags::PRIVATE).with_if(is_text(st, mode.text), Flags::TEXT);
    let Some(fd) = lowio::allocate(st, ours, flags) else { return nothing };
    let Some(file) = open_child_stream(st, fd, mode.write) else {
        lowio::close_in(st, fd);
        errno::set_in(st, EMFILE);
        return nothing;
    };
    let piped = if mode.write { 0 } else { 1 };
    let std: [_; 3] =
        core::array::from_fn(|i| if i == piped { (theirs.handle().into(), None) } else { standard(st, i) });
    let handles = [std[0].0, std[1].0, std[2].0];
    let process = interpret::<U>(st, command.ptr(), P_NOWAIT, Some(&handles), false);
    match process {
        Some(process) => {
            set_child(st, file, Handle::from_wide(process as u64));
            file
        }
        None => {
            fclose_in(st, file);
            no_interpreter(st, before);
            nothing
        }
    }
}

/// The error when no interpreter starts: ucrtbase's is an invalid parameter (r3
/// `nocomspec-*-popen`: NULL, `EBADF`, `_doserrno` 0, the handler run); in msvcrt `errno`
/// stays, `before`, and `_doserrno` is 123 (run 52106714478).
fn no_interpreter<R: Runtime>(st: R, before: i32) {
    const ERROR_INVALID_NAME: u32 = 123;
    if R::LEGACY {
        errno::set_in(st, before);
        st.doserrno().write(ERROR_INVALID_NAME);
    } else {
        Refusal::After.with(st, EBADF, ());
    }
}

/// `_pclose` (D675 item 8): close the stream, wait for its child and give its full exit
/// status. A stream that `_popen` did not make is -1 with `EBADF` and stays open (r3
/// `interp-pclose-fopen`). A failed wait is `_cwait`'s -1.
pub fn pclose_in<R: Runtime + Streams>(st: R, file: FilePtr) -> i32 {
    if file.is_null() {
        return invalid::fail_in(st, -1);
    }
    let Some(child) = close_child_stream(st, file) else {
        errno::set_in(st, EBADF);
        return -1;
    };
    let mut code = 0;
    if cwait(st, GuestPtr::of(&mut code), child) == -1 { -1 } else { code }
}
