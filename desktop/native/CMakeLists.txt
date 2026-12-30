cmake_minimum_required(VERSION 3.20)

# Gelabber native media core: libmediasoupclient + libwebrtc behind a C ABI
# (include/gelabber_media.h), built as one shared library.
#
# Configure with the package from scripts/build-libwebrtc-linux.sh:
#   cmake -S desktop/native -B build -G Ninja \
#     -DGELABBER_LIBWEBRTC_DIR=<package> \
#     -DCMAKE_TOOLCHAIN_FILE=desktop/native/cmake/chromium-linux.cmake
# On Windows, with the package from scripts/build-libwebrtc-windows.ps1, from
# a Visual Studio x64 developer prompt (clang-cl built the package; MSVC cl
# speaks the same ABI):
#   cmake -S desktop/native -B build -G Ninja -DCMAKE_BUILD_TYPE=Release ^
#     -DGELABBER_LIBWEBRTC_DIR=<package> ^
#     -DCMAKE_C_COMPILER=clang-cl -DCMAKE_CXX_COMPILER=clang-cl
project(gelabber_media LANGUAGES C CXX)

include(FetchContent)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
set(CMAKE_VISIBILITY_INLINES_HIDDEN ON)
# libwebrtc is a release build: class layouts behind RTC_DCHECK_IS_ON must
# match, so every translation unit sees NDEBUG.
add_compile_definitions(NDEBUG)

# Set by cmake/chromium-linux.cmake; must reach libmediasoupclient and
# libsdptransform too, so it is added before FetchContent.
foreach(flag IN LISTS GELABBER_LIBCXX_FLAGS)
  add_compile_options("$<$<COMPILE_LANGUAGE:CXX>:${flag}>")
endforeach()

# exit() runs the destructors of C++ globals while other threads still work:
# the app quits in a call while a thread closes the consumers, which reads
# libsdptransform's global regexes (GEL-1044). Without those destructors the
# globals stay valid until the process is gone. Windows ends the other threads
# before a DLL's destructors run. libwebrtc registers none.
if(UNIX AND NOT APPLE)
  add_compile_options("$<$<COMPILE_LANGUAGE:CXX>:-fc++-static-destructors=thread-local>")
endif()

if(WIN32)
  if(NOT MSVC)
    message(FATAL_ERROR "Windows builds need clang-cl or MSVC cl: libwebrtc is built for the MSVC ABI")
  endif()
  # The libwebrtc package is a static Chromium release build: MSVC STL and the
  # static CRT (/MT). Every object in the DLL has to match it (LNK2038
  # otherwise); the C ABI keeps this CRT apart from the executable's.
  # libmediasoupclient and libsdptransform ask for a CMake older than CMP0091,
  # hence the policy default.
  set(CMAKE_POLICY_DEFAULT_CMP0091 NEW)
  set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded")
  # CMake's default /EHsc is lost when CMAKE_CXX_FLAGS is passed explicitly
  # (the Rust cmake crate always does); the core, libmediasoupclient and
  # nlohmann/json throw.
  add_compile_options("$<$<COMPILE_LANGUAGE:CXX>:/EHsc>")
endif()

# libsdptransform, which libmediasoupclient fetches, declares CMake 3.0;
# CMake 4 refuses anything below 3.5. Older CMake ignores the variable.
if(NOT DEFINED CMAKE_POLICY_VERSION_MINIMUM)
  set(CMAKE_POLICY_VERSION_MINIMUM 3.5)
endif()

set(GELABBER_LIBWEBRTC_DIR "" CACHE PATH "libwebrtc package (lib/, include/)")
if(NOT GELABBER_LIBWEBRTC_DIR)
  message(FATAL_ERROR "GELABBER_LIBWEBRTC_DIR is required")
endif()

file(STRINGS "${CMAKE_CURRENT_SOURCE_DIR}/libwebrtc.env" pins REGEX "^[A-Z_]+=")
foreach(pin IN LISTS pins)
  string(REGEX REPLACE "^([A-Z_]+)=(.*)$" "\\1" key "${pin}")
  string(REGEX REPLACE "^([A-Z_]+)=(.*)$" "\\2" value "${pin}")
  set(${key} "${value}")
