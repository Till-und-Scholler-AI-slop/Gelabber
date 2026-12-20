// A voice's place between left and right (GEL-194), kept free of libwebrtc
// so that it also runs in a plain test (../tests/voice_pan_test.cc).
#ifndef GELABBER_VOICE_PAN_H
#define GELABBER_VOICE_PAN_H

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace gelabber
{
	struct PanGains
	{
		float left{ 1.0f };
		float right{ 1.0f };

		// What each side plays of a voice at `pan` (-1 left, 1 right): equal
		// power, with the nearer side at 1, so that no place is louder than the
		// centre and no sample can clip. The web client's `panGains`
		// (web/src/voice/playbackBoost.ts).
		static PanGains At(double pan)
		{
			const double angle  = (std::clamp(pan, -1.0, 1.0) + 1.0) * 0.78539816339744830962;
			const double left   = std::cos(angle);
			const double right  = std::sin(angle);
			const double nearer = std::max(left, right);
			return { static_cast<float>(left / nearer), static_cast<float>(right / nearer) };
		}
	};

	class VoicePan
	{
	public:
		// A voice glides to a new place in this time.
		static constexpr double kGlideSeconds = 0.2;

		// Any thread.
		void Set(double pan)
		{
			target.store(static_cast<float>(pan));
		}

		// The render thread: nothing of the voice is heard right now, so it is
		// at its place at once.
		void Settle()
		{
			at        = target.load();
			now       = PanGains::At(at);
			remaining = 0;
		}

		// The render thread: whether the voice is in the centre and stays
		// there, which leaves its samples as they are.
		bool Centred() const
		{
			return remaining == 0 && at == 0.0f && target.load() == 0.0f;
		}

		// The render thread: `frames` frames of `samples`, of one or two
		// interleaved channels, become two channels in place.
		void Apply(int16_t* samples, size_t channels, size_t frames, uint32_t rate)
		{
			if (const float wanted = target.load(); wanted != at)
			{
				const PanGains goal = PanGains::At(wanted);
				at                  = wanted;
				remaining           = std::max<size_t>(1, std::lround(rate * kGlideSeconds));
				step                = { (goal.left - now.left) / static_cast<float>(remaining),
					                      (goal.right - now.right) / static_cast<float>(remaining) };
			}
			const size_t glide = std::min(remaining, frames);
			// From the last frame on: one channel grows into two.
			for (size_t i = frames; i-- > 0;)
			{
				const auto steps    = static_cast<float>(std::min(i + 1, glide));
				const int16_t first = samples[i * channels];
				const int16_t other = samples[i * channels + channels - 1];
				samples[2 * i]      = Scaled(first, now.left + step.left * steps);
				samples[2 * i + 1]  = Scaled(other, now.right + step.right * steps);
			}
			now.left += step.left * static_cast<float>(glide);
			now.right += step.right * static_cast<float>(glide);
			remaining -= glide;
			if (remaining == 0)
			{
				now  = PanGains::At(at);
				step = { 0.0f, 0.0f };
			}
		}

	private:
		static int16_t Scaled(int16_t sample, float gain)
		{
			return static_cast<int16_t>(std::clamp(std::lround(sample * gain), -32768L, 32767L));
		}

		std::atomic<float> target{ 0.0f };

		// Render thread only: the place glided to, the gains now, and the
		// glide's remaining frames and change per frame.
		float at{ 0.0f };
		PanGains now;
		size_t remaining{ 0 };
		PanGains step{ 0.0f, 0.0f };
	};
} // namespace gelabber

#endif
