# D858. M11: wtsapi32 and uiautomationcore as guest DLLs, and the Media Foundation DLLs absent, for Hogwarts Legacy (amends D852)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D945, D1442, D1506
- **Superseded by:** —

**Decision.** `wtsapi32.dll` and `uiautomationcore.dll` are small minwine
guest DLLs that export the functions Hogwarts Legacy's main exe
(`Phoenix/Binaries/Win64/HogwartsLegacy.exe`) imports, answering as
Windows answers a session that never changes and a desktop with no UI
Automation client. `mfplat.dll`, `mf.dll` and `mfreadwrite.dll` become
absent DLLs (D735). The user decided all three points on 2026-12-13. With
D852's DLLs, every DLL the main exe imports from System32 is then present.

## Why

After D852 and D855 the bootstrap starts the main exe, which the loader
refused: "wtsapi32.dll not found" (run r6-vcrt,
`target/game-analysis/hogwarts/runs/r6-vcrt`). Its import table
(`target/game-analysis/hogwarts/system-missing.txt`) names five DLLs
minwine did not have. The others are in System32 already, as guest DLLs
or absent DLLs (normaliz, opengl32, wldap32, x3daudio1_7, xapofx1_5), or
are API sets that resolve to ucrtbase. The DLLs it imports from its own
folder (the Steam, EOS, Ansel, Aftermath, XeSS and XeLL libraries,
`xaudio2_9redist`, `libvorbisfile`) are the game's.

- **wtsapi32** (2 imports): `WTSRegisterSessionNotification`,
  `WTSUnRegisterSessionNotification`.
- **uiautomationcore** (5 imports): `UiaClientsAreListening`,
  `UiaHostProviderFromHwnd`, `UiaRaiseAutomationEvent`,
  `UiaRaiseAutomationPropertyChangedEvent`, `UiaReturnRawElementProvider`.
- **mfplat** (13), **mf** (8), **mfreadwrite** (1): Media Foundation.

## wtsapi32.dll

Base `0x3FF8_4000_0000`. It imports only user32 (`IsWindow`).

- A window registers with `NOTIFY_FOR_THIS_SESSION` (0) or
  `NOTIFY_FOR_ALL_SESSIONS` (1) and gets TRUE. The last error is left
  alone.
- Unregistering a window gets TRUE.
- A minwine process runs in one session that never changes. No other
  session exists, nobody logs on or off, locks or unlocks it, and no
  console or remote connection comes or goes. So no
  `WM_WTSSESSION_CHANGE` is ever due, and none is ever sent.
- No registration is kept, because nothing would read it. Unregistering
  a window that never registered is therefore TRUE as well. What Windows
  answers there is not observed.

**Is this a stub?** No. It is the answer Windows gives a session in
which nothing happens, not a fake success that hides missing work.
`api/status.txt` still records both functions as `partial`, with this
reason, because the error code below is inferred and no native run has
checked them.

**Arguments.** Learn ("WTSRegisterSessionNotification",
"WTSUnRegisterSessionNotification") documents FALSE and GetLastError on
failure, and the two flag values. It names no error code. minwine answers
FALSE with `ERROR_INVALID_PARAMETER` in three cases (inferred, the user's
call):

