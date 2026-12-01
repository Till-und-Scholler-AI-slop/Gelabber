// Listing audio devices (../src/audio_device_list.h) from a fake module that
// fills its buffers as libwebrtc's PulseAudio module does: the description
// cut to 127 bytes, the default as "default: " and 119 bytes of it with no
// room left for the terminator. Every name and id is valid UTF-8, a cut
// drops the broken character, and each id finds its own device (GEL-492:
// a long name with a character cut in two could not be chosen). No
// libwebrtc, no sound card.
//
// desktop/core/tests/voice.rs builds and runs this with the host's C++
// compiler. By hand, in desktop/native:
//   c++ -std=c++20 -O2 -I src -o list_test tests/audio_device_list_test.cc && ./list_test
#include "audio_device_list.h"

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

using gelabber::AudioDeviceEntry;
using gelabber::FindAudioDevice;
using gelabber::kAudioDeviceGuidSize;
using gelabber::kAudioDeviceNameSize;
using gelabber::ListAudioDevices;

namespace
{
	int failures = 0;

	void Expect(bool holds, const std::string& what)
	{
		if (holds)
			return;
		std::printf("FAILED: %s\n", what.c_str());
		++failures;
	}

	// Whether `text` is well-formed UTF-8 (Unicode 15, table 3-7), written
	// apart from the code under test.
	bool ValidUtf8(const std::string& text)
	{
		const auto* s = reinterpret_cast<const unsigned char*>(text.data());
		const std::size_t n = text.size();
		for (std::size_t i = 0; i < n;)
		{
			const unsigned char b = s[i];
			std::size_t length = 0;
			unsigned char low = 0x80, high = 0xBF;
			if (b <= 0x7F)
				length = 1;
			else if (b >= 0xC2 && b <= 0xDF)
				length = 2;
			else if (b == 0xE0)
				length = 3, low = 0xA0;
			else if (b == 0xED)
				length = 3, high = 0x9F;
			else if (b >= 0xE1 && b <= 0xEF)
				length = 3;
			else if (b == 0xF0)
				length = 4, low = 0x90;
			else if (b == 0xF4)
				length = 4, high = 0x8F;
			else if (b >= 0xF1 && b <= 0xF3)
				length = 4;
			else
				return false;
			if (i + length > n)
				return false;
			for (std::size_t k = 1; k < length; ++k)
			{
				const unsigned char c = s[i + k];
				if (c < (k == 1 ? low : 0x80) || c > (k == 1 ? high : 0xBF))
					return false;
			}
			i += length;
		}
		return true;
	}

	struct FakeDevice
	{
		std::string description;
		std::string guid{};
	};

	// libwebrtc's AudioDeviceLinuxPulse: the buffers are cleared, a device
	// gets strncpy of its description with the last byte set to 0, and the
	// default (index 0) "default: " followed by strncpy of 119 bytes of its
	// description, which ends without a terminator once it is that long.
	// A GUID is copied the same way (the Windows modules have one).
	std::vector<AudioDeviceEntry> List(const std::vector<FakeDevice>& devices)
	{
		return ListAudioDevices(
		  [&] { return static_cast<int>(devices.size()); },
		  [&](uint16_t i, char* name, char* guid) {
			  std::memset(name, 0, kAudioDeviceNameSize);
			  std::memset(guid, 0, kAudioDeviceGuidSize);
			  // As the module cuts its own copy of the description first.
			  char cut[kAudioDeviceNameSize];
			  std::strncpy(cut, devices[i].description.c_str(), kAudioDeviceNameSize);
			  cut[kAudioDeviceNameSize - 1] = '\0';
			  if (i == 0 && gelabber::kDefaultAudioDeviceIsListed)
			  {
				  std::memcpy(name, "default: ", 9);
				  std::memcpy(name + 9, cut, std::min(std::strlen(cut), kAudioDeviceNameSize - 9));
			  }
			  else
				  std::memcpy(name, cut, kAudioDeviceNameSize);
			  std::memcpy(guid, devices[i].guid.data(), std::min(devices[i].guid.size(), kAudioDeviceGuidSize - 1));
			  return 0;
		  });
	}

	const AudioDeviceEntry* At(const std::vector<AudioDeviceEntry>& listed, int index)
	{
		for (const auto& device : listed)
			if (device.index == index)
				return &device;
		return nullptr;
	}

	std::string Repeat(const std::string& part, int times)
	{
		std::string out;
		for (int i = 0; i < times; ++i)
			out += part;
		return out;
	}

