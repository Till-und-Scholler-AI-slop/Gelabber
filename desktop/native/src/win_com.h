// What the core's Windows sound code shares: Windows' errors and texts as the
// C ABI hands them on, an event, and a thread in the multithreaded apartment.
#ifndef GELABBER_WIN_COM_H
#define GELABBER_WIN_COM_H

#include <windows.h>
#include <unknwn.h>

#include <winrt/base.h>

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <exception>
#include <optional>
#include <stdexcept>
#include <string>
#include <thread>
#include <utility>

namespace gelabber
{
	inline std::string Hex(int32_t code)
	{
		char text[16];
		std::snprintf(text, sizeof text, "0x%08X", static_cast<unsigned>(code));
		return text;
	}

	inline std::string Describe(const winrt::hresult_error& error)
	{
		return winrt::to_string(error.message()) + " (" + Hex(error.code().value) + ")";
	}

	inline std::string Utf8(const std::wstring& text)
	{
		if (text.empty())
			return {};
		const int size = WideCharToMultiByte(
		  CP_UTF8, 0, text.data(), static_cast<int>(text.size()), nullptr, 0, nullptr, nullptr);
		std::string out(static_cast<size_t>(std::max(size, 0)), '\0');
		if (size > 0)
			WideCharToMultiByte(
			  CP_UTF8, 0, text.data(), static_cast<int>(text.size()), out.data(), size, nullptr, nullptr);
		return out;
	}

	// A Win32 event. Shared where a completion may come after the waiting is
	// over.
	struct Event
	{
		HANDLE handle;
		explicit Event(bool manual = true) : handle(CreateEventW(nullptr, manual, FALSE, nullptr))
		{
		}
		Event(const Event&)            = delete;
		Event& operator=(const Event&) = delete;
		~Event()
		{
			if (handle)
				CloseHandle(handle);
		}
	};

	// Runs `body` on a thread of its own in the multithreaded apartment
	// and hands on what it returns or throws; Windows' errors as
	// std::runtime_error after `what`, which the C ABI reports.
	template <class F>
	auto InMta(const char* what, F body) -> decltype(body())
	{
		using Result = decltype(body());
		std::optional<Result> result;
		std::exception_ptr failure;
		std::thread([&] {
			try
			{
				winrt::init_apartment(winrt::apartment_type::multi_threaded);
				try
				{
					result.emplace(body());
				}
				catch (...)
				{
					failure = std::current_exception();
				}
				winrt::uninit_apartment();
			}
			catch (...)
			{
				failure = std::current_exception();
			}
		}).join();
		if (failure)
		{
			try
			{
				std::rethrow_exception(failure);
			}
			catch (const winrt::hresult_error& error)
			{
				throw std::runtime_error(std::string(what) + ": " + Describe(error));
			}
		}
		return std::move(*result);
	}
} // namespace gelabber

#endif
