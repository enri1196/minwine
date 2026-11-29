# D484. M9 Task 32: the mix format, IsFormatSupported and the formats Initialize accepts (amends D480, D481)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D490, D517
- **Superseded by:** —

**Decision.** Every endpoint's mix format is 32-bit IEEE float at
48000 Hz, as a `WAVEFORMATEXTENSIBLE`, with SDL's channel count for the
endpoint and that count's standard speaker mask. In shared mode a format
is supported exactly (`S_OK`) when it has the mix format's rate, channel
count and speaker positions, in any sample representation operation 114
accepts. Any other well-formed PCM or float format gets `S_FALSE` and a
closest match built from it. With `AUTOCONVERTPCM`, `Initialize` opens
any format D468 and D474 accept. This follows D477 item 5 (the user's
format policy) and Microsoft Learn's pages "IAudioClient::GetMixFormat",
"IAudioClient::IsFormatSupported" and "IAudioClient::Initialize", read
on 2026-11-28. What the pages leave open is marked **to check** with the
`m9_wasapi_probe` line that settles it.

**1. The mix format.**
- *Layout.* A fresh `CoTaskMemAlloc` block of 40 bytes, a
  `WAVEFORMATEXTENSIBLE`: `wFormatTag` `WAVE_FORMAT_EXTENSIBLE`,
  `cbSize` 22, `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT`, 32 bits with 32 valid,
  `nBlockAlign` 4 per channel, `nAvgBytesPerSec` the rate times that.
  GetMixFormat's page: the method "retrieves a format descriptor that is
  in the form of a WAVEFORMATEXTENSIBLE structure", and "The caller is
  responsible for freeing the storage [...] by calling the CoTaskMemFree
  function". On failure `*ppDeviceFormat` is NULL.
- *Float.* IsFormatSupported's remarks: "The audio engine represents
  sample values internally as floating-point numbers".
- *48000 Hz.* SDL's figure cannot be the mix format: it is 44100 Hz
  before a stream opens the device and follows the first stream's format
  afterwards (D473, Task 32's slice 0). GetMixFormat's page says the engine
  "might use a mix format with a sample rate that the device supports" to
  avoid resampling. PipeWire's graph runs at 48000 Hz (D473), so a stream
  in the mix format is converted once at most.
- *Channels.* SDL's device channel count for the endpoint (ENDPOINTS,
  D475 item 5) when it is 1, 2, 4, 6 or 8, the counts whose SDL layout
  D474 item 2 lists in Windows' speaker order; otherwise, and when SDL
  reports none, 2. The mask is `KSAUDIO_SPEAKER_MONO` (0x4),
  `_STEREO` (0x3), `_QUAD` (0x33), `_5POINT1` (0x3F) or
  `_7POINT1_SURROUND` (0x63F).
- An endpoint that is gone or absent answers
  `AUDCLNT_E_DEVICE_INVALIDATED`.
