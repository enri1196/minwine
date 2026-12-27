# D1480. M11: the two COM layers become one (amends D1319, D1334 and D321)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1481
- **Superseded by:** —

**Decision.** An owned COM reference says which interface it is: `Com<IStream>`. `guest_common::com` (D1334) has the interface lists, and objects of our own are written against the same lists. `object::Com`, an address with no interface, goes when its last user has moved, and so do `object.rs`'s `invoke!`, its `Arg` and its `interface!`. `Class`, `Object`, `Shared`, `Weak` and `create` stay: they count references correctly, and only what they give and take is typed. combase's `context.rs` and `stream.rs` are converted with this decision, to prove it. ole32 is not: the lead reviews this first (`docs/plans/typed-guest-dlls.md`, section 3).

**An example.** `CoRegisterMessageFilter` was `(new: Ptr, old: Ptr) -> u32`. It is now `(new: GuestPtr<IMessageFilter>, old: GuestPtr<GuestPtr<IMessageFilter>>) -> u32`. `CreateStreamOnHGlobal` takes an `HGlobal` and a `GuestPtr<GuestPtr<IStream>>`.

## The design

- **`Com<I>`** (`com/owned.rs`) owns one reference. Dropping it calls `Release`, cloning it calls `AddRef`. `from_raw` takes a reference over, `of` adds one, `into_raw` and `give` hand it on. It has no `Deref` (D1334 ruled that out): a method is called on `c.ptr()`.
- **IIDs** stand in the interface lists, `IStream(IStreamVtbl): ISequentialStream = iid::ISTREAM { … }`, so `p.query::<IStream>()` cannot ask for one interface and take the answer for another. `query_as(&iid)` is for an IID that the program gave; it answers a `Com<IUnknown>`.
- **`implement!`** writes the methods of an object of ours. The compiler checks each one against the list: its place, its arguments, and that none is missing. A method gets the object as a `Shared`, so it lives until the method returns, and answers a `Result`.
- **`class! { Stream in ProcessHeap { IStream } }`** lists a class's interfaces once. Before, `heads()`, `find()` and the number in `at::<T, I>()` had to agree by hand.
- **`Shared::into_com::<I>()`** gives an object's interface, and compiles only for one that the class lists. `Shared::of_ptr` says whether a program's pointer is an object of ours.
- **An argument keeps its meaning.** In `object.rs` a `u64` was an address, in `com.rs` a 64-bit number; in 32-bit the two are passed differently. Only the second is left: an address is a `GuestPtr`.
- `GuestPtr<I>` still has `add_ref` and `release`, for the DLLs that count by hand. A converted DLL does not call them.
- `ISequentialStream`'s methods are called `read_bytes` and `write_bytes`, because `GuestPtr` has a `read` and a `write` of its own (D1334's reason against `Deref`).

The lists and the IIDs are those of Microsoft's `windows` crate 0.62.2, which was only read. mingw-w64's headers were not used (D1).

## Who uses `object.rs`

50 files of three DLLs import it. codegraph finds 41 that use its types; the others (`arith`, `convert`, `format`, `grid`, `time` and the like) take only small things such as `Answer` and `code` from it. It does not resolve calls through a vtable's fields; a text search counted those.

| | files | `invoke!` calls | objects' tables (`interface!`) |
|---|---|---|---|
| combase | `context`, `marshal`, `small` | 12, of which 7 are converted | 5, all converted |
| ole32 | `advise bind cache clipboard create dragdrop embed link lockbytes medium menu moniker parse propset small source stamps storage`, and by their types `base keep variant` | 204 | 27 |
| oleaut32 | `active base class connect dispatch font frame members picture safearray variant`, `typelib/{create info invoke library load mod real record simple}` | 44 | 17 |

`Weak` is used by ole32's `cache` and `link` and by oleaut32's `typelib/load`.

## How the DLLs move

Each part is one or more commits that build, pass the tests and can be reviewed alone. `From<com::Com<I>> for object::Com` joins a converted file to one that is not.

1. guest-common gets the design. No other DLL changes by a byte (release build, both widths).
2. combase's `context.rs` and `stream.rs`. Done with 1.
3. The rest of combase, D1481: `marshal`, `activate`, `call`, `apt`, `errorinfo`, `base`, `small`, with the suspects below.
4. ole32, D1482 on, a decision for each group: the interface lists it needs; `lockbytes`, `storage`, `stamps`, `propset`; `bind`, `moniker`, `parse`; `advise`, `cache`, `source`, `clipboard`, `medium`, `dragdrop`; `create`, `embed`, `link`, `menu`, `small`.
5. oleaut32: `base`, `variant`, `safearray`, `dispatch`; `connect`, `class`, `font`, `picture`; `frame`, `active`; `typelib`.
6. `object::Com`, `invoke!`, `object.rs`'s `Arg` and `interface!` go, and the vtables of `nt_types::abi` that nothing uses any more.

