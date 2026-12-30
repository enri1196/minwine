# D1635. Certificates that Microsoft distrusts are refused, and so is MD5 below a public root (amends D739, D1631)

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Two rules for every chain that crypt32.dll and wintrust.dll build.
They were asked for in review, because D1631 makes Microsoft Root Authority a trusted
root: the false Windows Update of the Flame malware (2012) led to it.

1. **Untrusted certificates.** The three that Microsoft Security Advisory 2718704
   names are refused wherever they are in a chain, by the SHA-1 thumbprints of its
   table. `WinVerifyTrust` returns `TRUST_E_EXPLICIT_DISTRUST` (0x800B0111), before
   any other failure of the chain; `CertGetCertificateChain` marks the certificate
   with `CERT_TRUST_IS_EXPLICIT_DISTRUST`. A time stamp through one is
   `TRUST_E_TIME_STAMP`.
2. **MD5.** A certificate below a pinned root whose signature is MD5 is refused:
   `TRUST_E_CERT_SIGNATURE`, and `CERT_TRUST_HAS_WEAK_SIGNATURE` with
   `CERT_TRUST_IS_NOT_SIGNATURE_VALID` in the chain. A root's own signature does not
   matter, and neither does MD5 below a root of the user's own machine.
3. The algorithm a certificate names outside its signed part has to be the one it
   names inside (RFC 5280 §4.1.1.2). Otherwise a changed copy would have another
   thumbprint and pass the first rule.

**From Microsoft's documentation:** the thumbprints; the statuses' names and
meanings (Learn, "Certificate and Trust Return Values", `CERT_TRUST_STATUS`); that
`CertGetCertificateChain` sets those two bits together for a weak certificate.

**Inferred, not observed on Windows:** that distrust is reported before every other
failure; `TRUST_E_CERT_SIGNATURE` as `WinVerifyTrust`'s answer to MD5.

**Possibly stricter than Windows for signed files; not observed.** Advisory 2862973
(version 3.0), which restricts MD5 below the roots of Microsoft's programme, says
that what calls `CertGetCertificateChain` "will no longer trust certificates with
MD5 hashes", with every certificate of the chain inspected. It also says that the
update "does not affect binaries signed by certificates using a MD5 hash
algorithm". Which of the two holds for `WinVerifyTrust` it does not say; rule 2
refuses there too. No file at hand needs such a certificate: in the DirectX
cabinets, the .NET Framework and Visual C++ setups and the other redistributables
that Steam brought, the only MD5 certificate is Microsoft Root Authority itself,
which is a root. If a program is found that Windows accepts and this refuses, the
rule is what to change.

**Not covered:** the certificates of other advisories (2524375, 2607712, 2641690),
the registry's `Disallowed` store, and MD5 below roots that only the host's own
bundle has.
