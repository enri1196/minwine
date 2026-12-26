//! bcrypt.dll's hash, key and secret objects (D1341).
//!
//! The program holds an object by its address, in a buffer of its own or a
//! process-heap block, and may use it on several threads at once. So no Rust
//! reference to one is ever made (D688 rule 1), and there are three ways to
//! it:
//!
//! - [`Object`], which any thread may have: the words that an atomic load
//!   reads whole (its algorithm, flags, lengths), and [`Object::lock`];
//! - [`Contents`], the parts that change together (the hash state, the key
//!   and IV, the secret, the block an object owns): only from the guard that
//!   `lock` returns, which holds the object's busy word until it is dropped,
//!   or from the two below;
//! - [`NewObject`] and [`Retired`], an object that no other thread has yet,
//!   or has any more: its contents without the lock.
//!
//! The busy word is held around the object itself only, never across the
//! program's memory (D586 item 6).

use core::ops::Deref;

use cng::ObjectHead;
use cng::asym::AsymKey;
use cng::asym::secret::Secret;
use cng::cipher::{CipherKey, Rc4};
use cng::hash::custom::{self, CustomHeader};
use cng::hash::{Engine, Kind, ObjectHeader, Place, object_flag, object_kind};
use cng::kdf::KdfKey;
use cng::status::NO_MEMORY;
use cng::tag;
use guest_common::field;
use guest_common::sync::{BusyWord, LockedPtr};

use crate::handle::{HBcryptAlg, HandleValue};
use crate::imports::{HeapBlock, SecretBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};

/// What an object's memory is, starting with its [`ObjectHeader`].
pub trait Layout: Sized {
    /// The first word of a live one ([`cng::tag`]).
    const TAG: u32;
    /// The header's kind word ([`object_kind`]).
    const KIND: u32;
    /// The length of `block`, which `o` owns.
    fn block_len(o: Object<Self>, block: GuestPtr<u8>) -> u64;
}

/// A hash or multi-hash object: the header, then a hash's state, whose type
/// is its algorithm's [`Engine`]. It may own a block: a CSHAKE or KMAC
/// object's key, N and S, or a multi-hash object's element states.
impl Layout for ObjectHeader {
    const TAG: u32 = tag::HASH;
    const KIND: u32 = object_kind::SINGLE;
    fn block_len(o: Object, block: GuestPtr<u8>) -> u64 {
        let hmac = o.flags().load() & object_flag::HMAC != 0;
        match Kind::of(o.alg().load() as usize, hmac) {
            Some(k) if o.kind().load() == object_kind::MULTI => cng::kdf::multi_block(k, o.count().load()).1,
            _ => custom_len(block.cast()),
        }
    }
}

/// A key derivation key, which owns its secret's block, `count` bytes.
impl Layout for KdfKey {
    const TAG: u32 = tag::KEY;
    const KIND: u32 = object_kind::KDF_KEY;
    fn block_len(o: Object<KdfKey>, _: GuestPtr<u8>) -> u64 {
        u64::from(o.count().load())
    }
}

/// A cipher key, `count` bytes of it, which owns no block.
impl Layout for CipherKey {
    const TAG: u32 = tag::KEY;
    const KIND: u32 = object_kind::CIPHER_KEY;
    fn block_len(_: Object<CipherKey>, _: GuestPtr<u8>) -> u64 {
        0
    }
}

/// An asymmetric key, which owns its material's block, `count` bytes.
impl Layout for AsymKey {
    const TAG: u32 = tag::KEY;
    const KIND: u32 = object_kind::ASYMMETRIC_KEY;
    fn block_len(o: Object<AsymKey>, _: GuestPtr<u8>) -> u64 {
        u64::from(o.count().load())
    }
}

/// An agreement's secret, `count` bytes of it, which owns no block.
impl Layout for Secret {
    const TAG: u32 = tag::SECRET;
    const KIND: u32 = 0;
    fn block_len(_: Object<Secret>, _: GuestPtr<u8>) -> u64 {
        0
    }
}

