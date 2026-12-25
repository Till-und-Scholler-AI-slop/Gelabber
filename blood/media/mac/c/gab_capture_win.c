/* Cameras through Media Foundation, screens and windows through Windows.Graphics.Capture of Windows 10 1903 and later, which
 * draws the pointer into the picture. Each capture has a thread that brings the pictures into the size that was asked for. */
#include "gab_media_win.h"
#include "gab_programs.h"
#include <d3d11.h>
#include <dwmapi.h>
#include <inspectable.h>
#include <stdio.h>
#include <windows.graphics.capture.interop.h>

static gab_table captures = GAB_TABLE_INIT(6);

/* ---- cameras ---- */
int32_t gab_sound_devices(gab_device *out, size_t n);
typedef bool each(void *of, IMFActivate *a, uint32_t id, const WCHAR *link);   /* false to stop */
static void cameras(each *what, void *of) {
    IMFAttributes *kind = NULL; IMFActivate **all = NULL; UINT32 n = 0; bool goes = true; if (!gab_mf_ready() || FAILED(gab_mf.MFCreateAttributes(&kind, 1))) return;
    IMFAttributes_SetGUID(kind, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID);
    if (FAILED(gab_mf.MFEnumDeviceSources(kind, &all, &n))) n = 0;
    for (UINT32 i = 0; i < n; i++) {
        WCHAR *link = NULL; UINT32 len;
        if (goes && SUCCEEDED(IMFActivate_GetAllocatedString(all[i], &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, &link, &len))) goes = what(of, all[i], gab_name_put(link), link);
        CoTaskMemFree(link); IMFActivate_Release(all[i]);
    }
    CoTaskMemFree(all); DROP(kind);
}
typedef struct { gab_device *out; size_t n, k; } listing;
static bool on_camera(void *of, IMFActivate *a, uint32_t id, const WCHAR *link) {
    listing *l = of; if (l->k == l->n || !id) return false;
    gab_device *d = &l->out[l->k]; WCHAR *name = NULL; UINT32 len; *d = (gab_device){ .id = id, .kind = GAB_CAMERA, .preferred = !l->k };
    if (SUCCEEDED(IMFActivate_GetAllocatedString(a, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &name, &len))) gab_utf8(name, d->name, sizeof d->name);
    CoTaskMemFree(name); gab_utf8(link, d->key, sizeof d->key); l->k++; return true;
}
int32_t gab_device_list(gab_device *out, size_t n) {
    int32_t sounds = gab_sound_devices(out, n); if (sounds < 0) sounds = 0;
    listing l = { out + sounds, n - (size_t)sounds, 0 }; cameras(on_camera, &l); return sounds + (int32_t)l.k;
}

/* ---- what the headers of mingw-w64 do not have ---- */
typedef struct { INT32 w, h; } size32;
#define BGRA8 87
#define BASE(T) HRESULT (STDMETHODCALLTYPE *QueryInterface)(T *, REFIID, void **); ULONG (STDMETHODCALLTYPE *AddRef)(T *); ULONG (STDMETHODCALLTYPE *Release)(T *); void *GetIids, *GetRuntimeClassName, *GetTrustLevel;
#define CALL HRESULT (STDMETHODCALLTYPE *
typedef struct item { const struct { BASE(struct item) void *get_DisplayName; CALL get_Size)(struct item *, size32 *); } *lpVtbl; } item;
typedef struct frame { const struct { BASE(struct frame) CALL get_Surface)(struct frame *, IUnknown **); void *get_SystemRelativeTime; CALL get_ContentSize)(struct frame *, size32 *); } *lpVtbl; } frame;
typedef struct session { const struct { BASE(struct session) CALL StartCapture)(struct session *); } *lpVtbl; } session;
typedef struct pool { const struct { BASE(struct pool) CALL Recreate)(struct pool *, IUnknown *, INT32, INT32, size32); CALL TryGetNextFrame)(struct pool *, frame **); void *add, *remove; CALL CreateCaptureSession)(struct pool *, item *, session **); } *lpVtbl; } pool;
typedef struct pools { const struct { BASE(struct pools) CALL CreateFreeThreaded)(struct pools *, IUnknown *, INT32, INT32, size32, pool **); } *lpVtbl; } pools;
typedef struct closable { const struct { BASE(struct closable) CALL Close)(struct closable *); } *lpVtbl; } closable;
typedef struct access { const struct { HRESULT (STDMETHODCALLTYPE *QueryInterface)(struct access *, REFIID, void **); ULONG (STDMETHODCALLTYPE *AddRef)(struct access *); ULONG (STDMETHODCALLTYPE *Release)(struct access *); CALL GetInterface)(struct access *, REFIID, void **); } *lpVtbl; } access;
DEFINE_GUID(IS_ITEM, 0x79c3f95b, 0x31f7, 0x4ec2, 0xa4, 0x64, 0x63, 0x2e, 0xf5, 0xd3, 0x07, 0x60);
DEFINE_GUID(IS_POOLS, 0x589b103f, 0x6bbc, 0x5df5, 0xa9, 0x91, 0x02, 0xe2, 0x8b, 0x3b, 0x66, 0xd5);
DEFINE_GUID(IS_CLOSABLE, 0x30d5a829, 0x7fa4, 0x4026, 0x83, 0xbb, 0xd7, 0x5b, 0xae, 0x4e, 0xa9, 0x9e);
DEFINE_GUID(IS_ACCESS, 0xa9b3d012, 0x3df2, 0x4ee3, 0xb8, 0xd1, 0x86, 0x95, 0xf4, 0x57, 0xd3, 0xc1);

