// level: crt
// link: mfplat mfreadwrite
// cflags: -Wno-c23-extensions
//
// M11, D1005 and D1186: a source reader over the program's own IMFByteStream,
// read to its end (MFCreateSourceReaderFromByteStream). The two streams are
// tests/fixtures/media/ (one second each, 64x48: ASF with WMV2 and WMAv2, MP4
// with H.264 and AAC), compiled into the program.
//
//   types   the native and the chosen media types, the duration
//   video   every WMV2 frame as NV12: 30 frames, rising times, then
//           MF_SOURCE_READERF_ENDOFSTREAM without a sample; again after a seek
//   audio   the WMAv2 stream as 16-bit PCM: about a second. Samples are
//           counted, never played
//   async   the same video through IMFSourceReaderCallback::OnReadSample
//   second  a callback and a device manager that are not the first interface of
//           their objects: the reader asks for the interface that it calls
//   mp4     the H.264 frames as RGB32
//   threads one thread sets the current media type while another reads it:
//           each type read is whole, and no reference is lost (D1331)
//   samples one thread adds and removes a sample's buffers while another reads
//           and joins them: each buffer read is whole (D1333)
//   counts  every reference on the byte stream and the callback is released
//
// Self-checking: "<check>: ok" or "<check>: FAIL (got, wanted)"; exits with
// the failures. The interfaces and flags are Microsoft's documentation's; no
// native run is filed.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d3d11.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <stdio.h>
#include <string.h>

static const unsigned char wmv_[] = {
#embed "../fixtures/media/asf-wmv2-wmav2.wmv"
};
static const unsigned char mp4_[] = {
#embed "../fixtures/media/mp4-h264-aac.mp4"
};

/// GUID_NULL: positions in 100-nanosecond units.
static const GUID time_100ns;

static int failures;

static void check(const char *what, long long got, long long want) {
    if (got == want) {
        printf("%s: ok\n", what);
        return;
    }
    printf("%s: FAIL (%lld, %lld)\n", what, got, want);
    failures++;
}
#define HR(what, got, want) check(what, (long long)(unsigned)(got), (long long)(unsigned)(want))

// ---------------------------------------------------------------- the byte stream

typedef struct {
    IMFByteStream iface;
    LONG refs;
    const unsigned char *data;
    QWORD len, pos;
    ULONG last_read;
} Stream;

