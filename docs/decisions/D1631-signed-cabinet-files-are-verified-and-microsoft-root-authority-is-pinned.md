# D1631. Signed cabinet files are verified, and Microsoft Root Authority is a pinned root (amends D739, D1207)

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** D1635
- **Superseded by:** —

**Decision.** `WinVerifyTrust` verifies the Authenticode signature of a cabinet
file as it does an image's: the digest, the signer, the chain, the usage and the
time. Microsoft's DirectX setup asks this of each cabinet before it opens it, and
goes no further when the answer is no.

1. **Where the signature is.** The cabinet's header has a 20-byte reserve
   (`cbCFHeader`, [MS-CAB] §2.1) with the signature's offset and length. The digest
   covers the file up to the signature, without `reserved1`, `cbCFHeader` and the
   reserve. **Observed** on the cabinets of Microsoft's DirectX redistributable of
   June 2010, whose signed digests match; no specification says it. The content
   type is `SPC_CAB_DATA_OBJID`.
2. **Bytes behind the signature** make the file fail with `TRUST_E_BAD_DIGEST`:
   nothing vouches for them. Windows' own answer was not observed.
3. **One more pinned root** (D739 §5): **Microsoft Root Authority**, what
   Microsoft signed and stamped with until 2010, for code signing and time
   stamping. Learn's "Required trusted root certificates" names it by its serial
   number. `crates/certs/roots/README.md` has where its bytes come from.
4. **`sha1WithRSASignature` of the OIW** (1.3.14.3.2.29) is the same algorithm as
   PKCS #1's `sha1WithRSAEncryption`; old Microsoft certificates name it so.

A root that signs for so many years brings what was signed badly with it: D1635 has
the two rules that limit it.

Tested on Microsoft's own cabinets when they are at hand
(`MINWINE_SIGNED_SAMPLES`), with one byte changed in the data and in the header and
with bytes appended, and on synthetic ones with offsets cut short or out of range.
