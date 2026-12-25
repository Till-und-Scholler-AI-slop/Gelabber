/* A picture takes the processor many milliseconds, and whoever hands it over also moves the voices. So each encoder and
 * decoder has a thread. */
#include "gab_vp8.h"
#include "gab_picture.h"
#include "gab_streams.h"
#include <vpx/vp8cx.h>
#include <vpx/vp8dx.h>
#include <vpx/vpx_decoder.h>
#include <vpx/vpx_encoder.h>

static gab_table encoders = GAB_TABLE_INIT(GAB_VP8_ENCODER), decoders = GAB_TABLE_INIT(GAB_VP8_DECODER);
/* More pictures than this in front of an encoder only grow older. */
#define MOST 2

typedef struct piece { struct piece *next; int64_t pts_us; uint32_t frame, took_us; bool key, spare; size_t n; uint8_t data[]; } piece;
typedef struct { piece *first, **last; uint32_t n; } queue;
typedef struct {
    gab_mutex lock; gab_change change; queue in, out; bool encodes, stop, gone, broke, runs; uint32_t bits, format;
    /* only for the thread */
    gab_video_config config; vpx_codec_enc_cfg_t how; vpx_codec_ctx_t vpx; bool made, odd; int64_t first_us, last;
} coder;

static void put(queue *q, piece *p) { p->next = NULL; if (!q->first) q->last = &q->first; *q->last = p; q->last = &p->next; q->n++; }
static piece *take(queue *q) { piece *p = q->first; if (p) { q->first = p->next; q->n--; } return p; }
static piece *piece_new(const void *data, size_t n, int64_t pts_us) { piece *p = malloc(sizeof *p + n); if (p) { *p = (piece){ .pts_us = pts_us, .n = n }; if (n) memcpy(p->data, data, n); } return p; }
static void piece_free(piece *p) { if (p->frame) gab_frame_drop(p->frame); free(p); }
static void hand_out(coder *c, piece *p) { gab_mutex_take(&c->lock); put(&c->out, p); gab_changed(&c->change); gab_mutex_give(&c->lock); }