static Stream *self(IMFByteStream *b) {
    return (Stream *)b;
}
static HRESULT WINAPI s_qi(IMFByteStream *b, REFIID iid, void **out) {
    if (IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IMFByteStream)) {
        InterlockedIncrement(&self(b)->refs);
        *out = b;
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI s_addref(IMFByteStream *b) {
    return InterlockedIncrement(&self(b)->refs);
}
static ULONG WINAPI s_release(IMFByteStream *b) {
    return InterlockedDecrement(&self(b)->refs);
}
static HRESULT WINAPI s_caps(IMFByteStream *b, DWORD *c) {
    *c = MFBYTESTREAM_IS_READABLE | MFBYTESTREAM_IS_SEEKABLE;
    return S_OK;
}
static HRESULT WINAPI s_len(IMFByteStream *b, QWORD *n) {
    *n = self(b)->len;
    return S_OK;
}
static HRESULT WINAPI s_setlen(IMFByteStream *b, QWORD n) {
    return E_NOTIMPL;
}
static HRESULT WINAPI s_pos(IMFByteStream *b, QWORD *n) {
    *n = self(b)->pos;
    return S_OK;
}
static HRESULT WINAPI s_setpos(IMFByteStream *b, QWORD n) {
    if (n > self(b)->len)
        return E_INVALIDARG;
    self(b)->pos = n;
    return S_OK;
}
static HRESULT WINAPI s_eof(IMFByteStream *b, BOOL *e) {
    *e = self(b)->pos >= self(b)->len;
    return S_OK;
}
static HRESULT WINAPI s_read(IMFByteStream *b, BYTE *p, ULONG n, ULONG *got) {
    Stream *s = self(b);
    QWORD left = s->len - s->pos;
    if (n > left)
        n = (ULONG)left;
    memcpy(p, s->data + s->pos, n);
    s->pos += n;
    *got = n;
    return S_OK;
}
// An asynchronous read, done at once; EndRead gives its count.
static HRESULT WINAPI s_beginread(IMFByteStream *b, BYTE *p, ULONG n, IMFAsyncCallback *cb, IUnknown *state) {
    IMFAsyncResult *r = NULL;
    ULONG got = 0;
    HRESULT h = MFCreateAsyncResult(NULL, cb, state, &r);
    if (FAILED(h))
        return h;
    s_read(b, p, n, &got);
    IMFAsyncResult_SetStatus(r, S_OK);
    self(b)->last_read = got;
    h = MFInvokeCallback(r);
    IMFAsyncResult_Release(r);
    return h;
}
static HRESULT WINAPI s_endread(IMFByteStream *b, IMFAsyncResult *r, ULONG *got) {
    *got = self(b)->last_read;
    return S_OK;
}
static HRESULT WINAPI s_write(IMFByteStream *b, const BYTE *p, ULONG n, ULONG *got) {
    return E_NOTIMPL;
}
static HRESULT WINAPI s_beginwrite(IMFByteStream *b, const BYTE *p, ULONG n, IMFAsyncCallback *cb, IUnknown *state) {
    return E_NOTIMPL;
}
static HRESULT WINAPI s_endwrite(IMFByteStream *b, IMFAsyncResult *r, ULONG *got) {
    return E_NOTIMPL;
}
static HRESULT WINAPI s_seek(IMFByteStream *b, MFBYTESTREAM_SEEK_ORIGIN o, LONGLONG off, DWORD flags, QWORD *at) {
    HRESULT h = s_setpos(b, (o == msoCurrent ? self(b)->pos : 0) + (QWORD)off);
    if (at)
        *at = self(b)->pos;
    return h;
}
static HRESULT WINAPI s_none(IMFByteStream *b) {
    return S_OK;
}
static IMFByteStreamVtbl s_vtbl = {
    s_qi,     s_addref, s_release,   s_caps,    s_len,   s_setlen,     s_pos,      s_setpos, s_eof,
    s_read,   s_beginread, s_endread, s_write,  s_beginwrite, s_endwrite, s_seek,  s_none,   s_none,
};

static void stream_init(Stream *s, const unsigned char *data, size_t len) {
    memset(s, 0, sizeof *s);
    s->iface.lpVtbl = &s_vtbl;
    s->refs = 1;
    s->data = data;
    s->len = len;
}

// ---------------------------------------------------------------- the callback

typedef struct {
    IMFSourceReaderCallback iface;
    LONG refs;
    HANDLE wake;
    HRESULT status;
    DWORD index, flags;
    LONGLONG time;
    DWORD bytes, tid;
} Callback;

static HRESULT WINAPI c_qi(IMFSourceReaderCallback *c, REFIID iid, void **out) {
    if (IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IMFSourceReaderCallback)) {
        InterlockedIncrement(&((Callback *)c)->refs);
        *out = c;
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI c_addref(IMFSourceReaderCallback *c) {
    return InterlockedIncrement(&((Callback *)c)->refs);
}
static ULONG WINAPI c_release(IMFSourceReaderCallback *c) {
    return InterlockedDecrement(&((Callback *)c)->refs);
}
static HRESULT WINAPI c_read(IMFSourceReaderCallback *i, HRESULT h, DWORD index, DWORD flags, LONGLONG time,
                             IMFSample *s) {
    Callback *c = (Callback *)i;
    c->status = h;
    c->index = index;
    c->flags = flags;
    c->time = time;
    c->tid = GetCurrentThreadId();
    c->bytes = 0;
    if (s)
        IMFSample_GetTotalLength(s, &c->bytes);
    SetEvent(c->wake);
    return S_OK;
}
static HRESULT WINAPI c_flush(IMFSourceReaderCallback *c, DWORD index) {
    return S_OK;
}
static HRESULT WINAPI c_event(IMFSourceReaderCallback *c, DWORD index, IMFMediaEvent *e) {
    return S_OK;
}
static IMFSourceReaderCallbackVtbl c_vtbl = {c_qi, c_addref, c_release, c_read, c_flush, c_event};

// ---------------------------------------------------------------- the checks

static HRESULT choose(IMFSourceReader *r, DWORD stream, const GUID *major, const GUID *sub) {
    IMFMediaType *t = NULL;
    MFCreateMediaType(&t);
    IMFMediaType_SetGUID(t, &MF_MT_MAJOR_TYPE, major);
    IMFMediaType_SetGUID(t, &MF_MT_SUBTYPE, sub);
    HRESULT h = IMFSourceReader_SetCurrentMediaType(r, stream, NULL, t);
    IMFMediaType_Release(t);
    return h;
}

typedef struct {
    int samples, rising, varied;
    long long bytes, first, last;
    DWORD end_flags;
    int end_sample;
    HRESULT error;
} Total;

/// ReadSample until the stream's end (at most 500 samples).
static Total read_all(IMFSourceReader *r, DWORD stream) {
    Total t = {0};
    t.rising = 1;
    for (int i = 0; i < 500; i++) {
        DWORD index = 99, flags = 0;
        LONGLONG time = -1, stored = -2, duration = -1;
        IMFSample *s = NULL;
        t.error = IMFSourceReader_ReadSample(r, stream, 0, &index, &flags, &time, &s);
        if (FAILED(t.error) || (flags & (MF_SOURCE_READERF_ENDOFSTREAM | MF_SOURCE_READERF_ERROR))) {
            t.end_flags = flags;
            t.end_sample = s != NULL;
            break;
        }
        if (!s)
            continue;
        IMFSample_GetSampleTime(s, &stored);
        IMFSample_GetSampleDuration(s, &duration);
        IMFMediaBuffer *b = NULL;
        BYTE *p = NULL;
        DWORD len = 0, max = 0;
        if (stored != time || duration < 0 || (t.samples && time <= t.last))
            t.rising = 0;
        if (SUCCEEDED(IMFSample_ConvertToContiguousBuffer(s, &b)) && SUCCEEDED(IMFMediaBuffer_Lock(b, &p, &max, &len))) {
            for (DWORD k = 1; k < len && !t.varied; k++)
                t.varied = p[k] != p[0];
            IMFMediaBuffer_Unlock(b);
        }
        if (b)
            IMFMediaBuffer_Release(b);
        IMFSample_Release(s);
        if (!t.samples)
            t.first = time;
        t.last = time;
        t.bytes += len;
        t.samples++;
    }
    return t;
}

static void video_total(const char *name, Total t, long long frame) {
    char what[64];
    sprintf(what, "%s.frames", name);
    check(what, t.samples, 30);
    sprintf(what, "%s.bytes", name);
    check(what, t.bytes, 30 * frame);
    sprintf(what, "%s.times_rise", name);
    check(what, t.rising, 1);
    sprintf(what, "%s.not_one_colour", name);
    check(what, t.varied, 1);
    sprintf(what, "%s.end", name);
    HR(what, t.error, S_OK);
    check(what, t.end_flags, MF_SOURCE_READERF_ENDOFSTREAM);
    check(what, t.end_sample, 0);
}

static void types(IMFSourceReader *r) {
    IMFMediaType *t = NULL;
    HR("types.native", IMFSourceReader_GetNativeMediaType(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, 0, &t), S_OK);
    if (t) {
        GUID g;
        UINT64 size = 0;
        HR("types.native.major", IMFMediaType_GetGUID(t, &MF_MT_MAJOR_TYPE, &g), S_OK);
        check("types.native.is_video", IsEqualGUID(&g, &MFMediaType_Video), 1);
        IMFMediaType_GetGUID(t, &MF_MT_SUBTYPE, &g);
        check("types.native.is_wmv2", IsEqualGUID(&g, &MFVideoFormat_WMV2), 1);
        HR("types.native.size", IMFMediaType_GetUINT64(t, &MF_MT_FRAME_SIZE, &size), S_OK);
        check("types.native.width", (long long)(size >> 32), 64);
        check("types.native.height", (long long)(size & 0xFFFFFFFF), 48);
        IMFMediaType_Release(t);
    }
    t = NULL;
    HR("types.second_native", IMFSourceReader_GetNativeMediaType(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, 1, &t),
       MF_E_NO_MORE_TYPES);
    HR("types.bad_stream", IMFSourceReader_GetNativeMediaType(r, 7, 0, &t), MF_E_INVALIDSTREAMNUMBER);
    // A PROPVARIANT is 24 bytes in a 64-bit process and 16 in a 32-bit one:
    // the one behind it stays as it was.
    PROPVARIANT v[2];
    memset(v, 0x5A, sizeof v);
    HR("types.duration", IMFSourceReader_GetPresentationAttribute(r, MF_SOURCE_READER_MEDIASOURCE, &MF_PD_DURATION, v),
       S_OK);
    check("types.duration.vt", v[0].vt, VT_UI8);
    check("types.duration.about_a_second",
          v[0].uhVal.QuadPart > 9000000 && v[0].uhVal.QuadPart < 12000000, 1);
    int kept = 1;
    for (size_t i = 0; i < sizeof v[1]; i++)
        kept &= ((const unsigned char *)&v[1])[i] == 0x5A;
    check("types.duration.nothing_past_it", kept, 1);
}

static void wmv(void) {
    Stream s;
    stream_init(&s, wmv_, sizeof wmv_);
    IMFSourceReader *r = NULL;
    HR("wmv.create", MFCreateSourceReaderFromByteStream(&s.iface, NULL, &r), S_OK);
    if (!r)
        return;
    types(r);
    HR("video.type", choose(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &MFMediaType_Video, &MFVideoFormat_NV12), S_OK);
    IMFMediaType *t = NULL;
    HR("video.current", IMFSourceReader_GetCurrentMediaType(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &t), S_OK);
    if (t) {
        GUID g;
        IMFMediaType_GetGUID(t, &MF_MT_SUBTYPE, &g);
        check("video.current.is_nv12", IsEqualGUID(&g, &MFVideoFormat_NV12), 1);
        IMFMediaType_Release(t);
    }
    Total a = read_all(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM);
    video_total("video", a, 64 * 48 * 3 / 2);
    // Back to the start, then the same frames again.
    PROPVARIANT at;
    memset(&at, 0, sizeof at);
    at.vt = VT_I8;
    HR("seek", IMFSourceReader_SetCurrentPosition(r, &time_100ns, &at), S_OK);
    Total b = read_all(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM);
    video_total("seek.video", b, 64 * 48 * 3 / 2);
    check("seek.same_first_time", b.first, a.first);
    check("seek.same_last_time", b.last, a.last);
    HR("seek.start", IMFSourceReader_SetCurrentPosition(r, &time_100ns, &at), S_OK);
    HR("audio.type", choose(r, MF_SOURCE_READER_FIRST_AUDIO_STREAM, &MFMediaType_Audio, &MFAudioFormat_PCM), S_OK);
    Total c = read_all(r, MF_SOURCE_READER_FIRST_AUDIO_STREAM);
    // 48000 Hz, two 16-bit channels.
    check("audio.about_a_second", c.bytes / 4 >= 46000 && c.bytes / 4 <= 52000, 1);
    check("audio.end", c.end_flags, MF_SOURCE_READERF_ENDOFSTREAM);
    check("wmv.reader_release", IMFSourceReader_Release(r), 0);
    check("wmv.stream_refs", s.refs, 1);
}

static void async(void) {
    Stream s;
    stream_init(&s, wmv_, sizeof wmv_);
    Callback c;
    memset(&c, 0, sizeof c);
    c.iface.lpVtbl = &c_vtbl;
    c.refs = 1;
    c.wake = CreateEventA(NULL, FALSE, FALSE, NULL);
    IMFAttributes *a = NULL;
    HR("async.attributes", MFCreateAttributes(&a, 1), S_OK);
    HR("async.callback", IMFAttributes_SetUnknown(a, &MF_SOURCE_READER_ASYNC_CALLBACK, (IUnknown *)&c.iface), S_OK);
    IMFSourceReader *r = NULL;
    HR("async.create", MFCreateSourceReaderFromByteStream(&s.iface, a, &r), S_OK);
    IMFAttributes_Release(a);
    if (!r)
        return;
    HR("async.type", choose(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &MFMediaType_Video, &MFVideoFormat_NV12), S_OK);
    int frames = 0, rising = 1, own_thread = 1, size = 1, done = 0;
    LONGLONG last = -1;
    for (int i = 0; i < 100 && !done; i++) {
        HRESULT h = IMFSourceReader_ReadSample(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, 0, NULL, NULL, NULL, NULL);
        if (FAILED(h) || WaitForSingleObject(c.wake, 10000) != WAIT_OBJECT_0 || FAILED(c.status))
            break;
        own_thread &= c.tid != GetCurrentThreadId();
        if (c.flags & MF_SOURCE_READERF_ENDOFSTREAM) {
            done = 1;
            break;
        }
        rising &= c.time > last;
        last = c.time;
        size &= c.bytes == 64 * 48 * 3 / 2;
        frames++;
    }
    check("async.frames", frames, 30);
    check("async.times_rise", rising, 1);
    check("async.sizes", size, 1);
    check("async.not_the_callers_thread", own_thread, 1);
    check("async.end", done, 1);
    IMFSourceReader_Release(r);
    // The reader's own thread lets go of the last references.
    for (int i = 0; i < 300 && (c.refs != 1 || s.refs != 1); i++)
        Sleep(10);
    check("async.callback_refs", c.refs, 1);
    check("async.stream_refs", s.refs, 1);
    CloseHandle(c.wake);
}

// Two objects of two interfaces each. IUnknown is the first one, whose other
// methods must not be called; the reader has to ask for the second.
static int wrong;

typedef struct {
    IMFSourceReaderCallback unknown;
    Callback c;
    int flushed;
} SecondCallback;

static SecondCallback cb2;

static HRESULT WINAPI cb2_qi(IMFSourceReaderCallback *i, REFIID iid, void **out) {
    *out = IsEqualGUID(iid, &IID_IUnknown)                  ? (void *)&cb2.unknown
           : IsEqualGUID(iid, &IID_IMFSourceReaderCallback) ? (void *)&cb2.c.iface
                                                            : NULL;
    if (*out)
        InterlockedIncrement(&cb2.c.refs);
    return *out ? S_OK : E_NOINTERFACE;
}
static ULONG WINAPI cb2_addref(IMFSourceReaderCallback *i) {
    return InterlockedIncrement(&cb2.c.refs);
}
static ULONG WINAPI cb2_release(IMFSourceReaderCallback *i) {
    return InterlockedDecrement(&cb2.c.refs);
}
static HRESULT WINAPI cb2_flush(IMFSourceReaderCallback *i, DWORD index) {
    cb2.flushed++;
    return S_OK;
}
static HRESULT WINAPI wrong_read(IMFSourceReaderCallback *i, HRESULT h, DWORD index, DWORD flags, LONGLONG time,
                                 IMFSample *s) {
    wrong++;
    SetEvent(cb2.c.wake);
    return S_OK;
}
static HRESULT WINAPI wrong_flush(IMFSourceReaderCallback *i, DWORD index) {
    wrong++;
    return S_OK;
}
static IMFSourceReaderCallbackVtbl cb2_vtbl = {cb2_qi, cb2_addref, cb2_release, c_read, cb2_flush, c_event};
static IMFSourceReaderCallbackVtbl cb2_unknown = {cb2_qi, cb2_addref, cb2_release, wrong_read, wrong_flush, c_event};

/// A device manager whose device has only IUnknown's methods: no frame is read.
typedef struct {
    IMFDXGIDeviceManager unknown, iface;
    IUnknown device;
    LONG refs, device_refs;
    int opened, closed, asked;
} SecondManager;

static SecondManager mgr2;

static HRESULT WINAPI mgr2_qi(IMFDXGIDeviceManager *m, REFIID iid, void **out) {
    *out = IsEqualGUID(iid, &IID_IUnknown)               ? (void *)&mgr2.unknown
           : IsEqualGUID(iid, &IID_IMFDXGIDeviceManager) ? (void *)&mgr2.iface
                                                         : NULL;
    if (*out)
        InterlockedIncrement(&mgr2.refs);
    return *out ? S_OK : E_NOINTERFACE;
}
static ULONG WINAPI mgr2_addref(IMFDXGIDeviceManager *m) {
    return InterlockedIncrement(&mgr2.refs);
}
static ULONG WINAPI mgr2_release(IMFDXGIDeviceManager *m) {
    return InterlockedDecrement(&mgr2.refs);
}
static HRESULT WINAPI mgr2_close(IMFDXGIDeviceManager *m, HANDLE h) {
    wrong += m != &mgr2.iface;
    mgr2.closed += h == (HANDLE)0x101;
    return S_OK;
}
static HRESULT WINAPI mgr2_service(IMFDXGIDeviceManager *m, HANDLE h, REFIID iid, void **out) {
    wrong += m != &mgr2.iface;
    mgr2.asked += h == (HANDLE)0x101 && IsEqualGUID(iid, &IID_ID3D11Device);
    InterlockedIncrement(&mgr2.device_refs);
    *out = &mgr2.device;
    return S_OK;
}
static HRESULT WINAPI mgr2_lock(IMFDXGIDeviceManager *m, HANDLE h, REFIID iid, void **out, BOOL block) {
    return E_NOTIMPL;
}
static HRESULT WINAPI mgr2_open(IMFDXGIDeviceManager *m, HANDLE *h) {
    wrong += m != &mgr2.iface;
    mgr2.opened++;
    *h = (HANDLE)0x101;
    return S_OK;
}
static HRESULT WINAPI mgr2_reset(IMFDXGIDeviceManager *m, IUnknown *device, UINT token) {
    return E_NOTIMPL;
}
static HRESULT WINAPI mgr2_test(IMFDXGIDeviceManager *m, HANDLE h) {
    return E_NOTIMPL;
}
static HRESULT WINAPI mgr2_unlock(IMFDXGIDeviceManager *m, HANDLE h, BOOL save) {
    return E_NOTIMPL;
}
static IMFDXGIDeviceManagerVtbl mgr2_vtbl = {mgr2_qi,   mgr2_addref, mgr2_release, mgr2_close, mgr2_service,
                                             mgr2_lock, mgr2_open,   mgr2_reset,   mgr2_test,  mgr2_unlock};

static HRESULT WINAPI dev2_qi(IUnknown *d, REFIID iid, void **out) {
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI dev2_addref(IUnknown *d) {
    return InterlockedIncrement(&mgr2.device_refs);
}
static ULONG WINAPI dev2_release(IUnknown *d) {
    return InterlockedDecrement(&mgr2.device_refs);
}
static IUnknownVtbl dev2_vtbl = {dev2_qi, dev2_addref, dev2_release};

static void second_callback(void) {
    Stream s;
    stream_init(&s, wmv_, sizeof wmv_);
    cb2.unknown.lpVtbl = &cb2_unknown;
    cb2.c.iface.lpVtbl = &cb2_vtbl;
    cb2.c.refs = 1;
    cb2.c.wake = CreateEventA(NULL, FALSE, FALSE, NULL);
    IMFAttributes *a = NULL;
    MFCreateAttributes(&a, 1);
    IMFAttributes_SetUnknown(a, &MF_SOURCE_READER_ASYNC_CALLBACK, (IUnknown *)&cb2.c.iface);
    IMFSourceReader *r = NULL;
    HR("second.callback.create", MFCreateSourceReaderFromByteStream(&s.iface, a, &r), S_OK);
    IMFAttributes_Release(a);
    if (!r)
        return;
    choose(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &MFMediaType_Video, &MFVideoFormat_NV12);
    HR("second.callback.read",
       IMFSourceReader_ReadSample(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, 0, NULL, NULL, NULL, NULL), S_OK);
    check("second.callback.answered", WaitForSingleObject(cb2.c.wake, 10000), WAIT_OBJECT_0);
    check("second.callback.frame", cb2.c.bytes, 64 * 48 * 3 / 2);
    IMFSourceReader_Flush(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM);
    check("second.callback.flushed", cb2.flushed, 1);
    check("second.callback.wrong_calls", wrong, 0);
    IMFSourceReader_Release(r);
    for (int i = 0; i < 300 && (cb2.c.refs != 1 || s.refs != 1); i++)
        Sleep(10);
    check("second.callback.refs", cb2.c.refs, 1);
    CloseHandle(cb2.c.wake);
}

static void second_manager(void) {
    Stream s;
    stream_init(&s, wmv_, sizeof wmv_);
    mgr2.unknown.lpVtbl = mgr2.iface.lpVtbl = &mgr2_vtbl;
    mgr2.device.lpVtbl = &dev2_vtbl;
    mgr2.refs = mgr2.device_refs = 1;
    wrong = 0;
    IMFAttributes *a = NULL;
    MFCreateAttributes(&a, 1);
    IMFAttributes_SetUnknown(a, &MF_SOURCE_READER_D3D_MANAGER, (IUnknown *)&mgr2.iface);
    IMFSourceReader *r = NULL;
    HR("second.manager.create", MFCreateSourceReaderFromByteStream(&s.iface, a, &r), S_OK);
    IMFAttributes_Release(a);
    if (!r)
        return;
    check("second.manager.device_asked", mgr2.asked, 1);
    check("second.manager.handle_closed", mgr2.closed == mgr2.opened, 1);
    check("second.manager.wrong_calls", wrong, 0);
    check("second.manager.reader_release", IMFSourceReader_Release(r), 0);
    check("second.manager.refs", mgr2.refs, 1);
    check("second.manager.device_refs", mgr2.device_refs, 1);
}

static void mp4(void) {
    Stream s;
    stream_init(&s, mp4_, sizeof mp4_);
    IMFSourceReader *r = NULL;
    HR("mp4.create", MFCreateSourceReaderFromByteStream(&s.iface, NULL, &r), S_OK);
    if (!r)
        return;
    HR("mp4.type", choose(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &MFMediaType_Video, &MFVideoFormat_RGB32), S_OK);
    Total t = read_all(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM);
    video_total("mp4", t, 64 * 48 * 4);
    check("mp4.reader_release", IMFSourceReader_Release(r), 0);
    check("mp4.stream_refs", s.refs, 1);
}

typedef struct {
    IMFSourceReader *r;
    LONG stop, failed;
} Setter;

static DWORD WINAPI set_types(void *p) {
    Setter *s = p;
    for (int i = 0; !InterlockedCompareExchange(&s->stop, 0, 0); i++)
        if (choose(s->r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &MFMediaType_Video,
                   i % 2 ? &MFVideoFormat_NV12 : &MFVideoFormat_RGB32) != S_OK)
            InterlockedIncrement(&s->failed);
    return 0;
}

static void threads(void) {
    Stream s;
    stream_init(&s, wmv_, sizeof wmv_);
    IMFSourceReader *r = NULL;
    HR("threads.create", MFCreateSourceReaderFromByteStream(&s.iface, NULL, &r), S_OK);
    if (!r)
        return;
    HR("threads.type", choose(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &MFMediaType_Video, &MFVideoFormat_NV12), S_OK);
    Setter set = {r, 0, 0};
    HANDLE t = CreateThread(NULL, 0, set_types, &set, 0, NULL);
    check("threads.started", t != NULL, 1);
    int bad = 0;
    DWORD start = GetTickCount();
    for (int i = 0; i < 20000 || GetTickCount() - start < 1000; i++) {
        IMFMediaType *m = NULL;
        GUID g;
        UINT64 size = 0;
        if (IMFSourceReader_GetCurrentMediaType(r, MF_SOURCE_READER_FIRST_VIDEO_STREAM, &m) != S_OK) {
            bad++;
            continue;
        }
        bad += IMFMediaType_GetGUID(m, &MF_MT_SUBTYPE, &g) != S_OK ||
               !(IsEqualGUID(&g, &MFVideoFormat_NV12) || IsEqualGUID(&g, &MFVideoFormat_RGB32)) ||
               IMFMediaType_GetUINT64(m, &MF_MT_FRAME_SIZE, &size) != S_OK || size != ((UINT64)64 << 32 | 48);
        IMFMediaType_Release(m);
    }
    InterlockedExchange(&set.stop, 1);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    check("threads.types_read_whole", bad, 0);
    check("threads.types_set", set.failed, 0);
    check("threads.reader_release", IMFSourceReader_Release(r), 0);
    check("threads.stream_refs", s.refs, 1);
}

typedef struct {
    IMFSample *s;
    LONG stop, failed;
} Filler;

static DWORD WINAPI fill_sample(void *p) {
    Filler *f = p;
    for (int i = 0; !InterlockedCompareExchange(&f->stop, 0, 0); i++) {
        IMFMediaBuffer *b = NULL;
        BYTE *data;
        if (MFCreateMemoryBuffer(16, &b) != S_OK || IMFMediaBuffer_Lock(b, &data, NULL, NULL) != S_OK) {
            InterlockedIncrement(&f->failed);
            continue;
        }
        memset(data, 'x', 5);
        IMFMediaBuffer_Unlock(b);
        if (IMFMediaBuffer_SetCurrentLength(b, 5) != S_OK || IMFSample_AddBuffer(f->s, b) != S_OK ||
            IMFSample_SetSampleTime(f->s, i) != S_OK)
            InterlockedIncrement(&f->failed);
        IMFMediaBuffer_Release(b);
        if (i % 3 == 1)
            IMFSample_RemoveBufferByIndex(f->s, 0);
        if (i % 3 == 2)
            IMFSample_RemoveAllBuffers(f->s);
    }
    return 0;
}

/// Whether `b` holds a whole number of the filler's fives, all 'x'.
static int whole(IMFMediaBuffer *b) {
    BYTE *data;
    DWORD len = 0;
    if (IMFMediaBuffer_Lock(b, &data, NULL, &len) != S_OK)
        return 0;
    int ok = len % 5 == 0;
    for (DWORD i = 0; i < len; i++)
        ok &= data[i] == 'x';
    IMFMediaBuffer_Unlock(b);
    return ok;
}

static void samples(void) {
    IMFSample *s = NULL;
    IMFMediaBuffer *copy = NULL;
    HR("samples.create", MFCreateSample(&s), S_OK);
    HR("samples.copy_create", MFCreateMemoryBuffer(256, &copy), S_OK);
    if (!s || !copy)
        return;
    Filler f = {s, 0, 0};
    HANDLE t = CreateThread(NULL, 0, fill_sample, &f, 0, NULL);
    check("samples.started", t != NULL, 1);
    int bad = 0;
    DWORD start = GetTickCount();
    for (int i = 0; i < 20000 || GetTickCount() - start < 500; i++) {
        IMFMediaBuffer *b = NULL;
        DWORD n = 0;
        HRESULT h = IMFSample_GetBufferByIndex(s, 0, &b);
        if (h == S_OK) {
            bad += !whole(b);
            IMFMediaBuffer_Release(b);
        } else
            bad += h != E_INVALIDARG;
        bad += IMFSample_GetTotalLength(s, &n) != S_OK || n % 5;
        bad += IMFSample_CopyToBuffer(s, copy) != S_OK || !whole(copy);
        if (i % 4 == 0) {
            h = IMFSample_ConvertToContiguousBuffer(s, &b);
            if (h == S_OK) {
                bad += !whole(b);
                IMFMediaBuffer_Release(b);
            } else
                bad += h != E_UNEXPECTED;
        }
    }
    InterlockedExchange(&f.stop, 1);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    check("samples.buffers_read_whole", bad, 0);
    check("samples.buffers_added", f.failed, 0);
    check("samples.copy_release", IMFMediaBuffer_Release(copy), 0);
    check("samples.sample_release", IMFSample_Release(s), 0);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    HR("startup", MFStartup(MF_VERSION, 0), S_OK);
    wmv();
    async();
    second_callback();
    second_manager();
    mp4();
    threads();
    samples();
    MFShutdown();
    printf("%s\n", failures ? "m11 mf reader: fail" : "m11 mf reader: pass");
    return failures > 255 ? 255 : failures;
}
