//! String bindings (Learn: "String Binding"; `RpcStringBindingCompose`,
//! `RpcStringBindingParse`, `RpcBindingFromStringBinding`) and the
//! ncalrpc endpoint's pipe (D964).
//!
//! The text is `[ObjectUuid@]ProtocolSequence:[NetworkAddress][[Endpoint][,Options]]`.
//! The functions work on UTF-16 units; the ANSI exports widen each byte to
//! one unit and narrow it back, so their text round-trips unchanged.
//! Nothing is escaped: an ncalrpc endpoint such as `\RPC Control\name`
//! keeps its backslashes (the PS PC SDK composes exactly that, D964).

use alloc::vec::Vec;

use crate::status::*;
use crate::{Alloc, Uuid};

/// The parts of a string binding, as unit ranges of the parsed text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parts<A: Alloc> {
    pub object: Option<Uuid>,
    /// The object UUID's text as written (empty when absent).
    pub object_text: Vec<u16, A>,
    pub protseq: Vec<u16, A>,
    pub network_addr: Vec<u16, A>,
    pub endpoint: Vec<u16, A>,
    pub options: Vec<u16, A>,
}

fn units<A: Alloc>(s: &[u16], a: &A) -> Vec<u16, A> {
    let mut v = Vec::new_in(a.clone());
    v.extend_from_slice(s);
    v
}

fn ascii(s: &str) -> impl Iterator<Item = u16> + '_ {
    s.bytes().map(u16::from)
}

fn eq_fold(a: &[u16], b: &str) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.bytes()).all(|(&x, y)| u8::try_from(x).is_ok_and(|x| x.eq_ignore_ascii_case(&y)))
}

/// `RpcStringBindingCompose`: the fields as given, empty ones left out
/// with their separators (the `:` after the protocol sequence always
/// stays).
pub fn compose<A: Alloc>(
    object: &[u16],
    protseq: &[u16],
    network_addr: &[u16],
    endpoint: &[u16],
    options: &[u16],
    a: &A,
) -> Vec<u16, A> {
    let mut out = Vec::new_in(a.clone());
    if !object.is_empty() {
        out.extend_from_slice(object);
        out.push(u16::from(b'@'));
    }
    out.extend_from_slice(protseq);
    out.push(u16::from(b':'));
    out.extend_from_slice(network_addr);
    if !endpoint.is_empty() || !options.is_empty() {
        out.push(u16::from(b'['));
        out.extend_from_slice(endpoint);
        if !options.is_empty() {
            out.push(u16::from(b','));
            out.extend_from_slice(options);
        }
        out.push(u16::from(b']'));
    }
    out
}

/// `RpcStringBindingParse`: split a string binding. Errors are Learn's:
/// `RPC_S_INVALID_STRING_BINDING` for text that is not one,
/// `RPC_S_INVALID_STRING_UUID` for a bad object UUID.
pub fn parse<A: Alloc>(text: &[u16], a: &A) -> Result<Parts<A>, u32> {
    let colon = text.iter().position(|&c| c == u16::from(b':')).ok_or(RPC_S_INVALID_STRING_BINDING)?;
    let head = &text[..colon];
    let (object_text, protseq) = match head.iter().position(|&c| c == u16::from(b'@')) {
        Some(at) => (&head[..at], &head[at + 1..]),
        None => (&head[..0], head),
    };
    if protseq.is_empty() {
        return Err(RPC_S_INVALID_STRING_BINDING);
    }
    let object =
        if object_text.is_empty() { None } else { Some(parse_uuid(object_text).ok_or(RPC_S_INVALID_STRING_UUID)?) };
    let rest = &text[colon + 1..];
    let (network_addr, bracket) = match rest.iter().position(|&c| c == u16::from(b'[')) {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    };
    if network_addr.iter().any(|&c| c == u16::from(b']')) {
        return Err(RPC_S_INVALID_STRING_BINDING);
    }
    let (mut endpoint, options): (&[u16], &[u16]) = match bracket {
        None => (&[], &[]),
        Some(b) => {
            let Some((&last, inner)) = b.split_last() else { return Err(RPC_S_INVALID_STRING_BINDING) };
            if last != u16::from(b']') || inner.iter().any(|&c| c == u16::from(b'[') || c == u16::from(b']')) {
                return Err(RPC_S_INVALID_STRING_BINDING);
            }
            match inner.iter().position(|&c| c == u16::from(b',')) {
                Some(at) => (&inner[..at], &inner[at + 1..]),
                None => (inner, &[]),
            }
        }
    };
    // C706's `endpoint=` form names the endpoint field explicitly.
    const KEY: &str = "endpoint=";
    if endpoint.len() >= KEY.len() && eq_fold(&endpoint[..KEY.len()], KEY) {
        endpoint = &endpoint[KEY.len()..];
    }
    Ok(Parts {
        object,
        object_text: units(object_text, a),
        protseq: units(protseq, a),
        network_addr: units(network_addr, a),
        endpoint: units(endpoint, a),
        options: units(options, a),
    })
}

