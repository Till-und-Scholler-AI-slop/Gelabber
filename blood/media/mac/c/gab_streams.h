/* What a file would say about a VP9 or AV1 stream, read from the stream itself: the decoders of a
 * system want it before the first picture. */
#ifndef GAB_STREAMS_H
#define GAB_STREAMS_H
#include "gab_host.h"
#include <stdbool.h>
typedef struct { uint32_t width, height; uint8_t box[512]; size_t len; } gab_stream;   /* the content of `vpcC` or `av1C` */
/* 1: a key frame, `s` is filled. 0: another picture. -1: no picture of this codec. */
int gab_vp9_stream(const uint8_t *data, size_t n, gab_stream *s);
int gab_av1_stream(const uint8_t *data, size_t n, gab_stream *s);
/* The picture without what only a stream needs. `out` has room for `n` bytes. */
size_t gab_av1_strip(const uint8_t *data, size_t n, uint8_t *out);
/* Whether a picture needs nothing that came before it: also not the parameters, which `runs` says are there already. */
bool gab_stream_is_key(uint32_t codec, const uint8_t *data, size_t n, bool runs);
/* Whether no later picture of an H.264 or HEVC stream builds on this one. */
bool gab_stream_is_spare(uint32_t codec, const uint8_t *data, size_t n);
#endif
