/* Pictures on macOS. A frame is a CVPixelBuffer over an IOSurface, so the encoder, the decoder,
 * ScreenCaptureKit and Metal all work on the same memory. */
#include "gab_frames.h"
#include "gab_picture.h"
#include "gab_streams.h"
#include "gab_vp8.h"
#include "gab_worker.h"
#include <CoreMedia/CoreMedia.h>
#include <VideoToolbox/VideoToolbox.h>
#include <dispatch/dispatch.h>
#include <mach/mach_time.h>
#include <pthread.h>

static gab_table frames = GAB_TABLE_INIT(3), encoders = GAB_TABLE_INIT(4), decoders = GAB_TABLE_INIT(5);
static uint64_t now_us(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1000; }
uint64_t gab_clock_us(void) { return now_us(); }

/* ---- frames ---- */
uint32_t gab_frame_wrap(CVPixelBufferRef pb) {
    uint32_t id = gab_table_put(&frames, (void *)CVPixelBufferRetain(pb));
    if (!id) CVPixelBufferRelease(pb);
    return id;
}
static CFDictionaryRef frame_attributes(uint32_t format, uint32_t w, uint32_t h) {
    OSType type = format == GAB_BGRA ? kCVPixelFormatType_32BGRA : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange;
    NSMutableDictionary *d = [NSMutableDictionary dictionaryWithDictionary:@{ (id)kCVPixelBufferPixelFormatTypeKey: @(type), (id)kCVPixelBufferIOSurfacePropertiesKey: @{}, (id)kCVPixelBufferMetalCompatibilityKey: @YES }];
    if (w) { d[(id)kCVPixelBufferWidthKey] = @(w); d[(id)kCVPixelBufferHeightKey] = @(h); }
    return (CFDictionaryRef)[d retain];
}
uint32_t gab_frame_new(uint32_t w, uint32_t h, uint32_t format, int32_t *error) { @autoreleasepool {
    *error = GAB_OK; CVPixelBufferRef pb = NULL; CFDictionaryRef a = frame_attributes(format, w, h);
    CVReturn rc = CVPixelBufferCreate(NULL, w, h, format == GAB_BGRA ? kCVPixelFormatType_32BGRA : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, a, &pb);
    CFRelease(a); if (rc) { *error = GAB_BAD_ARGUMENT; return 0; }
    uint32_t id = gab_frame_wrap(pb); CVPixelBufferRelease(pb); if (!id) *error = GAB_NO_MEMORY;
    return id;
} }
/* A moving test picture with detail: gradient, moving block, and noise in one corner. */
int32_t gab_frame_pattern(uint32_t id, uint32_t step) {
    CVPixelBufferRef pb = gab_table_use(&frames, id); if (!pb) return GAB_BAD_HANDLE;
    CVPixelBufferLockBaseAddress(pb, 0);
    size_t w = CVPixelBufferGetWidth(pb), h = CVPixelBufferGetHeight(pb); uint32_t seed = step * 2654435761u + 1; bool planar = CVPixelBufferIsPlanar(pb);
    uint8_t *base = planar ? CVPixelBufferGetBaseAddressOfPlane(pb, 0) : CVPixelBufferGetBaseAddress(pb); size_t row = planar ? CVPixelBufferGetBytesPerRowOfPlane(pb, 0) : CVPixelBufferGetBytesPerRow(pb);
    size_t bx = (step * 8) % (w > 200 ? w - 200 : 1), by = h / 3;
    for (size_t y = 0; y < h; y++) for (size_t x = 0; x < w; x++) {
        uint8_t v = (uint8_t)(((x + step * 2) >> 3) ^ (y >> 3)); 
        if (x >= bx && x < bx + 200 && y >= by && y < by + 200) v = 235;
        if (x < w / 8 && y < h / 8) { seed = seed * 1664525u + 1013904223u; v = (uint8_t)(seed >> 24); }
        if (planar) base[y * row + x] = 16 + v * 219 / 255; else { uint8_t *p = base + y * row + x * 4; p[0] = v; p[1] = (uint8_t)(255 - v); p[2] = (uint8_t)(y * 255 / h); p[3] = 255; }
    }
    if (planar) { uint8_t *uv = CVPixelBufferGetBaseAddressOfPlane(pb, 1); size_t r = CVPixelBufferGetBytesPerRowOfPlane(pb, 1); for (size_t y = 0; y < h / 2; y++) memset(uv + y * r, 90 + (int)(y * 80 / h), w); }
    CVPixelBufferUnlockBaseAddress(pb, 0); gab_table_done(&frames, id); return GAB_OK;
}
int32_t gab_frame_pixel(uint32_t id, uint32_t x, uint32_t y, uint32_t *out) {
    CVPixelBufferRef pb = gab_table_use(&frames, id); if (!pb) return GAB_BAD_HANDLE; int32_t rc = GAB_OK;
    if (x >= CVPixelBufferGetWidth(pb) || y >= CVPixelBufferGetHeight(pb)) rc = GAB_BAD_ARGUMENT; else {
        CVPixelBufferLockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
        if (CVPixelBufferIsPlanar(pb)) { uint8_t *Y = CVPixelBufferGetBaseAddressOfPlane(pb, 0), *C = (uint8_t *)CVPixelBufferGetBaseAddressOfPlane(pb, 1) + (y / 2) * CVPixelBufferGetBytesPerRowOfPlane(pb, 1) + (x & ~1u);
            *out = Y[y * CVPixelBufferGetBytesPerRowOfPlane(pb, 0) + x] | (uint32_t)C[0] << 8 | (uint32_t)C[1] << 16; }
        else memcpy(out, (uint8_t *)CVPixelBufferGetBaseAddress(pb) + y * CVPixelBufferGetBytesPerRow(pb) + x * 4, 4);
        CVPixelBufferUnlockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
    }
    gab_table_done(&frames, id); return rc;
}
int32_t gab_frame_size(uint32_t id, uint32_t *w, uint32_t *h, uint32_t *format) {
    CVPixelBufferRef pb = gab_table_use(&frames, id); if (!pb) return GAB_BAD_HANDLE;
    *w = (uint32_t)CVPixelBufferGetWidth(pb); *h = (uint32_t)CVPixelBufferGetHeight(pb); *format = CVPixelBufferIsPlanar(pb) ? GAB_NV12 : GAB_BGRA;
    gab_table_done(&frames, id); return GAB_OK;
}
uint64_t gab_frame_native(uint32_t id) { void *pb = gab_table_use(&frames, id); if (pb) gab_table_done(&frames, id); return (uint64_t)(uintptr_t)pb; }
int32_t gab_frame_drop(uint32_t id) { CVPixelBufferRef pb = gab_table_take(&frames, id); if (!pb) return GAB_BAD_HANDLE; CVPixelBufferRelease(pb); return GAB_OK; }
uint32_t gab_frame_share(uint32_t id) {
    CVPixelBufferRef pb = gab_table_use(&frames, id); if (!pb) return 0;
    uint32_t copy = gab_frame_wrap(pb); gab_table_done(&frames, id); return copy;
}
static uint8_t byte(int v) { return (uint8_t)(v < 0 ? 0 : v > 255 ? 255 : v); }
int32_t gab_frame_read(uint32_t id, uint32_t mirrored, uint8_t *out, size_t n) {
    CVPixelBufferRef pb = gab_table_use(&frames, id); if (!pb) return GAB_BAD_HANDLE;
    size_t w = CVPixelBufferGetWidth(pb), h = CVPixelBufferGetHeight(pb); int32_t rc = GAB_OK;
    if (n < w * h * 4) rc = GAB_BAD_ARGUMENT; else {
        CVPixelBufferLockBaseAddress(pb, kCVPixelBufferLock_ReadOnly); bool planar = CVPixelBufferIsPlanar(pb);
        const uint8_t *base = planar ? CVPixelBufferGetBaseAddressOfPlane(pb, 0) : CVPixelBufferGetBaseAddress(pb), *pairs = planar ? CVPixelBufferGetBaseAddressOfPlane(pb, 1) : NULL;
        size_t row = planar ? CVPixelBufferGetBytesPerRowOfPlane(pb, 0) : CVPixelBufferGetBytesPerRow(pb), pair_row = planar ? CVPixelBufferGetBytesPerRowOfPlane(pb, 1) : 0;
        for (size_t y = 0; y < h; y++) {
            const uint8_t *in = base + y * row, *uv = planar ? pairs + y / 2 * pair_row : NULL; uint32_t *to = (uint32_t *)(void *)(out + y * w * 4);
            for (size_t x = 0; x < w; x++) {
                uint32_t p;
                if (planar) {      /* BT.709 with the narrow range, as cameras of the Mac give it */
                    int c = 298 * (in[x] - 16) + 128, u = uv[x & ~(size_t)1] - 128, v = uv[x | 1] - 128;
                    p = byte((c + 541 * u) >> 8) | (uint32_t)byte((c - 55 * u - 136 * v) >> 8) << 8 | (uint32_t)byte((c + 459 * v) >> 8) << 16 | 0xff000000u;
                } else memcpy(&p, in + x * 4, 4);
                to[mirrored ? w - 1 - x : x] = p;
            }
        }
        CVPixelBufferUnlockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
    }
    gab_table_done(&frames, id); return rc;
}
int32_t gab_frame_write(uint32_t id, const uint8_t *in, size_t n) {
    CVPixelBufferRef pb = gab_table_use(&frames, id); if (!pb) return GAB_BAD_HANDLE;
    size_t w = CVPixelBufferGetWidth(pb), h = CVPixelBufferGetHeight(pb); int32_t rc = GAB_OK;
    if (n < w * h * 4 || CVPixelBufferIsPlanar(pb)) rc = GAB_BAD_ARGUMENT; else {
        CVPixelBufferLockBaseAddress(pb, 0);
        uint8_t *base = CVPixelBufferGetBaseAddress(pb); size_t row = CVPixelBufferGetBytesPerRow(pb);
        for (size_t y = 0; y < h; y++) memcpy(base + y * row, in + y * w * 4, w * 4);
        CVPixelBufferUnlockBaseAddress(pb, 0);
    }
    gab_table_done(&frames, id); return rc;
}
uint32_t gab_frames_alive(void) { return frames.alive; }
bool gab_frame_look(uint32_t id, bool writes, gab_look *l) {
    CVPixelBufferRef pb = gab_table_use(&frames, id); if (!pb) return false;
    bool planar = CVPixelBufferIsPlanar(pb); if (CVPixelBufferLockBaseAddress(pb, writes ? 0 : kCVPixelBufferLock_ReadOnly)) { gab_table_done(&frames, id); return false; }
    *l = (gab_look){ .data = planar ? CVPixelBufferGetBaseAddressOfPlane(pb, 0) : CVPixelBufferGetBaseAddress(pb), .pairs = planar ? CVPixelBufferGetBaseAddressOfPlane(pb, 1) : NULL,
        .row = planar ? CVPixelBufferGetBytesPerRowOfPlane(pb, 0) : CVPixelBufferGetBytesPerRow(pb), .pair_row = planar ? CVPixelBufferGetBytesPerRowOfPlane(pb, 1) : 0,
        .width = (uint32_t)CVPixelBufferGetWidth(pb), .height = (uint32_t)CVPixelBufferGetHeight(pb), .format = planar ? GAB_NV12 : GAB_BGRA, .frame = id, .writes = writes, .of = pb }; return true;
}
void gab_frame_looked(gab_look *l) { CVPixelBufferUnlockBaseAddress(l->of, l->writes ? 0 : kCVPixelBufferLock_ReadOnly); gab_table_done(&frames, l->frame); }
CVPixelBufferRef gab_frame_use(uint32_t id) { return gab_table_use(&frames, id); }
void gab_frame_done(uint32_t id) { gab_table_done(&frames, id); }

