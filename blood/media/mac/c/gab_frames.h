/* Frames as the mac files share them. */
#ifndef GAB_FRAMES_H
#define GAB_FRAMES_H
#include "gab_common.h"
#include <CoreVideo/CoreVideo.h>
uint32_t gab_frame_wrap(CVPixelBufferRef pb);          /* retains; 0 when the table is full */
CVPixelBufferRef gab_frame_use(uint32_t id);           /* pair with gab_frame_done */
void gab_frame_done(uint32_t id);
#endif
