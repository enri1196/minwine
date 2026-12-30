//! The four query calls that take an information class (M11, D1645): the
//! checks of [`nt_types::classes`]' row, in Windows' order, then the module
//! that has the class's value.
//!
//! The modules check no length, alignment or right of a class with a row that
//! says them; they decide the ones whose row says `Fit::Own`.

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::classes::{Call, Order, Row, Then, row, unknown};
use nt_types::{Handle, NtStatus};

use crate::process::{Proc, child_thread, process_of};
use crate::threads::thread_of;
use crate::{CallCtx, NtLayer};

/// Where a class's data goes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub buffer: u64,
    pub length: u32,
    pub return_length: Option<GuestPtr<u32>>,
}

/// A class's data, and what `ReturnLength` receives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Data {
    pub status: NtStatus,
    pub bytes: Vec<u8>,
    pub told: Option<u32>,
}

impl From<Vec<u8>> for Data {
    fn from(bytes: Vec<u8>) -> Data {
        Data { status: NtStatus::SUCCESS, told: Some(bytes.len() as u32), bytes }
    }
}

impl From<u32> for Data {
    fn from(v: u32) -> Data {
        v.to_le_bytes().to_vec().into()
    }
}

impl Data {
    /// Only a status and a return length.
    pub fn refused(status: NtStatus, told: Option<u32>) -> Data {
        Data { status, bytes: Vec::new(), told }
    }

    /// Success with nothing written and a return length of 0.
    pub fn nothing() -> Data {
        Data::refused(NtStatus::SUCCESS, Some(0))
    }

    /// The same data with another return length.
    pub fn telling(self, told: Option<u32>) -> Data {
        Data { told, ..self }
    }

    /// All of `bytes`, or `short` and their length if they do not fit.
    pub fn whole(bytes: Vec<u8>, length: u32, short: NtStatus) -> Data {
        match bytes.len() <= length as usize {
            true => bytes.into(),
            false => Data::refused(short, Some(bytes.len() as u32)),
        }
    }

    /// The first records of `size` bytes, for a length that is a multiple of
    /// it.
    pub fn records(mut bytes: Vec<u8>, length: u32, size: usize) -> Data {
        if length == 0 || !(length as usize).is_multiple_of(size) {
            return Data::refused(NtStatus::INFO_LENGTH_MISMATCH, Some(bytes.len() as u32));
        }
        bytes.truncate(length as usize);
        bytes.into()
    }

    fn reply(self, place: Place) -> NtReply {
        let mut outputs = Vec::new();
        if !self.bytes.is_empty() {
            outputs.push(Output::new(place.buffer, self.bytes));
        }
        if let (Some(at), Some(n)) = (place.return_length, self.told) {
            outputs.push(Output::u32(at, n));
        }
        NtReply::Out { status: self.status, outputs }
    }
}

/// What a row says before the class is answered: `Some` ends the call.
fn before(r: &Row) -> Option<Data> {
    match r.then {
        Then::Answers => None,
        // The runtime logs the class, once.
        Then::Lacks => Some(Data::refused(NtStatus::NOT_IMPLEMENTED, None)),
        Then::Refuses(status, told) => Some(Data::refused(status, told)),
    }
}

/// The row's length check.
fn fits(b: &NtLayer, r: &Row, call: Call, length: u32) -> Result<(), Data> {
    r.check_length(call, length, b.system.number_of_processors).map_err(|(s, told)| Data::refused(s, told))
}

/// `NtQuerySystemInformation`.
pub(crate) fn system(b: &NtLayer, class: u32, place: Place) -> Result<NtReply, NtStatus> {
    let Some(r) = row(Call::System, class, false) else {
        return Err(unknown(Call::System, false, place.buffer, place.length));
    };
    r.check_align(place.buffer, place.length).map_err(|(s, _)| s)?;
    if let Err(d) = fits(b, &r, Call::System, place.length) {
        return Ok(d.reply(place));
    }
    match before(&r) {
        Some(d) => Ok(d.reply(place)),
        None => crate::sysinfo::query(b, class, place).map(|d| d.reply(place)),
    }
}

