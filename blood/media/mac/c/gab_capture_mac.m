/* Screens, windows and the sound of programs through ScreenCaptureKit, cameras through AVFoundation.
 * Only gab_ask_for raises a permission dialog; without the permission opening answers GAB_DENIED. Opening and closing run on a thread of their own, like those of sound. */
#include "gab_frames.h"
#include "gab_worker.h"
#import <AVFoundation/AVFoundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>

static gab_worker capture_worker = GAB_WORKER_INIT;
static gab_table captures = GAB_TABLE_INIT(1);
static int64_t us(CMTime t) { return (int64_t)(CMTimeGetSeconds(t) * 1e6); }

@interface GabCapture : NSObject <SCStreamOutput, SCStreamDelegate, AVCaptureVideoDataOutputSampleBufferDelegate> {
@public
    SCStream *stream; AVCaptureSession *session; AVCaptureVideoDataOutput *output; id watcher;
    dispatch_queue_t pictures_q, sound_q; dispatch_semaphore_t arrived;
    os_unfair_lock lock; CVPixelBufferRef newest; int64_t newest_pts; gab_ring sound;
    _Atomic uint64_t delivered, idle, replaced, sound_samples; _Atomic int32_t stopped_with;
}
@end
@implementation GabCapture
- (instancetype)init {
    if (!(self = [super init])) return nil;
    lock = OS_UNFAIR_LOCK_INIT; arrived = dispatch_semaphore_create(0); pictures_q = dispatch_queue_create("gab.capture", DISPATCH_QUEUE_SERIAL); sound_q = dispatch_queue_create("gab.capture.sound", DISPATCH_QUEUE_SERIAL);
    if (!gab_ring_init(&sound, 48000)) { [self release]; return nil; }
    return self;
}
- (void)dealloc {
    [stream release]; [session release]; [output release]; [watcher release]; if (newest) CVPixelBufferRelease(newest); free(sound.data);
    dispatch_release(pictures_q); dispatch_release(sound_q); dispatch_release(arrived); [super dealloc];
}
- (void)show:(CVPixelBufferRef)pb at:(int64_t)pts {
    CVPixelBufferRetain(pb); os_unfair_lock_lock(&lock); CVPixelBufferRef old = newest; newest = pb; newest_pts = pts; os_unfair_lock_unlock(&lock);
    if (old) { replaced++; CVPixelBufferRelease(old); }
    delivered++; dispatch_semaphore_signal(arrived);
}
- (void)stopWith:(int32_t)code { atomic_store(&stopped_with, code ? code : -1); dispatch_semaphore_signal(arrived); }
- (void)captureOutput:(AVCaptureOutput *)o didOutputSampleBuffer:(CMSampleBufferRef)sb fromConnection:(AVCaptureConnection *)c {
    (void)o; (void)c; CVPixelBufferRef pb = CMSampleBufferGetImageBuffer(sb); if (!pb) return;
    CMTime pts = CMSampleBufferGetPresentationTimeStamp(sb); CMClockRef own = session.synchronizationClock;
    [self show:pb at:us(own ? CMSyncConvertTime(pts, own, CMClockGetHostTimeClock()) : pts)];
}
- (void)stream:(SCStream *)s didOutputSampleBuffer:(CMSampleBufferRef)sb ofType:(SCStreamOutputType)type {
    (void)s; if (!CMSampleBufferIsValid(sb)) return;
    if (type == SCStreamOutputTypeScreen) {
        NSArray *a = (NSArray *)CMSampleBufferGetSampleAttachmentsArray(sb, false); CVPixelBufferRef pb = CMSampleBufferGetImageBuffer(sb);
        if ([[a.firstObject objectForKey:SCStreamFrameInfoStatus] integerValue] != SCFrameStatusComplete || !pb) { idle++; return; }
        [self show:pb at:us(CMSampleBufferGetPresentationTimeStamp(sb))];
    } else if (type == SCStreamOutputTypeAudio) {
        size_t need = 0; CMBlockBufferRef block = NULL; _Alignas(16) uint8_t space[256]; AudioBufferList *l = (AudioBufferList *)space;
        CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sb, &need, NULL, 0, NULL, NULL, 0, NULL); if (need > sizeof space) return;
        if (CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sb, NULL, l, need, NULL, NULL, 0, &block)) return;
        uint32_t frames = (uint32_t)CMSampleBufferGetNumSamples(sb); float inter[2 * 512];
        for (uint32_t at = 0; at < frames;) {      /* one buffer per channel comes in, left and right in turn go out */
            uint32_t n = frames - at > 512 ? 512 : frames - at;
            for (uint32_t c = 0; c < 2; c++) { const float *src = (const float *)l->mBuffers[c < l->mNumberBuffers ? c : 0].mData + at; for (uint32_t i = 0; i < n; i++) inter[2 * i + c] = src[i]; }
            sound_samples += gab_ring_push(&sound, inter, 2 * n); at += n;
        }
        CFRelease(block);
    }
}
- (void)stream:(SCStream *)s didStopWithError:(NSError *)e { (void)s; [self stopWith:(int32_t)e.code]; }
@end