/* ---- encoding ---- */
static bool begin(coder *c) {
    const gab_video_config *v = &c->config; vpx_codec_enc_cfg_t *h = &c->how; uint64_t pixels = (uint64_t)v->width * v->height;
    if (vpx_codec_enc_config_default(vpx_codec_vp8_cx(), h, 0)) return false;
    int parts = pixels >= 1920 * 1080 ? 2 : pixels > 640 * 360 ? 1 : 0;
    h->g_w = v->width; h->g_h = v->height; h->g_threads = 1u << parts; h->g_timebase = (struct vpx_rational){ 1, 1000000 }; h->g_lag_in_frames = 0; h->kf_mode = VPX_KF_DISABLED;
    h->rc_end_usage = VPX_CBR; h->rc_target_bitrate = v->bitrate / 1000; h->rc_min_quantizer = 2; h->rc_max_quantizer = 56; h->rc_undershoot_pct = 100; h->rc_overshoot_pct = 15;
    h->rc_buf_sz = 1000; h->rc_buf_initial_sz = 500; h->rc_buf_optimal_sz = 600; h->rc_dropframe_thresh = 30;
    if (vpx_codec_enc_init(&c->vpx, vpx_codec_vp8_cx(), h, 0)) return false;
    c->made = true; int most = (int)(h->rc_buf_optimal_sz * v->fps / 20);
    /* 4K is too much for the finer search; a key frame takes at most half of the buffer. */
    return !vpx_codec_control(&c->vpx, VP8E_SET_CPUUSED, pixels > 2560 * 1440 ? -12 : -8) && !vpx_codec_control(&c->vpx, VP8E_SET_TOKEN_PARTITIONS, parts)
        && !vpx_codec_control(&c->vpx, VP8E_SET_STATIC_THRESHOLD, 1) && !vpx_codec_control(&c->vpx, VP8E_SET_MAX_INTRA_BITRATE_PCT, most < 300 ? 300 : most);
}
static bool encode(coder *c, piece *p, uint32_t bits) {
    if (bits / 1000 != c->how.rc_target_bitrate) { c->how.rc_target_bitrate = bits / 1000; if (vpx_codec_enc_config_set(&c->vpx, &c->how)) return false; }
    uint64_t began = gab_now_ns(); gab_look l; if (!gab_frame_look(p->frame, false, &l)) return false;
    uint32_t w = c->config.width, h = c->config.height; gab_picture_data *fit = NULL; vpx_image_t in;
    if (l.format != GAB_NV12 || l.width != w || l.height != h) {
        fit = gab_picture_fit(l.data, l.row, l.pairs, l.pair_row, l.width, l.height, l.format, w, h);
        if (fit) { l.data = fit->data; l.row = l.pair_row = fit->row; l.pairs = fit->data + h * fit->row; }
    }
    bool ok = (fit || (l.format == GAB_NV12 && l.width == w && l.height == h)) && vpx_img_wrap(&in, VPX_IMG_FMT_NV12, w, h, 1, l.data);
    if (ok) {
        in.planes[VPX_PLANE_Y] = l.data; in.planes[VPX_PLANE_U] = l.pairs; in.planes[VPX_PLANE_V] = l.pairs + 1; in.stride[VPX_PLANE_Y] = (int)l.row; in.stride[VPX_PLANE_U] = in.stride[VPX_PLANE_V] = (int)l.pair_row;
        bool key = p->key || !c->last;
        /* Time only ever goes on for it, also where a screen repeats a picture. */
        if (!c->last) c->first_us = p->pts_us - 1;
        int64_t at = p->pts_us - c->first_us; if (at <= c->last) at = c->last + 1;
        c->last = at; c->odd = !key && !c->odd; bool spare = c->config.spares && c->odd;
        vpx_enc_frame_flags_t flags = key ? VPX_EFLAG_FORCE_KF : spare ? VP8_EFLAG_NO_UPD_LAST | VP8_EFLAG_NO_UPD_GF | VP8_EFLAG_NO_UPD_ARF | VP8_EFLAG_NO_UPD_ENTROPY : 0;
        ok = !vpx_codec_encode(&c->vpx, &in, at, 1000000 / c->config.fps, flags, VPX_DL_REALTIME); p->spare = spare;
    }
    gab_frame_looked(&l); if (fit) gab_picture_drop(fit);
    if (!ok) return false;
    vpx_codec_iter_t i = NULL; const vpx_codec_cx_pkt_t *k; while ((k = vpx_codec_get_cx_data(&c->vpx, &i)) && k->kind != VPX_CODEC_CX_FRAME_PKT) {}
    /* Without a byte: it left the picture out to keep the rate. */
    piece *o = k ? piece_new(k->data.frame.buf, k->data.frame.sz, p->pts_us) : piece_new(NULL, 0, p->pts_us); if (!o) return false;
    o->key = k && k->data.frame.flags & VPX_FRAME_IS_KEY; o->spare = k && p->spare && !o->key; o->took_us = (uint32_t)((gab_now_ns() - began) / 1000); hand_out(c, o); return true;
}

/* ---- decoding ---- */
static uint8_t clip(int v) { return (uint8_t)(v < 0 ? 0 : v > 255 ? 255 : v); }
/* Browsers take VP8 for BT.709 with the narrow range, and all of ours is that. */
static void write_out(const vpx_image_t *i, gab_look *l) {
    for (uint32_t y = 0; y < l->height; y++) {
        const uint8_t *in = i->planes[0] + (ptrdiff_t)y * i->stride[0], *us = i->planes[1] + (ptrdiff_t)(y / 2) * i->stride[1], *vs = i->planes[2] + (ptrdiff_t)(y / 2) * i->stride[2]; uint8_t *restrict to = l->data + y * l->row;
        if (l->format == GAB_NV12) {
            memcpy(to, in, l->width); if (y & 1) continue;
            uint8_t *restrict pairs = l->pairs + y / 2 * l->pair_row; for (uint32_t x = 0; x < l->width / 2; x++) { pairs[2 * x] = us[x]; pairs[2 * x + 1] = vs[x]; }
        } else for (uint32_t x = 0; x < l->width; x++) {
            int k = 298 * (in[x] - 16) + 128, u = us[x / 2] - 128, v = vs[x / 2] - 128;
            to[4 * x] = clip((k + 541 * u) >> 8); to[4 * x + 1] = clip((k - 55 * u - 136 * v) >> 8); to[4 * x + 2] = clip((k + 459 * v) >> 8); to[4 * x + 3] = 255;
        }
    }
}
static bool decode(coder *c, piece *p) {
    uint64_t began = gab_now_ns(); if (vpx_codec_decode(&c->vpx, p->data, (unsigned)p->n, NULL, 0)) return false;
    vpx_codec_iter_t it = NULL; const vpx_image_t *i = vpx_codec_get_frame(&c->vpx, &it); if (!i) return true;
    int32_t error; uint32_t w = i->d_w & ~1u, h = i->d_h & ~1u, frame = w && h ? gab_frame_new(w, h, c->format, &error) : 0; gab_look l; if (!frame) return false;
    if (gab_frame_look(frame, true, &l)) { write_out(i, &l); gab_frame_looked(&l); }
    piece *o = piece_new(NULL, 0, p->pts_us); if (!o) { gab_frame_drop(frame); return false; }
    o->frame = frame; o->took_us = (uint32_t)((gab_now_ns() - began) / 1000); hand_out(c, o); return true;
}

