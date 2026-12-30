# Pinned root certificates (D739 §5)

The public root certificates that anchor the selected programs'
Authenticode signatures, as Microsoft distributes them for its Trusted
Root Program: `http://ctldl.windowsupdate.com/msdownload/update/v3/static/trustedr/en/<SHA-1>.crt`,
downloaded on 2026-12-07. Each one's usages are those Microsoft's
`authroot.stl` gives its entry (the CTL's `CERT_ENHKEY_USAGE_PROP_ID`),
from `authrootstl.cab` of the same day (SHA-256
`4d388bef75f08c984ced335976f7549936c82335e5071c1067092d9028bec81e`;
`authroot.stl` SHA-256
`8944b786cafe3ce419d86d1e4f9b855104aa8ae159d990406adc517a6e2a0e32`).
Each SHA-256 below equals the CTL's 1.3.6.1.4.1.311.10.11.98 value for
the entry. `cargo test -p certs` checks every file against this table and
`src/roots.rs`.

| file | subject | SHA-1 | SHA-256 | usages |
|---|---|---|---|---|
| globalsign-code-signing-root-r45.cer | GlobalSign Code Signing Root R45 | 4efc31460c619ecae59c1bce2c008036d94c84b8 | 7b9d553e1c92cb6e8803e137f4f287d4363757f5d44b37d52f9fca22fb97df86 | 1.3.6.1.5.5.7.3.3 |
| globalsign-timestamping-root-r45.cer | GlobalSign Timestamping Root R45 | 139b1c712fd17c3ca5da6e5701afba0158f9d45d | 2bcbbfd66282c680491c8cd7735fdbbab7a8079b127bec60c535976834399af7 | 1.3.6.1.5.5.7.3.8 |
| certum-trusted-network-ca-2.cer | Certum Trusted Network CA 2 | d3dd483e2bbf4c05e8af10f5fa7626cfd3dc3092 | b676f2eddae8775cd36cb0f63cd1d4603961f49e6265ba013a2f0307b6d0b804 | 1.3.6.1.5.5.7.3.2 1.3.6.1.5.5.7.3.3 1.3.6.1.5.5.7.3.4 1.3.6.1.5.5.7.3.1 |
| certum-trusted-network-ca.cer | Certum Trusted Network CA | 07e032e020b72c3f192f0628a2593a19a70f069e | 5c58468d55f58e497e743982d2b50010b6d165374acf83a7d4a32db768c4408e | 1.3.6.1.5.5.7.3.2 1.3.6.1.5.5.7.3.3 1.3.6.1.4.1.311.10.3.4 1.3.6.1.5.5.7.3.4 1.3.6.1.5.5.7.3.6 1.3.6.1.5.5.7.3.7 1.3.6.1.5.5.7.3.1 1.3.6.1.5.5.7.3.8 |
| entrust-net-certification-authority-2048.cer | Entrust.net Certification Authority (2048) | 503006091d97d4f5ae39f7cbe7927d7d652d3431 | 6dc47172e01cbcb0bf62580d895fe2b8ac9ad4f873801e0c10b9c837d21eb177 | 1.3.6.1.5.5.7.3.2 1.3.6.1.5.5.7.3.3 1.3.6.1.5.5.7.3.4 1.3.6.1.5.5.7.3.8 |
| digicert-assured-id-root-ca.cer | DigiCert Assured ID Root CA | 0563b8630d62d75abbc8ab1e4bdfb5a899b24d43 | 3e9099b5015e8f486c00bcea9d111ee721faba355a89bcf1df69561e3dc6325c | 1.3.6.1.5.5.7.3.2 1.3.6.1.5.5.7.3.3 1.3.6.1.5.5.7.3.4 1.3.6.1.5.5.7.3.1 1.3.6.1.5.5.7.3.8 |
| thawte-timestamping-ca.cer | Thawte Timestamping CA | be36a4562fb2ee05dbb3d32323adf445084ed656 | 6b6c1e01f590f5afc5fcf85cd0b9396884048659fc2c6d1170d68b045216c3fd | 1.3.6.1.5.5.7.3.8 |
| microsoft-root-authority.cer | Microsoft Root Authority | a43489159a520f0d93d032ccaf37e7fe20a8b419 | f38406e540d7a9d90cb4a9479299640ffb6df9e224ecc7a01c0d9558d8dad77d | 1.3.6.1.5.5.7.3.3 1.3.6.1.5.5.7.3.8 |

What each anchors: GlobalSign Code Signing Root R45, Notepad++ 8.9.9's
signer (its files, `updater\GUP.exe` and `plugins\Config\nppPluginList.dll`);
GlobalSign Timestamping Root R45, their RFC 3161 timestamps; Certum
Trusted Network CA 2, SumatraPDF 3.6.1's signer; Certum Trusted Network
CA, its timestamp (through the cross-signed Certum Trusted Network CA 2
in the timestamp's message); Entrust.net Certification Authority (2048),
the RFC 3161 timestamps of NVIDIA's Streamline DLLs shipped with God of
War Ragnarok (Entrust Timestamping CA - TS1). Its row lists only the CTL
usages that its `CERT_NOT_BEFORE_ENHKEY_USAGE` (1.3.6.1.4.1.311.10.11.127)
does not name; Windows takes the others for certificates issued before
2025-04-16 (D1012, D1229); DigiCert Assured ID Root CA, what
Valve and many others signed with until about 2021 (D1207; its bytes are
those in the signature of Valve's `Steam.dll`, which have the SHA-256 the
CTL gives); Thawte Timestamping CA, the
time stamps of Symantec's (before 2012 VeriSign's) service until 2017, on
Valve's `Steam.dll` among others (D1207; fetched on 2026-12-24, with an
`authroot.stl` of the SHA-256 above); Microsoft Root Authority,
what Microsoft signed and stamped with until 2010, the cabinets of its
DirectX redistributable among others (D1631). That one is Windows' own:
its bytes are those in the signature of Microsoft's
`dotnetfx35.exe`, its serial number (`00c1008b3c3c8811d13ef663ecdf40`) and
its place among the trusted roots those of Learn's "Required trusted root
certificates". Learn has it for all purposes; minwine takes it for the two
that `WinVerifyTrust` asks for. A root is added here by a
decision.