/* ---- on the capture thread. What waits here without a limit has a caller with a deadline. ---- */
typedef struct { gab_job job; gab_capture_config config; uint32_t which; gab_source *sources; gab_device *cameras; size_t n; } capture_job;

static SCShareableContent *content(uint32_t which) {
    __block SCShareableContent *got = nil; dispatch_semaphore_t done = dispatch_semaphore_create(0);
    void (^take)(SCShareableContent *, NSError *) = ^(SCShareableContent *c, NSError *e) { (void)e; got = [c retain]; dispatch_semaphore_signal(done); };
    if (which == GAB_LIST_OWN) [SCShareableContent getCurrentProcessShareableContentWithCompletionHandler:take];
    else [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES completionHandler:take];
    dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER); dispatch_release(done); return [got autorelease];
}
static void run_sources(gab_job *j) { @autoreleasepool {
    capture_job *k = (capture_job *)j; SCShareableContent *c = content(k->which); if (!c) { j->error = GAB_NOT_SUPPORTED; return; } size_t i = 0;
    for (SCDisplay *d in c.displays) if (i < k->n) { k->sources[i] = (gab_source){ d.displayID, 0, (uint32_t)d.width, (uint32_t)d.height, "", "", "" }; snprintf(k->sources[i].title, sizeof k->sources[i].title, "Display %u", d.displayID); i++; }
    for (SCWindow *w in c.windows) if (i < k->n) { k->sources[i] = (gab_source){ w.windowID, 1, (uint32_t)w.frame.size.width, (uint32_t)w.frame.size.height, "", "", "" }; strlcpy(k->sources[i].title, w.title.UTF8String ?: "", sizeof k->sources[i].title); i++; }
    j->error = (int32_t)i;
} }
static void undo_lists(gab_job *j) { capture_job *k = (capture_job *)j; free(k->sources); free(k->cameras); free(k); }

/* A number for a camera that stays the same while it is plugged in: its lasting name, hashed. */
static uint32_t camera_id(AVCaptureDevice *d) { uint32_t h = 2166136261u; for (const char *p = d.uniqueID.UTF8String; p && *p; p++) h = (h ^ (uint8_t)*p) * 16777619u; return h ? h : 1; }
static NSArray<AVCaptureDevice *> *all_cameras(void) {
    return [AVCaptureDeviceDiscoverySession discoverySessionWithDeviceTypes:@[AVCaptureDeviceTypeBuiltInWideAngleCamera, AVCaptureDeviceTypeExternal, AVCaptureDeviceTypeContinuityCamera] mediaType:AVMediaTypeVideo position:AVCaptureDevicePositionUnspecified].devices;
}
static void run_cameras(gab_job *j) { @autoreleasepool {
    capture_job *k = (capture_job *)j; size_t i = 0; NSString *preferred = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo].uniqueID;
    for (AVCaptureDevice *d in all_cameras()) if (i < k->n) {
        k->cameras[i] = (gab_device){ .id = camera_id(d), .kind = GAB_CAMERA, .preferred = [d.uniqueID isEqualToString:preferred] };
        strlcpy(k->cameras[i].name, d.localizedName.UTF8String ?: "", sizeof k->cameras[i].name); strlcpy(k->cameras[i].key, d.uniqueID.UTF8String ?: "", sizeof k->cameras[i].key); i++;
    }
    j->error = (int32_t)i;
} }