/* ---- the thread, and the host's side ---- */
static GAB_THREAD work(void *of) {
    coder *c = of; gab_mutex_take(&c->lock);
    for (;;) {
        while (!c->stop && (c->broke || !c->in.first)) gab_await(&c->change, &c->lock, 0);
        if (c->stop) break;
        piece *p = take(&c->in); uint32_t bits = c->bits; gab_mutex_give(&c->lock);
        bool ok = c->encodes ? encode(c, p, bits) : decode(c, p); piece_free(p);
        gab_mutex_take(&c->lock);
        /* A stream that is damaged goes on with the next key frame, an encoder does not. */
        if (!ok) { if (c->encodes) c->broke = true; else c->runs = false; gab_changed(&c->change); }
    }
    c->gone = true; gab_changed(&c->change); gab_mutex_give(&c->lock); return 0;
}
static void coder_free(coder *c) {
    for (piece *p; (p = take(&c->in));) piece_free(p);
    for (piece *p; (p = take(&c->out));) piece_free(p);
    if (c->made) vpx_codec_destroy(&c->vpx);
    free(c);
}
static uint32_t coder_put(gab_table *t, coder *c, bool ok, int32_t *error) {
    *error = GAB_NOT_SUPPORTED; if (!ok) { coder_free(c); return 0; }
    *error = GAB_NO_MEMORY; if (!gab_thread(work, c)) { coder_free(c); return 0; }
    uint32_t id = gab_table_put(t, c); if (id) { *error = GAB_OK; return id; }
    gab_mutex_take(&c->lock); c->stop = true; gab_changed(&c->change); while (!c->gone) gab_await(&c->change, &c->lock, 0);
    gab_mutex_give(&c->lock); coder_free(c); return 0;
}
static coder *coder_new(bool encodes) { coder *c = calloc(1, sizeof *c); if (c) { c->lock = (gab_mutex)GAB_MUTEX_INIT; c->change = (gab_change)GAB_CHANGE_INIT; c->encodes = encodes; } return c; }
int32_t gab_vp8_close(uint32_t id) {
    coder *c = gab_table_take((id >> 8 & 15) == GAB_VP8_ENCODER ? &encoders : &decoders, id); if (!c) return GAB_BAD_HANDLE;
    gab_mutex_take(&c->lock); c->stop = true; gab_changed(&c->change); while (!c->gone) gab_await(&c->change, &c->lock, 0);
    gab_mutex_give(&c->lock); coder_free(c); return GAB_OK;
}
/* With the lock: the next piece, or why there is none. */
static piece *coder_next(coder *c, uint32_t timeout_ms, int32_t *rc) {
    uint64_t end = gab_now_ns() + (uint64_t)timeout_ms * 1000000; while (!c->out.first && !c->broke && gab_now_ns() < end) gab_await(&c->change, &c->lock, end);
    *rc = c->out.first ? GAB_OK : c->broke ? GAB_NOT_SUPPORTED : GAB_TIMEOUT; return c->out.first;
}

