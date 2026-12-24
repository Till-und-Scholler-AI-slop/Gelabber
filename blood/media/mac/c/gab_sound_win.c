/* WASAPI as the driver of gab_sound.c, in the shared mode. One thread serves speaker and microphone. It takes the preferred
 * device and not the one "for communications", and asks Windows to leave the volume of other programs alone. */
#define COBJMACROS
#define INITGUID
#include "gab_sound.h"
#include <audioclient.h>
#include <audiopolicy.h>
#include <avrt.h>
#include <functiondiscoverykeys_devpkey.h>
#include <mmdeviceapi.h>
#include <stdio.h>

#define RATE 48000
#define FLAGS (AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY)
#define DROP(p) do { if (p) { IUnknown_Release((IUnknown *)(p)); (p) = NULL; } } while (0)
/* The microphone without the effects of Windows and its driver, where the device has such a mode. */
DEFINE_PROPERTYKEY(GAB_RAW_CAN, 0x8943b373, 0x388c, 0x4395, 0xb5, 0x57, 0xbc, 0x6d, 0xba, 0xff, 0xaf, 0xdb, 2);

/* Windows names a device by a text. A handle is the place of that text in this list, counted from 1. */
#define NAMES 256
static WCHAR *names[NAMES]; static uint32_t named;
static uint32_t handle_of(const WCHAR *id) {
    for (uint32_t i = 0; i < named; i++) if (!wcscmp(names[i], id)) return i + 1;
    if (named == NAMES || !(names[named] = _wcsdup(id))) return 0;
    return ++named;
}
static void utf8(const WCHAR *from, char *to, int cap) {
    int n = from ? WideCharToMultiByte(CP_UTF8, 0, from, -1, to, cap, NULL, NULL) : 0; if (n > 0) return;
    /* Too long: what fits, up to the last whole character. */
    char all[1024]; to[0] = 0; if (!from || !WideCharToMultiByte(CP_UTF8, 0, from, -1, all, sizeof all, NULL, NULL)) return;
    n = cap - 1; while (n && ((uint8_t)all[n] & 0xc0) == 0x80) n--;
    memcpy(to, all, (size_t)n); to[n] = 0;
}
static HRESULT enumerator(IMMDeviceEnumerator **e) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED); return CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &IID_IMMDeviceEnumerator, (void **)e);
}
static int32_t w_list(gab_device *out, size_t n) {
    IMMDeviceEnumerator *e = NULL; if (FAILED(enumerator(&e))) return GAB_NOT_SUPPORTED;
    size_t k = 0;
    for (uint32_t kind = GAB_MICROPHONE; kind <= GAB_SPEAKER; kind++) {
        EDataFlow flow = kind == GAB_MICROPHONE ? eCapture : eRender; IMMDevice *first = NULL; WCHAR *preferred = NULL; IMMDeviceCollection *all = NULL; UINT count = 0;
        if (SUCCEEDED(IMMDeviceEnumerator_GetDefaultAudioEndpoint(e, flow, eConsole, &first))) IMMDevice_GetId(first, &preferred);
        if (SUCCEEDED(IMMDeviceEnumerator_EnumAudioEndpoints(e, flow, DEVICE_STATE_ACTIVE, &all))) IMMDeviceCollection_GetCount(all, &count);
        for (UINT i = 0; i < count && k < n; i++) {
            IMMDevice *d = NULL; WCHAR *id = NULL; IPropertyStore *about = NULL; if (FAILED(IMMDeviceCollection_Item(all, i, &d))) continue;
            if (SUCCEEDED(IMMDevice_GetId(d, &id)) && handle_of(id)) {
                gab_device *o = &out[k++]; *o = (gab_device){ .id = handle_of(id), .kind = kind, .preferred = preferred && !wcscmp(id, preferred) }; utf8(id, o->key, sizeof o->key);
                PROPVARIANT v; PropVariantInit(&v);
                if (SUCCEEDED(IMMDevice_OpenPropertyStore(d, STGM_READ, &about)) && SUCCEEDED(IPropertyStore_GetValue(about, &PKEY_Device_FriendlyName, &v)) && v.vt == VT_LPWSTR) utf8(v.pwszVal, o->name, sizeof o->name);
                PropVariantClear(&v); DROP(about);
            }
            CoTaskMemFree(id); DROP(d);
        }
        CoTaskMemFree(preferred); DROP(first); DROP(all);
    }
    DROP(e); return (int32_t)k;
}

