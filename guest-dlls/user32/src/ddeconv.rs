//! The conversations of the Dynamic Data Exchange Management Library (M11,
//! P13, D1316): connecting, a client's transactions, a server's callbacks,
//! advise loops and the end. The rest of the library is [`crate::old::ddeml`].
//!
//! Each side has a window that the partner's messages come to. Answers to a
//! client's transactions are taken at once; everything the program's callback
//! must see waits in the conversation's queue while its callbacks are blocked
//! (CBR_BLOCK, DdeEnableCallback).

use alloc::vec::Vec;

use ::dde::gate::{self, Gate};
use ::dde::links::{Link, Links};
use ::dde::xact::{self, Answer, Done, Xact, Xacts};
use ::dde::{bits, err, msg, names, push, timeout_error, words, xtyp};
use nt_types::abi::Msg;
use nt_types::window::send as sf;
use nt_types::{Ptr, SPtr};

use crate::old::dde as wire;
use crate::old::dde::{Bytes, atom_delete, atom_keep, free_block};
use crate::old::ddeml::{
    BLOCK, CONV_CLASSES, GO_ON, HEAP, View, callback, drop_data, fail, fail_here, new_data, new_window, pass_data,
    state, view,
};
use crate::old::imports::{self as k, ProcessHeap};
use crate::old::ptr::{self, GuestPtr};

const TIMEOUT_ASYNC: u32 = u32::MAX;
const QID_SYNC: u32 = u32::MAX;

/// What waits for the callback.
#[derive(Clone, Copy, Debug)]
enum Work {
    /// A partner's message, its two values unpacked.
    Message { message: u32, lo: u64, hi: u64 },
    /// An asynchronous transaction ended, with its data object.
    Complete { done: Done, data: u64 },
}

impl Work {
    /// The transaction the callback gets, as its class says whether it can be
    /// blocked.
    fn kind(&self) -> u32 {
        match self {
            Work::Complete { .. } => xtyp::XACT_COMPLETE,
            Work::Message { message, .. } => match *message {
                msg::ADVISE => xtyp::ADVSTART,
                msg::UNADVISE => xtyp::ADVSTOP,
                msg::REQUEST => xtyp::REQUEST,
                msg::POKE => xtyp::POKE,
                msg::EXECUTE => xtyp::EXECUTE,
                _ => xtyp::ADVDATA,
            },
        }
    }
}

pub(crate) struct Conv {
    id: u64,
    instance: u32,
    window: u64,
    partner: u64,
    client: bool,
    /// Atoms the conversation counts; `requested` is `service` for a server.
    service: u16,
    requested: u16,
    topic: u16,
    list: u64,
    user: u64,
    context: [u32; 9],
    /// The partner is the same instance.
    itself: bool,
    /// The program ended it: no handle any more, only the partner's last
    /// messages are awaited.
    closing: bool,
    /// The partner ended it; its DISCONNECT callback may be running.
    ended: bool,
    gate: Gate,
    /// A callback for its queue is running.
    busy: bool,
    queue: Vec<Work, ProcessHeap>,
    xacts: Xacts<ProcessHeap>,
    /// The transaction XTYP_XACT_COMPLETE is being called for.
    current: Option<Xact>,
    links: Links<ProcessHeap>,
    /// The end of the synchronous transaction: its data object.
    result: Option<(Done, u64)>,
    error: u32,
}

/// A client that is connecting: its window takes the servers' answers.
pub(crate) struct Connect {
    window: u64,
    instance: u32,
    service: u16,
    context: [u32; 9],
    /// DdeConnectList's list; 0 takes the first server only.
    list: u64,
    /// The first conversation.
    first: u64,
}

/// What callers need of a conversation, copied out.
#[derive(Clone, Copy)]
struct Side {
    id: u64,
    window: u64,
    partner: u64,
    client: bool,
    topic: u16,
    itself: bool,
    view: View,
}

fn conv<R>(id: u64, f: impl FnOnce(&mut Conv) -> R) -> Option<R> {
    state(|s| s.convs.iter_mut().find(|c| c.id == id).map(f))
}

/// Conversation `id`, closing or not, when it is this thread's.
fn side(id: u64) -> Option<Side> {
    let (instance, window, partner, client, topic, itself) =
        conv(id, |c| (c.instance, c.window, c.partner, c.client, c.topic, c.itself))?;
    Some(Side { id, window, partner, client, topic, itself, view: view(instance)? })
}

/// The conversation the program names: not one it ended.
fn named(id: u64) -> Option<Side> {
    side(id).filter(|_| conv(id, |c| !c.closing) == Some(true))
}

/// Post a message to the partner; what it carries stays the caller's when it
/// fails.
fn post(s: &Side, m: u32, lo: u64, hi: u64) -> bool {
    post_to(s.window, s.partner, m, lo, hi)
}

fn post_to(window: u64, partner: u64, m: u32, lo: u64, hi: u64) -> bool {
    let lp = wire::pack(m, lo, hi);
    let packed = dde::packing(m) == dde::Pack::Block;
    if packed && lp == 0 {
        return false;
    }
    let n = nt_types::narrow;
    if crate::old::PostMessageW(n(partner), m, n(window), n(lp)) != 0 {
        return true;
    }
    if packed {
        wire::free_packed(m, lp);
    }
    false
}

/// Answer a message about `item`, whose atom goes along.
fn acknowledge(s: &Side, status: u16, item: u16) {
    if !post(s, msg::ACK, u64::from(status), u64::from(item)) {
        atom_delete(item);
    }
}

/// Post a WM_DDE_DATA of `bytes`: its block, 0 when it did not go.
fn post_data(s: &Side, option: u16, format: u16, bytes: &[u8], item: u16) -> u64 {
    let h = wire::new_block(&[&option.to_le_bytes(), &format.to_le_bytes(), bytes]);
    if h == 0 || !atom_keep(item) {
        free_block(h);
        return 0;
    }
    if !post(s, msg::DATA, h, u64::from(item)) {
        atom_delete(item);
        free_block(h);
        return 0;
    }
    h
}

// ------------------------------------------------------------ the partner's window

/// The class name of `hwnd` is one of the library's conversation windows':
/// `Some(Unicode)`.
fn library_window(hwnd: u64) -> Option<bool> {
    let mut name = [0u16; 32];
    let n = crate::old::state::GetClassNameW(nt_types::narrow(hwnd), nt_types::narrow(name.as_mut_ptr() as u64), 32);
    let name = &name[..n.max(0) as usize];
    CONV_CLASSES.iter().position(|c| c.split(|&u| u == 0).next() == Some(name)).map(|i| i % 2 == 1)
}

/// The partner's text is UTF-16.
fn partner_unicode(hwnd: u64) -> bool {
    library_window(hwnd).unwrap_or_else(|| crate::old::IsWindowUnicode(nt_types::narrow(hwnd)) != 0)
}