- **To check (r2 `mix`):** Windows' rate, channels, mask and valid bits
  for an endpoint (Scream's), and whether a stereo endpoint ever reports
  another layout.

**2. Reading a format** (`pFormat` of IsFormatSupported, Initialize,
GetBufferSizeLimits, the IAudioClient3 calls). The 18-byte
`WAVEFORMATEX` is read first; with `WAVE_FORMAT_EXTENSIBLE` and
`cbSize` at least 22, the 40-byte `WAVEFORMATEXTENSIBLE`.
- *Malformed* (the pages' "invalid format description"): no channel; a
  rate of 0; for PCM and float, `wBitsPerSample` not a non-zero multiple
  of 8, `nBlockAlign` other than channels times bytes per sample, or
  `nAvgBytesPerSec` other than rate times `nBlockAlign`; an extensible
  format with `cbSize` below 22, valid bits of 0 or above the container,
  or a non-zero mask naming fewer speakers than channels (D474 item 2).
  A mask naming more keeps its lowest speakers, as Microsoft documents for
  `dwChannelMask`.
- *Not PCM or float*: any other tag (ADPCM, for example) or subformat.
  The format is read but no engine format is similar to it.
- A plain `WAVE_FORMAT_PCM` or `WAVE_FORMAT_IEEE_FLOAT` has as many valid
  bits as its container and no mask; operation 114 then takes SDL's order
  (D474 item 2).

**3. Supported exactly.** IsFormatSupported's remarks: the engine "always
supports the mix format" and "might support similar formats that have the
same sample rate and number of channels as the mix format but differ in
the representation of audio sample values". So a format is supported
exactly when:
- its rate and channel count are the mix format's;
- its speakers are the mix format's: no mask (SDL's order, which is the
  mix format's), or a mask whose lowest speakers are the mix mask. A mask
  of 0 (`SPEAKER_DIRECTOUT`, no positions) is not;
- its representation is one operation 114 accepts (D468): unsigned 8-bit,
  16-bit, packed 24-bit, 32-bit with 24 or 32 valid bits, and 32-bit
  float;
- and operation 114's FORMAT accepts it on the endpoint.

**4. IsFormatSupported(ShareMode, pFormat, ppClosestMatch).**
- `pFormat` NULL: `E_POINTER`. `ShareMode` neither shared nor exclusive:
  `E_INVALIDARG`. Shared with `ppClosestMatch` NULL: `E_POINTER`. A
  non-NULL `ppClosestMatch` is set to NULL before anything else.
- *Exclusive mode:* `AUDCLNT_E_UNSUPPORTED_FORMAT` for every format, the
  page's answer when "the device does not support the format", since
  minwine supports no exclusive stream (D483).
- *Shared mode:* item 3's formats are `S_OK` with `*ppClosestMatch` NULL.
  Any other well-formed PCM or float format is `S_FALSE` with a closest
  match. A malformed format, or one that is not PCM or float, is
  `AUDCLNT_E_UNSUPPORTED_FORMAT` with NULL ("does not support the
  caller-specified format or any similar format").
- *The closest match* is a fresh `CoTaskMemAlloc`
  `WAVEFORMATEXTENSIBLE` (the caller frees it with `CoTaskMemFree`, as the
  page says): the mix format's rate, channels and mask, with the asked
  format's representation when operation 114 accepts it and 32-bit float
  otherwise. It differs from the asked format only where it must, and it
  is itself supported exactly. Operation 114 still never names a closest
  format (D469, D477 item 5): the DLL builds it.
- An endpoint that is gone: `AUDCLNT_E_DEVICE_INVALIDATED`.
- **To check (r2 `fs-shared-*`, `fs-shared-closest-*`, `fs-exclusive-*`,
  `fs-bad-*`, `fs-ext-cb0`, `fs-ch0`, `fs-adpcm`,
  `fs-shared-null-closest`, `fs-null-format`, `fs-bad-mode`):** which
  formats Windows supports exactly, its closest match for each (which
  may be a plain `WAVEFORMATEX`, or the mix format itself), and its codes
  for malformed formats.

**5. Initialize's format** (D483 item 4, step 6).
- Malformed: `E_INVALIDARG` (the page: "pFormat points to an invalid
  format description").
- Not PCM or float: `AUDCLNT_E_UNSUPPORTED_FORMAT`.
- Without `AUTOCONVERTPCM`: item 3's formats only, as Windows accepts
  them in shared mode (D477 item 5); any other is
  `AUDCLNT_E_UNSUPPORTED_FORMAT` ("The audio engine (shared mode) [...]
  does not support the specified format"). The page: "the Initialize
  method always accepts the stream format obtained from a GetMixFormat
  call on the same device".
- With `AUTOCONVERTPCM` ("A channel matrixer and a sample rate converter
  are inserted as necessary"), with or without `SRC_DEFAULT_QUALITY`: any
  format OPEN accepts. SDL converts, and its one resampler serves both
  qualities (D477 item 5). OPEN's `STATUS_NOT_SUPPORTED` is
  `AUDCLNT_E_UNSUPPORTED_FORMAT` (D482).
- **To check (r2 `init-plain-*`, `init-autoconvert-*`,
  `init-autoconvert-src-*`, `init-src-only-*`).**

**6. Frames.** The stream's frames are the format's: `GetBufferSize`,
`GetCurrentPadding`, `GetBuffer` and the clock (D486) count frames of
`pFormat`'s `nBlockAlign`, as GetCurrentPadding's page says.

**7. PKEY_AudioEngine_DeviceFormat (amends D480 item 7 and D481).** D480
said the property comes with the mix format and D481 that a format change
then calls `OnPropertyValueChanged`. That property is the *device* format,
the one between the engine and the device, which here is SDL's choice and
changes with the first stream (D473). Both move to slice 5, which decides
what the property reports; until then the store answers `VT_EMPTY` for it
and a format-change record still gives no callback.

**Rules out.**
- SDL's current device format, or a format SDL happened to open, as the
  mix format.
- Accepting a format without `AUTOCONVERTPCM` that item 3 does not
  support.
- A closest match from operation 114.
- An allocation the caller cannot free with `CoTaskMemFree`.
