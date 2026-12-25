# D1121. 0x0011002C sets a pipe attribute; the GET request is 0x00110028

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1261
- **Superseded by:** —

**Decision.** The pipe attribute requests have the WDK's codes: GET pipe
0x00110028, SET pipe 0x0011002C, GET connection 0x00110030, SET connection
0x00110034, GET handle 0x00110038, SET handle 0x0011003C. `GetNamedPipeAttribute`
and `SetNamedPipeAttribute` send them. The user agreed the scope on
2026-12-24.

**Context.** D347 took 0x0011002C for `FSCTL_PIPE_GET_PIPE_ATTRIBUTE`.
`ntifs.h` has it as the SET request. What the npipe-id runs r1 and r2 show
under `fsctl-pipe-attribute-*` is therefore Windows' answer to a SET: access
denied, and success with nothing for the two connection names. minwine's
answers to that code stay as they were.

**Consequences.**

- GET pipe has not been observed. It knows no name: `STATUS_NOT_FOUND`, as the
  handle attributes (inferred).
- Setting a connection or handle attribute is `STATUS_NOT_SUPPORTED`: minwine
  keeps none, and a success would be a false one. `SetNamedPipeAttribute` is
  partial.
- The two functions have no Learn page. Their prototypes are the SDK's; a SET's
  input, the name with its NUL and then the value, is inferred.
