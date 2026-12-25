#include "gab_picture.h"

static gab_table frames = GAB_TABLE_INIT(3);
uint64_t gab_clock_us(void) { return gab_now_ns() / 1000; }

gab_picture_data *gab_picture_new(uint32_t w, uint32_t h, uint32_t format) {
    if (!w || !h || w > 16384 || h > 16384 || format > GAB_NV12 || (format == GAB_NV12 && (w | h) & 1)) return NULL;
    size_t row = format == GAB_BGRA ? (size_t)w * 4 : w, size = format == GAB_BGRA ? row * h : row * h * 3 / 2;
    gab_picture_data *p = malloc(sizeof *p + size); if (!p) return NULL;
    atomic_store(&p->holders, 1); p->width = w; p->height = h; p->format = format; p->row = row; p->size = size; return p;
}
void gab_picture_drop(gab_picture_data *p) { if (atomic_fetch_sub(&p->holders, 1) == 1) free(p); }
uint32_t gab_frame_wrap(gab_picture_data *p) { uint32_t id = gab_table_put(&frames, p); if (!id) gab_picture_drop(p); return id; }
gab_picture_data *gab_frame_use(uint32_t id) { return gab_table_use(&frames, id); }
void gab_frame_done(uint32_t id) { gab_table_done(&frames, id); }

uint32_t gab_frame_new(uint32_t w, uint32_t h, uint32_t format, int32_t *error) {
    gab_picture_data *p = gab_picture_new(w, h, format); if (!p) { *error = GAB_BAD_ARGUMENT; return 0; }
    memset(p->data, 0, p->size); uint32_t id = gab_frame_wrap(p); *error = id ? GAB_OK : GAB_NO_MEMORY; return id;
}
/* A moving test picture with detail: gradient, moving block, and noise in one corner. */
int32_t gab_frame_pattern(uint32_t id, uint32_t step) {
    gab_picture_data *f = gab_frame_use(id); if (!f) return GAB_BAD_HANDLE;
    size_t w = f->width, h = f->height, bx = (step * 8) % (w > 200 ? w - 200 : 1), by = h / 3; uint32_t seed = step * 2654435761u + 1; bool planar = f->format == GAB_NV12;
    for (size_t y = 0; y < h; y++) for (size_t x = 0; x < w; x++) {
        uint8_t v = (uint8_t)(((x + step * 2) >> 3) ^ (y >> 3));
        if (x >= bx && x < bx + 200 && y >= by && y < by + 200) v = 235;
        if (x < w / 8 && y < h / 8) { seed = seed * 1664525u + 1013904223u; v = (uint8_t)(seed >> 24); }
        if (planar) f->data[y * f->row + x] = (uint8_t)(16 + v * 219 / 255); else { uint8_t *p = f->data + y * f->row + x * 4; p[0] = v; p[1] = (uint8_t)(255 - v); p[2] = (uint8_t)(y * 255 / h); p[3] = 255; }
    }
    if (planar) for (size_t y = 0; y < h / 2; y++) memset(f->data + (h + y) * f->row, 90 + (int)(y * 80 / h), w);
    gab_frame_done(id); return GAB_OK;
}
int32_t gab_frame_pixel(uint32_t id, uint32_t x, uint32_t y, uint32_t *out) {
    gab_picture_data *f = gab_frame_use(id); if (!f) return GAB_BAD_HANDLE;
    int32_t rc = x < f->width && y < f->height ? GAB_OK : GAB_BAD_ARGUMENT;
    if (!rc && f->format == GAB_NV12) { const uint8_t *c = f->data + (f->height + y / 2) * f->row + (x & ~1u); *out = f->data[y * f->row + x] | (uint32_t)c[0] << 8 | (uint32_t)c[1] << 16; }
    else if (!rc) memcpy(out, f->data + y * f->row + x * 4, 4);
    gab_frame_done(id); return rc;
}
int32_t gab_frame_size(uint32_t id, uint32_t *w, uint32_t *h, uint32_t *format) {
    gab_picture_data *f = gab_frame_use(id); if (!f) return GAB_BAD_HANDLE;
    *w = f->width; *h = f->height; *format = f->format; gab_frame_done(id); return GAB_OK;
}
/* The window takes a copy: there is nothing the graphics card could read by itself. */
uint64_t gab_frame_native(uint32_t id) { (void)id; return 0; }
int32_t gab_frame_drop(uint32_t id) { gab_picture_data *f = gab_table_take(&frames, id); if (!f) return GAB_BAD_HANDLE; gab_picture_drop(f); return GAB_OK; }
uint32_t gab_frame_share(uint32_t id) {
    gab_picture_data *f = gab_frame_use(id); if (!f) return 0;
    atomic_fetch_add(&f->holders, 1); uint32_t copy = gab_frame_wrap(f); gab_frame_done(id); return copy;
}
static uint8_t to_byte(int v) { return (uint8_t)(v < 0 ? 0 : v > 255 ? 255 : v); }
int32_t gab_frame_read(uint32_t id, uint32_t mirrored, uint8_t *out, size_t n) {
    gab_picture_data *f = gab_frame_use(id); if (!f) return GAB_BAD_HANDLE;
    size_t w = f->width, h = f->height; int32_t rc = n < w * h * 4 ? GAB_BAD_ARGUMENT : GAB_OK;
    for (size_t y = 0; !rc && y < h; y++) {
        const uint8_t *in = f->data + y * f->row, *uv = f->data + (h + y / 2) * f->row; uint8_t *to = out + y * w * 4;
        if (f->format == GAB_BGRA && !mirrored) { memcpy(to, in, w * 4); continue; }
        for (size_t x = 0; x < w; x++) {
            uint8_t *p = to + 4 * (mirrored ? w - 1 - x : x); if (f->format == GAB_BGRA) { memcpy(p, in + x * 4, 4); continue; }
            /* BT.709 with the narrow range */
            int c = 298 * (in[x] - 16) + 128, u = uv[x & ~(size_t)1] - 128, v = uv[x | 1] - 128;
            p[0] = to_byte((c + 541 * u) >> 8); p[1] = to_byte((c - 55 * u - 136 * v) >> 8); p[2] = to_byte((c + 459 * v) >> 8); p[3] = 255;
        }
    }
    gab_frame_done(id); return rc;
}
int32_t gab_frame_write(uint32_t id, const uint8_t *in, size_t n) {
    gab_picture_data *f = gab_frame_use(id); if (!f) return GAB_BAD_HANDLE;
    int32_t rc = f->format != GAB_BGRA || n < f->size ? GAB_BAD_ARGUMENT : GAB_OK; if (!rc) memcpy(f->data, in, f->size);
    gab_frame_done(id); return rc;
}
uint32_t gab_frames_alive(void) { return frames.alive; }

