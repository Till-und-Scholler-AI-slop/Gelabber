/* Encoders and decoders of Media Foundation. Each has a thread of its own: some of them answer at once, those of a graphics
 * card when they like. */
#include "gab_media_win.h"
#include "gab_notes.h"
#include "gab_streams.h"
#include "gab_vp8.h"
#include <codecapi.h>
#include <icodecapi.h>
#include <d3d11.h>
#include <d3d10.h>

#define KNOB_(name, l, a, b, c, d, e, f, g, h, i, j) static const GUID name = { l, a, b, { c, d, e, f, g, h, i, j } };
#define KNOB(name, ...) KNOB_(name, __VA_ARGS__)
KNOB(RATE_KIND, STATIC_CODECAPI_AVEncCommonRateControlMode) KNOB(BITS, STATIC_CODECAPI_AVEncCommonMeanBitRate) KNOB(FROM_FUTURE, STATIC_CODECAPI_AVEncMPVDefaultBPictureCount)
KNOB(KEY_EVERY, STATIC_CODECAPI_AVEncMPVGOPSize) KNOB(AT_ONCE, STATIC_CODECAPI_AVLowLatencyMode) KNOB(KEY_NOW, STATIC_CODECAPI_AVEncVideoForceKeyFrame)
KNOB(LAYERS, STATIC_CODECAPI_AVEncVideoTemporalLayerCount)

gab_mf_calls gab_mf;
static BOOL CALLBACK mf_load(PINIT_ONCE once, PVOID with, PVOID *out) {
    (void)once; (void)with; (void)out; HMODULE plat = LoadLibraryW(L"mfplat.dll"), mf = LoadLibraryW(L"mf.dll"), read = LoadLibraryW(L"mfreadwrite.dll"); if (!plat || !mf || !read) return FALSE;
#define X(name) if (!(gab_mf.name = (__typeof__(gab_mf.name))(void *)GetProcAddress(plat, #name))) return FALSE;
    GAB_MF_CALLS(X)
#undef X
    gab_mf.MFEnumDeviceSources = (__typeof__(gab_mf.MFEnumDeviceSources))(void *)GetProcAddress(mf, "MFEnumDeviceSources");
    gab_mf.MFCreateSourceReaderFromMediaSource = (__typeof__(gab_mf.MFCreateSourceReaderFromMediaSource))(void *)GetProcAddress(read, "MFCreateSourceReaderFromMediaSource");
    gab_mf.MFCreateSourceReaderFromURL = (__typeof__(gab_mf.MFCreateSourceReaderFromURL))(void *)GetProcAddress(read, "MFCreateSourceReaderFromURL");
    return gab_mf.MFEnumDeviceSources && gab_mf.MFCreateSourceReaderFromMediaSource && gab_mf.MFCreateSourceReaderFromURL && SUCCEEDED(gab_mf.MFStartup(MF_VERSION, MFSTARTUP_LITE));
}
bool gab_mf_ready(void) { static INIT_ONCE once = INIT_ONCE_STATIC_INIT; static _Atomic int state; gab_com(); if (!atomic_load(&state)) atomic_store(&state, InitOnceExecuteOnce(&once, mf_load, NULL, NULL) ? 1 : 2); return atomic_load(&state) == 1; }

gab_picture_data *gab_mf_picture(IMFSample *s, IMFMediaType *t) {
    UINT64 size = 0; MFVideoArea area; IMFMediaBuffer *b = NULL; BYTE *data = NULL; DWORD n = 0; gab_picture_data *p = NULL; UINT32 stride = 0;
    if (FAILED(IMFMediaType_GetUINT64(t, &MF_MT_FRAME_SIZE, &size)) || FAILED(IMFSample_ConvertToContiguousBuffer(s, &b))) return NULL;
    uint32_t w = (uint32_t)(size >> 32), h = (uint32_t)size, show_w = w, show_h = h; if (FAILED(IMFMediaType_GetUINT32(t, &MF_MT_DEFAULT_STRIDE, &stride)) || (int32_t)stride < (int32_t)w) stride = w;
    if (SUCCEEDED(IMFMediaType_GetBlob(t, &MF_MT_MINIMUM_DISPLAY_APERTURE, (UINT8 *)&area, sizeof area, NULL)) && area.Area.cx > 0 && area.Area.cy > 0 && (uint32_t)area.Area.cx <= w && (uint32_t)area.Area.cy <= h) { show_w = (uint32_t)area.Area.cx & ~1u; show_h = (uint32_t)area.Area.cy & ~1u; }
    if (SUCCEEDED(IMFMediaBuffer_Lock(b, &data, NULL, &n))) {
        /* A texture comes without the space between its lines. */
        if (n < (size_t)stride * h * 3 / 2) stride = w;
        if (n >= (size_t)stride * h * 3 / 2 && (p = gab_picture_new(show_w, show_h, GAB_NV12))) {
            for (uint32_t y = 0; y < show_h; y++) memcpy(p->data + y * p->row, data + (size_t)y * stride, show_w);
            for (uint32_t y = 0; y < show_h / 2; y++) memcpy(p->data + (show_h + y) * p->row, data + (size_t)(h + y) * stride, show_w);
        }
        IMFMediaBuffer_Unlock(b);
    }
    DROP(b); return p;
}

