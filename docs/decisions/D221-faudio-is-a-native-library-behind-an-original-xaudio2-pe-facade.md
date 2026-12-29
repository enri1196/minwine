# D221. FAudio is a native library behind an original XAudio2 PE facade

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** —
- **Amended by:** D550, D1601
- **Superseded by:** —

Recorded 2026-11-07 from the user's M9 plan (§4). This amends the earlier
roadmap wording (`docs/plan.md` §3.1, "loaded as the PE DLLs they already are
where possible") for FAudio only.

- FAudio is used unmodified as a host-native C library, pinned with its exact
  revision and licence (zlib). Its C API is not an interchangeable Windows
  XAudio2 PE DLL.
- The guest-facing `xaudio2_9.dll` is an original PE facade written for this
  project. It provides the COM vtables and callback adaptation (Task 34).
- FAudio's upstream README requires SDL 3.2.0 or newer. The compatible SDL
  revision is locked in Task 02.

Rules out: loading FAudio as a drop-in PE XAudio2 implementation.