/* ---- the news of the system about its devices ---- */
typedef struct {
    IMMNotificationClient base; LONG refs; uint32_t gate; bool speaker, microphone;   /* whether the preferred one of a kind is in use */
    IMMDeviceEnumerator *all; IAudioClient *play, *record, *all_play; IAudioRenderClient *render; IAudioCaptureClient *capture, *all_heard; HANDLE due[2], stop, thread; UINT32 room; uint32_t channels; float scratch[GAB_SOUND_SLICE];
} unit;
static void gone(unit *u) { gab_sound *s = gab_sound_enter(u->gate); if (s) { atomic_store(&s->gone, true); gab_signal_give(&s->ticked); gab_sound_leave(u->gate); } }
static HRESULT STDMETHODCALLTYPE n_query(IMMNotificationClient *n, REFIID id, void **out) { if (!IsEqualIID(id, &IID_IUnknown) && !IsEqualIID(id, &IID_IMMNotificationClient)) { *out = NULL; return E_NOINTERFACE; } *out = n; InterlockedIncrement(&((unit *)n)->refs); return S_OK; }
static ULONG STDMETHODCALLTYPE n_add(IMMNotificationClient *n) { return (ULONG)InterlockedIncrement(&((unit *)n)->refs); }
static ULONG STDMETHODCALLTYPE n_release(IMMNotificationClient *n) { LONG left = InterlockedDecrement(&((unit *)n)->refs); if (!left) free(n); return (ULONG)left; }
static HRESULT STDMETHODCALLTYPE n_state(IMMNotificationClient *n, LPCWSTR id, DWORD state) { (void)n; (void)id; (void)state; return S_OK; }
static HRESULT STDMETHODCALLTYPE n_added(IMMNotificationClient *n, LPCWSTR id) { (void)n; (void)id; return S_OK; }
static HRESULT STDMETHODCALLTYPE n_removed(IMMNotificationClient *n, LPCWSTR id) { (void)n; (void)id; return S_OK; }
static HRESULT STDMETHODCALLTYPE n_default(IMMNotificationClient *n, EDataFlow flow, ERole role, LPCWSTR id) { (void)id; unit *u = (unit *)n; if (role == eConsole && ((flow == eRender && u->speaker) || (flow == eCapture && u->microphone))) gone(u); return S_OK; }
static HRESULT STDMETHODCALLTYPE n_value(IMMNotificationClient *n, LPCWSTR id, const PROPERTYKEY key) { (void)n; (void)id; (void)key; return S_OK; }
static IMMNotificationClientVtbl hears = { n_query, n_add, n_release, n_state, n_added, n_removed, n_default, n_value };

/* ---- the thread of the device ---- */
static bool serve(unit *u) {
    uint64_t began = gab_now_ns(); gab_sound *s = gab_sound_enter(u->gate); HRESULT rc = S_OK; UINT32 waits = 0, frames; BYTE *pcm; DWORD flags; bool silent = true;
    if (SUCCEEDED(rc = IAudioClient_GetCurrentPadding(u->play, &waits)) && (frames = u->room - waits) > 0) {
        if (frames > GAB_SOUND_SLICE) frames = GAB_SOUND_SLICE;
        if (SUCCEEDED(rc = IAudioRenderClient_GetBuffer(u->render, frames, &pcm))) {
            if (s) gab_sound_render(s, (float *)pcm, frames, &silent);
            rc = IAudioRenderClient_ReleaseBuffer(u->render, frames, silent ? AUDCLNT_BUFFERFLAGS_SILENT : 0);
        }
    }
    while (SUCCEEDED(rc) && u->all_heard && (rc = IAudioCaptureClient_GetBuffer(u->all_heard, &pcm, &frames, &flags, NULL, NULL)) == S_OK) {
        if (s) for (UINT32 at = 0; at < frames;) { uint32_t k = frames - at > GAB_SOUND_SLICE ? GAB_SOUND_SLICE : frames - at; gab_sound_plays(s, flags & AUDCLNT_BUFFERFLAGS_SILENT ? u->scratch : (const float *)pcm + at, k); at += k; }
        rc = IAudioCaptureClient_ReleaseBuffer(u->all_heard, frames);
    }
    while (SUCCEEDED(rc) && u->capture && (rc = IAudioCaptureClient_GetBuffer(u->capture, &pcm, &frames, &flags, NULL, NULL)) == S_OK) {
        const float *in = (const float *)pcm;
        if (s) for (UINT32 at = 0; at < frames;) { uint32_t k = frames - at > GAB_SOUND_SLICE ? GAB_SOUND_SLICE : frames - at; gab_sound_captured(s, flags & AUDCLNT_BUFFERFLAGS_SILENT ? u->scratch : in + at, k); at += k; }
        rc = IAudioCaptureClient_ReleaseBuffer(u->capture, frames);
    }
    if (s) { gab_sound_ticked(s, began); gab_sound_leave(u->gate); }
    if (FAILED(rc)) gone(u);
    return SUCCEEDED(rc);
}
static DWORD WINAPI io(void *p) {
    unit *u = p; DWORD task = 0; CoInitializeEx(NULL, COINIT_MULTITHREADED); HANDLE fast = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task);
    HANDLE all[3] = { u->stop, u->due[0], u->due[1] }; DWORD n = u->record ? 3 : 2;
    while (WaitForMultipleObjects(n, all, FALSE, 2000) != WAIT_OBJECT_0) if (!serve(u)) { WaitForSingleObject(u->stop, INFINITE); break; }
    if (fast) AvRevertMmThreadCharacteristics(fast);
    CoUninitialize(); return 0;
}
bool gab_is_realtime(void) { return GetThreadPriority(GetCurrentThread()) > THREAD_PRIORITY_NORMAL; }

