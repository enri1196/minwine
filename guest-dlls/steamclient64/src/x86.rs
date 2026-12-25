//! What a 32-bit game needs beyond its own thunks (D1180).
//!
//! The client is the host's 64-bit one and shares the process, so a buffer or a
//! struct of the game's is the client's to use as it is. Two things are not: a
//! pointer inside the game's memory is 4 bytes where the client reads 8, and what
//! the client answers with a pointer to lies above 4 GiB. The first are widened
//! into arrays of this DLL's for the call ([`convert`]); of the second the game gets
//! copies ([`op::CLIENT_TEXT`], [`op::CLIENT_READ`]):
//!
//! - a text or a `gameserveritem_t` a method returns has one copy for each address
//!   of the client's, which is written again when the client's differs, so a game
//!   may keep the pointer as long as Windows' client lets it; a request's servers go
//!   with it ([`Copies`]);
//! - a callback's struct, and what an HTML surface's points to, lies in a block that
//!   goes with `Steam_FreeLastCallback` ([`next_callback`]);
//! - an `HServerListRequest`, a pointer of the client's nobody reads, is a small
//!   number ([`Requests`]);
//! - a networking message is one of this DLL's (`steam_abi::net_message::x86`).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use guest_common::log::Once;
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;
use nt_types::abi::Plain;
use steam_abi::{
    self as st, BLOCK_SLOTS, CallbackMsg, Conv, net_config,
    net_message::x86 as message,
    op,
    x86::{Pointee, callback, callback_msg, function_value, option, requests::Requests},
};

use crate::imports::HeapBlock;
use crate::{NAME, call, dec, first_time, forward, handle_of, say};

/// A struct a thunk takes by value: `W` stack words.
#[repr(C)]
pub(crate) struct Mem<const W: usize>([u32; W]);

impl<const W: usize> Mem<W> {
    /// Its address, for the length of the call.
    pub(crate) fn addr(&self) -> u64 {
        self.0.as_ptr() as u64
    }
}

/// An argument to convert, by its number.
pub(crate) enum Fix {
    /// An `HServerListRequest` of [`REQUESTS`].
    Handle(usize),
    /// A `const SteamParamStringArray_t *`.
    Strings(usize),
    /// A `char **` the client writes a text's address to.
    TextOut(usize),
    /// The address of one pointer.
    Pointer(usize),
    /// An array of `SteamNetworkingConfigValue_t`, and the argument that is its
    /// length.
    Options(usize, usize),
}

/// What becomes of the client's answer.
pub(crate) enum Back {
    Value,
    /// A text's address.
    Text,
    /// The address of so many bytes.
    Data(u32),
    /// An `HServerListRequest`; the last argument is the response object.
    Handle,
}

static LINES: Once = Once::new();

fn no_memory() {
    LINES.log(1, &[NAME, b": no memory for what the client answered; the game gets NULL (D1180)"]);
}

// ------------------------------------------------------------- copies

/// What precedes a copy's bytes: the next copy of its bucket, how many bytes it has
/// room for, the client's address, and the request it goes with, 0 for none.
#[repr(C)]
struct Copy {
    next: u32,
    room: u32,
    theirs: u64,
    request: u32,
    // The copy is 8-byte aligned, as the client's is.
    _pad: u32,
}

/// The copies of what the client's methods returned, by the client's address.
/// They stay as long as the process, as the client's own texts mostly do; so does a
/// copy that grew too small for its text, for the game may have it. What goes with a
/// server list request goes when the game releases that (D1183).
struct Copies([u32; 256]);

static COPIES: SpinLock<Copies> = SpinLock::new(Copies([0; 256]));

