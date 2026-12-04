// What a GStreamer decoder in front of a software decoder does when its
// pipeline fails while it runs (GEL-520), kept free of libwebrtc so that it
// also runs in a plain test (../tests/decoder_restart_test.cc).
//
// A pipeline that has put out frames and then fails has most likely met one
// frame it could not decode, as libaom's av1dec did in the loopback test
// some 100 ms after a key frame: it starts afresh once and waits for the next
// key frame. A pipeline that fails before its first frame cannot decode the
// stream, and one that fails again after its fresh start would only keep
// stalling the picture: both hand over to the software decoder for good
// (HardwareFirstDecoder, VideoDecoderSoftwareFallbackWrapper).
#ifndef GELABBER_DECODER_RESTART_H
#define GELABBER_DECODER_RESTART_H

#include <atomic>

namespace gelabber
{
	class DecoderRestart
	{
	public:
		// A pipeline starts, first or afresh.
		void Started()
		{
			putOut = false;
		}

		// The pipeline put out a frame; from its own thread.
		void PutOut()
		{
			putOut = true;
		}

		// The pipeline failed: true when it starts afresh, false when the
		// software decoder takes over.
		bool AfterFailure()
		{
			if (restarted || !putOut)
				return false;
			restarted = true;
			return true;
		}

	private:
		std::atomic<bool> putOut{ false };
		bool restarted{ false };
	};
} // namespace gelabber

#endif