/// Commands for WM_DDE_EXECUTE between a Unicode and an ANSI side. Learn has
/// the message carry UTF-16 when both windows are Unicode and ANSI text
/// otherwise; that the library converts for its callers is inferred.
fn convert(b: &[u8], to_unicode: bool) -> Option<Bytes> {
    let mut v = Vec::new_in(HEAP);
    if to_unicode {
        let n = k::MultiByteToWideChar(0, 0, b.as_ptr() as u64, b.len() as i32, 0, 0).max(0);
        v.try_reserve_exact(2 * n as usize).ok()?;
        v.resize(2 * n as usize, 0);
        k::MultiByteToWideChar(0, 0, b.as_ptr() as u64, b.len() as i32, v.as_mut_ptr() as u64, n);
    } else {
        let units = (b.len() / 2) as i32;
        let n = k::WideCharToMultiByte(0, 0, b.as_ptr() as u64, units, 0, 0, 0, 0).max(0);
        v.try_reserve_exact(n as usize).ok()?;
        v.resize(n as usize, 0);
        k::WideCharToMultiByte(0, 0, b.as_ptr() as u64, units, v.as_mut_ptr() as u64, n, 0, 0);
    }
    Some(v)
}

/// The commands of `b`, whose length may be a block's: up to and with the
/// first NUL. `None` without one.
fn commands(b: &[u8], unicode: bool) -> Option<&[u8]> {
    if unicode {
        let n = b.as_chunks::<2>().0.iter().position(|u| *u == [0, 0])?;
        return Some(&b[..2 * n + 2]);
    }
    let n = b.iter().position(|&c| c == 0)?;
    Some(&b[..=n])
}

// ------------------------------------------------------------ connecting

fn default_context(v: &View) -> [u32; 9] {
    let [a, b, c] = wire::DEFAULT_QUALITY;
    // cb, wFlags, wCountryID, iCodePage, dwLangID, dwSecurity, qos.
    [36, 0, 0, if v.unicode { 1200 } else { 1004 }, 0, 0, a, b, c]
}

fn read_context(at: u64, v: &View) -> [u32; 9] {
    let mut c = default_context(v);
    if at != 0 {
        // A shorter structure has the rest as by default.
        let cb = ptr::read_u32(at).min(36);
        for (i, w) in c.iter_mut().enumerate().take(cb as usize / 4).skip(1) {
            *w = GuestPtr::<u32>::new(at).add(i).read();
        }
    }
    c
}

/// Look for servers of `service` and `topic` (0 for any); the first new
/// conversation, 0 for none.
fn connect(v: &View, service: u16, topic: u16, context: [u32; 9], list: u64) -> u64 {
    let window = new_window(&CONV_CLASSES[usize::from(v.unicode)]);
    if window == 0 {
        return 0;
    }
    let c = Connect { window, instance: v.id, service, context, list, first: 0 };
    if state(|s| push(&mut s.connects, c)) {
        let mut bytes = [0u8; 36];
        for (b, w) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(context) {
            *b = w.to_le_bytes();
        }
        let first = || state(|s| s.connects.iter().find(|c| c.window == window).map_or(0, |c| c.first));
        wire::broadcast(window, words(service.into(), topic.into()), Some(&bytes), || list == 0 && first() != 0);
    }
    let first =
        state(|s| s.connects.iter().position(|c| c.window == window).map_or(0, |at| s.connects.swap_remove(at).first));
    close_window(window);
    if first != 0 {
        crate::old::ddeml::watch(v.id);
    }
    first
}

/// Destroy a conversation window nothing uses any more.
fn close_window(window: u64) {
    let used = state(|s| s.convs.iter().any(|c| c.window == window) || s.connects.iter().any(|c| c.window == window));
    if !used {
        // Answers that came after the end.
        crate::old::ddeml::drain(window, msg::INITIATE, msg::EXECUTE, |m| {
            late(m.message, wire::unsigned(m.l_param));
        });
        crate::old::DestroyWindow(nt_types::narrow(window));
    }
}

fn thread_of(hwnd: u64) -> u32 {
    crate::old::state::GetWindowThreadProcessId(nt_types::narrow(hwnd), 0)
}

fn new_conv(id: u64, instance: u32, window: u64, partner: u64, service: u16, topic: u16) -> Conv {
    Conv {
        id,
        instance,
        window,
        partner,
        client: false,
        service,
        requested: service,
        topic,
        list: 0,
        user: 0,
        context: [0; 9],
        itself: false,
        closing: false,
        ended: false,
        gate: Gate::Open,
        busy: false,
        queue: Vec::new_in(HEAP),
        xacts: Xacts::new(HEAP),
        current: None,
        links: Links::new(HEAP),
        result: None,
        error: err::NONE,
    }
}

/// A server's answer to a connecting client's WM_DDE_INITIATE: 1 when the
/// conversation is on. The answer's two atoms are the client's now.
fn answered(window: u64, server: u64, lp: u64) -> u64 {
    let (service, topic) = (lp as u16, (lp >> 16) as u16);
    let thread = thread_of(server);
    let taken = state(|s| {
        let at = s.connects.iter().position(|c| c.window == window)?;
        let c = &s.connects[at];
        if c.list == 0 && c.first != 0 {
            return None;
        }
        let (instance, requested, context, list) = (c.instance, c.service, c.context, c.list);
        // A list has each server of a name and topic once: the old
        // conversation stays.
        let same = |o: &Conv| o.list == list && !o.closing && !o.ended && (o.service, o.topic) == (service, topic);
        if list != 0 && s.convs.iter().any(|o| same(o) && thread_of(o.partner) == thread) {
            return None;
        }
        let itself = s.convs.iter().any(|o| o.window == server && o.instance == instance);
        let id = u64::from(s.id());
        let n = Conv {
            client: true,
            requested,
            list,
            context,
            itself,
            ..new_conv(id, instance, window, server, service, topic)
        };
        if !push(&mut s.convs, n) {
            return None;
        }
        let c = &mut s.connects[at];
        c.first = if c.first == 0 { id } else { c.first };
        Some(requested)
    });
    if let Some(requested) = taken {
        atom_keep(requested);
        return 1;
    }
    atom_delete(service);
    atom_delete(topic);
    // One server too many: the library's knows from the 0, another one is
    // told.
    if library_window(server).is_none() {
        post_to(window, server, msg::TERMINATE, 0, 0);
    }
    0
}

/// WM_DDE_INITIATE at an instance's window, from `client`. The atoms of `lp`
/// stay the client's.
pub(crate) fn initiated(v: &View, client: u64, lp: u64) {
    let (service, topic) = (lp as u16, (lp >> 16) as u16);
    let (mine, context) = state(|s| {
        let c = s.connects.iter().find(|c| c.window == client);
        let given = c.map(|c| c.context).or_else(|| s.context.iter().rev().find(|c| c.0 == client).map(|c| c.1));
        (c.is_some_and(|c| c.instance == v.id), given)
    });
    if mine && v.flags & names::FAIL_SELF != 0 {
        return;
    }
    let Some((kind, name)) = state(|s| s.instance(v.id).and_then(|i| i.names.initiate(service, topic))) else {
        return;
    };
    let mut c = context.unwrap_or_else(|| default_context(v));
    let r = callback(v, kind, 0, 0, topic, name, 0, ptr::addr_of(&mut c), u64::from(mine));
    // The callback may have ended the instance.
    if view(v.id).is_none() {
        return;
    }
    if kind == xtyp::CONNECT {
        if r != 0 {
            open(v, client, name, topic, c, mine);
        }
        return;
    }
    let Some((pairs, _)) = pass_data(r) else { return };
    // HSZPAIRs up to one of two zeros.
    let word = size_of::<Ptr>();
    let hsz = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
    for p in pairs.chunks_exact(2 * word) {
        let (service, topic) = (hsz(p), hsz(&p[word..]));
        if service == 0 && topic == 0 {
            break;
        }
        open(v, client, service, topic, c, mine);
    }
}

