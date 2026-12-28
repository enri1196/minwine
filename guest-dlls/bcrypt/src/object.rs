//! bcrypt.dll's hash, key and secret objects (D1341).
//!
//! The program holds an object by its address, in a buffer of its own or a
//! process-heap block, and may use it on several threads at once. So no Rust
//! reference to one is ever made (D688 rule 1), and there are three ways to
//! it:
//!
//! - [`Object`], which any thread may have: what the object was when the call
//!   looked its handle up ([`Words`]), and [`Object::lock`];
//! - [`Contents`], the parts that change (the hash state, the key and IV, the
//!   settings, the secret, the block an object owns): only from the guard that
//!   `lock` returns, which holds the object ([`Held`]) until it is dropped,
//!   or from the one below;
//! - [`NewObject`], an object that no other thread has yet, and
//!   [`Object::destroy`], after which none has it any more: its contents
//!   without the lock.
//!
//! A handle is an address, so another object may have it as soon as this one
//! is destroyed. Each object has a number of its own, in the upper bits of its
//! kind word, and `lock` refuses one that is not the object the call began
//! with, as a destroyed one (D1424). The bit that says the object is held is in
//! the same word, so that taking it and comparing the number are one step: a
//! block that is something else by then is not written to (D1434).
//!
//! An object is held around the object itself only, never across the
//! program's memory (D586 item 6) nor while memory is allocated
//! ([`Object::look`]).

use alloc::vec::Vec;
use core::ops::Deref;
use core::sync::atomic::{AtomicU32, Ordering};

use cng::ObjectHead;
use cng::asym::AsymKey;
use cng::asym::secret::Secret;
use cng::cipher::{CipherKey, Rc4};
use cng::hash::custom::{self, CustomHeader};
use cng::hash::{Engine, Kind, ObjectHeader, Place, object_flag, object_kind};
use cng::kdf::KdfKey;
use cng::status::{INVALID_HANDLE, NO_MEMORY};
use cng::tag;
use guest_common::field;
use guest_common::sync::{LockedPtr, NoStop, yield_now};

use crate::handle::{HBcryptAlg, HandleValue};
use crate::imports::{HeapBlock, SecretBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};

/// What an object's memory is, starting with its [`ObjectHeader`].
pub trait Layout: Sized {
    /// The first word of a live one ([`cng::tag`]).
    const TAG: u32;
    /// The header's kind word ([`object_kind`]).
    const KIND: u32;
    /// The length of `block`, which the object with contents `o` owns.
    fn block_len(o: &Contents<Self>, block: GuestPtr<u8>) -> u64;
    /// The bytes from the object's address that its end wipes.
    fn extent(o: &Contents<Self>) -> u32 {
        o.used()
    }
}

/// A hash or multi-hash object: the header, then a hash's state, whose type
/// is its algorithm's [`Engine`]. It may own a block: a CSHAKE or KMAC
/// object's key, N and S, or a multi-hash object's element states.
impl Layout for ObjectHeader {
    const TAG: u32 = tag::HASH;
    const KIND: u32 = object_kind::SINGLE;
    fn block_len(o: &Contents<Self>, block: GuestPtr<u8>) -> u64 {
        let words = Words::at(o.at);
        match Kind::of(words.alg as usize, words.flags & object_flag::HMAC != 0) {
            Some(k) if words.kind() == object_kind::MULTI => cng::kdf::multi_block(k, words.count).1,
            _ => custom_len(block.cast()),
        }
    }
}

/// A key derivation key, which owns its secret's block, `count` bytes.
impl Layout for KdfKey {
    const TAG: u32 = tag::KEY;
    const KIND: u32 = object_kind::KDF_KEY;
    fn block_len(o: &Contents<KdfKey>, _: GuestPtr<u8>) -> u64 {
        u64::from(o.count().load())
    }
}