/// The bytes in a CSHAKE or KMAC object's block at `c`, its header included.
fn custom_len(c: GuestPtr<CustomHeader>) -> u64 {
    custom::size(
        field!(c, CustomHeader.key_len).load(),
        field!(c, CustomHeader.n_len).load(),
        field!(c, CustomHeader.s_len).load(),
    )
}

/// The tag of whatever is at `at`, read byte by byte with volatile reads, so
/// the read happens whatever its alignment (an unmapped address faults here,
/// as on Windows; an optimizer may not skip it).
pub fn tag_at(at: GuestPtr<ObjectHead>) -> u32 {
    let tag = field!(at, ObjectHead.tag).cast::<u8>();
    u32::from_le_bytes([0, 1, 2, 3].map(|i| ptr::read_u8(tag.add(i).addr())))
}

/// Touch what an object of `len` bytes would use of the caller's buffer
/// `place`, before anything is allocated (D593 item 5).
pub fn probe_place(place: Place, len: u32) {
    if let Place::Caller(at) = place {
        ptr::probe_write(ptr::buffer(GuestPtr::new(at), len));
    }
}

/// A block holding a copy of `bytes`, for an object to own; `None` for no
/// bytes, `STATUS_NO_MEMORY` if the heap refuses.
pub fn block_of(bytes: GuestSlice<u8>) -> Result<Option<SecretBlock>, u32> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let block = SecretBlock::new(bytes.len() as u64).ok_or(NO_MEMORY)?;
    ptr::move_bytes(GuestPtr::new(block.addr()), bytes);
    Ok(Some(block))
}

/// One of this DLL's objects, by its address, which is the program's handle
/// to it: a `T`, or an [`ObjectHeader`] alone while its kind is not known.
pub struct Object<T = ObjectHeader>(GuestPtr<T>);

impl<T> Clone for Object<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Object<T> {}

impl Object {
    /// The object that `h` names: a value that is not NULL, points at `tag`
    /// and is a multiple of 16. The tag is read first, so an unmapped `h`
    /// faults, as on Windows (D584 item 4).
    pub fn named(h: impl HandleValue, tag: u32) -> Option<Object> {
        let at = GuestPtr::<ObjectHeader>::new(h.wide());
        (!at.is_null() && tag_at(at.cast()) == tag && at.addr().is_multiple_of(16)).then_some(Object(at))
    }

    /// The object as a `T`, if its kind word says that it is one.
    pub fn downcast<T: Layout>(self) -> Option<Object<T>> {
        (self.kind().load() == T::KIND).then_some(Object(self.0.cast()))
    }
}

impl<T> Object<T> {
    /// The program's handle to the object.
    pub fn handle<H: HandleValue>(self) -> H {
        H::from_wide(self.0.addr())
    }

    fn header(self) -> GuestPtr<ObjectHeader> {
        self.0.cast()
    }

    fn tag(self) -> GuestPtr<u32> {
        field!(field!(self.header(), ObjectHeader.head), ObjectHead.tag)
    }

    /// The [`object_kind`].
    pub fn kind(self) -> GuestPtr<u32> {
        field!(field!(self.header(), ObjectHeader.head), ObjectHead.word1)
    }

    /// The algorithm's index in [`cng::tables::ALGS`].
    pub fn alg(self) -> GuestPtr<u32> {
        field!(self.header(), ObjectHeader.alg)
    }

    /// The [`object_flag`]s.
    pub fn flags(self) -> GuestPtr<u32> {
        field!(self.header(), ObjectHeader.flags)
    }

    /// The bytes the object uses.
    pub fn used(self) -> GuestPtr<u32> {
        field!(self.header(), ObjectHeader.used)
    }