/* Looked up while the program runs, as older systems do not have them. */
static struct {
    HRESULT (WINAPI *factory)(HSTRING, REFIID, void **); HRESULT (WINAPI *text)(const WCHAR *, UINT32, HSTRING *); HRESULT (WINAPI *drop)(HSTRING);
    HRESULT (WINAPI *device)(IDXGIAdapter *, D3D_DRIVER_TYPE, HMODULE, UINT, const D3D_FEATURE_LEVEL *, UINT, UINT, ID3D11Device **, D3D_FEATURE_LEVEL *, ID3D11DeviceContext **); HRESULT (WINAPI *wrap)(IUnknown *, IUnknown **);
    HRESULT (WINAPI *look)(HWND, DWORD, void *, DWORD);
} os;
static BOOL CALLBACK os_load(PINIT_ONCE once, PVOID with, PVOID *out) {
    (void)once; (void)with; (void)out; HMODULE com = LoadLibraryW(L"combase.dll"), d3d = LoadLibraryW(L"d3d11.dll"), dwm = LoadLibraryW(L"dwmapi.dll"); if (!com || !d3d || !dwm) return FALSE;
#define GET(where, field, name) if (!(os.field = (__typeof__(os.field))(void *)GetProcAddress(where, name))) return FALSE;
    GET(com, factory, "RoGetActivationFactory") GET(com, text, "WindowsCreateString") GET(com, drop, "WindowsDeleteString") GET(d3d, device, "D3D11CreateDevice") GET(d3d, wrap, "CreateDirect3D11DeviceFromDXGIDevice") GET(dwm, look, "DwmGetWindowAttribute")
    return TRUE;
}
static bool os_ready(void) { static INIT_ONCE once = INIT_ONCE_STATIC_INIT; static _Atomic int state; gab_com(); if (!atomic_load(&state)) atomic_store(&state, InitOnceExecuteOnce(&once, os_load, NULL, NULL) ? 1 : 2); return atomic_load(&state) == 1; }
static void *factory(const WCHAR *name, REFIID id) { HSTRING s; void *got = NULL; if (!os_ready() || FAILED(os.text(name, (UINT32)wcslen(name), &s))) return NULL; if (FAILED(os.factory(s, id, &got))) got = NULL; os.drop(s); return got; }
static IGraphicsCaptureItemInterop *items(void) { return factory(L"Windows.Graphics.Capture.GraphicsCaptureItem", &IID_IGraphicsCaptureItemInterop); }

