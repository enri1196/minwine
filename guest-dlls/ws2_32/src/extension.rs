//! Winsock's extension functions (D1657), which a program asks `WSAIoctl` for:
//! `AcceptEx`, `GetAcceptExSockaddrs`, `ConnectEx`, `DisconnectEx`,
//! `TransmitFile`, and [`crate::overlapped`]'s `WSARecvMsg` and `WSASendMsg`.
//! Windows has them in mswsock.dll; this DLL exports none of them but
//! `WSASendMsg`. Each is one overlapped call on the socket.

use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{Guid, Overlapped, TransmitFileBuffers, WsaMsg};
use nt_types::socket::{Transfer, transfer};

use crate::address::{self, SockAddr};
use crate::completion::Routine;
use crate::error::*;
use crate::handle::{Handle, Socket};
use crate::overlapped::{self, Told};
use crate::ptr::{FnPtr, GuestPtr, GuestSlice, Signature};
use crate::sock;
use crate::started;
use crate::state;
use crate::transfer::touch_room;

/// What an address's length has to have besides the address (Learn).
const BESIDES: u32 = 16;

/// The data of a GUID of Winsock's first extension functions.
const fn first(data1: u32) -> Guid {
    Guid { data1, data2: 0xCBAC, data3: 0x11CF, data4: [0x95, 0xCA, 0x00, 0x80, 0x5F, 0x48, 0xA1, 0x92] }
}

const WSAID_TRANSMITFILE: Guid = first(0xB536_7DF0);
const WSAID_ACCEPTEX: Guid = first(0xB536_7DF1);
const WSAID_GETACCEPTEXSOCKADDRS: Guid = first(0xB536_7DF2);
const WSAID_CONNECTEX: Guid =
    Guid { data1: 0x25A2_07B9, data2: 0xDDF3, data3: 0x4660, data4: [0x8E, 0xE9, 0x76, 0xE5, 0x8C, 0x74, 0x06, 0x3E] };
const WSAID_DISCONNECTEX: Guid =
    Guid { data1: 0x7FDA_2E11, data2: 0x8630, data3: 0x436F, data4: [0xA0, 0x31, 0xF5, 0x36, 0xA6, 0xEE, 0xC1, 0x57] };
const WSAID_WSARECVMSG: Guid =
    Guid { data1: 0xF689_D7C8, data2: 0x6F1F, data3: 0x436B, data4: [0x8A, 0x53, 0xE5, 0x4F, 0xE3, 0x51, 0xC3, 0x22] };
const WSAID_WSASENDMSG: Guid =
    Guid { data1: 0xA441_E712, data2: 0x754F, data3: 0x43CA, data4: [0x84, 0xA7, 0x0D, 0xEE, 0x44, 0xCF, 0x60, 0x6D] };

type AcceptExFn =
    extern "system" fn(Socket, Socket, GuestPtr<u8>, u32, u32, u32, GuestPtr<u32>, GuestPtr<Overlapped>) -> i32;
type GetAcceptExSockaddrsFn =
    extern "system" fn(GuestPtr<u8>, u32, u32, u32, GuestPtr<Ptr>, GuestPtr<i32>, GuestPtr<Ptr>, GuestPtr<i32>); // raw-address: a pointer of the program's width
type ConnectExFn =
    extern "system" fn(Socket, GuestPtr<SockAddr>, i32, GuestPtr<u8>, u32, GuestPtr<u32>, GuestPtr<Overlapped>) -> i32;
type DisconnectExFn = extern "system" fn(Socket, GuestPtr<Overlapped>, u32, u32) -> i32;
type TransmitFileFn =
    extern "system" fn(Socket, Handle, u32, u32, GuestPtr<Overlapped>, GuestPtr<TransmitFileBuffers>, u32) -> i32;
type WsaRecvMsgFn =
    extern "system" fn(Socket, GuestPtr<WsaMsg>, GuestPtr<u32>, GuestPtr<Overlapped>, FnPtr<Routine>) -> i32;
type WsaSendMsgFn =
    extern "system" fn(Socket, GuestPtr<WsaMsg>, u32, GuestPtr<u32>, GuestPtr<Overlapped>, FnPtr<Routine>) -> i32;

/// The address of a function, as `WSAIoctl` gives it.
pub type Answer = Ptr; // raw-address: `WSAIoctl`'s answer is bytes