/// The server's side of a new conversation: its window answers the client.
fn open(v: &View, client: u64, service: u16, topic: u16, context: [u32; 9], mine: bool) {
    // For the conversation, and for the answer, whose atoms the client
    // deletes.
    let kept = [service, topic, service, topic, service].map(|a| (a, atom_keep(a)));
    let undo = || kept.iter().filter(|a| a.1).for_each(|a| atom_delete(a.0));
    let window = if kept.iter().all(|a| a.1) { new_window(&CONV_CLASSES[2 + usize::from(v.unicode)]) } else { 0 };
    if window == 0 {
        return undo();
    }
    let id = state(|s| {
        let id = u64::from(s.id());
        let c = Conv { context, itself: mine, ..new_conv(id, v.id, window, client, service, topic) };
        if push(&mut s.convs, c) { id } else { 0 }
    });
    if id == 0 {
        crate::old::DestroyWindow(nt_types::narrow(window));
        return undo();
    }
    let lp = words(service.into(), topic.into());
    let taken = crate::old::send(client, msg::ACK, window, lp, sf::SYNC, 0, 0, 0, 0, false).unwrap_or(0);
    // A client of the library's that has a server already says so.
    if taken == 0 && library_window(client).is_some() {
        remove(id);
        return;
    }
    crate::old::ddeml::watch(v.id);
    callback(v, xtyp::CONNECT_CONFIRM, 0, id, topic, service, 0, 0, u64::from(mine));
}

/// `HCONV DdeConnect(DWORD, HSZ, HSZ, PCONVCONTEXT)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeConnect(instance: u32, service: Ptr, topic: Ptr, context: Ptr) -> u64 {
    let Some(v) = view(instance) else { return 0 };
    let (service, topic) = (nt_types::wide(service) as u16, nt_types::wide(topic) as u16);
    let c = read_context(nt_types::wide(context), &v);
    match connect(&v, service, topic, c, 0) {
        0 => fail(instance, err::NO_CONV_ESTABLISHED),
        id => id,
    }
}

/// `HCONVLIST DdeConnectList(DWORD, HSZ, HSZ, HCONVLIST, PCONVCONTEXT)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeConnectList(instance: u32, service: Ptr, topic: Ptr, old: Ptr, context: Ptr) -> u64 {
    let Some(v) = view(instance) else { return 0 };
    let (service, topic) = (nt_types::wide(service) as u16, nt_types::wide(topic) as u16);
    let old = nt_types::wide(old);
    let list = state(|s| {
        if old != 0 && !s.lists.contains(&(old, instance)) {
            return Err(err::INVALIDPARAMETER);
        }
        let id = u64::from(s.id());
        if !push(&mut s.lists, (id, instance)) {
            return Err(err::MEMORY_ERROR);
        }
        if old != 0 {
            s.lists.retain(|l| l.0 != old);
            for c in s.convs.iter_mut().filter(|c| c.list == old) {
                c.list = id;
            }
        }
        Ok(id)
    });
    let list = match list {
        Ok(l) => l,
        Err(e) => return fail(instance, e),
    };
    let c = read_context(nt_types::wide(context), &v);
    connect(&v, service, topic, c, list);
    if next_in(list, 0) == 0 {
        state(|s| s.lists.retain(|l| l.0 != list));
        return fail(instance, err::NO_CONV_ESTABLISHED);
    }
    list
}

/// The conversation of `list` after `previous` (0 for the first).
fn next_in(list: u64, previous: u64) -> u64 {
    state(|s| {
        let mut l = s.convs.iter().filter(|c| c.list == list && !c.closing).map(|c| c.id);
        if previous != 0 {
            l.find(|&id| id == previous)?;
        }
        l.next()
    })
    .unwrap_or(0)
}

/// The instance of list `list`, when it is this thread's.
fn list_of(list: u64) -> Option<View> {
    view(state(|s| s.lists.iter().find(|l| l.0 == list).map(|l| l.1))?)
}

/// `HCONV DdeQueryNextServer(HCONVLIST, HCONV)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeQueryNextServer(list: Ptr, previous: Ptr) -> u64 {
    let (list, previous) = (nt_types::wide(list), nt_types::wide(previous));
    if list_of(list).is_none() {
        return fail_here(err::INVALIDPARAMETER);
    }
    next_in(list, previous)
}

/// `BOOL DdeDisconnectList(HCONVLIST)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeDisconnectList(list: Ptr) -> u32 {
    let list = nt_types::wide(list);
    if list_of(list).is_none() {
        return fail_here(err::INVALIDPARAMETER) as u32;
    }
    loop {
        let id = next_in(list, 0);
        if id == 0 {
            break;
        }
        disconnect(id);
    }
    state(|s| s.lists.retain(|l| l.0 != list));
    1
}

/// `HCONV DdeReconnect(HCONV)`: a new conversation with the service and topic
/// of one the server ended, and its advise loops again. It works while the
/// old handle does: in the XTYP_DISCONNECT callback, or before the end was
/// noticed.
#[unsafe(no_mangle)]
pub extern "system" fn DdeReconnect(old: Ptr) -> u64 {
    let old = nt_types::wide(old);
    let Some(s) = named(old) else { return fail_here(err::NO_CONV_ESTABLISHED) };
    let dead = conv(old, |c| c.ended).unwrap_or(false) || crate::old::state::IsWindow(nt_types::narrow(s.partner)) == 0;
    if !s.client || !dead {
        return fail(s.view.id, err::INVALIDPARAMETER);
    }
    let Some((service, context)) = conv(old, |c| (c.service, c.context)) else { return 0 };
    let id = connect(&s.view, service, s.topic, context, 0);
    let Some(to) = side(id) else { return fail(s.view.id, err::NO_CONV_ESTABLISHED) };
    let mut n = 0;
    while let Some(l) = conv(old, |c| c.links.iter().nth(n).copied()).flatten() {
        n += 1;
        // Nobody waits for the answer; a refusal ends the loop again.
        let kind = xtyp::ADVSTART | if l.no_data { xtyp::NODATA } else { 0 } | if l.ack { xtyp::ACKREQ } else { 0 };
        if let Ok(x) = begin(&to, kind, l.item, l.format, None, true) {
            start_loop(id, &x);
            conv(id, |c| c.xacts.abandon(x.id));
        }
    }
    id
}

// ------------------------------------------------------------ the end

/// Take conversation `id` out with everything it holds.
fn remove(id: u64) {
    let Some(mut c) = state(|s| s.convs.iter().position(|c| c.id == id).map(|at| s.convs.remove(at))) else { return };
    while let Some(x) = c.xacts.ended() {
        // Nobody answered, so nobody freed what was sent.
        free_block(x.block);
        atom_delete(x.item);
    }
    while let Some(l) = c.links.stop(0, 0) {
        free_block(l.block);
        atom_delete(l.item);
    }
    for w in &c.queue {
        drop_work(*w);
    }
    if let Some((_, data)) = c.result {
        drop_data(data);
    }
    for a in [c.service, c.requested, c.topic] {
        atom_delete(a);
    }
    wire::settle(c.window, c.partner);
    close_window(c.window);
}

