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
static uint8_t byte(int v) { return (uint8_t)(v < 0 ? 0 : v > 255 ? 255 : v); }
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
            p[0] = byte((c + 541 * u) >> 8); p[1] = byte((c - 55 * u - 136 * v) >> 8); p[2] = byte((c + 459 * v) >> 8); p[3] = 255;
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
