/* Encoders and decoders on Linux. Those of the graphics card come first; the others are for whoever asks for software. */
#include "gab_gst.h"
#include "gab_notes.h"
#include "gab_streams.h"
#include <stdio.h>

static gab_table encoders = GAB_TABLE_INIT(4), decoders = GAB_TABLE_INIT(5);
static const char *const H264_CARD[] = { "nvh264enc", "vah264enc", "vah264lpenc", "vaapih264enc", NULL }, *const H264_SOFT[] = { "x264enc", "openh264enc", NULL };
static const char *const HEVC_CARD[] = { "nvh265enc", "vah265enc", "vah265lpenc", "vaapih265enc", NULL };
static const char *const AV1_CARD[] = { "nvav1enc", "vaav1enc", "vaav1lpenc", NULL }, *const VP8_SOFT[] = { "vp8enc", NULL }, *const NONE[] = { NULL };
/* AV1 only from the graphics card, both ways: by itself no ordinary processor codes or shows a large Live without a hitch. */
static const char *const SHOWS[5][5] = { { "vah264dec", "nvh264dec", "avdec_h264", "openh264dec", NULL }, { "vah265dec", "nvh265dec", "avdec_h265", NULL }, { "vaav1dec", "nvav1dec", NULL }, { "vavp9dec", "nvvp9dec", "vp9dec", NULL }, { "vp8dec", NULL } };
static const char *const *const ON_CARD[5] = { H264_CARD, HEVC_CARD, AV1_CARD, NONE, NONE }, *const *const ON_PROCESSOR[5] = { H264_SOFT, NONE, NONE, NONE, VP8_SOFT };
/* Tests put the coders of the processor in the place of a card that codes and shows AV1. */
static const char *const AV1_PRETENDS[] = { "av1enc", NULL }, *const AV1_PRETENDS_SHOWING[] = { "dav1ddec", "av1dec", NULL }; static _Atomic bool pretends;
void gab_stand_in_card(uint32_t on) { atomic_store(&pretends, on); }
/* What stands between an encoder and whoever takes its packets, and before a decoder. */
static const char *const PARSERS[5] = { "h264parse", "h265parse", "av1parse", "identity", "identity" };
static const char *coder_of(uint32_t codec, bool software) {
    const char *const parser[] = { PARSERS[codec], NULL }, *const *from = software ? ON_PROCESSOR[codec] : codec == GAB_AV1 && atomic_load(&pretends) ? AV1_PRETENDS : ON_CARD[codec];
    const char *part = gab_gst_first(from); return part && gab_gst_first(parser) ? part : NULL;
}
static const char *shower_of(uint32_t codec) { return gab_gst_first(codec == GAB_AV1 && atomic_load(&pretends) ? AV1_PRETENDS_SHOWING : SHOWS[codec]); }

uint32_t gab_video_can(uint32_t codec) {
    if (codec > GAB_VP8) return 0;
    return (shower_of(codec) ? GAB_SHOWS : 0) | (coder_of(codec, true) ? GAB_CODES : 0) | (coder_of(codec, false) ? GAB_CODES_IN_HARDWARE : 0);
}

static bool put_in(gab_chain *c, const uint8_t *data, size_t n, int64_t pts_us) {
    GstBuffer *b = gab_gst.gst_buffer_new_allocate(NULL, n, NULL); if (!b) return false;
    gab_gst.gst_buffer_fill(b, 0, data, n); GST_BUFFER_PTS(b) = (GstClockTime)pts_us * 1000; return gab_gst.gst_app_src_push_buffer(GST_APP_SRC(c->in), b) == GST_FLOW_OK;
}

/* ---- encoder ---- */
typedef struct { gab_chain chain; notes in; uint32_t codec, shape, bits, fps, most; const char *part; GstSample *waits; gab_av1_head head; } encoder;
/* What each of them calls the same wishes: a steady rate, no pictures from the future, key frames only when asked. Only the
 * encoder of NVIDIA can leave pictures out of what later ones build on. */
