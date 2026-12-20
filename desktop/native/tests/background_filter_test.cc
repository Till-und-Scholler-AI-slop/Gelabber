// The camera's background slot (../src/background_filter.h, GEL-184) against
// a fake effect: without an effect pictures pass unchanged; with one only
// finished pictures are delivered, none before the effect is built and none
// once it failed or was too slow. No libwebrtc, no model.
//
// desktop/core/tests/voice.rs builds and runs this with the host's C++
// compiler. By hand, in desktop/native:
//   c++ -std=c++20 -O2 -I src -o background_test tests/background_filter_test.cc && ./background_test
#include "background_filter.h"

#include <algorithm>
#include <condition_variable>
#include <cstdio>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

using gelabber::BackgroundFilterApi;
using gelabber::BackgroundState;

namespace
{
	// A picture is a number; the fake effect makes it negative.
	using Picture = std::shared_ptr<const int>;
	using Filter  = gelabber::BackgroundFilter<Picture>;

	int failures = 0;

	void Expect(bool holds, const std::string& what)
	{
		if (holds)
			return;
		std::printf("FAILED: %s\n", what.c_str());
		++failures;
	}

	// The fake effect and what came out of the slot; any thread.
	struct Stage
	{
		std::mutex mutex;
		std::condition_variable changed;
		std::vector<Picture> delivered;
		std::string ended;
		bool ready{ true };
		bool createFails{ false };
		bool renderFails{ false };
		double renderMs{ 10.0 };
		double clock{ 0.0 };
		int alive{ 0 };

		template<typename Change>
		void Set(Change change)
		{
			{
				std::lock_guard lock(mutex);
				change();
			}
			changed.notify_all();
		}
		template<typename Holds>
		void Wait(Holds holds)
		{
			std::unique_lock lock(mutex);
			changed.wait(lock, holds);
		}
	};
	Stage* stage = nullptr;

	void* Create(const char* effect, char* error, size_t errorSize)
	{
		stage->Wait([] { return stage->ready; });
		Expect(std::string(effect) == "blur", "the effect's name reaches create");
		if (stage->createFails)
		{
			std::snprintf(error, errorSize, "no model");
			return nullptr;
		}
		stage->Set([] { ++stage->alive; });
		return stage;
	}

	int Process(void*, int, int, const uint8_t* const*, const int*, uint8_t* const*, const int*)
	{
		return 0;
	}

	void Destroy(void*)
	{
		stage->Set([] { --stage->alive; });
	}

	constexpr BackgroundFilterApi kApi{ Create, Process, Destroy };

	Filter::Hooks Hooks()
	{
		Filter::Hooks hooks;
		hooks.render = [](void*, const Picture& picture) -> std::optional<Picture> {
			std::lock_guard lock(stage->mutex);
			stage->clock += stage->renderMs;
			if (stage->renderFails)
				return std::nullopt;
			return std::make_shared<const int>(-*picture);
		};
		hooks.deliver = [](const Picture& picture) {
			stage->Set([&] { stage->delivered.push_back(picture); });
		};
		hooks.ended = [](const std::string& why) {
			stage->Set([&] { stage->ended = why; });
		};
		hooks.nowMs = [] {
			std::lock_guard lock(stage->mutex);
			return stage->clock;
		};
		return hooks;
	}

	Picture Make(int number)
	{
		return std::make_shared<const int>(number);
	}

	// Pushes pictures 33 ms apart, each once the last one was finished, until
	// the slot ends or `most` were delivered.
	void Play(Filter& filter, size_t most)
	{
		for (size_t i = 1; i <= most; ++i)
		{
			filter.Push(Make(static_cast<int>(i)));
			stage->Wait([&] { return stage->delivered.size() >= i || !stage->ended.empty(); });
			if (!stage->ended.empty())
				return;
			stage->Set([] { stage->clock += 33.0 - std::min(33.0, stage->renderMs); });
		}
	}

