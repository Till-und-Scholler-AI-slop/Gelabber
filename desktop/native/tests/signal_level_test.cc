// The capture's level in dB (../src/signal_level.h), which the app holds
// against -80 dBFS to tell a microphone that sends no sound (GEL-169): a
// sine reads its RMS, a faint signal stays above the floor, zeros and a
// constant offset read as silence. What a real microphone delivers in a
// quiet room is not measured here. No libwebrtc, no sound card.
//
// desktop/core/tests/voice.rs builds and runs this with the host's C++
// compiler. By hand, in desktop/native:
//   c++ -std=c++20 -O2 -I src -o level_test tests/signal_level_test.cc && ./level_test
#include "signal_level.h"

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

namespace
{
	constexpr double kFull = 32768.0;
	constexpr double kPi   = 3.14159265358979323846;
	// 80 ms at 48 kHz, the meters' window.
	constexpr int kWindow = 3840;

	int failures = 0;

	void Expect(bool holds, const std::string& what)
	{
		if (holds)
			return;
		std::printf("FAILED: %s\n", what.c_str());
		++failures;
	}

	float Level(const std::vector<float>& samples)
	{
		double sum = 0, squares = 0;
		for (const float sample : samples)
		{
			sum += sample;
			squares += static_cast<double>(sample) * sample;
		}
		return gelabber::SignalDb(sum, squares, samples.size(), kFull);
	}

	// A 1 kHz sine with this peak (share of full scale) on this offset.
	std::vector<float> Sine(double peak, double offset = 0.0)
	{
		std::vector<float> samples(kWindow);
		for (int i = 0; i < kWindow; ++i)
			samples[static_cast<size_t>(i)] =
			  static_cast<float>((offset + peak * std::sin(2.0 * kPi * 1000.0 * i / 48000.0)) * kFull);
		return samples;
	}
} // namespace

int main()
{
	// A full-scale sine has an RMS of -3.01 dBFS.
	Expect(std::fabs(Level(Sine(1.0)) + 3.01f) < 0.05f, "a full-scale sine reads -3 dBFS");
	// A faint signal, far below the 0..100 meter's first step (-57 dBFS).
	const float faint = Level(Sine(0.0005));
	Expect(std::fabs(faint + 69.03f) < 0.05f, "a sine at -66 dBFS peak reads -69 dBFS");
	Expect(faint > -80.0f, "a signal at -69 dBFS stays above the floor of -80 dBFS");
	// What a device that is switched off delivers.
	Expect(Level(std::vector<float>(kWindow, 0.0f)) == gelabber::kSignalSilenceDb, "zeros read as silence");
	Expect(Level(std::vector<float>(kWindow, 655.0f)) < -80.0f, "a constant offset is no signal");
	// One bit of a 16-bit converter flipping: below the floor.
	std::vector<float> bit(kWindow);
	for (int i = 0; i < kWindow; ++i)
		bit[static_cast<size_t>(i)] = i % 2 ? 1.0f : 0.0f;
	Expect(Level(bit) < -80.0f, "a converter's last bit is below the floor");
	// The offset does not hide a signal on top of it.
	Expect(std::fabs(Level(Sine(0.01, 0.02)) - Level(Sine(0.01))) < 0.05f, "a signal on an offset reads as itself");
	Expect(gelabber::SignalDb(0, 0, 0, kFull) == gelabber::kSignalSilenceDb, "no samples read as silence");

	if (failures == 0)
		std::printf("signal level: ok\n");
	return failures == 0 ? 0 : 1;
}