/// A cipher key, `count` bytes of it, which owns no block. Its whole buffer is
/// wiped, as Windows leaves it zero to its end (D613 item 3).
impl Layout for CipherKey {
    const TAG: u32 = tag::KEY;
    const KIND: u32 = object_kind::CIPHER_KEY;
    fn block_len(_: &Contents<CipherKey>, _: GuestPtr<u8>) -> u64 {
        0
    }
    fn extent(o: &Contents<CipherKey>) -> u32 {
        o.extra().load()
    }
}

/// An asymmetric key, which owns its material's block, `count` bytes.
impl Layout for AsymKey {
    const TAG: u32 = tag::KEY;
    const KIND: u32 = object_kind::ASYMMETRIC_KEY;
    fn block_len(o: &Contents<AsymKey>, _: GuestPtr<u8>) -> u64 {
        u64::from(o.count().load())
    }
}

/// An agreement's secret, `count` bytes of it, which owns no block.
impl Layout for Secret {
    const TAG: u32 = tag::SECRET;
    const KIND: u32 = 0;
    fn block_len(_: &Contents<Secret>, _: GuestPtr<u8>) -> u64 {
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

/// The bytes that an object at `place` has: from its address to the end of the
/// program's `buffer`, or a heap block of `len`.
pub fn room(place: Place, buffer: GuestSlice<u8>, len: u32) -> u32 {
    match place {
        Place::Caller(at) => (buffer.len() as u64 - (at - buffer.ptr().addr())) as u32,
        Place::Heap => len,
    }
}

/// A block holding a copy of `bytes`, for an object to own; `None` for no
/// bytes, `STATUS_NO_MEMORY` if the heap refuses.
pub fn block_of(bytes: GuestSlice<u8>) -> Result<Option<SecretBlock>, u32> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let block = SecretBlock::new(bytes.len() as u64).ok_or(NO_MEMORY)?;
    Ok(Some(ptr::keeping(block, |block| ptr::move_bytes(block.start(), bytes)).0))
}

/// The bits of an object's second word that say its [`object_kind`], or which
/// algorithm it is. Above them are [`HELD`] and the object's number.
pub const KIND_BITS: u32 = 0x7F;

/// The bit of the second word that a thread sets while it uses, changes or ends
/// the object ([`Held`]).
const HELD: u32 = 0x80;

/// The second word of a new object of `kind`, or of algorithm `kind`: its number
/// is its own until 2^24 more are made.
pub fn numbered(kind: u32) -> u32 {
    static MADE: AtomicU32 = AtomicU32::new(0);
    const ONE: u32 = HELD << 1;
    MADE.fetch_add(ONE, Ordering::Relaxed) & !(ONE - 1) | kind & KIND_BITS
}

/// The second word at `at`, whether the object is held or not.
pub fn second_word(at: GuestPtr<ObjectHead>) -> u32 {
    field!(at, ObjectHead.word1).load() & !HELD
}

/// An object that this thread holds. Another one waits for it, and a stop of
/// this one until it lets go: when this is dropped.
#[must_use = "the object is let go when the guard drops"]
pub struct Held {
    at: GuestPtr<ObjectHead>,
    /// What letting go stores in the second word.
    after: u32,
    _no_stop: NoStop,
}

impl Held {
    /// Hold the object at `at` whose tag is `tag` and whose second word is
    /// `word`, waiting while another thread has it. `STATUS_INVALID_HANDLE` if
    /// it is gone, whose memory may be anything by then: it is not written to.
    pub fn take(at: GuestPtr<ObjectHead>, tag: u32, word: u32) -> Result<Held, u32> {
        while is_there(at, tag, word) {
            let no_stop = NoStop::new();
            if field!(at, ObjectHead.word1).compare_exchange(word, word | HELD) {
                return Ok(Held { at, after: word, _no_stop: no_stop });
            }
            drop(no_stop);
            yield_now();
        }
        Err(INVALID_HANDLE)
    }