/* ---- a bounded queue of finished items, filled by a VideoToolbox thread ---- */
#define DEPTH 64
typedef struct { void *obj; int64_t pts_us; uint32_t us; } item;
typedef struct { pthread_mutex_t lock; pthread_cond_t some; item items[DEPTH]; uint32_t head, count, lost; } queue;
static void queue_init(queue *q) { pthread_mutex_init(&q->lock, NULL); pthread_cond_init(&q->some, NULL); }
static bool queue_put(queue *q, item it) {
    pthread_mutex_lock(&q->lock); bool ok = q->count < DEPTH;
    if (ok) { q->items[(q->head + q->count++) % DEPTH] = it; pthread_cond_signal(&q->some); } else q->lost++;
    pthread_mutex_unlock(&q->lock); return ok;
}
static bool queue_peek(queue *q, item *it, uint32_t timeout_ms) {
    struct timespec end; clock_gettime(CLOCK_REALTIME, &end); uint64_t ns = (uint64_t)end.tv_nsec + timeout_ms * 1000000ull; end.tv_sec += ns / 1000000000; end.tv_nsec = ns % 1000000000;
    pthread_mutex_lock(&q->lock); while (!q->count) if (pthread_cond_timedwait(&q->some, &q->lock, &end)) break;
    bool ok = q->count > 0; if (ok) *it = q->items[q->head]; pthread_mutex_unlock(&q->lock); return ok;
}
static void queue_drop(queue *q) { pthread_mutex_lock(&q->lock); if (q->count) { q->head = (q->head + 1) % DEPTH; q->count--; } pthread_mutex_unlock(&q->lock); }
static void queue_free(queue *q) { while (q->count) { if (q->items[q->head].obj) CFRelease(q->items[q->head].obj); q->head = (q->head + 1) % DEPTH; q->count--; } pthread_mutex_destroy(&q->lock); pthread_cond_destroy(&q->some); }

