// A microphone in raw mode that is unplugged while it runs
// (../src/raw_fallback.h): the one that takes its place is opened without raw
// mode when it has none, at once. No Windows, no sound card.
//
// desktop/core/tests/voice.rs builds and runs this with the host's C++
// compiler. By hand, in desktop/native:
//   c++ -std=c++20 -O2 -I src -o raw_fallback_test tests/raw_fallback_test.cc && ./raw_fallback_test
#include "raw_fallback.h"

#include <cstdio>
#include <string>

using gelabber::RawFallback;

namespace
{
	int failures = 0;

	void Expect(bool holds, const std::string& what)
	{
		if (holds)
			return;
		++failures;
		std::printf("FAILED: %s\n", what.c_str());
	}

	// CaptureRawMicrophone returns null, and the device module opens it.
	void OneWithoutRawModeIsRefusedAtTheStart()
	{
		RawFallback mode;
		Expect(mode.Raw(), "the first try is raw");
		Expect(!mode.Failed(), "a refusal at the start has no second try");
		Expect(mode.Raw(), "nor one without raw mode");
	}

	// GEL-741: the app stayed silent and only retried raw mode.
	void OneThatTakesOverOpensWithoutRawMode()
	{
		RawFallback mode;
		mode.Opened();
		Expect(!mode.Failed(), "an unplugged microphone is given a moment");
		Expect(mode.Raw(), "the next one is tried raw first");
		Expect(mode.Failed(), "without raw mode it is tried again at once");
		Expect(!mode.Raw(), "and not raw");
		mode.Opened();

		Expect(!mode.Failed(), "it goes, too");
		Expect(mode.Raw(), "the one after it is tried raw first");
		mode.Opened();
	}

	void WithoutAnyMicrophoneItKeepsTryingBoth()
	{
		RawFallback mode;
		mode.Opened();
		mode.Failed();
		for (int round = 0; round < 3; ++round)
		{
			Expect(mode.Raw() && mode.Failed(), "raw, then at once");
			Expect(!mode.Raw() && !mode.Failed(), "without, then after a wait");
		}
	}
} // namespace

int main()
{
	OneWithoutRawModeIsRefusedAtTheStart();
	OneThatTakesOverOpensWithoutRawMode();
	WithoutAnyMicrophoneItKeepsTryingBoth();
	if (failures == 0)
		std::printf("ok\n");
	return failures == 0 ? 0 : 1;
}
