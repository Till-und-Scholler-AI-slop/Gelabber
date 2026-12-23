// Windows' shared-mode capture of one endpoint (sound_capture.h): an output
// device in loopback, or a microphone in raw mode
// (AUDCLNT_STREAMOPTIONS_RAW), which leaves out the effects of Windows, the
// manufacturer and the driver. Both in the device's own mix format.
//
// The default device is the console role's, as for the device module
// (audio_devices.h), and the microphone's category is none of a call's:
// Windows would turn every other program down for it.
//
// One thread per capture, in the multithreaded apartment, owns the client.
// A device that goes away or stops answering is opened again every few
// seconds until the capture ends.

#include "raw_fallback.h"
#include "sound_capture.h"
#include "win_com.h"

#include <rtc_base/logging.h>

#include <audioclient.h>
#include <avrt.h>
#include <mmdeviceapi.h>
#include <mmreg.h>
#include <propsys.h>

#include <atomic>
#include <cstring>
#include <future>
#include <vector>

namespace gelabber
{
	namespace
	{
		constexpr DWORD kReopenMs = 3000;
		// How often the default output is looked up, in seconds.
		constexpr double kDefaultCheck = 1.0;
		// The client's buffer, in 100 ns; it is read about every 10 ms.
		constexpr REFERENCE_TIME kBuffer = 1'000'000;

		// PKEY_Devices_AudioDevice_RawProcessingSupported, without the library
		// that defines it.
		constexpr PROPERTYKEY kRawSupported = {
			{ 0x8943b373, 0x388c, 0x4395, { 0xb5, 0x57, 0xbc, 0x6d, 0xba, 0xff, 0xaf, 0xdb } }, 2
		};

		enum class Side
		{
			Loopback,
			RawMicrophone,
		};

		// The clock of the capture client's time stamps, in seconds.
		double Now()
		{
			static const double frequency = [] {
				LARGE_INTEGER value;
				QueryPerformanceFrequency(&value);
				return static_cast<double>(value.QuadPart);
			}();
			LARGE_INTEGER counter;
			QueryPerformanceCounter(&counter);
			return static_cast<double>(counter.QuadPart) / frequency;
		}

		bool SupportsRaw(IMMDevice& device)
		{
			winrt::com_ptr<IPropertyStore> properties;
			if (FAILED(device.OpenPropertyStore(STGM_READ, properties.put())))
				return false;
			PROPVARIANT value;
			PropVariantInit(&value);
			const bool supported = SUCCEEDED(properties->GetValue(kRawSupported, &value)) && value.vt == VT_BOOL &&
			                       value.boolVal != VARIANT_FALSE;
			PropVariantClear(&value);
			return supported;
		}

		winrt::com_ptr<IMMDeviceEnumerator> Endpoints()
		{
			return winrt::create_instance<IMMDeviceEnumerator>(__uuidof(MMDeviceEnumerator));
		}

		winrt::com_ptr<IMMDevice> FindEndpoint(EDataFlow flow, const std::string& id)
		{
			winrt::com_ptr<IMMDevice> device;
			const auto endpoints = Endpoints();
			if (id.empty())
				winrt::check_hresult(endpoints->GetDefaultAudioEndpoint(flow, eConsole, device.put()));
			else
				winrt::check_hresult(endpoints->GetDevice(winrt::to_hstring(id).c_str(), device.put()));
			return device;
		}

		std::string IdOf(IMMDevice& device)
		{
			LPWSTR id = nullptr;
			winrt::check_hresult(device.GetId(&id));
			const std::unique_ptr<WCHAR, decltype(&CoTaskMemFree)> owned(id, &CoTaskMemFree);
			return Utf8(id);
		}

		// A mix format as this file reads it.
		struct Format
		{
			size_t channels{ 0 };
			int sampleRate{ 0 };
			size_t bytes{ 0 };
			bool floating{ false };

			explicit Format(const WAVEFORMATEX& wave)
			  : channels(wave.nChannels), sampleRate(static_cast<int>(wave.nSamplesPerSec)),
			    bytes(wave.wBitsPerSample / 8u)
			{
				WORD tag = wave.wFormatTag;
				// The sub-format's first field is the tag it stands for.
				if (tag == WAVE_FORMAT_EXTENSIBLE)
					tag = static_cast<WORD>(reinterpret_cast<const WAVEFORMATEXTENSIBLE&>(wave).SubFormat.Data1);
				floating         = tag == WAVE_FORMAT_IEEE_FLOAT;
				const bool known = floating ? bytes == 4 : tag == WAVE_FORMAT_PCM && bytes >= 2 && bytes <= 4;
				if (!known || channels == 0 || wave.nBlockAlign != channels * bytes)
					throw std::runtime_error("a device format this cannot read");
			}