endforeach()

if(WIN32)
  # Backslashes would turn into escapes in generated files.
  file(TO_CMAKE_PATH "${GELABBER_LIBWEBRTC_DIR}" GELABBER_LIBWEBRTC_DIR)
endif()

# libmediasoupclient reads these two cache variables.
set(LIBWEBRTC_INCLUDE_PATH "${GELABBER_LIBWEBRTC_DIR}/include" CACHE PATH "" FORCE)
set(LIBWEBRTC_BINARY_PATH "${GELABBER_LIBWEBRTC_DIR}/lib" CACHE PATH "" FORCE)
if(WIN32 AND NOT EXISTS "${GELABBER_LIBWEBRTC_DIR}/lib/libwebrtc.lib")
  # libmediasoupclient links <LIBWEBRTC_BINARY_PATH>/libwebrtc.lib; the package
  # holds the library under GN's name. The package itself stays as it is: its
  # script is part of the CI cache key.
  if(NOT EXISTS "${GELABBER_LIBWEBRTC_DIR}/lib/webrtc.lib")
    message(FATAL_ERROR "${GELABBER_LIBWEBRTC_DIR}/lib/webrtc.lib not found: build the package with scripts/build-libwebrtc-windows.ps1")
  endif()
  configure_file("${GELABBER_LIBWEBRTC_DIR}/lib/webrtc.lib"
    "${CMAKE_CURRENT_BINARY_DIR}/libwebrtc/libwebrtc.lib" COPYONLY)
  set(LIBWEBRTC_BINARY_PATH "${CMAKE_CURRENT_BINARY_DIR}/libwebrtc" CACHE PATH "" FORCE)
endif()

# Patches on the pinned commit (patches/libmediasoupclient, issue #197). Git
# on Windows runners checks out with core.autocrlf=true: the patches (CRLF in
# this checkout) are written with LF, and the clone keeps LF so they apply.
# The reset keeps a rerun of the patch step on a fetched tree idempotent.
set(mediasoupclient_patches "")
file(GLOB mediasoupclient_patch_files
  "${CMAKE_CURRENT_SOURCE_DIR}/patches/libmediasoupclient/*.patch")
list(SORT mediasoupclient_patch_files)
foreach(patch IN LISTS mediasoupclient_patch_files)
  get_filename_component(name "${patch}" NAME)
  file(READ "${patch}" text)
  # @ONLY: no @name@ in a patch; NEWLINE_STYLE because file(WRITE) on
  # Windows writes CRLF again.
  file(CONFIGURE OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/patches/libmediasoupclient/${name}"
    CONTENT "${text}" @ONLY NEWLINE_STYLE UNIX)
  list(APPEND mediasoupclient_patches
    COMMAND git apply "${CMAKE_CURRENT_BINARY_DIR}/patches/libmediasoupclient/${name}")
endforeach()

FetchContent_Declare(
  mediasoupclient
  GIT_REPOSITORY https://github.com/versatica/libmediasoupclient.git
  GIT_TAG ${LIBMEDIASOUPCLIENT_COMMIT}
  GIT_CONFIG core.autocrlf=false
  PATCH_COMMAND git reset --hard --quiet ${mediasoupclient_patches}
)
FetchContent_MakeAvailable(mediasoupclient)

# RNNoise for the "enhanced" microphone mode: the same source commit and
# model as the web client (web/scripts/audio/build-rnnoise.sh), built as
# plain C. Neither archive has a CMake build.
FetchContent_Declare(
  rnnoise
  URL https://codeload.github.com/xiph/rnnoise/tar.gz/904a876dce1f9ab8860c0a5000ed151f9f6eef58
  URL_HASH SHA256=975488a6b6ed404b176f9e7a72b418470e50b1e7596f875eb7799f5b785e3ebf
  DOWNLOAD_NAME rnnoise-904a876d.tar.gz
)
# The repo's build-deps release mirrors the model: xiph.org was down on
# 2026-11-07. CMake tries the URLs in turn; TIMEOUT moves on from a dead host.
FetchContent_Declare(
  rnnoise_model
  URL https://media.xiph.org/rnnoise/models/rnnoise_data-0b50c45.tar.gz
      https://github.com/Till-und-Scholler-AI-slop/Gelabber/releases/download/build-deps/rnnoise_data-0b50c45.tar.gz
  URL_HASH SHA256=4ac81c5c0884ec4bd5907026aaae16209b7b76cd9d7f71af582094a2f98f4b43
  TIMEOUT 120
)
FetchContent_MakeAvailable(rnnoise rnnoise_model)
# The model archive holds src/rnnoise_data.{c,h}; extraction may strip src/.
if(EXISTS "${rnnoise_model_SOURCE_DIR}/src/rnnoise_data.c")
  set(rnnoise_model_dir "${rnnoise_model_SOURCE_DIR}/src")
