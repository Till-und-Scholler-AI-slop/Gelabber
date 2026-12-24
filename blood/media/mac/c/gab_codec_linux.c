/* Encoders and decoders on Linux. Those of the graphics card come first; the others are for whoever asks for software. */
#include "gab_gst.h"
#include "gab_streams.h"
#include <stdio.h>

static gab_table encoders = GAB_TABLE_INIT(4), decoders = GAB_TABLE_INIT(5);
static const char *const H264_CARD[] = { "nvh264enc", "vah264enc", "vah264lpenc", "vaapih264enc", NULL }, *const H264_SOFT[] = { "x264enc", "openh264enc", NULL };
static const char *const HEVC_CARD[] = { "nvh265enc", "vah265enc", "vah265lpenc", "vaapih265enc", NULL };
/* AV1 only from the graphics card: by itself no ordinary processor shows a large Live without a hitch. */
static const char *const SHOWS[4][5] = { { "vah264dec", "nvh264dec", "avdec_h264", "openh264dec", NULL }, { "vah265dec", "nvh265dec", "avdec_h265", NULL }, { "vaav1dec", "nvav1dec", NULL }, { "vavp9dec", "nvvp9dec", "vp9dec", NULL } };

uint32_t gab_video_can(uint32_t codec) {
    if (codec > GAB_VP9) return 0;
    bool card = codec == GAB_H264 ? gab_gst_first(H264_CARD) != NULL : codec == GAB_HEVC && gab_gst_first(HEVC_CARD) != NULL, soft = codec == GAB_H264 && gab_gst_first(H264_SOFT);
    return (gab_gst_first(SHOWS[codec]) ? GAB_SHOWS : 0) | (card || soft ? GAB_CODES : 0) | (card ? GAB_CODES_IN_HARDWARE : 0);
}

/* ---- what went in and has not come out ---- */
#define DEPTH 64
typedef struct { int64_t pts_us; uint64_t at; } note;
typedef struct { gab_lock lock; note notes[DEPTH]; uint32_t head, count; } notes;
static void note_down(notes *n, int64_t pts) { gab_lock_take(&n->lock); if (n->count == DEPTH) { n->head++; n->count--; } n->notes[(n->head + n->count++) % DEPTH] = (note){ pts, gab_now_ns() / 1000 }; gab_lock_give(&n->lock); }
/* The oldest one if it is not younger than `pts`. */
static bool note_take(notes *n, int64_t pts, note *out) {
    gab_lock_take(&n->lock); bool any = n->count && n->notes[n->head % DEPTH].pts_us <= pts; if (any) { *out = n->notes[n->head++ % DEPTH]; n->count--; }
    gab_lock_give(&n->lock); return any;
}
static bool put_in(gab_chain *c, const uint8_t *data, size_t n, int64_t pts_us) {
    GstBuffer *b = gab_gst.gst_buffer_new_allocate(NULL, n, NULL); if (!b) return false;
    gab_gst.gst_buffer_fill(b, 0, data, n); GST_BUFFER_PTS(b) = (GstClockTime)pts_us * 1000; return gab_gst.gst_app_src_push_buffer(GST_APP_SRC(c->in), b) == GST_FLOW_OK;
}