/// `SIO_GET_EXTENSION_FUNCTION_POINTER`'s answer; `None` for another GUID.
pub fn function(id: Guid) -> Option<Answer> {
    fn at<F: Signature>(f: F) -> Answer {
        nt_types::narrow(FnPtr::of(f).addr()) // raw-address: WSAIoctl's answer is bytes
    }
    Some(match id {
        WSAID_ACCEPTEX => at(AcceptEx as AcceptExFn),
        WSAID_GETACCEPTEXSOCKADDRS => at(GetAcceptExSockaddrs as GetAcceptExSockaddrsFn),
        WSAID_CONNECTEX => at(ConnectEx as ConnectExFn),
        WSAID_DISCONNECTEX => at(DisconnectEx as DisconnectExFn),
        WSAID_TRANSMITFILE => at(TransmitFile as TransmitFileFn),
        WSAID_WSARECVMSG => at(overlapped::WSARecvMsg as WsaRecvMsgFn),
        WSAID_WSASENDMSG => at(overlapped::WSASendMsg as WsaSendMsgFn),
        _ => return None,
    })
}

/// The program's `len` bytes at `at`, touched: `WSAEFAULT` for none at NULL.
fn sent(at: GuestPtr<u8>, len: u32) -> R<GuestSlice<u8>> {
    if at.is_null() && len != 0 {
        return Err(WSAEFAULT);
    }
    let bytes = GuestSlice::new(at, len as usize);
    sock::touch(bytes);
    Ok(bytes)
}

/// Write how many bytes a call moved that ended in itself.
fn tell(moved: GuestPtr<u32>, r: R<u32>) -> R<()> {
    r.map(|count| {
        if !moved.is_null() {
            moved.write(count);
        }
    })
}

/// `BOOL AcceptEx(SOCKET sListenSocket, SOCKET sAcceptSocket, PVOID
/// lpOutputBuffer, DWORD dwReceiveDataLength, DWORD dwLocalAddressLength, DWORD
/// dwRemoteAddressLength, LPDWORD lpdwBytesReceived, LPOVERLAPPED lpOverlapped)`:
/// a connection for `accept`, and with room for it its first data. Both
/// addresses come behind the data, each at the start of its room (inferred: only
/// [`GetAcceptExSockaddrs`] is documented to find them).
///
/// A missing `OVERLAPPED` is `ERROR_INVALID_PARAMETER`, no buffer and no room for
/// the peer `WSAEFAULT`, and too little room for an address `WSAEINVAL` (all
/// inferred: Learn says that they are not allowed, and names no error).
#[allow(clippy::too_many_arguments)]
extern "system" fn AcceptEx(
    listener: Socket,
    accept: Socket,
    buffer: GuestPtr<u8>,
    data: u32,
    own: u32,
    peer: u32,
    moved: GuestPtr<u32>,
    block: GuestPtr<Overlapped>,
) -> i32 {
    boolean(started().and_then(|()| {
        if block.is_null() {
            return Err(WSA_INVALID_PARAMETER);
        }
        let i = sock::info(listener)?;
        if buffer.is_null() || peer == 0 {
            return Err(WSAEFAULT);
        }
        let least = address::size(i.family) as u32 + BESIDES;
        if own < least || peer < least {
            return Err(WSAEINVAL);
        }
        let room = usize::try_from(u64::from(data) + u64::from(own) + u64::from(peer)).map_err(|_| WSAEFAULT)?;
        let room = GuestSlice::new(buffer, room);
        touch_room(room);
        block.probe_write();
        let t = Transfer { kind: transfer::ACCEPT, other: accept.wide(), length: data, own, ..Transfer::default() }; // raw-address: the request has it as a number
        tell(moved, Told::by(block).start(listener, t, &[room]))
    }))
}

/// `void GetAcceptExSockaddrs(PVOID lpOutputBuffer, DWORD dwReceiveDataLength,
/// DWORD dwLocalAddressLength, DWORD dwRemoteAddressLength, sockaddr
/// **LocalSockaddr, LPINT LocalSockaddrLength, sockaddr **RemoteSockaddr, LPINT
/// RemoteSockaddrLength)`.
#[allow(clippy::too_many_arguments)]
extern "system" fn GetAcceptExSockaddrs(
    buffer: GuestPtr<u8>,
    data: u32,
    own: u32,
    _peer: u32,
    own_at: GuestPtr<Ptr>, // raw-address: a pointer of the program's width
    own_len: GuestPtr<i32>,
    peer_at: GuestPtr<Ptr>, // raw-address: a pointer of the program's width
    peer_len: GuestPtr<i32>,
) {
    let own_address = buffer.add(data as usize).cast::<SockAddr>();
    let peer_address = buffer.add(data as usize + own as usize).cast::<SockAddr>();
    for (address, at, len) in [(own_address, own_at, own_len), (peer_address, peer_at, peer_len)] {
        // A place that is not wanted may be NULL (inferred).
        if !at.is_null() {
            at.write(address.arg());
        }
        if !len.is_null() {
            len.write(address::length_at(address) as i32);
        }
    }
}

