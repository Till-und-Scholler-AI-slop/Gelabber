/* Media Foundation, looked up while the program runs: the editions of Windows without media ("N") do not have it, and a program
 * that names it would not start there. */
#ifndef GAB_MEDIA_WIN_H
#define GAB_MEDIA_WIN_H
#include "gab_picture.h"
#include "gab_win.h"
#include <mfapi.h>
#include <mfidl.h>
#include <mfobjects.h>
#include <mfreadwrite.h>
#include <mftransform.h>
#include <mferror.h>
#define GAB_MF_CALLS(X) X(MFStartup) X(MFCreateAttributes) X(MFCreateMediaType) X(MFCreateSample) X(MFCreateMemoryBuffer) X(MFTEnumEx) X(MFCreateDXGIDeviceManager)
typedef struct {
#define X(name) __typeof__(&name) name;
    GAB_MF_CALLS(X)
#undef X
    __typeof__(&MFEnumDeviceSources) MFEnumDeviceSources; __typeof__(&MFCreateSourceReaderFromMediaSource) MFCreateSourceReaderFromMediaSource; __typeof__(&MFCreateSourceReaderFromURL) MFCreateSourceReaderFromURL;
} gab_mf_calls;
extern gab_mf_calls gab_mf;
bool gab_mf_ready(void);
static inline uint64_t gab_pair(uint32_t a, uint32_t b) { return (uint64_t)a << 32 | b; }
/* The picture in a sample of the type `t`, which is NV12, without the lines that a codec only adds. */
gab_picture_data *gab_mf_picture(IMFSample *s, IMFMediaType *t);
#endif