/// Drop what waited for the callback.
fn drop_work(w: Work) {
    match w {
        Work::Message { message, lo, hi } => discard(message, lo, hi),
        Work::Complete { done, data } => {
            drop_data(data);
            atom_delete(done.xact.item);
        }
    }
}

/// A message of a conversation that is over.
fn late(message: u32, lp: u64) {
    if dde::is_dde(message)
        && let Some((lo, hi)) = wire::unpack(message, lp)
    {
        wire::free_packed(message, lp);
        discard(message, lo, hi);
    }
}

/// Drop a partner's message nobody will answer: a block that waits for an
/// answer stays its sender's.
fn discard(message: u32, lo: u64, hi: u64) {
    if message == msg::DATA
        && lo != 0
        && wire::open_block(lo).is_some_and(|b| wire::receiver_frees(b.0, None) && b.0 & bits::ACK_REQ == 0)
    {
        free_block(lo);
    }
    if !matches!(message, msg::EXECUTE | msg::TERMINATE) && hi <= 0xFFFF {
        atom_delete(hi as u16);
    }
}

/// The program ends conversation `id`: its handle is gone at once, its
/// window stays until the partner's WM_DDE_TERMINATE.
fn disconnect(id: u64) {
    let Some(s) = side(id) else { return };
    // From its XTYP_DISCONNECT callback: the partner has its answer.
    let posted = conv(id, |c| c.ended) == Some(true) || post(&s, msg::TERMINATE, 0, 0);
    conv(id, |c| {
        (c.closing, c.list) = (true, 0);
        // The answers still to come only settle who frees what.
        while let Some(x) = c.xacts.last().map(|x| x.id) {
            c.xacts.abandon(x);
        }
    });
    if !posted {
        remove(id);
    }
}

/// `BOOL DdeDisconnect(HCONV)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeDisconnect(id: Ptr) -> u32 {
    let id = nt_types::wide(id);
    if named(id).is_none() {
        return fail_here(err::NO_CONV_ESTABLISHED) as u32;
    }
    disconnect(id);
    1
}

/// The partner ended the conversation (`told`), or is gone.
fn partner_left(id: u64, told: bool) {
    let Some(s) = side(id) else { return };
    match conv(id, |c| (c.closing, core::mem::replace(&mut c.ended, true))) {
        Some((true, _)) => return remove(id),
        Some((false, false)) => {}
        _ => return,
    }
    if told {
        post(&s, msg::TERMINATE, 0, 0);
    }
    // The transactions that got no answer: their callers learn it (inferred:
    // Learn does not say what an asynchronous one gets).
    while let Some(x) = conv(id, |c| c.xacts.ended()).flatten() {
        free_block(x.block);
        if x.is_async && !x.abandoned {
            callback(&s.view, xtyp::XACT_COMPLETE, x.format, id, s.topic, x.item, 0, x.id.into(), 0);
        }
        atom_delete(x.item);
    }
    callback(&s.view, xtyp::DISCONNECT, 0, id, 0, 0, 0, 0, u64::from(s.itself));
    remove(id);
}

/// End every conversation of instance `instance`, which ends.
pub(crate) fn end_all(instance: u32) {
    let next = |after: u64| {
        state(|s| {
            let mine = s.convs.iter().filter(|c| c.instance == instance && c.id > after);
            mine.min_by_key(|c| c.id).map(|c| (c.id, c.window, c.partner))
        })
    };
    let mut last = 0;
    while let Some((id, ..)) = next(last) {
        last = id;
        disconnect(id);
    }
    // The answers that are here already say who frees what.
    last = 0;
    while let Some((id, window, _)) = next(last) {
        last = id;
        crate::old::ddeml::drain(window, msg::INITIATE, msg::EXECUTE, |m| {
            conversation_proc(m.hwnd, m.message, m.w_param, m.l_param);
        });
    }
    while let Some((id, _, partner)) = next(0) {
        // A partner in this process has still to read what was sent, from
        // the very block: to be freed there, or by nobody.
        if crate::old::state::IsWindow(nt_types::narrow(partner)) != 0 && !wire::elsewhere(partner) {
            while let Some(x) = conv(id, |c| c.xacts.ended()).flatten() {
                atom_delete(x.item);
            }
            while let Some(l) = conv(id, |c| c.links.stop(0, 0)).flatten() {
                atom_delete(l.item);
            }
        }
        remove(id);
    }
}

/// End the conversations of `instance` whose partner's window is gone; false
/// when it has no conversation.
pub(crate) fn look_for_dead(instance: u32) -> bool {
    let mut at = 0;
    while let Some((id, partner)) =
        state(|s| s.convs.iter().filter(|c| c.instance == instance).nth(at).map(|c| (c.id, c.partner)))
    {
        if crate::old::state::IsWindow(nt_types::narrow(partner)) == 0 {
            partner_left(id, false);
        }
        // One that left makes room: some are looked at a second later.
        at += 1;
    }
    at != 0
}

// ------------------------------------------------------------ messages

