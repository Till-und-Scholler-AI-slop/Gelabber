// A stream turned down on its own (../src/voice_fade.h) on generated blocks:
// at full gain it is left alone, and a new gain is reached without a jump.
// No libwebrtc, no sound card.
//
// desktop/core/tests/voice.rs builds and runs this with the host's C++
// compiler. By hand, in desktop/native:
//   c++ -std=c++20 -O2 -I src -o fade_test tests/voice_fade_test.cc && ./fade_test
#include "voice_fade.h"

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <vector>

using gelabber::VoiceFade;

namespace
{
	constexpr size_t kBlock = 480;

	int failures = 0;

	void Expect(bool holds, const std::string& what)
	{
		if (holds)
			return;
		std::printf("FAILED: %s\n", what.c_str());
		++failures;
	}

	// 10 ms of interleaved stereo, `left` and `right` throughout.
	std::vector<int16_t> Play(VoiceFade& fade, int16_t left, int16_t right)
	{
		std::vector<int16_t> block(kBlock * 2);
		for (size_t i = 0; i < kBlock; ++i)
		{
			block[2 * i]     = left;
			block[2 * i + 1] = right;
		}
		fade.Apply(block.data(), 2, kBlock);
		return block;
	}

	void AStreamIsLeftAloneAtFullGain()
	{
		VoiceFade fade;
		Expect(fade.Full(), "a stream starts at full gain");
		fade.Set(0.5);
		Expect(!fade.Full(), "a stream turned down is not at full gain");
		Play(fade, 1000, 1000);
		fade.Set(1.0);
		Expect(!fade.Full(), "nor on its way back");
		const auto back = Play(fade, 1000, 1000);
		Expect(back.back() == 1000, "it comes back to its own level");
		Expect(fade.Full(), "and is left alone again");
	}

	void AStreamStartsAtItsGain()
	{
		VoiceFade fade;
		fade.Set(0.25);
		fade.Settle();
		const auto played = Play(fade, 32767, -20000);
		Expect(played[0] == 8192 && played[1] == -5000, "both sides start at the gain");
		Expect(played[2 * kBlock - 2] == 8192 && played.back() == -5000, "and keep it");
	}

	void ANewGainIsARamp()
	{
		VoiceFade fade;
		fade.Set(0.25);
		const auto down = Play(fade, 20000, 20000);
		int steepest    = 20000 - down[0];
		for (size_t i = 2; i < down.size(); ++i)
			steepest = std::max(steepest, std::abs(down[i] - down[i - 2]));
		// 15000 over 480 frames.
		Expect(steepest <= 33, "no jump, but a step of " + std::to_string(steepest));
		Expect(down.back() == 5000, "at the new gain after one block");
	}
} // namespace

int main()
{
	AStreamIsLeftAloneAtFullGain();
	AStreamStartsAtItsGain();
	ANewGainIsARamp();
	if (failures > 0)
	{
		std::printf("%d check(s) failed\n", failures);
		return 1;
	}
	std::printf("voice fade: all checks passed\n");
	return 0;
}