			float Sample(const BYTE* at) const
			{
				if (floating)
				{
					float value;
					std::memcpy(&value, at, sizeof value);
					return value;
				}
				// Little endian, to the top of 32 bits.
				uint32_t value = 0;
				for (size_t i = 0; i < bytes; ++i)
					value |= static_cast<uint32_t>(at[i]) << (8 * (4 - bytes + i));
				return static_cast<float>(static_cast<int32_t>(value)) / 2147483648.0f;
			}
		};

		class EndpointCapture : public SoundCapture
		{
		public:
			EndpointCapture(Side side, std::string id, Events events)
			  : side(side), id(std::move(id)), events(std::move(events)), ready(false)
			{
				if (!stop.handle || !ready.handle)
					throw std::runtime_error("CreateEvent failed");
				opened = first.get_future();
				thread = std::thread([this] { Run(); });
			}

			~EndpointCapture() override
			{
				SetEvent(stop.handle);
				thread.join();
			}

			// Waits for the first try to open the device.
			bool Opened()
			{
				return opened.get();
			}

		private:
			void Run()
			{
				try
				{
					winrt::init_apartment(winrt::apartment_type::multi_threaded);
				}
				catch (const winrt::hresult_error&)
				{
					events.running(false);
					first.set_value(false);
					return;
				}
				DWORD task             = 0;
				const HANDLE realtime  = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task);
				bool told              = false;
				RawFallback mode;
				bool again             = false;
				const auto tellOpened  = [&](bool ok) {
					events.running(ok);
					if (!told)
						first.set_value(ok);
					told = true;
				};
				do
				{
					try
					{
						while (!Read(mode.Raw(), [&] {
							mode.Opened();
							tellOpened(mode.Raw());
						}))
							RTC_LOG(LS_INFO) << Name() << ": the default output changed";
						break;
					}
					catch (const winrt::hresult_error& error)
					{
						RTC_LOG(LS_WARNING) << Name() << ": " << Describe(error);
					}
					catch (const std::exception& error)
					{
						RTC_LOG(LS_WARNING) << Name() << ": " << error.what();
					}
					tellOpened(false);
					again = side == Side::RawMicrophone && mode.Failed();
				} while (WaitForSingleObject(stop.handle, again ? 0 : kReopenMs) == WAIT_TIMEOUT);
				if (realtime)
					AvRevertMmThreadCharacteristics(realtime);
				winrt::uninit_apartment();
			}

			const char* Name() const
			{
				return side == Side::Loopback ? "system sound" : "raw microphone";
			}

			// Opens the device and reads it until the capture ends, or, for
			// false, until another output is the default; throws when Windows
			// does not let it. `raw`: a microphone in raw mode.
			template <class Open>
			bool Read(bool raw, Open&& open)
			{
				const auto device = FindEndpoint(side == Side::Loopback ? eRender : eCapture, id);
				winrt::com_ptr<IAudioClient2> client;
				winrt::check_hresult(
				  device->Activate(__uuidof(IAudioClient2), CLSCTX_ALL, nullptr, client.put_void()));
				DWORD flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
				if (side == Side::Loopback)
					flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
				else if (raw)
				{
					if (!SupportsRaw(*device))
						throw std::runtime_error("the device has no raw mode");
					AudioClientProperties properties{};
					properties.cbSize    = sizeof properties;
					properties.eCategory = AudioCategory_Other;
					properties.Options   = AUDCLNT_STREAMOPTIONS_RAW;
					winrt::check_hresult(client->SetClientProperties(&properties));
				}
				WAVEFORMATEX* mix = nullptr;
				winrt::check_hresult(client->GetMixFormat(&mix));
				const std::unique_ptr<WAVEFORMATEX, decltype(&CoTaskMemFree)> owned(mix, &CoTaskMemFree);
				const Format format(*mix);
				winrt::check_hresult(
				  client->Initialize(AUDCLNT_SHAREMODE_SHARED, flags, kBuffer, 0, mix, nullptr));
				winrt::check_hresult(client->SetEventHandle(ready.handle));
				winrt::com_ptr<IAudioCaptureClient> capture;
				winrt::check_hresult(client->GetService(__uuidof(IAudioCaptureClient), capture.put_void()));
				winrt::check_hresult(client->Start());
				RTC_LOG(LS_INFO) << Name() << ": " << format.sampleRate << " Hz, " << format.channels
				                 << " channel(s)";
				open();
				const bool follows     = side == Side::Loopback && id.empty();
				const auto endpoint    = IdOf(*device);
				double checked         = Now();
				bool moved             = false;
				const HANDLE handles[] = { stop.handle, ready.handle };
				// Also without an event: nothing playing raises none.
				while (!moved && WaitForMultipleObjects(2, handles, FALSE, 10) != WAIT_OBJECT_0)
				{
					Drain(*capture, format);
					const double now = Now();
					events.tick(now);
					if (!follows || now - checked < kDefaultCheck)
						continue;
					checked = now;
					moved   = IdOf(*FindEndpoint(eRender, "")) != endpoint;
				}
				client->Stop();
				return !moved;
			}

