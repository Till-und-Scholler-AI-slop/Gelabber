/* A picture where the system has no kind of its own that everybody shares: plain memory, counted by who holds it. */
#ifndef GAB_PICTURE_H
#define GAB_PICTURE_H
#include "gab_common.h"
typedef struct { _Atomic uint32_t holders; uint32_t width, height, format; size_t row, size; uint8_t data[]; } gab_picture_data;
/* With its first holder. The rows of BGRA are `row` bytes long; NV12 has its pairs below, with rows as long. */
gab_picture_data *gab_picture_new(uint32_t width, uint32_t height, uint32_t format);
void gab_picture_drop(gab_picture_data *p);
#ifndef __APPLE__   /* there gab_frames.h has them */
uint32_t gab_frame_wrap(gab_picture_data *p);          /* takes over the holder; 0 when the table is full */
gab_picture_data *gab_frame_use(uint32_t id);          /* pair with gab_frame_done */
void gab_frame_done(uint32_t id);
#endif
/* In NV12 and this size, with black beside it where the shape is another one. NULL without memory. Only NV12 has `pairs`. */
gab_picture_data *gab_picture_fit(const uint8_t *data, size_t row, const uint8_t *pairs, size_t pair_row, uint32_t width, uint32_t height, uint32_t format, uint32_t to_width, uint32_t to_height);
/* An NV12 picture turned clockwise by 90, 180 or 270 degrees. It drops `p`. */
gab_picture_data *gab_picture_turn(gab_picture_data *p, uint32_t degrees);
/* The memory of a frame on every system, for whoever reads it or fills a new one. Pair with gab_frame_looked. */
typedef struct { uint8_t *data, *pairs; size_t row, pair_row; uint32_t width, height, format, frame; bool writes; void *of; } gab_look;
bool gab_frame_look(uint32_t id, bool writes, gab_look *l);
void gab_frame_looked(gab_look *l);
#endif
