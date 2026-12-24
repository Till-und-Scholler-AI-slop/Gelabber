/* The sound of the other programs: how loud each is, and what they play, for a Live. Never our own. */
#ifndef GAB_PROGRAMS_H
#define GAB_PROGRAMS_H
#include "gab_common.h"
/* What some or all of them play, mixed: `app` as in `gab_program`, NULL for every program, also those that start later.
 * NULL when the system does not give it. */
typedef struct gab_programs_sound gab_programs_sound;
gab_programs_sound *gab_programs_listen(const char *app);
int32_t gab_programs_read(gab_programs_sound *s, float *stereo, size_t n);   /* samples given: as many as time has passed */
void gab_programs_close(gab_programs_sound *s);
#endif