pub(crate) extern "system" fn conversation_proc(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    if !dde::is_dde(message) {
        return crate::old::DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let (window, partner, lp) = (nt_types::wide_s(hwnd), nt_types::wide(wparam), wire::unsigned(lparam));
    let id = state(|s| s.convs.iter().find(|c| (c.window, c.partner) == (window, partner)).map(|c| c.id));
    let Some(id) = id else {
        return match message {
            msg::ACK if state(|s| s.connects.iter().any(|c| c.window == window)) => answered(window, partner, lp),
            // The answer of a server its client gave up waiting for.
            msg::ACK if crate::old::InSendMessage() != 0 => {
                atom_delete(lp as u16);
                atom_delete((lp >> 16) as u16);
                if library_window(partner).is_none() {
                    post_to(window, partner, msg::TERMINATE, 0, 0);
                }
                0
            }
            // A message after the end.
            _ => {
                late(message, lp);
                0
            }
        };
    };
    let Some((lo, hi)) = wire::unpack(message, lp) else { return 0 };
    wire::free_packed(message, lp);
    match message {
        msg::TERMINATE => partner_left(id, true),
        msg::ACK => on_ack(id, lo as u16, hi),
        msg::DATA if lo != 0 && wire::open_block(lo).is_some_and(|b| b.0 & bits::RESPONSE != 0) => {
            on_response(id, lo, hi as u16);
        }
        msg::INITIATE => {}
        _ => {
            let queued = conv(id, |c| {
                !c.closing
                    && c.client == (message == msg::DATA)
                    && push(&mut c.queue, Work::Message { message, lo, hi })
            });
            if queued == Some(true) {
                pump(id);
            } else {
                discard(message, lo, hi);
            }
        }
    }
    0
}

/// WM_DDE_ACK: for a client's transaction, or a server's advise data.
fn on_ack(id: u64, status: u16, hi: u64) {
    let item = hi as u16;
    let executed =
        if hi > 0xFFFF { conv(id, |c| c.xacts.answer(Answer::Executed { block: hi, status })).flatten() } else { None };
    if let Some(d) = executed {
        return finish(id, d, 0);
    }
    if hi > 0xFFFF {
        return;
    }
    match side(id) {
        Some(s) if s.client => {
            if let Some(d) = conv(id, |c| c.xacts.answer(Answer::Ack { item, status })).flatten() {
                finish(id, d, 0);
            }
        }
        Some(_) => {
            if let Some(l) = conv(id, |c| c.links.acked(item)).flatten() {
                // Refused, the data is the server's again.
                if status & bits::ACK == 0 {
                    free_block(l.block);
                }
                if l.changed {
                    const CADV_LATEACK: u64 = 0xFFFF;
                    advise(id, l, CADV_LATEACK);
                }
            }
        }
        None => {}
    }
    atom_delete(item);
}

/// WM_DDE_DATA that answers a request.
fn on_response(id: u64, block: u64, item: u16) {
    let (Some(s), Some((option, format, bytes))) = (side(id), wire::open_block(block)) else { return };
    let done = conv(id, |c| c.xacts.answer(Answer::Data { item, format })).flatten();
    let ack = option & bits::ACK_REQ != 0;
    let status = if done.is_some() { bits::ACK } else { 0 };
    if wire::receiver_frees(option, ack.then_some(status)) {
        free_block(block);
    }
    if ack {
        acknowledge(&s, status, item);
    } else {
        atom_delete(item);
    }
    if let Some(mut d) = done {
        let data = if d.xact.abandoned { 0 } else { new_data(s.view.id, &bytes, format, d.xact.is_async) };
        if data == 0 {
            d.error = err::MEMORY_ERROR;
        }
        finish(id, d, data);
    }
}

/// Transaction `d` has its answer, with data object `data` for a request.
fn finish(id: u64, d: Done, data: u64) {
    let x = d.xact;
    let accepted = d.error == err::NONE;
    // The commands are the client's to free, the rest when refused.
    if x.kind == xtyp::EXECUTE || !accepted {
        free_block(x.block);
    }
    match x.kind & 0xF0 {
        0x30 if accepted && !x.abandoned => start_loop(id, &x),
        0x30 if !accepted && x.abandoned => stop_loops(id, x.item, x.format),
        0x40 if accepted => stop_loops(id, x.item, x.format),
        _ => {}
    }
    if x.abandoned {
        drop_data(data);
        atom_delete(x.item);
        return;
    }
    let kept = conv(id, |c| {
        c.error = d.error;
        if x.is_async {
            return push(&mut c.queue, Work::Complete { done: d, data });
        }
        c.result = Some((d, data));
        true
    });
    match kept {
        Some(true) if x.is_async => pump(id),
        Some(true) => {}
        _ => {
            drop_data(data);
            atom_delete(x.item);
        }
    }
}

/// The client's side of an advise loop begins.
fn start_loop(id: u64, x: &Xact) {
    let known = conv(id, |c| c.links.has(x.item, x.format)) == Some(true);
    if known || atom_keep(x.item) {
        conv(id, |c| c.links.start(x.item, x.format, x.kind & xtyp::NODATA != 0, x.kind & xtyp::ACKREQ != 0));
    }
}

fn stop_loops(id: u64, item: u16, format: u16) {
    while let Some(l) = conv(id, |c| c.links.stop(item, format)).flatten() {
        atom_delete(l.item);
    }
}

// ------------------------------------------------------------ the callback's queue

/// Hand the callback what waits, as far as it is not blocked.
pub(crate) fn pump(id: u64) {
    while let Some(w) = conv(id, |c| {
        let first = *c.queue.first()?;
        if c.busy || c.ended || c.closing || !c.gate.pass(first.kind()) {
            return None;
        }
        c.busy = true;
        Some(c.queue.remove(0))
    })
    .flatten()
    {
        let blocked = side(id).is_some_and(|s| !run(&s, w));
        let back = conv(id, |c| {
            c.busy = false;
            if blocked {
                c.gate = Gate::Shut;
                // The room it left is there still.
                c.queue.insert(0, w);
            }
        });
        if blocked && back.is_none() {
            drop_work(w);
            return;
        }
    }
}

/// One piece of work; false when the callback answered CBR_BLOCK.
fn run(s: &Side, w: Work) -> bool {
    match w {
        Work::Complete { done: d, data } => complete(s, d, data),
        Work::Message { message, lo, hi } => match message {
            msg::ADVISE => on_advise(s, lo, hi as u16),
            msg::UNADVISE => on_unadvise(s, lo as u16, hi as u16),
            msg::REQUEST => on_request(s, lo as u16, hi as u16),
            msg::POKE => on_poke(s, lo, hi as u16),
            msg::EXECUTE => on_execute(s, hi),
            _ => on_advise_data(s, lo, hi as u16),
        },
    }
}

/// The callback ended the conversation, or its partner did meanwhile: the
/// message being handled gets no answer, and what it brought is its sender's.
fn over(id: u64) -> bool {
    conv(id, |c| c.closing) != Some(false)
}

fn call_back(s: &Side, kind: u32, format: u16, item: u16, data: u64, d1: u64, d2: u64) -> u64 {
    callback(&s.view, kind, format, s.id, s.topic, item, data, d1, d2)
}

fn complete(s: &Side, d: Done, data: u64) -> bool {
    conv(s.id, |c| c.current = Some(d.xact));
    let shown = match (d.error, data) {
        (err::NONE, 0) => 1,
        (err::NONE, h) => h,
        _ => 0,
    };
    let x = d.xact;
    let r = call_back(s, xtyp::XACT_COMPLETE, x.format, x.item, shown, x.id.into(), d.status.into());
    conv(s.id, |c| c.current = None);
    if r == BLOCK {
        return false;
    }
    drop_data(data);
    atom_delete(x.item);
    true
}

fn on_advise(s: &Side, block: u64, item: u16) -> bool {
    let options = wire::open_block(block);
    let format = options.as_ref().map_or(0, |o| o.1);
    let r = if options.is_some() { call_back(s, xtyp::ADVSTART, format, item, 0, 0, 0) } else { 0 };
    if r == BLOCK {
        return false;
    }
    if over(s.id) {
        atom_delete(item);
        return true;
    }
    let option = options.map_or(0, |o| o.0);
    let known = conv(s.id, |c| c.links.has(item, format)) == Some(true);
    let kept = r != 0 && (known || atom_keep(item));
    let on = kept
        && conv(s.id, |c| c.links.start(item, format, option & bits::DEFER != 0, option & bits::ACK_REQ != 0))
            == Some(true);
    if kept && !known && !on {
        atom_delete(item);
    }
    if on {
        free_block(block);
    }
    acknowledge(s, if on { bits::ACK } else { 0 }, item);
    true
}

fn on_unadvise(s: &Side, format: u16, item: u16) -> bool {
    let next = || {
        conv(s.id, |c| {
            c.links.iter().find(|l| (item == 0 || l.item == item) && (format == 0 || l.format == format)).copied()
        })
        .flatten()
    };
    let mut any = false;
    while let Some(l) = next() {
        if call_back(s, xtyp::ADVSTOP, l.format, l.item, 0, 0, 0) == BLOCK {
            return false;
        }
        any = true;
        stop_loops(s.id, l.item, l.format);
    }
    if over(s.id) {
        atom_delete(item);
        return true;
    }
    acknowledge(s, if any { bits::ACK } else { 0 }, item);
    true
}

fn on_request(s: &Side, format: u16, item: u16) -> bool {
    let r = call_back(s, xtyp::REQUEST, format, item, 0, 0, 0);
    if r == BLOCK {
        return false;
    }
    let answer = if r != 0 { pass_data(r) } else { None };
    if over(s.id) {
        atom_delete(item);
        return true;
    }
    let sent = answer.is_some_and(|(b, _)| post_data(s, bits::RESPONSE | bits::RELEASE, format, &b, item) != 0);
    if sent {
        atom_delete(item)
    } else {
        acknowledge(s, 0, item)
    }
    true
}

/// A callback that gets a partner's data for as long as it runs.
fn with_data(s: &Side, kind: u32, format: u16, item: u16, bytes: &[u8]) -> u64 {
    let data = new_data(s.view.id, bytes, format, true);
    if data == 0 {
        return u64::from(bits::BUSY);
    }
    let r = call_back(s, kind, format, item, data, 0, 0);
    drop_data(data);
    r
}

/// The callback's DDE_* answer as a status word.
fn status_of(r: u64) -> u16 {
    r as u16 & (bits::ACK | bits::BUSY | bits::APP)
}

fn on_poke(s: &Side, block: u64, item: u16) -> bool {
    let (mut status, mut option) = (0, 0);
    if let Some((o, format, bytes)) = wire::open_block(block) {
        let r = with_data(s, xtyp::POKE, format, item, &bytes);
        if r == BLOCK {
            return false;
        }
        (status, option) = (status_of(r), o);
    }
    if over(s.id) {
        atom_delete(item);
        return true;
    }
    if wire::receiver_frees(option, Some(status)) {
        free_block(block);
    }
    acknowledge(s, status, item);
    true
}

fn on_execute(s: &Side, block: u64) -> bool {
    let mut status = 0;
    if let Some(b) = wire::block_bytes(block) {
        let unicode = s.view.unicode && partner_unicode(s.partner);
        let text = commands(&b, unicode).unwrap_or(&b);
        let r = if s.view.unicode && !unicode {
            let Some(t) = convert(text, true) else { return true };
            with_data(s, xtyp::EXECUTE, 0, 0, &t)
        } else {
            with_data(s, xtyp::EXECUTE, 0, 0, text)
        };
        if r == BLOCK {
            return false;
        }
        status = status_of(r);
    }
    if over(s.id) {
        return true;
    }
    post(s, msg::ACK, status.into(), block);
    true
}

/// WM_DDE_DATA of an advise loop at the client.
fn on_advise_data(s: &Side, block: u64, item: u16) -> bool {
    let link = |format: Option<u16>| {
        conv(s.id, |c| c.links.iter().find(|l| l.item == item && format.map_or(l.no_data, |f| l.format == f)).copied())
            .flatten()
    };
    let (r, option, ack) = if block == 0 {
        // A warm loop's: no data, and no word that says what is asked for.
        let l = link(None);
        let r = l.map_or(0, |l| call_back(s, xtyp::ADVDATA, l.format, item, 0, 0, 0));
        (r, 0, l.is_some_and(|l| l.ack))
    } else {
        let Some((option, format, bytes)) = wire::open_block(block) else { return true };
        let r = if link(Some(format)).is_some() { with_data(s, xtyp::ADVDATA, format, item, &bytes) } else { 0 };
        (r, option, option & bits::ACK_REQ != 0)
    };
    if r == BLOCK {
        return false;
    }
    if ack && over(s.id) {
        atom_delete(item);
        return true;
    }
    let status = status_of(r);
    if block != 0 && wire::receiver_frees(option, ack.then_some(status)) {
        free_block(block);
    }
    if ack {
        acknowledge(s, status, item)
    } else {
        atom_delete(item)
    }
    true
}

// ------------------------------------------------------------ advise loops of a server

/// Tell the client of loop `l` that its item changed; `count` is what
/// XTYP_ADVREQ gets.
fn advise(id: u64, l: Link, count: u64) {
    let Some(s) = side(id) else { return };
    let block = if l.no_data {
        if !atom_keep(l.item) {
            return;
        }
        if !post(&s, msg::DATA, 0, l.item.into()) {
            return atom_delete(l.item);
        }
        0
    } else {
        let r = call_back(&s, xtyp::ADVREQ, l.format, l.item, 0, count, 0);
        // NULL: this client is not told.
        let Some((bytes, _)) = pass_data(r) else { return };
        if over(id) {
            return;
        }
        let option = bits::RELEASE | if l.ack { bits::ACK_REQ } else { 0 };
        match post_data(&s, option, l.format, &bytes, l.item) {
            0 => return,
            b => b,
        }
    };
    conv(id, |c| c.links.posted(l.item, l.format, block));
}

/// `BOOL DdePostAdvise(DWORD, HSZ, HSZ)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdePostAdvise(instance: u32, topic: Ptr, item: Ptr) -> u32 {
    if view(instance).is_none() {
        return 0;
    }
    let (topic, item) = (nt_types::wide(topic) as u16, nt_types::wide(item) as u16);
    // The loops as they are now: a callback may end some.
    let mut list: Vec<(u64, u16, Link), ProcessHeap> = Vec::new_in(HEAP);
    let whole = state(|s| {
        let mine = |c: &&Conv| {
            c.instance == instance && !c.client && !c.closing && !c.ended && (topic == 0 || c.topic == topic)
        };
        for c in s.convs.iter().filter(mine) {
            for l in c.links.iter().filter(|l| item == 0 || l.item == item) {
                if !push(&mut list, (c.id, c.topic, *l)) {
                    return false;
                }
            }
        }
        true
    });
    if !whole {
        return fail(instance, err::MEMORY_ERROR) as u32;
    }
    for (n, &(id, topic, l)) in list.iter().enumerate() {
        // How many more there are for the same topic, item and format.
        let same = |o: &&(u64, u16, Link)| (o.1, o.2.item, o.2.format, o.2.no_data) == (topic, l.item, l.format, false);
        let left = list[n + 1..].iter().filter(same).count() as u64;
        if conv(id, |c| !c.ended && c.links.may_post(l.item, l.format)) == Some(true) {
            advise(id, l, left);
        }
    }
    1
}