uint32_t gab_vp8_encoder_open(const gab_video_config *v, int32_t *error) {
    *error = GAB_BAD_ARGUMENT; if (!v->width || !v->height || v->width > 16382 || v->height > 16382 || (v->width | v->height) & 1 || !v->fps || v->bitrate < 1000) return 0;
    coder *c = coder_new(true); if (!c) { *error = GAB_NO_MEMORY; return 0; }
    c->config = *v; c->bits = v->bitrate; return coder_put(&encoders, c, begin(c), error);
}
int32_t gab_vp8_encoder_push(uint32_t id, uint32_t frame, int64_t pts_us, uint32_t key) {
    coder *c = gab_table_use(&encoders, id); if (!c) return GAB_BAD_HANDLE;
    uint32_t held = gab_frame_share(frame); piece *p = held ? piece_new(NULL, 0, pts_us) : NULL; int32_t rc = p ? GAB_OK : held ? GAB_NO_MEMORY : GAB_BAD_HANDLE;
    gab_mutex_take(&c->lock);
    if (p && c->broke) rc = GAB_NOT_SUPPORTED;
    else if (p && c->in.n >= MOST && !key) { put(&c->out, p); p = NULL; gab_changed(&c->change); }   /* left out, and said so */
    else if (p) { p->frame = held; held = 0; p->key = key; put(&c->in, p); p = NULL; gab_changed(&c->change); }
    gab_mutex_give(&c->lock); free(p); if (held) gab_frame_drop(held);
    gab_table_done(&encoders, id); return rc;
}
int32_t gab_vp8_encoder_next(uint32_t id, uint8_t *out, size_t cap, gab_packet *k, uint32_t timeout_ms) {
    coder *c = gab_table_use(&encoders, id); if (!c) return GAB_BAD_HANDLE;
    int32_t rc; gab_mutex_take(&c->lock); piece *p = coder_next(c, timeout_ms, &rc);
    if (p && p->n > cap) rc = GAB_TOO_SMALL; else if (p) { memcpy(out, p->data, p->n); *k = (gab_packet){ p->pts_us, (uint32_t)p->n, p->key, p->took_us, p->spare }; piece_free(take(&c->out)); }
    gab_mutex_give(&c->lock); gab_table_done(&encoders, id); return rc;
}
int32_t gab_vp8_encoder_bitrate(uint32_t id, uint32_t bits) {
    coder *c = gab_table_use(&encoders, id); if (!c) return GAB_BAD_HANDLE;
    gab_mutex_take(&c->lock); c->bits = bits < 1000 ? 1000 : bits; gab_mutex_give(&c->lock); gab_table_done(&encoders, id); return GAB_OK;
}
uint32_t gab_vp8_decoder_open(uint32_t format, int32_t *error) {
    coder *c = coder_new(false); if (!c) { *error = GAB_NO_MEMORY; return 0; }
    vpx_codec_dec_cfg_t how = { .threads = 2 }; c->format = format; c->made = !vpx_codec_dec_init(&c->vpx, vpx_codec_vp8_dx(), &how, 0); return coder_put(&decoders, c, c->made, error);
}
int32_t gab_vp8_decoder_push(uint32_t id, const uint8_t *data, size_t n, int64_t pts_us) {
    if (!n) return GAB_OK;
    coder *c = gab_table_use(&decoders, id); if (!c) return GAB_BAD_HANDLE;
    piece *p = piece_new(data, n, pts_us); int32_t rc = p ? GAB_OK : GAB_NO_MEMORY; bool key = gab_stream_is_key(GAB_VP8, data, n, false);
    gab_mutex_take(&c->lock);
    if (p && !c->runs && !key) { rc = GAB_NOT_SUPPORTED; free(p); } else if (p) { c->runs = true; put(&c->in, p); gab_changed(&c->change); }
    gab_mutex_give(&c->lock); gab_table_done(&decoders, id); return rc;
}
int32_t gab_vp8_decoder_next(uint32_t id, gab_picture *out, uint32_t timeout_ms) {
    coder *c = gab_table_use(&decoders, id); if (!c) return GAB_BAD_HANDLE;
    int32_t rc; gab_mutex_take(&c->lock); piece *p = coder_next(c, timeout_ms, &rc);
    if (p) { *out = (gab_picture){ .pts_us = p->pts_us, .frame = p->frame, .decode_us = p->took_us }; free(take(&c->out)); }
    gab_mutex_give(&c->lock); gab_table_done(&decoders, id); return rc;
}