static int32_t open_camera(GabCapture *g, const gab_capture_config *c, int32_t *system_error) {
    if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo] != AVAuthorizationStatusAuthorized) return GAB_DENIED;
    AVCaptureDevice *camera = c->source ? nil : [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
    if (c->source) for (AVCaptureDevice *d in all_cameras()) if (camera_id(d) == c->source) camera = d;
    if (!camera) return GAB_NO_DEVICE;
    NSError *e = nil; AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:camera error:&e]; if (!input) { *system_error = (int32_t)e.code; return GAB_NO_DEVICE; }
    g->session = [[AVCaptureSession alloc] init]; g->output = [[AVCaptureVideoDataOutput alloc] init];
    NSString *preset = c->height > 720 ? AVCaptureSessionPreset1920x1080 : c->height > 480 ? AVCaptureSessionPreset1280x720 : AVCaptureSessionPreset640x480;
    if (![g->session canAddInput:input] || ![g->session canAddOutput:g->output]) return GAB_NOT_SUPPORTED;
    [g->session beginConfiguration]; [g->session addInput:input]; [g->session addOutput:g->output];
    /* A camera without this size gives its own; the encoder scales. */
    if ([g->session canSetSessionPreset:preset]) g->session.sessionPreset = preset;
    g->output.videoSettings = @{ (id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange) };
    g->output.alwaysDiscardsLateVideoFrames = YES; [g->output setSampleBufferDelegate:g queue:g->pictures_q]; [g->session commitConfiguration];
    __block GabCapture *weak = g;      /* `close_capture` removes the watcher before `g` goes */
    g->watcher = [[[NSNotificationCenter defaultCenter] addObserverForName:AVCaptureDeviceWasDisconnectedNotification object:camera queue:nil usingBlock:^(NSNotification *n) { (void)n; [weak stopWith:-1]; }] retain];
    [g->session startRunning]; return g->session.running ? GAB_OK : GAB_NOT_SUPPORTED;
}
static int32_t open_screen(GabCapture *g, const gab_capture_config *c, int32_t *system_error) {
    bool own = c->from == GAB_FROM_OWN_WINDOW; if (!own && !CGPreflightScreenCaptureAccess()) return GAB_DENIED;
    SCShareableContent *sc = content(own ? GAB_LIST_OWN : GAB_LIST_ALL); SCContentFilter *filter = nil;
    if (c->from == GAB_FROM_DISPLAY) { for (SCDisplay *d in sc.displays) if (d.displayID == c->source) filter = [[[SCContentFilter alloc] initWithDisplay:d excludingWindows:@[]] autorelease]; }
    else for (SCWindow *w in sc.windows) if (w.windowID == c->source) filter = [[[SCContentFilter alloc] initWithDesktopIndependentWindow:w] autorelease];
    if (!filter) return GAB_NO_DEVICE;
    SCStreamConfiguration *f = [[[SCStreamConfiguration alloc] init] autorelease];
    f.width = c->width; f.height = c->height; f.pixelFormat = kCVPixelFormatType_32BGRA; f.minimumFrameInterval = CMTimeMake(1, (int32_t)c->fps); f.queueDepth = 5; f.showsCursor = YES;
    f.capturesAudio = c->sound != 0; f.sampleRate = 48000; f.channelCount = 2; f.excludesCurrentProcessAudio = !own;
    g->stream = [[SCStream alloc] initWithFilter:filter configuration:f delegate:g]; NSError *e = nil;
    if (![g->stream addStreamOutput:g type:SCStreamOutputTypeScreen sampleHandlerQueue:g->pictures_q error:&e] || (c->sound && ![g->stream addStreamOutput:g type:SCStreamOutputTypeAudio sampleHandlerQueue:g->sound_q error:&e])) { *system_error = (int32_t)e.code; return GAB_NOT_SUPPORTED; }
    __block int32_t failed = 0; dispatch_semaphore_t started = dispatch_semaphore_create(0);
    [g->stream startCaptureWithCompletionHandler:^(NSError *x) { if (x) failed = (int32_t)x.code; dispatch_semaphore_signal(started); }];
    dispatch_semaphore_wait(started, DISPATCH_TIME_FOREVER); dispatch_release(started);
    if (failed) { *system_error = failed; return failed == SCStreamErrorUserDeclined ? GAB_DENIED : GAB_NOT_SUPPORTED; }
    return GAB_OK;
}
static void close_capture(GabCapture *g) { @autoreleasepool {
    if (g->watcher) [[NSNotificationCenter defaultCenter] removeObserver:g->watcher];
    if (g->session) { [g->output setSampleBufferDelegate:nil queue:NULL]; [g->session stopRunning]; }
    if (g->stream) {
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [g->stream stopCaptureWithCompletionHandler:^(NSError *e) { (void)e; dispatch_semaphore_signal(done); }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER); dispatch_release(done);
    }
    dispatch_sync(g->pictures_q, ^{}); dispatch_sync(g->sound_q, ^{}); [g release];
} }
static void run_open(gab_job *j) { @autoreleasepool {
    capture_job *k = (capture_job *)j; j->error = k->config.from == GAB_FROM_CAMERA ? open_camera(j->object, &k->config, &j->system_error) : open_screen(j->object, &k->config, &j->system_error);
} }
static void run_close(gab_job *j) { close_capture(j->object); }
static void undo_open(gab_job *j) { close_capture(j->object); free(j); }

