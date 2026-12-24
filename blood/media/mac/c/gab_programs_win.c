/* The audio sessions of Windows: one for each program and device, with one volume. What programs play comes from the
 * "process loopback" of Windows 10 2004 and later, which takes the sound of a process and those it started. */
#define INITGUID
#include "gab_mix.h"
#include "gab_programs.h"
#include "gab_win.h"
#include <audioclient.h>
#include <audiopolicy.h>
#include <mmdeviceapi.h>
#include <stdio.h>
#include <tlhelp32.h>

/* ---- who runs ---- */
typedef struct { DWORD process, parent; } born;
typedef struct { born *all; size_t n; } family;
static family look_around(void) {
    family f = { NULL, 0 }; size_t cap = 0; HANDLE h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0); if (h == INVALID_HANDLE_VALUE) return f;
    PROCESSENTRY32W e = { .dwSize = sizeof e };
    for (BOOL more = Process32FirstW(h, &e); more; more = Process32NextW(h, &e)) {
        if (f.n == cap) { born *all = realloc(f.all, (cap = cap ? cap * 2 : 256) * sizeof *all); if (!all) break; f.all = all; }
        f.all[f.n++] = (born){ e.th32ProcessID, e.th32ParentProcessID };
    }
    CloseHandle(h); return f;
}
static DWORD parent_of(const family *f, DWORD process) { for (size_t i = 0; i < f->n; i++) if (f->all[i].process == process) return f->all[i].parent == process ? 0 : f->all[i].parent; return 0; }
static bool within(const family *f, DWORD process, DWORD root) { for (int deep = 0; process && deep < 64; deep++, process = parent_of(f, process)) if (process == root) return true; return false; }
/* Ours and those we started, and also whoever started us: the call is in their sound, and Windows takes no part out. */
static bool is_ours(const family *f, DWORD process) { DWORD us = GetCurrentProcessId(); return within(f, process, us) || within(f, us, process); }

/* ---- sessions ---- */
typedef bool each(void *of, IAudioSessionControl2 *c, DWORD process);    /* false to stop */
static bool sessions(each *what, void *of) {
    IMMDeviceEnumerator *e = NULL; IMMDeviceCollection *devices = NULL; UINT n = 0; bool goes = true; gab_com();
    HRESULT rc = CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &IID_IMMDeviceEnumerator, (void **)&e);
    if (SUCCEEDED(rc)) rc = IMMDeviceEnumerator_EnumAudioEndpoints(e, eRender, DEVICE_STATE_ACTIVE, &devices);
    if (SUCCEEDED(rc)) rc = IMMDeviceCollection_GetCount(devices, &n);
    for (UINT i = 0; i < n && goes; i++) {
        IMMDevice *d = NULL; IAudioSessionManager2 *m = NULL; IAudioSessionEnumerator *all = NULL; int count = 0;
        if (SUCCEEDED(IMMDeviceCollection_Item(devices, i, &d)) && SUCCEEDED(IMMDevice_Activate(d, &IID_IAudioSessionManager2, CLSCTX_ALL, NULL, (void **)&m)) && SUCCEEDED(IAudioSessionManager2_GetSessionEnumerator(m, &all))) IAudioSessionEnumerator_GetCount(all, &count);
        for (int k = 0; k < count && goes; k++) {
            IAudioSessionControl *c = NULL; IAudioSessionControl2 *more = NULL; AudioSessionState state = AudioSessionStateExpired; DWORD process = 0;
            /* A session of several processes answers with a success that is not S_OK. */
            if (SUCCEEDED(IAudioSessionEnumerator_GetSession(all, k, &c)) && SUCCEEDED(IAudioSessionControl_QueryInterface(c, &IID_IAudioSessionControl2, (void **)&more)) && IAudioSessionControl2_IsSystemSoundsSession(more) != S_OK
                && SUCCEEDED(IAudioSessionControl2_GetState(more, &state)) && state != AudioSessionStateExpired && IAudioSessionControl2_GetProcessId(more, &process) == S_OK && process) goes = what(of, more, process);
            DROP(more); DROP(c);
        }
        DROP(all); DROP(m); DROP(d);
    }
    DROP(devices); DROP(e); return SUCCEEDED(rc);
}

