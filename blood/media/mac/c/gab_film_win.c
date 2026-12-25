/* Films and sound files on Windows, read by Media Foundation: what the system brings, and what the person installed for it. */
#include "gab_media_win.h"

static gab_table films = GAB_TABLE_INIT(8);
typedef struct { IMFSourceReader *reader; IMFMediaType *gives; uint32_t part, turned; int64_t from_us; float *pcm; size_t have, at; bool over; } film;
static DWORD stream_of(const film *f) { return (DWORD)(f->part == GAB_FILM_SOUND ? MF_SOURCE_READER_FIRST_AUDIO_STREAM : MF_SOURCE_READER_FIRST_VIDEO_STREAM); }
static void film_free(film *f) { DROP(f->gives); DROP(f->reader); free(f->pcm); free(f); }

/* `converts` only where the decoder does not give what we show, for bright films of ten bits. */
static int32_t start(film *f, const WCHAR *path, bool converts) {
    IMFAttributes *how = NULL; IMFMediaType *native = NULL, *want = NULL; DWORD mine = stream_of(f); UINT32 turned = 0;
    if (FAILED(gab_mf.MFCreateAttributes(&how, 2))) return GAB_NO_MEMORY;
    IMFAttributes_SetUINT32(how, &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, TRUE); if (converts) IMFAttributes_SetUINT32(how, &MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, TRUE);
    HRESULT rc = gab_mf.MFCreateSourceReaderFromURL(path, how, &f->reader); DROP(how); if (FAILED(rc)) return GAB_NOT_SUPPORTED;
    if (FAILED(IMFSourceReader_GetNativeMediaType(f->reader, mine, 0, &native))) return GAB_NO_DEVICE;
    if (f->part == GAB_FILM_PICTURES && SUCCEEDED(IMFMediaType_GetUINT32(native, &MF_MT_VIDEO_ROTATION, &turned))) f->turned = turned;
    DROP(native); IMFSourceReader_SetStreamSelection(f->reader, (DWORD)MF_SOURCE_READER_ALL_STREAMS, FALSE); IMFSourceReader_SetStreamSelection(f->reader, mine, TRUE);
    if (FAILED(gab_mf.MFCreateMediaType(&want))) return GAB_NO_MEMORY;
    IMFMediaType_SetGUID(want, &MF_MT_MAJOR_TYPE, f->part == GAB_FILM_SOUND ? &MFMediaType_Audio : &MFMediaType_Video); IMFMediaType_SetGUID(want, &MF_MT_SUBTYPE, f->part == GAB_FILM_SOUND ? &MFAudioFormat_Float : &MFVideoFormat_NV12);
    if (f->part == GAB_FILM_SOUND) {
        IMFMediaType_SetUINT32(want, &MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000); IMFMediaType_SetUINT32(want, &MF_MT_AUDIO_NUM_CHANNELS, 2); IMFMediaType_SetUINT32(want, &MF_MT_AUDIO_BITS_PER_SAMPLE, 32);
        IMFMediaType_SetUINT32(want, &MF_MT_AUDIO_BLOCK_ALIGNMENT, 8); IMFMediaType_SetUINT32(want, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 384000);
    }
    rc = IMFSourceReader_SetCurrentMediaType(f->reader, mine, NULL, want); DROP(want);
    if (SUCCEEDED(rc)) rc = IMFSourceReader_GetCurrentMediaType(f->reader, mine, &f->gives);
    return SUCCEEDED(rc) ? GAB_OK : GAB_NOT_SUPPORTED;
}
uint32_t gab_film_open(const char *path, size_t n, uint32_t part, gab_film_info *info, int32_t *error) {
    *info = (gab_film_info){ 0 }; *error = GAB_NOT_SUPPORTED; if (!gab_mf_ready()) return 0;
    WCHAR name[1024]; int len = n < 4096 ? MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, (int)n, name, 1023) : 0; if (len <= 0) { *error = GAB_BAD_ARGUMENT; return 0; }
    name[len] = 0; film *f = calloc(1, sizeof *f); if (!f) { *error = GAB_NO_MEMORY; return 0; }
    f->part = part; *error = start(f, name, false); if (*error == GAB_NOT_SUPPORTED && f->reader && part == GAB_FILM_PICTURES) { DROP(f->reader); *error = start(f, name, true); }
    if (*error) { film_free(f); return 0; }
    PROPVARIANT v = { 0 }; if (SUCCEEDED(IMFSourceReader_GetPresentationAttribute(f->reader, (DWORD)MF_SOURCE_READER_MEDIASOURCE, &MF_PD_DURATION, &v)) && v.vt == VT_UI8) info->length_us = (int64_t)(v.uhVal.QuadPart / 10);
    UINT64 size = 0; MFVideoArea area; IMFMediaType_GetUINT64(f->gives, &MF_MT_FRAME_SIZE, &size); uint32_t w = (uint32_t)(size >> 32), h = (uint32_t)size;
    if (SUCCEEDED(IMFMediaType_GetBlob(f->gives, &MF_MT_MINIMUM_DISPLAY_APERTURE, (UINT8 *)&area, sizeof area, NULL)) && area.Area.cx > 0 && area.Area.cy > 0) { w = (uint32_t)area.Area.cx; h = (uint32_t)area.Area.cy; }
    if (part == GAB_FILM_PICTURES) { bool side = f->turned == 90 || f->turned == 270; info->width = side ? h : w; info->height = side ? w : h; }
    uint32_t id = gab_table_put(&films, f); if (!id) { *error = GAB_NO_MEMORY; film_free(f); } return id;
}
/* The next sample that is not over before the place somebody jumped to: the reader itself jumps to a whole picture before it. */
static IMFSample *next(film *f, int64_t *at_us, int32_t *rc) {
    *rc = GAB_OK;
    while (!f->over) {
        DWORD flags = 0; LONGLONG at = 0, lasts = 0; IMFSample *s = NULL; HRESULT r = IMFSourceReader_ReadSample(f->reader, stream_of(f), 0, NULL, &flags, &at, &s);
        if (FAILED(r) || flags & MF_SOURCE_READERF_ERROR) { DROP(s); f->over = true; *rc = GAB_NOT_SUPPORTED; return NULL; }
        if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) { DROP(f->gives); IMFSourceReader_GetCurrentMediaType(f->reader, stream_of(f), &f->gives); }
        if (flags & MF_SOURCE_READERF_ENDOFSTREAM) f->over = true;
        if (!s) continue;
        if (FAILED(IMFSample_GetSampleDuration(s, &lasts))) lasts = 0;
        *at_us = at / 10; if (!lasts ? *at_us >= f->from_us : (at + lasts) / 10 > f->from_us) return s;
        DROP(s);
    }
    return NULL;
}
static film *use(uint32_t id, uint32_t part) { gab_com(); film *f = gab_table_use(&films, id); if (f && f->part != part) { gab_table_done(&films, id); return NULL; } return f; }
int32_t gab_film_sound(uint32_t id, float *stereo, size_t n) {
    film *f = use(id, GAB_FILM_SOUND); if (!f) return GAB_BAD_HANDLE; size_t got = 0; int32_t rc = GAB_OK;
    while (got < n) {
        if (f->at == f->have) {
            f->at = f->have = 0; int64_t at = 0; IMFSample *s = next(f, &at, &rc); if (!s) break;
            IMFMediaBuffer *b = NULL; BYTE *data = NULL; DWORD len = 0;
            if (SUCCEEDED(IMFSample_ConvertToContiguousBuffer(s, &b)) && SUCCEEDED(IMFMediaBuffer_Lock(b, &data, NULL, &len))) {
                float *room = len ? realloc(f->pcm, len) : NULL; if (room) { f->pcm = room; memcpy(room, data, len); f->have = len / sizeof(float); }
                size_t early = at < f->from_us ? (size_t)((f->from_us - at) * 48 / 1000) * 2 : 0; f->at = early < f->have ? early : f->have; IMFMediaBuffer_Unlock(b);
            }
            DROP(b); DROP(s); continue;
        }
        size_t k = f->have - f->at; if (k > n - got) k = n - got;
        memcpy(stereo + got, f->pcm + f->at, k * sizeof(float)); f->at += k; got += k;
    }
    gab_table_done(&films, id); return got ? (int32_t)got : rc;
}
int32_t gab_film_picture(uint32_t id, gab_picture *p) {
    film *f = use(id, GAB_FILM_PICTURES); if (!f) return GAB_BAD_HANDLE; int32_t rc; int64_t at = 0; *p = (gab_picture){ 0 }; IMFSample *s = next(f, &at, &rc);
    if (s) {
        gab_picture_data *d = f->gives ? gab_mf_picture(s, f->gives) : NULL; if (d && f->turned) d = gab_picture_turn(d, f->turned);
        p->pts_us = at; if (!d || !(p->frame = gab_frame_wrap(d))) rc = GAB_NO_MEMORY; DROP(s);
    }
    gab_table_done(&films, id); return rc;
}
int32_t gab_film_seek(uint32_t id, int64_t at_us) {
    gab_com(); film *f = gab_table_use(&films, id); if (!f) return GAB_BAD_HANDLE; if (at_us < 0) at_us = 0;
    PROPVARIANT v = { 0 }; v.vt = VT_I8; v.hVal.QuadPart = at_us * 10; f->from_us = at_us; f->have = f->at = 0; f->over = false;
    HRESULT rc = IMFSourceReader_SetCurrentPosition(f->reader, &GUID_NULL, &v); gab_table_done(&films, id); return SUCCEEDED(rc) ? GAB_OK : GAB_NOT_SUPPORTED;
}
int32_t gab_film_close(uint32_t id) { gab_com(); film *f = gab_table_take(&films, id); if (!f) return GAB_BAD_HANDLE; film_free(f); return GAB_OK; }
