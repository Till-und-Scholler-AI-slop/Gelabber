/* On wasm32 the few libc names libopus uses; anywhere else the real header. */
#ifndef __wasm__
#include_next <string.h>
#else
#ifndef GAB_WASM_STRING_H
#define GAB_WASM_STRING_H
#include <stddef.h>
void *memcpy(void *restrict d, const void *restrict s, size_t n); void *memmove(void *d, const void *s, size_t n);
void *memset(void *d, int c, size_t n); size_t strlen(const char *s); int strcmp(const char *a, const char *b); int strncmp(const char *a, const char *b, size_t n);
#endif
#endif