/* ---- volumes ---- */
#define MOST 128
typedef struct { uint32_t id; WCHAR *instance; ISimpleAudioVolume *volume; IAudioSessionControl2 *session; } held;
static gab_mutex lock = GAB_MUTEX_INIT; static held all[MOST]; static size_t holds; static uint32_t last;
typedef struct { family f; gab_program *out; size_t n; held now[MOST]; } job;
static void forget(held *h, size_t n) { for (size_t i = 0; i < n; i++) { CoTaskMemFree(h[i].instance); DROP(h[i].volume); DROP(h[i].session); } }
/* Windows gives the volume back to the next session with this name, which holds the path of the program. */
static void kept_as(IAudioSessionControl2 *c, char *out, size_t cap) {
    WCHAR *text = NULL; uint64_t print = 0xcbf29ce484222325u; if (FAILED(IAudioSessionControl2_GetSessionIdentifier(c, &text)) || !text) { out[0] = 0; return; }
    for (WCHAR *p = text; *p; p++) print = (print ^ *p) * 0x100000001b3u;
    snprintf(out, cap, "%016llx", (unsigned long long)print); CoTaskMemFree(text);
}
static bool on_session(void *of, IAudioSessionControl2 *c, DWORD process) {
    job *j = of; if (j->n == MOST) return false;
    gab_program p = { .channels = 1 }; held *h = &j->now[j->n]; *h = (held){ 0 };
    if (is_ours(&j->f, process) || !gab_program_of(process, p.app, sizeof p.app, p.name, sizeof p.name)) return true;
    WCHAR *shown = NULL; if (SUCCEEDED(IAudioSessionControl2_GetDisplayName(c, &shown)) && shown && shown[0] && shown[0] != L'@') gab_utf8(shown, p.name, sizeof p.name);
    CoTaskMemFree(shown); kept_as(c, p.kept, sizeof p.kept);
    if (FAILED(IAudioSessionControl2_GetSessionInstanceIdentifier(c, &h->instance)) || FAILED(IAudioSessionControl2_QueryInterface(c, &IID_ISimpleAudioVolume, (void **)&h->volume)) || FAILED(ISimpleAudioVolume_GetMasterVolume(h->volume, &p.volumes[0]))) { forget(h, 1); return true; }
    h->session = c; IAudioSessionControl2_AddRef(c);
    for (size_t i = 0; i < holds; i++) if (!wcscmp(all[i].instance, h->instance)) h->id = all[i].id;
    if (!h->id) h->id = ++last;
    p.id = h->id; j->out[j->n++] = p; return true;
}
int32_t gab_programs_list(gab_program *out, size_t n) {
    job *j = calloc(1, sizeof *j); gab_program *found = calloc(MOST, sizeof *found); if (!j || !found) { free(j); free(found); return GAB_NO_MEMORY; }
    j->f = look_around(); j->out = found; gab_mutex_take(&lock); bool ok = sessions(on_session, j);
    forget(all, holds); memcpy(all, j->now, sizeof all); holds = j->n; gab_mutex_give(&lock);
    size_t k = j->n < n ? j->n : n; memcpy(out, found, k * sizeof *out); free(j->f.all); free(j); free(found); return ok ? (int32_t)k : GAB_NOT_SUPPORTED;
}
/* Under the lock. A session that is over keeps its last volume and would take a new one for the next. */
static held *session_of(uint32_t id) {
    gab_com(); for (size_t i = 0; i < holds; i++) if (all[i].id == id) { AudioSessionState s = AudioSessionStateExpired; return SUCCEEDED(IAudioSessionControl2_GetState(all[i].session, &s)) && s != AudioSessionStateExpired ? &all[i] : NULL; }
    return NULL;
}
int32_t gab_programs_volume(uint32_t id, float *volumes, size_t n) {
    gab_mutex_take(&lock); held *h = session_of(id); int32_t rc = h && n && SUCCEEDED(ISimpleAudioVolume_GetMasterVolume(h->volume, volumes)) ? 1 : GAB_NO_DEVICE; gab_mutex_give(&lock); return rc;
}
int32_t gab_programs_set(uint32_t id, const float *volumes, size_t n) {
    if (n != 1) return GAB_BAD_ARGUMENT;
    gab_mutex_take(&lock); held *h = session_of(id); int32_t rc = h && SUCCEEDED(ISimpleAudioVolume_SetMasterVolume(h->volume, volumes[0] > 1 ? 1 : volumes[0], NULL)) ? GAB_OK : GAB_NO_DEVICE; gab_mutex_give(&lock); return rc;
}
void gab_programs_rest(void) { gab_mutex_take(&lock); gab_com(); forget(all, holds); holds = 0; gab_mutex_give(&lock); }