/* ---- what there is. VP8 is ours, see gab_vp8.c ---- */
static const GUID *const KINDS[4] = { &MFVideoFormat_H264, &MFVideoFormat_HEVC, &MFVideoFormat_AV1, &MFVideoFormat_VP90 };
/* The first one that starts, those of the graphics card before the others or alone. */
static IMFTransform *one_of(bool encodes, uint32_t codec, bool card, bool soft, uint32_t skip, bool *is_card) {
    MFT_REGISTER_TYPE_INFO packed = { MFMediaType_Video, *KINDS[codec] }, plain = { MFMediaType_Video, MFVideoFormat_NV12 };
    for (int round = card ? 0 : 1; round < (soft ? 2 : 1); round++) {
        IMFActivate **all = NULL; UINT32 n = 0; IMFTransform *t = NULL; UINT32 how = round ? MFT_ENUM_FLAG_SYNCMFT : MFT_ENUM_FLAG_HARDWARE;
        if (FAILED(gab_mf.MFTEnumEx(encodes ? MFT_CATEGORY_VIDEO_ENCODER : MFT_CATEGORY_VIDEO_DECODER, how | MFT_ENUM_FLAG_SORTANDFILTER, encodes ? &plain : &packed, encodes ? &packed : &plain, &all, &n))) continue;
        for (UINT32 i = 0; i < n; i++) { if (!t && FAILED(IMFActivate_ActivateObject(all[i], &IID_IMFTransform, (void **)&t))) t = NULL; if (t && skip) { skip--; DROP(t); } IMFActivate_Release(all[i]); }
        CoTaskMemFree(all); if (t) { *is_card = !round; return t; }
    }
    return NULL;
}
static IMFTransform *first_of(bool encodes, uint32_t codec, bool card, bool soft, bool *is_card) { return one_of(encodes, codec, card, soft, 0, is_card); }
static ID3D11Device *card(void) {
    typedef HRESULT (WINAPI *make)(IDXGIAdapter *, D3D_DRIVER_TYPE, HMODULE, UINT, const D3D_FEATURE_LEVEL *, UINT, UINT, ID3D11Device **, D3D_FEATURE_LEVEL *, ID3D11DeviceContext **);
    make create = (make)(void *)GetProcAddress(LoadLibraryW(L"d3d11.dll"), "D3D11CreateDevice"); ID3D11Device *d = NULL; ID3D10Multithread *many = NULL;
    if (!create || FAILED(create(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &d, NULL, NULL))) return NULL;
    if (SUCCEEDED(ID3D11Device_QueryInterface(d, &IID_ID3D10Multithread, (void **)&many))) ID3D10Multithread_SetMultithreadProtected(many, TRUE);
    DROP(many); return d;
}
/* By itself no ordinary processor shows a large Live in AV1 without a hitch. */
DEFINE_GUID(GAB_AV1_MAIN, 0xb8be4ccb, 0xcf53, 0x46ba, 0x8d, 0x59, 0xd6, 0xb8, 0xa6, 0xda, 0x5d, 0x2a);
static bool card_shows_av1(void) {
    ID3D11Device *d = card(); ID3D11VideoDevice *v = NULL; BOOL can = FALSE;
    if (d && SUCCEEDED(ID3D11Device_QueryInterface(d, &IID_ID3D11VideoDevice, (void **)&v)) && FAILED(ID3D11VideoDevice_CheckVideoDecoderFormat(v, &GAB_AV1_MAIN, DXGI_FORMAT_NV12, &can))) can = FALSE;
    DROP(v); DROP(d); return can;
}
uint32_t gab_video_can(uint32_t codec) {
    static _Atomic uint32_t known[4]; if (codec == GAB_VP8) return GAB_SHOWS | GAB_CODES;
    if (codec > GAB_VP9 || !gab_mf_ready()) return 0;
    uint32_t can = atomic_load(&known[codec]); if (can) return can & 7;
    bool on_card = false, is_card; IMFTransform *t = codec == GAB_AV1 && !card_shows_av1() ? NULL : first_of(false, codec, false, true, &is_card); if (t) can |= GAB_SHOWS;
    DROP(t); if (codec <= GAB_AV1 && (t = first_of(true, codec, true, false, &on_card))) can |= GAB_CODES_IN_HARDWARE;
    DROP(t); if (codec == GAB_H264 && (t = first_of(true, codec, false, true, &on_card))) can |= GAB_CODES;
    DROP(t);
    atomic_store(&known[codec], can | 8); return can;
}

