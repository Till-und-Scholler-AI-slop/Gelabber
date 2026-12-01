// The audio device module's devices as the web client sees them, read from
// the module (listing and ids: audio_device_list.h) and selected.
// Header-only, used by the engine (gelabber_media.cc) and the audio
// pipeline (audio_pipeline.h).
#ifndef GELABBER_AUDIO_DEVICES_H
#define GELABBER_AUDIO_DEVICES_H

#include "audio_device_list.h"

#include <api/audio/audio_device.h>

#include <cstdint>
#include <vector>

namespace gelabber
{
	static_assert(kAudioDeviceNameSize == webrtc::kAdmMaxDeviceNameSize);
	static_assert(kAudioDeviceGuidSize == webrtc::kAdmMaxGuidSize);

	inline std::vector<AudioDeviceEntry> RecordingDevices(webrtc::AudioDeviceModule& adm)
	{
		return ListAudioDevices(
		  [&] { return adm.RecordingDevices(); },
		  [&](uint16_t i, char* name, char* guid) { return adm.RecordingDeviceName(i, name, guid); });
	}

	inline std::vector<AudioDeviceEntry> PlayoutDevices(webrtc::AudioDeviceModule& adm)
	{
		return ListAudioDevices(
		  [&] { return adm.PlayoutDevices(); },
		  [&](uint16_t i, char* name, char* guid) { return adm.PlayoutDeviceName(i, name, guid); });
	}

	// Windows has two defaults. The system default is the console role:
	// streams on the communications role make Windows turn every other
	// application down for as long as they run.
	inline int32_t SelectRecordingDevice(webrtc::AudioDeviceModule& adm, int index)
	{
		return index == kDefaultAudioDevice ? adm.SetRecordingDevice(webrtc::AudioDeviceModule::kDefaultDevice)
		                                    : adm.SetRecordingDevice(static_cast<uint16_t>(index));
	}

	inline int32_t SelectPlayoutDevice(webrtc::AudioDeviceModule& adm, int index)
	{
		return index == kDefaultAudioDevice ? adm.SetPlayoutDevice(webrtc::AudioDeviceModule::kDefaultDevice)
		                                    : adm.SetPlayoutDevice(static_cast<uint16_t>(index));
	}
} // namespace gelabber

#endif
