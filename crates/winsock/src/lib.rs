//! ws2_32's pure logic (M9 Task 46, D749).
//!
//! `no_std`, no allocator, no `unsafe`, and no dependency but `nt-types`
//! (the Windows structures and `nt_types::socket`'s neutral records):
//! `guest-dlls/ws2_32` reads and writes guest memory and asks this crate
//! what each Windows value means; the NT layer's `sockets` module uses the
//! errno table and the event record. The pieces:
//!
//! - [`database`]: the protocol and service lookups (D1074);
//! - [`catalog`]: the transport protocols' `WSAPROTOCOL_INFO` (D1325);
//! - [`namespace`]: name-space providers, service classes and the rules of
//!   a `WSALookupService` query (D1325);
//! - [`connect`]: `WSAConnectByName`'s addresses and time limit, and
//!   `WSAAccept`'s condition (D1325);
//! - [`error`]: the Winsock error codes and the Linux errno, glibc
//!   resolver and NTSTATUS tables (item 9);
//! - [`proto`]: families, types, protocols, `sockaddr`, socket options,
//!   message flags and ioctl commands (items 4 and 8);
//! - [`text`]: `inet_addr`, `inet_ntoa`, `inet_pton`, `inet_ntop`;
//! - [`prefix`]: the address a text starts with, for ntdll's
//!   `RtlIpv4StringToAddress` family and `inet_pton` (D1277);
//! - [`startup`]: `WSAStartup`'s negotiation and `WSADATA` (item 9);
//! - [`poll`]: `select`'s and `WSAPoll`'s flags (items 5 and 6);
//! - [`events`]: `WSAEventSelect`'s network event record (item 7);
//! - [`overlapped`]: `WSARecv`'s and `WSASend`'s flags, buffer arrays and
//!   overlapped completion values (D914).
#![no_std]

#[cfg(test)]
extern crate std;

pub mod catalog;
pub mod connect;
pub mod database;
pub mod error;
pub mod events;
pub mod namespace;
pub mod overlapped;
pub mod poll;
pub mod prefix;
pub mod proto;
pub mod startup;
pub mod text;
