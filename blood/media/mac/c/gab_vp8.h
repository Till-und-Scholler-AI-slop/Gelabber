/* VP8 on the processor, through libvpx in media/mac/vpx, for the systems that bring none along: macOS and Windows. */
#ifndef GAB_VP8_H
#define GAB_VP8_H
#include "gab_host.h"
#include <stdbool.h>
/* The files with the coders of the system hand everything about such a handle over to here. */
enum { GAB_VP8_ENCODER = 9, GAB_VP8_DECODER = 10 };
static inline bool gab_vp8_owns(uint32_t id) { uint32_t kind = id >> 8 & 15; return kind == GAB_VP8_ENCODER || kind == GAB_VP8_DECODER; }
uint32_t gab_vp8_encoder_open(const gab_video_config *c, int32_t *error);
int32_t  gab_vp8_encoder_push(uint32_t id, uint32_t frame, int64_t pts_us, uint32_t key);
int32_t  gab_vp8_encoder_next(uint32_t id, uint8_t *out, size_t cap, gab_packet *p, uint32_t timeout_ms);
int32_t  gab_vp8_encoder_bitrate(uint32_t id, uint32_t bits_per_second);
uint32_t gab_vp8_decoder_open(uint32_t format, int32_t *error);
int32_t  gab_vp8_decoder_push(uint32_t id, const uint8_t *data, size_t n, int64_t pts_us);
int32_t  gab_vp8_decoder_next(uint32_t id, gab_picture *p, uint32_t timeout_ms);
int32_t  gab_vp8_close(uint32_t id);
#endif