impl Copies {
    /// The game's address for `bytes`, which are the client's at `theirs` as long as
    /// `request` lives; 0 without memory.
    fn keep(&mut self, theirs: u64, request: u32, bytes: &[u8]) -> u64 {
        let bucket = &mut self.0[(theirs >> 4 ^ theirs >> 12) as usize % 256];
        let mut copy = GuestPtr::<Copy>::new(u64::from(*bucket));
        while !copy.is_null()
            && (field!(copy, Copy.theirs).read() != theirs
                || field!(copy, Copy.request).read() != request
                || (field!(copy, Copy.room).read() as usize) < bytes.len())
        {
            copy = GuestPtr::new(field!(copy, Copy.next).read().into());
        }
        if copy.is_null() {
            // Room to grow, so that a changing text does not take a new one each time.
            let room = bytes.len().next_multiple_of(32);
            let Some(b) = HeapBlock::new((size_of::<Copy>() + room) as u64) else { return 0 };
            copy = GuestPtr::new(b.into_raw());
            field!(copy, Copy.next).write(*bucket);
            field!(copy, Copy.room).write(room as u32);
            field!(copy, Copy.theirs).write(theirs);
            field!(copy, Copy.request).write(request);
            *bucket = copy.addr() as u32;
            ptr::write_bytes(copy.add(1).cast(), bytes);
        } else if ptr::bytes(copy.add(1).addr(), bytes.len()) != bytes {
            // Only when it changed: another thread may be reading it.
            ptr::write_bytes(copy.add(1).cast(), bytes);
        }
        copy.add(1).addr()
    }

    /// Free what goes with `request`, which the game releases.
    fn release(&mut self, request: u32) {
        if request == 0 {
            return;
        }
        for bucket in &mut self.0 {
            let mut before = GuestPtr::<Copy>::new(0);
            let mut at = *bucket;
            while at != 0 {
                let copy = GuestPtr::<Copy>::new(at.into());
                let next = field!(copy, Copy.next).read();
                if field!(copy, Copy.request).read() != request {
                    before = copy;
                } else {
                    if before.is_null() {
                        *bucket = next;
                    } else {
                        field!(before, Copy.next).write(next);
                    }
                    drop(HeapBlock::from_raw(at.into()));
                }
                at = next;
            }
        }
    }
}

/// The game's copy of the client's text at `theirs`; NULL for NULL.
fn text(theirs: u64) -> u64 {
    if theirs == 0 {
        return 0;
    }
    let mut short = [0u8; 256];
    let len = client_text(theirs, ptr::addr_of(&mut short), short.len() as u64);
    let copy = if len == 0 {
        0
    } else if len <= short.len() as u64 {
        COPIES.with(|c| c.keep(theirs, 0, &short[..len as usize]))
    } else {
        long_text(theirs, len)
    };
    if copy == 0 {
        no_memory();
    }
    copy
}

fn long_text(theirs: u64, mut len: u64) -> u64 {
    // Another thread's call can make the client's text longer in between.
    for _ in 0..4 {
        let Some(b) = HeapBlock::new(len) else { return 0 };
        let room = len;
        len = client_text(theirs, b.addr(), room);
        if len != 0 && len <= room {
            return COPIES.with(|c| c.keep(theirs, 0, ptr::bytes(b.addr(), len as usize)));
        }
    }
    0
}

/// The client's text at `theirs` into `room` bytes at `to`: its length with the
/// NUL, and nothing written when that is more; 0 when it cannot be read.
fn client_text(theirs: u64, to: u64, room: u64) -> u64 {
    call(op::CLIENT_TEXT, &[theirs, to, room]).unwrap_or(0)
}

/// `len` bytes of the client's into the game's memory.
fn client_read(theirs: u64, to: u64, len: u64) -> bool {
    len == 0 || call(op::CLIENT_READ, &[theirs, to, len]).is_ok()
}

/// The game's copy of the client's `len` bytes at `theirs`, which go with the
/// game's `request` (0 for none); NULL for NULL.
fn data(theirs: u64, request: u32, len: u32) -> u64 {
    if theirs == 0 {
        return 0;
    }
    let copy = HeapBlock::new(u64::from(len))
        .filter(|b| client_read(theirs, b.addr(), u64::from(len)))
        .map_or(0, |b| COPIES.with(|c| c.keep(theirs, request, ptr::bytes(b.addr(), len as usize))));
    if copy == 0 {
        no_memory();
    }
    copy
}

// ------------------------------------------------------------- server list requests

/// The client's requests by the game's numbers.
static REQUESTS: SpinLock<Requests> = SpinLock::new(Requests::new());

// ------------------------------------------------------------- methods

/// An array of the game's with 8 bytes for each of the `count` pointers at
/// `array`.
fn pointers(array: u64, count: u32) -> Option<HeapBlock> {
    let wide = HeapBlock::new(8 * u64::from(count).max(1))?;
    for i in 0..count as usize {
        GuestPtr::<u64>::new(wide.addr()).add(i).write(GuestPtr::<u32>::new(array).add(i).read().into());
    }
    Some(wide)
}