static void wishes(const char *part, uint32_t bits, bool spares, char *out, size_t cap) {
    uint32_t k = bits < 1000 ? 1 : bits / 1000;
    if (!strcmp(part, "nvav1enc")) snprintf(out, cap, "preset=p3 tune=ultra-low-latency rc-mode=cbr bframes=0 zerolatency=true gop-size=-1 bitrate=%u", k);
    /* One picture to a group and one to build on: none is held back for a later one. */
    else if (!strncmp(part, "vaav1", 5)) snprintf(out, cap, "rate-control=cbr gf-group-size=1 ref-frames=1 key-int-max=1024 target-usage=6 bitrate=%u", k);
    else if (!strcmp(part, "av1enc")) snprintf(out, cap, "usage-profile=realtime cpu-used=10 end-usage=cbr lag-in-frames=0 keyframe-max-dist=100000 row-mt=true target-bitrate=%u", k);
    else if (!strcmp(part, "vp8enc")) snprintf(out, cap, "deadline=1 cpu-used=-8 threads=4 token-partitions=2 end-usage=cbr lag-in-frames=0 keyframe-mode=disabled min-quantizer=2 max-quantizer=56 undershoot=100 overshoot=15 "
        "buffer-size=1000 buffer-initial-size=500 buffer-optimal-size=600 dropframe-threshold=30 static-threshold=1 max-intra-bitrate=900 target-bitrate=%u", k * 1000);
    else if (!strncmp(part, "nv", 2)) snprintf(out, cap, "zerolatency=true rc-mode=cbr bframes=0 gop-size=-1 bitrate=%u%s", k, spares ? " nonref-p=true" : "");
    else if (!strncmp(part, "vaapi", 5)) snprintf(out, cap, "rate-control=cbr max-bframes=0 keyframe-period=0 bitrate=%u", k);
    else if (!strncmp(part, "va", 2)) snprintf(out, cap, "rate-control=cbr b-frames=0 key-int-max=1024 target-usage=6 bitrate=%u", k);
    else if (!strcmp(part, "x264enc")) snprintf(out, cap, "tune=zerolatency speed-preset=superfast bframes=0 key-int-max=1000000 bitrate=%u", k);
    else snprintf(out, cap, "rate-control=bitrate complexity=low usage-type=camera gop-size=1000000 bitrate=%u", bits);
}
static void encoder_free(encoder *e) { if (e->waits) gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(e->waits)); gab_chain_close(&e->chain); free(e); }
uint32_t gab_encoder_open(gab_video_config *c, int32_t *error, int32_t *system_error) {
    static const char *const PACKETS[5] = { "h264parse config-interval=-1 ! video/x-h264,stream-format=byte-stream,alignment=au", "h265parse config-interval=-1 ! video/x-h265,stream-format=byte-stream,alignment=au",
        "av1parse ! video/x-av1,stream-format=obu-stream,alignment=tu", "video/x-vp9", "video/x-vp8" };
    *error = GAB_NOT_SUPPORTED; *system_error = 0; if (c->codec > GAB_VP8) return 0;
    if (!c->width || !c->height || (c->width | c->height) & 1 || !c->fps || !c->bitrate) { *error = GAB_BAD_ARGUMENT; return 0; }
    const char *part = coder_of(c->codec, c->software); if (!part) return 0;
    encoder *e = calloc(1, sizeof *e); if (!e) { *error = GAB_NO_MEMORY; return 0; }
    char how[512], text[1024]; e->most = c->software ? 3 : 8; e->in.lock = (gab_lock)GAB_LOCK_INIT; e->codec = c->codec; e->bits = c->bitrate; e->fps = c->fps; e->part = part; wishes(part, c->bitrate, c->spares, how, sizeof how);
    snprintf(text, sizeof text, "appsrc name=in is-live=true format=time ! videoconvert ! videoscale ! video/x-raw,format={NV12,I420},width=%u,height=%u,colorimetry=bt709 ! %s name=coder %s ! "
             "%s ! appsink name=out sync=false", c->width, c->height, part, how, PACKETS[c->codec]);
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
    /* More than these would only grow older inside. What is only noted counts as left out once a later one comes. */
    bool full = !key && notes_count(&e->in) >= e->most;
    if (!rc) { note_down(&e->in, pts_us); if (!full && !put_in(&e->chain, f->data, f->size, pts_us)) rc = GAB_NOT_SUPPORTED; }
    gab_frame_done(frame); gab_table_done(&encoders, id); return rc;
}
int32_t gab_encoder_next(uint32_t id, uint8_t *out, size_t cap, gab_packet *p, uint32_t timeout_ms) {
    encoder *e = gab_table_use(&encoders, id); if (!e) return GAB_BAD_HANDLE; int32_t rc = GAB_TIMEOUT; GstMapInfo m; note n;
    if (!e->waits) e->waits = gab_gst.gst_app_sink_try_pull_sample(GST_APP_SINK(e->chain.out), (GstClockTime)timeout_ms * 1000000);
    GstBuffer *b = e->waits ? gab_gst.gst_sample_get_buffer(e->waits) : NULL;
    if (!e->waits) { if (gab_chain_broke(&e->chain)) rc = GAB_NOT_SUPPORTED; }
    else if (!b || !gab_gst.gst_buffer_map(b, &m, GST_MAP_READ)) rc = GAB_NOT_SUPPORTED;
    else {
        int64_t pts = gab_chain_pts(e->waits); bool key = !GST_BUFFER_FLAG_IS_SET(b, GST_BUFFER_FLAG_DELTA_UNIT);
        if (e->codec == GAB_AV1) gab_av1_keep(&e->head, m.data, m.size);
        if (m.size + e->head.len > cap) rc = GAB_TOO_SMALL;      /* the packet stays for a bigger buffer */
        else {
            bool any = note_take(&e->in, pts, &n);
            /* The encoder left out the picture before this one. The packet stays for the next call. */
            if (any && n.pts_us < pts) { *p = (gab_packet){ .pts_us = n.pts_us }; gab_gst.gst_buffer_unmap(b, &m); gab_table_done(&encoders, id); return GAB_OK; }
            size_t len = m.size; if (key && e->codec == GAB_AV1) len = gab_av1_complete(&e->head, m.data, m.size, out); else memcpy(out, m.data, m.size);
            *p = (gab_packet){ pts, (uint32_t)len, key, any ? (uint32_t)(gab_now_ns() / 1000 - n.at) : 0, gab_stream_is_spare(e->codec, m.data, m.size) }; rc = GAB_OK;
        }
        gab_gst.gst_buffer_unmap(b, &m);
    }
    if (rc != GAB_TOO_SMALL && e->waits) { gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(e->waits)); e->waits = NULL; }
    gab_table_done(&encoders, id); return rc;
}
int32_t gab_encoder_bitrate(uint32_t id, uint32_t bits) {
    encoder *e = gab_table_use(&encoders, id); if (!e) return GAB_BAD_HANDLE;
    bool whole = !strcmp(e->part, "openh264enc") || !strcmp(e->part, "vp8enc"), aims = !strcmp(e->part, "vp8enc") || !strcmp(e->part, "av1enc");
    if (bits != e->bits) { gab_gst.g_object_set(e->chain.coder, aims ? "target-bitrate" : "bitrate", whole ? bits : bits < 1000 ? 1 : bits / 1000, NULL); e->bits = bits; }
    gab_table_done(&encoders, id); return GAB_OK;
}
int32_t gab_encoder_close(uint32_t id) { encoder *e = gab_table_take(&encoders, id); if (!e) return GAB_BAD_HANDLE; encoder_free(e); return GAB_OK; }

