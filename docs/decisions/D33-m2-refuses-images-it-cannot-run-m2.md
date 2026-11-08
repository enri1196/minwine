# D33. M2 refuses images it cannot run (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** D46
- **Superseded by:** —

M2 maps only the executable. No DLL loads before ntdll (M3) and kernel32 (M4). The loader therefore refuses these images before mapping anything, each with an explicit `LoadError`:
- an image with static imports (`ImportsUnsupported`, naming the first DLL);
- a DLL;
- a managed (.NET) image (plan §1);
- an image with static TLS (D29).

A refusal makes `minwine` exit with 1 and print "minwine: <exe>: <reason>".
