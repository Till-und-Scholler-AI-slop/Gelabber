/* What the files for Windows share. */
#ifndef GAB_WIN_H
#define GAB_WIN_H
#include "gab_common.h"
#include <objbase.h>
/* What follows brings the numbers of its interfaces with it. */
#include <initguid.h>
#define DROP(p) do { if (p) { IUnknown_Release((IUnknown *)(p)); (p) = NULL; } } while (0)
/* Cut off after a whole character where it is too long. */
void gab_utf8(const WCHAR *from, char *to, int cap);
/* The number of a text by which Windows names a device, the same as long as the program runs, and the text of a number. */
uint32_t gab_name_put(const WCHAR *name);
const WCHAR *gab_name_get(uint32_t id);
/* Every thread that uses COM says so once. */
void gab_com(void);
/* The program that a process runs, as in `gab_program`. False where Windows does not say, and for our own. */
bool gab_program_of(uint32_t process, char *app, size_t app_cap, char *name, size_t name_cap);
#endif