/// A forwarded method with something to convert.
pub(crate) fn convert(index: u16, slot: u16, this: u64, args: &[u64], fixes: &[Fix], back: Back) -> u64 {
    // The most a method has is two arrays of strings.
    const FIXES: usize = 2;
    let releases = st::method(index, slot).is_some_and(|m| m.conv == Conv::ReleaseRequest);
    let mut given = [0u64; BLOCK_SLOTS - 2];
    given[..args.len()].copy_from_slice(args);
    // What the arguments point to, until the client has answered.
    let mut blocks = [const { None::<HeapBlock> }; FIXES];
    let mut strings = [[0u64; 2]; FIXES];
    let mut out = [0u64; FIXES];
    for (((fix, block), strings), out) in fixes.iter().zip(&mut blocks).zip(&mut strings).zip(&mut out) {
        let (at, made) = match *fix {
            Fix::Handle(i) if releases => {
                // First what goes with the request, then its number, then the
                // client's: nothing finds a request there that is no more (D1183).
                COPIES.with(|c| c.release(args[i] as u32));
                (i, Some(REQUESTS.with(|r| r.take(args[i] as u32))))
            }
            Fix::Handle(i) => (i, Some(REQUESTS.with(|r| r.get(args[i] as u32)))),
            Fix::TextOut(i) if args[i] != 0 => {
                *out = ptr::read_ptr(args[i]);
                (i, Some(ptr::addr_of(out)))
            }
            Fix::Strings(i) if args[i] != 0 => {
                // `{ const char **m_ppStrings; int32 m_nNumStrings; }`
                let [array, count] = GuestPtr::<[u32; 2]>::new(args[i]).read();
                let array = u64::from(array);
                let n = if array == 0 { 0 } else { (count as i32).max(0) as u32 };
                *block = pointers(array, n);
                *strings = [if array == 0 { 0 } else { block.as_ref().map_or(0, |b| b.addr()) }, u64::from(count)];
                (i, block.is_some().then(|| ptr::addr_of(strings)))
            }
            Fix::Pointer(i) if args[i] != 0 => {
                strings[0] = ptr::read_ptr(args[i]);
                (i, Some(ptr::addr_of(strings)))
            }
            Fix::Options(i, count) if args[i] != 0 && (1..=net_config::MAX_OPTIONS).contains(&(args[count] as u32)) => {
                *block = options(args[i], args[count] as u32);
                (i, block.as_ref().map(|b| b.addr()))
            }
            // NULL, and a count the host answers for.
            Fix::TextOut(i) | Fix::Strings(i) | Fix::Pointer(i) | Fix::Options(i, _) => (i, Some(args[i])),
        };
        let Some(made) = made else {
            if first_time(index, slot) {
                say(index, slot, b"has no memory for its arguments; it returns 0 (D1180)");
            }
            return 0;
        };
        given[at] = made;
    }
    let response = args.last().map_or(0, |&a| a as u32);
    // The request's number before the client is asked: one without is none the game
    // could release (D1183).
    let number = match back {
        Back::Handle => match REQUESTS.with(|r| r.reserve(response)) {
            Some(n) => n,
            None => {
                LINES.log(2, &[NAME, b": more than 1024 server list requests; the game gets NULL (D1180)"]);
                return 0;
            }
        },
        _ => 0,
    };
    let r = forward(index, slot, this, &given[..args.len()]);
    for (fix, out) in fixes.iter().zip(out) {
        if let Fix::TextOut(i) = *fix
            && args[i] != 0
            // Only what the client wrote: a method that fails writes nothing.
            && out != ptr::read_ptr(args[i])
        {
            ptr::write_ptr(args[i], text(out));
        }
    }
    match back {
        Back::Value => r,
        Back::Text => text(r),
        Back::Data(len) => {
            let of = fixes.iter().find_map(|f| if let Fix::Handle(i) = *f { Some(args[i] as u32) } else { None });
            data(r, of.unwrap_or(0), len)
        }
        Back::Handle => REQUESTS.with(|t| t.returned(number, response, r)).into(),
    }
}

