/* Several programs heard at once, each through a ring of its own. The clock says how much sound is due, so that a program that
 * falls silent holds nothing up. */
#ifndef GAB_MIX_H
#define GAB_MIX_H
#include "gab_common.h"
#define GAB_MIX_RATE 48000
#define GAB_MIX_MOST 32
typedef struct { gab_ring ring; _Atomic bool used; bool runs; } gab_voice;
typedef struct { gab_voice of[GAB_MIX_MOST]; uint64_t since, given; } gab_mix;
bool gab_mix_use(gab_mix *m, uint32_t voice);                  /* before its first sample */
void gab_mix_push(gab_mix *m, uint32_t voice, const float *stereo, uint32_t n);
int32_t gab_mix_read(gab_mix *m, float *stereo, size_t n);     /* samples given: as many as time has passed since `since` */
void gab_mix_free(gab_mix *m);
#endif