/* ---- encoder ---- */
typedef struct { VTCompressionSessionRef vt; queue done; uint32_t codec; } encoder;
static void on_encoded(void *ref, void *frame_ref, OSStatus status, VTEncodeInfoFlags info, CMSampleBufferRef sb) {
    encoder *e = ref; uint64_t t0 = (uint64_t)(uintptr_t)frame_ref;
    if (status || (info & kVTEncodeInfo_FrameDropped) || !sb) {   /* the taker must hear of it, or it waits for nothing */
        queue_put(&e->done, (item){ NULL, status, (uint32_t)(now_us() - t0) }); return;
    }
    CFRetain(sb); item it = { sb, (int64_t)(CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sb)) * 1e6 + 0.5), (uint32_t)(now_us() - t0) };
    if (!queue_put(&e->done, it)) CFRelease(sb);
}
static void set_number(VTSessionRef s, CFStringRef key, int64_t v) { CFNumberRef n = CFNumberCreate(NULL, kCFNumberSInt64Type, &v); VTSessionSetProperty(s, key, n); CFRelease(n); }
static OSStatus set_bitrate(encoder *e, uint32_t bps) {
    int64_t v = bps; CFNumberRef n = CFNumberCreate(NULL, kCFNumberSInt64Type, &v); OSStatus rc = VTSessionSetProperty(e->vt, kVTCompressionPropertyKey_AverageBitRate, n); CFRelease(n); return rc;
}
/* Making a session is a job with a deadline: VideoToolbox looks for cameras then, that asks the sound
 * service, and where the service hangs it never comes back. */