else()
  set(rnnoise_model_dir "${rnnoise_model_SOURCE_DIR}")
endif()
# v0.2's scalar vec.h includes Opus' os_support.h for OPUS_CLEAR only.
file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/rnnoise-shim/os_support.h"
  "#include <string.h>\n#define OPUS_CLEAR(dst, n) memset((dst), 0, (n)*sizeof(*(dst)))\n")
add_library(rnnoise STATIC
  ${rnnoise_SOURCE_DIR}/src/denoise.c
  ${rnnoise_SOURCE_DIR}/src/rnn.c
  ${rnnoise_SOURCE_DIR}/src/pitch.c
  ${rnnoise_SOURCE_DIR}/src/kiss_fft.c
  ${rnnoise_SOURCE_DIR}/src/celt_lpc.c
  ${rnnoise_SOURCE_DIR}/src/nnet.c
  ${rnnoise_SOURCE_DIR}/src/nnet_default.c
  ${rnnoise_SOURCE_DIR}/src/parse_lpcnet_weights.c
  ${rnnoise_model_dir}/rnnoise_data.c
  ${rnnoise_SOURCE_DIR}/src/rnnoise_tables.c)
target_include_directories(rnnoise
  PUBLIC ${rnnoise_SOURCE_DIR}/include
  PRIVATE ${rnnoise_model_dir} ${rnnoise_SOURCE_DIR}/src "${CMAKE_CURRENT_BINARY_DIR}/rnnoise-shim")
target_compile_options(rnnoise PRIVATE -w)

add_library(gelabber_media SHARED src/gelabber_media.cc src/capture_dsp.cc src/camera_source.cc
  src/video_codec_factory.cc src/file_video_decoder.cc src/echo_measurement.cc)
target_include_directories(gelabber_media
  PUBLIC include
  PRIVATE ${mediasoupclient_SOURCE_DIR}/include)
target_link_libraries(gelabber_media PRIVATE mediasoupclient rnnoise)

if(UNIX AND NOT APPLE)
  # libwebrtc is built with rtc_use_h264=false and WEBRTC_USE_H264 stays
  # undefined: H264 comes from the system's GStreamer alone.
  target_compile_definitions(gelabber_media PRIVATE WEBRTC_LINUX)
  target_compile_definitions(mediasoupclient PUBLIC WEBRTC_LINUX)

  # Screen capture: xdg-desktop-portal over GLib/GIO, PipeWire dlopened by
  # libwebrtc (rtc_link_pipewire=false), GBM/DRM for DMA-BUF frames. The
  # defines match libwebrtc's pipewire_config; DesktopCaptureOptions changes
  # layout with them. H264 and AV1 (encoding and decoding, on the GPU where
  # the system can) load the system GStreamer with dlopen.
  target_sources(gelabber_media PRIVATE src/screen_source_pipewire.cc src/gst_common.cc
    src/gst_video_encoder.cc src/gst_video_decoder.cc src/app_audio_pipewire.cc)
  target_compile_definitions(gelabber_media PRIVATE WEBRTC_USE_PIPEWIRE WEBRTC_USE_GIO)
  target_include_directories(gelabber_media SYSTEM PRIVATE
    "${GELABBER_LIBWEBRTC_DIR}/include/third_party/libyuv/include"
    "${CMAKE_SYSROOT}/usr/include/glib-2.0"
    # Application sound: libpipewire is dlopened, only its headers are used.
    "${CMAKE_SYSROOT}/usr/include/pipewire-0.3"
    "${CMAKE_SYSROOT}/usr/include/spa-0.2"
    # Fallback: the PipeWire headers libwebrtc itself builds against.
    "${GELABBER_LIBWEBRTC_DIR}/include/third_party/pipewire"
    "${CMAKE_SYSROOT}/usr/lib/x86_64-linux-gnu/glib-2.0/include")
  target_link_libraries(gelabber_media PRIVATE gio-2.0 gobject-2.0 glib-2.0 gbm drm)
  target_link_options(gelabber_media PRIVATE
    # Only the gm_* C ABI leaves the library; libwebrtc, libmediasoupclient and
    # Chromium's libc++ (std::__Cr) stay internal.
    "-Wl,--version-script=${CMAKE_CURRENT_SOURCE_DIR}/gelabber_media.map"
    "-Wl,--exclude-libs,ALL"
    "-Wl,--gc-sections"
    "-Wl,-z,defs"
    "-Wl,--as-needed")
  target_link_libraries(gelabber_media PRIVATE pthread dl m rt)