/* ---- encoder ---- */
typedef struct { gab_chain chain; notes in; uint32_t shape, bits, fps; const char *part; GstSample *waits; } encoder;
/* What each of them calls the same wishes: a steady rate, no pictures from the future, key frames only when asked. */
static void wishes(const char *part, uint32_t bits, char *out, size_t cap) {
    uint32_t k = bits / 1000;
    if (!strncmp(part, "nv", 2)) snprintf(out, cap, "zerolatency=true rc-mode=cbr bframes=0 gop-size=-1 bitrate=%u", k);
    else if (!strncmp(part, "vaapi", 5)) snprintf(out, cap, "rate-control=cbr max-bframes=0 keyframe-period=0 bitrate=%u", k);
    else if (!strncmp(part, "va", 2)) snprintf(out, cap, "rate-control=cbr b-frames=0 key-int-max=1024 target-usage=6 bitrate=%u", k);
    else if (!strcmp(part, "x264enc")) snprintf(out, cap, "tune=zerolatency speed-preset=superfast bframes=0 key-int-max=1000000 bitrate=%u", k);
    else snprintf(out, cap, "rate-control=bitrate complexity=low usage-type=camera gop-size=1000000 bitrate=%u", bits);
}
static void encoder_free(encoder *e) { if (e->waits) gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(e->waits)); gab_chain_close(&e->chain); free(e); }
uint32_t gab_encoder_open(gab_video_config *c, int32_t *error, int32_t *system_error) {
    *error = GAB_NOT_SUPPORTED; *system_error = 0; if (c->codec > GAB_HEVC || (c->software && c->codec == GAB_HEVC)) return 0;
    if (!c->width || !c->height || (c->width | c->height) & 1 || !c->fps || !c->bitrate) { *error = GAB_BAD_ARGUMENT; return 0; }
    const char *part = gab_gst_first(c->codec == GAB_HEVC ? HEVC_CARD : c->software ? H264_SOFT : H264_CARD), *name = c->codec == GAB_HEVC ? "h265" : "h264"; if (!part) return 0;
    encoder *e = calloc(1, sizeof *e); if (!e) { *error = GAB_NO_MEMORY; return 0; }
    char how[256], text[1024]; e->in.lock = (gab_lock)GAB_LOCK_INIT; e->bits = c->bitrate; e->fps = c->fps; e->part = part; wishes(part, c->bitrate, how, sizeof how);
    snprintf(text, sizeof text, "appsrc name=in is-live=true format=time ! videoconvert ! videoscale ! video/x-raw,format={NV12,I420},width=%u,height=%u,colorimetry=bt709 ! %s name=coder %s ! "
             "%sparse config-interval=-1 ! video/x-%s,stream-format=byte-stream,alignment=au ! appsink name=out sync=false", c->width, c->height, part, how, name, name);
    if (!gab_chain_open(&e->chain, text) || !e->chain.in || !e->chain.coder) { encoder_free(e); return 0; }
    uint32_t id = gab_table_put(&encoders, e); *error = id ? GAB_OK : GAB_NO_MEMORY; if (!id) encoder_free(e);
    return id;
}
int32_t gab_encoder_push(uint32_t id, uint32_t frame, int64_t pts_us, uint32_t key) {
    encoder *e = gab_table_use(&encoders, id); if (!e) return GAB_BAD_HANDLE;
    gab_picture_data *f = gab_frame_use(frame); if (!f) { gab_table_done(&encoders, id); return GAB_BAD_HANDLE; }
    int32_t rc = gab_chain_broke(&e->chain) ? GAB_NOT_SUPPORTED : GAB_OK; uint32_t shape = f->width << 16 | f->height << 1 | f->format;
    /* With a rate that is open an encoder waits for the next picture, to see how long this one lasts. */
    if (!rc && shape != e->shape) {
        char text[256]; snprintf(text, sizeof text, "video/x-raw,format=%s,width=%u,height=%u,framerate=%u/1", f->format == GAB_NV12 ? "NV12,colorimetry=bt709" : "BGRA", f->width, f->height, e->fps);
        GstCaps *caps = gab_gst.gst_caps_from_string(text); gab_gst.gst_app_src_set_caps(GST_APP_SRC(e->chain.in), caps); gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(caps)); e->shape = shape;
    }
    if (!rc && key) gab_gst.gst_element_send_event(e->chain.out, gab_gst.gst_event_new_custom(GST_EVENT_CUSTOM_UPSTREAM, gab_gst.gst_structure_new_empty("GstForceKeyUnit")));
    if (!rc) { note_down(&e->in, pts_us); if (!put_in(&e->chain, f->data, f->size, pts_us)) rc = GAB_NOT_SUPPORTED; }
    gab_frame_done(frame); gab_table_done(&encoders, id); return rc;
}
int32_t gab_encoder_next(uint32_t id, uint8_t *out, size_t cap, gab_packet *p, uint32_t timeout_ms) {
    encoder *e = gab_table_use(&encoders, id); if (!e) return GAB_BAD_HANDLE; int32_t rc = GAB_TIMEOUT; GstMapInfo m; note n;
    if (!e->waits) e->waits = gab_gst.gst_app_sink_try_pull_sample(GST_APP_SINK(e->chain.out), (GstClockTime)timeout_ms * 1000000);
    GstBuffer *b = e->waits ? gab_gst.gst_sample_get_buffer(e->waits) : NULL;
    if (!e->waits) { if (gab_chain_broke(&e->chain)) rc = GAB_NOT_SUPPORTED; }
    else if (!b || !gab_gst.gst_buffer_map(b, &m, GST_MAP_READ)) rc = GAB_NOT_SUPPORTED;
    else {
        int64_t pts = gab_chain_pts(e->waits);
        if (m.size > cap) rc = GAB_TOO_SMALL;      /* the packet stays for a bigger buffer */
        else {
            bool any = note_take(&e->in, pts, &n);
            /* The encoder left out the picture before this one. The packet stays for the next call. */
            if (any && n.pts_us < pts) { *p = (gab_packet){ .pts_us = n.pts_us }; gab_gst.gst_buffer_unmap(b, &m); gab_table_done(&encoders, id); return GAB_OK; }
            memcpy(out, m.data, m.size); *p = (gab_packet){ pts, (uint32_t)m.size, !GST_BUFFER_FLAG_IS_SET(b, GST_BUFFER_FLAG_DELTA_UNIT), any ? (uint32_t)(gab_now_ns() / 1000 - n.at) : 0, 0 }; rc = GAB_OK;
        }
        gab_gst.gst_buffer_unmap(b, &m);
    }
    if (rc != GAB_TOO_SMALL && e->waits) { gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(e->waits)); e->waits = NULL; }
    gab_table_done(&encoders, id); return rc;
}
int32_t gab_encoder_bitrate(uint32_t id, uint32_t bits) {
    encoder *e = gab_table_use(&encoders, id); if (!e) return GAB_BAD_HANDLE;
    if (bits != e->bits) { gab_gst.g_object_set(e->chain.coder, "bitrate", !strcmp(e->part, "openh264enc") ? bits : bits / 1000, NULL); e->bits = bits; }
    gab_table_done(&encoders, id); return GAB_OK;
}
int32_t gab_encoder_close(uint32_t id) { encoder *e = gab_table_take(&encoders, id); if (!e) return GAB_BAD_HANDLE; encoder_free(e); return GAB_OK; }