/* ---- screens and windows ---- */
int32_t gab_screen_allowed(void) { return 1; }
int32_t gab_ask_for(uint32_t what) { (void)what; return 0; }
/* The list is ours, in a dialog of ours: the one of Windows does not say which program a window belongs to. */
int32_t gab_screen_pick(gab_source *out) { (void)out; return GAB_NOT_SUPPORTED; }
void gab_screen_pick_end(void) {}
typedef struct { gab_source *out; size_t n, k; uint32_t which, screens; } sources;
static BOOL CALLBACK on_screen(HMONITOR m, HDC dc, LPRECT r, LPARAM of) {
    (void)dc; sources *s = (sources *)of; if (s->k == s->n) return FALSE;
    gab_source *o = &s->out[s->k++]; *o = (gab_source){ .id = (uint32_t)(uintptr_t)m, .kind = 0, .width = (uint32_t)(r->right - r->left), .height = (uint32_t)(r->bottom - r->top) };
    snprintf(o->title, sizeof o->title, "Display %u", ++s->screens); return TRUE;
}
static bool bounds(HWND w, RECT *r) { return (os_ready() && SUCCEEDED(os.look(w, DWMWA_EXTENDED_FRAME_BOUNDS, r, sizeof *r))) || GetWindowRect(w, r); }
static BOOL CALLBACK on_window(HWND w, LPARAM of) {
    sources *s = (sources *)of; DWORD process = 0, hidden = 0; WCHAR title[256]; RECT r; GetWindowThreadProcessId(w, &process); if (s->k == s->n) return FALSE;
    if ((process == GetCurrentProcessId()) != (s->which == GAB_LIST_OWN) || !IsWindowVisible(w) || IsIconic(w) || GetWindow(w, GW_OWNER) || GetWindowLongPtrW(w, GWL_EXSTYLE) & WS_EX_TOOLWINDOW) return TRUE;
    /* Windows of the Store that sleep, and those of other desktops, are visible and yet not there. */
    if (os_ready() && SUCCEEDED(os.look(w, DWMWA_CLOAKED, &hidden, sizeof hidden)) && hidden) return TRUE;
    if (InternalGetWindowText(w, title, 256) <= 0 || !bounds(w, &r)) return TRUE;
    gab_source *o = &s->out[s->k++]; *o = (gab_source){ .id = (uint32_t)(uintptr_t)w, .kind = 1, .width = (uint32_t)(r.right - r.left), .height = (uint32_t)(r.bottom - r.top) }; gab_utf8(title, o->title, sizeof o->title);
    /* These draw the windows of other programs, so that nobody knows whose sound it would be. */
    if (!gab_program_of(process, o->app, sizeof o->app, o->program, sizeof o->program) || !strcmp(o->app, "applicationframehost.exe") || !strcmp(o->app, "wwahost.exe")) o->app[0] = o->program[0] = 0;
    return TRUE;
}
int32_t gab_screen_list(uint32_t which, gab_source *out, size_t n) {
    IGraphicsCaptureItemInterop *can = items(); if (!can) return GAB_NOT_SUPPORTED;
    DROP(can); sources s = { out, n, 0, which, 0 }; if (which != GAB_LIST_OWN) EnumDisplayMonitors(NULL, NULL, on_screen, (LPARAM)&s);
    EnumWindows(on_window, (LPARAM)&s); return (int32_t)s.k;
}

/* ---- captures ---- */
typedef struct {
    gab_capture_config config; gab_mutex lock; gab_change change; bool stop, over, started; int32_t error, system_error; HANDLE thread;
    uint32_t newest; uint64_t seen_ns; gab_mutex hearing; gab_programs_sound *sound; _Atomic uint64_t delivered, idle, replaced;
} capture;
static bool stops(capture *c, uint32_t wait_ms) { gab_mutex_take(&c->lock); uint64_t end = gab_now_ns() + (uint64_t)wait_ms * 1000000; while (!c->stop && gab_now_ns() < end) gab_await(&c->change, &c->lock, end); bool stop = c->stop; gab_mutex_give(&c->lock); return stop; }
static void started(capture *c, int32_t error, HRESULT system) { gab_mutex_take(&c->lock); c->started = true; c->error = error; c->system_error = (int32_t)system; gab_changed(&c->change); gab_mutex_give(&c->lock); }
static void show(capture *c, gab_picture_data *p) {
    uint32_t id = p ? gab_frame_wrap(p) : 0; if (!id) return;
    gab_mutex_take(&c->lock); uint32_t old = c->newest; c->newest = id; c->seen_ns = gab_now_ns(); gab_changed(&c->change); gab_mutex_give(&c->lock);
    if (old) { gab_frame_drop(old); atomic_fetch_add(&c->replaced, 1); }
}

