/* On wasm32 the few libc names libopus uses; anywhere else the real header. */
#ifndef __wasm__
#include_next <stdio.h>
#else
#ifndef GAB_WASM_STDIO_H
#define GAB_WASM_STDIO_H
#include <stddef.h>
typedef struct FILE FILE; extern FILE *stderr;
int fprintf(FILE *f, const char *fmt, ...); int printf(const char *fmt, ...);
#endif
#endif