endif()

if(WIN32)
  # Screen capture: the system picker and Windows.Graphics.Capture through
  # C++/WinRT, Direct3D 11 for the frames (src/screen_source_win.cc).
  # Application sound: WASAPI process loopback (src/app_audio_win.cc), which
  # needs a Windows SDK of 10.0.20348 or later to build.
  # The echo canceller's system sound and the raw microphone: WASAPI
  # (src/sound_capture_win.cc).
  # H264 and AV1 on the GPU: Media Foundation's encoder and decoder MFTs
  # (src/mf_video.cc), which come with Windows and the GPU drivers. libwebrtc
  # is built with rtc_use_h264=false and WEBRTC_USE_H264 stays undefined.
  target_sources(gelabber_media PRIVATE src/screen_source_win.cc src/app_audio_win.cc
    src/sound_capture_win.cc src/mf_video.cc)
  # WEBRTC_WIN, NOMINMAX and WIN32_LEAN_AND_MEAN come from libmediasoupclient;
  # these are the other Windows defines libwebrtc is built with. The screen
  # source does not use libwebrtc's DesktopCapturer, so RTC_ENABLE_WIN_WGC
  # (which changes DesktopCaptureOptions' layout) is not needed.
  target_compile_definitions(gelabber_media PRIVATE UNICODE _UNICODE _WIN32_WINNT=0x0A00 WINVER=0x0A00)
  target_compile_options(gelabber_media PRIVATE /bigobj)
  # libyuv (BGRA to I420) is inside webrtc.lib; its headers are in the package.
  target_include_directories(gelabber_media SYSTEM PRIVATE
    "${GELABBER_LIBWEBRTC_DIR}/include/third_party/libyuv/include")
  # C++/WinRT ships with the Windows SDK, in Include/<version>/cppwinrt next
  # to um/ and winrt/. clang-cl and the developer prompt's INCLUDE usually
  # name it; where neither does, the newest SDK's copy is added.
  include(CheckIncludeFileCXX)
  check_include_file_cxx("winrt/base.h" GELABBER_HAVE_CPPWINRT)
  if(NOT GELABBER_HAVE_CPPWINRT)
    set(program_files_x86 "ProgramFiles(x86)")
    set(kits_roots "$ENV{WindowsSdkDir}" "$ENV{${program_files_x86}}/Windows Kits/10")
    set(cppwinrt_dirs "")
    if(DEFINED ENV{WindowsSDKVersion} AND NOT "$ENV{WindowsSdkDir}" STREQUAL "")
      string(REGEX REPLACE "[\\\\/]+$" "" sdk_version "$ENV{WindowsSDKVersion}")
      file(TO_CMAKE_PATH "$ENV{WindowsSdkDir}/Include/${sdk_version}/cppwinrt" wanted)
      list(APPEND cppwinrt_dirs "${wanted}")
    endif()
    foreach(root IN LISTS kits_roots)
      if(root)
        file(TO_CMAKE_PATH "${root}" root)
        file(GLOB found LIST_DIRECTORIES true "${root}/Include/*/cppwinrt")
        list(SORT found COMPARE NATURAL ORDER DESCENDING)
        list(APPEND cppwinrt_dirs ${found})
      endif()
    endforeach()
    set(GELABBER_CPPWINRT_DIR "")
    foreach(dir IN LISTS cppwinrt_dirs)
      if(EXISTS "${dir}/winrt/base.h")
        set(GELABBER_CPPWINRT_DIR "${dir}")
        break()
      endif()
    endforeach()
    if(NOT GELABBER_CPPWINRT_DIR)
      message(FATAL_ERROR "C++/WinRT (winrt/base.h) not found: install a Windows 10 SDK of 10.0.17134 or later, or put its Include/<version>/cppwinrt on INCLUDE")
    endif()
    message(STATUS "C++/WinRT: ${GELABBER_CPPWINRT_DIR}")
    target_include_directories(gelabber_media SYSTEM PRIVATE "${GELABBER_CPPWINRT_DIR}")
  endif()
  # MSVC cl defines no __SSE2__ on x64, which would send RNNoise down its
  # scalar C99 path; clang-cl defines it itself.
  target_compile_definitions(rnnoise PRIVATE OPUS_X86_MAY_HAVE_SSE OPUS_X86_MAY_HAVE_SSE2)

  target_link_libraries(gelabber_media PRIVATE
    # rtc_base: timers, sockets, network interfaces, certificates
    winmm ws2_32 iphlpapi crypt32 secur32
    # audio device module: Core Audio and the echo canceller DMO it links
    avrt dmoguids wmcodecdspuuid amstrmid msdmo
    # video capture module: DirectShow
    strmiids
    # screen capture: Direct3D 11 and its WinRT interop (d3d11), the WinRT
    # runtime C++/WinRT calls into (Ro*, Windows*String: runtimeobject).
    # Not windowsapp.lib: that umbrella would also take over kernel32's
    # functions for libwebrtc. An unresolved WINRT_IMPL_* symbol names a
    # function missing from these.
    d3d11 runtimeobject
    # application sound: ActivateAudioInterfaceAsync
    mmdevapi
    # H264: Media Foundation (MFT enumeration, samples, DXGI device manager).
    # mfplat.dll is delay-loaded (below): Windows N lacks it without the
    # Media Feature Pack, and the core must load there all the same.
    mfplat mfuuid delayimp
    # abseil
    dbghelp bcrypt
    ole32 oleaut32 uuid user32 gdi32 advapi32 shell32 shlwapi version)
  # Chromium links clang's builtins (128-bit arithmetic) into every binary;
  # the static library does not carry them. clang-cl knows where its copy is.
  set(GELABBER_CLANG_BUILTINS "" CACHE FILEPATH "clang_rt.builtins library for libwebrtc's objects")
  if(NOT GELABBER_CLANG_BUILTINS AND CMAKE_CXX_COMPILER_ID STREQUAL "Clang")
    execute_process(
      COMMAND "${CMAKE_CXX_COMPILER}" /clang:-rtlib=compiler-rt /clang:-print-libgcc-file-name
      OUTPUT_VARIABLE clang_builtins OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET)
    file(TO_CMAKE_PATH "${clang_builtins}" clang_builtins)
    if(EXISTS "${clang_builtins}")
      set(GELABBER_CLANG_BUILTINS "${clang_builtins}")
    endif()
  endif()
  if(GELABBER_CLANG_BUILTINS)
    target_link_libraries(gelabber_media PRIVATE "${GELABBER_CLANG_BUILTINS}")
  endif()
  message(STATUS "clang builtins: ${GELABBER_CLANG_BUILTINS}")

  # Only the GM_API functions (__declspec(dllexport)) leave the DLL; nothing
  # else in it is declared for export, so there is no version script here.
  target_link_options(gelabber_media PRIVATE
    /DELAYLOAD:mfplat.dll
    /OPT:REF
    /OPT:ICF
    # A DLL with a static CRT needs no manifest, and without one the build
    # does not depend on a manifest tool.
    /MANIFEST:NO)
endif()

install(TARGETS gelabber_media LIBRARY DESTINATION lib RUNTIME DESTINATION bin ARCHIVE DESTINATION lib)
install(FILES include/gelabber_media.h DESTINATION include)