/* -- of a camera -- */
typedef struct { uint32_t id; IMFActivate *found; } wanted;
static bool on_wanted(void *of, IMFActivate *a, uint32_t id, const WCHAR *link) { (void)link; wanted *w = of; if (w->id && w->id != id) return true; w->found = a; IMFActivate_AddRef(a); return false; }
/* The best that the camera has up to this size, first of all as fast as asked for. */
static HRESULT choose(IMFSourceReader *r, const gab_capture_config *c, IMFMediaType **out) {
    IMFMediaType *m = NULL, *best = NULL; uint64_t most = 0; HRESULT rc;
    for (DWORD i = 0; SUCCEEDED(IMFSourceReader_GetNativeMediaType(r, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, i, &m)); i++) {
        UINT64 size = 0, rate = 0; IMFMediaType_GetUINT64(m, &MF_MT_FRAME_SIZE, &size); IMFMediaType_GetUINT64(m, &MF_MT_FRAME_RATE, &rate);
        uint32_t w = (uint32_t)(size >> 32), h = (uint32_t)size, fps = (uint32_t)rate ? (uint32_t)((rate >> 32) + (uint32_t)rate / 2) / (uint32_t)rate : 0; bool fits = w <= c->width && h <= c->height;
        /* What is too large is better the smaller it is. */
        uint64_t worth = 1 + (fits ? (uint64_t)w * h : ((uint64_t)1 << 30) - (uint64_t)w * h / 4) + ((uint64_t)fits << 40) + ((uint64_t)(fps >= c->fps) << 41);
        if (w && h && worth > most) { DROP(best); best = m; IMFMediaType_AddRef(m); most = worth; }
        DROP(m);
    }
    if (!best) return E_FAIL;
    UINT64 size = 0, rate = 0; IMFMediaType_GetUINT64(best, &MF_MT_FRAME_SIZE, &size); IMFMediaType_GetUINT64(best, &MF_MT_FRAME_RATE, &rate);
    rc = IMFSourceReader_SetCurrentMediaType(r, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, NULL, best); DROP(best);
    if (SUCCEEDED(rc)) rc = gab_mf.MFCreateMediaType(&m);
    if (SUCCEEDED(rc)) { IMFMediaType_SetGUID(m, &MF_MT_MAJOR_TYPE, &MFMediaType_Video); IMFMediaType_SetGUID(m, &MF_MT_SUBTYPE, &MFVideoFormat_NV12); IMFMediaType_SetUINT64(m, &MF_MT_FRAME_SIZE, size); if (rate) IMFMediaType_SetUINT64(m, &MF_MT_FRAME_RATE, rate); rc = IMFSourceReader_SetCurrentMediaType(r, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, NULL, m); }
    DROP(m); return SUCCEEDED(rc) ? IMFSourceReader_GetCurrentMediaType(r, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, out) : rc;
}
static int32_t why(HRESULT rc) { return rc == E_ACCESSDENIED ? GAB_DENIED : rc == (HRESULT)MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED || rc == HRESULT_FROM_WIN32(ERROR_SHARING_VIOLATION) ? GAB_NOT_RESPONDING : GAB_NO_DEVICE; }
static void film(capture *c) {
    wanted w = { c->config.source, NULL }; cameras(on_wanted, &w); if (!w.found) { started(c, GAB_NO_DEVICE, 0); return; }
    IMFMediaSource *source = NULL; IMFAttributes *how = NULL; IMFSourceReader *r = NULL; IMFMediaType *t = NULL; uint64_t due = 0, step = 1000000000 / c->config.fps;
    HRESULT rc = IMFActivate_ActivateObject(w.found, &IID_IMFMediaSource, (void **)&source);
    if (SUCCEEDED(rc) && SUCCEEDED(rc = gab_mf.MFCreateAttributes(&how, 1))) IMFAttributes_SetUINT32(how, &MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, TRUE);
    if (SUCCEEDED(rc)) rc = gab_mf.MFCreateSourceReaderFromMediaSource(source, how, &r);
    if (SUCCEEDED(rc)) rc = choose(r, &c->config, &t);
    started(c, SUCCEEDED(rc) ? GAB_OK : why(rc), rc);
    while (SUCCEEDED(rc) && !stops(c, 0)) {
        IMFSample *s = NULL; DWORD flags = 0; rc = IMFSourceReader_ReadSample(r, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, 0, NULL, &flags, NULL, &s); if (flags & (MF_SOURCE_READERF_ERROR | MF_SOURCE_READERF_ENDOFSTREAM)) rc = E_FAIL;
        if (SUCCEEDED(rc) && flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) { DROP(t); rc = IMFSourceReader_GetCurrentMediaType(r, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, &t); }
        uint64_t now = gab_now_ns();
        /* A little early is on time, or a camera with exactly this rate would lose pictures. */
        if (SUCCEEDED(rc) && s && now + step / 4 >= due) {
            gab_picture_data *p = gab_mf_picture(s, t); due = (due + step > now ? due : now) + step;
            if (p && (p->width != c->config.width || p->height != c->config.height)) { gab_picture_data *fit = gab_picture_fit(p->data, p->row, p->data + p->height * p->row, p->row, p->width, p->height, p->format, c->config.width, c->config.height); gab_picture_drop(p); p = fit; }
            show(c, p);
        }
        DROP(s);
    }
    DROP(t); DROP(r); DROP(how); if (source) IMFMediaSource_Shutdown(source);
    DROP(source); IMFActivate_ShutdownObject(w.found); DROP(w.found);
}

