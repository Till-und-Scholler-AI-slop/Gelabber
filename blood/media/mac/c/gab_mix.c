#include "gab_mix.h"
#define ROOM 16384                         /* samples of one program that wait, a sixth of a second */
#define LEAD (GAB_MIX_RATE / 50 * 2)       /* so many wait before it is heard, or every small delay would be a gap */

bool gab_mix_use(gab_mix *m, uint32_t voice) { gab_voice *v = &m->of[voice]; if (!v->ring.data && !gab_ring_init(&v->ring, ROOM)) return false; atomic_store(&v->used, true); return true; }
void gab_mix_push(gab_mix *m, uint32_t voice, const float *stereo, uint32_t n) { gab_ring_push(&m->of[voice].ring, stereo, n); }
int32_t gab_mix_read(gab_mix *m, float *out, size_t n) {
    uint64_t due = (gab_now_ns() - m->since) / 1000 * GAB_MIX_RATE / 1000000 * 2; if (due - m->given > ROOM) m->given = due - ROOM / 2 / 2 * 2;   /* nobody took it for a while */
    size_t k = due - m->given; if (k > n) k = n;
    k &= ~(size_t)1; memset(out, 0, k * sizeof *out); m->given += k;
    for (int i = 0; i < GAB_MIX_MOST; i++) {
        gab_voice *v = &m->of[i]; if (!atomic_load(&v->used)) continue;
        if (!v->runs) v->runs = gab_ring_readable(&v->ring) >= LEAD;
        float part[512]; if (!v->runs) continue;
        for (size_t at = 0; at < k;) { uint32_t want = k - at > 512 ? 512 : (uint32_t)(k - at), got = gab_ring_pop(&v->ring, part, want); for (uint32_t x = 0; x < got; x++) out[at + x] += part[x]; at += got; if (got < want) { v->runs = false; break; } }
    }
    return (int32_t)k;
}
void gab_mix_free(gab_mix *m) { for (int i = 0; i < GAB_MIX_MOST; i++) free(m->of[i].ring.data); }