/* ---- what they play ---- */
/* audioclientactivationparams.h, which mingw-w64 does not have */
typedef struct { int32_t kind; DWORD process; int32_t without; } loopback_params;
#define PROCESS_LOOPBACK 1
#define LOOPBACK_DEVICE L"VAD\\Process_Loopback"
typedef HRESULT (WINAPI *activate_fn)(LPCWSTR, REFIID, PROPVARIANT *, IActivateAudioInterfaceCompletionHandler *, IActivateAudioInterfaceAsyncOperation **);
DEFINE_GUID(GAB_IID_IAgileObject, 0x94ea2b94, 0xe9cc, 0x49e0, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90);

typedef struct { IActivateAudioInterfaceCompletionHandler base; LONG refs; HANDLE done; } waiter;
static HRESULT STDMETHODCALLTYPE w_query(IActivateAudioInterfaceCompletionHandler *w, REFIID id, void **out) {
    if (!IsEqualIID(id, &IID_IUnknown) && !IsEqualIID(id, &IID_IActivateAudioInterfaceCompletionHandler) && !IsEqualIID(id, &GAB_IID_IAgileObject)) { *out = NULL; return E_NOINTERFACE; }
    *out = w; InterlockedIncrement(&((waiter *)w)->refs); return S_OK;
}
static ULONG STDMETHODCALLTYPE w_add(IActivateAudioInterfaceCompletionHandler *w) { return (ULONG)InterlockedIncrement(&((waiter *)w)->refs); }
static ULONG STDMETHODCALLTYPE w_release(IActivateAudioInterfaceCompletionHandler *w) { LONG left = InterlockedDecrement(&((waiter *)w)->refs); if (!left) { CloseHandle(((waiter *)w)->done); free(w); } return (ULONG)left; }
static HRESULT STDMETHODCALLTYPE w_done(IActivateAudioInterfaceCompletionHandler *w, IActivateAudioInterfaceAsyncOperation *op) { (void)op; SetEvent(((waiter *)w)->done); return S_OK; }
static IActivateAudioInterfaceCompletionHandlerVtbl waits = { w_query, w_add, w_release, w_done };