/* -- of a screen or window -- */
static bool there(const gab_capture_config *c) { MONITORINFO m = { .cbSize = sizeof m }; return c->from == GAB_FROM_DISPLAY ? GetMonitorInfoW((HMONITOR)(uintptr_t)c->source, &m) : IsWindow((HWND)(uintptr_t)c->source); }
static gab_picture_data *copy_out(capture *c, ID3D11Device *d, ID3D11DeviceContext *x, ID3D11Texture2D **stage, frame *f, size32 size) {
    IUnknown *surface = NULL; access *a = NULL; ID3D11Texture2D *t = NULL; D3D11_TEXTURE2D_DESC now, was = { 0 }; D3D11_MAPPED_SUBRESOURCE m; gab_picture_data *p = NULL;
    if (SUCCEEDED(f->lpVtbl->get_Surface(f, &surface)) && SUCCEEDED(IUnknown_QueryInterface(surface, &IS_ACCESS, (void **)&a)) && SUCCEEDED(a->lpVtbl->GetInterface(a, &IID_ID3D11Texture2D, (void **)&t))) {
        ID3D11Texture2D_GetDesc(t, &now); if (*stage) ID3D11Texture2D_GetDesc(*stage, &was);
        if (was.Width != now.Width || was.Height != now.Height) { DROP(*stage); now.Usage = D3D11_USAGE_STAGING; now.BindFlags = 0; now.MiscFlags = 0; now.CPUAccessFlags = D3D11_CPU_ACCESS_READ; if (FAILED(ID3D11Device_CreateTexture2D(d, &now, NULL, stage))) *stage = NULL; }
        if (*stage) {
            ID3D11DeviceContext_CopyResource(x, (ID3D11Resource *)*stage, (ID3D11Resource *)t); uint32_t w = min((uint32_t)size.w, now.Width), h = min((uint32_t)size.h, now.Height);
            if (SUCCEEDED(ID3D11DeviceContext_Map(x, (ID3D11Resource *)*stage, 0, D3D11_MAP_READ, 0, &m))) { if (w > 1 && h > 1) p = gab_picture_fit(m.pData, m.RowPitch, NULL, 0, w, h, GAB_BGRA, c->config.width, c->config.height); ID3D11DeviceContext_Unmap(x, (ID3D11Resource *)*stage, 0); }
        }
    }
    DROP(t); DROP(a); DROP(surface); return p;
}
static void watch(capture *c) {
    IGraphicsCaptureItemInterop *from = items(); pools *all = factory(L"Windows.Graphics.Capture.Direct3D11CaptureFramePool", &IS_POOLS); item *what = NULL; ID3D11Device *d = NULL; ID3D11DeviceContext *x = NULL; IUnknown *dxgi = NULL, *device = NULL; pool *frames = NULL; session *runs = NULL; size32 size = { 0, 0 }; ID3D11Texture2D *stage = NULL;
    HRESULT rc = from && all ? S_OK : E_NOTIMPL; int32_t error = GAB_NOT_SUPPORTED;
    if (SUCCEEDED(rc)) { error = GAB_NO_DEVICE; rc = c->config.from == GAB_FROM_DISPLAY ? IGraphicsCaptureItemInterop_CreateForMonitor(from, (HMONITOR)(uintptr_t)c->config.source, &IS_ITEM, (void **)&what) : IGraphicsCaptureItemInterop_CreateForWindow(from, (HWND)(uintptr_t)c->config.source, &IS_ITEM, (void **)&what); }
    if (SUCCEEDED(rc)) rc = what->lpVtbl->get_Size(what, &size);
    if (SUCCEEDED(rc)) { error = GAB_NOT_SUPPORTED; rc = os.device(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &d, NULL, &x); if (FAILED(rc)) rc = os.device(NULL, D3D_DRIVER_TYPE_WARP, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &d, NULL, &x); }
    if (SUCCEEDED(rc)) rc = ID3D11Device_QueryInterface(d, &IID_IDXGIDevice, (void **)&dxgi);
    if (SUCCEEDED(rc)) rc = os.wrap(dxgi, &device);
    if (SUCCEEDED(rc)) rc = all->lpVtbl->CreateFreeThreaded(all, device, BGRA8, 2, size, &frames);
    if (SUCCEEDED(rc)) rc = frames->lpVtbl->CreateCaptureSession(frames, what, &runs);
    if (SUCCEEDED(rc)) rc = runs->lpVtbl->StartCapture(runs);
    started(c, SUCCEEDED(rc) ? GAB_OK : rc == E_ACCESSDENIED ? GAB_DENIED : error, rc);
    uint32_t step = 1000 / c->config.fps, since = 0;
    while (SUCCEEDED(rc) && !stops(c, step ? step : 1)) {
        frame *f = NULL, *newer = NULL; size32 now;
        while (SUCCEEDED(frames->lpVtbl->TryGetNextFrame(frames, &newer)) && newer) { DROP(f); f = newer; newer = NULL; }
        /* Where nothing moves there is no picture either, and none when the window has closed. */
        if (!f) { if ((since += step) < 1000) continue; since = 0; if (!there(&c->config)) break; continue; }
        if (SUCCEEDED(f->lpVtbl->get_ContentSize(f, &now)) && now.w > 0 && now.h > 0) {
            show(c, copy_out(c, d, x, &stage, f, now));
            if (now.w != size.w || now.h != size.h) { DROP(f); size = now; rc = frames->lpVtbl->Recreate(frames, device, BGRA8, 2, size); }
        }
        DROP(f);
    }
    closable *end = NULL; if (runs && SUCCEEDED(runs->lpVtbl->QueryInterface(runs, &IS_CLOSABLE, (void **)&end))) { end->lpVtbl->Close(end); DROP(end); }
    if (frames && SUCCEEDED(frames->lpVtbl->QueryInterface(frames, &IS_CLOSABLE, (void **)&end))) { end->lpVtbl->Close(end); DROP(end); }
    DROP(stage); DROP(runs); DROP(frames); DROP(device); DROP(dxgi); DROP(x); DROP(d); DROP(what); DROP(all); DROP(from);
}
static DWORD WINAPI work(void *of) {
    capture *c = of; gab_com(); if (c->config.from == GAB_FROM_CAMERA) film(c); else watch(c);
    gab_mutex_take(&c->lock); c->over = true; gab_changed(&c->change); gab_mutex_give(&c->lock); return 0;
}
static void capture_free(capture *c) {
    gab_mutex_take(&c->lock); c->stop = true; gab_changed(&c->change); gab_mutex_give(&c->lock);
    if (c->thread) { WaitForSingleObject(c->thread, INFINITE); CloseHandle(c->thread); }
    gab_programs_close(c->sound); if (c->newest) gab_frame_drop(c->newest);
    free(c);
}
uint32_t gab_capture_open(gab_capture_config *v, int32_t *error, int32_t *system_error) {
    *system_error = 0; *error = GAB_BAD_ARGUMENT; if (!v->fps || !v->width || !v->height || (v->width | v->height) & 1) return 0;
    capture *c = calloc(1, sizeof *c); if (!c) { *error = GAB_NO_MEMORY; return 0; }
    c->config = *v; c->lock = (gab_mutex)GAB_MUTEX_INIT; c->change = (gab_change)GAB_CHANGE_INIT; c->hearing = (gab_mutex)GAB_MUTEX_INIT; *error = GAB_NO_MEMORY;
    if (!(c->thread = CreateThread(NULL, 0, work, c, 0, NULL))) { capture_free(c); return 0; }
    gab_mutex_take(&c->lock); while (!c->started) gab_await(&c->change, &c->lock, 0);
    *error = c->error; *system_error = c->system_error; gab_mutex_give(&c->lock); if (*error) { capture_free(c); return 0; }
    /* Without sound the pictures go on. */
    if (v->sound == GAB_HEAR_ALL && v->from != GAB_FROM_CAMERA) c->sound = gab_programs_listen(NULL);
    uint32_t id = gab_table_put(&captures, c); if (!id) { *error = GAB_NO_MEMORY; capture_free(c); }
    return id;
}
int32_t gab_capture_next(uint32_t id, gab_picture *p, uint32_t timeout_ms) {
    capture *c = gab_table_use(&captures, id); if (!c) return GAB_BAD_HANDLE; uint64_t end = gab_now_ns() + (uint64_t)timeout_ms * 1000000;
    gab_mutex_take(&c->lock); while (!c->newest && !c->over && gab_now_ns() < end) gab_await(&c->change, &c->lock, end);
    int32_t rc = c->newest ? GAB_OK : c->over ? GAB_NO_DEVICE : GAB_TIMEOUT; uint64_t now = gab_now_ns();
    if (c->newest) { *p = (gab_picture){ .pts_us = (int64_t)(c->seen_ns / 1000), .age_us = (int64_t)((now - c->seen_ns) / 1000), .frame = c->newest }; c->newest = 0; atomic_fetch_add(&c->delivered, 1); } else if (!rc || rc == GAB_TIMEOUT) atomic_fetch_add(&c->idle, 1);
    gab_mutex_give(&c->lock); gab_table_done(&captures, id); return rc;
}
int32_t gab_capture_sound(uint32_t id, float *stereo, size_t n) {
    capture *c = gab_table_use(&captures, id); if (!c) return GAB_BAD_HANDLE;
    gab_mutex_take(&c->hearing); int32_t got = gab_programs_read(c->sound, stereo, n); gab_mutex_give(&c->hearing); gab_table_done(&captures, id); return got;
}
int32_t gab_capture_hear(uint32_t id, const char *app, size_t n) {
    capture *c = gab_table_use(&captures, id); if (!c) return GAB_BAD_HANDLE;
    char name[128] = ""; if (n < sizeof name) memcpy(name, app, n);
    gab_programs_sound *new = gab_programs_listen(name[0] ? name : NULL);
    gab_mutex_take(&c->hearing); gab_programs_sound *old = c->sound; c->sound = new; gab_mutex_give(&c->hearing); gab_programs_close(old); gab_table_done(&captures, id); return new ? GAB_OK : GAB_NOT_SUPPORTED;
}
int32_t gab_capture_get_stats(uint32_t id, gab_capture_stats *s) {
    capture *c = gab_table_use(&captures, id); if (!c) return GAB_BAD_HANDLE;
    *s = (gab_capture_stats){ .delivered = c->delivered, .idle = c->idle, .replaced = c->replaced }; gab_table_done(&captures, id); return GAB_OK;
}
int32_t gab_capture_close(uint32_t id) { capture *c = gab_table_take(&captures, id); if (!c) return GAB_BAD_HANDLE; capture_free(c); return GAB_OK; }