/// The options with 8-byte pointers.
fn options(array: u64, count: u32) -> Option<HeapBlock> {
    const _: () = assert!(size_of::<[u64; 2]>() == net_config::OPTION_SIZE);
    let copy = HeapBlock::new(net_config::OPTION_SIZE as u64 * u64::from(count))?;
    let theirs = GuestPtr::<[u64; 2]>::new(array);
    for i in 0..count as usize {
        GuestPtr::new(copy.addr()).add(i).write(option(theirs.add(i).read()));
    }
    Some(copy)
}

/// `SetConfigValue(value, scope, scope object, data type, const void *pArg)`: a
/// function is where `pArg` points, in 4 bytes.
pub(crate) fn net_config_set(index: u16, slot: u16, this: u64, args: &[u64]) -> u64 {
    let &[value, scope, object, kind, data] = args else { return 0 };
    let mut function = 0u64;
    let data = if kind as i32 == net_config::TYPE_PTR && data != 0 {
        function = ptr::read_ptr(data);
        ptr::addr_of(&mut function)
    } else {
        data
    };
    let r = forward(index, slot, this, &[value, scope, object, kind, data]);
    // The host has read it.
    core::hint::black_box(function);
    r
}

/// `GetConfigValue(value, scope, scope object, ESteamNetworkingConfigDataType *,
/// void *pResult, size_t *cbResult)`: the size, and a function that is the value,
/// are 4 bytes wide.
pub(crate) fn net_config_get(index: u16, slot: u16, this: u64, args: &[u64]) -> u64 {
    let &[value, scope, object, kind, data, size] = args else { return 0 };
    let theirs = (size != 0).then(|| ptr::read_u32(size));
    let mut room = u64::from(theirs.unwrap_or(0));
    let function = net_config::is_function(value as i32);
    let mut address = 0u64;
    let to = if function && data != 0 {
        room = 8;
        ptr::addr_of(&mut address)
    } else {
        data
    };
    let sizes = if size == 0 { 0 } else { ptr::addr_of(&mut room) };
    let r = forward(index, slot, this, &[value, scope, object, kind, to, sizes]);
    let (result, written) = if function {
        let a = function_value(r as i32, data != 0, theirs);
        if a.address {
            ptr::write_ptr(data, address);
        }
        (u64::from(a.result as u32), a.size)
    } else {
        (r, Some(room as u32))
    };
    if let Some(n) = written.filter(|_| size != 0) {
        ptr::write_u32(size, n);
    }
    result
}

// ------------------------------------------------------------- callbacks

/// The block of each pipe's callback the game has: the pipe and the block, 0 for a
/// free place.
static CALLBACKS: SpinLock<[(u32, u32); 64]> = SpinLock::new([(0, 0); 64]);

/// The game's struct for the client's `size` bytes at `param` of callback `id`: the
/// block and the struct's size. `None` without memory.
fn payload(id: i32, param: u64, size: u32) -> Option<(HeapBlock, u32)> {
    let Some(c) = callback(id) else {
        let b = HeapBlock::new(u64::from(size))?;
        return client_read(param, b.addr(), u64::from(size)).then_some((b, size));
    };
    if !c.is_known(size as usize) {
        let (mut n, mut m) = ([0; 10], [0; 10]);
        LINES.log(
            16,
            &[
                NAME,
                b": callback ",
                dec(id as u32, &mut n),
                b" came with ",
                dec(size, &mut m),
                b" bytes, not the description's; the game gets it without its texts (D1183)",
            ],
        );
    }
    // One of the HTML surface's, all of which are shorter than this.
    let mut theirs = [0u8; 128];
    let n = theirs.len().min(size as usize);
    let theirs = &mut theirs[..n];
    if !client_read(param, theirs.as_ptr() as u64, n as u64) {
        return None;
    }
    let theirs = &*theirs;
    let len = |p: &Pointee| match *p {
        Pointee::Text(at) => client_text(at, 0, 0),
        Pointee::Bytes(_, n) => u64::from(n),
    };
    // The struct, then what it points to, each aligned.
    let room = |n: u64| n.next_multiple_of(8);
    let whole = c.pointers(theirs).map(|(_, p)| room(len(&p))).sum::<u64>() + room(c.size.into());
    // A text that grew since is one that does not fit any more: it is NULL.
    let b = HeapBlock::new_zeroed(whole)?;
    let end = b.addr() + whole;
    for (at, bytes) in c.plain(theirs) {
        ptr::write_bytes(GuestPtr::new(b.addr() + u64::from(at)), bytes);
    }
    let mut next = b.addr() + room(c.size.into());
    for (at, p) in c.pointers(theirs) {
        let n = match p {
            Pointee::Text(text) => client_text(text, next, end - next),
            Pointee::Bytes(from, n) if client_read(from, next, n.into()) => n.into(),
            Pointee::Bytes(..) => 0,
        };
        if n != 0 && n <= end - next {
            ptr::write_ptr(b.addr() + u64::from(at), next);
            next += room(n);
        }
    }
    Some((b, c.size.into()))
}

