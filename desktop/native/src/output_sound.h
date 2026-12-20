// A sound of the app's own in the call's output: one more source of the
// engine's audio mixer, beside the received voices. The mix is what the
// echo canceller takes as its reference before it goes to the device
// (AudioTransportImpl::NeedMorePlayData), so the sound is cancelled from the
// microphone like a voice. Added any later (audio_pipeline.h's playout step),
// it would be heard but come back as echo.
#ifndef GELABBER_OUTPUT_SOUND_H
#define GELABBER_OUTPUT_SOUND_H

#include "playout_limiter.h"

#include <api/audio/audio_frame.h>
#include <api/audio/audio_mixer.h>
#include <audio/remix_resample.h>
#include <common_audio/resampler/include/push_resampler.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <vector>

namespace gelabber
{
	class OutputSound : public webrtc::AudioMixer::Source
	{
	public:
		// Mono, -1..1; `rate` has whole blocks of 10 ms. `playout` applies the
		// master gain of volumes above 100 % after the mix: the sound goes
		// into the mix that much quieter and leaves at its own level.
		OutputSound(const float* data, size_t count, int rate, const PlayoutLimiter& playout)
		  : samples(data, data + count), rate(rate), playout(playout)
		{
		}

		// Samples the output has taken, counting on in silence past the end.
		uint64_t Position() const
		{
			return position.load();
		}

		AudioFrameInfo GetAudioFrameWithInfo(int mixRate, webrtc::AudioFrame* frame) override
		{
			const size_t from = position.load();
			const size_t size = static_cast<size_t>(rate) / 100;
			position.store(from + size);
			frame->SetSampleRateAndChannelSize(mixRate);
			frame->num_channels_ = 1;
			if (from >= samples.size())
			{
				frame->Mute();
				return AudioFrameInfo::kMuted;
			}
			block.SetSampleRateAndChannelSize(rate);
			block.num_channels_ = 1;
			int16_t* out        = block.mutable_data();
			const float scale   = 32768.0f / playout.Gain();
			for (size_t i = 0; i < size; ++i)
			{
				const float value = from + i < samples.size() ? samples[from + i] * scale : 0.0f;
				out[i]            = static_cast<int16_t>(std::clamp(std::lround(value), -32768L, 32767L));
			}
			webrtc::voe::RemixAndResample(block, &resampler, frame);
			return AudioFrameInfo::kNormal;
		}

		// Tells participants apart; the mixer itself does not ask for it.
		int Ssrc() const override
		{
			return 0;
		}

		// The voices' rate (Opus): the mix stays at it whatever the sound's own.
		int PreferredSampleRate() const override
		{
			return 48000;
		}

	private:
		const std::vector<float> samples;
		const int rate;
		const PlayoutLimiter& playout;
		std::atomic<uint64_t> position{ 0 };
		// Render thread only.
		webrtc::AudioFrame block;
		webrtc::PushResampler<int16_t> resampler;
	};
} // namespace gelabber

#endif