/// `BOOL ConnectEx(SOCKET s, const sockaddr *name, int namelen, PVOID
/// lpSendBuffer, DWORD dwSendDataLength, LPDWORD lpdwBytesSent, LPOVERLAPPED
/// lpOverlapped)`: for a socket that is bound and not connected (Learn).
extern "system" fn ConnectEx(
    s: Socket,
    name: GuestPtr<SockAddr>,
    len: i32,
    data: GuestPtr<u8>,
    count: u32,
    moved: GuestPtr<u32>,
    block: GuestPtr<Overlapped>,
) -> i32 {
    boolean(started().and_then(|()| {
        sock::info(s)?;
        if block.is_null() {
            return Err(WSAEFAULT);
        }
        let to = address::read(name, len).map_err(|e| state::addressing(s, len, e))?;
        let data = sent(data, count)?;
        block.probe_write();
        let t = Transfer { kind: transfer::CONNECT, address: to, ..Transfer::default() };
        tell(moved, Told::by(block).start(s, t, &[data]))
    }))
}

/// `TF_DISCONNECT` and `TF_REUSE_SOCKET`, and the flags that only say how
/// Windows is to do its work.
const TF_DISCONNECT: u32 = 1;
const TF_REUSE_SOCKET: u32 = 2;
const TF_HOW: u32 = 0x4 | 0x10 | 0x20;

/// `BOOL DisconnectEx(SOCKET s, LPOVERLAPPED lpOverlapped, DWORD dwFlags, DWORD
/// dwReserved)`. Without an `OVERLAPPED` it waits (Learn).
extern "system" fn DisconnectEx(s: Socket, block: GuestPtr<Overlapped>, flags: u32, reserved: u32) -> i32 {
    boolean(started().and_then(|()| {
        sock::info(s)?;
        if reserved != 0 || flags & !TF_REUSE_SOCKET != 0 {
            return Err(WSAEINVAL);
        }
        if !block.is_null() {
            block.probe_write();
        }
        let flags = if flags != 0 { transfer::REUSE } else { 0 };
        let t = Transfer { kind: transfer::DISCONNECT, flags, ..Transfer::default() };
        Told::by(block).start_or_wait(s, t, &[]).map(|_| ())
    }))
}

/// The most that `TransmitFile` takes at once (Learn).
const MOST: u32 = 0x7FFF_FFFE;

/// `BOOL TransmitFile(SOCKET hSocket, HANDLE hFile, DWORD nNumberOfBytesToWrite,
/// DWORD nNumberOfBytesPerSend, LPOVERLAPPED lpOverlapped,
/// LPTRANSMIT_FILE_BUFFERS lpTransmitBuffers, DWORD dwReserved)`, whose last
/// argument is the flags (Learn). Without an `OVERLAPPED` it waits, and sends
/// from the file's position, which stays (inferred). How much goes in one packet
/// is the host's.
extern "system" fn TransmitFile(
    s: Socket,
    file: Handle,
    count: u32,
    _per_send: u32,
    block: GuestPtr<Overlapped>,
    buffers: GuestPtr<TransmitFileBuffers>,
    flags: u32,
) -> i32 {
    boolean(started().and_then(|()| {
        sock::info(s)?;
        let known = flags & !(TF_DISCONNECT | TF_REUSE_SOCKET | TF_HOW) == 0;
        if !known || flags & (TF_DISCONNECT | TF_REUSE_SOCKET) == TF_REUSE_SOCKET || count > MOST {
            return Err(WSAEINVAL);
        }
        let b = if buffers.is_null() { TransmitFileBuffers::default() } else { buffers.read() };
        let (head, tail) = (GuestPtr::new(nt_types::wide(b.head)), GuestPtr::new(nt_types::wide(b.tail))); // raw-address: the SDK's structure has it as a number
        let parts = [sent(head, b.head_length)?, sent(tail, b.tail_length)?];
        let offset = if block.is_null() {
            transfer::AT_POSITION
        } else {
            block.probe_write();
            let word = |at: GuestPtr<u32>| u64::from(at.read());
            word(field!(block, Overlapped.offset).cast()) | word(field!(block, Overlapped.offset).cast().add(1)) << 32
        };
        let mut neutral = 0;
        if flags & TF_DISCONNECT != 0 {
            neutral |= transfer::THEN_DISCONNECT;
        }
        if flags & TF_REUSE_SOCKET != 0 {
            neutral |= transfer::REUSE;
        }
        let t = Transfer {
            kind: transfer::FILE,
            flags: neutral,
            head: 1,
            other: file.wide(), // raw-address: the request has it as a number
            offset,
            length: count,
            ..Transfer::default()
        };
        Told::by(block).start_or_wait(s, t, &parts).map(|_| ())
    }))
}
