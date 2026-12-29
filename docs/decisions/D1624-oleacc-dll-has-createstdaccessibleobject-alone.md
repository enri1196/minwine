# D1624. oleacc.dll exists, with CreateStdAccessibleObject alone, which refuses

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine has an `oleacc.dll`, in both widths, that exports
`CreateStdAccessibleObject` and nothing else. The function checks its arguments
(`E_INVALIDARG`) and then answers `E_NOTIMPL` with a NULL object, and the log says
once `limit oleacc-standard-objects`.

Windows Forms calls it for each combo box and handles a refusal, but not a missing
DLL: without one, a window with a combo box does not open. Windows has real
accessible objects for its standard windows. They need an accessibility service
to talk to, which minwine does not have. An object that answers nothing useful
would be a false success, so there is none.

In the same place Windows Forms uses `UiaRaiseAutomationPropertyChangedEvent`:
`uiautomationcore.dll` (D858) is now built for 32-bit programs too.
