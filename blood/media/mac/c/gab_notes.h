/* What went into a codec and has not come out. */
#ifndef GAB_NOTES_H
#define GAB_NOTES_H
#include "gab_common.h"
#define GAB_NOTES 64
typedef struct { int64_t pts_us; uint64_t at; } note;
typedef struct { gab_lock lock; note notes[GAB_NOTES]; uint32_t head, count; } notes;
static inline void note_down(notes *n, int64_t pts) { gab_lock_take(&n->lock); if (n->count == GAB_NOTES) { n->head++; n->count--; } n->notes[(n->head + n->count++) % GAB_NOTES] = (note){ pts, gab_now_ns() / 1000 }; gab_lock_give(&n->lock); }
static inline uint32_t notes_count(notes *n) { gab_lock_take(&n->lock); uint32_t count = n->count; gab_lock_give(&n->lock); return count; }
/* The oldest one if it is not younger than `pts`. */
static inline bool note_take(notes *n, int64_t pts, note *out) {
    gab_lock_take(&n->lock); bool any = n->count && n->notes[n->head % GAB_NOTES].pts_us <= pts; if (any) { *out = n->notes[n->head++ % GAB_NOTES]; n->count--; }
    gab_lock_give(&n->lock); return any;
}
/* The one of this picture. An encoder may count time in its own way; then it is the oldest one. */
static inline int64_t note_of(notes *n, int64_t pts) {
    gab_lock_take(&n->lock); int64_t found = n->count ? n->notes[n->head % GAB_NOTES].pts_us : pts; for (uint32_t i = 0; i < n->count; i++) if (n->notes[(n->head + i) % GAB_NOTES].pts_us == pts) found = pts;
    gab_lock_give(&n->lock); return found;
}
#endif
