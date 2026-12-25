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
/* The head of an AV1 stream ("sequence header"). Whoever starts at a key frame needs it there, and some encoders give it only once. */
typedef struct { uint8_t data[512]; size_t len; } gab_av1_head;
/* Keeps the head in `data`, a picture or the content of `av1C`, if there is one. */
void gab_av1_keep(gab_av1_head *h, const uint8_t *data, size_t n);
/* Writes the key frame `data` with its head to `out`, which has room for `n + h->len` bytes. */
size_t gab_av1_complete(const gab_av1_head *h, const uint8_t *data, size_t n, uint8_t *out);
/* Whether it begins the way the specification wants each picture to, with a delimiter. Browsers leave it out. */
bool gab_av1_is_delimited(const uint8_t *data, size_t n);
/* Whether a picture needs nothing that came before it: also not the parameters, which `runs` says are there already. */
bool gab_stream_is_key(uint32_t codec, const uint8_t *data, size_t n, bool runs);
/* Whether no later picture of an H.264 or HEVC stream builds on this one. */
bool gab_stream_is_spare(uint32_t codec, const uint8_t *data, size_t n);
#endif
