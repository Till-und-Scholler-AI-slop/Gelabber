// How far a stream is turned down on top of its volume (GEL-215), kept free
// of libwebrtc so that it also runs in a plain test
// (../tests/voice_fade_test.cc). A volume above 1 plays through a gain that
// all streams share (PlayoutLimiter); this one is the stream's alone.
#ifndef GELABBER_VOICE_FADE_H
#define GELABBER_VOICE_FADE_H

#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace gelabber
{
	class VoiceFade
	{
	public:
		// Any thread; 0 (silent) to 1 (as it is).
		void Set(double gain)
		{
			target.store(static_cast<float>(gain));
		}

		// The render thread: nothing of the stream is heard right now, so it is
		// at its gain at once.
		void Settle()
		{
			now = target.load();
		}

		// The render thread: whether the samples stay as they are.
		bool Full() const
		{
			return now == 1.0f && target.load() == 1.0f;
		}

		// The render thread: `frames` frames of interleaved `samples`, the last
		// one at the new gain.
		void Apply(int16_t* samples, size_t channels, size_t frames)
		{
			const float goal = target.load();
			const float step = (goal - now) / static_cast<float>(frames);
			for (size_t i = 0; i < frames; ++i)
			{
				const float gain = now + step * static_cast<float>(i + 1);
				for (size_t c = 0; c < channels; ++c)
				{
					int16_t& sample = samples[i * channels + c];
					sample          = static_cast<int16_t>(std::lround(sample * gain));
				}
			}
			now = goal;
		}

	private:
		std::atomic<float> target{ 1.0f };
		// Render thread only.
		float now{ 1.0f };
	};
} // namespace gelabber

#endif