static gab_worker video_worker = GAB_WORKER_INIT;
typedef struct { gab_job job; gab_video_config config; } encoder_job;
static void encoder_free(encoder *e) {
    if (e->vt) { VTCompressionSessionCompleteFrames(e->vt, kCMTimeInvalid); VTCompressionSessionInvalidate(e->vt); CFRelease(e->vt); }
    queue_free(&e->done); free(e);
}
static void run_encoder(gab_job *j) { @autoreleasepool {
    gab_video_config *c = &((encoder_job *)j)->config; encoder *e = j->object;
    NSMutableDictionary *spec = [NSMutableDictionary dictionaryWithObject:c->software ? @NO : @YES forKey:(id)kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder];
    if (!c->software) spec[(id)kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder] = @YES;
    /* Only the hardware knows this mode. */
    if (c->low_latency && !c->software) spec[(id)kVTVideoEncoderSpecification_EnableLowLatencyRateControl] = @YES;
    OSStatus rc = VTCompressionSessionCreate(NULL, (int32_t)c->width, (int32_t)c->height, c->codec == GAB_H264 ? kCMVideoCodecType_H264 : kCMVideoCodecType_HEVC, (CFDictionaryRef)spec, NULL, NULL, on_encoded, e, &e->vt);
    if (!rc) {
        VTSessionSetProperty(e->vt, kVTCompressionPropertyKey_RealTime, kCFBooleanTrue);
        VTSessionSetProperty(e->vt, kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse);
        VTSessionSetProperty(e->vt, kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality, kCFBooleanTrue);
        VTSessionSetProperty(e->vt, kVTCompressionPropertyKey_ProfileLevel, c->codec == GAB_HEVC ? kVTProfileLevel_HEVC_Main_AutoLevel : c->low_latency && !c->software ? kVTProfileLevel_H264_ConstrainedHigh_AutoLevel : kVTProfileLevel_H264_High_AutoLevel);
        set_number(e->vt, kVTCompressionPropertyKey_ExpectedFrameRate, c->fps); set_number(e->vt, kVTCompressionPropertyKey_MaxKeyFrameInterval, 1 << 20);
        /* An encoder without this mode codes all pictures alike. */
        if (c->spares) { NSNumber *half = @0.5, *more = @0.6; if (!VTSessionSetProperty(e->vt, kVTCompressionPropertyKey_BaseLayerFrameRateFraction, half)) VTSessionSetProperty(e->vt, kVTCompressionPropertyKey_BaseLayerBitRateFraction, more); }
        rc = set_bitrate(e, c->bitrate); if (!rc) rc = VTCompressionSessionPrepareToEncodeFrames(e->vt);
    }
    if (rc) { j->error = GAB_NOT_SUPPORTED; j->system_error = rc; }
} }
static void undo_encoder(gab_job *j) { encoder_free(j->object); free(j); }
uint32_t gab_encoder_open(gab_video_config *c, int32_t *error, int32_t *system_error) {
    *error = GAB_OK; *system_error = 0; if (c->codec == GAB_VP8 && c->software) return gab_vp8_encoder_open(c, error);
    if (c->codec > GAB_HEVC) { *error = GAB_NOT_SUPPORTED; return 0; }
    encoder *e = calloc(1, sizeof *e); encoder_job *k = calloc(1, sizeof *k); if (!e || !k) { free(e); free(k); *error = GAB_NO_MEMORY; return 0; }
    queue_init(&e->done); e->codec = c->codec; *k = (encoder_job){ .job = { .run = run_encoder, .undo = undo_encoder, .object = e }, .config = *c };
    int32_t rc = gab_ask(&video_worker, &k->job); if (rc) { *error = rc; return 0; }
    *error = k->job.error; *system_error = k->job.system_error; free(k);
    uint32_t id = *error ? 0 : gab_table_put(&encoders, e); if (!id) { if (!*error) *error = GAB_NO_MEMORY; encoder_free(e); }
    return id;
}
int32_t gab_encoder_push(uint32_t id, uint32_t frame, int64_t pts_us, uint32_t key) { @autoreleasepool {
    if (gab_vp8_owns(id)) return gab_vp8_encoder_push(id, frame, pts_us, key);
    encoder *e = gab_table_use(&encoders, id); if (!e) return GAB_BAD_HANDLE; int32_t rc = GAB_BAD_HANDLE;
    CVPixelBufferRef pb = gab_table_use(&frames, frame);
    if (pb) {
        NSDictionary *o = key ? @{ (NSString *)kVTEncodeFrameOptionKey_ForceKeyFrame: @YES } : nil;
        rc = VTCompressionSessionEncodeFrame(e->vt, pb, CMTimeMake(pts_us, 1000000), kCMTimeInvalid, (CFDictionaryRef)o, (void *)(uintptr_t)now_us(), NULL); gab_table_done(&frames, frame);
    }
    gab_table_done(&encoders, id); return rc;
} }
static bool is_key(CMSampleBufferRef sb) {
    CFArrayRef a = CMSampleBufferGetSampleAttachmentsArray(sb, false); if (!a || !CFArrayGetCount(a)) return true;
    return !CFDictionaryContainsKey(CFArrayGetValueAtIndex(a, 0), kCMSampleAttachmentKey_NotSync);
}
static bool is_spare(CMSampleBufferRef sb) {
    CFArrayRef a = CMSampleBufferGetSampleAttachmentsArray(sb, false); if (!a || !CFArrayGetCount(a)) return false;
    return CFDictionaryGetValue(CFArrayGetValueAtIndex(a, 0), kCMSampleAttachmentKey_IsDependedOnByOthers) == kCFBooleanFalse;
}
/* Annex B: parameter sets before each key frame, and each 4-byte length turned into a start code. */
static int64_t write_annex_b(encoder *e, CMSampleBufferRef sb, bool key, uint8_t *out, size_t cap) {
    static const uint8_t start[4] = {0, 0, 0, 1}; size_t at = 0; CMFormatDescriptionRef f = CMSampleBufferGetFormatDescription(sb);
    for (size_t i = 0, n = 1; key && i < n; i++) {
        const uint8_t *ps; size_t len; OSStatus rc = e->codec == GAB_H264 ? CMVideoFormatDescriptionGetH264ParameterSetAtIndex(f, i, &ps, &len, &n, NULL) : CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(f, i, &ps, &len, &n, NULL);
        if (rc) return GAB_NOT_SUPPORTED;
        if (at + 4 + len > cap) return GAB_TOO_SMALL;
        memcpy(out + at, start, 4); memcpy(out + at + 4, ps, len); at += 4 + len;
    }
    CMBlockBufferRef b = CMSampleBufferGetDataBuffer(sb); size_t total = CMBlockBufferGetDataLength(b);
    if (at + total > cap) return GAB_TOO_SMALL;
    CMBlockBufferCopyDataBytes(b, 0, total, out + at);
    for (size_t p = at; p + 4 <= at + total;) { size_t len = (size_t)out[p] << 24 | (size_t)out[p + 1] << 16 | (size_t)out[p + 2] << 8 | out[p + 3]; memcpy(out + p, start, 4); p += 4 + len; }
    return (int64_t)(at + total);
}
int32_t gab_encoder_next(uint32_t id, uint8_t *out, size_t cap, gab_packet *p, uint32_t timeout_ms) {
    if (gab_vp8_owns(id)) return gab_vp8_encoder_next(id, out, cap, p, timeout_ms);
    encoder *e = gab_table_use(&encoders, id); if (!e) return GAB_BAD_HANDLE; item it; int32_t rc = GAB_TIMEOUT;
    if (queue_peek(&e->done, &it, timeout_ms)) {
        if (!it.obj) { queue_drop(&e->done); *p = (gab_packet){ 0, 0, 0, it.us, 0 }; gab_table_done(&encoders, id); return (int32_t)it.pts_us; }
        CMSampleBufferRef sb = it.obj; bool key = is_key(sb); int64_t n = write_annex_b(e, sb, key, out, cap);
        if (n >= 0) { *p = (gab_packet){ it.pts_us, (uint32_t)n, key, it.us, !key && (is_spare(sb) || gab_stream_is_spare(e->codec, out, (size_t)n)) }; rc = GAB_OK; } else rc = (int32_t)n;
        if (rc != GAB_TOO_SMALL) { queue_drop(&e->done); CFRelease(sb); }   /* too small: the packet stays for a bigger buffer */
    }
    gab_table_done(&encoders, id); return rc;
}
int32_t gab_encoder_bitrate(uint32_t id, uint32_t bps) { if (gab_vp8_owns(id)) return gab_vp8_encoder_bitrate(id, bps); encoder *e = gab_table_use(&encoders, id); if (!e) return GAB_BAD_HANDLE; OSStatus rc = set_bitrate(e, bps); gab_table_done(&encoders, id); return rc; }
int32_t gab_encoder_close(uint32_t id) { if (gab_vp8_owns(id)) return gab_vp8_close(id); encoder *e = gab_table_take(&encoders, id); if (!e) return GAB_BAD_HANDLE; encoder_free(e); return GAB_OK; }