/* ---- for Blood ---- */
int32_t gab_sound_devices(gab_device *out, size_t n);
int32_t gab_device_list(gab_device *out, size_t n) {
    int32_t sounds = gab_sound_devices(out, n); if (sounds < 0) return sounds;
    capture_job *k = calloc(1, sizeof *k); if (!k) return GAB_NO_MEMORY;
    k->n = n - (size_t)sounds; k->job.run = run_cameras; k->job.undo = undo_lists; k->cameras = calloc(k->n + 1, sizeof *k->cameras); if (!k->cameras) { free(k); return GAB_NO_MEMORY; }
    int32_t rc = gab_ask(&capture_worker, &k->job); if (rc) return rc;
    rc = k->job.error; if (rc > 0) memcpy(out + sounds, k->cameras, (size_t)rc * sizeof *out);
    undo_lists(&k->job); return rc < 0 ? rc : sounds + rc;
}
int32_t gab_ask_for(uint32_t what) { @autoreleasepool {
    /* The answer about the screen counts from the next start, so nobody waits for it. */
    if (what == GAB_ASK_SCREEN) { if (!CGPreflightScreenCaptureAccess()) CGRequestScreenCaptureAccess(); return 0; }
    AVMediaType kind = what == GAB_ASK_CAMERA ? AVMediaTypeVideo : AVMediaTypeAudio;
    if ([AVCaptureDevice authorizationStatusForMediaType:kind] != AVAuthorizationStatusNotDetermined) return 0;
    static _Atomic bool asked[2]; if (!atomic_exchange(&asked[what], true)) [AVCaptureDevice requestAccessForMediaType:kind completionHandler:^(BOOL yes) { (void)yes; }];
    return 1;
} }
int32_t gab_screen_allowed(void) { return CGPreflightScreenCaptureAccess(); }
int32_t gab_screen_list(uint32_t which, gab_source *out, size_t n) {
    if (which == GAB_LIST_ALL && !CGPreflightScreenCaptureAccess()) return GAB_DENIED;
    capture_job *k = calloc(1, sizeof *k); if (!k) return GAB_NO_MEMORY;
    k->which = which; k->n = n; k->job.run = run_sources; k->job.undo = undo_lists; k->sources = calloc(n, sizeof *k->sources); if (!k->sources) { free(k); return GAB_NO_MEMORY; }
    int32_t rc = gab_ask(&capture_worker, &k->job); if (rc) return rc;
    rc = k->job.error; if (rc > 0) memcpy(out, k->sources, (size_t)rc * sizeof *out);
    undo_lists(&k->job); return rc;
}
uint32_t gab_capture_open(gab_capture_config *c, int32_t *error, int32_t *system_error) {
    *error = GAB_OK; *system_error = 0; if (c->from > GAB_FROM_CAMERA || !c->width || !c->height || !c->fps || c->fps > 240) { *error = GAB_BAD_ARGUMENT; return 0; }
    GabCapture *g = [[GabCapture alloc] init]; capture_job *k = calloc(1, sizeof *k); if (!g || !k) { [g release]; free(k); *error = GAB_NO_MEMORY; return 0; }
    *k = (capture_job){ .job = { .run = run_open, .undo = undo_open, .object = g }, .config = *c };
    int32_t rc = gab_ask(&capture_worker, &k->job); if (rc) { *error = rc; return 0; }
    *error = k->job.error; *system_error = k->job.system_error; uint32_t id = *error ? 0 : gab_table_put(&captures, g);
    if (id) { free(k); return id; }
    if (!*error) *error = GAB_NO_MEMORY;
    /* What did open of it is closed where it was opened. */
    k->job = (gab_job){ .run = run_close, .object = g }; if (!gab_ask(&capture_worker, &k->job)) free(k);
    return 0;
}
int32_t gab_capture_next(uint32_t id, gab_picture *p, uint32_t timeout_ms) {
    GabCapture *g = gab_table_use(&captures, id); if (!g) return GAB_BAD_HANDLE; int32_t rc = GAB_TIMEOUT;
    dispatch_time_t end = dispatch_time(DISPATCH_TIME_NOW, (int64_t)timeout_ms * 1000000);
    do {
        os_unfair_lock_lock(&g->lock); CVPixelBufferRef pb = g->newest; int64_t pts = g->newest_pts; g->newest = NULL; os_unfair_lock_unlock(&g->lock);
        if (pb) {
            int64_t age = (int64_t)(clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1000) - pts; uint32_t f = gab_frame_wrap(pb); CVPixelBufferRelease(pb);
            *p = (gab_picture){ pts, age > 0 ? age : 0, f, 0 }; rc = f ? GAB_OK : GAB_NO_MEMORY; break;
        }
        if (atomic_load(&g->stopped_with)) { rc = GAB_NO_DEVICE; break; }
    } while (!dispatch_semaphore_wait(g->arrived, end));
    gab_table_done(&captures, id); return rc;
}
int32_t gab_capture_sound(uint32_t id, float *stereo, size_t n) { GabCapture *g = gab_table_use(&captures, id); if (!g) return GAB_BAD_HANDLE; int32_t got = (int32_t)gab_ring_pop(&g->sound, stereo, (uint32_t)(n & ~1ul)); gab_table_done(&captures, id); return got; }
/* A window comes with the sound of its program, a screen with that of all. The system tells no other choice. */
int32_t gab_capture_hear(uint32_t id, const char *app, size_t n) { (void)id; (void)app; (void)n; return GAB_NOT_SUPPORTED; }
int32_t gab_screen_pick(gab_source *out) { (void)out; return GAB_NOT_SUPPORTED; }
void gab_screen_pick_end(void) {}
/* macOS lets no program change how loud another one is. */
int32_t gab_programs_list(gab_program *out, size_t n) { (void)out; (void)n; return GAB_NOT_SUPPORTED; }
int32_t gab_programs_volume(uint32_t id, float *volumes, size_t n) { (void)id; (void)volumes; (void)n; return GAB_NOT_SUPPORTED; }
int32_t gab_programs_set(uint32_t id, const float *volumes, size_t n) { (void)id; (void)volumes; (void)n; return GAB_NOT_SUPPORTED; }
void gab_programs_rest(void) {}
int32_t gab_capture_get_stats(uint32_t id, gab_capture_stats *s) { GabCapture *g = gab_table_use(&captures, id); if (!g) return GAB_BAD_HANDLE; *s = (gab_capture_stats){ g->delivered, g->idle, g->replaced, g->sound_samples, g->stopped_with, 0 }; gab_table_done(&captures, id); return GAB_OK; }
int32_t gab_capture_close(uint32_t id) {
    GabCapture *g = gab_table_take(&captures, id); if (!g) return GAB_BAD_HANDLE;
    capture_job *k = calloc(1, sizeof *k); if (!k) abort();
    k->job = (gab_job){ .run = run_close, .object = g }; int32_t rc = gab_ask(&capture_worker, &k->job); if (!rc) free(k);
    return rc;
}
