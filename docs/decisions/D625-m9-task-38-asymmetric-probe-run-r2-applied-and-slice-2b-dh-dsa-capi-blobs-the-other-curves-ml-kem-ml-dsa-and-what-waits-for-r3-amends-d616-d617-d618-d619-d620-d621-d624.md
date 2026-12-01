# D625. M9 Task 38: asymmetric probe run r2 applied, and slice 2b: DH, DSA, the CAPI blobs, the other curves, ML-KEM and ML-DSA, and what waits for r3 (amends D616, D617, D618, D619, D620, D621, D624)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D626, D627, D628
- **Superseded by:** —

**Decision.** minwine follows native run r2 of `m9_bcrypt_asym_probe`
(GitHub run 46657996071, `windows-2025`, Windows Server 2025 10.0.26100,
built from 2ff35a9; filed unedited as
`docs/m9-evidence/task38-bcrypt-asym-r2-windows/`, 623 lines, exit 0, last
line `m9 bcrypt asym probe: done`, empty stderr) on the points D624 item
10 left to it (items 1 to 5, quoting r2's `observe` lines), and slice 2b
implements DH, DSA, the CAPI blobs, the 23 short-Weierstrass curves no
per-curve crate covers, ML-KEM with `BCryptEncapsulate`/`BCryptDecapsulate`
and ML-DSA (items 6 to 9). Composite-ML-DSA and Composite-ML-KEM, which no
run has shown working or printed in full, wait for run r3 (item 10). r2's
families (`rsa2`, `ecc2`, `derive2`, `pq2`) observe bcrypt's own answers
and keys generated in the run; nothing depends on the virtual machine
(D607).

**1. ECC (settles D624 items 7 and 10).** Verification accepts the high-S
twin [`eccsign-ecdsa-*-verify high-s=0x0`] on every curve, as minwine did.
A private scalar of n or n + 1 is `STATUS_INVALID_PARAMETER`
[`eccblob-malformed-private d-equals-n=0xc000000d d-n-plus-1=0xc000000d`].
ECDSA takes flags 0, `BCRYPT_PAD_PKCS1` and `BCRYPT_PAD_PSS` (ignored)
and refuses the others [`ecc2-ecdsa-flags sign-0x8=0x0 sign-0xa=0x0
sign-0x1=0xc000000d`] (amends D624 item 7). A named magic imported into a
generic handle without a curve answers the NIST name
[`ecc2-named-into-generic curve=nistP256`]; a zero point in a private blob
is recomputed from d [`ecc2-q-zero point-recomputed=yes`]; a full private
blob into a generic handle makes a key without a curve name that agrees
with a named key [`ecc2-full-private-no-curve`]. curve25519 public blobs
take any Y [`ecc2-x25519 y-nonzero=0x0`] and refuse u = 0, 1 and p - 1
[`peer-u0-import=0xc000000d`, `-u1-`, `-p-minus-1-`]: minwine refuses the
points of order dividing 8 (a fixed clamped scalar, a multiple of 8, sends
exactly those to u = 0, computed with `x25519-dalek`); the two u of
order 8, which r2 did not try, are minwine's choice until r3 prints them
[`peer-order8-a-import`, `peer-order8-b-import`]. A secret's
`ProviderHandle` is the private key's algorithm handle
[`ecc2-secret-provider is=alg`].

**2. Explicit curve parameters** (settles D624 item 3's slice 2b part):
`ECCParameters` on a generic ECDH or ECDSA handle selects the modelled
curve whose parameter blob it equals, without a name (`ECCCurveName`
`STATUS_INVALID_PARAMETER` on the handle and on its keys, the named magic
for P-256/384/521) [r1 `eccblob-params set-p256-params=0x0
curve-after=st:0xc000000d key-magic=0x314b4345`]; a version other than 1
or a length the header does not give is `STATUS_NOT_SUPPORTED` [`version2`,
`cb-short`, `seed-declared`]. Parameters of any other curve Windows
accepts [`b-changed=0x0`]; minwine answers `STATUS_NOT_IMPLEMENTED`
(item 6's blocker: no crate computes on a curve chosen at run time).

**3. RSA (settles D624 items 5 and 6).**
- *Flags 0 with a padding structure is PSS*, the structure read as
  `BCRYPT_PSS_PADDING_INFO`: r2's signature with flags 0 and a PSS
  structure is a valid PSS signature with its SHA-256 and 32-byte salt
  [`rsa2-flags0-pss-struct`], a PKCS#1 structure is refused because the
  bytes after it are read as a salt [`rsa2-flags0-pkcs1-struct
  st=0xc000000d`, `rsa2-flags0-lengths`], and r1's `flags0-pad=0x0` and
  `verify flags0=0xc000a000` fit. minwine signs and verifies so (replaces
  D624 item 6 (a)'s `STATUS_NOT_IMPLEMENTED`).
- *Key length*: `KeyLength` is the larger of `BitLength` and the declared
  modulus' bits [`rsa2-bitlength-above keylength=2048`,
  `rsa2-mod-leading-zero keylength=1032`], `BlockLength` and
  `SignatureLength` the stored modulus' bytes [`blocklength=128`]; a
  modulus with a leading zero is stored trimmed [`cbmod=128`]. A finalized
  key's `KeyLength` setter takes a length generation takes and records it
  (`KeyLength` and the exported `BitLength`), others
  `STATUS_INVALID_PARAMETER` [`rsa2-keylength-after-finalize set-2048=0x0
  keylength=2048 bitlength=2048 set-5=0xc000000d`]; a pending key refuses
  513 and 384 [`rsa2-keylength-pending`].
- *Odd keys*: an even modulus imports and encrypts on Windows but verifies
  nothing [`rsa2-mod-even encrypt-pkcs1=0x0 verify=0xc000a000`]; minwine
  answers `STATUS_INVALID_SIGNATURE` to verification and
  `STATUS_INVALID_PARAMETER` to encryption, a recorded difference
  (`crypto-bigint`'s modular exponentiation needs an odd modulus, and
  hand-written exponentiation is ruled out). An unvalidated inconsistent
  private key signs nothing (`STATUS_UNSUCCESSFUL`), exports its private
  blob as given and encrypts [`rsa2-unvalidated-private sign=0xc0000001
  private-same=yes encrypt=0x0`].
- *Hashes*: MD2, MD4, SHA3-384 and SHA3-512 work with PSS, OAEP (when the
  modulus is long enough) and PKCS#1; SHAKE256 with PKCS#1 [`rsa2-hashes`].
  Windows also accepts SHAKE128/256 with PSS and SHAKE128 with OAEP; how it
  uses an XOF there (MGF1 over SHAKE, or SHAKE as the mask generator as RFC
  8702 does for PSS) is not shown, so minwine answers
  `STATUS_NOT_SUPPORTED` (a recorded difference) and r3 prints those
  outputs (item 10).

**4. `BCryptDeriveKey` (settles D624 item 8's inferences).**
SP800_56A_CONCAT spends the secret: a second concatenation, `TRUNCATE` and
`HASH` on it are `STATUS_INVALID_PARAMETER` [`derive2-concat-then`]. It
ignores the list's hash and takes the secret's strength: SHA-256 for P-256,
SHA-384 for P-384, SHA-512 for P-521 (three lists naming no hash, SHA-512
and SHA-1 give one SHA-256 output on P-256; recomputed from the printed Z
[`derive2-concat-*`]); a size query with the required parameters answers
the hash's length [`derive2-concat-query res=32`]; DH secrets take SHA-512
by Z's length (not observed). TLS_PRF with protocol 0x0304 runs TLS 1.2's
PRF with SHA-256 [`derive2-tlsprf-tls13`, recomputed]; minwine treats every
value outside {0x0002, 0x0300, 0x0301, 0x0302, 0xfeff} so (an inference).
Output lengths other than 48 and a missing seed are refused
[`-out32`, `-out64`, `-no-seed`]. A hash parameter must hold its NUL within
the buffer [`derive2-list hash-no-nul: st=0xc000000d`]; the first of two
hashes counts, unknown types and other KDFs' buffers are ignored, a list's
`ulVersion` is not read, the HMAC flag is ignored by HASH [`derive2-list`].
`TRUNCATE` keeps the last bytes for any length on ECC secrets too, and
takes and ignores any list [`derive2-truncate-*`]. HKDF is
`STATUS_INVALID_PARAMETER` whatever the list [`derive2-hkdf-*`], as D624
item 8 said.

**5. ML-KEM and ML-DSA operations** (settles D624 item 9's PQ points):
`BCryptEncapsulate`/`BCryptDecapsulate` take buffers of exactly the
secret's and ciphertext's sizes (larger, or a ciphertext of another length,
`STATUS_INVALID_BUFFER_SIZE`; shorter `STATUS_BUFFER_TOO_SMALL`), and a
tampered ciphertext decapsulates successfully to the implicit-rejection
secret [`pq2-mlkem768-exact`]. ML-DSA signing fails on 26100 for every flag
(0, `BCRYPT_PAD_PQDSA`, `BCRYPT_MLDSA_EXTERNAL_MU`, both), every padding
structure (none, empty, a context, a SHA256 pre-hash) and every input
length tried [`pq2-mldsa44-flags`]; only the size query succeeds [r1
`mldsa-mldsa44-pure st=0x0 res=2420`]. minwine reproduces that (item 9).

**6. Blocker: the NUMS curves** (amends D616 item 6, D624 item 3).
numsP256t1, numsP384t1 and numsP512t1 are twisted Edwards curves (type 2,
cofactor 4). RustCrypto offers no twisted-Edwards arithmetic over a chosen
prime field (`primeorder` is short-Weierstrass only; `curve25519-dalek` and
`ed448-goldilocks` are fixed curves); the only crate found with a generic
twisted-Edwards model is arkworks' `ark-ec` 0.6.0 (`TECurveConfig` over
`ark-ff` prime fields, crates.io read 2026-12-01), whose README states "This
is an academic proof-of-concept prototype, and in particular has not
received careful code review. This implementation is NOT ready for
production use." So the three names stay `STATUS_NOT_IMPLEMENTED`, a
blocker for the user's decision (adopting `ark-ec` or leaving them out),
and so do explicit parameters of curves no crate defines (item 2).

**7. FFC: DH, DSA and the CAPI blobs** (D617 item 3's compositions,
`crates/cng/src/asym/{dh,dsa,fips186,capi,ffdhe}.rs`):
- *Parameters*: DSA up to 1024 bits follows FIPS 186-2 Appendix 2.2 (SHA-1,
  a 20-byte seed, Count stored big-endian in the V1 blob, g from a random
  h); above 1024 FIPS 186-3 §A.1.1.2 with SHA-256, N = 256 and a 32-byte
  seed, g from §A.2.3 with index 1 (Windows' r1 and r2 fixtures regenerate
  exactly so, checked by the host tests and an independent script). Primes
  are tested with FIPS 186-4 Table C.1's Miller-Rabin rounds and a Lucas
  test through `crypto-primes`; DH keys without parameters take RFC 7919's
  ffdhe2048/3072/4096 (constants generated from the RFC by a script) and
  FIPS 186 groups at other lengths. DH x is drawn at full width in [2, p -
  2], as Windows' fixtures' lengths suggest; DSA signing and verification
  are the `dsa` crate's, with a random nonce and inputs of exactly N/8
  bytes.
- *Blobs*: DH, DSA V1/V2 and the CAPI layouts (`RSA1`/`RSA2`, `DH3`/`DH4`,
  `DSS1` to `DSS4`) are r1's bytes and agree with Learn's BLOBHEADER,
  RSAPUBKEY, DHPUBKEY_VER3 and DSSPUBKEY_VER3 pages; every r1/r2 DH, DSA and
  CAPI line's statuses, sizes and layouts match. Import verifies Seed and
  Count by recomputing the candidate at Count only (FIPS 186-3 §A.1.1.3
  steps 13 and 14's test of the earlier candidates is skipped, since
  Windows' Count reaches 1454; the host tests run the full check on the
  fixtures).
- *Recorded differences*: Windows writes 14 to 16 bytes past the size it
  reports for the CAPI DH and DSA blobs [r1 `CAPIDHPUBLICBLOB larger-res=432
  ... wrote=446`] and 4 or 20 bytes of a refused `RSAPUBLICBLOB` export on a
  DSA key [`dsablob-*-RSAPUBLICBLOB-export ... wrote=4`]; minwine writes
  neither. `RSA_SIGN`'s CAPI key algorithm is `CALG_RSA_SIGN` (only RSA's
  was observed).

**8. The 23 other short-Weierstrass names** (D624 item 3's slice 2b part):
secP160k1/r1/r2, wtls7, wtls9, secP192k1, secP224k1, brainpoolP160/192/224/
320/512 r1 and t1, x962P192v2/v3, x962P239v1/v2/v3 and ec192wapi, each over
`primefield`/`primeorder` 0.14.0 as `bp256` builds its curves
(`crates/cng/src/asym/ecc/weier.rs`). Constants were generated by script
from SEC 2 version 1.0 (secp160k1/r1/r2), SEC 2 v2.0 (secp192k1,
secp224k1), RFC 5639 (brainpool) and WAP-261-WTLS Appendix A (wtls9); for
the ANSI X9.62 curves and ec192wapi no document could be fetched, so their
constants are Windows' own `ECCParameters` bytes (D618 item 2). Windows
writes secp160r2's parameters for wtls7, although the WTLS specification's
curve 7 is secp160r1; minwine follows Windows. Every blob equals r1's and
r2's, and each curve's p and n are prime, G is on the curve and n·G is the
identity. `cbKey`, r and s take the order's width where it is a byte
longer than the field (D624 item 3), and ECCFULL blobs Learn's layout (the
coordinates at the field's length, d at the order's: not observed on those
five curves). ECDSA now truncates a long hash to its leftmost
order-length bits before the crate call (FIPS 186-5 §6.4.1): the `ecdsa`
crate takes the leftmost bytes, then the low bits, which differs when the
order's length is not a multiple of 8; this corrects slice 2a's P-521 for
hashes of 66 bytes or more. A key's `KeyLength` is the order's bits (161
on the 160-bit SEC curves, 225 on secP224k1: the existing rule, not
observed on them).

**9. ML-KEM and ML-DSA** (`crates/cng/src/asym/pq.rs`, `ml-kem` 0.3.4 with
`zeroize`, `ml-dsa` 0.1.2 with `zeroize` and `alloc`): parameter sets,
pending keys, properties (a post-quantum key writes 0 to `*pcbResult`
first and on a short buffer), the six blobs and their checks (FIPS 203's
encapsulation-key modulus and decapsulation-key hash checks
`STATUS_UNSUCCESSFUL`, seed export refused for keys imported expanded),
encapsulation (m from Task 35's source) and decapsulation as items 5 and
r1 show; ML-DSA's size query and refused signatures as on 26100;
ML-DSA verification through `ml-dsa` (pure with a context, HashML-DSA with
FIPS 204 §5.4's OIDs, external mu with 0x40), which no run has shown
(Windows cannot produce a signature; r3 verifies ACVP vectors, item 10).
The crates' expanded-key decoders are deprecated in favour of seeds and are
called with `#[allow(deprecated)]`; ML-DSA's s1/s2 coefficient ranges are
checked before `from_expanded`, whose decoder would otherwise reach an
assertion on malformed input. Every r1/r2 ML-KEM and ML-DSA line matches
except values of the run's random keys; ACVP keyGen, encapDecap and sigVer
vectors (usnistgov/ACVP-Server at 975de31) pass.

**10. Run r3** (`m9-iocp-windows`, `programs=m9_bcrypt_asym_probe`,
`runner=windows-2025`) runs the probe's new family `pq3` (every
Composite-ML-DSA and Composite-ML-KEM set's public, private and seed blobs
in full, composite encapsulation and decapsulation with exact sizes,
ML-DSA-44 verification of ACVP sigVer vectors (pure, pre-hash, external mu)
and ML-KEM-768 decapsulation of ACVP vectors), and `rsa2-hashes` now prints
the SHAKE PSS signatures and OAEP ciphertexts. Its entry decides the
composites (draft revision, key encodings, combiner) and the SHAKE
paddings.

**Amends** D616 (items 1 and 6: item 6 and the composites wait for r3),
D617 (items 1 and 3: `ml-dsa` takes `alloc` instead of `rand_core`; the
FIPS 186 compositions, the curve constants from Windows' bytes where no
document is fetchable, the ECDSA leftmost-bits step, the curve25519 order
check), D618 (items 3 to 6: items 1, 2, 3, 7, 8 and 9), D619 (items 1, 2, 4
and 7: items 3, 5 and 9), D620 (items 3 to 5: items 4 and 5), D621 (item 1:
the `pq3` family; item 4: the documents and vectors of items 7 to 9), D624
(items 3, 5 to 8 and 10, as stated in items 1 to 5).

**What this rules out.** A refused RSA flags-0 signature, a list's hash in
SP800_56A_CONCAT, an ML-DSA signature on 26100's terms, low-order
curve25519 peers, composites or NUMS curves answered before their evidence
or the user's decision, and writing past a reported size.
