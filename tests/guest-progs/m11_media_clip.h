// The clip tests/fixtures/media/halves-h264-aac.mp4, compiled in, and an
// IMFByteStream over bytes in memory: what m11_media_engine and
// m11_shared_texture give the Media Engine.
static const unsigned char clip_[] = {
#embed "../fixtures/media/halves-h264-aac.mp4"
};

typedef struct {
    IMFByteStream iface;
    LONG refs;
    const unsigned char *data;
    QWORD len, pos;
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
static HRESULT WINAPI s_beginread(IMFByteStream *b, BYTE *p, ULONG n, IMFAsyncCallback *cb, IUnknown *state) {
    return E_NOTIMPL;
}
static HRESULT WINAPI s_endread(IMFByteStream *b, IMFAsyncResult *r, ULONG *got) {
    return E_NOTIMPL;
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
