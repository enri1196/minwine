//! EM_STREAMIN and EM_STREAMOUT: text by way of a callback of the program's.

use controls::richedit as re;
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::EditStream;

use crate::control::{Control, Put};
use crate::message::{EM_GETLIMITTEXT, LResult};
use crate::ptr::{GuestFn, GuestPtr, start_of_mut};
use crate::text::{self, B};

const SF_TEXT: u32 = 1;
const SF_RTF: u32 = 2;
const SF_UNICODE: u32 = 0x10;
const SF_USECODEPAGE: u32 = 0x20;
const SFF_SELECTION: u32 = 0x8000;

const E_FAIL: u32 = 0x8000_4005;

/// The cookie, the bytes, how many, and how many of them were moved.
type StreamFn = extern "system" fn(Ptr, GuestPtr<u8>, i32, GuestPtr<i32>) -> u32;
/// The bytes asked of or given to a stream's callback at a time.
const CHUNK: usize = 4096;

/// The program's callback, and the cookie it gets.
struct Callback {
    call: GuestFn<StreamFn>,
    cookie: Ptr,
}

impl Callback {
    fn of(stream: GuestPtr<EditStream>) -> Callback {
        let es = stream.read();
        Callback { call: GuestFn::new(nt_types::wide(es.callback)), cookie: es.cookie }
    }

    /// Have it move the bytes of `data`: how many it did, or its error.
    fn moved(&self, data: &mut [u8]) -> (usize, u32) {
        let mut moved = 0i32;
        let error = self.call.call((self.cookie, start_of_mut(data), data.len() as i32, GuestPtr::of(&mut moved)));
        (moved.clamp(0, data.len() as i32) as usize, error)
    }

    /// The bytes it gives, up to a call that gives none, and its error.
    fn read(&self) -> (B, u32) {
        let mut data = text::bytes();
        loop {
            let at = data.len();
            data.resize(at + CHUNK, 0);
            let (got, error) = self.moved(&mut data[at..]);
            data.truncate(at + got);
            if error != 0 || got == 0 {
                return (data, error);
            }
        }
    }

    /// Give it `data`; the bytes it took, and its error.
    fn write(&self, data: &mut [u8]) -> (usize, u32) {
        let mut done = 0;
        while done < data.len() {
            let end = data.len().min(done + CHUNK);
            let (took, error) = self.moved(&mut data[done..end]);
            if error != 0 || took == 0 {
                return (done, error);
            }
            done += took;
        }
        (done, 0)
    }
}

fn code_page(format: u32) -> u32 {
    if format & SF_USECODEPAGE != 0 { format >> 16 } else { text::CP_ACP }
}

impl Control {
    /// EM_STREAMIN: show the callback's text. The characters read.
    pub(crate) fn stream_in(self, format: u32, stream: GuestPtr<EditStream>) -> LResult {
        let (data, mut error) = Callback::of(stream).read();
        let mut t = if format & SF_RTF != 0 {
            text::rtf(&data).unwrap_or_else(|| {
                // No RTF: an error of the control's own (its value is inferred).
                if error == 0 && !data.is_empty() {
                    error = E_FAIL;
                }
                text::units()
            })
        } else if format & SF_UNICODE != 0 {
            let mut t = text::units();
            t.extend(data.as_chunks().0.iter().map(|&c| u16::from_ne_bytes(c)));
            t
        } else {
            text::from_code_page(code_page(format), &data)
        };
        field!(stream, EditStream.error).write(error);
        if error != 0 && t.is_empty() {
            return LResult::ZERO;
        }
        if format & SF_TEXT != 0 {
            // The limit holds for text that is not RTF (Windows documentation of
            // EM_EXLIMITTEXT).
            t.truncate(self.ask(EM_GETLIMITTEXT).uint() as usize);
        }
        self.put(&t, if format & SFF_SELECTION != 0 { Put::Selection { undo: false } } else { Put::Whole });
        LResult::number(t.len() as u64)
    }

    /// EM_STREAMOUT: give the callback the text or the selection. The bytes
    /// given.
    pub(crate) fn stream_out(self, format: u32, stream: GuestPtr<EditStream>) -> LResult {
        let all = self.text();
        let part = if format & SFF_SELECTION != 0 { all.part(self.selection()) } else { &all.0[..] };
        let mut data = text::bytes();
        if format & (SF_RTF | SF_TEXT) == SF_RTF {
            re::write_rtf(part, &self.face(), &mut |b| data.extend_from_slice(b));
        } else if format & SF_UNICODE != 0 {
            part.iter().for_each(|u| data.extend_from_slice(&u.to_ne_bytes()));
        } else {
            data = text::to_code_page(code_page(format), part);
        }
        let (done, error) = Callback::of(stream).write(&mut data);
        field!(stream, EditStream.error).write(error);
        LResult::number(done as u64)
    }
}
