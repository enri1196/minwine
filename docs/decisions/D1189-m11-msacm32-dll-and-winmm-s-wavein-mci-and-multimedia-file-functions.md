# D1189. M11: msacm32.dll, and winmm's waveIn, MCI and multimedia file functions

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1329
- **Superseded by:** —

**Decision.** minwine provides a small `msacm32.dll` of its own in both widths:
the eight functions a program needs to convert a sound, over a real converter
between PCM formats, and no other codec. `winmm.dll` gains the 16 `waveIn`
functions, answering as on a machine without a recording device, the 21
multimedia file functions (`mmio*`), working, and `mciSendCommandA` and
`mciSendCommandW`, answering as on a machine without an MCI driver. The 64-bit
`msvcrt.dll` gets the names that only the 32-bit one had. A real msacm32.dll was
chosen over an entry that says it is absent, since `BioShock.exe` imports it
statically.

This amends D1187 (the 64-bit `msvcrt.dll` no longer lacks what Microsoft's
64-bit XAudio2 2.7 imports) and D505 item 1 (the names winmm exports).

## What asks for them

`BioShock.exe` imports from msacm32 `acmFormatSuggest`, `acmStreamOpen`,
`acmStreamSize`, `acmStreamPrepareHeader`, `acmStreamConvert` and
`acmStreamUnprepareHeader`, and from winmm the `waveIn` functions and
`mciSendCommandA`. They belong to the FMOD linked into it: by the strings beside
them, ACM decodes compressed WAVE files, `mciSendCommand` plays CD audio and
`waveIn` records. The game's sounds are 21 `.fsb` banks and no `.wav`, so its own
content should not reach ACM (inferred: its code is encrypted by the store's
protection and was not read).

## msacm32.dll

- PCM to PCM, 8 and 16 bits, one and two channels, any two rates. Two channels
  become one as their **sum**, cut to the range, not their average. Rates are
  converted by linear interpolation. A converter keeps its last frame, so a sound
  cut into buffers has no seams; without `ACM_STREAMCONVERTF_END` the last frame
  may therefore wait for the next buffer. How Windows filters is not documented,
  and its output is some frames different in number.
- Any other format is refused: `ACMERR_NOTPOSSIBLE` from `acmStreamOpen`,
  `MMSYSERR_NODRIVER` from `acmFormatSuggest`. Windows has ADPCM, GSM and MP3
  codecs there; minwine has none, and says so in the log
  (`restriction msacm-codec absent`).
- The other 36 documented exports are listed as missing: the driver and format
  enumerations, the format and filter choosers and the rest.

## winmm.dll

- **waveIn.** `waveInGetNumDevs` is 0 whatever the host has, and nothing opens
  the microphone. The answers are the ones D510 found on Windows for `waveOut`
  without a device; for `waveIn` they are inferred.
- **MCI.** `MCI_OPEN` fails with `MCIERR_DEVICE_NOT_INSTALLED` for a standard
  device type, and with the error whose documentation fits for the rest.
  `MCI_SYSINFO` counts no device, no device ID is valid, and closing all devices
  succeeds. Which code goes with which case is inferred. `mciSendString` and
  `mciGetErrorString` stay missing.
- **mmio.** Files on disk, files in memory, the program's own I/O procedures
  (installed, or given to the open), buffers the program reads and writes itself,
  and RIFF chunks. `SEEK_END` counts back from the end, and `MMIO_GETTEMP`
  answers 0 for success, both as documented. `MMIO_GLOBALPROC` does not reach
  other processes.
- What a failed `mmioDescend` leaves in the `MMCKINFO` (minwine: the last chunk
  looked at), and how a memory file answers where the pages say nothing, are
  inferred. No Windows run has shown the mmio or ACM functions: the rules come
  from Microsoft's pages, and Wine's test program was read for what Windows
  answers in the cases they leave open. Neither its code nor its data is copied.

## msvcrt.dll

Both widths now export the 22 names that Microsoft's `XAudio2_7.dll`,
`X3DAudio1_7.dll` and `XAPOFX1_5.dll` import in either width. Windows' 32-bit
`msvcrt.dll` has no float forms (`sinf` and the like); minwine's has, which no
program can mistake for a failure.

With them Microsoft's 64-bit XAudio2 2.7 registers and plays into the private
null sink, as its 32-bit twin did (`docs/m11-evidence/wow64-sound/observation.txt`,
item 4). One thing stands in an installer's way there: `x3daudio1_7.dll` and
`xapofx1_5.dll` are absent-DLL entries (D852), whose images in minwine's DLL set
come before the prefix's System32 (D1084), so copies that the redistributable
puts into System32 are not found. Copies beside the program are. This entry does
not change that order.

## Rules out

- An `msacm32.dll` that accepts a compressed format and gives silence.
- `waveIn` over the host's microphone, until a program needs it and the user has
  agreed to it.
