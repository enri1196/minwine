# D1268. M11: a certificate is never returned as its own issuer

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`CertGetIssuerCertificateFromStore` never returns the subject itself. It answers
NULL with `CRYPT_E_SELF_SIGNED` in two cases:

- the subject names itself as its issuer and its own key verifies its signature,
  whether or not the store holds it;
- the first certificate that matches the subject's issuer name is the subject,
  byte for byte. Its signature is then wrong, or of an algorithm that minwine
  does not verify (MD2 and RSA-PSS, for example).

Learn gives `CRYPT_E_SELF_SIGNED` the meaning "the issuer certificate is the same
as the subject certificate", which covers both.

## Context

The function came with pull request 35, for the checks of `_nvngx.dll` that its
author reports in Expedition 33 and in Cyberpunk 2077. As submitted it covered
only the first case. A root whose signature did not verify was returned as its
own issuer at every call, so a program that walks up a chain until NULL would
never end.

## What is inferred

Learn does not say these, and no native run has been made:

- **Flags with `CRYPT_E_SELF_SIGNED`.** They are updated as for a found issuer:
  `CERT_STORE_SIGNATURE_FLAG` is cleared in the first case and stays set in the
  second, the time check is made, and a revocation check sets
  `CERT_STORE_NO_CRL_FLAG`.
- **Bad arguments.** A NULL subject or flags pointer, or a store that is not one,
  is `E_INVALIDARG`.

Learn contradicts itself on a revocation check that finds no CRL. minwine follows
its specific sentence: `CERT_STORE_REVOCATION_FLAG` stays set and
`CERT_STORE_NO_CRL_FLAG` is set. No CRL is ever looked for
(`limit crypt32-revocation`, D910).

## Consequences

A self-issued certificate that another key signed (a root's key rollover) is
`CRYPT_E_SELF_SIGNED` if it comes before its real issuer in the store, and gets
that issuer if it comes after.

`m11_nested_signature` checks both cases, the second with the test root's
signature changed.

**Rules out:** returning a context whose certificate is the subject's own.