/* ---- opening and closing ---- */
static int32_t why(HRESULT rc) { return rc == E_ACCESSDENIED ? GAB_DENIED : rc == AUDCLNT_E_DEVICE_INVALIDATED || rc == HRESULT_FROM_WIN32(ERROR_NOT_FOUND) || rc == AUDCLNT_E_ENDPOINT_CREATE_FAILED ? GAB_NO_DEVICE : GAB_NOT_SUPPORTED; }
static bool can_raw(IMMDevice *d) {
    IPropertyStore *about = NULL; PROPVARIANT v; PropVariantInit(&v); bool can = SUCCEEDED(IMMDevice_OpenPropertyStore(d, STGM_READ, &about)) && SUCCEEDED(IPropertyStore_GetValue(about, &GAB_RAW_CAN, &v)) && v.vt == VT_BOOL && v.boolVal;
    PropVariantClear(&v); DROP(about); return can;
}
static HRESULT open_one(unit *u, uint32_t id, EDataFlow flow, uint32_t channels, uint32_t frames, bool *bare, HANDLE due, IAudioClient **out) {
    IMMDevice *d = NULL; HRESULT rc = id ? id <= named ? IMMDeviceEnumerator_GetDevice(u->all, names[id - 1], &d) : E_INVALIDARG : IMMDeviceEnumerator_GetDefaultAudioEndpoint(u->all, flow, eConsole, &d); if (FAILED(rc)) return rc;
    WAVEFORMATEX f = { WAVE_FORMAT_IEEE_FLOAT, (WORD)channels, RATE, RATE * channels * 4, (WORD)(channels * 4), 32, 0 };
    for (int plain = *bare && can_raw(d) ? 0 : 1; plain < 2; plain++) {
        IAudioClient2 *more = NULL; if (FAILED(rc = IMMDevice_Activate(d, &IID_IAudioClient, CLSCTX_ALL, NULL, (void **)out))) break;
        if (SUCCEEDED(IAudioClient_QueryInterface(*out, &IID_IAudioClient2, (void **)&more))) {
            AudioClientProperties how = { sizeof how, FALSE, AudioCategory_Other, plain ? AUDCLNT_STREAMOPTIONS_NONE : AUDCLNT_STREAMOPTIONS_RAW }; IAudioClient2_SetClientProperties(more, &how); DROP(more);
        }
        /* Without an event it listens to what the loudspeaker plays. */
        rc = IAudioClient_Initialize(*out, AUDCLNT_SHAREMODE_SHARED, due ? FLAGS : (FLAGS & ~AUDCLNT_STREAMFLAGS_EVENTCALLBACK) | AUDCLNT_STREAMFLAGS_LOOPBACK, (REFERENCE_TIME)frames * (due ? 2 : 10) * 10000000 / RATE, 0, &f, NULL);
        if (SUCCEEDED(rc) && due) rc = IAudioClient_SetEventHandle(*out, due);
        *bare = !plain; if (SUCCEEDED(rc)) break;
        DROP(*out);
    }
    DROP(d); return rc;
}
static void w_stop(gab_sound *s) {
    unit *u = s->unit; if (!u->thread) return;
    SetEvent(u->stop); WaitForSingleObject(u->thread, INFINITE); CloseHandle(u->thread); u->thread = NULL; IAudioClient_Stop(u->play); if (u->record) IAudioClient_Stop(u->record); if (u->all_play) IAudioClient_Stop(u->all_play);
}
static int32_t w_start(gab_sound *s) {
    unit *u = s->unit; u->thread = CreateThread(NULL, 0, io, u, 0, NULL); if (!u->thread) return (int32_t)GetLastError();
    HRESULT rc = IAudioClient_Start(u->play); if (SUCCEEDED(rc) && u->all_play) rc = IAudioClient_Start(u->all_play); if (SUCCEEDED(rc) && u->record) rc = IAudioClient_Start(u->record);
    if (FAILED(rc)) { w_stop(s); return (int32_t)rc; }
    return 0;
}
static void w_dispose(gab_sound *s) {
    unit *u = s->unit; if (u->all) { IMMDeviceEnumerator_UnregisterEndpointNotificationCallback(u->all, &u->base); DROP(u->all); }
    DROP(u->render); DROP(u->capture); DROP(u->play); DROP(u->record); DROP(u->all_heard); DROP(u->all_play);
    HANDLE all[3] = { u->due[0], u->due[1], u->stop }; for (int i = 0; i < 3; i++) if (all[i]) CloseHandle(all[i]);
    s->unit = NULL; n_release(&u->base);
}
/* Windows turns other programs down while a call runs, unless the call says no. */
static void keep_others(IAudioClient *play) {
    IAudioSessionControl *c = NULL; IAudioSessionControl2 *more = NULL;
    if (SUCCEEDED(IAudioClient_GetService(play, &IID_IAudioSessionControl, (void **)&c)) && SUCCEEDED(IAudioSessionControl_QueryInterface(c, &IID_IAudioSessionControl2, (void **)&more))) IAudioSessionControl2_SetDuckingPreference(more, TRUE);
    DROP(more); DROP(c);
}
static int32_t w_open(gab_sound *s, int32_t *system_error) {
    const gab_sound_config *c = &s->config; bool voice = c->mode == GAB_SOUND_VOICE; unit *u = calloc(1, sizeof *u); if (!u) return GAB_NO_MEMORY;
    u->base.lpVtbl = &hears; u->refs = 1; u->gate = s->gate; u->channels = c->out_channels; u->speaker = !c->speaker; u->microphone = voice && !c->microphone; s->unit = u;
    u->due[0] = CreateEventW(NULL, FALSE, FALSE, NULL); u->due[1] = CreateEventW(NULL, FALSE, FALSE, NULL); u->stop = CreateEventW(NULL, TRUE, FALSE, NULL);
    HRESULT rc = u->due[0] && u->due[1] && u->stop ? enumerator(&u->all) : E_OUTOFMEMORY; WAVEFORMATEX *mix = NULL; REFERENCE_TIME late = 0; bool no = false, bare = c->bare;
    if (SUCCEEDED(rc)) rc = open_one(u, c->speaker, eRender, c->out_channels, c->callback_frames, &no, u->due[0], &u->play);
    if (SUCCEEDED(rc)) rc = IAudioClient_GetService(u->play, &IID_IAudioRenderClient, (void **)&u->render);
    if (SUCCEEDED(rc)) rc = IAudioClient_GetBufferSize(u->play, &u->room);
    if (SUCCEEDED(rc)) keep_others(u->play);
    if (SUCCEEDED(rc) && voice) rc = open_one(u, c->microphone, eCapture, 1, c->callback_frames, &bare, u->due[1], &u->record);
    if (SUCCEEDED(rc) && voice) rc = IAudioClient_GetService(u->record, &IID_IAudioCaptureClient, (void **)&u->capture);
    if (SUCCEEDED(rc)) rc = IMMDeviceEnumerator_RegisterEndpointNotificationCallback(u->all, &u->base);
    if (FAILED(rc)) { *system_error = (int32_t)rc; w_dispose(s); return why(rc); }
    s->bare = voice && bare; no = false;
    /* Without it the echo of our own sound is taken out, as always. */
    if (s->heard.data && c->all_echo) {
        if (SUCCEEDED(open_one(u, c->speaker, eRender, 1, c->callback_frames, &no, NULL, &u->all_play)) && SUCCEEDED(IAudioClient_GetService(u->all_play, &IID_IAudioCaptureClient, (void **)&u->all_heard))) atomic_store(&s->hears_all, true);
        else DROP(u->all_play);
    }
    if (SUCCEEDED(IAudioClient_GetMixFormat(u->play, &mix))) { s->device_rate = mix->nSamplesPerSec; CoTaskMemFree(mix); }
    s->device_frames = u->room; if (SUCCEEDED(IAudioClient_GetStreamLatency(u->play, &late))) s->latency_frames = (uint32_t)(late * RATE / 10000000);
    return GAB_OK;
}
const gab_sound_driver gab_system_sound = { w_open, w_start, w_stop, w_dispose, w_list, false };
uint32_t gab_sound_can(void) { return GAB_CAN_BARE | GAB_CAN_ALL_ECHO; }
