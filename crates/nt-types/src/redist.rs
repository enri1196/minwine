//! The Microsoft redistributables minwine's own DLLs stand for, and the
//! version they report (D855).

/// The Visual C++ v14 runtime minwine's `msvcp140.dll`, `vcruntime140.dll`
/// and `vcruntime140_1.dll` report: major, minor, build, revision. It is the
/// x64 redistributable 14.52.37025.0, the version Microsoft's permalink
/// `https://aka.ms/vc14/vc_redist.x64.exe` served on 2026-12-13
/// (`docs/m11-evidence/vc-redist/observation.txt`). The DLLs' version
/// resources carry it, and the prefix registry's
/// `HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64` key says
/// it is installed.
pub const VC_RUNTIME: [u16; 4] = [14, 52, 37025, 0];
