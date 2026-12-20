// libwebrtc's mixer with a place between left and right for each voice
// ("Räumlicher Klang", GEL-194) and a fade for each stream (GEL-215). It
// plays the sources handed to it, each behind a pan and a fade of its own. Here and not after the mix: the mix is what the
// echo canceller takes as its reference, so it knows the voices as the
// speakers play them.
#ifndef GELABBER_VOICE_MIXER_H
#define GELABBER_VOICE_MIXER_H

#include "voice_fade.h"
#include "voice_pan.h"

#include <api/audio/audio_frame.h>
#include <api/audio/audio_mixer.h>
#include <api/scoped_refptr.h>
#include <modules/audio_mixer/audio_mixer_impl.h>

#include <cstddef>
#include <cstdint>
#include <map>
#include <memory>
#include <mutex>

namespace gelabber
{
	class VoiceMixer : public webrtc::AudioMixer
	{
	public:
		// The place (-1 left, 1 right) of the received stream `ssrc`, also of
		// one that starts later; 0 is the centre, where every stream is at
		// first. A sound of the app's own has no SSRC (0) and stays there.
		void SetPan(uint32_t ssrc, double pan)
		{
			if (ssrc == 0)
				return;
			std::lock_guard lock(mutex);
			if (pan == 0.0)
				pans.erase(ssrc);
			else
				pans[ssrc] = pan;
			for (auto& [source, voice] : voices)
				if (static_cast<uint32_t>(source->Ssrc()) == ssrc)
					voice->pan.Set(pan);
		}

		// How far the received stream `ssrc` is turned down, 0 to 1, also one
		// that starts later; 1 is as it is, where every stream is at first.
		void SetFade(uint32_t ssrc, double gain)
		{
			if (ssrc == 0)
				return;
			std::lock_guard lock(mutex);
			if (gain == 1.0)
				fades.erase(ssrc);
			else
				fades[ssrc] = gain;
			for (auto& [source, voice] : voices)
				if (static_cast<uint32_t>(source->Ssrc()) == ssrc)
					voice->fade.Set(gain);
		}

		bool AddSource(Source* source) override
		{
			std::lock_guard lock(mutex);
			const auto [added, isNew] = voices.try_emplace(source, std::make_unique<Voice>(source, *this));
			if (!isNew)
				return false;
			Voice& voice = *added->second;
			if (const auto known = pans.find(static_cast<uint32_t>(source->Ssrc())); known != pans.end())
				voice.pan.Set(known->second);
			voice.pan.Settle();
			if (const auto known = fades.find(static_cast<uint32_t>(source->Ssrc())); known != fades.end())
				voice.fade.Set(known->second);
			voice.fade.Settle();
			return mixer->AddSource(&voice);
		}

		void RemoveSource(Source* source) override
		{
			std::lock_guard lock(mutex);
			const auto found = voices.find(source);
			if (found == voices.end())
				return;
			// Not mixed any more once this returns.
			mixer->RemoveSource(found->second.get());
			voices.erase(found);
		}

		void Mix(size_t channels, webrtc::AudioFrame* mixed) override
		{
			mixChannels = channels;
			mixer->Mix(channels, mixed);
		}

	private:
		// A source as the mixer inside sees it.
		struct Voice : public Source
		{
			Voice(Source* source, const VoiceMixer& owner) : source(source), owner(owner)
			{
			}

			AudioFrameInfo GetAudioFrameWithInfo(int rate, webrtc::AudioFrame* frame) override
			{
				const auto info = source->GetAudioFrameWithInfo(rate, frame);
				const size_t channels = frame->num_channels();
				if (info != AudioFrameInfo::kNormal || frame->muted())
					fade.Settle();
				else if (!fade.Full())
					fade.Apply(frame->mutable_data(), channels, frame->samples_per_channel());
				if (info != AudioFrameInfo::kNormal || frame->muted())
					pan.Settle();
				// One speaker has no sides, and the mixer spreads no two
				// channels over more.
				else if (owner.mixChannels == 2 && (channels == 1 || channels == 2) && !pan.Centred())
				{
					const size_t frames = frame->samples_per_channel();
					pan.Apply(frame->mutable_data(), channels, frames, static_cast<uint32_t>(frame->sample_rate_hz()));
					frame->num_channels_ = 2;
				}
				return info;
			}

			int Ssrc() const override
			{
				return source->Ssrc();
			}

			int PreferredSampleRate() const override
			{
				return source->PreferredSampleRate();
			}

			Source* const source;
			const VoiceMixer& owner;
			VoicePan pan;
			VoiceFade fade;
		};

		const webrtc::scoped_refptr<webrtc::AudioMixer> mixer{ webrtc::AudioMixerImpl::Create() };
		// Render thread only: the output's channels.
		size_t mixChannels{ 0 };
		// Never held while mixing.
		std::mutex mutex;
		std::map<Source*, std::unique_ptr<Voice>> voices;
		std::map<uint32_t, double> pans;
		std::map<uint32_t, double> fades;
	};
} // namespace gelabber

#endif