// ------------------------------------------------------------ a client's transactions

/// Post a transaction: noted before the message goes, since its answer may
/// come at any time after.
fn begin(s: &Side, kind: u32, item: u16, format: u16, data: Option<&[u8]>, is_async: bool) -> Result<Xact, u32> {
    let options = if kind & xtyp::NODATA != 0 { bits::DEFER } else { 0 }
        | if kind & xtyp::ACKREQ != 0 { bits::ACK_REQ } else { 0 };
    let data = data.unwrap_or(&[]);
    let f = format.to_le_bytes();
    let (message, block) = match kind & 0xF0 {
        0x30 => (msg::ADVISE, wire::new_block(&[&options.to_le_bytes(), &f])),
        0x40 => (msg::UNADVISE, 0),
        0x50 => (msg::EXECUTE, wire::new_block(&[data])),
        0x90 => (msg::POKE, wire::new_block(&[&bits::RELEASE.to_le_bytes(), &f, data])),
        _ => (msg::REQUEST, 0),
    };
    let (lo, hi) = match message {
        msg::UNADVISE | msg::REQUEST => (format.into(), item.into()),
        msg::EXECUTE => (0, block),
        _ => (block, item.into()),
    };
    if block == 0 && !matches!(message, msg::UNADVISE | msg::REQUEST) {
        return Err(err::MEMORY_ERROR);
    }
    // One for the message, one for the transaction.
    let named = item != 0 && atom_keep(item);
    if item != 0 && !(named && atom_keep(item)) {
        if named {
            atom_delete(item);
        }
        free_block(block);
        return Err(err::INVALIDPARAMETER);
    }
    let undo = |e: u32| {
        atom_delete(item);
        atom_delete(item);
        free_block(block);
        Err(e)
    };
    let id = state(|s| s.id());
    let x = Xact { id, kind, item, format, is_async, abandoned: false, user: 0, block };
    if conv(s.id, |c| c.xacts.begin(x)) != Some(true) {
        return undo(err::MEMORY_ERROR);
    }
    if !post(s, message, lo, hi) {
        conv(s.id, |c| c.xacts.cancel(id));
        return undo(err::POSTMSG_FAILED);
    }
    Ok(x)
}