/* ---- another size ---- */
/* For each place along a line the places of the old one that it is made of: between two where it grows, all under it where it
 * shrinks. The weights of one place add up to 256. */
typedef struct { uint32_t from, count; const uint16_t *weight; } share;
static share *shares(uint32_t from, uint32_t to) {
    double step = (double)from / to, reach = step > 1 ? step : 1; uint32_t most = (uint32_t)(2 * reach) + 2;
    share *all = malloc(to * (sizeof *all + most * sizeof(uint16_t))); if (!all) return NULL;
    uint16_t *w = (uint16_t *)(all + to);
    for (uint32_t i = 0; i < to; i++, w += most) {
        double at = (i + 0.5) * step - 0.5, sum = 0; int first = (int)(at - reach) + 1; if (at - reach < 0) first = 0;
        uint32_t n = 0; double part[64]; int left = 256;
        while (n < most && n < 64 && first + (int)n < (int)from && first + n < at + reach) { double d = (first + (int)n - at) / reach; part[n] = 1 - (d < 0 ? -d : d); sum += part[n]; n++; }
        if (!n) { first = (int)from - 1; part[0] = sum = 1; n = 1; }
        uint32_t best = 0; for (uint32_t k = 0; k < n; k++) { w[k] = (uint16_t)(part[k] / sum * 256); left -= w[k]; if (w[k] > w[best]) best = k; }
        w[best] = (uint16_t)(w[best] + left); all[i] = (share){ (uint32_t)first, n, w };
    }
    return all;
}
/* Every two by two places become one. Much faster than the weights, and the same picture. */
static void halve(const uint8_t *in, size_t row, uint32_t w, uint32_t h, uint32_t parts, uint8_t *restrict out) {
    for (uint32_t y = 0; y < h; y++) {
        const uint8_t *p = in + 2 * y * row, *q = p + row; uint8_t *restrict o = out + (size_t)y * w * parts;
        if (parts == 1) for (uint32_t x = 0; x < w; x++) o[x] = (uint8_t)((p[2 * x] + p[2 * x + 1] + q[2 * x] + q[2 * x + 1] + 2) >> 2);
        else if (parts == 4) for (uint32_t x = 0; x < w; x++) for (int c = 0; c < 4; c++) o[4 * x + c] = (uint8_t)((p[8 * x + c] + p[8 * x + 4 + c] + q[8 * x + c] + q[8 * x + 4 + c] + 2) >> 2);
        else for (uint32_t x = 0; x < w; x++) { o[2 * x] = (uint8_t)((p[4 * x] + p[4 * x + 2] + q[4 * x] + q[4 * x + 2] + 2) >> 2); o[2 * x + 1] = (uint8_t)((p[4 * x + 1] + p[4 * x + 3] + q[4 * x + 1] + q[4 * x + 3] + 2) >> 2); }
    }
}
static bool scale(const uint8_t *in, size_t row, uint32_t w, uint32_t h, uint32_t parts, uint8_t *out, size_t out_row, uint32_t to_w, uint32_t to_h) {
    if (w == to_w && h == to_h) { for (uint32_t y = 0; y < h; y++) memcpy(out + y * out_row, in + y * row, (size_t)w * parts); return true; }
    if (w >= 2 * to_w && h >= 2 * to_h) {
        w /= 2; h /= 2; uint8_t *half = malloc((size_t)w * h * parts); if (!half) return false;
        halve(in, row, w, h, parts, half); bool ok = scale(half, (size_t)w * parts, w, h, parts, out, out_row, to_w, to_h); free(half); return ok;
    }
    share *across = shares(w, to_w), *down = shares(h, to_h); size_t line = (size_t)to_w * parts; uint32_t *sum = malloc(line * sizeof *sum); bool ok = across && down && sum;
    /* The lines of the source, already as wide as they get. A line serves several of the new ones only where the picture grows. */
    uint16_t *kept = ok ? malloc(2 * line * sizeof *kept) : NULL; uint32_t of[2] = { UINT32_MAX, UINT32_MAX }; ok = ok && kept;
    for (uint32_t y = 0; ok && y < to_h; y++) {
        memset(sum, 0, line * sizeof *sum);
        for (uint32_t k = 0; k < down[y].count; k++) {
            uint32_t from = down[y].from + k, by = down[y].weight[k]; uint16_t *l = kept + (from & 1) * line;
            if (of[from & 1] != from) {
                const uint8_t *p = in + from * row; of[from & 1] = from;
                for (uint32_t x = 0; x < to_w; x++) for (uint32_t c = 0; c < parts; c++) { uint32_t s = 0; const uint8_t *q = p + across[x].from * parts + c; for (uint32_t i = 0; i < across[x].count; i++) s += q[i * parts] * across[x].weight[i]; l[x * parts + c] = (uint16_t)s; }
            }
            for (size_t x = 0; x < line; x++) sum[x] += l[x] * by;
        }
        uint8_t *o = out + y * out_row; for (size_t x = 0; x < line; x++) o[x] = (uint8_t)((sum[x] + 32768) >> 16);
    }
    free(across); free(down); free(sum); free(kept); return ok;
}
gab_picture_data *gab_picture_fit(const uint8_t *in, size_t row, uint32_t w, uint32_t h, uint32_t format, uint32_t to_w, uint32_t to_h) {
    gab_picture_data *p = gab_picture_new(to_w, to_h, GAB_NV12), *own = NULL; if (!p) return NULL;
    w &= ~1u; h &= ~1u; if (!w || !h) { gab_picture_drop(p); return NULL; }
    /* The largest picture of the old shape, at even places. */
    uint32_t new_w = to_w, new_h = to_h;
    if ((uint64_t)w * to_h > (uint64_t)h * to_w) new_h = (uint32_t)(((uint64_t)to_w * h / w + 1) & ~(uint64_t)1); else new_w = (uint32_t)(((uint64_t)to_h * w / h + 1) & ~(uint64_t)1);
    if (new_w < 2) new_w = 2;
    if (new_h < 2) new_h = 2;
    uint8_t *half = NULL;
    if (format == GAB_BGRA && w / 4 * 2 >= new_w && h / 4 * 2 >= new_h && (half = malloc((size_t)(w / 4 * 2) * (h / 4 * 2) * 4))) { w = w / 4 * 2; h = h / 4 * 2; halve(in, row, w, h, 4, half); in = half; row = (size_t)w * 4; }
    if (format == GAB_BGRA && (own = gab_picture_new(w, h, GAB_NV12))) {
        for (uint32_t y = 0; y < h; y++) { const uint8_t *s = in + y * row; uint8_t *o = own->data + y * own->row; for (uint32_t x = 0; x < w; x++, s += 4) o[x] = (uint8_t)((16 * 256 + 128 + 16 * s[0] + 157 * s[1] + 47 * s[2]) >> 8); }
        for (uint32_t y = 0; y < h; y += 2) {
            const uint8_t *s = in + y * row, *t = s + row; uint8_t *o = own->data + (h + y / 2) * own->row;
            for (uint32_t x = 0; x < w; x += 2, s += 8, t += 8) {
                int b = s[0] + s[4] + t[0] + t[4], g = s[1] + s[5] + t[1] + t[5], r = s[2] + s[6] + t[2] + t[6];
                o[x] = (uint8_t)((128 * 1024 + 512 + 112 * b - 86 * g - 26 * r) >> 10); o[x + 1] = (uint8_t)((128 * 1024 + 512 - 10 * b - 102 * g + 112 * r) >> 10);
            }
        }
        in = own->data; row = own->row;
    }
    free(half);
    size_t left = (to_w - new_w) / 4 * 2, top = (to_h - new_h) / 4 * 2;
    if (new_w != to_w || new_h != to_h) { memset(p->data, 16, p->row * to_h); memset(p->data + p->row * to_h, 128, p->row * to_h / 2); }
    bool ok = (format != GAB_BGRA || own) && scale(in, row, w, h, 1, p->data + top * p->row + left, p->row, new_w, new_h) && scale(in + row * h, row, w / 2, h / 2, 2, p->data + (to_h + top / 2) * p->row + left, p->row, new_w / 2, new_h / 2);
    if (own) gab_picture_drop(own);
    if (ok) return p;
    gab_picture_drop(p); return NULL;
}
gab_picture_data *gab_picture_turn(gab_picture_data *p, uint32_t degrees) {
    uint32_t w = p->width & ~1u, h = p->height & ~1u; bool side = degrees == 90 || degrees == 270; if (!side && degrees != 180) return p;
    gab_picture_data *q = gab_picture_new(side ? h : w, side ? w : h, GAB_NV12); if (!q) { gab_picture_drop(p); return NULL; }
    const uint8_t *uv = p->data + p->height * p->row; uint8_t *to_uv = q->data + q->height * q->row;
    /* Where a point of the new picture was: the same for the pairs, at half the size. */
    for (uint32_t y = 0; y < q->height; y++) for (uint32_t x = 0; x < q->width; x++) {
        uint32_t from_x = degrees == 90 ? y : degrees == 180 ? w - 1 - x : w - 1 - y, from_y = degrees == 90 ? h - 1 - x : degrees == 180 ? h - 1 - y : x; q->data[y * q->row + x] = p->data[from_y * p->row + from_x];
    }
    for (uint32_t y = 0; y < q->height / 2; y++) for (uint32_t x = 0; x < q->width / 2; x++) {
        uint32_t cw = w / 2, ch = h / 2, from_x = degrees == 90 ? y : degrees == 180 ? cw - 1 - x : cw - 1 - y, from_y = degrees == 90 ? ch - 1 - x : degrees == 180 ? ch - 1 - y : x; memcpy(to_uv + y * q->row + 2 * x, uv + from_y * p->row + 2 * from_x, 2);
    }
    gab_picture_drop(p); return q;
}
