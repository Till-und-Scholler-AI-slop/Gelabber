/* Hand-written config for libopus 1.6.1: float build, no DNN extras (DRED, deep PLC, OSCE), CPU
 * features taken from the compiler's own macros, so one file serves arm64, x86-64 and wasm32. */
#ifndef GAB_OPUS_CONFIG_H
#define GAB_OPUS_CONFIG_H
#define OPUS_BUILD 1
#define PACKAGE_VERSION "1.6.1"
#define ENABLE_HARDENING 1
#define FLOAT_APPROX 1
#define VAR_ARRAYS 1
#define HAVE_LRINT 1
#define HAVE_LRINTF 1
#define HAVE_STDINT_H 1
#define HAVE_STDLIB_H 1
#define HAVE_STRING_H 1
#if defined(__aarch64__) || defined(_M_ARM64)
#define OPUS_ARM_MAY_HAVE_NEON_INTR 1
#define OPUS_ARM_PRESUME_NEON_INTR 1
#define OPUS_ARM_PRESUME_AARCH64_NEON_INTR 1
#define OPUS_ARM_MAY_HAVE_NEON 1
#define OPUS_ARM_PRESUME_NEON 1
#elif defined(__x86_64__) || defined(_M_X64)
#define OPUS_X86_MAY_HAVE_SSE 1
#define OPUS_X86_MAY_HAVE_SSE2 1
#define OPUS_X86_PRESUME_SSE 1
#define OPUS_X86_PRESUME_SSE2 1
#if defined(__SSE4_1__)
#define OPUS_X86_MAY_HAVE_SSE4_1 1
#define OPUS_X86_PRESUME_SSE4_1 1
#endif
#if defined(__AVX2__)
#define OPUS_X86_MAY_HAVE_AVX2 1
#define OPUS_X86_PRESUME_AVX2 1
#endif
#endif
#endif