/// `HDDEDATA DdeClientTransaction(LPBYTE, DWORD, HCONV, HSZ, UINT, UINT,
/// DWORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeClientTransaction(
    data: Ptr,
    cb: u32,
    id: Ptr,
    item: Ptr,
    format: u32,
    kind: u32,
    timeout: u32,
    result: Ptr,
) -> u64 {
    let (data, id, item) = (nt_types::wide(data), nt_types::wide(id), nt_types::wide(item) as u16);
    let result = nt_types::wide(result);
    let Some(s) = named(id) else { return fail_here(err::NO_CONV_ESTABLISHED) };
    let instance = s.view.id;
    let execute = kind == xtyp::EXECUTE;
    let carries = execute || kind == xtyp::POKE;
    let bad = !s.client
        || !xact::valid(kind)
        || (!execute && kind != xtyp::ADVSTOP && (item == 0 || format == 0))
        || (carries && data == 0);
    if bad {
        return fail(instance, err::INVALIDPARAMETER);
    }
    if conv(id, |c| c.ended) != Some(false) {
        return fail(instance, err::NO_CONV_ESTABLISHED);
    }
    let me = k::GetCurrentThreadId();
    let waits = timeout != TIMEOUT_ASYNC;
    if waits && state(|s| s.instances.iter().any(|i| i.thread == me && i.waiting)) {
        return fail(instance, err::REENTRANCY);
    }
    let mut bytes = None;
    if carries {
        // -1: a data handle, which is the library's from here on.
        bytes = if cb == u32::MAX { pass_data(data).map(|d| d.0) } else { wire::copy_bytes(data, cb as usize) };
        if execute && s.view.unicode && !partner_unicode(s.partner) {
            bytes = bytes.and_then(|b| convert(&b, false));
        }
        if bytes.is_none() {
            return fail(instance, if cb == u32::MAX { err::INVALIDPARAMETER } else { err::MEMORY_ERROR });
        }
    }
    let (item, format) = if execute { (0, 0) } else { (item, format as u16) };
    let x = match begin(&s, kind, item, format, bytes.as_deref(), !waits) {
        Ok(x) => x,
        Err(e) => return fail(instance, e),
    };
    if !waits {
        if result != 0 {
            ptr::write_u32(result, x.id);
        }
        return 1;
    }
    state(|s| s.instance(instance).map(|i| i.waiting = true));
    let r = wait(&s, &x, timeout);
    state(|s| s.instance(instance).map(|i| i.waiting = false));
    match r {
        Ok((d, h)) => {
            atom_delete(d.xact.item);
            if result != 0 {
                ptr::write_u32(result, d.status.into());
            }
            if d.error != err::NONE {
                drop_data(h);
                return fail(instance, d.error);
            }
            if h != 0 { h } else { 1 }
        }
        Err(e) => {
            if result != 0 {
                ptr::write_u32(result, 0);
            }
            fail(instance, e)
        }
    }
}

/// Run the thread's messages until synchronous transaction `x` has its
/// answer, for `timeout` ms.
fn wait(s: &Side, x: &Xact, timeout: u32) -> Result<(Done, u64), u32> {
    const WM_QUIT: u32 = 0x12;
    const MSGF_DDEMGR: i32 = 0x8001;
    /// QS_ALLINPUT with the raw, touch and pointer kinds, and
    /// MWMO_INPUTAVAILABLE.
    const ANY: u32 = 0x1CFF;
    const AVAILABLE: u32 = 4;
    /// How often a partner's life is looked at, whatever comes in.
    const STEP: u32 = 250;
    let start = k::GetTickCount();
    let mut quit = None;
    let r = loop {
        let state = conv(s.id, |c| {
            // The conversation may have ended, or this side's program ended it.
            if c.closing || c.ended { None } else { Some(c.result.take()) }
        });
        match state.flatten() {
            None => break Err(err::SERVER_DIED),
            Some(Some(r)) => break Ok(r),
            Some(None) => {}
        }
        let mut m = Msg::default();
        let at = nt_types::narrow(ptr::addr_of(&mut m));
        if crate::old::PeekMessageW(at, 0, 0, 0, 1) != 0 {
            if m.message == WM_QUIT {
                // For the program's own loop, after this one.
                quit = Some(m.w_param);
            } else if !crate::old::hooks::msg_filter(ptr::addr_of(&mut m), MSGF_DDEMGR) {
                crate::old::TranslateMessage(at);
                crate::old::DispatchMessageW(at);
            }
            continue;
        }
        let spent = k::GetTickCount().wrapping_sub(start);
        if spent >= timeout {
            // The late answer finds the transaction and is dropped.
            conv(s.id, |c| c.xacts.abandon(x.id));
            break Err(timeout_error(x.kind));
        }
        if crate::old::state::IsWindow(nt_types::narrow(s.partner)) == 0 {
            partner_left(s.id, false);
            continue;
        }
        let step = STEP.min(timeout - spent);
        if crate::old::MsgWaitForMultipleObjectsEx(0, 0, step, ANY, AVAILABLE) == u32::MAX {
            conv(s.id, |c| c.xacts.abandon(x.id));
            break Err(err::SYS_ERROR);
        }
    };
    if let Some(code) = quit {
        crate::old::PostQuitMessage(nt_types::wide(code) as i32);
    }
    r
}

/// `BOOL DdeAbandonTransaction(DWORD, HCONV, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeAbandonTransaction(instance: u32, id: Ptr, transaction: u32) -> u32 {
    let id = nt_types::wide(id);
    if view(instance).is_none() || (id != 0 && named(id).is_none_or(|s| s.view.id != instance)) {
        return fail(instance, err::INVALIDPARAMETER) as u32;
    }
    let transaction = if id == 0 { 0 } else { transaction };
    let mut dropped: Vec<(u64, u16), ProcessHeap> = Vec::new_in(HEAP);
    let any = state(|s| {
        let mut any = false;
        for c in s.convs.iter_mut().filter(|c| c.instance == instance && (id == 0 || c.id == id)) {
            let sync = c.xacts.get(transaction).is_some_and(|x| !x.is_async);
            any |= !sync && c.xacts.abandon(transaction);
            // One whose XTYP_XACT_COMPLETE waits goes too.
            c.queue.retain(|w| match w {
                Work::Complete { done, data } if transaction == 0 || done.xact.id == transaction => {
                    any = true;
                    !push(&mut dropped, (*data, done.xact.item))
                }
                _ => true,
            });
        }
        any
    });
    for &(data, item) in &dropped {
        drop_data(data);
        atom_delete(item);
    }
    if !any && transaction != 0 {
        return fail(instance, err::UNFOUND_QUEUE_ID) as u32;
    }
    1
}