/// `NtQuerySystemInformationEx`: no input is refused before the class is
/// looked at, and the input's length before the output's.
pub(crate) fn system_ex(b: &NtLayer, class: u32, input: &[u8], place: Place) -> Result<NtReply, NtStatus> {
    const CALL: Call = Call::SystemEx;
    if input.is_empty() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let Some(r) = row(CALL, class, false) else { return Err(unknown(CALL, false, place.buffer, place.length)) };
    r.check_align(place.buffer, place.length).map_err(|(s, _)| s)?;
    if !(r.input.0..=r.input.1).contains(&(input.len() as u32)) {
        return Err(r.bad_input);
    }
    if let Err(d) = fits(b, &r, CALL, place.length) {
        return Ok(d.reply(place));
    }
    match before(&r) {
        Some(d) => Ok(d.reply(place)),
        None => crate::sysinfo::query_ex(b, class, input, place).map(|d| d.reply(place)),
    }
}

/// `NtQueryInformationProcess`.
pub(crate) fn process(b: &mut NtLayer, h: Handle, class: u32, place: Place) -> Result<NtReply, NtStatus> {
    const CALL: Call = Call::Process;
    let Some(r) = row(CALL, class, false) else { return Err(unknown(CALL, false, place.buffer, place.length)) };
    r.check_align(place.buffer, place.length).map_err(|(s, _)| s)?;
    let p = match r.order {
        Order::Handle => {
            let p = process_of(b, h, r.rights)?;
            if let Err(d) = fits(b, &r, CALL, place.length) {
                return Ok(d.reply(place));
            }
            p
        }
        order => {
            if let Err(d) = fits(b, &r, CALL, place.length) {
                return Ok(d.reply(place));
            }
            match order {
                Order::NoHandle => Proc::Current,
                Order::Own if h != Handle::CURRENT_PROCESS => return Err(NtStatus::INVALID_PARAMETER),
                _ => process_of(b, h, r.rights)?,
            }
        }
    };
    match before(&r) {
        Some(d) => Ok(d.reply(place)),
        None => crate::procinfo::query(b, &p, class, place).map(|d| d.reply(place)),
    }
}

/// `NtQueryInformationThread`.
pub(crate) fn thread(b: &mut NtLayer, ctx: &CallCtx, h: Handle, class: u32, place: Place) -> Result<NtReply, NtStatus> {
    thread_data(b, ctx, h, class, place).map(|d| d.reply(place))
}

/// [`thread`]'s data, for a debugger's question about a thread of ours too.
pub(crate) fn thread_data(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    class: u32,
    place: Place,
) -> Result<Data, NtStatus> {
    const CALL: Call = Call::Thread;
    let Some(r) = row(CALL, class, false) else { return Err(unknown(CALL, false, place.buffer, place.length)) };
    r.check_align(place.buffer, place.length).map_err(|(s, _)| s)?;
    if r.order != Order::Handle
        && let Err(d) = fits(b, &r, CALL, place.length)
    {
        return Ok(d);
    }
    let t = match r.order {
        // The caller's own thread is what such a class is about.
        Order::NoHandle => thread_of(b, ctx, Handle::CURRENT_THREAD, 0)?,
        Order::Own if h != Handle::CURRENT_THREAD => return Err(NtStatus::INVALID_PARAMETER),
        _ => match child_thread(b, h, r.rights)? {
            Some(c) => {
                if let Err(d) = fits(b, &r, CALL, place.length) {
                    return Ok(d);
                }
                return match before(&r) {
                    Some(d) => Ok(d),
                    None => crate::process::query_thread(&c, class).map(Data::from),
                };
            }
            None => thread_of(b, ctx, h, r.rights)?,
        },
    };
    if let Err(d) = fits(b, &r, CALL, place.length) {
        return Ok(d);
    }
    match before(&r) {
        Some(d) => Ok(d),
        None => crate::threads::query(b, ctx, &t, class, place),
    }
}
