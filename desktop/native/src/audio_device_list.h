// The audio device module's devices as the web client sees them: listing
// with stable ids and lookup. Kept free of libwebrtc so that it also runs in
// a plain test (../tests/audio_device_list_test.cc); audio_devices.h reads
// the module through it.
#ifndef GELABBER_AUDIO_DEVICE_LIST_H
#define GELABBER_AUDIO_DEVICE_LIST_H

#include <cstddef>
#include <cstdint>
#include <map>
#include <optional>
#include <string>
#include <vector>

namespace gelabber
{
	// The module's name and GUID buffers (webrtc::kAdmMaxDeviceNameSize,
	// webrtc::kAdmMaxGuidSize; audio_devices.h checks that they agree).
	inline constexpr std::size_t kAudioDeviceNameSize = 128;
	inline constexpr std::size_t kAudioDeviceGuidSize = 128;

	// Stands for the system default where the module has no index for it.
	inline constexpr int kDefaultAudioDevice = -1;
#if defined(WEBRTC_WIN)
	// Core Audio lists the endpoints only; the default is a role that is
	// selected on its own (SelectRecordingDevice, SelectPlayoutDevice).
	inline constexpr bool kDefaultAudioDeviceIsListed = false;
#else
	// Index 0 is the system default (PulseAudio).
	inline constexpr bool kDefaultAudioDeviceIsListed = true;
#endif

	// The text in one of the module's name or GUID buffers as valid UTF-8,
	// read within the buffer: the module may fill it without a terminator
	// (PulseAudio's default: "default: " and 119 bytes of its name). The
	// module cuts a long name to fit, in the middle of a character too; the
	// part of a character left at the end is dropped. Other bytes that are
	// no UTF-8 become U+FFFD, one for each broken sequence, so that the id
	// the JSON carries is the one FindAudioDevice compares (GEL-492).
	inline std::string AudioDeviceText(const char* buffer, std::size_t size)
	{
		const auto* bytes  = reinterpret_cast<const unsigned char*>(buffer);
		std::size_t length = 0;
		while (length < size && bytes[length] != 0)
			++length;
		std::string out;
		out.reserve(length);
		for (std::size_t i = 0; i < length;)
		{
			// The sequence's length and the range of its second byte
			// (Unicode 15, table 3-7).
			const unsigned char lead = bytes[i];
			std::size_t need         = 0;
			unsigned char low = 0x80, high = 0xBF;
			if (lead <= 0x7F)
				need = 1;
			else if (lead >= 0xC2 && lead <= 0xDF)
				need = 2;
			else if (lead >= 0xE0 && lead <= 0xEF)
			{
				need = 3;
				low  = lead == 0xE0 ? 0xA0 : 0x80;
				high = lead == 0xED ? 0x9F : 0xBF;
			}
			else if (lead >= 0xF0 && lead <= 0xF4)
			{
				need = 4;
				low  = lead == 0xF0 ? 0x90 : 0x80;
				high = lead == 0xF4 ? 0x8F : 0xBF;
			}
			// How much of the sequence is there and fits.
			std::size_t have = need > 0 ? 1 : 0;
			while (have > 0 && have < need && i + have < length)
			{
				const unsigned char next = bytes[i + have];
				if (next < (have == 1 ? low : 0x80) || next > (have == 1 ? high : 0xBF))
					break;
				++have;
			}
			if (need > 0 && have == need)
				out.append(buffer + i, need);
			else if (need > 0 && i + have == length)
				break; // the cut
			else
				out += "\xEF\xBF\xBD";
			i += have > 0 ? have : 1;
		}
		return out;
	}

	struct AudioDeviceEntry
	{
		// The module's index, or kDefaultAudioDevice.
		int index;
		std::string id;
		std::string name;
	};

	// Devices in module order, the system default first with id "". Other
	// ids are the module's GUID where it has one (Windows endpoint ids);
	// libwebrtc's PulseAudio module reports none, so there the display
	// name is the id, numbered when names repeat.
	template<typename Count, typename NameOf>
	std::vector<AudioDeviceEntry> ListAudioDevices(Count count, NameOf nameOf)
	{
		std::vector<AudioDeviceEntry> out;
		if (!kDefaultAudioDeviceIsListed)
			out.push_back({ kDefaultAudioDevice, "", "Default" });
		std::map<std::string, int> seen;
		char name[kAudioDeviceNameSize];
		char guid[kAudioDeviceGuidSize];
		for (int i = 0, n = count(); i < n; ++i)
		{
			name[0] = guid[0] = '\0';
			if (nameOf(static_cast<uint16_t>(i), name, guid) != 0)
				continue;
			const auto shown = AudioDeviceText(name, sizeof name);
			std::string id;
			if (i > 0 || !kDefaultAudioDeviceIsListed)
			{
				id = guid[0] != '\0' ? AudioDeviceText(guid, sizeof guid) : shown;
				if (const int repeat = ++seen[id]; repeat > 1)
					id += " (" + std::to_string(repeat) + ")";
			}
			out.push_back({ i, id, shown });
		}
		return out;
	}

	// The index of the device with this id, if there is one.
	inline std::optional<int> FindAudioDevice(const std::vector<AudioDeviceEntry>& devices, const std::string& id)
	{
		for (const auto& device : devices)
			if (device.id == id)
				return device.index;
		return std::nullopt;
	}

	// The device to go back to when a switch away from `id` fails: that one,
	// or the system default once it is gone.
	inline std::optional<int> PreviousAudioDevice(const std::vector<AudioDeviceEntry>& devices, const std::string& id)
	{
		if (const auto index = FindAudioDevice(devices, id))
			return index;
		return FindAudioDevice(devices, "");
	}
} // namespace gelabber

#endif
