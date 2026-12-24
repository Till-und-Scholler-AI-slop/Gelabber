#include "gab_win.h"
#include <stdio.h>
#include <tlhelp32.h>
#include <winver.h>

void gab_utf8(const WCHAR *from, char *to, int cap) {
    int n = from ? WideCharToMultiByte(CP_UTF8, 0, from, -1, to, cap, NULL, NULL) : 0; if (n > 0) return;
    char all[1024]; to[0] = 0; if (!from || !WideCharToMultiByte(CP_UTF8, 0, from, -1, all, sizeof all, NULL, NULL)) return;
    n = cap - 1; while (n && ((uint8_t)all[n] & 0xc0) == 0x80) n--;
    memcpy(to, all, (size_t)n); to[n] = 0;
}

#define NAMES 256
static gab_lock lock = GAB_LOCK_INIT; static WCHAR *names[NAMES]; static uint32_t named;
uint32_t gab_name_put(const WCHAR *name) {
    gab_lock_take(&lock); uint32_t id = 0;
    for (uint32_t i = 0; i < named && !id; i++) if (!wcscmp(names[i], name)) id = i + 1;
    if (!id && named < NAMES && (names[named] = _wcsdup(name))) id = ++named;
    gab_lock_give(&lock); return id;
}
const WCHAR *gab_name_get(uint32_t id) { gab_lock_take(&lock); const WCHAR *n = id && id <= named ? names[id - 1] : NULL; gab_lock_give(&lock); return n; }
void gab_com(void) { static _Thread_local bool done; if (!done) CoInitializeEx(NULL, COINIT_MULTITHREADED); done = true; }

/* What the file says that it is. */
static bool described(const WCHAR *path, char *out, int cap) {
    DWORD none, n = GetFileVersionInfoSizeW(path, &none); void *all = n ? malloc(n) : NULL; bool ok = false; struct { WORD language, page; } *of = NULL; UINT len = 0; WCHAR key[64], *text = NULL;
    if (all && GetFileVersionInfoW(path, 0, n, all) && VerQueryValueW(all, L"\\VarFileInfo\\Translation", (void **)&of, &len) && len >= sizeof *of) {
        swprintf(key, 64, L"\\StringFileInfo\\%04x%04x\\FileDescription", of->language, of->page);
        if (VerQueryValueW(all, key, (void **)&text, &len) && text && text[0]) { gab_utf8(text, out, cap); ok = out[0] != 0; }
    }
    free(all); return ok;
}
bool gab_program_of(uint32_t process, char *app, size_t app_cap, char *name, size_t name_cap) {
    app[0] = name[0] = 0; if (process == GetCurrentProcessId()) return false;
    WCHAR path[1024]; DWORD n = 1024; HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, process); if (!h) return false;
    bool ok = QueryFullProcessImageNameW(h, 0, path, &n); CloseHandle(h); if (!ok) return false;
    WCHAR *file = wcsrchr(path, L'\\'), exe[256]; wcsncpy(exe, file ? file + 1 : path, 255); exe[255] = 0; CharLowerBuffW(exe, (DWORD)wcslen(exe)); gab_utf8(exe, app, (int)app_cap);
    if (!described(path, name, (int)name_cap)) { WCHAR *dot; wcsncpy(exe, file ? file + 1 : path, 255); if ((dot = wcsrchr(exe, L'.')) && dot != exe) *dot = 0; gab_utf8(exe, name, (int)name_cap); }
    return app[0] != 0;
}
