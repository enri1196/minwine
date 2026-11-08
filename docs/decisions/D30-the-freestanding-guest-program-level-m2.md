# D30. The `freestanding` guest-program level (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** —
- **Superseded by:** —

`// level: freestanding` builds with `-nostdlib -e entry -Wl,--subsystem,console` and no libraries. The image has no imports, because M2 loads no DLLs. Such a program reports through its exit code. The M2 programs return a bitmask of failed checks (0 = all pass) or crash on purpose. Plan §3.2 lists the level.
