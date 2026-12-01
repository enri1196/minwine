# D610. M9 Task 37: cipher key objects and blobs: layout, properties, mode selection, key data, opaque and AES-wrap blobs, duplication, destruction and threads (amends D581, D593)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D613, D614, D615
- **Superseded by:** —

**Decision.** A cipher key is the common 48-byte key header (D608 item 4,
kind 4) followed by its algorithm's key schedule and its settings, all
inside the key object buffer (the caller's, or a process-heap block of the
algorithm's `ObjectLength` when `pbKeyObject` is NULL and `cbKeyObject` 0,
as documented for `BCryptGenerateSymmetricKey`, `BCryptImportKey` and
`BCryptDuplicateKey`); the key copies its algorithm, chaining mode,
`MessageBlockLength` and `EffectiveKeyLength` from the algorithm handle at
creation and never reads the handle again (D574 item 7's rule); its key
bytes are kept so that it can be exported and its schedule rebuilt when
its mode or effective length changes. The blobs are
`BCRYPT_KEY_DATA_BLOB` (documented layout), `BCRYPT_OPAQUE_KEY_BLOB`
(Windows' bytes as the probe shows them) and `BCRYPT_AES_WRAP_KEY_BLOB`
(RFC 3394 under an AES key, in scope because Learn documents it for both
`BCryptExportKey` and `BCryptImportKey` of symmetric keys). Recorded in
slice 1, before any code.

**1. The header and the key state** (minwine's layout; Windows' is
undocumented, and a program sees only the handle value, the buffer bytes
and the statuses):
- Header: D581 item 1's fields, with kind 4 (cipher key); flags
  `PROVIDER_ALLOCATED` plus cipher-key flags (IV property set, chain in
  progress if a chain's state lives in the key, D611 item 4); `USED` the
  bytes this key uses; `PROVIDER` the algorithm handle value (or the
  provider object for a pseudo-handle, as D593 item 1 does for multi-hash
  objects); `BLOCK` 0 unless a state does not fit (none is expected,
  item 2); `COUNT` the key length in bytes.
- At offset 48: the algorithm-specific settings (mode, message block
  length, effective key length, tag length bounds, the IV property and its
  length), the key bytes (at most 64, RC4's 512 bits), then the crate state
  at its alignment: the block cipher (`Aes128/192/256` with both
  directions, `Des`, `TdesEde2`, `TdesEde3`, `Rc2`), `Rc4`'s 258-byte
  stream state (which persists across calls, D611 item 7), `Xts128<Aes*>`,
  or ChaCha20-Poly1305's key alone; GCM keys add GHASH's `H` state only if
  minwine caches it.
- Rule: every state above, plus the header, the settings, the key bytes
  and the worst misalignment (15 bytes), fits inside the shortest buffer
  Windows accepts for its algorithm and mode, checked by a host test
  against the run (as D581 item 2). With D609 item 4's sizes: AES-256 48 +
  ~96 + 480 against 654 (624 if Windows' slack is 30 as for KDF keys), 3DES
  48 + ~96 + 384 against 558, DES 48 + ~96 + 128 against 542, DESX 48 +
  ~96 + 128 + 16 against 574, RC2 48 + ~96 + 128 against 414, RC4 48 + ~96
  + 258 against 654, XTS-AES-256 48 + ~96 + 960 against 1182, ChaCha20 48 +
  ~96 + 32 against 166. The shortest buffer Windows accepts per algorithm
  and mode (its slack), the bytes it writes in the buffer, and what a
  destroy leaves: **to check (probe, kgen, kdestroy)**. If a run shows a
  shorter buffer than a state needs (CHACHA20_POLY1305 is the tight one:
  166 bytes), the entry that applies the run moves that state to a heap
  block owned by the key, wiped and freed at destroy.

**2. `ObjectLength` and the GCM key.** An AES handle in GCM reports 3262,
in the other modes 654 (`setprop mode-AES-ChainingModeGCM objlen=3262`).
Whether `BCryptGenerateSymmetricKey` on a GCM handle refuses a 654-byte
buffer, whether a key made in CBC with 654 bytes can be switched to GCM by
`BCryptSetProperty(ChainingMode)` on the key (and with what status), and
what `ObjectLength` a key handle answers: **to check (probe, kmode,
kprops)**. minwine needs no more than 654 bytes for a GCM key (GHASH's
state is 144 bytes, D609 item 4), so it accepts what Windows accepts and
refuses with Windows' status, never more strictly.

**3. Creation** (`BCryptGenerateSymmetricKey` on a cipher handle, amends
D593 item 2's "ciphers `STATUS_NOT_IMPLEMENTED`"): the order of D593 item
2 (handle, class, `phKey`, buffer, flags, secret) is the starting point;
for a cipher, the secret's accepted lengths (each `KeyLengths` value, the
lengths between them, 0, a longer secret truncated as Learn says), NULL
with a length, flags, a pseudo-handle, and whether DES/3DES weak keys or
parity matter: **to check (probe, kgen)**. A pseudo-handle key takes the
pseudo-handle's mode (`pseudo` records); whether it can change it
afterwards on the key (the pseudo-handle itself refuses with
`STATUS_ACCESS_DENIED`, `setprop-pseudo-AES_CBC`): **to check (probe,
kmode)**.

**4. Key-handle properties** (the extension of D608 item 3). For each
cipher key, plain and from a pseudo-handle, duplicated and imported:
`BCryptGetProperty` of every name the Task 35 probe lists, with D574 item
3's four answers (size query, exact, short, larger buffer), and
`BCryptSetProperty` of `ChainingMode`, `MessageBlockLength`,
`EffectiveKeyLength`, `IV`, `AuthTagLength`, `KeyLength`, `KeyStrength`,
`ObjectLength` and an unknown name, with lengths, NULL input and flags:
**to check (probe, kprops, kmode)**. Expected from the documentation:
`KeyLength` the key's size in bits, `KeyStrength` "the number of bits in
the key" ("This property only applies to keys"), `IV` "the initialization
vector (IV) for a key. This property only applies to keys", `BlockLength`,
`ChainingMode`, `AlgorithmName`, `ProviderHandle`, `AuthTagLength` in CCM
and GCM, `EffectiveKeyLength` on RC2, `MessageBlockLength` in CFB and XTS.
Which of these are readable, which settable, their values (DES's
`KeyLength` 56 or 64, 3DES's 168 or 192, DESX's), and whether a mode set on
the algorithm handle after the key was made changes the key: **to check
(probe, kprops, kmode)**. What the `IV` property does in an encryption
whose `pbIV` is NULL, and whether a call that updates `pbIV` also updates
it: **to check (probe, enc)**.

**5. Blobs.**
- *`BCRYPT_KEY_DATA_BLOB`* (Learn, `BCRYPT_KEY_DATA_BLOB_HEADER`): `dwMagic`
  `BCRYPT_KEY_DATA_BLOB_MAGIC` (0x4d42444b), `dwVersion`
  `BCRYPT_KEY_DATA_BLOB_VERSION1` (1), `cbKeyData`, then the key bytes:
  12 + n bytes. Export: the key bytes exactly as given (a truncated secret
  exports its truncation?), DES/3DES bytes with or without parity fixed,
  the size query, the exact, short (with what `*pcbResult` holds; Learn:
  "If buffer pbOutput is too small, pcbResult receives the number of bytes
  required") and larger buffers. Import: a wrong magic or version, a
  `cbKeyData` larger or smaller than `cbInput - 12`, trailing bytes,
  `cbInput` below 12, a key length the algorithm refuses, `hImportKey`
  given, NULL input, flags, and the object buffer rules as for creation:
  **to check (probe, kblob)**.
- *`BCRYPT_OPAQUE_KEY_BLOB`* ("specific to a single CSP ... only intended to
  be used for interprocess transfer of keys"): what Windows' bytes contain
  (a header, the key bytes, the mode, the IV property), whether they
  depend on the mode or carry state, and what a tampered, truncated or
  cross-algorithm blob does on import: **to check (probe, kblob)**. minwine
  writes the layout the probe shows when it is plain (header fields and the
  key bytes); if it carries data minwine cannot reproduce (a schedule, a
  pointer, a per-boot value), the entry that applies the run defines
  minwine's own layout with the same size and header and records the
  difference.
- *`BCRYPT_AES_WRAP_KEY_BLOB`* ("Rfc3565KeyWrapBlob"; Learn: `hExportKey`
  "must be an AES key handle" for the Microsoft provider, and the key "must
  be a multiple of 8 bytes long"): RFC 3394's wrap through `aes-kw`, the
  output 8 bytes longer than the key. Whether the KEK's own chaining mode
  matters, a KEK that is not AES (or is a KDF key), a key whose length is
  not a multiple of 8 (RC4 5 bytes, RC2 7 bytes), a NULL `hExportKey`, an
  integrity failure on import (status, and whether a key is made), and
  whether the KEK may be XTS-AES: **to check (probe, kwrap)**.
- Other names: an asymmetric blob type (`PUBLICBLOB`, `PRIVATEBLOB`,
  `RSAPUBLICBLOB`, `LEGACY_*`) or an unknown or NULL name on a symmetric
  key: **to check (probe, kblob, asym)** (D608 item 4).

**6. `BCryptDuplicateKey`** (Learn: `STATUS_INVALID_HANDLE` "is also
returned if the key to duplicate is not a symmetric key"): copies the
header (with its own buffer, `USED` and provider flag), the settings, the
key bytes and the crate state. Whether the copy keeps a mode, IV property,
`MessageBlockLength` and `EffectiveKeyLength` set on the source key, RC4's
stream position, and a GCM/CCM chain in progress (if the chain's state is
in the key); the buffer rules (shortest, NULL with a length, misaligned),
flags, `phNewKey` NULL: **to check (probe, kdup)**. The source's busy word
is held while it is copied (D581 item 8).

**7. `BCryptDestroyKey`, zeroization and lifetime** (D569 item 6, D581
item 5, D586 items 1 and 6): the tag is cleared first by compare-and-swap,
then the bytes the key used (header, settings, key bytes, state) are wiped
with `zeroize`, a heap block wiped and freed, and a provider-allocated
object freed. A key outlives its algorithm handle (D574 item 7; **to check
(probe, kdestroy)** for cipher keys). Destroying a key while another thread
uses it is the program's error, as for hash objects (D581 item 8); a
destroyed key's handle answers `STATUS_INVALID_HANDLE` while its memory is
unchanged. Each call takes the key's busy word only around reads and writes
of the key itself, never across caller memory (D586 item 6): an
encryption copies the state it needs under the word, transforms the caller's
data outside it (RC4 and any chain state written back under the word), so
concurrent calls on one key are serialized per update and never undefined
behaviour. Whether Windows serializes two threads encrypting with one key
(RC4's stream, a CBC key with distinct IVs): **to check (probe, thread)**
(observation only; minwine's rule stands unless the run shows torn
results Windows would never give).

**Amends D581** (item 1's kind list and item 7's "first three header words
are the common key contract Task 37 extends") and **D593** (item 2's
"ciphers ... `STATUS_NOT_IMPLEMENTED` until Tasks 37 and 38" for the cipher
class).

**What this rules out.** Reading the algorithm handle after creation; a key
state outside the key object buffer where it fits; minwine's footprint
reported as `ObjectLength`; a blob layout taken from a library; a KEK other
than AES accepted for the wrap blob unless the run shows Windows accepts
it; a lock held across caller memory; keeping key bytes or a schedule after
destroy.