/// The next callback of `pipe` into the game's 16-byte `CallbackMsg_t` at `msg`,
/// its struct in the game's heap until [`free_callback`].
pub(crate) fn next_callback(pipe: u32, msg: u64) -> bool {
    let mut raw = [0u8; CallbackMsg::SIZE];
    if msg == 0 || call(op::BGET_CALLBACK, &[pipe.into(), ptr::addr_of(&mut raw)]) != Ok(1) {
        return false;
    }
    let Some(m) = CallbackMsg::read_from(&raw) else { return false };
    let made = if m.param == 0 {
        Some((0, m.size))
    } else {
        payload(m.id, m.param, m.size.max(0) as u32).map(|(b, size)| (b.into_raw(), size as i32))
    };
    let Some((param, size)) = made else {
        let mut b = [0; 10];
        LINES.log(4, &[NAME, b": callback ", dec(m.id as u32, &mut b), b" is lost: no memory for it (D1180)"]);
        // So that the pipe moves on.
        let _ = call(op::FREE_LAST_CALLBACK, &[pipe.into()]);
        return false;
    };
    let old = CALLBACKS.with(|all| {
        let place = all.iter().position(|p| p.0 == pipe).or_else(|| all.iter().position(|p| p.0 == 0))?;
        Some(core::mem::replace(&mut all[place], (pipe, param as u32)).1)
    });
    // One the game did not free before it asked again. Without a place (more pipes
    // than a process has) the block stays.
    drop(old.and_then(|b| HeapBlock::from_raw(b.into())));
    GuestPtr::<[u32; 4]>::new(msg).write(callback_msg(m.user, m.id, param as u32, size));
    true
}

/// The game is done with the callback of `pipe`.
pub(crate) fn free_callback(pipe: u32) {
    let block = CALLBACKS.with(|all| all.iter_mut().find(|p| p.0 == pipe).map_or(0, |p| core::mem::take(p).1));
    drop(HeapBlock::from_raw(block.into()));
}

// ------------------------------------------------------------- response objects

/// The calls of a response object's methods: `__thiscall`, a 64-bit id in two
/// words, a server list request as the game's number of it.
pub(crate) mod respond {
    use guest_common::ptr::frame32::call_this;
    use nt_types::narrow;

    pub fn list(f: u64, this: u64, request: u64, n: u32) {
        // One the game has released has no number: the client called before that.
        if let Some(request) = super::REQUESTS.with(|r| r.called(narrow(this), request)) {
            call_this(narrow(f), narrow(this), &[request, n]);
        }
    }
    pub fn one(f: u64, this: u64, server: u64) {
        call_this(narrow(f), narrow(this), &[narrow(server)]);
    }
    pub fn player(f: u64, this: u64, name: u64, score: u32, time: f32) {
        call_this(narrow(f), narrow(this), &[narrow(name), score, time.to_bits()]);
    }
    pub fn rule(f: u64, this: u64, rule: u64, value: u64) {
        call_this(narrow(f), narrow(this), &[narrow(rule), narrow(value)]);
    }
    pub fn friend(f: u64, this: u64, id: u64, name: u64, member: u32) {
        call_this(narrow(f), narrow(this), &[id as u32, (id >> 32) as u32, narrow(name), member]);
    }
    pub fn nothing(f: u64, this: u64) {
        call_this(narrow(f), narrow(this), &[]);
    }
}

// ------------------------------------------------------------- networking messages

/// The `ISteamNetworkingUtils` the game allocates its messages with, whose method
/// allocates the client's copies of them: the object, and the interface and the
/// slot.
static UTILS: AtomicU64 = AtomicU64::new(0);
static ALLOCATE: AtomicU32 = AtomicU32::new(0);

/// `m_pfnRelease` of a message the game has.
extern "C" fn release_message(m: u32) {
    message::release(&Game, m);
}