- a NULL `hWnd`;
- an `hWnd` that is not a window (a destroyed window's handle);
- flags other than 0 and 1.

All three give the same answer, so the order of the checks cannot be
seen. Learn's remark that a second registration of a window ignores
`dwFlags` is met trivially: both calls return TRUE.
`RPC_S_INVALID_BINDING` (Learn: before Remote Desktop Services start)
never applies.

## uiautomationcore.dll

Base `0x3FF8_4100_0000`. It imports only user32 (`IsWindow`). It logs
through minwine's log (D66), a gate call. Each answer is Windows' with no
UI Automation client, such as a screen reader, running. minwine has no
client and no UI Automation core.

- **`UiaClientsAreListening`** returns FALSE. Learn: "TRUE if a client
  has subscribed to events; otherwise FALSE."
- **`UiaRaiseAutomationEvent`** and
  **`UiaRaiseAutomationPropertyChangedEvent`** return S_OK and raise
  nothing.
  - Learn: UI Automation takes a reference on the provider and drops it
    when the event handlers finish. With no handler the count is
    unchanged, so the provider is not touched at all.
  - The two VARIANTs arrive as pointers to the caller's copies (Win64)
    and are not read.
  - A NULL provider gets E_INVALIDARG (inferred).
- **`UiaReturnRawElementProvider`** returns 0.
  - Learn documents 0 for `(hwnd, 0, 0, NULL)`, the call a window makes
    when it is destroyed. A NULL provider in any other call has nothing
    to return either.
  - **Limit.** For a provider, Windows returns "the key for the client
    process to connect" (Learn). With no client, minwine returns 0. A
    window procedure that returns that from `WM_GETOBJECT` reports the
    message as not handled. This is logged once.
  - minwine sends no `WM_GETOBJECT`, so in practice only a program that
    calls this function on its own reaches this case.
- **`UiaHostProviderFromHwnd`** gets E_INVALIDARG for a NULL
  `ppProvider`, a NULL `hwnd` or one that is not a window (inferred).
  - **Limit.** For a window, Windows makes a host provider object, a
    COM object. minwine has none and answers E_NOTIMPL. The user allowed
    a documented failure here: Learn's failure is "an HRESULT error
    code". This is logged once.
  - `*ppProvider` is NULL on every failure (COM's convention).
  - Learn says the object is only for answering
    `IRawElementProviderSimple::get_HostRawElementProvider`, which only
    a UI Automation client calls. With none running, a program never
    reaches it.
  - Recorded as `stub` (fails closed).

## The absent DLLs

`docs/absent-dlls.txt` gains `mf.dll`, `mfplat.dll` and `mfreadwrite.dll`.

- A static import of any of them binds to D735's fail-closed thunk, so the
  exe loads.
- A call to one logs `dll!Function` and ends the process with
  STATUS_NOT_IMPLEMENTED. This shows whether, and where, the game needs
  Media Foundation (its movies, as far as the names go:
  `MFCreateSourceResolver`, `MFCreateMediaSession`,
  `MFCreateSampleGrabberSinkActivate`).
- Implementing Media Foundation is separate work. It is not small.

## Bookkeeping

- `api/scope.txt`: `tier later` for all five DLLs; `plan ... M11` for the
  seven implemented functions; `plan * later` for the rest.
- `docs/m9-scope-rules.tsv`: rules `wtsapi32-m11`, `uiautomationcore-m11`,
  `absent-mf`, `absent-mfplat` and `absent-mfreadwrite` (D735's
  `absent-<name>` form). They come before the catch-all and the
  any-DLL rules.
- **Amends D852.** D852 said the main exe "can load" once its three absent
  DLLs were added. Run r6 showed five more DLLs missing. This decision
  completes that list.

## Tests

`tests/guest-progs/m11_hogwarts_dlls.c` imports all five DLLs
statically, as the game does. Case `m11_hogwarts_dlls` is self-checking
(`oracle = no`, D49), because:

- Wine differs from Learn's contract: the program run under wine-11.23 here
  got TRUE from `WTSRegisterSessionNotification` for every window and flag
  value, FALSE from `WTSUnRegisterSessionNotification`, TRUE from
  `UiaClientsAreListening`, and Wine's `UiaRaiseAutomationEvent` called the
  provider's methods;
- the case checks minwine's two limits, which differ from Windows;
- no native run has been made.

The case's lines `uia-host-window-limit` and `uia-return-root-limit` name
those limits, so they are not taken for Windows' answers.

## Rules out

- Sending `WM_WTSSESSION_CHANGE`, or inventing session events.
- COM objects for UI Automation (host providers, a client side) before a
  program that runs under minwine needs them.
- Success stubs for Media Foundation: a call to an absent DLL ends the
  process visibly.
