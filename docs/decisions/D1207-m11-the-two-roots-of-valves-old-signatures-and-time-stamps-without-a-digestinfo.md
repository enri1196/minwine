# D1207. M11: the two roots of Valve's old signatures, and time stamps without a DigestInfo (amends D739, D1184)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1631
- **Superseded by:** —

**Decision.** `WinVerifyTrust` accepts what Windows accepts of a file signed with
SHA-1 time stamps before 2021:

1. **Two more pinned roots** (D739 §5), each with the usages Microsoft's list gives
   it: **Thawte Timestamping CA** for time stamping only, and **DigiCert Assured ID
   Root CA** for client and server authentication, code signing, e-mail and time
   stamping. `crates/certs/roots/README.md` has their hashes.
2. **An RSA signature of a PKCS #7 signer may hold its digest alone**, without the
   `DigestInfo` that names the hash, when the signer names the bare `rsaEncryption`
   as its signature algorithm. The hash is then the one the signer names beside it. A
   certificate names hash and key together and gets no such leave.
3. **`Steam.dll`'s time stamp is checked** before the CLI copies the file (D1184):
   the chain is judged at the time of the stamp, as `WinVerifyTrust` does.

**Context.** The wrapper of BioShock finds Valve's `Steam.dll` of 2017 in a folder
above its own and asks `WinVerifyTrust` about it. minwine answered
`TRUST_E_TIME_STAMP`, and the wrapper ended the start with "Application load error
0x03". Each of the three parts was needed for the answer 0. Symantec's time stamping
service signed until 2017 with a certificate under Thawte Timestamping CA, and its
countersignature on this file is the bare SHA-1 digest under PKCS #1 v1.5 padding.
Such stamps are on most files of those years.

**Documented.**

- Learn, "Required trusted root certificates" (page of 2026-02-18), names Thawte
  Timestamping CA, expired on 2020-12-31, as necessary for Windows 10 and newer:
  "anything that was signed by using that certificate before the expiration date
  requires that the trusted root certificate is validated."
- Microsoft's `authroot.stl` of 2026-12-24 (the same file the other roots come from)
  has both entries with the SHA-256 of the pinned files. Thawte's also has property
  104, 2023-02-01, and property 126, 2021-02-01. `wincrypt.h` calls them
  `CERT_DISALLOWED_FILETIME_PROP_ID` and `CERT_NOT_BEFORE_FILETIME_PROP_ID`.
- The root program's "Deprecation Definitions": after a *disable* date nothing under
  the root is trusted, but signatures with a time stamp from before it still validate;
  after a *NotBefore* date newly issued certificates are not trusted, older ones and
  time stamps from before it are.
- `BCRYPT_PAD_PKCS1_OPTIONAL_HASH_OID` of `BCryptVerifySignature` is Windows' own way
  to take a signature with or without the `DigestInfo`; native runs show it (D624,
  `rsasign-optional-oid`).

**Inferred.**

- That property 104 is the disable date and 126 the NotBefore date. minwine need not
  hold either: both lie after the root's own end, 2020-12-31, and a chain is judged at
  the stamp's time, so no stamp and no certificate that they would refuse gets that
  far.
- That `WinVerifyTrust` uses the optional form for a PKCS #7 signer, and for exactly
  those that name `rsaEncryption`. No native run shows it. The wrapper asks the same
  question on Windows and starts there with the same file.

**Amends D1184.** Its "Not checked" is wrong: the root of the file's time stamp is in
Microsoft's current list. So is "then by name alone" for BioShock: its wrapper looks in
its own folder and in every folder above it, up to the drive's root, and never by the
plain name, so the `PATH` rule does not help this game. What does is the link
`steamapps/common/Steam.dll` that the Linux client itself keeps beside the games, as
the Windows client keeps a copy there. minwine reads it as an ordinary file.

**Limits.** SHA-1 is accepted as Windows accepts it here: there is no weak-hash policy.

**Ruled out.** Reading Microsoft's list at run time; a root for a usage the list does
not give it; passing over a time stamp that does not verify.
