# D1640. M11: nine exports that a Direct3D 12 game imports, and vcruntime140 imports kernelbase

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Nine functions that minwine's DLLs lacked are there. Where minwine cannot do
what one is for, it fails with a status that Windows has for the case.

- `combase.dll` `RoGetActivationFactory`: minwine has no Windows Runtime class, so every name is
  `REGDB_E_CLASSNOTREG`, after `CO_E_NOTINITIALIZED` for a thread without an apartment. The name
  goes to the log.
- `combase.dll` `RoOriginateLanguageException`: the message becomes the description of the thread's
  error object, which `GetErrorInfo` gives. There is no `IRestrictedErrorInfo`, and the language's
  own exception is not kept. The layout of an `HSTRING` is that of Microsoft's C++/WinRT headers.
- `mfplat.dll` `MFCreateMFByteStreamOnStream`: an `IMFByteStream` over the program's `IStream`.
  `BeginRead` and `BeginWrite` do the transfer in the call and report it through the callback on
  another thread.
- `dbghelp.dll` `SymFromAddrW`: `SymFromAddr` with the name in UTF-16.
- `winhttp.dll` `WinHttpSetCredentials`: it checks its arguments, then fails with
  `ERROR_NOT_SUPPORTED`, because minwine answers no 401 or 407.
- `vcruntime140.dll` `__vcrt_GetModuleFileNameW`, `__vcrt_LoadLibraryExW`,
  `__vcrt_InitializeCriticalSectionEx`: the system functions of those names. For them
  `vcruntime140.dll` imports `kernelbase.dll`, as well as ntdll and ucrtbase (D164).
- `vcruntime140.dll` `__C_specific_handler_noexcept` (x64): ntdll's `__C_specific_handler`; when no
  filter of the function takes the exception, `terminate` instead of a search in the caller.

**Why.** Crimson Desert's DLLs import them. The loader gives a missing function a thunk that ends
the process when it is called (D54), so each was a place where the game could stop.

**Inferred; no native run.** `__C_specific_handler_noexcept` from its name and from what a
`noexcept` function must do; the capabilities of the byte stream (from the stream's access mode)
and its handling of an `IStream`'s failure; the order of `RoGetActivationFactory`'s checks;
the checks of `WinHttpSetCredentials`.

Cases `m11_loader_gaps` and `m11_wow64_loader_gaps`.
