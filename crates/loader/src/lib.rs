//! The loader. Runs in the guest process (plan §2): compatibility, not
//! security.
//!
//! Milestones (plan §5):
//! - M1: module table; import binding by name and ordinal; forwarders
//!   (named and `#ordinal`); API set resolution from `api/apiset.txt`; TLS
//!   directory parsing. Delay-load imports are left to the image's own
//!   `__delayLoadHelper2`.
//! - M2: PEB/TEB construction, `RTL_USER_PROCESS_PARAMETERS`.
//! - M4: DLL initialisation order, `DllMain`, static TLS, the three PEB LDR
//!   lists, `LoadLibrary`/`GetProcAddress`, fail-closed import thunks and
//!   synthesized modules for `docs/known-dlls.txt`.
//!
//! Image bytes always arrive through broker file requests; the loader never
//! opens host files (plan M5).