	// Each listed device is valid UTF-8 and found by its own id.
	void ExpectListedAndFound(const std::vector<AudioDeviceEntry>& listed, const std::string& what)
	{
		for (const auto& device : listed)
		{
			const auto at = std::to_string(device.index);
			Expect(ValidUtf8(device.name), what + ": name of device " + at + " is UTF-8");
			Expect(ValidUtf8(device.id), what + ": id of device " + at + " is UTF-8");
			Expect(device.name.size() < kAudioDeviceNameSize + 1, what + ": name of device " + at + " stays in its buffer");
			const auto found = FindAudioDevice(listed, device.id);
			Expect(found && *found == device.index, what + ": device " + at + " is found by its id");
		}
	}
} // namespace

int main()
{
	const std::string prefix = "Gelabber ";
	// 126 bytes, then "ü" (2 bytes) that the 127-byte cut splits.
	const std::string umlaut = prefix + Repeat("a", 117) + Repeat("ü", 10);
	// 125 bytes, then "音" (3 bytes): two of them stay.
	const std::string kanji = prefix + Repeat("a", 116) + Repeat("音", 10);
	// 124 bytes, then "🔊" (4 bytes): three of them stay.
	const std::string emoji = prefix + Repeat("a", 115) + Repeat("🔊", 5);

	{
		const auto listed = List({ { "Built-in Audio" }, { umlaut }, { kanji }, { kanji }, { emoji } });
		ExpectListedAndFound(listed, "long names");
		const auto* first = At(listed, 1);
		Expect(first && first->name == umlaut.substr(0, 126), "the cut ü is dropped from the name");
		Expect(first && first->id == umlaut.substr(0, 126), "the cut ü is dropped from the id");
		const auto* kanjiOne = At(listed, 2);
		const auto* kanjiTwo = At(listed, 3);
		Expect(kanjiOne && kanjiOne->id == kanji.substr(0, 125), "the cut 音 is dropped from the id");
		Expect(kanjiTwo && kanjiTwo->id == kanji.substr(0, 125) + " (2)", "a repeated cut name is numbered");
		const auto* speaker = At(listed, 4);
		Expect(speaker && speaker->id == emoji.substr(0, 124), "the cut 🔊 is dropped from the id");
		// The default's name ends without a terminator in its buffer.
		const auto* builtin = At(listed, 0);
		Expect(builtin && builtin->name == "default: Built-in Audio", "the default's name");
	}
	{
		// The default (index 0) fills its whole buffer: "default: " and 119
		// bytes of a name that has a two-byte character at the cut.
		const std::string name = prefix + Repeat("b", 109) + Repeat("ö", 8);
		const auto listed      = List({ { name }, { "Speakers" } });
		ExpectListedAndFound(listed, "a long default");
		const auto* builtin = At(listed, 0);
		Expect(builtin && builtin->name == "default: " + name.substr(0, 118), "the default's long name is cut whole");
	}
	{
		// Short names keep every byte, whatever their script.
		const auto listed = List({ { "Default" }, { "Lautsprecher (Büro)" }, { "スピーカー" }, { "USB Audio" } });
		ExpectListedAndFound(listed, "short names");
		const auto* office   = At(listed, 1);
		const auto* japanese = At(listed, 2);
		const auto* usb      = At(listed, 3);
		Expect(office && office->id == "Lautsprecher (Büro)" && office->name == office->id, "a short umlaut name");
		Expect(japanese && japanese->id == "スピーカー", "a short Japanese name");
		Expect(usb && usb->id == "USB Audio", "an ASCII name");
	}
	{
		// A name that is no UTF-8 at all still gives an id that finds it.
		const auto listed = List({ { "Default" }, { "Bad\xff\xfeName" }, { "Half \xe6\x97 char" } });
		ExpectListedAndFound(listed, "broken bytes");
		const auto* bad = At(listed, 1);
		Expect(bad && bad->id == "Bad\xef\xbf\xbd\xef\xbf\xbdName", "each broken byte is a replacement character");
		const auto* half = At(listed, 2);
		Expect(half && half->id == "Half \xef\xbf\xbd char", "a broken character inside is one replacement character");
	}
	{
		// A GUID is the id, the name only shown (Windows endpoint ids).
		const std::string guid = "{0.0.0.00000000}.{6f1c2c1a-6d8e-4bd8-9b6e-2f0e0a0c3f11}";
		const auto listed      = List({ { "Default" }, { umlaut, guid } });
		ExpectListedAndFound(listed, "a GUID");
		const auto* endpoint = At(listed, 1);
		Expect(endpoint && endpoint->id == guid, "the GUID is the id");
		Expect(endpoint && endpoint->name == umlaut.substr(0, 126), "the name next to a GUID is cut whole");
	}

	if (failures)
	{
		std::printf("%d failed\n", failures);
		return 1;
	}
	std::printf("audio device list: ok\n");
	return 0;
}
