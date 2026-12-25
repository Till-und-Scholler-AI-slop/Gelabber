#include "gab_streams.h"
#include <stdbool.h>
#include <string.h>

typedef struct { const uint8_t *p; size_t bits, at; bool bad; } reader;
static uint32_t get(reader *r, int n) {
    uint32_t v = 0;
    for (; n > 0; n--) {
        if (r->at >= r->bits) { r->bad = true; return 0; }
        v = v << 1 | (r->p[r->at / 8] >> (7 - r->at % 8) & 1); r->at++;
    }
    return v;
}

/* ---- VP9: the head of a frame, section 6.2 of its specification ---- */
int gab_vp9_stream(const uint8_t *data, size_t n, gab_stream *s) {
    reader r = { data, n * 8, 0, false };
    if (get(&r, 2) != 2) return -1;
    uint32_t profile = get(&r, 1) | get(&r, 1) << 1; if (profile == 3) get(&r, 1);
    if (get(&r, 1)) return 0;                       /* shows a picture that is known already */
    if (get(&r, 1)) return r.bad ? -1 : 0;          /* no key frame */
    get(&r, 2);
    if (get(&r, 24) != 0x498342) return -1;
    uint32_t depth = profile >= 2 ? (get(&r, 1) ? 12 : 10) : 8, space = get(&r, 3), full = 1, chroma = 1;
    if (space != 7) { full = get(&r, 1); if (profile & 1) { uint32_t x = get(&r, 1), y = get(&r, 1); get(&r, 1); chroma = x ? (y ? 1 : 2) : 3; } } else { if (profile & 1) get(&r, 1); chroma = 3; }
    s->width = get(&r, 16) + 1; s->height = get(&r, 16) + 1;
    if (r.bad) return -1;
    uint64_t pixels = (uint64_t)s->width * s->height;
    uint8_t level = pixels <= 983040 ? 31 : pixels <= 2228224 ? 41 : pixels <= 8912896 ? 51 : 61;
    const uint8_t box[12] = { 1, 0, 0, 0, (uint8_t)profile, level, (uint8_t)(depth << 4 | chroma << 1 | full), 1, 1, 1, 0, 0 };
    memcpy(s->box, box, s->len = sizeof box);
    return 1;
}

/* ---- AV1: units ("OBU"), section 5.3 and 5.5 ---- */
enum { SEQUENCE = 1, DELIMITER = 2, PADDING = 15 };
typedef struct { uint32_t type; size_t begin, payload, end; } unit;
static bool next_unit(const uint8_t *p, size_t n, size_t at, unit *u) {
    if (at >= n || p[at] & 0x80) return false;
    u->begin = at; u->type = p[at] >> 3 & 15; bool ext = p[at] & 4, sized = p[at] & 2; at += ext ? 2 : 1;
    uint64_t len = 0;
    if (sized) {
        for (int i = 0; ; i++) { if (at >= n || i == 8) return false; len |= (uint64_t)(p[at] & 0x7f) << (7 * i); if (!(p[at++] & 0x80)) break; }
    } else { if (at > n) return false; len = n - at; }
    if (at > n || len > n - at) return false;
    u->payload = at; u->end = at + (size_t)len; return true;
}
static void skip_timing(reader *r, bool *model, int *delay_bits) {
    get(r, 32); get(r, 32);
    if (get(r, 1)) { int zeros = 0; while (!r->bad && !get(r, 1)) zeros++; get(r, zeros < 32 ? zeros : 0); }
    if ((*model = get(r, 1))) { *delay_bits = (int)get(r, 5) + 1; get(r, 32); get(r, 10); }
}
static bool sequence(const uint8_t *p, size_t n, gab_stream *s) {
    reader r = { p, n * 8, 0, false };
    uint32_t profile = get(&r, 3), level = 0, tier = 0; get(&r, 1); bool reduced = get(&r, 1);
    if (reduced) level = get(&r, 5);
    else {
        bool model = false; int delay_bits = 0; if (get(&r, 1)) skip_timing(&r, &model, &delay_bits);
        bool initial = get(&r, 1); uint32_t points = get(&r, 5) + 1;
        for (uint32_t i = 0; i < points && !r.bad; i++) {
            get(&r, 12); uint32_t l = get(&r, 5), t = l > 7 ? get(&r, 1) : 0; if (!i) { level = l; tier = t; }
            if (model && get(&r, 1)) { get(&r, delay_bits); get(&r, delay_bits); get(&r, 1); }
            if (initial && get(&r, 1)) get(&r, 4);
        }
    }
    int wbits = (int)get(&r, 4) + 1, hbits = (int)get(&r, 4) + 1; s->width = get(&r, wbits) + 1; s->height = get(&r, hbits) + 1;
    if (!reduced && get(&r, 1)) get(&r, 7);
    get(&r, 3);
    if (!reduced) {
        get(&r, 4); bool order = get(&r, 1); if (order) get(&r, 2);
        uint32_t tools = get(&r, 1) ? 2 : get(&r, 1); if (tools > 0) { if (!get(&r, 1)) get(&r, 1); }
        if (order) get(&r, 3);
    }
    get(&r, 3);
    bool high = get(&r, 1), twelve = profile == 2 && high ? get(&r, 1) : false, mono = profile == 1 ? false : get(&r, 1); uint32_t x = 1, y = 1, place = 0;
    uint32_t primaries = 2, transfer = 2, matrix = 2; if (get(&r, 1)) { primaries = get(&r, 8); transfer = get(&r, 8); matrix = get(&r, 8); }
    if (!mono) {
        if (primaries == 1 && transfer == 13 && matrix == 0) x = y = 0;
        else {
            get(&r, 1);
            if (profile == 1) x = y = 0; else if (profile == 2) { if (twelve) { x = get(&r, 1); y = x ? get(&r, 1) : 0; } else { x = 1; y = 0; } }
            if (x && y) place = get(&r, 2);
        }
    }
    s->box[0] = 0x81; s->box[1] = (uint8_t)(profile << 5 | level); s->box[3] = 0;
    s->box[2] = (uint8_t)(tier << 7 | (uint32_t)high << 6 | (uint32_t)twelve << 5 | (uint32_t)mono << 4 | x << 3 | y << 2 | place);
    return !r.bad;
}
int gab_av1_stream(const uint8_t *data, size_t n, gab_stream *s) {
    unit u; bool any = false;
    for (size_t at = 0; next_unit(data, n, at, &u); at = u.end) {
        any = true; if (u.type != SEQUENCE) continue;
        size_t len = u.end - u.begin; if (len + 4 > sizeof s->box || !sequence(data + u.payload, u.end - u.payload, s)) return -1;
        memcpy(s->box + 4, data + u.begin, len); s->len = 4 + len;
        return 1;
    }
    return any ? 0 : -1;
}
size_t gab_av1_strip(const uint8_t *data, size_t n, uint8_t *out) {
    unit u; size_t len = 0;
    for (size_t at = 0; next_unit(data, n, at, &u); at = u.end) {
        if (u.type == DELIMITER || u.type == PADDING) continue;
        memcpy(out + len, data + u.begin, u.end - u.begin); len += u.end - u.begin;
    }
    return len;
}

