// The echo canceller's reference with "Echo-Unterdrückung für den ganzen
// Systemton" (../src/system_echo.h, ../src/loopback_timeline.h) on a made-up
// output device: which sound it is, and that a block comes every 10 ms with
// each sound where it was played. No libwebrtc, no sound card.
//
// desktop/core/tests/voice.rs builds and runs this with the host's C++
// compiler. By hand, in desktop/native:
//   c++ -std=c++20 -O2 -I src -o echo_test tests/system_echo_test.cc && ./echo_test
#include "system_echo.h"

#include <cmath>
#include <cstdio>
#include <string>
#include <vector>

using gelabber::LoopbackTimeline;
using gelabber::SoundCapture;
using gelabber::SoundPacket;
using gelabber::SystemEcho;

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

	struct Device
	{
		std::vector<std::string> opened;
		// The endpoint that is the system's default.
		std::string standard{ "speakers" };
		int open{ 0 };
		SoundCapture::Events events;

		struct Capture : SoundCapture
		{
			explicit Capture(Device& device) : device(device)
			{
				++device.open;
			}
			~Capture() override
			{
				--device.open;
			}
			Device& device;
		};

		SystemEcho::System System()
		{
			return { [this](const std::string& output, SoundCapture::Events to) {
				        opened.push_back(output);
				        events = std::move(to);
				        return std::make_unique<Capture>(*this);
			        },
				     [this] { return standard; } };
		}
	};

	void TheReferenceIsTheSystemOnlyWhereItHasAUse()
	{
		Device device;
		SystemEcho echo(device.System(), [](const float* const*, int) {});
		echo.SetOutput("speakers");
		echo.SetEchoCancellation(true);
		echo.SetCapturing(true);
		Expect(device.opened.empty() && !echo.ReplacesPlayout(), "off: the system's sound is not read");
		Expect(echo.State() == std::string("playout"), "off: the playout");

		echo.SetWanted(true);
		Expect(device.opened == std::vector<std::string>{ "speakers" }, "read from the call's output");
		Expect(!echo.ReplacesPlayout(), "the playout stays until the system's sound is there");
		device.events.running(true);
		Expect(echo.ReplacesPlayout() && echo.State() == std::string("system"), "then it is replaced");

		echo.SetOutput("headset");
		Expect(device.opened.size() == 2 && device.opened.back() == "headset", "it follows the output");
		Expect(device.open == 1 && !echo.ReplacesPlayout(), "and the old one ends");
		device.events.running(true);

		echo.SetEchoCancellation(false);
		Expect(device.open == 0 && !echo.ReplacesPlayout(), "nothing is read without echo cancellation");
		echo.SetEchoCancellation(true);
		echo.SetCapturing(false);
		Expect(device.open == 0, "nor without a microphone");
		echo.SetCapturing(true);
		device.events.running(true);
		echo.SetWanted(false);
		Expect(device.open == 0 && echo.State() == std::string("playout"), "nor with the switch off");
	}

	// The call plays on the system's default ("") and the person picks another
	// one meanwhile.
	void TheReferenceIsWhereThePlayoutIs()
	{
		using Outputs = std::vector<std::string>;
		Device device;
		SystemEcho echo(device.System(), [](const float* const*, int) {});
		echo.SetEchoCancellation(true);
		echo.SetCapturing(true);
		echo.SetWanted(true);
		Expect(device.opened == Outputs{ "" }, "nothing plays: whatever is the default");

		echo.SetPlaying(true);
		Expect(device.opened.back() == "speakers", "the call plays: its own endpoint");
		device.events.running(true);
		device.standard = "headset";
		echo.SetEchoCancellation(false);
		echo.SetEchoCancellation(true);
		Expect(device.opened.back() == "speakers", "it stays there with the playout");

		echo.SetPlaying(false);
		Expect(device.opened.back().empty(), "the playout ended: the default again");
		device.events.running(true);
		echo.SetPlaying(true);
		Expect(device.opened.back() == "headset", "the next playout is on the new default");
		Expect(device.open == 1 && !echo.ReplacesPlayout(), "and the old sound is not taken for it");

		const auto times = device.opened.size();
		echo.SetOutput("monitor");
		Expect(device.opened.back() == "monitor", "a chosen output");
		device.standard = "speakers";
		echo.SetPlaying(false);
		echo.SetPlaying(true);
		Expect(device.opened.size() == times + 1, "does not move with the default");
		echo.SetOutput("");
		Expect(device.opened.back() == "speakers", "back to the default, where the playout went");
	}

	void ThePlayoutIsBackWhenTheSystemCannotBeRead()
	{
		Device device;
		SystemEcho echo(device.System(), [](const float* const*, int) {});
		echo.SetEchoCancellation(true);
		echo.SetCapturing(true);
		echo.SetWanted(true);
		device.events.running(true);
		device.events.running(false);
		Expect(!echo.ReplacesPlayout(), "the playout is the reference again");
		Expect(echo.State() == std::string("unavailable"), "and the state says so");
		device.events.running(true);
		Expect(echo.State() == std::string("system"), "until the device is back");

		SystemEcho without({}, [](const float* const*, int) {});
		without.SetEchoCancellation(true);
		without.SetCapturing(true);
		without.SetWanted(true);
		Expect(!without.ReplacesPlayout() && without.State() == std::string("unavailable"), "a system without it");
	}

	// What the echo canceller got, one side.
	struct Heard
	{
		std::vector<float> samples;
		size_t blocks{ 0 };

		auto Take()
		{
			return [this](const float* const* channels, int rate) {
				samples.insert(samples.end(), channels[0], channels[0] + rate / 100);
				++blocks;
			};
		}

		// Where the first sound after `from` is, in samples.
		size_t Sound(size_t from) const
		{
			while (from < samples.size() && samples[from] == 0.0f)
				++from;
			return from;
		}
	};

	constexpr int kRate       = 48000;
	constexpr size_t kPeriod  = 480;
	constexpr double kStep    = 0.010;
	const std::vector<float> kLoud(2 * kPeriod, 0.5f);

	SoundPacket Packet(double start, double now)
	{
		return { kLoud.data(), kPeriod, 2, kRate, start, now };
	}

	// Sound, a second without a packet, sound: as many blocks as time, and
	// the second sound where it was played.
	void APauseTakesItsTime()
	{
		LoopbackTimeline timeline;
		Heard heard;
		double now = 100.0;
		for (int i = 0; i < 100; ++i, now += kStep)
		{
			timeline.Add(Packet(now - kStep, now), heard.Take());
			timeline.Tick(now, heard.Take());
		}
		for (int i = 0; i < 100; ++i, now += kStep)
			timeline.Tick(now, heard.Take());
		for (int i = 0; i < 100; ++i, now += kStep)
		{
			timeline.Add(Packet(now - kStep, now), heard.Take());
			timeline.Tick(now, heard.Take());
		}
		Expect(heard.blocks >= 299 && heard.blocks <= 300, "3 s are 300 blocks, not " + std::to_string(heard.blocks));
		size_t pause = 0;
		for (float sample : heard.samples)
			pause += sample == 0.0f;
		Expect(std::abs(static_cast<int>(pause) - kRate) <= 48, "the pause lasts its second, not " + std::to_string(pause));
		const size_t again = heard.Sound(kRate + 1000);
		Expect(std::abs(static_cast<int>(again) - 2 * kRate) <= 48, "the sound is back after 2 s, not at " + std::to_string(again));
	}

	// Packets that come late and in twos, and a device clock 100 ppm fast for
	// ten minutes: no sample is added or lost.
	void AnUnevenDeviceLosesNothing()
	{
		LoopbackTimeline timeline;
		Heard heard;
		constexpr int kPackets = 60000;
		const double real      = kStep / 1.0001;
		for (int i = 0; i < kPackets; i += 2)
		{
			const double now = 50.0 + (i + 2) * real + 0.004;
			timeline.Tick(now, heard.Take());
			timeline.Add(Packet(50.0 + i * real, now), heard.Take());
			timeline.Add(Packet(50.0 + (i + 1) * real, now), heard.Take());
			timeline.Tick(now, heard.Take());
		}
		size_t silent = 0;
		for (float sample : heard.samples)
			silent += sample == 0.0f;
		Expect(silent == 0, "no silence in between, but " + std::to_string(silent) + " samples");
		// The first tick starts the time at its own `now`.
		const auto lost = static_cast<int>(kPackets) - static_cast<int>(heard.blocks);
		Expect(lost >= 0 && lost <= 3, "every block, but " + std::to_string(lost));
	}

	void SurroundSoundReachesBothSides()
	{
		LoopbackTimeline timeline;
		std::vector<float> packet(6 * kPeriod, 0.0f);
		for (size_t i = 0; i < kPeriod; ++i)
		{
			packet[6 * i + 2] = 0.5f; // centre
			packet[6 * i + 5] = 0.2f; // behind on the right
		}
		std::vector<float> sides;
		timeline.Add({ packet.data(), kPeriod, 6, kRate, 9.99, 10.0 }, [&](const float* const* channels, int) {
			sides = { channels[0][100], channels[1][100] };
		});
		Expect(sides.size() == 2 && std::abs(sides[0] - 0.354f) < 0.001f && std::abs(sides[1] - 0.495f) < 0.001f,
		       "the centre on both sides, the back on its own");
	}
} // namespace

int main()
{
	TheReferenceIsTheSystemOnlyWhereItHasAUse();
	TheReferenceIsWhereThePlayoutIs();
	ThePlayoutIsBackWhenTheSystemCannotBeRead();
	APauseTakesItsTime();
	AnUnevenDeviceLosesNothing();
	SurroundSoundReachesBothSides();
	if (failures > 0)
	{
		std::printf("%d check(s) failed\n", failures);
		return 1;
	}
	std::printf("system echo: all checks passed\n");
	return 0;
}