/* ---- the thread of a codec, and what waits before and behind it ---- */
#define MOST 8                               /* more than that only grows older */
typedef struct piece { struct piece *next; int64_t pts_us; gab_picture_data *picture; bool key; uint32_t took_us; size_t n; uint8_t data[]; } piece;
typedef struct { piece *first, **last; uint32_t n; } queue;
typedef struct {
    gab_mutex lock; gab_change change; queue in, out; bool stop, broke, started; HANDLE thread;
    gab_video_config config; notes went; bool runs; _Atomic uint32_t bits;
    /* only for the thread */
    IMFTransform *t; IMFMediaEventGenerator *events; ICodecAPI *knobs; IMFMediaType *gives; DWORD from, to; bool brings; uint32_t room, wants, due; uint32_t set_bits; gab_av1_head head;
} coder;
static void put(queue *q, piece *p) { p->next = NULL; if (!q->first) q->last = &q->first; *q->last = p; q->last = &p->next; q->n++; }
static piece *take(queue *q) { piece *p = q->first; if (p) { q->first = p->next; q->n--; } return p; }
static void piece_free(piece *p) { if (p->picture) gab_picture_drop(p->picture); free(p); }
static piece *piece_new(size_t n, int64_t pts_us) { piece *p = malloc(sizeof *p + n); if (p) *p = (piece){ .pts_us = pts_us, .n = n }; return p; }
static void hand_out(coder *c, piece *p) { gab_mutex_take(&c->lock); put(&c->out, p); gab_changed(&c->change); gab_mutex_give(&c->lock); }