/// `BOOL DdeEnableCallback(DWORD, HCONV, UINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeEnableCallback(instance: u32, id: Ptr, command: u32) -> u32 {
    let id = nt_types::wide(id);
    let Some(v) = view(instance) else { return 0 };
    if id != 0 && named(id).is_none_or(|s| s.view.id != instance) {
        return fail(instance, err::NO_CONV_ESTABLISHED) as u32;
    }
    let mine = |c: &Conv| c.instance == instance && !c.closing && (id == 0 || c.id == id);
    if command == gate::QUERY_WAITING {
        return u32::from(state(|s| s.convs.iter().any(|c| mine(c) && !c.queue.is_empty())));
    }
    let Some(g) = Gate::from_command(command) else { return fail(instance, err::INVALIDPARAMETER) as u32 };
    let mut at = 0;
    while let Some(c) = state(|s| {
        let c = s.convs.iter_mut().filter(|c| mine(c)).nth(at)?;
        c.gate = g;
        Some(c.id)
    }) {
        at += 1;
        if g != Gate::Shut {
            // The callbacks come with the messages, not in this call.
            crate::old::PostMessageW(nt_types::narrow(v.window), GO_ON, nt_types::narrow(c), 0);
        }
    }
    1
}

/// `BOOL DdeSetUserHandle(HCONV, DWORD, DWORD_PTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn DdeSetUserHandle(id: Ptr, transaction: u32, user: Ptr) -> u32 {
    let (id, user) = (nt_types::wide(id), nt_types::wide(user));
    let Some(s) = named(id) else { return fail_here(err::INVALIDPARAMETER) as u32 };
    let set = conv(id, |c| {
        if transaction == QID_SYNC {
            c.user = user;
            return true;
        }
        c.xacts.get_mut(transaction).map(|x| x.user = user).is_some()
    });
    if set == Some(true) { 1 } else { fail(s.view.id, err::UNFOUND_QUEUE_ID) as u32 }
}

nt_types::abi_struct! {
    #[layout(size = 144, x86 = 0x60, no_padding)]
    /// CONVINFO (ddeml.h).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct ConvInfo {
        pub cb: u32 = 0 | 0x0,
        pub _pad0: [u8; nt_types::pick(4, 0)] = 4 | 0x4,
        pub user: Ptr = 8 | 0x4,
        pub partner: Ptr = 16 | 0x8,
        pub service_partner: Ptr = 24 | 0xC,
        pub service_requested: Ptr = 32 | 0x10,
        pub topic: Ptr = 40 | 0x14,
        pub item: Ptr = 48 | 0x18,
        pub format: u32 = 56 | 0x1C,
        pub kind: u32 = 60 | 0x20,
        pub status: u32 = 64 | 0x24,
        pub conversation_state: u32 = 68 | 0x28,
        pub last_error: u32 = 72 | 0x2C,
        pub _pad1: [u8; nt_types::pick(4, 0)] = 76 | 0x30,
        pub list: Ptr = 80 | 0x30,
        pub context: [u32; 9] = 88 | 0x34,
        pub _pad2: [u8; nt_types::pick(4, 0)] = 124 | 0x58,
        pub hwnd: SPtr = 128 | 0x58,
        pub hwnd_partner: SPtr = 136 | 0x5C,
    }
}

/// `UINT DdeQueryConvInfo(HCONV, DWORD, PCONVINFO)`: `cb` bytes of the
/// structure at most.
#[unsafe(no_mangle)]
pub extern "system" fn DdeQueryConvInfo(id: Ptr, transaction: u32, out: Ptr) -> u32 {
    let (id, out) = (nt_types::wide(id), nt_types::wide(out));
    let Some(s) = named(id) else { return fail_here(err::NO_CONV_ESTABLISHED) as u32 };
    if out == 0 {
        return fail(s.view.id, err::INVALIDPARAMETER) as u32;
    }
    let n = |v: u64| nt_types::narrow(v);
    let library = library_window(s.partner).is_some();
    let info = state(|st| {
        let other =
            st.convs.iter().find(|o| (o.window, o.partner) == (s.partner, s.window) && !o.closing).map(|o| o.id);
        let c = st.convs.iter().find(|c| c.id == id)?;
        let x = if transaction == QID_SYNC {
            c.xacts.last().filter(|x| !x.is_async).copied()
        } else {
            Some(c.current.filter(|x| x.id == transaction).or_else(|| c.xacts.get(transaction).copied())?)
        };
        // The ST_* bits.
        let status = u32::from(!c.ended)
            | u32::from(!c.links.is_empty()) << 1
            | u32::from(library) << 2
            | c.gate.status()
            | u32::from(c.client) << 4
            | u32::from(c.ended) << 5
            | u32::from(c.list != 0) << 6
            | u32::from(c.itself) << 8;
        const XST_CONNECTED: u32 = 2;
        Some(ConvInfo {
            user: n(if transaction == QID_SYNC { c.user } else { x.map_or(0, |x| x.user) }),
            partner: n(other.unwrap_or(0)),
            service_partner: n(c.service.into()),
            service_requested: n(c.requested.into()),
            topic: n(c.topic.into()),
            item: n(x.map_or(0, |x| x.item.into())),
            format: x.map_or(0, |x| x.format.into()),
            kind: x.map_or(0, |x| x.kind),
            status,
            conversation_state: match x {
                Some(x) if c.current.is_none() => xact::waiting_state(x.kind),
                _ => XST_CONNECTED,
            },
            last_error: c.error,
            list: n(c.list),
            context: c.context,
            hwnd: n(c.window),
            hwnd_partner: n(c.partner),
            ..ConvInfo::default()
        })
    });
    let Some(mut info) = info else { return fail(s.view.id, err::UNFOUND_QUEUE_ID) as u32 };
    let cb = ptr::read_u32(out).min(size_of::<ConvInfo>() as u32);
    info.cb = cb;
    ptr::copy(out, ptr::addr_of(&mut info), cb.into());
    cb
}

/// `BOOL DdeImpersonateClient(HCONV)`: every program of a prefix is the same
/// user, so the client's token is this process's.
#[unsafe(no_mangle)]
pub extern "system" fn DdeImpersonateClient(id: Ptr) -> u32 {
    let id = nt_types::wide(id);
    let Some(s) = named(id).filter(|s| !s.client) else { return fail_here(err::INVALIDPARAMETER) as u32 };
    let level = conv(id, |c| c.context[7]).unwrap_or(2);
    // SecurityAnonymous (0) and up are passed on as the client gave them.
    if k::RtlImpersonateSelf(level.min(3)) != 0 {
        return fail(s.view.id, err::SYS_ERROR) as u32;
    }
    1
}