## What was repaired

Each was first shown on the old DLL, by `m11_typed_com` in both widths, in every run.

- **One stream used by two threads crashed the program.** The size, the position and the memory's address were read and changed without a lock; a read used the address that another thread's write had just freed. The same for a stream and its clone. Two writers also got the same place, so bytes were lost.
- **`CopyTo` onto the stream itself, or a clone of it, crashed or wrote wrong bytes:** the write moved the memory that it was copying from. Learn defines `CopyTo` as a read followed by a write, and it is one now.
- **`CoRegisterMessageFilter` let go of the wrong filter** when the new filter's `AddRef` registered one itself: one filter was given back twice and the other never. The new one gets its `AddRef` first, then the two change places.
- **Smaller:** `CopyTo` with no destination is `STG_E_INVALIDPOINTER` (Learn) instead of a crash. `QueryInterface` with no IID is `E_INVALIDARG` instead of a crash.

The program's memory is never touched while a stream's lock is held, since a fault would leave the lock taken for good. So the bytes go through a buffer of combase's, and that costs time: a read of 4 bytes takes 102 ns instead of 41, one of 64 KB 1.3 µs instead of 0.6, one of 1 MB 26 µs instead of 14.

**Inferred, not observed on Windows:** that one stream may be used by several threads at once (Learn does not say); that a fault in the program's buffer leaves the position moved on; that a stream whose HGLOBAL the program made smaller reads as shorter.

## Suspects, not repaired

"Shown" means that a test program saw it on the old DLL.

**In `object.rs`,** which ole32 and oleaut32 share. `Weak`, the end of an object and the order of the counts look sound.
- a. *Shown.* A method holds a reference to its object. If the method crashes on a bad pointer and the program catches that, the reference is never given back and the object stays for good.
- b. `Enum::next` puts its position back when an element cannot be given. If another thread took elements meanwhile, they are given twice. The elements already undone stay in the program's array.
- c. A method of an aggregated object keeps only the inner object, not the outer one that the program counts.
- d. An object that takes a reference to itself in `Class::end` and keeps it is freed all the same.
- e. `invoke!` evaluates its object twice. It goes in part 6.

**In combase,** for D1481.
- *Shown.* `CoGetClassObject` calls the program's `AddRef` with the class table locked: a program that registers a class there waits for ever. `CoRegisterClassObject` calls `Release` and writes the cookie under the same lock.
- *Shown.* Two threads that unmarshal the same bytes: one uses the entry that the other has freed, and crashes.
- *Shown.* The free-threaded marshaler's table data (`MSHLFLAGS_TABLESTRONG`) gives its one reference back at every unmarshal. `CoReleaseMarshalData` does not give back that of normal data.
- *Shown.* When the table of 512 marshalled objects is full, `CoMarshalInterface` fails and keeps its reference.
- `proxy_for` and `CoDisconnectObject` use an object that another thread can release between the look-up and the `AddRef`. A stub is given out while its count is 0. More than 8 stubs of one object are not all disconnected.
- `complete` says that a call is done before it sets the event, which the caller may have closed by then.
- `CoMarshalInterThreadInterfaceInStream` ignores that the stream could not be written.
- `CoDecrementMTAUsage` checks and clears its cookie in two steps. The error object's strings are read without a lock. A thread that ends makes its state again after it was freed. Two threads can both become the host STA.

## Checks

- `m11_typed_com` and `m11_wow64_typed_com`: 15 or 16 failures in each of 3 runs on the old DLL, none in 5 runs on the new one.
- Old and new DLL gave the same answers and the same bytes to 800,000 random calls (40 seeds, two widths) on streams, contexts, filters and call contexts, the repaired cases left out.
- What must not compile does not: another interface's pointer, a number for an `HGLOBAL`, a second release, a `Com` used after it was given away, `query` for an interface without an IID, and in `implement!` a wrong argument, a missing method and two in the wrong order.

**Ruled out.** Taking the server's side from the `windows` crate: it is a dependency, and its objects allocate from Rust's own heap. A third layer over the two.