    /// End the object: its handle names nothing from here on, and no thread
    /// takes it any more, since it stays held until its memory is wiped.
    pub fn end(mut self) {
        field!(self.at, ObjectHead.tag).store(0);
        self.after |= HELD;
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        field!(self.at, ObjectHead.word1).store(self.after);
    }
}

/// Is the object with this tag and second word at `at`, and not another one?
pub fn is_there(at: GuestPtr<ObjectHead>, tag: u32, word: u32) -> bool {
    second_word(at) == word && field!(at, ObjectHead.tag).load() == tag
}

fn header<T>(at: GuestPtr<T>) -> GuestPtr<ObjectHeader> {
    at.cast()
}

fn head<T>(at: GuestPtr<T>) -> GuestPtr<ObjectHead> {
    field!(header(at), ObjectHeader.head)
}

fn tag_word<T>(at: GuestPtr<T>) -> GuestPtr<u32> {
    field!(head(at), ObjectHead.tag)
}

fn kind_word<T>(at: GuestPtr<T>) -> GuestPtr<u32> {
    field!(head(at), ObjectHead.word1)
}

/// The words of an object's header, each read whole.
#[derive(Clone, Copy)]
pub struct Words {
    /// The [`object_kind`] and the object's number.
    kind: u32,
    /// The algorithm's index in [`cng::tables::ALGS`].
    pub alg: u32,
    /// The [`object_flag`]s.
    pub flags: u32,
    /// The bytes the object uses.
    pub used: u32,
    /// What the object's `ProviderHandle` property answers.
    pub provider: HBcryptAlg,
    /// A count of what the object holds, as its [`Layout`] says; a multi-hash
    /// object's elements.
    pub count: u32,
}

impl Words {
    fn at<T>(at: GuestPtr<T>) -> Words {
        let h = header(at);
        Words {
            kind: second_word(head(at)),
            alg: field!(h, ObjectHeader.alg).load(),
            flags: field!(h, ObjectHeader.flags).load(),
            used: field!(h, ObjectHeader.used).load(),
            provider: HBcryptAlg::from_wide(field!(h, ObjectHeader.provider).load()),
            count: field!(h, ObjectHeader.count).load(),
        }
    }

    /// The [`object_kind`].
    pub fn kind(&self) -> u32 {
        self.kind & KIND_BITS
    }
}

/// One of this DLL's objects, by its address, which is the program's handle
/// to it: a `T`, or an [`ObjectHeader`] alone while its kind is not known.
///
/// It derefs to the [`Words`] it had when the call looked it up. Those that
/// change (some flags, an asymmetric key's count) are read again from its
/// [`Contents`].
pub struct Object<T = ObjectHeader> {
    at: GuestPtr<T>,
    tag: u32,
    words: Words,
}

impl<T> Clone for Object<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Object<T> {}

impl<T> Deref for Object<T> {
    type Target = Words;
    fn deref(&self) -> &Words {
        &self.words
    }
}

impl Object {
    /// The object that `h` names: a value that is not NULL, points at `tag`
    /// and is a multiple of 16. The tag is read first, so an unmapped `h`
    /// faults, as on Windows (D584 item 4).
    pub fn named(h: impl HandleValue, tag: u32) -> Option<Object> {
        let at = GuestPtr::<ObjectHeader>::new(h.wide());
        if at.is_null() || tag_at(at.cast()) != tag || !at.addr().is_multiple_of(16) {
            return None;
        }
        // An object's tag is stored after its words, and cleared before them.
        // So the words are one object's if it was there before they were read
        // and still is.
        let mut o = Object { at, tag, words: Words::at(at) };
        if !o.there() {
            return None;
        }
        o.words = Words::at(at);
        o.there().then_some(o)
    }

    /// The object as a `T`, if its kind word says that it is one.
    pub fn downcast<T: Layout>(self) -> Option<Object<T>> {
        let Object { at, tag, words } = self;
        (words.kind() == T::KIND).then_some(Object { at: at.cast(), tag, words })
    }
}

impl<T> Object<T> {
    /// Is the object still there, and not another one with its handle?
    fn there(&self) -> bool {
        is_there(head(self.at), self.tag, self.words.kind)
    }