void gab_av1_keep(gab_av1_head *h, const uint8_t *data, size_t n) {
    unit u; if (n > 4 && data[0] == 0x81) { data += 4; n -= 4; }
    for (size_t at = 0; next_unit(data, n, at, &u); at = u.end) if (u.type == SEQUENCE && u.end - u.begin <= sizeof h->data) { memcpy(h->data, data + u.begin, h->len = u.end - u.begin); return; }
}
size_t gab_av1_complete(const gab_av1_head *h, const uint8_t *data, size_t n, uint8_t *out) {
    unit u; size_t before = 0; bool first = true, has = false;
    for (size_t at = 0; next_unit(data, n, at, &u); at = u.end) { has |= u.type == SEQUENCE; if (first && u.type == DELIMITER) before = u.end; first = false; }
    size_t len = has || first ? 0 : h->len; memcpy(out, data, before); memcpy(out + before, h->data, len); memcpy(out + before + len, data + before, n - before); return n + len;
}
bool gab_av1_is_delimited(const uint8_t *data, size_t n) { unit u; return next_unit(data, n, 0, &u) && u.type == DELIMITER; }

bool gab_stream_is_key(uint32_t codec, const uint8_t *p, size_t n, bool runs) {
    if (codec == GAB_VP8) return n > 9 && !(p[0] & 1) && p[3] == 0x9d && p[4] == 0x01 && p[5] == 0x2a;
    gab_stream s; if (codec == GAB_VP9) return gab_vp9_stream(p, n, &s) == 1;
    if (codec == GAB_AV1) return gab_av1_stream(p, n, &s) == 1;
    bool key = false;
    for (size_t i = 0; i + 3 < n; i++) if (!p[i] && !p[i + 1] && p[i + 2] == 1) { int t = codec == GAB_H264 ? p[i + 3] & 31 : p[i + 3] >> 1 & 63; runs |= t == (codec == GAB_H264 ? 7 : 33); key |= codec == GAB_H264 ? t == 5 : t >= 16 && t <= 21; }
    return key && runs;
}

bool gab_stream_is_spare(uint32_t codec, const uint8_t *p, size_t n) {
    bool any = false; if (codec > GAB_HEVC) return false;
    for (size_t i = 0; i + 4 < n; i++) {
        if (p[i] || p[i + 1] || p[i + 2] != 1) continue;
        uint8_t head = p[i + 3]; bool slice, spare;
        if (codec == GAB_H264) { slice = (head & 31) >= 1 && (head & 31) <= 5; spare = !(head >> 5 & 3); }
        else { int t = head >> 1 & 63; slice = t < 32; spare = (t < 16 && !(t & 1)) || (p[i + 4] & 7) > 1; }   /* the second byte ends with the layer in time, from 1 */
        if (slice && !spare) return false;
        any |= slice; i += 3;
    }
    return any;
}