typedef struct { DWORD process; HANDLE alive; IAudioClient *client; IAudioCaptureClient *capture; } heard;
struct gab_programs_sound { char app[128]; heard of[GAB_MIX_MOST]; gab_mix mix; HANDLE stop, tried, thread; bool works; };
static void let_go(heard *h) { if (h->client) IAudioClient_Stop(h->client); DROP(h->capture); DROP(h->client); if (h->alive) CloseHandle(h->alive); *h = (heard){ 0 }; }
/* The sound of this process and those it started, or of all others. */
static bool listen_to(heard *h, DWORD process, bool without) {
    activate_fn activate = (activate_fn)(void *)GetProcAddress(LoadLibraryW(L"mmdevapi.dll"), "ActivateAudioInterfaceAsync"); if (!activate) return false;
    loopback_params how = { PROCESS_LOOPBACK, process, without }; PROPVARIANT v = { 0 }; v.vt = VT_BLOB; v.blob.cbSize = sizeof how; v.blob.pBlobData = (BYTE *)&how;
    waiter *w = calloc(1, sizeof *w); if (!w) return false;
    w->base.lpVtbl = &waits; w->refs = 1; w->done = CreateEventW(NULL, TRUE, FALSE, NULL);
    IActivateAudioInterfaceAsyncOperation *op = NULL; IUnknown *got = NULL; HRESULT rc = activate(LOOPBACK_DEVICE, &IID_IAudioClient, &v, &w->base, &op), result = E_FAIL;
    if (SUCCEEDED(rc) && WaitForSingleObject(w->done, 10000) != WAIT_OBJECT_0) rc = E_FAIL;
    if (SUCCEEDED(rc)) rc = IActivateAudioInterfaceAsyncOperation_GetActivateResult(op, &result, &got);
    if (SUCCEEDED(rc)) rc = result;
    if (SUCCEEDED(rc)) rc = IUnknown_QueryInterface(got, &IID_IAudioClient, (void **)&h->client);
    DROP(got); DROP(op); w_release(&w->base);
    WAVEFORMATEX f = { WAVE_FORMAT_IEEE_FLOAT, 2, GAB_MIX_RATE, GAB_MIX_RATE * 8, 8, 32, 0 };
    if (SUCCEEDED(rc)) rc = IAudioClient_Initialize(h->client, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, 2000000, 0, &f, NULL);
    if (SUCCEEDED(rc)) rc = IAudioClient_GetService(h->client, &IID_IAudioCaptureClient, (void **)&h->capture);
    if (SUCCEEDED(rc)) rc = IAudioClient_Start(h->client);
    if (FAILED(rc)) { let_go(h); return false; }
    h->process = process; h->alive = without ? NULL : OpenProcess(SYNCHRONIZE, FALSE, process); return true;
}
typedef struct { gab_programs_sound *s; family f; } search;
static bool on_player(void *of, IAudioSessionControl2 *c, DWORD process) {
    (void)c; search *x = of; gab_programs_sound *s = x->s; char app[128], name[112];
    if (is_ours(&x->f, process) || !gab_program_of(process, app, sizeof app, name, sizeof name) || strcmp(app, s->app)) return true;
    int free_one = -1;
    for (int i = 0; i < GAB_MIX_MOST; i++) if (s->of[i].client) { if (within(&x->f, process, s->of[i].process)) return true; } else if (free_one < 0) free_one = i;
    if (free_one >= 0 && gab_mix_use(&s->mix, (uint32_t)free_one)) listen_to(&s->of[free_one], process, false);
    return true;
}
static void find(gab_programs_sound *s) {
    for (int i = 0; i < GAB_MIX_MOST; i++) if (s->of[i].alive && WaitForSingleObject(s->of[i].alive, 0) == WAIT_OBJECT_0) let_go(&s->of[i]);
    if (!s->app[0]) { if (!s->of[0].client && gab_mix_use(&s->mix, 0)) s->works = listen_to(&s->of[0], GetCurrentProcessId(), true); return; }
    search x = { s, look_around() }; s->works = sessions(on_player, &x); free(x.f.all);
}
static void drain(gab_programs_sound *s, uint32_t i) {
    heard *h = &s->of[i]; BYTE *pcm; UINT32 frames; DWORD flags; HRESULT rc; static const float silence[2 * 480];
    while ((rc = IAudioCaptureClient_GetBuffer(h->capture, &pcm, &frames, &flags, NULL, NULL)) == S_OK) {
        if (!(flags & AUDCLNT_BUFFERFLAGS_SILENT)) gab_mix_push(&s->mix, i, (const float *)pcm, frames * 2);
        else for (UINT32 at = 0; at < frames; at += 480) gab_mix_push(&s->mix, i, silence, 2 * (frames - at > 480 ? 480 : frames - at));
        IAudioCaptureClient_ReleaseBuffer(h->capture, frames);
    }
    if (FAILED(rc)) let_go(h);
}
static DWORD WINAPI hear(void *p) {
    gab_programs_sound *s = p; gab_com();
    for (uint32_t round = 0; !round || WaitForSingleObject(s->stop, 10) == WAIT_TIMEOUT; round++) {
        /* Programs that start later are heard, too. */
        if (round % 100 == 0) { find(s); if (!round) SetEvent(s->tried); }
        for (uint32_t i = 0; i < GAB_MIX_MOST; i++) if (s->of[i].client) drain(s, i);
    }
    for (int i = 0; i < GAB_MIX_MOST; i++) if (s->of[i].client) let_go(&s->of[i]);
    return 0;
}
gab_programs_sound *gab_programs_listen(const char *app) {
    gab_programs_sound *s = calloc(1, sizeof *s); if (!s) return NULL;
    if (app) snprintf(s->app, sizeof s->app, "%s", app);
    s->mix.since = gab_now_ns(); s->stop = CreateEventW(NULL, TRUE, FALSE, NULL); s->tried = CreateEventW(NULL, TRUE, FALSE, NULL); s->thread = CreateThread(NULL, 0, hear, s, 0, NULL);
    if (s->thread) { WaitForSingleObject(s->tried, 12000); if (s->works) return s; }
    gab_programs_close(s); return NULL;
}
int32_t gab_programs_read(gab_programs_sound *s, float *out, size_t n) { return s ? gab_mix_read(&s->mix, out, n) : 0; }
void gab_programs_close(gab_programs_sound *s) {
    if (!s) return;
    if (s->thread) { SetEvent(s->stop); WaitForSingleObject(s->thread, INFINITE); CloseHandle(s->thread); }
    CloseHandle(s->stop); CloseHandle(s->tried); gab_mix_free(&s->mix); free(s);
}
