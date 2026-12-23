/* On wasm32 the few libc names libopus uses; anywhere else the real header. */
#ifndef __wasm__
#include_next <math.h>
#else
#ifndef GAB_WASM_MATH_H
#define GAB_WASM_MATH_H
#define M_PI 3.14159265358979323846
static inline double fabs(double x) { return __builtin_fabs(x); }
static inline float fabsf(float x) { return __builtin_fabsf(x); }
static inline double sqrt(double x) { return __builtin_sqrt(x); }
static inline float sqrtf(float x) { return __builtin_sqrtf(x); }
static inline double floor(double x) { return __builtin_floor(x); }
static inline long lrint(double x) { return (long)__builtin_rint(x); }
static inline long lrintf(float x) { return (long)__builtin_rintf(x); }
double sin(double x); double cos(double x); double atan(double x); double atan2(double y, double x);
double exp(double x); double log(double x); double log10(double x); double pow(double x, double y); double acos(double x);
static inline int isnan(double x) { return x != x; }
#endif
#endif
