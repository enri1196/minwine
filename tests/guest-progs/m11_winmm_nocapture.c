// level: crt
// link: winmm
//
// D1189: waveIn without a recording device and mciSendCommand without an
// MCI driver. The waveIn answers are the ones native runs show for waveOut
// without a device (D510); the MCI ones are the documented errors. Nothing
// is recorded or played.
#include <windows.h>
#include <mmsystem.h>
#include <mciapi.h>
#include <stdio.h>
#include <string.h>

static int bad;

static void check(const char *name, int ok)
{
    printf("%s: %s\n", name, ok ? "yes" : "NO");
    bad |= !ok;
}

static void wave_in(void)
{
    check("no device", waveInGetNumDevs() == 0);
    WAVEINCAPSA caps;
    check("capabilities", waveInGetDevCapsA(0, &caps, sizeof caps) == MMSYSERR_BADDEVICEID);
    WAVEINCAPSW capsw;
    check("the mapper's", waveInGetDevCapsW(WAVE_MAPPER, &capsw, sizeof capsw) == MMSYSERR_BADDEVICEID);
    check("into NULL", waveInGetDevCapsA(0, NULL, sizeof caps) == MMSYSERR_INVALPARAM);
    WAVEFORMATEX f = {WAVE_FORMAT_PCM, 1, 44100, 88200, 2, 16, 0};
    HWAVEIN h = (HWAVEIN)1;
    MMRESULT r = waveInOpen(&h, WAVE_MAPPER, &f, 0, 0, CALLBACK_NULL);
    check("open", r == MMSYSERR_BADDEVICEID && !h);
    check("query", waveInOpen(NULL, 0, &f, 0, 0, WAVE_FORMAT_QUERY) == MMSYSERR_BADDEVICEID);
    check("open without a format", waveInOpen(&h, 0, NULL, 0, 0, 0) == MMSYSERR_INVALPARAM);
    char data[16];
    WAVEHDR hdr = {data, sizeof data, 0, 0, 0, 0, 0, 0};
    check("prepare", waveInPrepareHeader(NULL, &hdr, sizeof hdr) == MMSYSERR_INVALHANDLE);
    check("add", waveInAddBuffer(NULL, &hdr, sizeof hdr) == WAVERR_UNPREPARED);
    check("unprepare", waveInUnprepareHeader(NULL, &hdr, sizeof hdr) == MMSYSERR_NOERROR);
    check("start, stop, reset, close",
          waveInStart(NULL) == MMSYSERR_INVALHANDLE && waveInStop(NULL) == MMSYSERR_INVALHANDLE &&
              waveInReset(NULL) == MMSYSERR_INVALHANDLE && waveInClose(NULL) == MMSYSERR_INVALHANDLE);
    char a[128], b[128];
    check("error text", !waveInGetErrorTextA(MMSYSERR_BADDEVICEID, a, 128) &&
                            !waveOutGetErrorTextA(MMSYSERR_BADDEVICEID, b, 128) && a[0] && !strcmp(a, b));
}

/* What FMOD asks for CD audio. */
static void cd_audio(void)
{
    MCI_OPEN_PARMSA o;
    memset(&o, 0, sizeof o);
    o.lpstrDeviceType = (LPCSTR)MCI_DEVTYPE_CD_AUDIO;
    o.lpstrElementName = "D:";
    MCIERROR e = mciSendCommandA(0, MCI_OPEN, MCI_OPEN_TYPE | MCI_OPEN_TYPE_ID | MCI_OPEN_ELEMENT, (DWORD_PTR)&o);
    check("CD audio by number", e == MCIERR_DEVICE_NOT_INSTALLED);
    o.lpstrDeviceType = "cdaudio";
    e = mciSendCommandA(0, MCI_OPEN, MCI_OPEN_TYPE | MCI_OPEN_SHAREABLE, (DWORD_PTR)&o);
    check("CD audio by name", e == MCIERR_DEVICE_NOT_INSTALLED && !o.wDeviceID);
    MCI_OPEN_PARMSW w;
    memset(&w, 0, sizeof w);
    w.lpstrDeviceType = L"no such device";
    check("an unknown name", mciSendCommandW(0, MCI_OPEN, MCI_OPEN_TYPE, (DWORD_PTR)&w) == MCIERR_INVALID_DEVICE_NAME);
    check("no parameters", mciSendCommandA(0, MCI_OPEN, MCI_OPEN_TYPE, 0) == MCIERR_NULL_PARAMETER_BLOCK);
    DWORD count = 7;
    MCI_SYSINFO_PARMSA s;
    memset(&s, 0, sizeof s);
    s.lpstrReturn = (LPSTR)&count;
    s.dwRetSize = sizeof count;
    s.wDeviceType = MCI_DEVTYPE_CD_AUDIO;
    e = mciSendCommandA(0, MCI_SYSINFO, MCI_SYSINFO_QUANTITY, (DWORD_PTR)&s);
    check("how many CD devices", !e && count == 0);
    s.dwRetSize = 2;
    e = mciSendCommandA(0, MCI_SYSINFO, MCI_SYSINFO_QUANTITY, (DWORD_PTR)&s);
    check("a count into too little", e == MCIERR_PARAM_OVERFLOW);
    s.dwRetSize = sizeof count;
    s.dwNumber = 1;
    e = mciSendCommandA((MCIDEVICEID)MCI_ALL_DEVICE_ID, MCI_SYSINFO, MCI_SYSINFO_NAME, (DWORD_PTR)&s);
    check("the name of all devices", e == MCIERR_CANNOT_USE_ALL);
    check("close all of none", !mciSendCommandA((MCIDEVICEID)MCI_ALL_DEVICE_ID, MCI_CLOSE, 0, 0));
    MCI_GENERIC_PARMS g = {0};
    check("close what never opened", mciSendCommandA(1, MCI_CLOSE, 0, (DWORD_PTR)&g) == MCIERR_INVALID_DEVICE_ID);
}

int main(void)
{
    wave_in();
    cd_audio();
    printf("m11 winmm nocapture: %s\n", bad ? "FAIL" : "pass");
    return bad;
}