    /// What the object's `ProviderHandle` property answers.
    pub fn provider(self) -> HBcryptAlg {
        HBcryptAlg::from_wide(field!(self.header(), ObjectHeader.provider).load())
    }

    /// A count of what the object holds, as its [`Layout`] says; a multi-hash
    /// object's elements.
    pub fn count(self) -> GuestPtr<u32> {
        field!(self.header(), ObjectHeader.count)
    }

    /// The header's last word: a KDF key's hash, any other key's extent.
    pub fn extra(self) -> GuestPtr<u32> {
        field!(self.header(), ObjectHeader.extra)
    }

    /// Take the object's busy word, waiting while another thread has it: its
    /// contents, until the guard is dropped.
    pub fn lock(self) -> ObjectGuard<T> {
        let busy = BusyWord::lock(field!(self.header(), ObjectHeader.busy));
        ObjectGuard { contents: Contents { object: self }, _busy: busy }
    }
}

impl<T: Layout> Object<T> {
    /// End the object: from here on its handle names nothing. `None` if
    /// another thread ended it first.
    pub fn retire(self) -> Option<Retired<T>> {
        self.tag().compare_exchange(T::TAG, 0).then_some(Retired { contents: Contents { object: self } })
    }
}

/// The settings, which the program changes one at a time.
impl Object<CipherKey> {
    pub fn mode(self) -> GuestPtr<u32> {
        field!(self.0, CipherKey.mode)
    }

    pub fn segment(self) -> GuestPtr<u32> {
        field!(self.0, CipherKey.segment)
    }

    pub fn effective(self) -> GuestPtr<u32> {
        field!(self.0, CipherKey.effective)
    }

    pub fn unit(self) -> GuestPtr<u32> {
        field!(self.0, CipherKey.unit)
    }
}

/// The words [`cng::asym::Key::of_words`] takes.
impl Object<AsymKey> {
    pub fn stage(self) -> GuestPtr<u32> {
        field!(self.0, AsymKey.state)
    }

    pub fn bits(self) -> GuestPtr<u32> {
        field!(self.0, AsymKey.bits)
    }

    pub fn curve(self) -> GuestPtr<u32> {
        field!(self.0, AsymKey.curve)
    }

    pub fn key_flags(self) -> GuestPtr<u32> {
        field!(self.0, AsymKey.flags)
    }
}

/// What an object holds that its busy word locks: `locked_field!(contents,
/// CipherKey.iv)` for a field, and the methods for the rest.
pub struct Contents<T> {
    object: Object<T>,
}

impl<T> Contents<T> {
    pub fn object(&self) -> Object<T> {
        self.object
    }

    /// [`locked_field!`](guest_common::locked_field)'s.
    pub fn project<F>(&self, offset: usize, field: fn(T) -> F) -> LockedPtr<'_, F> {
        LockedPtr::new(self.object.0, self).project(offset, field)
    }

    fn block_word(&self) -> GuestPtr<u64> {
        field!(self.object.header(), ObjectHeader.block)
    }

    /// The end of the bytes the object uses.
    fn end(&self) -> GuestPtr<u8> {
        self.object.0.cast::<u8>().add(self.object.used().load() as usize)
    }

    /// The bytes past the header that the object uses.
    fn body(&self) -> GuestSlice<u8> {
        let used = self.object.used().load() as usize;
        GuestSlice::new(self.object.header().add(1).cast(), used - size_of::<ObjectHeader>())
    }
}

impl<T: Layout> Contents<T> {
    /// The block the object owns: empty, at NULL, for none.
    pub fn block(&self) -> GuestSlice<u8> {
        let block = GuestPtr::<u8>::new(self.block_word().load());
        let len = if block.is_null() { 0 } else { T::block_len(self.object, block) };
        GuestSlice::new(block, len as usize)
    }

    /// The block, taken from the object, to be wiped and freed.
    pub fn take_block(&self) -> Option<SecretBlock> {
        let block = self.block();
        self.block_word().store(0);
        SecretBlock::from_raw(block.ptr().addr(), block.len() as u64)
    }

