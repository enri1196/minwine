# D1006. mfplat's rules from native runs; DXGI surface buffers and IMFAudioMediaType (amends D1002)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1267
- **Superseded by:** —

**Decision.** mfplat follows what native runs 50536350875 and 50537807182 of
`m11_mfplat_probe` (Windows 26100, `docs/m11-evidence/mfplat/`) show,
replacing D1002's inferred rules:

1. MFStartup accepts every version whose high word is at most 2 (0, 0x10000,
   0x20071, 0x20170 succeed; 0x30070 and 0xFFFFFFFF are
   MF_E_BAD_STARTUP_VERSION). The cut at the high word is inferred from
   those points. Flags are not checked; MFShutdown is S_OK without a
   matching MFStartup.
2. MFllMulDiv: the magnitude of `a*b + d` (128 bits) over `|c|`,
   truncated, taken as 64 bits and negated when the signs differ, so
   quotients from 2^63 to 2^64-1 wrap; a quotient of 2^64 or more is
   `i64::MIN` (one observation); `c = 0` gives `i64::MAX`, or `i64::MIN` for
   a negative `a*b + d`. All 28 observed cases are `mfcore`'s test.
3. MFGetStrideForBitmapInfoHeader: D3DFORMATs are bottom-up (negative), RGB
   and packed 4:2:2 rows are padded to 4 bytes, planar and P010 rows are not,
   arithmetic wraps in 32 bits; width 0, unknown formats (including Y800,
   H264 and WMV2) and rows past 32 bits are MF_E_INVALIDMEDIATYPE with 0
   stored. The 8-bit planar formats and MJPG also refuse width 2^30:
   modelled as "four rows overflow 32 bits" (inferred; only widths up to
   1920 and 2^30 were observed). Formats no run covered are refused.
4. MFInvokeCallback runs Invoke on another thread, after returning; before
   MFStartup it is MF_E_SHUTDOWN (0xC00D3E85), even for NULL; it does not
   set the result's hEvent. MFASYNCRESULT now has the SDK layout
   (`hrStatusResult`, `dwBytesTransferred` before `hEvent`); D1002's had
   `hEvent` 8 bytes early.
5. IMFMediaType::IsCompressedFormat is TRUE unless
   MF_MT_ALL_SAMPLES_INDEPENDENT is nonzero; MF_MT_COMPRESSED plays no part.

Windows ends the probe with an access violation at
`IsCompressedFormat(NULL)` (run 50537807182) and at MFInvokeCallback on a
result without a callback (run 50536350875); minwine answers E_POINTER and
runs nothing. IsEqual, Compare and the device manager's handles were not
reached by either run: they stay D1002's inferred rules. The conformance
case `m11_mfplat` checks the 394 observed lines.

Also, for NieR Replicant's attract movie:
- a media type answers QueryInterface for IMFAudioMediaType and its
  GetAudioFormat builds a WAVEFORMATEX (extensible above two channels) from
  the type's attributes, kept in the type (the game asks for it on the
  audio stream's type; inferred: not probed on Windows);
- `MFCreateDXGISurfaceBuffer` (ID3D11Texture2D only) makes an
  IMFMediaBuffer with IMFDXGIBuffer (GetResource, GetSubresourceIndex). Its
  Lock (a CPU map) is E_NOTIMPL, logged; SetUnknown keeps nothing.
- with MF_SOURCE_READER_D3D_MANAGER, mfreadwrite's video samples are such
  buffers over a new shader-readable texture on the manager's device,
  created with the frame as initial data (NV12, YUY2, B8G8R8X8, B8G8R8A8);
  I420 stays in system memory. The game reads samples only through
  IMFDXGIBuffer::GetResource.

The native runs were the three this task was allowed; the first
(50535395997) failed to build and reached no Windows machine.
