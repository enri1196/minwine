# D737. M9 Task 46: msimg32, sensapi, InternetCrackUrl, GetUserProfileDirectoryW and ProcessPrng

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D835, D1420, D1442
- **Superseded by:** —

**Decision.** Five small DLLs become guest DLLs. Each exports only the
functions listed here. Every other export of these DLLs is absent, so it
gets a fail-closed thunk for a static import and NULL from
`GetProcAddress` (D54, D735).

| DLL | exports | base |
|---|---|---|
| msimg32.dll | `AlphaBlend`, `TransparentBlt`, `GradientFill` (forwarders) | `0x3FF8_1E00_0000` |
| sensapi.dll | `IsNetworkAlive`, `IsDestinationReachableA`, `IsDestinationReachableW` | `0x3FF8_1F00_0000` |
| wininet.dll | `InternetCrackUrlA`, `InternetCrackUrlW` | `0x3FF8_2000_0000` |
| userenv.dll | `GetUserProfileDirectoryW` | `0x3FF8_2100_0000` |
| bcryptprimitives.dll | `ProcessPrng` (D736) | `0x3FF8_2200_0000` |

gdi32 gains `GdiTransparentBlt` and `GdiGradientFill`. Decided by the user
on 2026-12-07 (Task 46 step 1): implement these now, tested, with Windows
semantics, and label what native runs have not shown. Who imports them:
Notepad++ (`AlphaBlend`, `IsNetworkAlive`, `IsDestinationReachableW`,
`InternetCrackUrlW`), SumatraPDF (`AlphaBlend` and wininet by delay
load), fd, bat and rg (`GetUserProfileDirectoryW`, `ProcessPrng`).

Sources. "doc" means a Microsoft Learn page (retrieved 2026-12-07: the
pages of each function, `URL_COMPONENTSW`, `QOCINFO`, `TRIVERTEX`,
`GRADIENT_RECT`, `GRADIENT_TRIANGLE`, `INTERNET_SCHEME`). "inferred" means
a reading of how Windows is built or behaves that no native run has
shown, kept as minwine's choice until a run checks it. No Wine or ReactOS
code was read. No native run was made (none is authorised for this step).

### msimg32 and gdi32