    /// A copy of the block, for another object.
    pub fn copy_block(&self) -> Result<Option<SecretBlock>, u32> {
        block_of(self.block())
    }

    /// Give the object `block`: [`take_block`](Self::take_block) takes it
    /// back.
    pub fn set_block(&self, block: Option<SecretBlock>) {
        self.block_word().store(block.map_or(0, SecretBlock::into_raw));
    }
}

impl Contents<ObjectHeader> {
    fn state<E>(&self) -> GuestPtr<E> {
        self.object.0.add(1).cast()
    }

    /// The hash state of an object being made.
    pub fn init_state<E: Engine>(&self, make: impl FnOnce() -> E) {
        ptr::init(self.state::<E>(), self.end(), make);
    }

    /// Run `f` on the hash state, copied out of the object and back
    /// ([`ptr::with_state`]).
    pub fn state_mut<E: Engine, R>(&self, f: impl FnOnce(&mut E) -> R) -> R {
        ptr::with_state(self.state::<E>(), self.end(), f)
    }

    /// A multi-hash object's element states, `count` of them, and their end.
    fn elements<E>(&self) -> (GuestPtr<E>, GuestPtr<u8>) {
        let states = GuestPtr::<E>::new(self.block_word().load());
        (states, states.add(self.object.count().load() as usize).cast())
    }

    /// The state of element `i` of a multi-hash object being made.
    pub fn init_element<E: Engine>(&self, i: u32, make: impl FnOnce() -> E) {
        let (states, end) = self.elements::<E>();
        ptr::init(states.add(i as usize), end, make);
    }

    /// Run `f` on the state of element `i` of a multi-hash object, copied out
    /// of its block and back ([`ptr::with_state`]).
    pub fn element_mut<E: Engine, R>(&self, i: u32, f: impl FnOnce(&mut E) -> R) -> R {
        let (states, end) = self.elements::<E>();
        ptr::with_state(states.add(i as usize), end, f)
    }
}

impl Contents<CipherKey> {
    fn rc4(&self) -> GuestPtr<Rc4> {
        field!(self.object.0, CipherKey.rc4).cast()
    }

    /// The keystream position of an RC4 key being made.
    pub fn init_rc4(&self, state: Rc4) {
        ptr::init(self.rc4(), self.end(), || state);
    }

    /// Run `f` on an RC4 key's keystream position, copied out of the object
    /// and back ([`ptr::with_state`]).
    pub fn rc4_mut<R>(&self, f: impl FnOnce(&mut Rc4) -> R) -> R {
        ptr::with_state(self.rc4(), self.end(), f)
    }
}

impl Contents<Secret> {
    /// The agreement's value.
    pub fn value(&self) -> GuestSlice<u8> {
        GuestSlice::new(field!(self.object.0, Secret.z).cast(), self.object.count().load() as usize)
    }
}

/// An object's [`Contents`], locked: dropping it lets go of the busy word.
#[must_use = "the object is unlocked when the guard drops"]
pub struct ObjectGuard<T> {
    contents: Contents<T>,
    _busy: BusyWord,
}

impl<T> Deref for ObjectGuard<T> {
    type Target = Contents<T>;
    fn deref(&self) -> &Contents<T> {
        &self.contents
    }
}

/// The words of a new object's header.
pub struct Header {
    /// The [`object_kind`].
    pub kind: u32,
    pub alg: u32,
    pub flags: u32,
    pub used: u32,
    pub provider: HBcryptAlg,
    pub block: Option<SecretBlock>,
    pub count: u32,
    pub extra: u32,
}

/// An object being made, in the caller's buffer or a process-heap block,
/// which is wiped and freed if the object is never published (D593).
pub struct NewObject<T> {
    contents: Contents<T>,
    heap: Option<SecretBlock>,
}