    /// Hold the object, waiting while another thread does: its contents,
    /// until the guard is dropped. `STATUS_INVALID_HANDLE`, as for a
    /// destroyed object, if it is gone (inferred: no native run shows what
    /// Windows answers then).
    pub fn lock(self) -> Result<ObjectGuard<T>, u32> {
        let held = Held::take(head(self.at), self.tag, self.words.kind)?;
        Ok(ObjectGuard { contents: Contents { at: self.at }, held })
    }
}

impl<T: Layout> Object<T> {
    /// End the object, whose handle names nothing from here on: its block and its
    /// bytes are wiped, and what is not in the program's buffer is freed.
    /// `STATUS_INVALID_HANDLE` if another thread ended it first.
    pub fn destroy(self) -> Result<(), u32> {
        let ObjectGuard { contents: o, held } = self.lock()?;
        held.end();
        drop(o.take_block());
        let (flags, len) = (o.flags().load(), T::extent(&o));
        GuestSlice::new(o.at.cast::<u8>(), len as usize).wipe();
        if flags & object_flag::PROVIDER_ALLOCATED != 0 {
            drop(HeapBlock::from_raw(o.at.addr()));
        }
        Ok(())
    }
}

/// The bytes an object uses, its tag 0, and its block's, as they were in one
/// moment.
pub struct Copied {
    object: Vec<u8>,
    block: Vec<u8>,
}

impl Copied {
    /// A block for the copy to own. `STATUS_INVALID_HANDLE` for an object that is
    /// longer than the copy's `room`: none of its kind is.
    pub fn block_for(&self, room: u32) -> Result<Option<SecretBlock>, u32> {
        if self.object.len() > room as usize { Err(INVALID_HANDLE) } else { block_of(ptr::slice_of(&self.block)) }
    }
}

impl<T: Layout> Object<T> {
    /// A copy of the object, for [`NewObject::describe_copy`].
    pub fn copied(self) -> Result<Copied, u32> {
        let mut object = ptr::zeros(self.used as usize)?;
        let (block, ()) = self.look(|o| GuestSlice::new(o.at.cast(), object.len()).read_into(&mut object))?;
        object[..size_of::<u32>()].fill(0);
        Ok(Copied { object, block })
    }

    /// A copy of the object's block, and what `also` finds in the same moment.
    /// The copy's memory is taken before the object is locked; if the block
    /// has another length by then, once more.
    pub fn look<R>(self, mut also: impl FnMut(&Contents<T>) -> R) -> Result<(Vec<u8>, R), u32> {
        let mut len = self.lock()?.block().len();
        loop {
            let mut copy = ptr::zeros(len)?;
            let state = self.lock()?;
            let block = state.block();
            if block.len() == len {
                block.read_into(&mut copy);
                let found = also(&state);
                return Ok((copy, found));
            }
            len = block.len();
        }
    }
}

/// What an object has that only the thread that holds it uses: `locked_field!(contents,
/// CipherKey.iv)` for a field, and the methods for the rest.
pub struct Contents<T> {
    at: GuestPtr<T>,
}

impl<T> Contents<T> {
    fn header(&self) -> GuestPtr<ObjectHeader> {
        header(self.at)
    }

    /// The [`object_flag`]s.
    pub fn flags(&self) -> GuestPtr<u32> {
        field!(self.header(), ObjectHeader.flags)
    }

    /// The bytes the object uses.
    pub fn used(&self) -> u32 {
        field!(self.header(), ObjectHeader.used).load()
    }

    /// A count of what the object holds, as its [`Layout`] says.
    pub fn count(&self) -> GuestPtr<u32> {
        field!(self.header(), ObjectHeader.count)
    }

    /// The header's last word: a KDF key's hash, any other key's extent.
    pub fn extra(&self) -> GuestPtr<u32> {
        field!(self.header(), ObjectHeader.extra)
    }

    /// [`locked_field!`](guest_common::locked_field)'s.
    pub fn project<F>(&self, offset: usize, field: fn(T) -> F) -> LockedPtr<'_, F> {
        LockedPtr::new(self.at, self).project(offset, field)
    }

    fn block_word(&self) -> GuestPtr<u64> {
        field!(self.header(), ObjectHeader.block)
    }

    /// The end of the bytes the object uses.
    fn end(&self) -> GuestPtr<u8> {
        self.at.cast::<u8>().add(self.used() as usize)
    }

