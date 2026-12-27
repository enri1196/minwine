# D586. M9 Task 36: zeroize features on the RustCrypto crates, hkdf as a test cross-check, and the object layout as built (amends D580, D581)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D590, D591, D593, D1424
- **Superseded by:** —

**Decision.** Every RustCrypto crate of D580 that has a `zeroize` feature
is taken with it, and `crates/cng` depends on the `zeroize` crate 1.9.2
(MIT OR Apache-2.0, `default-features = false`), so the crates' own
states and temporaries are wiped when they are dropped. The user decided
this on 2026-11-30, answering D580 item 1's open question; it replaces
D580 item 1's "zeroize features are not enabled and the zeroize crate is
not added". With it, D580's set changes in one more point (`hkdf` becomes
a host-test dev-dependency, item 2), and D581's layout changes in four
points measured while building it (items 3 to 6). Recorded in slice 2,
before the dependency is added.

**1. Features.** crates.io, read 2026-11-30 with a generic client: the
newest `zeroize` is 1.9.2 (also its newest stable; `rust-version` 1.85;
reply in `target/m9/task-36/s2/crates-io-zeroize.json`, not durable). The
crates with the feature, each now `default-features = false, features =
["zeroize"]`: `digest`, `sha1`, `sha2`, `md-5`, `md2`, `md4`, `hmac`,
`cmac`, `ghash` and `aes` (whose `zeroize` is the implicit feature of its
optional dependency). `cipher`, `polyval`, `block-buffer`,
`crypto-common` and `hybrid-array` get theirs through those. `pbkdf2`,
`hkdf` and `kbkdf` have none. No `alloc` feature is enabled (zeroize's
default `alloc` is off). The versions of D580 item 1 are unchanged.
- *What it covers*: the hash cores, block buffers, HMAC pads, AES key
  schedules, CMAC and GHASH states implement `Zeroize`/`ZeroizeOnDrop`,
  so the clones `bcrypt.dll` finalizes, the PRF instances of the KDF
  compositions and PBKDF2's and the HMAC key blocks are wiped when they
  go out of scope. D580 item 1's recorded limitation (crate temporaries
  not wiped) is closed except for values a crate keeps in registers or
  copies it makes before a drop, which no Rust code controls.
- *What it does not change*: object memory in the guest is still wiped by
  `bcrypt.dll` at destroy (D581 item 5), since a state in an object buffer
  is never dropped; that wipe and minwine's own temporaries (copied
  secrets, KDF parameter copies, derived blocks) now use `zeroize` instead
  of hand-written volatile loops.
- *Cost*: there is no bcrypt workload in `tests/bench` (its manifest has
  none), so the cost on a hot hash path is not measured; it is one wipe of
  a cloned state (at most a few hundred bytes) per finish, against hashing
  the data itself. A bcrypt benchmark is left for the task that adds one.

**2. `hkdf` 0.13.0 becomes a dev-dependency.** D585 item 1: Windows takes
an HKDF PRK shorter than `HashLen` and AES-CMAC as HKDF's PRF, which
`hkdf::Hkdf` cannot express, so HKDF is a composition (RFC 5869 §2.2 and
§2.3) over the PRF of item 4 and the crate cross-checks it in the host
tests, as `kbkdf` does for SP 800-108 (D580 item 2). It leaves
`bcrypt.dll`'s link.

**3. One HMAC state type.** Every HMAC object holds `hmac::HmacReset<D>`,
reusable or not (D580 item 4 and D581 item 3 chose `Hmac<D>` for
non-reusable objects). It fits every footprint (item 5), halves the state
types the guest DLL instantiates, and gives a non-reusable object nothing
it can observe: after its finish the object is marked finished.

**4. One PRF interface for the KDFs.** SP 800-108, the TLS PRFs, HKDF and
PBKDF2 run over a `crates/cng` PRF that is HMAC over one of the seven
hashes or AES-CMAC with a 16, 24 or 32-byte key (D585 item 1), chosen at
run time; PBKDF2 calls `pbkdf2::pbkdf2::<PRF>` with the concrete
`Hmac<D>` or `Cmac<Aes*>` type.

**5. Layout as built** (D581 items 1, 2, 6):
- The 48-byte header of D581 item 1 is kept; the state follows at offset
  48 of the 16-aligned handle. The footprints, asserted at compile time
  for the guest target against `ObjectLength - 22` (D584 item 2): plain
  hashes 48 plus the core's size, HMAC 48 plus `HmacReset<D>`, AES-CMAC 48
  plus one enum over `Cmac<Aes128 | Aes192 | Aes256>`, AES-GMAC 48 plus an
  encrypt-only AES key schedule enum, `GHash`, the nonce, the partial
  block and the length (all far inside 2896).
- *Multi-hash elements all live in one process-heap block* of `nHashes`
  states (D581 item 6 put the ones that fit at a `cbPerElement` stride in
  the caller's buffer and kept a keyed template). The buffer then holds
  only the header; each element is a keyed `HmacReset`/CMAC state or a
  plain core, reset in place after a finish, so no template is needed.
  One code path instead of two, and no element state at an alignment the
  stride (264, 360, ...) does not give. The block is wiped and freed at
  destroy; its allocation failing is `STATUS_NO_MEMORY`.
- *KDF keys*: the header, then the HKDF fields (hash, finalized flag, PRK
  length, PRK up to 64 bytes) in the object; the secret in its own heap
  block (D581 item 7, unchanged).

**6. The busy word never covers caller memory** (D581 item 8). A fault in
caller memory unwinds through `bcrypt.dll` to the program's handler, so a
word held at that moment would stay held. Each call therefore takes the
object's busy word only around reads and writes of the object itself:
`BCryptHashData` and multi-hash data copy the input to a 1 KiB stack
buffer outside the word and update under it, chunk by chunk;
`BCryptFinishHash`, `BCryptDeriveKeyCapi` and multi-hash finishes
finalize a clone under the word, release it, write the caller's output,
then take it again to commit (reset or finished), so an output that
faults leaves the object unfinished as on Windows (D584 item 4);
`BCryptKeyDerivation` copies the key's secret and HKDF state under the
word and derives without it. Typed access to a state in guest memory goes
through `guest-dlls/bcrypt/src/ptr.rs` (D581 item 1's one new `unsafe`
module): an aligned, bounds-checked view and an in-place initialisation.

**What this rules out.** A crate taken without its `zeroize` feature;
`hkdf` or `kbkdf` linked into `bcrypt.dll`; `Hmac<D>` objects; element
states in the caller's buffer; the busy word held across a read or write
of memory other than the object.