/* ---- decoder ---- */
/* Always NV12, whatever was asked for: the way there costs nothing, and `gab_frame_read` knows the colours of HD, which GStreamer
 * would guess from the size where the stream says nothing. */
typedef struct { gab_chain chain; notes in; uint32_t codec; bool runs; } decoder;
static void decoder_free(decoder *d) { gab_chain_close(&d->chain); free(d); }
static bool decoder_start(decoder *d) {
    static const char *const kinds[4] = { "video/x-h264,stream-format=byte-stream,alignment=au", "video/x-h265,stream-format=byte-stream,alignment=au", "video/x-av1,stream-format=obu-stream,alignment=tu", "video/x-vp9" }, *const parsers[4] = { "h264parse", "h265parse", "av1parse", "identity" };
    const char *part = gab_gst_first(SHOWS[d->codec]); char text[1024]; if (!part) return false;
    snprintf(text, sizeof text, "appsrc name=in is-live=true format=time caps=\"%s\" ! %s ! %s ! videoconvert ! video/x-raw,format=NV12 ! appsink name=out sync=false", kinds[d->codec], parsers[d->codec], part);
    gab_chain_close(&d->chain); d->in.head = d->in.count = 0; d->runs = false; return gab_chain_open(&d->chain, text) && d->chain.in;
}
uint32_t gab_decoder_open(uint32_t codec, uint32_t format, int32_t *error) {
    (void)format; *error = GAB_NOT_SUPPORTED; if (codec > GAB_VP9 || !gab_gst_first(SHOWS[codec])) return 0;
    decoder *d = calloc(1, sizeof *d); if (!d) { *error = GAB_NO_MEMORY; return 0; }
    d->in.lock = (gab_lock)GAB_LOCK_INIT; d->codec = codec; if (!decoder_start(d)) { free(d); return 0; }
    uint32_t id = gab_table_put(&decoders, d); *error = id ? GAB_OK : GAB_NO_MEMORY; if (!id) decoder_free(d);
    return id;
}
/* Whether a picture needs nothing that came before it: also not the parameters, which `runs` says are there already. */
static bool is_key(uint32_t codec, const uint8_t *p, size_t n, bool runs) {
    gab_stream s; if (codec == GAB_VP9) return gab_vp9_stream(p, n, &s) == 1;
    if (codec == GAB_AV1) return gab_av1_stream(p, n, &s) == 1;
    bool key = false;
    for (size_t i = 0; i + 3 < n; i++) if (!p[i] && !p[i + 1] && p[i + 2] == 1) { int t = codec == GAB_H264 ? p[i + 3] & 31 : p[i + 3] >> 1 & 63; runs |= t == (codec == GAB_H264 ? 7 : 33); key |= codec == GAB_H264 ? t == 5 : t >= 16 && t <= 21; }
    return key && runs;
}
int32_t gab_decoder_push(uint32_t id, const uint8_t *data, size_t n, int64_t pts_us) {
    if (!n) return GAB_OK;
    decoder *d = gab_table_use(&decoders, id); if (!d) return GAB_BAD_HANDLE; int32_t rc = GAB_OK; bool key = is_key(d->codec, data, n, d->runs);
    /* A chain that broke starts again with the next key frame. */
    if (!d->chain.all || gab_chain_broke(&d->chain)) rc = is_key(d->codec, data, n, false) && decoder_start(d) ? GAB_OK : GAB_NOT_SUPPORTED;
    if (!rc && !d->runs && !key) rc = GAB_NOT_SUPPORTED;
    if (!rc) { d->runs = true; note_down(&d->in, pts_us); if (!put_in(&d->chain, data, n, pts_us)) rc = GAB_NOT_SUPPORTED; }
    gab_table_done(&decoders, id); return rc;
}
int32_t gab_decoder_next(uint32_t id, gab_picture *p, uint32_t timeout_ms) {
    decoder *d = gab_table_use(&decoders, id); if (!d) return GAB_BAD_HANDLE; int32_t rc = GAB_TIMEOUT; note n = { 0, 0 };
    GstSample *s = d->chain.out ? gab_gst.gst_app_sink_try_pull_sample(GST_APP_SINK(d->chain.out), (GstClockTime)timeout_ms * 1000000) : NULL;
    if (s) {
        gab_picture_data *f = gab_chain_picture(s, GAB_NV12); int64_t pts = gab_chain_pts(s); rc = GAB_NOT_SUPPORTED;
        while (note_take(&d->in, pts, &n)) {}
        if (f) { uint32_t frame = gab_frame_wrap(f); rc = frame ? GAB_OK : GAB_NO_MEMORY; *p = (gab_picture){ .pts_us = pts, .frame = frame, .decode_us = n.at ? (uint32_t)(gab_now_ns() / 1000 - n.at) : 0 }; }
        gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(s));
    }
    gab_table_done(&decoders, id); return rc;
}
int32_t gab_decoder_close(uint32_t id) { decoder *d = gab_table_take(&decoders, id); if (!d) return GAB_BAD_HANDLE; decoder_free(d); return GAB_OK; }
