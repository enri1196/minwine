# D513. M9 Task 33: the waveOut device half, from native run r4 (amends D500, D501, D510)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's waveOut now has devices: the active render
endpoints of minwine's `mmdevapi.dll`, in its enumeration order, and
`WAVE_MAPPER` as a client that follows the default. Every answer that does
not depend on a playing stream (the device count, capabilities, the format
matrix, the open flags and callback targets, `waveOutMessage`, volume,
pitch, rate and `waveOutGetID`) is taken from native run r4 of
`m9_winmm_probe`, the first run with a wave device, and the COM layering
and the winmm worker thread are fixed as below. D514 records the stream
half (headers, the queue, callbacks, position) and D515 the fixture. This
is Task 33's slice 4, taken by the agent within the task's instructions,
D500 (waveOut over mmdevapi), D501 (formats as Windows accepts them) and
D504; the main session asked on 2026-11-28 for r4's answers to replace
the "to check" choices wherever r4 settles them.

**The evidence.** Run r4, 46186161982, Windows Server 2025 10.0.26100 with
VB-CABLE Driver Pack 46 (D511): two active render endpoints ("CABLE In 16
Ch" and "Speakers") and one capture endpoint;
`docs/m9-evidence/task33-winmm-probe-r4-windows/m9_winmm_probe-stdout.txt`,
1249 lines, no family skipped (cited as "r4 `<name>`"), and the native
output of `m9_winmm` and `m9_winmm_nodevice` in
`docs/m9-evidence/task33-winmm-r4-windows/` (both exit 0). Microsoft Learn
pages re-read on 2026-11-28 (mmeapi.h unless named): waveOutGetNumDevs,
waveOutOpen, WAVEFORMATEX, waveOutGetVolume, waveOutSetVolume,
waveOutGetPitch, waveOutSetPitch, waveOutGetPlaybackRate,
waveOutSetPlaybackRate, waveOutMessage, waveOutGetID (updated 2024-02-22),
waveOutGetDevCapsW/A (2025-10-31), WAVEOUTCAPSW (2024-11-20), MM_WOM_OPEN,
MM_WOM_DONE, MM_WOM_CLOSE (2020-12-11), waveOutProc (archived dd743869,
2021-12-02), "Device Roles for Legacy Windows Multimedia Applications"
(2025-03-11) and "Accessing the Preferred Device ID" (drivers,
2025-03-25). "Stream Routing Implementation for Legacy Audio APIs" could
not be fetched (404).

**1. Devices (amends D500 item 3).** `waveOutGetNumDevs` is the number of
active render endpoints, and device `i` is the endpoint at index `i` of
`IMMDeviceEnumerator::EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)`
(r4 `wave-numdevs 2`, `com-render-endpoints 2`,
`msg-function-instance-dev-<i> ... endpoint-index=<i>`). On the runner the
default was index 0 (`com-default-index-* 0`), so whether device 0 is
always the default is not shown; minwine keeps the enumeration order. The
list is read again from mmdevapi for every call that names a device ID
(count, capabilities, open, message, volume by ID), instead of D500 item
3's notification client: the answer is always current and no
IMMNotificationClient of winmm's exists. An open handle keeps its endpoint.

**2. The worker thread (amends D500 item 1).** One winmm worker thread per
process, started by the first call that needs a device, initialised with
`COINIT_MULTITHREADED`, makes every COM call (enumeration, activation,
IAudioClient, IAudioRenderClient, ISimpleAudioVolume,
IChannelAudioVolume). A program thread hands it a command and waits; a
call made on the worker itself (from a callback) runs inline. One
auto-reset event wakes it: every client's event (`SetEventHandle`) and
every command. It runs at `THREAD_PRIORITY_HIGHEST` (to check: r4 shows
only the callers' priority, `cb-function-priority 0`) and pins the DLL.
combase and mmdevapi are loaded by the worker at the first device call;
user32 at the first `CALLBACK_WINDOW` or `CALLBACK_THREAD` open. Windows
loads combase, mmdevapi, audioses, user32 and others at the first
`waveOutGetNumDevs` (r4 `loaded-after-numdevs-*`); minwine loads user32
later, a recorded difference with no effect a program can rely on.

**3. Capabilities.** Size 0 answers 0 and copies nothing, then NULL is
`MMSYSERR_INVALPARAM` (r4 `caps-w-size-0 0`, `caps-w-null 11`), then the
ID; any size copies `min(size, sizeof)` bytes (`caps-w-size-4 0`,
`-83 0`, `-132 0`); a handle names its device (`caps-handle-mapper 0`).
WAVEOUTCAPSW and A (the A form the same characters, r4 `caps-a-* same-as-w`;
a character above 0x7F becomes `?`, to check):
- `WAVE_MAPPER`: `wMid` 1, `wPid` 2, `vDriverVersion` 0x500, name
  "Microsoft Sound Mapper" (r4 `caps-w-mapper ... namelen=22`),
  `dwFormats` 0xFFFFF, `wChannels` 2, `wReserved1` 0, `dwSupport` 0xE
  (`WAVECAPS_PLAYBACKRATE | VOLUME | LRVOLUME`); `MMSYSERR_BADDEVICEID`
  with no device (D510).
- device `i`: `wMid` 1, `wPid` 100, `vDriverVersion` 0xA00, the endpoint's
  friendly name cut to 31 characters (`namelen=31`), `dwFormats` 0xFFFFF,
  `wChannels` 2 (also for the 16-channel endpoint), `dwSupport` 0x2E
  (with `WAVECAPS_SAMPLEACCURATE`).

**4. Formats (amends D501 items 1 to 4; the matrix is settled).** r4's
`fmt-*` lines give the same answers with and without `WAVE_FORMAT_QUERY`
and `WAVE_FORMAT_DIRECT` for PCM and float:
- `WAVE_FORMAT_PCM` and `WAVE_FORMAT_IEEE_FLOAT` (a plain WAVEFORMATEX,
  `cbSize` ignored for PCM, read as 16 bytes so that a PCMWAVEFORMAT is
  never read past its end): 1 or 2 channels, any non-zero rate (100, 999
  and 768,000 accepted), bits a non-zero multiple of 8 (8 to 64; 0 and 12
  refused), `nBlockAlign` equal to channels × bits / 8 (`align3`, `align8`
  refused), `nAvgBytesPerSec` not checked (`avg-plus1 0`); otherwise
  `WAVERR_BADFORMAT`. 3 or more channels are `WAVERR_BADFORMAT`, except a
  real open (no `WAVE_FORMAT_QUERY`) of a numbered device, which answers
  `MMSYSERR_INVALPARAM` (`fmt-open-dev0-pcm16-9-48000 11 null`).
- `WAVE_FORMAT_EXTENSIBLE`: `cbSize` below 22 is `MMSYSERR_INVALPARAM` on a
  numbered device and `WAVERR_BADFORMAT` on the mapper (`ext-pcm16-2-cb0`);
  a subformat other than PCM or float `WAVERR_BADFORMAT`; masks are not
  checked (`mask0`, `mask3bits` 0), nor the valid bits (`valid32` 0); 6
  and 8 channels accepted.
- Any other tag: `WAVERR_BADFORMAT` on a numbered device. The mapper (and a
  numbered device with `WAVE_MAPPED`) opens ADPCM, IMA ADPCM, GSM 6.10 and
  MP3 through ACM (`fmt-mapper-query-adpcm 0`, `fmt-open-dev0-mapped-adpcm
  0`) and refuses them with `WAVE_FORMAT_DIRECT`; minwine has no ACM and
  refuses every compressed tag with `WAVERR_BADFORMAT`, logged once
  (`restriction winmm-acm absent`), D501 item 3's recorded difference.
- What Windows accepts and operation 114 cannot carry (D468: PCM 8, 16, 24,
  32 with 24 or 32 valid bits, float 32, 1 to 8 channels, 1,000 to 384,000
  Hz) is `WAVERR_BADFORMAT` with a logged restriction (`restriction
  winmm-format absent`): rates below 1,000 or above 384,000, PCM 64, float
  16 and 64, valid bits other than the container's (24 in 32 excepted),
  more than 8 channels (D501 item 2's recorded differences).
An accepted format is opened with `AUTOCONVERTPCM` and
`SRC_DEFAULT_QUALITY` at its own rate and channels (D501 item 1), from
winmm's own copy of it.

**5. Open (amends D510 item 3).** In this order: a NULL format, or a NULL
`phwo` without `WAVE_FORMAT_QUERY`, `MMSYSERR_INVALPARAM`; the ID
(`MMSYSERR_BADDEVICEID`); `WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE` with
an ID other than `WAVE_MAPPER` `MMSYSERR_INVALFLAG`
(`fmt-dev0-query-comm-pcm16-2-44100 10`); a `CALLBACK_WINDOW` value that is
not a window `MMSYSERR_INVALPARAM` with `*phwo` untouched
(`cb-bad-window-bogus 11 untouched`); the format (item 4). Every other
failure writes NULL to a non-NULL `phwo` (`wave-open-numdevs 2 null`).
Nothing else is refused: unknown flag bits and callback types 4, 6 and 7
open as `CALLBACK_NULL` (`wave-open-flag-0x60000 0`, `-0x70000 0`,
`-0x80000000 0`, `-0x8000 0`), and NULL functions, NULL or bogus events,
a NULL window, thread ID 0 or a bogus one, a pointer with
`CALLBACK_NULL` and `WAVE_ALLOWSYNC` are accepted (`cb-bad-*-* 0 set`);
deliveries to them do nothing or fail silently. `WAVE_MAPPER`,
`WAVE_MAPPED` with a numbered device and
`WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE` with the mapper are following
clients through ActivateAudioInterfaceAsync on `DEVINTERFACE_AUDIO_RENDER`
(D500 item 2; minwine has one default for every role, D480; whether
Windows' mapper stream follows a default change is still **to check**);
a numbered device is a fixed client through `IMMDevice::Activate` (D497).
`WAVE_FORMAT_QUERY` checks the ID, the flags and the format and opens
nothing.

**6. `waveOutMessage`.** A stream handle answers `MMSYSERR_NOTSUPPORTED`
to every message, the value untouched (r4 `msg-handle-* 8 zero`; the page:
a device ID cast to a handle). An ID past the count (and a bogus value)
`MMSYSERR_BADDEVICEID` (D510). A device or the mapper:
- `DRV_QUERYFUNCTIONINSTANCEIDSIZE` (0x812) writes the size in bytes with
  the NUL; `DRV_QUERYFUNCTIONINSTANCEID` (0x811) copies the endpoint ID
  string (r4 `msg-function-instance-size-dev-0 0 112`, `len=55
  endpoint-index=0`); the mapper's is empty (size 2, `len=0`).
- `DRV_QUERYDEVICEINTERFACESIZE` (0x80D) and `DRV_QUERYDEVICEINTERFACE`
  (0x80C): Windows gives the kernel-streaming filter's interface path (r4
  `msg-device-interface-dev-0 ... prefix=\\?\root`), which minwine does not
  have; minwine gives the endpoint's SWD device-interface path (D493), a
  recorded difference; the mapper's is empty.
- `DRV_QUERYMAPPABLE` (0x805) 0 (`msg-mappable-* 0`).
- `DRVM_MAPPER_PREFERRED_GET` (0x2015) and `DRVM_MAPPER_CONSOLEVOICECOM_GET`
  (0x2017) on the mapper write the default's device index (or -1 with no
  default) and flags 0 (`msg-preferred-get-mapper 0 dev=0 flags=0x0`); on a
  numbered device `MMSYSERR_INVALPARAM` (`msg-preferred-get-dev0 11`).
- Any other message `MMSYSERR_NOTSUPPORTED` (`msg-unknown-* 8`,
  `msg-reserved-99-dev0 8`, `msg-user-dev0 8`).
A NULL output pointer, or a buffer smaller than the string, is
`MMSYSERR_INVALPARAM` (not observed, to check).

**7. Volume (amends D500 item 5).** Windows maps the two words onto the
stream's session: the larger word over 0xFFFF is the session's master
volume (ISimpleAudioVolume) and each channel's word over the larger is its
channel volume (IChannelAudioVolume); `waveOutGetVolume` gives
`floor(master × channel × 0xFFFF)` per word (r4 `vol-after-set-h
wave=0,0x4000c000 master=750 ... ch0=1000 ch1=333`, `vol-after-session-master
wave=0,0x3fff3fff master=250`, `vol-after-session-channel
wave=0,0x3fff1fff`). A second handle on the endpoint sees the same value
(`vol-second-handle`), and a device ID or `WAVE_MAPPER` sets the same
session (`vol-after-set-id0`, `vol-after-set-mapper`): with equal words
the channels go back to 1.0. Both words 0: master 0, channels 1.0 (to
check). A mono session takes the low word, and its get repeats it in the
high word (to check). minwine sets and reads the session of the stream
through `ISimpleAudioVolume` and `IChannelAudioVolume::SetAllVolumes`
(channels 0 and 1; others unchanged); by device ID (or the mapper) it
applies the value to every open stream of that device (the mapper: the
following streams) and keeps it for the device, which a get by ID answers
when no stream of the device is open (r4 `wave-getvolume-id-0 0
0xffffffff` before any set), and which a new stream of the device takes at
open when it is not full volume. A NULL pointer is `MMSYSERR_INVALPARAM`
(`vol-get-null 11`). The endpoint volume is never changed.

**8. Pitch, rate, `waveOutGetID`.** Pitch: `MMSYSERR_NOTSUPPORTED` for get
and set, the value untouched (r4 `pitch-get 8 0xcccccccc`, `pitch-set-* 8`;
`WAVECAPS_PITCH` clear). Rate: get answers 0x10000, and set answers 0 for
any value (`rate-get 0 0x10000`, `rate-set-8000 0`, `-20000 0`; Windows
sets `WAVECAPS_PLAYBACKRATE`). minwine plays at 1.0 whatever is set: a
value other than 0x10000 is kept for the get and logged once (`restriction
winmm-playback-rate absent`); whether Windows changes the speed is **to
check**. `waveOutGetID`: NULL `MMSYSERR_INVALPARAM` (`getid-null 11`), the
mapper's handle `WAVE_MAPPER` (`getid-mapper-handle 0 -1`), a device's its
index (`getid-dev0-handle 0 0`).

**9. Device loss.** D500 item 6 stands for fixed clients
(`AUDCLNT_E_DEVICE_INVALIDATED`: every queued header returned done as a
reset returns them, then `MMSYSERR_NODRIVER` for the stream calls except
close and the header preparation); no run removed a device, **to check**.

**Still to check:** the default's place in the device order; following on
`WAVE_MAPPER`; the worker's priority; the device-interface path; the
message pointer checks; the mono and zero volumes; the playback rate's
effect; device loss.

**Rules out.**
- A device count, capability or format answer other than r4's without a
  recorded difference.
- An IMMNotificationClient in winmm, or a cached device list a program can
  see go stale.
- Changing the endpoint volume, or a per-handle volume WASAPI's session
  interfaces cannot see.