    /// The bytes past the header that the object uses.
    fn body(&self) -> GuestSlice<u8> {
        GuestSlice::new(self.header().add(1).cast(), self.used() as usize - size_of::<ObjectHeader>())
    }
}

impl<T: Layout> Contents<T> {
    /// The block the object owns: empty, at NULL, for none.
    pub fn block(&self) -> GuestSlice<u8> {
        let block = GuestPtr::<u8>::new(self.block_word().load());
        let len = if block.is_null() { 0 } else { T::block_len(self, block) };
        GuestSlice::new(block, len as usize)
    }

    /// The block, taken from the object, to be wiped and freed.
    pub fn take_block(&self) -> Option<SecretBlock> {
        let block = self.block();
        self.block_word().store(0);
        SecretBlock::from_raw(block.ptr().addr(), block.len() as u64)
    }

    /// Does the block hold these bytes?
    pub fn block_is(&self, bytes: &[u8]) -> bool {
        let block = self.block();
        let mut part = [0; 64];
        let same = block.len() == bytes.len()
            && block.chunks(part.len()).zip(bytes.chunks(part.len())).all(|(held, given)| {
                let held_bytes = &mut part[..given.len()];
                held.read_into(held_bytes);
                held_bytes == given
            });
        cng::hash::wipe(&mut part);
        same
    }

    /// Give the object `block`: [`take_block`](Self::take_block) takes it
    /// back.
    pub fn set_block(&self, block: Option<SecretBlock>) {
        self.block_word().store(block.map_or(0, SecretBlock::into_raw));
    }
}

