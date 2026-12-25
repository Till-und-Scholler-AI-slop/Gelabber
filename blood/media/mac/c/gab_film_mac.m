/* Films and sound files on macOS, read by AVFoundation. Its reader only goes forward, so a jump makes a new one. */
#include "gab_frames.h"
#include <AVFoundation/AVFoundation.h>

static gab_table films = GAB_TABLE_INIT(8);
typedef struct { AVURLAsset *asset; NSArray *tracks; AVVideoComposition *upright; AVAssetReader *reader; AVAssetReaderOutput *out; uint32_t part; float *pcm; size_t have, at; } film;

/* What only comes with an answer later. The file is on this disk, so that takes no time that somebody notices. */
static NSArray *tracks_of(AVURLAsset *a, AVMediaType type) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0); __block NSArray *got = nil;
    [a loadTracksWithMediaType:type completionHandler:^(NSArray *t, NSError *e) { (void)e; got = [t retain]; dispatch_semaphore_signal(done); }];
    bool came = !dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC)); if (came) dispatch_release(done); return came ? [got autorelease] : nil;
}
static bool ends_in(CMTime t) { return CMTIME_IS_NUMERIC(t) && t.value > 0; }

static void stop(film *f) { [f->reader cancelReading]; [f->reader release]; f->reader = nil; [f->out release]; f->out = nil; f->have = f->at = 0; }
static bool start(film *f, int64_t at_us) {
    stop(f); f->reader = [[AVAssetReader alloc] initWithAsset:f->asset error:NULL]; if (!f->reader) return false;
    if (f->part == GAB_FILM_SOUND) {
        NSDictionary *pcm = @{ AVFormatIDKey: @(kAudioFormatLinearPCM), AVSampleRateKey: @48000, AVNumberOfChannelsKey: @2, AVLinearPCMBitDepthKey: @32, AVLinearPCMIsFloatKey: @YES, AVLinearPCMIsBigEndianKey: @NO, AVLinearPCMIsNonInterleaved: @NO };
        f->out = [[AVAssetReaderAudioMixOutput alloc] initWithAudioTracks:f->tracks audioSettings:pcm];
    } else {
        AVAssetReaderVideoCompositionOutput *o = [[AVAssetReaderVideoCompositionOutput alloc] initWithVideoTracks:f->tracks videoSettings:@{ (id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange), (id)kCVPixelBufferIOSurfacePropertiesKey: @{}, (id)kCVPixelBufferMetalCompatibilityKey: @YES }];
        o.videoComposition = f->upright; f->out = o;
    }
    f->out.alwaysCopiesSampleData = NO; if (![f->reader canAddOutput:f->out]) return false;
    [f->reader addOutput:f->out]; f->reader.timeRange = CMTimeRangeMake(CMTimeMake(at_us, 1000000), kCMTimePositiveInfinity); return [f->reader startReading];
}
static void film_free(film *f) { stop(f); [f->asset release]; [f->tracks release]; [f->upright release]; free(f->pcm); free(f); }

/* A phone films as it is held and writes down how to turn it. This turns it, and brings bright colours down to those of the window. */
static AVVideoComposition *upright(AVURLAsset *a) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0); __block AVMutableVideoComposition *got = nil;
    [AVMutableVideoComposition videoCompositionWithPropertiesOfAsset:a completionHandler:^(AVMutableVideoComposition *c, NSError *e) { (void)e; got = [c retain]; dispatch_semaphore_signal(done); }];
    if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC))) return nil;
    dispatch_release(done); got.colorPrimaries = AVVideoColorPrimaries_ITU_R_709_2; got.colorTransferFunction = AVVideoTransferFunction_ITU_R_709_2; got.colorYCbCrMatrix = AVVideoYCbCrMatrix_ITU_R_709_2; return got;
}