			void Drain(IAudioCaptureClient& capture, const Format& format)
			{
				UINT32 waiting = 0;
				for (winrt::check_hresult(capture.GetNextPacketSize(&waiting)); waiting > 0;
				     winrt::check_hresult(capture.GetNextPacketSize(&waiting)))
				{
					BYTE* data      = nullptr;
					UINT32 frames   = 0;
					DWORD flags     = 0;
					UINT64 recorded = 0;
					winrt::check_hresult(capture.GetBuffer(&data, &frames, &flags, nullptr, &recorded));
					samples.assign(frames * format.channels, 0.0f);
					if (!(flags & AUDCLNT_BUFFERFLAGS_SILENT) && data)
						for (size_t i = 0; i < samples.size(); ++i)
							samples[i] = format.Sample(data + i * format.bytes);
					winrt::check_hresult(capture.ReleaseBuffer(frames));
					SoundPacket packet;
					packet.samples    = samples.data();
					packet.frames     = frames;
					packet.channels   = format.channels;
					packet.sampleRate = format.sampleRate;
					packet.now        = Now();
					// In 100 ns of the performance counter.
					packet.start = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR
					                 ? packet.now - static_cast<double>(frames) / format.sampleRate
					                 : static_cast<double>(recorded) * 1e-7;
					events.packet(packet);
				}
			}

			const Side side;
			const std::string id;
			const Events events;
			Event stop;
			Event ready;
			std::vector<float> samples;
			std::promise<bool> first;
			std::future<bool> opened;
			std::thread thread;
		};
	} // namespace

	std::unique_ptr<SoundCapture> CaptureSystemSound(const std::string& id, SoundCapture::Events events)
	{
		return std::make_unique<EndpointCapture>(Side::Loopback, id, std::move(events));
	}

	std::string DefaultOutput()
	{
		try
		{
			return InMta("default output", [] { return IdOf(*FindEndpoint(eRender, "")); });
		}
		catch (const std::exception& error)
		{
			RTC_LOG(LS_WARNING) << error.what();
			return {};
		}
	}

	std::unique_ptr<SoundCapture> CaptureRawMicrophone(const std::string& id, SoundCapture::Events events)
	{
		auto capture = std::make_unique<EndpointCapture>(Side::RawMicrophone, id, std::move(events));
		if (!capture->Opened())
			return nullptr;
		return capture;
	}

	std::set<std::string> RawMicrophones()
	{
		return InMta("microphones", [] {
			std::set<std::string> out;
			winrt::com_ptr<IMMDeviceCollection> devices;
			UINT count           = 0;
			const auto endpoints = Endpoints();
			winrt::check_hresult(endpoints->EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE, devices.put()));
			winrt::check_hresult(devices->GetCount(&count));
			for (UINT i = 0; i < count; ++i)
			{
				winrt::com_ptr<IMMDevice> device;
				if (SUCCEEDED(devices->Item(i, device.put())) && SupportsRaw(*device))
					out.insert(IdOf(*device));
			}
			winrt::com_ptr<IMMDevice> standard;
			if (SUCCEEDED(endpoints->GetDefaultAudioEndpoint(eCapture, eConsole, standard.put())) &&
			    SupportsRaw(*standard))
				out.insert("");
			return out;
		});
	}
} // namespace gelabber
