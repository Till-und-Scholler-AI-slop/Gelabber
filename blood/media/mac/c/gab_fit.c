/* Pictures in plain memory: made, dropped, brought to another size and turned. */
#include "gab_picture.h"

gab_picture_data *gab_picture_new(uint32_t w, uint32_t h, uint32_t format) {
    if (!w || !h || w > 16384 || h > 16384 || format > GAB_NV12 || (format == GAB_NV12 && (w | h) & 1)) return NULL;
    size_t row = format == GAB_BGRA ? (size_t)w * 4 : w, size = format == GAB_BGRA ? row * h : row * h * 3 / 2;
    gab_picture_data *p = malloc(sizeof *p + size); if (!p) return NULL;
    atomic_store(&p->holders, 1); p->width = w; p->height = h; p->format = format; p->row = row; p->size = size; return p;
}
void gab_picture_drop(gab_picture_data *p) { if (atomic_fetch_sub(&p->holders, 1) == 1) free(p); }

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
gab_picture_data *gab_picture_fit(const uint8_t *in, size_t row, const uint8_t *pairs, size_t pair_row, uint32_t w, uint32_t h, uint32_t format, uint32_t to_w, uint32_t to_h) {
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
        in = own->data; row = pair_row = own->row; pairs = own->data + h * own->row;
    }
    free(half);
    size_t left = (to_w - new_w) / 4 * 2, top = (to_h - new_h) / 4 * 2;
    if (new_w != to_w || new_h != to_h) { memset(p->data, 16, p->row * to_h); memset(p->data + p->row * to_h, 128, p->row * to_h / 2); }
    bool ok = (format != GAB_BGRA || own) && scale(in, row, w, h, 1, p->data + top * p->row + left, p->row, new_w, new_h) && scale(pairs, pair_row, w / 2, h / 2, 2, p->data + (to_h + top / 2) * p->row + left, p->row, new_w / 2, new_h / 2);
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
