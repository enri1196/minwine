//! The chain of `addrinfo` or `addrinfoex` nodes a lookup gives (D749 item
//! 10, D1325): one process-heap block per node, so the program frees each
//! from the one it is given.

use guest_common::field;
use nt_types::abi::{AddrInfo, AddrInfoEx, Guid};
use nt_types::{Ptr, narrow};
use winsock::namespace::PROVIDER;
use winsock::proto::{self, SOCKADDR_IN6_SIZE};

use crate::error::*;
use crate::imports::HeapBlock;
use crate::names::{Found, Resolved};
use crate::ptr::{GuestPtr, GuestSlice, Pod};
use crate::text::{Place, Unit, bytes, str_of};

/// A node: a structure with what it points to behind it.
pub trait Node: Pod {
    /// The bytes this kind has behind the `sockaddr`.
    const OWN: usize;

    fn next(at: GuestPtr<Self>) -> GuestPtr<GuestPtr<Self>>;

    /// The node at `to` of the address `e`: its `ai_flags`, its `sockaddr` and the
    /// length of that, and its own part at `own`.
    fn write(to: Place, e: &Found, flags: i32, name: Ptr, sockaddr: (Ptr, usize), own: usize);
}

impl Node for AddrInfo {
    const OWN: usize = 0;

    fn next(at: GuestPtr<AddrInfo>) -> GuestPtr<GuestPtr<AddrInfo>> {
        field!(at, AddrInfo.next).cast()
    }

    fn write(to: Place, e: &Found, flags: i32, name: Ptr, (addr, len): (Ptr, usize), _own: usize) {
        to.put(
            0,
            AddrInfo {
                flags,
                family: proto::family_to(e.addr.family),
                socktype: e.socket_type,
                protocol: e.protocol,
                addrlen: narrow(len as u64),
                canonname: name,
                addr,
                next: 0,
            },
        );
    }
}

impl Node for AddrInfoEx {
    /// The provider's GUID.
    const OWN: usize = size_of::<Guid>();

    fn next(at: GuestPtr<AddrInfoEx>) -> GuestPtr<GuestPtr<AddrInfoEx>> {
        field!(at, AddrInfoEx.next).cast()
    }

    fn write(to: Place, e: &Found, flags: i32, name: Ptr, (addr, len): (Ptr, usize), own: usize) {
        to.put(own, PROVIDER);
        to.put(
            0,
            AddrInfoEx {
                flags,
                family: proto::family_to(e.addr.family),
                socktype: e.socket_type,
                protocol: e.protocol,
                addrlen: narrow(len as u64),
                canonname: name,
                addr,
                provider: to.pointer(own),
                ..AddrInfoEx::default()
            },
        );
    }
}

/// A chain that nobody has been given yet, by its first node; freed when
/// dropped.
pub struct Chain<N: Node>(GuestPtr<N>);

impl<N: Node> Drop for Chain<N> {
    fn drop(&mut self) {
        let mut node = self.0;
        while !node.is_null() {
            let next = N::next(node).read();
            drop(HeapBlock::from_raw(node.addr()));
            node = next;
        }
    }
}

impl<N: Node> Chain<N> {
    /// The chain the program gives back; none for NULL.
    pub fn given_back(first: GuestPtr<N>) -> Chain<N> {
        Chain(first)
    }

    /// The first node, from now on the program's.
    pub fn give(self) -> GuestPtr<N> {
        core::mem::ManuallyDrop::new(self).0
    }

    /// The chain of `r`. With `canon` (`AI_CANONNAME`) the first node has the
    /// canonical name, in `T`'s characters.
    pub fn of<T: Unit>(r: &Resolved, canon: bool) -> R<Chain<N>> {
        // Each block: the node, its `sockaddr`, what its kind has, the name.
        let sockaddr_at = size_of::<N>();
        let own_at = sockaddr_at + SOCKADDR_IN6_SIZE + 4;
        let name_at = own_at + N::OWN;
        let name = if canon { r.canonical()? } else { bytes() };
        let name = str_of(&name);
        let mut chain = Chain(GuestPtr::null());
        let mut last = GuestPtr::<N>::null();
        for e in r.entries() {
            let with_name = last.is_null() && !name.is_empty();
            let size = name_at + if with_name { (T::count(name) + 1) * size_of::<T>() } else { 0 };
            let block = HeapBlock::new_zeroed(size as u64).ok_or(WSA_NOT_ENOUGH_MEMORY)?;
            // The chain owns it from here on.
            let node = GuestPtr::<N>::new(block.into_raw());
            let place = Place::here(GuestSlice::new(node.cast(), size));
            let (sockaddr, len) = proto::sockaddr_to(&e.addr);
            place.put_bytes(sockaddr_at, &sockaddr[..len]);
            if with_name {
                place.put_text::<T>(name_at, name);
            }
            let name = if with_name { place.pointer(name_at) } else { 0 };
            N::write(place, &e, r.flags(&e.addr), name, (place.pointer(sockaddr_at), len), own_at);
            if last.is_null() {
                chain.0 = node;
            } else {
                N::next(last).write(node);
            }
            last = node;
        }
        if last.is_null() { Err(WSAHOST_NOT_FOUND) } else { Ok(chain) }
    }
}