uint32_t gab_film_open(const char *path, size_t n, uint32_t part, gab_film_info *info, int32_t *error) { @autoreleasepool {
    *info = (gab_film_info){ 0 }; *error = GAB_NOT_SUPPORTED; NSString *name = [[[NSString alloc] initWithBytes:path length:n encoding:NSUTF8StringEncoding] autorelease]; if (!name) { *error = GAB_BAD_ARGUMENT; return 0; }
    AVURLAsset *a = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:name] options:@{ AVURLAssetPreferPreciseDurationAndTimingKey: @YES }];
    NSArray *pictures = tracks_of(a, AVMediaTypeVideo), *sound = tracks_of(a, AVMediaTypeAudio), *mine = part == GAB_FILM_SOUND ? sound : pictures;
    if (!mine.count) { if (pictures.count || sound.count) *error = GAB_NO_DEVICE; return 0; }
    film *f = calloc(1, sizeof *f); if (!f) { *error = GAB_NO_MEMORY; return 0; }
    f->part = part; f->asset = [a retain]; f->tracks = [@[ mine[0] ] retain];
    if (part == GAB_FILM_PICTURES && (f->upright = upright(a))) { CGSize s = f->upright.renderSize; info->width = (uint32_t)s.width; info->height = (uint32_t)s.height; }
    if (ends_in(a.duration)) info->length_us = CMTimeConvertScale(a.duration, 1000000, kCMTimeRoundingMethod_Default).value;
    uint32_t id = (part == GAB_FILM_PICTURES && !info->width) || !start(f, 0) ? 0 : gab_table_put(&films, f); if (!id) film_free(f); else *error = GAB_OK;
    return id;
} }
/* Why there is no more: its end, or something in it that nobody can read. */
static int32_t over(film *f) { return f->reader.status == AVAssetReaderStatusFailed ? GAB_NOT_SUPPORTED : GAB_OK; }

int32_t gab_film_sound(uint32_t id, float *stereo, size_t n) { @autoreleasepool {
    film *f = gab_table_use(&films, id); if (!f || f->part != GAB_FILM_SOUND) { if (f) gab_table_done(&films, id); return GAB_BAD_HANDLE; }
    size_t got = 0; int32_t rc = GAB_OK;
    while (got < n) {
        if (f->at == f->have) {
            f->at = f->have = 0; CMSampleBufferRef s = f->reader.status == AVAssetReaderStatusReading ? [f->out copyNextSampleBuffer] : NULL; if (!s) { rc = over(f); break; }
            CMBlockBufferRef b = CMSampleBufferGetDataBuffer(s); size_t len = b ? CMBlockBufferGetDataLength(b) : 0; float *room = len ? realloc(f->pcm, len) : NULL;
            if (room) { f->pcm = room; if (!CMBlockBufferCopyDataBytes(b, 0, len, room)) f->have = len / sizeof(float); }
            CFRelease(s); continue;
        }
        size_t k = f->have - f->at; if (k > n - got) k = n - got;
        memcpy(stereo + got, f->pcm + f->at, k * sizeof(float)); f->at += k; got += k;
    }
    gab_table_done(&films, id); return got ? (int32_t)got : rc;
} }
int32_t gab_film_picture(uint32_t id, gab_picture *p) { @autoreleasepool {
    film *f = gab_table_use(&films, id); if (!f || f->part != GAB_FILM_PICTURES) { if (f) gab_table_done(&films, id); return GAB_BAD_HANDLE; }
    int32_t rc = GAB_OK; *p = (gab_picture){ 0 };
    while (!p->frame && !rc) {
        CMSampleBufferRef s = f->reader.status == AVAssetReaderStatusReading ? [f->out copyNextSampleBuffer] : NULL; if (!s) { rc = over(f); break; }
        CVPixelBufferRef pb = CMSampleBufferGetImageBuffer(s);
        if (pb) { p->pts_us = CMTimeConvertScale(CMSampleBufferGetPresentationTimeStamp(s), 1000000, kCMTimeRoundingMethod_Default).value; if (!(p->frame = gab_frame_wrap(pb))) rc = GAB_NO_MEMORY; }
        CFRelease(s);
    }
    gab_table_done(&films, id); return rc;
} }
int32_t gab_film_seek(uint32_t id, int64_t at_us) { @autoreleasepool {
    film *f = gab_table_use(&films, id); if (!f) return GAB_BAD_HANDLE;
    int32_t rc = start(f, at_us < 0 ? 0 : at_us) ? GAB_OK : GAB_NOT_SUPPORTED; gab_table_done(&films, id); return rc;
} }
int32_t gab_film_close(uint32_t id) { @autoreleasepool { film *f = gab_table_take(&films, id); if (!f) return GAB_BAD_HANDLE; film_free(f); return GAB_OK; } }
