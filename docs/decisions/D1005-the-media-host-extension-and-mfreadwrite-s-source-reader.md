# D1005. The media host extension and mfreadwrite's source reader (amends D945, D1002)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1660
- **Superseded by:** —

**Decision.** Containers are read and decoded on the host by
`crates/media` (`Media`, MinwineExtension id 2, D837's mechanism) over a
safe `sys::media` (ffmpeg-next, D1007, with a custom read/seek source). The
guest's mfreadwrite `MFCreateSourceReaderFromByteStream` implements
IMFSourceReader over the program's own IMFByteStream: the host asks for
byte ranges (NEED), the guest reads them from the byte stream and feeds
them back (FEED). The ABI is `mfcore::bridge`: CREATE, PROBE, FEED, INFO,
READ, SEEK and CLOSE on blocks of 8 u64, a 10-slot reply, results DONE,
NEED, FAILED and SMALL. Each session decodes on its own host thread. The
CLI's provider chains Steam's extension then this one, and every process
gets id 2; nothing in it is Steam's.

Reader: native types are the compressed stream (one per stream);
SetCurrentMediaType accepts video NV12, YUY2, RGB32, ARGB32, I420/IYUV and
audio PCM16 and float at the stream's own rate and channels; ReadSample is
synchronous or, with MF_SOURCE_READER_ASYNC_CALLBACK, served in order by a
worker thread calling OnReadSample; SetCurrentPosition seeks (VT_I8);
GetPresentationAttribute gives MF_PD_DURATION and the source's
characteristics (can seek, can pause). mfplat gains MFCreateSample,
MFCreateMemoryBuffer and MFCreateAlignedMemoryBuffer for its samples.

Fails visibly: a stream the host cannot read is
MF_E_UNSUPPORTED_BYTESTREAM_TYPE (logged); an output type outside the list
is MF_E_INVALIDMEDIATYPE (logged); compressed samples, GetServiceForStream
(MF_E_UNSUPPORTED_SERVICE) and the extension missing are logged once.

What the reader answers beyond what NieR Replicant was seen to use (the
characteristics value, the order of samples for ANY_STREAM, the time stamps
of a converted frame) is inferred from the SDK's descriptions, not observed.
