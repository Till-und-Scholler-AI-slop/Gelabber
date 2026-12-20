// A voice's place between left and right (../src/voice_pan.h) on generated
// blocks: the centre is left alone, a place is at its level on both sides and
// clips nothing, and a new place is reached without a jump. No libwebrtc, no
// sound card.
//
// desktop/core/tests/voice.rs builds and runs this with the host's C++
// compiler. By hand, in desktop/native:
//   c++ -std=c++20 -O2 -I src -o pan_test tests/voice_pan_test.cc && ./pan_test
#include "voice_pan.h"

#include <cmath>
#include <cstdio>
#include <string>
#include <vector>

using gelabber::PanGains;
using gelabber::VoicePan;

namespace
{
	constexpr uint32_t kRate = 48000;
	constexpr size_t kBlock  = kRate / 100;
	// 200 ms.
	constexpr size_t kGlideBlocks = 20;

	int failures = 0;

	void Expect(bool holds, const std::string& what)
	{
		if (holds)
			return;
		std::printf("FAILED: %s\n", what.c_str());
		++failures;
	}

	void ExpectNear(double value, double wanted, double within, const std::string& what)
	{
		Expect(std::fabs(value - wanted) <= within,
		       what + ": " + std::to_string(value) + " instead of " + std::to_string(wanted));
	}

	// `blocks` blocks of 10 ms of a constant, one after the other, as `pan`
	// plays them: interleaved stereo.
	std::vector<int16_t> Play(VoicePan& pan, size_t blocks, size_t channels, int16_t value)
	{
		std::vector<int16_t> played;
		for (size_t i = 0; i < blocks; ++i)
		{
			std::vector<int16_t> block(kBlock * 2, value);
			pan.Apply(block.data(), channels, kBlock, kRate);
			played.insert(played.end(), block.begin(), block.end());
		}
		return played;
	}

	void GainsMirrorAndNeverBoost()
	{
		ExpectNear(PanGains::At(0.0).left, 1.0, 1e-6, "the centre's left");
		ExpectNear(PanGains::At(0.0).right, 1.0, 1e-6, "the centre's right");
		for (const double at : { 0.1, 0.3, 0.6, 1.0 })
		{
			const auto right = PanGains::At(at);
			const auto left  = PanGains::At(-at);
			ExpectNear(right.right, 1.0, 1e-6, "the nearer side");
			ExpectNear(left.left, right.right, 1e-6, "the sides mirror");
			ExpectNear(left.right, right.left, 1e-6, "the sides mirror");
		}
		// The web client's number (playbackBoost.test.ts).
		ExpectNear(PanGains::At(0.6).left, 0.325, 0.001, "the far side at 0.6");
	}

	void TheCentreIsLeftAlone()
	{
		VoicePan pan;
		Expect(pan.Centred(), "a voice starts in the centre");
		pan.Set(0.3);
		Expect(!pan.Centred(), "a voice with a place is not in the centre");
		Play(pan, kGlideBlocks, 1, 1000);
		pan.Set(0.0);
		Expect(!pan.Centred(), "nor while it still glides back");
		Play(pan, kGlideBlocks, 1, 1000);
		Expect(pan.Centred(), "but once it is there");
	}

	void AVoiceStartsAtItsPlace()
	{
		VoicePan pan;
		pan.Set(-0.6);
		pan.Settle();
		const auto played = Play(pan, 1, 1, 32767);
		Expect(played[0] == 32767, "full scale stays full scale on the nearer side");
		ExpectNear(played[1] / 32767.0, 0.325, 0.001, "and the far side has its share");
		Expect(played[2 * kBlock - 2] == 32767 && played[2 * kBlock - 1] == played[1], "for the whole block");
	}

	void StereoKeepsItsSides()
	{
		VoicePan pan;
		pan.Set(0.6);
		pan.Settle();
		std::vector<int16_t> block(kBlock * 2);
		for (size_t i = 0; i < kBlock; ++i)
		{
			block[2 * i]     = 10000;
			block[2 * i + 1] = -4000;
		}
		pan.Apply(block.data(), 2, kBlock, kRate);
		ExpectNear(block[0], 3249, 2, "left is turned down");
		Expect(block[1] == -4000 && block[2 * kBlock - 1] == -4000, "right stays as it is");
	}

	void ANewPlaceIsAGlide()
	{
		VoicePan pan;
		pan.Set(-0.6);
		pan.Settle();
		Play(pan, 1, 1, 20000);
		pan.Set(0.6);
		const auto played = Play(pan, kGlideBlocks + 1, 1, 20000);
		// 0.675 of the voice over 9600 frames: less than 2 of 20000 a frame.
		int steepest = 0;
		int before[2] = { 20000, 6498 };
		for (size_t i = 0; i < played.size(); ++i)
		{
			steepest = std::max(steepest, std::abs(played[i] - before[i % 2]));
			before[i % 2] = played[i];
		}
		Expect(steepest <= 3, "no jump, but a step of " + std::to_string(steepest));
		const size_t half = kGlideBlocks * kBlock;
		Expect(std::abs(played[half] - played[half + 1]) < 40, "both sides alike halfway");
		ExpectNear(played[played.size() - 2], 6498, 2, "left at the end");
		Expect(played.back() == 20000, "right at the end");
	}

	void AnotherPlaceOnTheWay()
	{
		VoicePan pan;
		pan.Set(0.6);
		const auto there = Play(pan, kGlideBlocks / 2, 1, 20000);
		pan.Set(-0.6);
		const auto back = Play(pan, kGlideBlocks, 1, 20000);
		Expect(std::abs(back[0] - there[there.size() - 2]) <= 3, "it turns round from where it is");
		Expect(back[back.size() - 2] == 20000, "and arrives");
	}
} // namespace

int main()
{
	GainsMirrorAndNeverBoost();
	TheCentreIsLeftAlone();
	AVoiceStartsAtItsPlace();
	StereoKeepsItsSides();
	ANewPlaceIsAGlide();
	AnotherPlaceOnTheWay();
	if (failures > 0)
	{
		std::printf("%d check(s) failed\n", failures);
		return 1;
	}
	std::printf("voice pan: all checks passed\n");
	return 0;
}
