// Which mode a microphone wanted in raw mode is opened in, kept free of
// libwebrtc and Windows so that it also runs in a plain test
// (../tests/raw_fallback_test.cc).
//
// The one a capture starts with has to open raw, or the device module takes
// over (MonitoringAudioDevice). One that ran and is gone, unplugged during a
// call, leaves the default microphone, which may have no raw mode: then it is
// opened at once without, instead of staying silent. Each later loss tries
// raw mode first again.
#ifndef GELABBER_RAW_FALLBACK_H
#define GELABBER_RAW_FALLBACK_H

namespace gelabber
{
	class RawFallback
	{
	public:
		// Whether to open the device in raw mode now.
		bool Raw() const
		{
			return raw;
		}

		// It opened.
		void Opened()
		{
			ran  = true;
			open = true;
		}

		// It did not open, or ended: true to try once more at once, false to
		// wait first.
		bool Failed()
		{
			raw  = !(ran && raw && !open);
			open = false;
			return !raw;
		}

	private:
		bool raw{ true };
		bool ran{ false };
		bool open{ false };
	};
} // namespace gelabber

#endif