impl<T: Layout> NewObject<T> {
    /// The object `place` says, a heap block being `len` bytes;
    /// `STATUS_NO_MEMORY` if the heap refuses.
    pub fn new(place: Place, len: u32) -> Result<NewObject<T>, u32> {
        match place {
            Place::Caller(at) => Ok(NewObject::at(at, None)),
            Place::Heap => {
                let b = SecretBlock::new(u64::from(len)).ok_or(NO_MEMORY)?;
                Ok(NewObject::at(b.addr(), Some(b)))
            }
        }
    }

    /// A process-heap block of a `T`'s size, all zero.
    pub fn zeroed() -> Option<NewObject<T>> {
        let b = SecretBlock::new_zeroed(size_of::<T>() as u64)?;
        Some(NewObject::at(b.addr(), Some(b)))
    }

    fn at(at: u64, heap: Option<SecretBlock>) -> NewObject<T> {
        NewObject { contents: Contents { object: Object(GuestPtr::new(at)) }, heap }
    }

    /// The object's `PROVIDER_ALLOCATED` flag.
    pub fn allocated(&self) -> u32 {
        if self.heap.is_some() { object_flag::PROVIDER_ALLOCATED } else { 0 }
    }

    /// Write the header, its tag still 0: no handle yet.
    pub fn describe(&self, h: Header) {
        let o = self.object;
        o.tag().store(0);
        o.kind().store(h.kind);
        o.alg().store(h.alg);
        o.flags().store(h.flags);
        field!(o.header(), ObjectHeader.busy).store(0);
        o.used().store(h.used);
        field!(o.header(), ObjectHeader.provider).store(h.provider.wide());
        // The object's from here on: the destroy takes it back.
        self.set_block(h.block);
        o.count().store(h.count);
        o.extra().store(h.extra);
    }

    /// Zero what the object uses past its header.
    pub fn zero_body(&self) {
        self.body().fill(0);
    }

    /// The first `used` bytes of `from`, a copy of it but for the words that
    /// are the copy's own: its flags, extent and block. The tag stays 0.
    pub fn copy_of(&self, from: &Contents<T>, flags: u32) {
        let (o, src) = (self.object, from.object);
        ptr::move_bytes(o.0.cast(), GuestSlice::new(src.0.cast(), src.used().load() as usize));
        o.tag().store(0);
        o.flags().store(flags);
        field!(o.header(), ObjectHeader.busy).store(0);
        self.block_word().store(0);
    }

    /// The object, a handle from here on: its tag is written last, and the
    /// object is the program's until its destroy.
    pub fn publish(self) -> Object<T> {
        let o = self.object;
        o.tag().store(T::TAG);
        if let Some(b) = self.heap {
            b.into_raw();
        }
        o
    }
}

impl<T> Deref for NewObject<T> {
    type Target = Contents<T>;
    fn deref(&self) -> &Contents<T> {
        &self.contents
    }
}

/// An object whose handle is gone, for its destroy.
#[must_use = "the object is still to be wiped and freed"]
pub struct Retired<T> {
    contents: Contents<T>,
}

impl<T> Retired<T> {
    /// Wipe the object's first `len` bytes, and free it unless it is in the
    /// program's buffer.
    pub fn free(self, len: u32) {
        let o = self.object;
        let flags = o.flags().load();
        GuestSlice::new(o.0.cast::<u8>(), len as usize).wipe();
        if flags & object_flag::PROVIDER_ALLOCATED != 0 {
            drop(HeapBlock::from_raw(o.0.addr()));
        }
    }

    /// Wipe and free the object, which [`NewObject::zeroed`] made.
    pub fn free_block(self) {
        drop(SecretBlock::from_raw(self.object.0.addr(), size_of::<T>() as u64));
    }
}

impl<T> Deref for Retired<T> {
    type Target = Contents<T>;
    fn deref(&self) -> &Contents<T> {
        &self.contents
    }
}
