# D154. Documented OS-mode math twins with explicit CRT state (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Microsoft's global-state documentation explicitly
establishes that OS-mode twins have the ordinary function's ABI and behavior,
with the only change being which CRT state they access; the osmode import library
substitutes them at link time. This is stronger evidence than an inferred name
prefix. Combine that contract with each established ordinary prototype and the
retained export inventory; never infer a private prototype that remains unknown.

Use the existing integer math cores, packing, Windows public policies and
handler boundary. Select app/OS error ownership explicitly at the adapter,
without temporarily swapping thread-global modes or error values. Keep separate
per-thread errno/doserrno slots and invalid-parameter handlers. This prevents
nested calls or SEH unwinding from leaving an ambient state switch active.
Normal application callbacks keep application state. The OS math-error handler
is initially absent; no unestablished OS-mode setter is invented. Preserve the
ordinary function name supplied to handlers because state ownership is the
only documented difference. Hardware MXCSR/x87 are the calling thread's actual
state and are not duplicated. Exact numeric cores remain zero ULP and
approximate ones remain <=1 ULP against D142 MPFR/MPC.

Correct existing error-capable _o_ aliases that currently share application
errno/math handlers. Supply only reference-listed OS errno and invalid-handler
accessors needed to exercise this ownership contract. Pure classifiers and
representational functions may share their implementation because they neither
read nor write CRT state. Leave unimplemented private primitives and uncertain
exception-helper ABIs absent. Test every new mathematical exposure with the
unchanged >=100,000 tuples/mode plus boundaries, independent app/OS/thread
state isolation, errors, callbacks, bad pointers and unmasked hardware faults.
Keep partial status until full acceptance and exact callback/exception corner
behavior are established. No Task 12 or IMPLEMENTED change.

Primary ABI/state contract: Microsoft's
[Global state in the CRT](https://learn.microsoft.com/en-us/cpp/c-runtime-library/global-state?view=msvc-170),
paired with the ordinary Microsoft math/header prototypes already recorded.
No foreign implementation or algorithm is copied.

D154 primary initialization detail, established during implementation: Microsoft's
original invalid_parameter.cpp explicitly installs a returning default OS
invalid-parameter handler for compatibility, while application mode starts
with null and fails fast. Preserve the actual nonnull default function pointer
through OS handler get/set, local precedence, explicit null replacement and
callback restoration; do not equate the two initial states. Source:
[Microsoft invalid_parameter.cpp](https://raw.githubusercontent.com/huangqinjin/ucrt/master/misc/invalid_parameter.cpp),
original Microsoft copyright, initialization lines46–79. The mirror's separately
rewritten state-isolation and matherr files are not primary evidence. Callback
reentry state remains an explicitly unverified Windows corner.