/* ---- decoder: a stream in, frames out. H.264 and HEVC come as Annex B; the session is rebuilt when
 * the parameter sets change (new size), for VP9 and AV1 when the head of a key frame does. ---- */
static bool decodes(uint32_t codec) {
    if (codec <= GAB_HEVC) return true;
    static dispatch_once_t once; dispatch_once(&once, ^{ VTRegisterSupplementalVideoDecoderIfAvailable(kCMVideoCodecType_VP9); });
    return VTIsHardwareDecodeSupported(codec == GAB_VP9 ? kCMVideoCodecType_VP9 : kCMVideoCodecType_AV1);
}
/* Asking for encoders wakes the sound service, so this says what every Mac with our system has. None has one for AV1 yet:
 * VideoToolbox of macOS 27.2 on an M5 Pro names neither one in hardware nor one in software. */
uint32_t gab_video_can(uint32_t codec) { return codec == GAB_VP8 ? GAB_SHOWS | GAB_CODES : (codec <= GAB_VP9 && decodes(codec) ? GAB_SHOWS : 0) | (codec <= GAB_HEVC ? GAB_CODES | GAB_CODES_IN_HARDWARE : 0); }
typedef struct { uint8_t *data; size_t len; } blob;
typedef struct { VTDecompressionSessionRef vt; CMVideoFormatDescriptionRef format; queue done; uint32_t codec, out_format; blob sets[3]; bool dirty; _Atomic int32_t last_error; } decoder;
static void on_decoded(void *ref, void *frame_ref, OSStatus status, VTDecodeInfoFlags info, CVImageBufferRef img, CMTime pts, CMTime dur) {
    (void)info; (void)dur; decoder *d = ref; if (status || !img) { atomic_store(&d->last_error, status ? status : GAB_NOT_SUPPORTED); return; }
    CVPixelBufferRetain(img); item it = { img, (int64_t)(CMTimeGetSeconds(pts) * 1e6 + 0.5), (uint32_t)(now_us() - (uint64_t)(uintptr_t)frame_ref) };
    if (!queue_put(&d->done, it)) CVPixelBufferRelease(img);
}
static int set_slot(uint32_t codec, uint8_t first) {   /* H.264: SPS 7, PPS 8. HEVC: VPS 32, SPS 33, PPS 34. */
    if (codec == GAB_H264) { int t = first & 31; return t == 7 ? 0 : t == 8 ? 1 : -1; }
    int t = first >> 1 & 63; return t >= 32 && t <= 34 ? t - 32 : -1;
}
static void stop_session(decoder *d) {
    if (d->vt) { VTDecompressionSessionWaitForAsynchronousFrames(d->vt); VTDecompressionSessionInvalidate(d->vt); CFRelease(d->vt); d->vt = NULL; }
    if (d->format) { CFRelease(d->format); d->format = NULL; }
}
static OSStatus start_session(decoder *d) {
    CFDictionaryRef a = frame_attributes(d->out_format, 0, 0); VTDecompressionOutputCallbackRecord cb = { on_decoded, d };
    OSStatus rc = VTDecompressionSessionCreate(NULL, d->format, (CFDictionaryRef)@{ (id)kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder: @YES }, a, &cb, &d->vt); CFRelease(a);
    if (!rc) VTSessionSetProperty(d->vt, kVTDecompressionPropertyKey_RealTime, kCFBooleanTrue);
    d->dirty = rc != noErr; return rc;
}
static OSStatus rebuild(decoder *d) { @autoreleasepool {
    size_t n = d->codec == GAB_H264 ? 2 : 3; const uint8_t *ps[3]; size_t len[3];
    for (size_t i = 0; i < n; i++) { if (!d->sets[i].len) return kVTVideoDecoderBadDataErr; ps[i] = d->sets[i].data; len[i] = d->sets[i].len; }
    stop_session(d);
    OSStatus rc = d->codec == GAB_H264 ? CMVideoFormatDescriptionCreateFromH264ParameterSets(NULL, n, ps, len, 4, &d->format) : CMVideoFormatDescriptionCreateFromHEVCParameterSets(NULL, n, ps, len, 4, NULL, &d->format);
    return rc ? rc : start_session(d);
} }
/* VP9 and AV1: a picture goes in as it is. */
static OSStatus take_stream(decoder *d, const uint8_t *data, size_t n, uint8_t *out, size_t *len) { @autoreleasepool {
    gab_stream s = {0}; bool av1 = d->codec == GAB_AV1; int head = av1 ? gab_av1_stream(data, n, &s) : gab_vp9_stream(data, n, &s);
    if (head < 0 || (!head && d->dirty)) return kVTVideoDecoderBadDataErr;
    if (av1) *len = gab_av1_strip(data, n, out); else { memcpy(out, data, n); *len = n; }
    blob *b = &d->sets[0]; if (!head || (!d->dirty && b->len == sizeof s && !memcmp(b->data, &s, sizeof s))) return noErr;
    uint8_t *copy = realloc(b->data, sizeof s); if (!copy) return GAB_NO_MEMORY; memcpy(copy, &s, sizeof s); b->data = copy; b->len = sizeof s;
    stop_session(d);
    NSDictionary *atoms = @{ av1 ? @"av1C" : @"vpcC": [NSData dataWithBytes:s.box length:s.len] };
    NSDictionary *ext = @{ (id)kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms: atoms };
    OSStatus rc = CMVideoFormatDescriptionCreate(NULL, av1 ? kCMVideoCodecType_AV1 : kCMVideoCodecType_VP9, (int32_t)s.width, (int32_t)s.height, (CFDictionaryRef)ext, &d->format);
    return rc ? rc : start_session(d);
} }
uint32_t gab_decoder_open(uint32_t codec, uint32_t format, int32_t *error) {
    if (codec == GAB_VP8) return gab_vp8_decoder_open(format, error);
    *error = GAB_OK; if (codec > GAB_VP9 || !decodes(codec)) { *error = GAB_NOT_SUPPORTED; return 0; }
    decoder *d = calloc(1, sizeof *d); if (!d) { *error = GAB_NO_MEMORY; return 0; }
    queue_init(&d->done); d->codec = codec; d->out_format = format; d->dirty = true;
    uint32_t id = gab_table_put(&decoders, d); if (!id) { queue_free(&d->done); free(d); *error = GAB_NO_MEMORY; } return id;
}
static size_t next_start(const uint8_t *p, size_t n, size_t from, size_t *code) {
    for (size_t i = from; i + 3 <= n; i++) if (!p[i] && !p[i + 1] && p[i + 2] == 1) { *code = i && !p[i - 1] && i > from ? i - 1 : i; return i + 3; }
    *code = n; return n;
}
int32_t gab_decoder_push(uint32_t id, const uint8_t *data, size_t n, int64_t pts_us) {
    if (gab_vp8_owns(id)) return gab_vp8_decoder_push(id, data, n, pts_us);
    decoder *d = gab_table_use(&decoders, id); if (!d) return GAB_BAD_HANDLE;
    uint8_t *avcc = malloc(n + n / 3 + 16); size_t at = 0, code; OSStatus rc = avcc ? noErr : GAB_NO_MEMORY; bool stream = d->codec > GAB_HEVC;
    if (stream && !rc && n) rc = take_stream(d, data, n, avcc, &at);
    size_t start = stream ? n : next_start(data, n, 0, &code);
    while (!rc && start < n) {
        size_t next = next_start(data, n, start, &code), len = code - start; int slot = len ? set_slot(d->codec, data[start]) : -1;
        if (slot >= 0) { blob *b = &d->sets[slot]; if (b->len != len || memcmp(b->data, data + start, len)) { uint8_t *copy = realloc(b->data, len); if (!copy) { rc = GAB_NO_MEMORY; break; } memcpy(copy, data + start, len); b->data = copy; b->len = len; d->dirty = true; } }
        else if (len) { avcc[at] = (uint8_t)(len >> 24); avcc[at + 1] = (uint8_t)(len >> 16); avcc[at + 2] = (uint8_t)(len >> 8); avcc[at + 3] = (uint8_t)len; memcpy(avcc + at + 4, data + start, len); at += 4 + len; }
        start = next;
    }
    if (!rc && at && d->dirty && !stream) rc = rebuild(d);
    if (!rc && at) {
        CMBlockBufferRef b = NULL; CMSampleBufferRef sb = NULL; CMSampleTimingInfo t = { kCMTimeInvalid, CMTimeMake(pts_us, 1000000), kCMTimeInvalid };
        rc = CMBlockBufferCreateWithMemoryBlock(NULL, avcc, at, kCFAllocatorMalloc, NULL, 0, at, 0, &b); if (!rc) avcc = NULL;
        if (!rc) rc = CMSampleBufferCreateReady(NULL, b, d->format, 1, 1, &t, 1, &at, &sb);
        if (!rc) rc = VTDecompressionSessionDecodeFrame(d->vt, sb, kVTDecodeFrame_EnableAsynchronousDecompression, (void *)(uintptr_t)now_us(), NULL);
        if (rc) d->dirty = true;    /* a dead session (device change, malfunction) is rebuilt at the next key frame */
        if (sb) CFRelease(sb); if (b) CFRelease(b);
    }
    free(avcc); if (!rc) rc = atomic_exchange(&d->last_error, 0);
    gab_table_done(&decoders, id); return rc;
}
int32_t gab_decoder_next(uint32_t id, gab_picture *p, uint32_t timeout_ms) {
    if (gab_vp8_owns(id)) return gab_vp8_decoder_next(id, p, timeout_ms);
    decoder *d = gab_table_use(&decoders, id); if (!d) return GAB_BAD_HANDLE; item it; int32_t rc = GAB_TIMEOUT;
    if (queue_peek(&d->done, &it, timeout_ms)) { queue_drop(&d->done); uint32_t f = gab_frame_wrap(it.obj); CVPixelBufferRelease(it.obj); rc = f ? GAB_OK : GAB_NO_MEMORY; *p = (gab_picture){ it.pts_us, 0, f, it.us }; }
    gab_table_done(&decoders, id); return rc;
}
int32_t gab_decoder_close(uint32_t id) {
    if (gab_vp8_owns(id)) return gab_vp8_close(id);
    decoder *d = gab_table_take(&decoders, id); if (!d) return GAB_BAD_HANDLE;
    stop_session(d); for (int i = 0; i < 3; i++) free(d->sets[i].data);
    queue_free(&d->done); free(d); return GAB_OK;
}
