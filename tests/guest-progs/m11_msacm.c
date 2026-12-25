// level: crt
// link: msacm32
//
// D1189: msacm32.dll's PCM conversions, and its answers where there is no
// codec, by Microsoft's documentation (Learn, "Audio Compression Manager
// functions"). What the pages leave open is not checked here.
#include <windows.h>
#include <mmreg.h>
#include <msacm.h>
#include <stdio.h>
#include <string.h>

static int bad;

static void check(const char *name, int ok)
{
    printf("%s: %s\n", name, ok ? "yes" : "NO");
    bad |= !ok;
}

static WAVEFORMATEX pcm(WORD channels, DWORD rate, WORD bits)
{
    WAVEFORMATEX f = {WAVE_FORMAT_PCM, channels, rate, 0, 0, bits, 0};
    f.nBlockAlign = channels * bits / 8;
    f.nAvgBytesPerSec = rate * f.nBlockAlign;
    return f;
}

static ACMSTREAMHEADER header(void *src, DWORD n, void *dst, DWORD room)
{
    ACMSTREAMHEADER h;
    memset(&h, 0, sizeof h);
    h.cbStruct = sizeof h;
    h.pbSrc = src;
    h.cbSrcLength = n;
    h.pbDst = dst;
    h.cbDstLength = room;
    return h;
}

/* What FMOD does with a WAVE file: a suggestion, a stream, its sizes, one
   header prepared once and converted again and again. */
static void a_sound_in_pieces(void)
{
    static short src[1000], in[100], dst[400], all[4096];
    for (int i = 0; i < 1000; i++)
        src[i] = (short)((i % 40 < 20 ? i % 20 : 20 - i % 20) * 1000);
    WAVEFORMATEX from = pcm(1, 22050, 16), to = {0};
    to.wFormatTag = WAVE_FORMAT_PCM;
    to.nSamplesPerSec = 44100;
    MMRESULT r = acmFormatSuggest(NULL, &from, &to, sizeof to,
                                  ACM_FORMATSUGGESTF_WFORMATTAG | ACM_FORMATSUGGESTF_NSAMPLESPERSEC);
    check("suggested format", !r && to.wFormatTag == WAVE_FORMAT_PCM && to.nSamplesPerSec == 44100 &&
                                  to.nBlockAlign == to.nChannels * to.wBitsPerSample / 8 &&
                                  to.nAvgBytesPerSec == 44100u * to.nBlockAlign);
    to = pcm(2, 44100, 16);
    HACMSTREAM s = NULL;
    r = acmStreamOpen(&s, NULL, &from, &to, NULL, 0, 0, ACM_STREAMOPENF_NONREALTIME);
    check("open", !r && s);
    if (r)
        return;
    DWORD n = 0;
    r = acmStreamSize(s, 200, &n, ACM_STREAMSIZEF_SOURCE);
    check("size from the source", !r && n == 800);
    r = acmStreamSize(s, 800, &n, ACM_STREAMSIZEF_DESTINATION);
    check("size from the destination", !r && n == 200);

    ACMSTREAMHEADER h = header(in, 0, dst, 800);
    check("prepare nothing", acmStreamPrepareHeader(s, &h, 0) == MMSYSERR_INVALPARAM);
    h.cbSrcLength = 1;
    check("prepare half a frame", acmStreamPrepareHeader(s, &h, 0) == ACMERR_NOTPOSSIBLE);
    h.cbSrcLength = 200;
    check("convert before prepare", acmStreamConvert(s, &h, 0) == ACMERR_UNPREPARED);
    check("prepare", !acmStreamPrepareHeader(s, &h, 0) && (h.fdwStatus & ACMSTREAMHEADER_STATUSF_PREPARED));
    unsigned made = 0, used = 0;
    int failed = 0;
    for (int part = 0; part < 10; part++) {
        memcpy(in, src + 100 * part, 200);
        DWORD flags = ACM_STREAMCONVERTF_BLOCKALIGN | (part ? 0 : ACM_STREAMCONVERTF_START) |
                      (part == 9 ? ACM_STREAMCONVERTF_END : 0);
        failed |= acmStreamConvert(s, &h, flags) || !(h.fdwStatus & ACMSTREAMHEADER_STATUSF_DONE);
        used += h.cbSrcLengthUsed;
        memcpy((char *)all + made, dst, h.cbDstLengthUsed);
        made += h.cbDstLengthUsed;
    }
    check("converted", !failed && used == 2000);
    check("about twice the frames", made > 7900 && made <= 8000);
    /* Each source sample is there, in both channels. */
    int same = 1;
    for (int i = 0; i < 990; i++)
        same &= all[4 * i] == src[i] && all[4 * i + 1] == src[i];
    check("every source sample, both channels", same);
    h.cbSrcLength = 100;
    check("unprepare with another length", acmStreamUnprepareHeader(s, &h, 0) == MMSYSERR_INVALPARAM);
    h.cbSrcLength = 200;
    check("unprepare", !acmStreamUnprepareHeader(s, &h, 0) && !(h.fdwStatus & ACMSTREAMHEADER_STATUSF_PREPARED));
    check("unprepare again", acmStreamUnprepareHeader(s, &h, 0) == ACMERR_UNPREPARED);
    check("reset and close", !acmStreamReset(s, 0) && !acmStreamClose(s, 0));
}

