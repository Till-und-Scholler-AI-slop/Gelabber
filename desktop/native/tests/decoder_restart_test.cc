// A GStreamer decoder in front of a software decoder whose pipeline fails
// while it runs (../src/decoder_restart.h): after frames it starts afresh
// once, before its first frame or a second time the software decoder takes
// over. No libwebrtc, no GStreamer.
//
// desktop/core/tests/mediasoup_loopback.rs builds and runs this with the
// host's C++ compiler. By hand, in desktop/native:
//   c++ -std=c++20 -O2 -I src -o decoder_restart_test tests/decoder_restart_test.cc && ./decoder_restart_test
#include "decoder_restart.h"

#include <cstdio>
#include <string>

using gelabber::DecoderRestart;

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

	// GEL-520: av1dec decoded frames, failed on one, and dav1d took over for
	// the rest of the call.
	void RestartsAfterFrames()
	{
		DecoderRestart restart;
		restart.Started();
		restart.PutOut();
		Expect(restart.AfterFailure(), "a pipeline that put out frames starts afresh");
	}

	void HandsOverBeforeTheFirstFrame()
	{
		DecoderRestart restart;
		restart.Started();
		Expect(!restart.AfterFailure(), "a pipeline without a frame hands over");
	}

	void RestartsOnce()
	{
		DecoderRestart restart;
		restart.Started();
		restart.PutOut();
		Expect(restart.AfterFailure(), "first failure: afresh");
		restart.Started();
		restart.PutOut();
		Expect(!restart.AfterFailure(), "second failure, after frames again: hands over");
	}

	void FreshPipelineNeedsItsOwnFrame()
	{
		DecoderRestart restart;
		restart.Started();
		restart.PutOut();
		// libwebrtc configures the decoder anew (a new stream): the frames of
		// the pipeline before do not count.
		restart.Started();
		Expect(!restart.AfterFailure(), "frames of the previous pipeline do not count");
	}
} // namespace

int main()
{
	RestartsAfterFrames();
	HandsOverBeforeTheFirstFrame();
	RestartsOnce();
	FreshPipelineNeedsItsOwnFrame();
	if (failures > 0)
	{
		std::printf("%d check(s) failed\n", failures);
		return 1;
	}
	std::printf("decoder restarts: all checks passed\n");
	return 0;
}