	void WithoutAnEffectPicturesPassUnchanged()
	{
		Stage here;
		stage = &here;
		Filter filter(Hooks());
		const auto picture = Make(7);
		filter.Push(picture);
		Expect(here.delivered.size() == 1 && here.delivered[0] == picture, "the very picture is delivered");
		Expect(filter.State() == BackgroundState::Off, "the state is off");
		Expect(here.clock == 0.0, "no effect ran");
	}

	void NothingIsDeliveredBeforeTheEffectRuns()
	{
		Stage here;
		here.ready = false;
		stage      = &here;
		Filter filter(kApi, "blur", Hooks());
		filter.Push(Make(1));
		filter.Push(Make(2));
		Expect(filter.State() == BackgroundState::Loading, "it loads");
		here.Set([&] {
			Expect(here.delivered.empty(), "nothing is delivered while it loads");
			here.ready = true;
		});
		here.Wait([&] { return !here.delivered.empty(); });
		filter.Stop();
		Expect(here.delivered.size() == 1 && *here.delivered[0] == -2, "only the newest picture, finished");
		Expect(filter.State() == BackgroundState::Active, "it is active");
		filter.Push(Make(3));
		Expect(here.delivered.size() == 1, "nothing is delivered after Stop");
		Expect(here.alive == 0, "the effect is destroyed");
	}

	void AnEffectThatCannotBeBuiltDeliversNothing()
	{
		Stage here;
		here.createFails = true;
		stage            = &here;
		Filter filter(kApi, "blur", Hooks());
		filter.Push(Make(1));
		here.Wait([&] { return !here.ended.empty(); });
		filter.Push(Make(2));
		filter.Stop();
		Expect(here.delivered.empty(), "no picture without the effect");
		Expect(filter.State() == BackgroundState::Failed && here.ended == "no model", "it failed and says why");
	}

	void AFailedPictureEndsIt()
	{
		Stage here;
		stage = &here;
		Filter filter(kApi, "blur", Hooks());
		Play(filter, 3);
		here.Set([&] { here.renderFails = true; });
		filter.Push(Make(4));
		here.Wait([&] { return !here.ended.empty(); });
		here.Set([&] { here.renderFails = false; });
		filter.Push(Make(5));
		filter.Stop();
		Expect(here.delivered.size() == 3, "no picture from the failed one on");
		Expect(filter.State() == BackgroundState::Failed, "it failed");
		Expect(here.alive == 0, "the effect is destroyed");
	}

	void ASlowEffectEndsAfterFiveSeconds()
	{
		Stage here;
		here.renderMs = 41.0;
		stage         = &here;
		Filter filter(kApi, "blur", Hooks());
		Play(filter, 1000);
		Expect(filter.State() == BackgroundState::Slow, "41 ms a picture is too slow");
		Expect(here.clock >= 5000.0 && here.clock < 5100.0, "after five seconds");
		for (const auto& picture : here.delivered)
			Expect(*picture < 0, "only finished pictures");
	}

	void AFastEffectKeepsRunning()
	{
		Stage here;
		here.renderMs = 39.0;
		stage         = &here;
		Filter filter(kApi, "blur", Hooks());
		Play(filter, 300);
		Expect(here.delivered.size() == 300 && filter.State() == BackgroundState::Active, "39 ms a picture is fine");
		Expect(filter.PictureMs() > 38.9 && filter.PictureMs() < 39.1, "the mean is reported");
	}
} // namespace

int main()
{
	WithoutAnEffectPicturesPassUnchanged();
	NothingIsDeliveredBeforeTheEffectRuns();
	AnEffectThatCannotBeBuiltDeliversNothing();
	AFailedPictureEndsIt();
	ASlowEffectEndsAfterFiveSeconds();
	AFastEffectKeepsRunning();
	if (failures == 0)
		std::printf("ok\n");
	return failures == 0 ? 0 : 1;
}
