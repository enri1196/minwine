# D59. The version a program sees (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** D314, D595, D799
- **Superseded by:** —

Answered by the user: follow Windows. `GetVersion`, `GetVersionEx` and `VerifyVersionInfo` report 6.2.9200, as Windows 8.1 and later do for a program without a compatibility manifest; minwine reads no manifests (resources are M6/M8), so every program gets that. `RtlGetVersion`, `RtlGetNtVersionNumbers` and the PEB report the real 10.0.19045. The oracle agrees on both.