/// `m_pfnFreeData` of a message with its data behind it.
extern "C" fn free_message_data(_m: u32) {}

/// The process as `steam_abi::net_message::x86` needs it.
struct Game;

impl message::Guest for Game {
    fn read(&self, from: u64, to: &mut [u8]) -> bool {
        client_read(from, to.as_mut_ptr() as u64, to.len() as u64)
    }
    fn read_to(&self, from: u64, to: u32, len: u32) -> bool {
        client_read(from, to.into(), len.into())
    }
    fn write(&self, to: u64, from: &[u8]) -> bool {
        call(op::CLIENT_WRITE, &[to, from.as_ptr() as u64, from.len() as u64]).is_ok()
    }
    fn write_from(&self, to: u64, from: u32, len: u32) -> bool {
        call(op::CLIENT_WRITE, &[to, from.into(), len.into()]).is_ok()
    }
    fn alloc(&self, len: u32) -> u32 {
        HeapBlock::new_zeroed(len.into()).map_or(0, |b| b.into_raw() as u32)
    }
    fn free(&self, block: u32) {
        drop(HeapBlock::from_raw(block.into()));
    }
    fn load(&self, at: u32, to: &mut [u8]) {
        ptr::read_bytes_into(GuestPtr::new(at.into()), to);
    }
    fn store(&self, at: u32, from: &[u8]) {
        ptr::write_bytes(GuestPtr::new(at.into()), from);
    }
    fn release_fn(&self) -> u32 {
        release_message as extern "C" fn(u32) as usize as u32
    }
    fn free_fn(&self) -> u32 {
        free_message_data as extern "C" fn(u32) as usize as u32
    }
    fn call_game(&self, function: u32, m: u32) {
        ptr::cdecl::call1(function.into(), m.into());
    }
    fn call_client(&self, function: u64, m: u64) {
        let _ = call(op::MESSAGE_FUNCTION, &[function, m]);
    }
    fn allocate(&self, len: u32) -> u64 {
        let (utils, at) = (UTILS.load(Ordering::Acquire), ALLOCATE.load(Ordering::Relaxed));
        let m = if utils == 0 { 0 } else { forward((at >> 16) as u16, at as u16, utils, &[len.into()]) };
        if m == 0 {
            LINES.log(8, &[NAME, b": the client has no message for one of the game's; it is not sent (D1180)"]);
        }
        m
    }
}

/// `ISteamNetworkingUtils::AllocateMessage(int cbAllocateBuffer)`.
pub(crate) fn allocate_message(index: u16, slot: u16, this: u64, args: &[u64]) -> u64 {
    if (args[0] as i32) < 0 || handle_of(index, this).is_none() {
        return 0;
    }
    ALLOCATE.store(u32::from(index) << 16 | u32::from(slot), Ordering::Relaxed);
    UTILS.store(this, Ordering::Release);
    message::allocate(&Game, args[0] as u32).into()
}

/// A method that gives the game messages: its last two arguments are the game's
/// array and the array's length.
pub(crate) fn receive_messages(index: u16, slot: u16, this: u64, args: &[u64]) -> u64 {
    let mut given = [0u64; BLOCK_SLOTS - 2];
    given[..args.len()].copy_from_slice(args);
    let at = args.len() - 2;
    let n = message::receive(&Game, args[at] as u32, args[at + 1] as i32, |room, n| {
        given[at] = ptr::addr_of(&mut room[0]);
        given[at + 1] = u64::from(n as u32);
        forward(index, slot, this, &given[..args.len()]) as i32
    });
    u64::from(n as u32)
}

/// `SendMessages(nMessages, pMessages, pOutMessageNumberOrResult[,
/// bDeleteFailedMessages])`; without the last argument failed messages are deleted.
pub(crate) fn send_messages(index: u16, slot: u16, this: u64, args: &[u64]) -> u64 {
    if handle_of(index, this).is_none() {
        return forward(index, slot, this, args);
    }
    let delete = args.get(3).is_none_or(|v| v & 0xff != 0);
    // The client's copies are its own to delete, whatever becomes of the game's.
    message::send(&Game, (args[0] as i32, args[1] as u32, args[2] as u32), delete, |messages, results| {
        let part = [messages.len() as u64, ptr::addr_of(&mut messages[0]), ptr::addr_of(&mut results[0]), 1];
        forward(index, slot, this, &part[..args.len()]);
    });
    0
}