static void knob(coder *c, const GUID *what, uint32_t value, bool flag) { VARIANT v; VariantInit(&v); if (flag) { v.vt = VT_BOOL; v.boolVal = value ? VARIANT_TRUE : VARIANT_FALSE; } else { v.vt = VT_UI4; v.ulVal = value; } if (c->knobs) ICodecAPI_SetValue(c->knobs, what, &v); }
static IMFMediaType *type_of(const GUID *kind, const gab_video_config *v) {
    IMFMediaType *m = NULL; if (FAILED(gab_mf.MFCreateMediaType(&m))) return NULL;
    IMFMediaType_SetGUID(m, &MF_MT_MAJOR_TYPE, &MFMediaType_Video); IMFMediaType_SetGUID(m, &MF_MT_SUBTYPE, kind); if (!v) return m;
    IMFMediaType_SetUINT64(m, &MF_MT_FRAME_SIZE, gab_pair(v->width, v->height)); IMFMediaType_SetUINT64(m, &MF_MT_FRAME_RATE, gab_pair(v->fps, 1)); IMFMediaType_SetUINT64(m, &MF_MT_PIXEL_ASPECT_RATIO, gab_pair(1, 1));
    IMFMediaType_SetUINT32(m, &MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
    IMFMediaType_SetUINT32(m, &MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709); IMFMediaType_SetUINT32(m, &MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235); return m;
}
/* What the pictures of a decoder look like. It takes nothing before that is settled, and may think otherwise once it has read the stream. */
static bool choose(coder *c) {
    DROP(c->gives); GUID kind; IMFMediaType *m = NULL;
    for (DWORD i = 0; SUCCEEDED(IMFTransform_GetOutputAvailableType(c->t, c->to, i, &m)); i++) {
        if (SUCCEEDED(IMFMediaType_GetGUID(m, &MF_MT_SUBTYPE, &kind)) && IsEqualGUID(&kind, &MFVideoFormat_NV12) && SUCCEEDED(IMFTransform_SetOutputType(c->t, c->to, m, 0))) { c->gives = m; break; }
        DROP(m);
    }
    MFT_OUTPUT_STREAM_INFO info = { 0 }; if (!c->gives || FAILED(IMFTransform_GetOutputStreamInfo(c->t, c->to, &info))) return false;
    c->brings = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES); c->room = info.cbSize; return true;
}
static bool begin(coder *c, bool encodes, bool on_card) {
    IMFAttributes *about = NULL; UINT32 later = 0; DWORD in = 0, out = 0; MFT_OUTPUT_STREAM_INFO info = { 0 };
    if (SUCCEEDED(IMFTransform_GetAttributes(c->t, &about))) {
        if (SUCCEEDED(IMFAttributes_GetUINT32(about, &MF_TRANSFORM_ASYNC, &later)) && later) IMFAttributes_SetUINT32(about, &MF_TRANSFORM_ASYNC_UNLOCK, TRUE);
        IMFAttributes_SetUINT32(about, &MF_LOW_LATENCY, TRUE);
    }
    DROP(about); (void)on_card;
    if (later && FAILED(IMFTransform_QueryInterface(c->t, &IID_IMFMediaEventGenerator, (void **)&c->events))) return false;
    if (FAILED(IMFTransform_QueryInterface(c->t, &IID_ICodecAPI, (void **)&c->knobs))) c->knobs = NULL;
    IMFTransform_GetStreamCount(c->t, &in, &out); DWORD ins[16] = { 0 }, outs[16] = { 0 };
    if (in && out && in <= 16 && out <= 16 && SUCCEEDED(IMFTransform_GetStreamIDs(c->t, in, ins, out, outs))) { c->from = ins[0]; c->to = outs[0]; }
    knob(c, &AT_ONCE, 1, !encodes); IMFMediaType *packed = type_of(KINDS[c->config.codec], encodes ? &c->config : NULL), *plain = encodes ? type_of(&MFVideoFormat_NV12, &c->config) : NULL; HRESULT rc = packed ? S_OK : E_OUTOFMEMORY;
    if (encodes && SUCCEEDED(rc)) {
        IMFMediaType_SetUINT32(packed, &MF_MT_AVG_BITRATE, c->config.bitrate); if (c->config.codec == GAB_H264) IMFMediaType_SetUINT32(packed, &MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main);
        knob(c, &RATE_KIND, eAVEncCommonRateControlMode_CBR, false); knob(c, &BITS, c->config.bitrate, false); c->set_bits = c->config.bitrate;
        knob(c, &FROM_FUTURE, 0, false); knob(c, &KEY_EVERY, 0x7fffffff, false); knob(c, &AT_ONCE, 1, true); if (c->config.spares && c->config.codec != GAB_AV1) knob(c, &LAYERS, 2, false);
        if (SUCCEEDED(rc = IMFTransform_SetOutputType(c->t, c->to, packed, 0))) rc = plain ? IMFTransform_SetInputType(c->t, c->from, plain, 0) : E_OUTOFMEMORY;
    } else if (SUCCEEDED(rc)) rc = IMFTransform_SetInputType(c->t, c->from, packed, 0);
    DROP(packed); DROP(plain); if (FAILED(rc)) return false;
    if (encodes && SUCCEEDED(IMFTransform_GetOutputStreamInfo(c->t, c->to, &info))) { c->brings = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES); c->room = info.cbSize; }
    if (encodes) IMFTransform_GetOutputCurrentType(c->t, c->to, &c->gives);
    if (!encodes) choose(c);
    IMFTransform_ProcessMessage(c->t, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0); return SUCCEEDED(IMFTransform_ProcessMessage(c->t, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
}
static IMFSample *sample_of(size_t room, const void *data, size_t n, int64_t pts_us, uint32_t fps) {
    IMFSample *s = NULL; IMFMediaBuffer *b = NULL; BYTE *to; bool ok = SUCCEEDED(gab_mf.MFCreateSample(&s)) && SUCCEEDED(gab_mf.MFCreateMemoryBuffer((DWORD)room, &b)) && SUCCEEDED(IMFSample_AddBuffer(s, b));
    if (ok && data && (ok = SUCCEEDED(IMFMediaBuffer_Lock(b, &to, NULL, NULL)))) { memcpy(to, data, n); IMFMediaBuffer_Unlock(b); IMFMediaBuffer_SetCurrentLength(b, (DWORD)n); IMFSample_SetSampleTime(s, pts_us * 10); IMFSample_SetSampleDuration(s, 10000000 / (fps ? fps : 30)); }
    DROP(b); if (!ok) DROP(s);
    return s;
}
static void keep_head(coder *c) {
    IMFMediaType *m = NULL; UINT8 *head = NULL; UINT32 len = 0; if (SUCCEEDED(IMFTransform_GetOutputCurrentType(c->t, c->to, &m)) && SUCCEEDED(IMFMediaType_GetAllocatedBlob(m, &MF_MT_MPEG_SEQUENCE_HEADER, &head, &len))) gab_av1_keep(&c->head, head, len);
    CoTaskMemFree(head); DROP(m);
}
/* A key frame has to have its parameters with it, for whoever starts there. Some encoders give them only once. */
static piece *packet_of(coder *c, const uint8_t *data, size_t n, bool key, int64_t pts) {
    if (c->config.codec == GAB_AV1) {
        gab_av1_keep(&c->head, data, n); if (key && !c->head.len) keep_head(c);
        piece *p = piece_new(n + (key ? c->head.len : 0), pts); if (!p) return NULL;
        if (key) p->n = gab_av1_complete(&c->head, data, n, p->data); else memcpy(p->data, data, n);
        p->key = key; return p;
    }
    UINT8 *head = NULL; UINT32 len = 0; bool has = false;
    for (size_t i = 0; key && i + 3 < n && i < 256; i++) if (!data[i] && !data[i + 1] && data[i + 2] == 1) { int t = c->config.codec == GAB_H264 ? data[i + 3] & 31 : data[i + 3] >> 1 & 63; has |= t == (c->config.codec == GAB_H264 ? 7 : 33); }
    if (key && !has) { IMFMediaType *m = NULL; if (SUCCEEDED(IMFTransform_GetOutputCurrentType(c->t, c->to, &m))) IMFMediaType_GetAllocatedBlob(m, &MF_MT_MPEG_SEQUENCE_HEADER, &head, &len); DROP(m); }
    piece *p = piece_new(len + n, pts); if (p) { if (len) memcpy(p->data, head, len); memcpy(p->data + len, data, n); p->key = key; }
    CoTaskMemFree(head); return p;
}
/* 1: something came out. 0: nothing yet. -1: it is broken. */
static int collect(coder *c, bool encodes) {
    if (!encodes && !c->gives && !choose(c)) return 0;
    MFT_OUTPUT_DATA_BUFFER o = { .dwStreamID = c->to }; DWORD status = 0; IMFSample *ours = c->brings ? NULL : sample_of(c->room ? c->room : 1 << 20, NULL, 0, 0, 0); o.pSample = ours;
    HRESULT rc = IMFTransform_ProcessOutput(c->t, 0, 1, &o, &status); IMFSample *s = o.pSample; DROP(o.pEvents); int got = 0;
    if (rc == MF_E_TRANSFORM_STREAM_CHANGE) { DROP(s); if (!encodes) return choose(c) ? 1 : -1; IMFMediaType *m = NULL; bool ok = SUCCEEDED(IMFTransform_GetOutputAvailableType(c->t, c->to, 0, &m)) && SUCCEEDED(IMFTransform_SetOutputType(c->t, c->to, m, 0)); DROP(m); return ok ? 1 : -1; }
    if (rc == MF_E_TRANSFORM_NEED_MORE_INPUT) { DROP(s); return 0; }
    if (FAILED(rc) || !s) { DROP(s); return -1; }
    LONGLONG at = 0; UINT32 clean = 0; IMFSample_GetSampleTime(s, &at); int64_t pts = (at + 5) / 10; note n = { 0, 0 }; piece *p = NULL; got = 1;
    if (encodes) {
        pts = note_of(&c->went, pts); IMFMediaBuffer *b = NULL; BYTE *data; DWORD len; IMFSample_GetUINT32(s, &MFSampleExtension_CleanPoint, &clean); while (note_take(&c->went, pts, &n) && n.pts_us < pts) { piece *left_out = piece_new(0, n.pts_us); if (left_out) hand_out(c, left_out); }
        if (SUCCEEDED(IMFSample_ConvertToContiguousBuffer(s, &b)) && SUCCEEDED(IMFMediaBuffer_Lock(b, &data, NULL, &len))) { if (len) p = packet_of(c, data, len, clean, pts); IMFMediaBuffer_Unlock(b); }
        DROP(b);
    } else { gab_picture_data *f = gab_mf_picture(s, c->gives); while (note_take(&c->went, pts, &n)) {} if (f && (p = piece_new(0, pts))) p->picture = f; else if (f) gab_picture_drop(f); }
    if (p) { p->took_us = n.at ? (uint32_t)(gab_now_ns() / 1000 - n.at) : 0; hand_out(c, p); }
    DROP(s); return got;
}
static bool feed(coder *c, bool encodes, piece *p) {
    uint32_t bits = atomic_load(&c->bits); if (encodes && bits != c->set_bits) { knob(c, &BITS, bits, false); c->set_bits = bits; }
    if (encodes && p->key) knob(c, &KEY_NOW, 1, false);
    gab_picture_data *f = NULL; const uint8_t *data = p->data; size_t n = p->n;
    if (encodes) { gab_picture_data *in = p->picture; if (in->format == GAB_NV12 && in->width == c->config.width && in->height == c->config.height) { data = in->data; n = in->size; } else if ((f = gab_picture_fit(in->data, in->row, in->data + in->height * in->row, in->row, in->width, in->height, in->format, c->config.width, c->config.height))) { data = f->data; n = f->size; } else return false; }
    IMFSample *s = sample_of(n, data, n, p->pts_us, c->config.fps); if (f) gab_picture_drop(f);
    if (!s) return false;
    note_down(&c->went, p->pts_us); HRESULT rc = IMFTransform_ProcessInput(c->t, c->from, s, 0);
    if (rc == MF_E_NOTACCEPTING) { while (collect(c, encodes) > 0) {} rc = IMFTransform_ProcessInput(c->t, c->from, s, 0); }
    DROP(s); return SUCCEEDED(rc);
}
static DWORD WINAPI work(void *of) {
    coder *c = of; bool encodes = c->config.width != 0, on_card = false, ok = gab_mf_ready(); IMFDXGIDeviceManager *cards = NULL; ID3D11Device *d3d = NULL; UINT token = 0;
    if (ok && !encodes && (d3d = card()) && FAILED(gab_mf.MFCreateDXGIDeviceManager(&token, &cards))) cards = NULL;
    if (cards && FAILED(IMFDXGIDeviceManager_ResetDevice(cards, (IUnknown *)d3d, token))) DROP(cards);
    /* A computer with two cards also lists the coder of the one that does not know this kind of picture. */
    for (uint32_t skip = 0; ok; skip++) {
        if (!(c->t = one_of(encodes, c->config.codec, encodes && !c->config.software, !encodes || c->config.software, skip, &on_card))) { ok = false; break; }
        if (cards) IMFTransform_ProcessMessage(c->t, MFT_MESSAGE_SET_D3D_MANAGER, (ULONG_PTR)cards);
        if (begin(c, encodes, on_card)) break;
        DROP(c->gives); DROP(c->knobs); DROP(c->events); DROP(c->t); c->from = c->to = 0;
    }
    gab_mutex_take(&c->lock); c->started = true; c->broke = !ok; gab_changed(&c->change);
    while (!c->stop && !c->broke) {
        piece *p = c->events && !c->wants ? NULL : take(&c->in);
        /* A codec with a thread of its own tells of itself only when it is asked. */
        if (!p) { bool asks = c->events && (c->due || c->in.first || !c->wants); if (!asks) { gab_await(&c->change, &c->lock, 0); continue; } gab_await(&c->change, &c->lock, gab_now_ns() + 1000000); }
        gab_mutex_give(&c->lock); ok = true;
        if (p) { ok = feed(c, encodes, p); piece_free(p); if (c->events) { c->wants--; c->due++; } }
        IMFMediaEvent *e = NULL; MediaEventType what = 0;
        while (ok && c->events && SUCCEEDED(IMFMediaEventGenerator_GetEvent(c->events, MF_EVENT_FLAG_NO_WAIT, &e))) {
            IMFMediaEvent_GetType(e, &what); DROP(e);
            if (what == METransformNeedInput) c->wants++; else if (what == METransformHaveOutput) { if (c->due) c->due--; ok = collect(c, encodes) >= 0; } else if (what == MEError) ok = false;
        }
        if (ok && !c->events) { int got; while ((got = collect(c, encodes)) > 0) {} ok = got == 0; }
        gab_mutex_take(&c->lock); if (!ok) { c->broke = true; gab_changed(&c->change); }
    }
    gab_mutex_give(&c->lock);
    if (c->t) { IMFTransform_ProcessMessage(c->t, MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0); IMFTransform_ProcessMessage(c->t, MFT_MESSAGE_COMMAND_FLUSH, 0); IMFTransform_ProcessMessage(c->t, MFT_MESSAGE_SET_D3D_MANAGER, 0); }
    DROP(c->gives); DROP(c->knobs); DROP(c->events); DROP(c->t); DROP(cards); DROP(d3d); return 0;
}
static coder *coder_open(const gab_video_config *v, int32_t *error) {
    coder *c = calloc(1, sizeof *c); if (!c) { *error = GAB_NO_MEMORY; return NULL; }
    c->lock = (gab_mutex)GAB_MUTEX_INIT; c->change = (gab_change)GAB_CHANGE_INIT; c->went.lock = (gab_lock)GAB_LOCK_INIT; c->config = *v; atomic_store(&c->bits, v->bitrate);
    if (!(c->thread = CreateThread(NULL, 0, work, c, 0, NULL))) { free(c); *error = GAB_NO_MEMORY; return NULL; }
    gab_mutex_take(&c->lock); while (!c->started) gab_await(&c->change, &c->lock, 0);
    *error = c->broke ? GAB_NOT_SUPPORTED : GAB_OK; gab_mutex_give(&c->lock); return c;
}
static void coder_close(coder *c) {
    gab_mutex_take(&c->lock); c->stop = true; gab_changed(&c->change); gab_mutex_give(&c->lock); WaitForSingleObject(c->thread, INFINITE); CloseHandle(c->thread);
    for (piece *p; (p = take(&c->in));) piece_free(p);
    for (piece *p; (p = take(&c->out));) piece_free(p);
    free(c);
}
/* With the lock: the next piece, or why there is none. */
static piece *coder_next(coder *c, uint32_t timeout_ms, int32_t *rc) {
    uint64_t end = gab_now_ns() + (uint64_t)timeout_ms * 1000000; while (!c->out.first && !c->broke && gab_now_ns() < end) gab_await(&c->change, &c->lock, end);
    *rc = c->out.first ? GAB_OK : c->broke ? GAB_NOT_SUPPORTED : GAB_TIMEOUT; return c->out.first;
}

/* ---- the host's side ---- */
static gab_table encoders = GAB_TABLE_INIT(4), decoders = GAB_TABLE_INIT(5);
uint32_t gab_encoder_open(gab_video_config *v, int32_t *error, int32_t *system_error) {
    *error = GAB_NOT_SUPPORTED; *system_error = 0; if (v->codec == GAB_VP8 && v->software) return gab_vp8_encoder_open(v, error);
    if (v->codec > GAB_AV1 || (v->software && v->codec != GAB_H264)) return 0;
    if (!v->width || !v->height || (v->width | v->height) & 1 || !v->fps || !v->bitrate) { *error = GAB_BAD_ARGUMENT; return 0; }
    coder *c = coder_open(v, error); if (!c) return 0;
    uint32_t id = *error ? 0 : gab_table_put(&encoders, c); if (!id) { if (!*error) *error = GAB_NO_MEMORY; coder_close(c); }
    return id;
}
int32_t gab_encoder_push(uint32_t id, uint32_t frame, int64_t pts_us, uint32_t key) {
    if (gab_vp8_owns(id)) return gab_vp8_encoder_push(id, frame, pts_us, key);
    coder *c = gab_table_use(&encoders, id); if (!c) return GAB_BAD_HANDLE;
    gab_picture_data *f = gab_frame_use(frame); if (!f) { gab_table_done(&encoders, id); return GAB_BAD_HANDLE; }
    piece *p = piece_new(0, pts_us); int32_t rc = p ? GAB_OK : GAB_NO_MEMORY;
    if (p) { atomic_fetch_add(&f->holders, 1); p->picture = f; p->key = key; }
    gab_frame_done(frame); gab_mutex_take(&c->lock);
    if (p && c->broke) { rc = GAB_NOT_SUPPORTED; piece_free(p); }
    /* An encoder that does not keep up leaves pictures out, and says so. */
    else if (p && c->in.n >= MOST && !key) { gab_picture_drop(p->picture); p->picture = NULL; put(&c->out, p); gab_changed(&c->change); }
    else if (p) { put(&c->in, p); gab_changed(&c->change); }
    gab_mutex_give(&c->lock); gab_table_done(&encoders, id); return rc;
}
int32_t gab_encoder_next(uint32_t id, uint8_t *out, size_t cap, gab_packet *k, uint32_t timeout_ms) {
    if (gab_vp8_owns(id)) return gab_vp8_encoder_next(id, out, cap, k, timeout_ms);
    coder *c = gab_table_use(&encoders, id); if (!c) return GAB_BAD_HANDLE;
    int32_t rc; gab_mutex_take(&c->lock); piece *p = coder_next(c, timeout_ms, &rc);
    if (p && p->n > cap) rc = GAB_TOO_SMALL; else if (p) { memcpy(out, p->data, p->n); *k = (gab_packet){ p->pts_us, (uint32_t)p->n, p->key && p->n, p->took_us, gab_stream_is_spare(c->config.codec, p->data, p->n) }; piece_free(take(&c->out)); }
    gab_mutex_give(&c->lock); gab_table_done(&encoders, id); return rc;
}
int32_t gab_encoder_bitrate(uint32_t id, uint32_t bits) { if (gab_vp8_owns(id)) return gab_vp8_encoder_bitrate(id, bits); coder *c = gab_table_use(&encoders, id); if (!c) return GAB_BAD_HANDLE; atomic_store(&c->bits, bits); gab_table_done(&encoders, id); return GAB_OK; }
int32_t gab_encoder_close(uint32_t id) { if (gab_vp8_owns(id)) return gab_vp8_close(id); coder *c = gab_table_take(&encoders, id); if (!c) return GAB_BAD_HANDLE; coder_close(c); return GAB_OK; }

/* Always NV12, as on Linux. */
uint32_t gab_decoder_open(uint32_t codec, uint32_t format, int32_t *error) {
    (void)format; *error = GAB_NOT_SUPPORTED; if (codec == GAB_VP8) return gab_vp8_decoder_open(GAB_NV12, error);
    if (codec > GAB_VP9 || !(gab_video_can(codec) & GAB_SHOWS)) return 0;
    gab_video_config v = { .codec = codec }; coder *c = coder_open(&v, error); if (!c) return 0;
    uint32_t id = *error ? 0 : gab_table_put(&decoders, c); if (!id) { if (!*error) *error = GAB_NO_MEMORY; coder_close(c); }
    return id;
}
int32_t gab_decoder_push(uint32_t id, const uint8_t *data, size_t n, int64_t pts_us) {
    if (gab_vp8_owns(id)) return gab_vp8_decoder_push(id, data, n, pts_us);
    if (!n) return GAB_OK;
    coder *c = gab_table_use(&decoders, id); if (!c) return GAB_BAD_HANDLE;
    /* The decoder of Microsoft waits for the delimiter that browsers leave out. */
    static const uint8_t delimiter[2] = { 0x12, 0 }; size_t more = c->config.codec == GAB_AV1 && !gab_av1_is_delimited(data, n) ? sizeof delimiter : 0;
    piece *p = piece_new(more + n, pts_us); int32_t rc = p ? GAB_OK : GAB_NO_MEMORY; if (p) { memcpy(p->data, delimiter, more); memcpy(p->data + more, data, n); }
    gab_mutex_take(&c->lock);
    if (p && (c->broke || (!c->runs && !gab_stream_is_key(c->config.codec, data, n, false)))) { rc = GAB_NOT_SUPPORTED; piece_free(p); } else if (p) { c->runs = true; put(&c->in, p); gab_changed(&c->change); }
    gab_mutex_give(&c->lock); gab_table_done(&decoders, id); return rc;
}
int32_t gab_decoder_next(uint32_t id, gab_picture *out, uint32_t timeout_ms) {
    if (gab_vp8_owns(id)) return gab_vp8_decoder_next(id, out, timeout_ms);
    coder *c = gab_table_use(&decoders, id); if (!c) return GAB_BAD_HANDLE;
    int32_t rc; gab_mutex_take(&c->lock); piece *p = coder_next(c, timeout_ms, &rc); if (p) take(&c->out);
    gab_mutex_give(&c->lock); gab_table_done(&decoders, id); if (!p) return rc;
    uint32_t frame = gab_frame_wrap(p->picture); p->picture = NULL; *out = (gab_picture){ .pts_us = p->pts_us, .frame = frame, .decode_us = p->took_us }; piece_free(p); return frame ? GAB_OK : GAB_NO_MEMORY;
}
int32_t gab_decoder_close(uint32_t id) { if (gab_vp8_owns(id)) return gab_vp8_close(id); coder *c = gab_table_take(&decoders, id); if (!c) return GAB_BAD_HANDLE; coder_close(c); return GAB_OK; }