impl Contents<ObjectHeader> {
    fn state<E>(&self) -> GuestPtr<E> {
        self.at.add(1).cast()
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
        (states, states.add(self.count().load() as usize).cast())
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

/// The settings, which the program changes one at a time.
impl Contents<CipherKey> {
    pub fn mode(&self) -> GuestPtr<u32> {
        field!(self.at, CipherKey.mode)
    }

    pub fn segment(&self) -> GuestPtr<u32> {
        field!(self.at, CipherKey.segment)
    }

    pub fn effective(&self) -> GuestPtr<u32> {
        field!(self.at, CipherKey.effective)
    }

    pub fn unit(&self) -> GuestPtr<u32> {
        field!(self.at, CipherKey.unit)
    }

    fn rc4(&self) -> GuestPtr<Rc4> {
        field!(self.at, CipherKey.rc4).cast()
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

/// The words [`cng::asym::Key::of_words`] takes.
impl Contents<AsymKey> {
    pub fn stage(&self) -> GuestPtr<u32> {
        field!(self.at, AsymKey.state)
    }

    pub fn bits(&self) -> GuestPtr<u32> {
        field!(self.at, AsymKey.bits)
    }

    pub fn curve(&self) -> GuestPtr<u32> {
        field!(self.at, AsymKey.curve)
    }

    pub fn key_flags(&self) -> GuestPtr<u32> {
        field!(self.at, AsymKey.flags)
    }
}

impl Contents<Secret> {
    /// The agreement's value.
    pub fn value(&self) -> GuestSlice<u8> {
        GuestSlice::new(field!(self.at, Secret.z).cast(), self.count().load() as usize)
    }
}

/// An object's [`Contents`], held: dropping it lets go of the object.
#[must_use = "the object is let go when the guard drops"]
pub struct ObjectGuard<T> {
    contents: Contents<T>,
    held: Held,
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
    pub count: u32,
    pub extra: u32,
}

/// An object being made, in the caller's buffer or a process-heap block, and
/// the block it is to own. Both are wiped and freed if the program does not get
/// the object's handle (D593, D1435).
pub struct NewObject<T> {
    contents: Contents<T>,
    /// The bytes from the object's address to the end of its buffer or block.
    room: u32,
    heap: Option<SecretBlock>,
    block: Option<SecretBlock>,
}

impl<T: Layout> NewObject<T> {
    /// The object `place` says, in the program's `buffer` or a heap block of
    /// `len` bytes, which owns `block`; `STATUS_NO_MEMORY` if the heap refuses.
    pub fn new(
        place: Place,
        buffer: GuestSlice<u8>,
        len: u32,
        block: Option<SecretBlock>,
    ) -> Result<NewObject<T>, u32> {
        let room = room(place, buffer, len);
        let (at, heap) = match place {
            Place::Caller(at) => (at, None),
            Place::Heap => {
                let b = SecretBlock::new(u64::from(len)).ok_or(NO_MEMORY)?;
                (b.addr(), Some(b))
            }
        };
        Ok(NewObject { contents: Contents { at: GuestPtr::new(at) }, room, heap, block })
    }

    /// A process-heap block of a `T`'s size, all zero, which owns `block`.
    pub fn zeroed(block: Option<SecretBlock>) -> Result<NewObject<T>, u32> {
        let b = SecretBlock::new_zeroed(size_of::<T>() as u64).ok_or(NO_MEMORY)?;
        let contents = Contents { at: b.start() };
        Ok(NewObject { contents, room: size_of::<T>() as u32, heap: Some(b), block })
    }

    /// The bytes from the object's address to the end of its buffer or block.
    pub fn room(&self) -> u32 {
        self.room
    }

    /// The object's `PROVIDER_ALLOCATED` flag.
    pub fn allocated(&self) -> u32 {
        if self.heap.is_some() { object_flag::PROVIDER_ALLOCATED } else { 0 }
    }

    fn block_addr(&self) -> u64 {
        self.block.as_ref().map_or(0, SecretBlock::addr)
    }

    /// Write the header, its tag still 0: no handle yet.
    pub fn describe(&self, h: Header) {
        let o = self.header();
        tag_word(o).store(0);
        kind_word(o).store(numbered(h.kind));
        field!(o, ObjectHeader.alg).store(h.alg);
        self.flags().store(h.flags);
        field!(o, ObjectHeader.busy).store(0);
        field!(o, ObjectHeader.used).store(h.used);
        field!(o, ObjectHeader.provider).store(h.provider.wide());
        self.block_word().store(self.block_addr());
        self.count().store(h.count);
        self.extra().store(h.extra);
    }

    /// Zero what the object uses past its header.
    pub fn zero_body(&self) {
        self.body().fill(0);
    }

    /// Make this one a copy of `from`, with a number and a block of its own.
    /// The tag stays 0.
    pub fn describe_copy(&self, from: &Copied) {
        let o = self.header();
        ptr::write_bytes(o.cast(), &from.object);
        kind_word(o).store(numbered(T::KIND));
        self.flags().store(self.flags().load() & !object_flag::PROVIDER_ALLOCATED | self.allocated());
        self.block_word().store(self.block_addr());
    }

    /// Have `write` make the object, and give the program its handle at `out`.
    ///
    /// If the program's memory is bad, nothing of the object is left (D1435): not
    /// when it is the object's, which other threads may take away, and not when it
    /// is `out`'s, where nobody has the handle yet.
    pub fn give<H: HandleValue + ptr::Pod>(self, out: GuestPtr<H>, write: impl FnOnce(&NewObject<T>)) {
        // The tag last: the object is a handle's only once it is whole.
        let make = |new: &NewObject<T>| {
            write(new);
            let object = Object { at: new.at, tag: T::TAG, words: Words::at(new.at) };
            tag_word(new.at).store(T::TAG);
            object
        };
        let (new, object) = if self.heap.is_some() {
            let object = make(&self);
            (self, object)
        } else {
            ptr::keeping(self, |new| make(new))
        };
        // The object's from here on: its destroy takes them back.
        for block in [new.heap, new.block].into_iter().flatten() {
            block.into_raw();
        }
        ptr::give(out, H::from_wide(object.at.addr()), || {
            // Ended by another thread that had no handle: nothing is left either.
            let _ = object.destroy();
        });
    }
}

impl<T> Deref for NewObject<T> {
    type Target = Contents<T>;
    fn deref(&self) -> &Contents<T> {
        &self.contents
    }
}