/// A UUID's text in UTF-16 units.
pub fn parse_uuid(text: &[u16]) -> Option<Uuid> {
    let mut narrow = [0u8; crate::uuid::TEXT_LEN];
    if text.len() != narrow.len() {
        return None;
    }
    for (n, &c) in narrow.iter_mut().zip(text) {
        *n = u8::try_from(c).ok()?;
    }
    Uuid::parse(&narrow)
}

/// The protocol sequences Windows names (Learn: "PROTSEQ"); minwine
/// carries only `ncalrpc` (D964).
const KNOWN: [&str; 11] = [
    "ncalrpc",
    "ncacn_np",
    "ncacn_ip_tcp",
    "ncadg_ip_udp",
    "ncacn_http",
    "ncacn_hvsocket",
    "ncacn_nb_tcp",
    "ncacn_spx",
    "ncadg_ipx",
    "ncacn_at_dsp",
    "ncadg_mq",
];

/// Is `protseq` usable here? `RPC_S_INVALID_RPC_PROTSEQ` for a name that is
/// no protocol sequence, `RPC_S_PROTSEQ_NOT_SUPPORTED` for one minwine does
/// not carry.
pub fn check_protseq(protseq: &[u16]) -> Result<(), u32> {
    if eq_fold(protseq, "ncalrpc") {
        return Ok(());
    }
    if KNOWN.iter().any(|k| eq_fold(protseq, k)) {
        return Err(RPC_S_PROTSEQ_NOT_SUPPORTED);
    }
    Err(RPC_S_INVALID_RPC_PROTSEQ)
}

/// `\RPC Control\`, the object directory of Windows' ncalrpc ports.
const RPC_CONTROL: &str = "\\RPC Control\\";
/// The prefix of the named pipe an ncalrpc endpoint is carried on (D964).
pub const PIPE_PREFIX: &str = "\\\\.\\pipe\\minwine-lrpc\\";
/// The longest endpoint name that still makes a pipe name (256 units in
/// all, the pipe file system's limit, D964).
pub const MAX_ENDPOINT: usize = 256 - 9 - 13;

/// The port name an ncalrpc endpoint stands for: the endpoint without a
/// leading `\RPC Control\` (D964: the port of `name` and of
/// `\RPC Control\name` is the same one). `RPC_S_INVALID_ENDPOINT_FORMAT`
/// for an empty name, one that is too long or holds a NUL.
pub fn endpoint_port(endpoint: &[u16]) -> Result<&[u16], u32> {
    let name = if endpoint.len() >= RPC_CONTROL.len() && eq_fold(&endpoint[..RPC_CONTROL.len()], RPC_CONTROL) {
        &endpoint[RPC_CONTROL.len()..]
    } else {
        endpoint
    };
    if name.is_empty() || name.len() > MAX_ENDPOINT || name.contains(&0) {
        return Err(RPC_S_INVALID_ENDPOINT_FORMAT);
    }
    Ok(name)
}

/// The Win32 pipe name (`\\.\pipe\minwine-lrpc\<port>`, NUL-terminated)
/// that carries an ncalrpc endpoint (D964).
pub fn pipe_name<A: Alloc>(endpoint: &[u16], a: &A) -> Result<Vec<u16, A>, u32> {
    let port = endpoint_port(endpoint)?;
    let mut out = Vec::new_in(a.clone());
    out.extend(ascii(PIPE_PREFIX));
    out.extend_from_slice(port);
    out.push(0);
    Ok(out)
}

/// Does `a` name the same ncalrpc endpoint as `b` (port names compare
/// without regard to ASCII case, as object names do)?
pub fn same_endpoint(a: &[u16], b: &[u16]) -> bool {
    match (endpoint_port(a), endpoint_port(b)) {
        (Ok(x), Ok(y)) => {
            x.len() == y.len()
                && x.iter().zip(y).all(|(&p, &q)| {
                    let f = |c: u16| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c };
                    f(p) == f(q)
                })
        }
        _ => false,
    }
}
