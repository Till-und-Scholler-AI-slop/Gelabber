/* On wasm32 the few libc names libopus uses; anywhere else the real header. */
#ifndef __wasm__
#include_next <stdlib.h>
#else
#ifndef GAB_WASM_STDLIB_H
#define GAB_WASM_STDLIB_H
#include <stddef.h>
void *malloc(size_t n); void free(void *p); void *realloc(void *p, size_t n); void *calloc(size_t n, size_t m);
_Noreturn void abort(void);
static inline int abs(int x) { return x < 0 ? -x : x; }
#endif
#endif
