/* Stands in for the program where an emulator cannot run it, because it needs AVX2: it makes the folder of the settings
 * and stays. The installer cannot tell the two apart. */
#include <windows.h>
#include <stdio.h>

int WINAPI WinMain(HINSTANCE a, HINSTANCE b, LPSTR c, int d) {
    char path[MAX_PATH];
    (void)a; (void)b; (void)c; (void)d;
    snprintf(path, sizeof path, "%s\\gelabber-blood", getenv("APPDATA"));
    CreateDirectoryA(path, NULL);
    strcat(path, "\\private");
    CreateDirectoryA(path, NULL);
    Sleep(INFINITE);
    return 0;
}
