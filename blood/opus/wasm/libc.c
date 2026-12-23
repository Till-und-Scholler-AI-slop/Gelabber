/* What libopus calls on a fatal assertion (ENABLE_HARDENING). Empty except on wasm32. */
#ifdef __wasm__
#include <stdio.h>
#include <stdlib.h>
FILE *stderr;
int fprintf(FILE *f, const char *fmt, ...) { (void)f; (void)fmt; return 0; }
void abort(void) { __builtin_trap(); }
#endif
