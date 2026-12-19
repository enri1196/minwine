# D1000. WinTrust's signer carries crypt32's chain context

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`WTD_STATEACTION_VERIFY`'s `CRYPT_PROVIDER_SGNR` for the signer now has a `pChainContext`: the chain crypt32's `CertGetCertificateChain` builds for the signer's certificate, with the default engine, at the signer's `sftVerifyAsOf`, the message's store as the additional store, and the code-signing usage unless `WTD_NO_POLICY_USAGE_FLAG` is set. `WTD_STATEACTION_CLOSE` frees it with `CertFreeCertificateChain`. It amends D954 item 10, which left `pChainContext` NULL; `psPfns` and `pPDSip` stay NULL (`limit wintrust-provider-data`).

Context: Hogwarts Legacy's Denuvo check verifies `steam_api64.dll` with `WinVerifyTrust`, gets 0, and still rejects the file after about 3.7 s of work with no NT calls (trace `target/hog-work/runs/r3/calls.1350327`, seq 884 to 895). An offline probe (`tests/guest-progs/m11_hog_signer_probe.c`) on a copy of the DLL showed every other field and crypt32 view matching the real signature; the NULL `pChainContext` was the one field Learn documents that minwine left empty. That it is the field the game reads is not shown.

Inferred, not observed natively: that Windows' Authenticode provider fills `pChainContext` for the signer (Learn names the member, not when it is set), the parameters of the chain (engine, time, store, usage), and that the timestamp countersigner's `pChainContext` may stay NULL here. A crypt32 failure leaves the field NULL rather than failing the verify. The chain context is a separate crypt32 block, not part of the provider block, so the provider block's layout is unchanged.