/* ---- decoder ---- */
/* Always NV12, whatever was asked for: the way there costs nothing, and `gab_frame_read` knows the colours of HD, which GStreamer
 * would guess from the size where the stream says nothing. */
typedef struct { gab_chain chain; notes in; uint32_t codec; bool runs; } decoder;
static void decoder_free(decoder *d) { gab_chain_close(&d->chain); free(d); }
static bool decoder_start(decoder *d) {
    static const char *const kinds[5] = { "video/x-h264,stream-format=byte-stream,alignment=au", "video/x-h265,stream-format=byte-stream,alignment=au", "video/x-av1,stream-format=obu-stream,alignment=tu", "video/x-vp9", "video/x-vp8" };
    const char *part = shower_of(d->codec); char text[1024]; if (!part) return false;
    snprintf(text, sizeof text, "appsrc name=in is-live=true format=time caps=\"%s\" ! %s ! %s ! videoconvert ! video/x-raw,format=NV12 ! appsink name=out sync=false", kinds[d->codec], PARSERS[d->codec], part);
    gab_chain_close(&d->chain); d->in.head = d->in.count = 0; d->runs = false; return gab_chain_open(&d->chain, text) && d->chain.in;
}
uint32_t gab_decoder_open(uint32_t codec, uint32_t format, int32_t *error) {
    (void)format; *error = GAB_NOT_SUPPORTED; if (codec > GAB_VP8 || !shower_of(codec)) return 0;
    decoder *d = calloc(1, sizeof *d); if (!d) { *error = GAB_NO_MEMORY; return 0; }
    d->in.lock = (gab_lock)GAB_LOCK_INIT; d->codec = codec; if (!decoder_start(d)) { free(d); return 0; }
    uint32_t id = gab_table_put(&decoders, d); *error = id ? GAB_OK : GAB_NO_MEMORY; if (!id) decoder_free(d);
    return id;
}
int32_t gab_decoder_push(uint32_t id, const uint8_t *data, size_t n, int64_t pts_us) {
    if (!n) return GAB_OK;
    decoder *d = gab_table_use(&decoders, id); if (!d) return GAB_BAD_HANDLE; int32_t rc = GAB_OK; bool key = gab_stream_is_key(d->codec, data, n, d->runs);
    /* A chain that broke starts again with the next key frame. */
    if (!d->chain.all || gab_chain_broke(&d->chain)) rc = gab_stream_is_key(d->codec, data, n, false) && decoder_start(d) ? GAB_OK : GAB_NOT_SUPPORTED;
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