- `AlphaBlend = gdi32.GdiAlphaBlend`, `TransparentBlt =
  gdi32.GdiTransparentBlt`, `GradientFill = gdi32.GdiGradientFill`, as
  export forwarders. gdi32 exports these three `Gdi*` names on Windows
  (mingw-w64's gdi32 import library). That msimg32's functions do no more
  than call them is inferred. `DllInitialize` and `vSetDdrawflag` are not
  exported.
- `GdiTransparentBlt(hdcDest, x, y, w, h, hdcSrc, xs, ys, ws, hs, crTransparent)`:
  both rectangles are logical and mapped by their own DC (doc). A
  different size stretches with COLORONCOLOR (doc: BLACKONWHITE and
  WHITEONBLACK become COLORONCOLOR, and minwine uses COLORONCOLOR for
  every mode, inferred). A source pixel whose RGB equals `crTransparent`'s
  low 24 bits is not drawn. Other pixels are copied, and a 32-bpp
  destination gets the source's alpha byte with them (doc: "for 32 bpp
  bitmaps, it just copies the alpha value over"). The following fail with
  `ERROR_INVALID_PARAMETER` (inferred): a negative extent (doc says
  only that nothing is mirrored), a source rectangle outside the source
  bitmap, a bad DC (`ERROR_INVALID_HANDLE`), and the same bitmap
  overlapping itself. These are the rules GdiAlphaBlend already
  has (D438).
- `GdiGradientFill(hdc, pVertex, nVertex, pMesh, nMesh, ulMode)`:
  `GRADIENT_FILL_RECT_H` (0), `GRADIENT_FILL_RECT_V` (1) and
  `GRADIENT_FILL_TRIANGLE` (2) (doc). Any other mode, an index past
  `nVertex`, or a NULL array with a nonzero count fails with
  `ERROR_INVALID_PARAMETER` (inferred). `nMesh` 0 succeeds and draws
  nothing (inferred). Vertices are logical points mapped by the DC (doc).
  Each 16-bit channel is used as its high byte (doc: 0x0000 to 0xff00).
  Alpha is ignored for drawing (doc). A rectangle interpolates linearly
  between its two vertices' colours, from the left edge to the right edge
  (H) or from top to bottom (V), and covers the pixels from its smaller
  to its larger corner, exclusive of the larger. A triangle interpolates
  barycentrically and covers the pixel centres inside it, with the edges
  shared fairly between neighbours (doc: "not required to be
  pixel-perfect"). Each colour channel is rounded to nearest (inferred).
  Below 24 bpp minwine writes the nearest colour and does not dither
  (doc: Windows dithers in 16, 8, 4 and 1 bpp; recorded as `limit
  gradient-dither` in `api/status.txt`). Both go to the DC's clip.
- They are new gdi_dc selectors `TRANSPARENT` (30) and `GRADIENT` (31) of
  the private window bridge's operation 109. The logic lives in the `gdi`
  crate.

### sensapi

- `IsNetworkAlive(LPDWORD lpdwFlags)`: TRUE with last error 0 and
  `NETWORK_ALIVE_LAN` (1) when the host has a network interface that is up
  and running and is not a loopback. `NETWORK_ALIVE_WAN` (2) is added when
  such an interface is a PPP link ("active RAS connections", doc). It
  returns FALSE with last error 0 when there is none (doc: "no
  connection"). The host answer comes from `/sys/class/net/<if>/flags`
  (`IFF_UP | IFF_RUNNING`, not `IFF_LOOPBACK`) and `type` (512 = PPP),
  read by `crates/sys` (`sys::net`) and judged by `nt_layer::network`. A
  host where `/sys/class/net` cannot be read gives FALSE with
  `ERROR_NOT_SUPPORTED` (50; doc: a nonzero last error means the call
  failed). A NULL `lpdwFlags` gives FALSE with `ERROR_INVALID_PARAMETER`
  (inferred). Windows asks SENS (inferred), and minwine asks the host's
  interfaces. A bridge with no carrier, such as an unused `docker0`, is
  not running and does not count. The call is the private bridge's new
  operation `NETWORK` (116), sensapi's own, which does not make the thread
  a GUI thread.
- `IsDestinationReachableA/W`: FALSE with `ERROR_CALL_NOT_IMPLEMENTED`
  (120), with no network traffic and nothing written to `lpQOCInfo`. The
  doc says: "Windows Vista and later ...: This function is not supported
  and always returns ERROR_CALL_NOT_IMPLEMENTED."

### wininet: InternetCrackUrlA and InternetCrackUrlW

A pure parser in `crates/inet` (host-tested), the same for both forms
(bytes or UTF-16 units). The rest of wininet is absent.

- Arguments: a NULL URL, a NULL structure, or `dwStructSize` other than
  104 (`sizeof(URL_COMPONENTS)` on x64) gives FALSE with
  `ERROR_INVALID_PARAMETER` (inferred). `dwUrlLength` 0 means the URL
  ends at its NUL (doc).
- The scheme is the text before the first `:`, made of letters, digits,
  `+`, `-` and `.`. With no such text, or none followed by `:`, the call
  fails with `ERROR_INTERNET_UNRECOGNIZED_SCHEME` (12006, inferred). The
  name is matched without regard to case against the `INTERNET_SCHEME`
  values (doc): ftp 1, gopher 2, http 3, https 4, file 5, news 6, mailto 7,
  socks 8, javascript 9, vbscript 10, res 11. Any other name is
  `INTERNET_SCHEME_UNKNOWN` (-1) and the call still succeeds (inferred).
- After `scheme:`, a `//` starts an authority that runs to the first `/`,
  `?` or `#`: `[user[:password]@]host[:port]`. The last `@` ends the user
  information (inferred). The port is decimal digits. One that is not, or
  is above 65535, fails with `ERROR_INTERNET_INVALID_URL` (12005,
  inferred). With no port, `nPort` is the scheme's default (ftp 21, gopher
  70, http 80, https 443, otherwise 0; inferred). Without `//` there is no
  host, user, password or port.
- The URL path runs from the end of the authority to the first `?` or
  `#`. The extra information is the rest, including its `?` or `#`
  (doc: "for example, ?something or #something").
- Each of the six string components follows the documented pointer and
  length rules. NULL with length 0: not returned. NULL with a nonzero
  length: the pointer is set into the URL at the component and the length
  to its length. An absent component gets a pointer to where it would be,
  with length 0 (inferred). A buffer with a nonzero length: the component
  is copied with a NUL, and the length becomes the copied length without
  the NUL. A buffer too small for the component and its NUL fails with
  `ERROR_INSUFFICIENT_BUFFER` (122) and sets the length to the size
  needed, NUL included (inferred). A buffer with length 0 is not returned
  (inferred; Learn leaves it out). `nScheme` and `nPort` are always
  written.
- `ICU_DECODE` (0x10000000) and `ICU_ESCAPE` (0x80000000) decode `%xx`
  sequences in components copied into buffers (doc). Components returned
  as pointers into the URL are never decoded (doc: the flags apply "only
  if the user provides buffers"). A `%` not followed by two hex digits
  stays as it is. In the W form a decoded byte becomes the UTF-16 unit of
  the same value (inferred: Windows may decode UTF-8).
- A `file://` URL follows the same rules: no drive-letter or UNC rewriting
  (inferred, not observed).

### userenv: GetUserProfileDirectoryW

- `hToken` may be a token handle with `TOKEN_QUERY` (D543's read-only
  tokens) or one of the current-token pseudo-handles -4, -5 and -6
  (`GetCurrentProcessToken`, `GetCurrentThreadToken`,
  `GetCurrentThreadEffectiveToken`; the Rust standard library passes -4).
  A real handle is checked by asking for its integrity level, so a bad
  handle, a handle that is not a token, or one without `TOKEN_QUERY`
  fails with the error of that status (`ERROR_INVALID_HANDLE` or
  `ERROR_ACCESS_DENIED`). NULL gives `ERROR_INVALID_HANDLE` (inferred). A
  NULL `lpcchSize` gives `ERROR_INVALID_PARAMETER` (inferred).
- Every token of a prefix is the prefix user's (D543). The profile is
  therefore `ProfileList\<SID>\ProfileImagePath` (HKLM), expanded, for
  the SID that the current user's hive is mounted under, as shell32 finds
  it (D326). Windows looks up the token's own SID (inferred).
- A NULL buffer, or a size smaller than the path and its NUL, fails with
  `ERROR_INSUFFICIENT_BUFFER` and sets `*lpcchSize` to the size needed, NUL
  included (doc). On success the path is copied and `*lpcchSize` is set to
  the units written, NUL included (doc).

### bcryptprimitives: ProcessPrng

- `BOOL ProcessPrng(PBYTE pbData, SIZE_T cbData)` always returns TRUE
  (doc). Its bytes come from `\Device\CNG` through `IOCTL_KSEC_RNG`
  requests of at most 64 MiB each, on a handle opened once per process.
  This is BCryptGenRandom's path (D571). Windows keeps a per-process
  generator seeded from the kernel (inferred). minwine buffers and
  generates nothing in user mode, as D571 decided for bcrypt. `cbData` 0
  returns TRUE without touching the buffer. An unwritable buffer raises
  `STATUS_ACCESS_VIOLATION`, as Windows faults (inferred). Any other
  device failure ends the process with `STATUS_STACK_BUFFER_OVERRUN`
  (0xC0000409, the status a `__fastfail` ends a process with): a call
  that may not fail and gets no bytes must not return TRUE (inferred).

### What this rules out

Success stubs for the absent exports of these DLLs. Network traffic from
sensapi. A crypto generator in bcryptprimitives. Other wininet functions
in this step: each needs its own decision when a run reaches it.