static void depths(void)
{
    unsigned char src[4] = {0, 128, 192, 255};
    short dst[4] = {1, 1, 1, 1};
    WAVEFORMATEX from = pcm(1, 11025, 8), to = pcm(1, 11025, 16);
    HACMSTREAM s;
    if (acmStreamOpen(&s, NULL, &from, &to, NULL, 0, 0, 0)) {
        check("8 to 16 bits opens", 0);
        return;
    }
    ACMSTREAMHEADER h = header(src, 4, dst, 8);
    acmStreamPrepareHeader(s, &h, 0);
    MMRESULT r = acmStreamConvert(s, &h, ACM_STREAMCONVERTF_START | ACM_STREAMCONVERTF_END);
    check("8 to 16 bits", !r && h.cbDstLengthUsed == 8 && dst[0] == -32768 && dst[1] == 0 && dst[2] == 16384 &&
                              dst[3] > 32000);
    acmStreamUnprepareHeader(s, &h, 0);
    acmStreamClose(s, 0);
}

/* Windows' own converter adds the channels. */
static void to_mono(void)
{
    short src[6] = {10, 20, -3, -4, 30000, 9000}, dst[3] = {0};
    WAVEFORMATEX from = pcm(2, 8000, 16), to = pcm(1, 8000, 16);
    HACMSTREAM s = NULL;
    ACMSTREAMHEADER h = header(src, 12, dst, 6);
    int ok = !acmStreamOpen(&s, NULL, &from, &to, NULL, 0, 0, 0) && !acmStreamPrepareHeader(s, &h, 0) &&
             !acmStreamConvert(s, &h, ACM_STREAMCONVERTF_BLOCKALIGN);
    check("two channels to one", ok && h.cbDstLengthUsed == 6 && dst[0] == 30 && dst[1] == -7 && dst[2] == 32767);
    acmStreamUnprepareHeader(s, &h, 0);
    acmStreamClose(s, 0);
}

static void refusals(void)
{
    WAVEFORMATEX to = pcm(2, 44100, 16);
    struct {
        WAVEFORMATEX f;
        BYTE more[64];
    } adpcm = {{WAVE_FORMAT_ADPCM, 2, 44100, 44359, 2048, 4, 32}, {0}}, none = {{0x7777, 2, 44100, 16000, 1, 0, 0}, {0}};
    HACMSTREAM s = (HACMSTREAM)1;
    check("no codec for an unknown format",
          acmStreamOpen(&s, NULL, &none.f, &to, NULL, 0, 0, 0) == ACMERR_NOTPOSSIBLE);
    check("nor a driver to suggest one", acmFormatSuggest(NULL, &none.f, &to, sizeof to, 0) == MMSYSERR_NODRIVER);
    check("suggest without a flag", !acmFormatSuggest(NULL, &to, &to, sizeof to, 0) && to.nSamplesPerSec == 44100);
    check("suggest with an unknown flag", acmFormatSuggest(NULL, &to, &to, sizeof to, 1) == MMSYSERR_INVALFLAG);
    /* minwine has no ADPCM codec either; Windows has one. */
    check("ADPCM is refused, not faked",
          acmStreamOpen(NULL, NULL, &adpcm.f, &to, NULL, 0, 0, ACM_STREAMOPENF_QUERY) == ACMERR_NOTPOSSIBLE);
    check("PCM can be queried", !acmStreamOpen(NULL, NULL, &to, &to, NULL, 0, 0, ACM_STREAMOPENF_QUERY));
    check("NULL formats", acmStreamOpen(&s, NULL, NULL, &to, NULL, 0, 0, 0) == MMSYSERR_INVALPARAM);
    DWORD n = 77;
    check("not a stream", acmStreamSize(NULL, 100, &n, 0) == MMSYSERR_INVALHANDLE && n == 0);
    check("nor to close", acmStreamClose((HACMSTREAM)(ULONG_PTR)0x1230, 0) == MMSYSERR_INVALHANDLE);
}

int main(void)
{
    a_sound_in_pieces();
    depths();
    to_mono();
    refusals();
    printf("m11 msacm: %s\n", bad ? "FAIL" : "pass");
    return bad;
}
