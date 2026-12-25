# D1229. The Entrust root's date is a not-before date, and its usages stay out (amends D1012)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The two properties of the Entrust.net root's `authroot.stl` entry that D1012
read are not the "disallowed" ones. Property 126 is
`CERT_NOT_BEFORE_FILETIME_PROP_ID` and 127 is
`CERT_NOT_BEFORE_ENHKEY_USAGE_PROP_ID`. The pinned root and its four usages stay
as D1012 has them.

| number | name in Microsoft's documentation (`CERTENROLL_PROPERTYID`, with the prefix `XCN_`) |
|---|---|
| 104 | `CERT_DISALLOWED_FILETIME_PROP_ID` |
| 122 | `CERT_DISALLOWED_ENHKEY_USAGE_PROP_ID` |
| 126 | `CERT_NOT_BEFORE_FILETIME_PROP_ID` |
| 127 | `CERT_NOT_BEFORE_ENHKEY_USAGE_PROP_ID` (`XCN_CERT_CERT_…` there) |

**What it changes in meaning.** Microsoft's Trusted Root Program says of
NotBefore: "Certificates issued AFTER the NotBefore date will no longer be
trusted, however certificates issued BEFORE to the NotBefore date will continue
to be trusted." So Windows still takes a certificate issued under this root
before 2025-04-16 for server authentication, IPsec and EFS. D1012 says that
those usages are disallowed since that date.

**Why the usages stay out.** The root is pinned for the time stamps of NVIDIA's
files, which need none of them. minwine is stricter than Windows there: a
server certificate of before 2025-04-16 under this root alone is refused by
`crypt32` and `wintrust`. A pinned root cannot say "issued before" today; a
program that needs one is the reason to add it.

Sources: `learn.microsoft.com/windows/win32/api/certenroll/ne-certenroll-certenroll_propertyid`
and `learn.microsoft.com/security/trusted-root/deprecation`, read on 2026-12-25.
