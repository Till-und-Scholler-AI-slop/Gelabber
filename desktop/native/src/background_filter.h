// The camera's background effects (GEL-184): the slot that runs such an
// effect on the camera's pictures before anything else sees them. The effect
// itself is Rust (desktop/background, through gm_set_background_filter);
// this is kept free of libwebrtc so that it also runs in a plain test
// (../tests/background_filter_test.cc).
//
// - Without an effect pictures pass on the caller's thread, unchanged.
// - With one, a thread of its own builds the effect and runs it on the
//   newest picture; those that arrive meanwhile are dropped. Nothing is
//   delivered before the first finished picture, and no picture is ever
//   delivered as it came.
// - It stops for good, and with it the pictures, when the effect cannot be
//   built or fails on a picture ("failed"), and when a picture takes more
//   than kMaxPictureMs on average over kWindowMs ("slow").
#ifndef GELABBER_BACKGROUND_FILTER_H
#define GELABBER_BACKGROUND_FILTER_H

#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include <utility>

namespace gelabber
{
	// gm_background_filter's functions (gelabber_media.h).
	struct BackgroundFilterApi
	{
		void* (*create)(const char* effect, char* error, size_t errorSize);
		int (*process)(
		  void* filter,
		  int width,
		  int height,
		  const uint8_t* const in[3],
		  const int inStride[3],
		  uint8_t* const out[3],
		  const int outStride[3]);
		void (*destroy)(void* filter);
	};

	enum class BackgroundState
	{
		// No effect chosen.
		Off,
		Loading,
		Active,
		Slow,
		Failed,
	};

	inline const char* BackgroundStateName(BackgroundState state)
	{
		switch (state)
		{
			case BackgroundState::Loading:
				return "loading";
			case BackgroundState::Active:
				return "active";
			case BackgroundState::Slow:
				return "slow";
			case BackgroundState::Failed:
				return "failed";
			default:
				return "off";
		}
	}

	template<typename Picture>
	class BackgroundFilter
	{
	public:
		static constexpr double kMaxPictureMs = 40.0;
		static constexpr double kWindowMs     = 5000.0;

		struct Hooks
		{
			// The picture with its background replaced, or nothing on failure.
			std::function<std::optional<Picture>(void* filter, const Picture&)> render;
			// Without an effect on Push's thread, else on the filter's own.
			std::function<void(const Picture&)> deliver;
			// Told once why the effect ended, on the filter's thread.
			std::function<void(const std::string&)> ended = [](const std::string&) {};
			std::function<double()> nowMs                 = [] {
                return std::chrono::duration<double, std::milli>(
                         std::chrono::steady_clock::now().time_since_epoch())
                  .count();
            };
		};

		// No effect.
		explicit BackgroundFilter(Hooks hooks) : hooks(std::move(hooks))
		{
		}

		BackgroundFilter(const BackgroundFilterApi& api, std::string effect, Hooks hooks)
		  : hooks(std::move(hooks)), api(api), effect(std::move(effect)), state(BackgroundState::Loading)
		{
			worker = std::thread([this] { Run(); });
		}

		~BackgroundFilter()
		{
			Stop();
		}

		BackgroundFilter(const BackgroundFilter&)            = delete;
		BackgroundFilter& operator=(const BackgroundFilter&) = delete;

		// One thread at a time.
		void Push(const Picture& picture)
		{
			if (state.load() == BackgroundState::Off)
			{
				hooks.deliver(picture);
				return;
			}
			{
				std::lock_guard lock(mutex);
				newest.emplace(picture);
			}
			wake.notify_one();
		}

		// No picture is delivered once this returns. Idempotent; not from a
		// hook.
		void Stop()
		{
			std::lock_guard control(controlMutex);
			{
				std::lock_guard lock(mutex);
				stopping = true;
			}
			wake.notify_one();
			if (worker.joinable())
				worker.join();
		}

		// Any thread.
		BackgroundState State() const
		{
			return state.load();
		}
		// Mean time per picture over the last full window.
		double PictureMs() const
		{
			return pictureMs.load();
		}

	private:
		void Run()
		{
			char message[256] = {};
			void* const filter = api.create(effect.c_str(), message, sizeof message);
			if (!filter)
			{
				End(BackgroundState::Failed, message[0] ? message : "the effect could not be built");
				return;
			}
			Work(filter);
			api.destroy(filter);
		}

		void Work(void* filter)
		{
			double windowStart = 0.0;
			double busy        = 0.0;
			int pictures       = 0;
			while (const auto picture = Next())
			{
				const double start  = hooks.nowMs();
				const auto finished = hooks.render(filter, *picture);
				const double end    = hooks.nowMs();
				if (!finished)
				{
					End(BackgroundState::Failed, "the effect failed on a picture");
					return;
				}
				if (pictures == 0)
					windowStart = start;
				busy += end - start;
				++pictures;
				if (end - windowStart >= kWindowMs)
				{
					const double mean = busy / pictures;
					pictureMs.store(mean);
					busy     = 0.0;
					pictures = 0;
					if (mean > kMaxPictureMs)
					{
						End(BackgroundState::Slow, "the effect takes " + std::to_string(mean) + " ms per picture");
						return;
					}
				}
				state.store(BackgroundState::Active);
				hooks.deliver(*finished);
			}
		}

		std::optional<Picture> Next()
		{
			std::unique_lock lock(mutex);
			wake.wait(lock, [this] { return stopping || newest; });
			if (stopping)
				return std::nullopt;
			return std::exchange(newest, std::nullopt);
		}

		void End(BackgroundState reason, const std::string& detail)
		{
			state.store(reason);
			hooks.ended(detail);
		}

		const Hooks hooks;
		const BackgroundFilterApi api{};
		const std::string effect;

		// Guards what Push and Stop share with the worker.
		std::mutex mutex;
		std::condition_variable wake;
		std::optional<Picture> newest;
		bool stopping{ false };

		std::atomic<BackgroundState> state{ BackgroundState::Off };
		std::atomic<double> pictureMs{ 0.0 };

		// Stop, one at a time.
		std::mutex controlMutex;
		std::thread worker;
	};
} // namespace gelabber

#endif
