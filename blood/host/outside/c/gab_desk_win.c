// Windows: what `pkg/ui` leaves to the program. See gab_desk.h.
#include <winsock2.h>
#include <windows.h>
#include <windowsx.h>
#include <commctrl.h>
#include <fcntl.h>
#include <io.h>
#include <math.h>
#include <shellapi.h>
#include <shobjidl.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wincred.h>
#include "../../../third/ui/win/dwrite_c.h"
#include "gab_desk.h"

extern void *ui_win_hwnd_for_host(uint64_t host);

#define KEYS_MOST 32
#define WM_TRAY (WM_APP + 7)
#define NAME L"Gelabber (Blood)"
#define APP_ID L"io.github.till-und-scholler-ai-slop.gelabber-blood"

typedef struct News {
    struct News *next;
    uint32_t kind;
    size_t len;
    uint8_t text[];
} News;

static SRWLOCK g_mu = SRWLOCK_INIT;
static News *g_first, **g_last = &g_first;
static SOCKET g_bell = INVALID_SOCKET;
static uint64_t g_host;

static wchar_t *wide(const uint8_t *p, size_t n) {
    int w = n ? MultiByteToWideChar(CP_UTF8, 0, (const char *)p, (int)n, NULL, 0) : 0;
    wchar_t *s = calloc((size_t)w + 1, sizeof *s);
    if (!s) abort();
    if (w) MultiByteToWideChar(CP_UTF8, 0, (const char *)p, (int)n, s, w);
    return s;
}

static void put(uint32_t kind, const void *text, size_t len) {
    News *n = malloc(sizeof *n + len);
    if (!n) return;
    *n = (News){.kind = kind, .len = len};
    if (len) memcpy(n->text, text, len);
    AcquireSRWLockExclusive(&g_mu);
    *g_last = n;
    g_last = &n->next;
    ReleaseSRWLockExclusive(&g_mu);
    if (g_bell != INVALID_SOCKET) (void)send(g_bell, "!", 1, 0);
}

uint32_t gab_desk_take(uint8_t *out, size_t cap, uint64_t *len) {
    *len = 0;
    for (;;) {
        AcquireSRWLockExclusive(&g_mu);
        News *n = g_first;
        if (n && !(g_first = n->next)) g_last = &g_first;
        ReleaseSRWLockExclusive(&g_mu);
        if (!n) return GAB_NEWS_NONE;
        uint32_t kind = n->len <= cap ? n->kind : GAB_NEWS_NONE;
        if (kind) {
            memcpy(out, n->text, n->len);
            *len = n->len;
        }
        free(n);
        if (kind) return kind;
    }
}

uint32_t gab_desk_log(const uint8_t *path, size_t len) {
    wchar_t *p = wide(path, len);
    HANDLE h = CreateFileW(p, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    free(p);
    if (h == INVALID_HANDLE_VALUE) return 0;
    SetStdHandle(STD_ERROR_HANDLE, h);
    int fd = _open_osfhandle((intptr_t)h, _O_APPEND | _O_BINARY);
    if (fd < 0) return 0;
    uint32_t ok = _dup2(fd, 2) == 0;
    return ok;
}

uint32_t gab_desk_user(void) { return 0; }

// This start gives its right to come to the front to the copy that runs already.
void gab_desk_give_way(void) { AllowSetForegroundWindow(ASFW_ANY); }

static uint32_t shell_run(const wchar_t *path, const wchar_t *line) { return (INT_PTR)ShellExecuteW(NULL, L"open", path, line, NULL, SW_SHOWNORMAL) > 32; }

uint32_t gab_desk_open(const uint8_t *path, size_t len) {
    wchar_t *p = wide(path, len);
    uint32_t ok = shell_run(p, NULL);
    free(p);
    return ok;
}

uint32_t gab_desk_run(const uint8_t *path, size_t path_len, const uint8_t *line, size_t line_len) {
    wchar_t *p = wide(path, path_len), *l = wide(line, line_len);
    uint32_t ok = shell_run(p, l);
    free(p);
    free(l);
    return ok;
}

void gab_desk_alert(const uint8_t *title, size_t title_len, const uint8_t *text, size_t text_len) {
    wchar_t *h = wide(title, title_len), *t = wide(text, text_len);
    MessageBoxW(NULL, t, h, MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
    free(h);
    free(t);
}

uint32_t gab_desk_can_hide(void) { return 1; }

uint32_t gab_desk_rests(uint64_t *ms) {
    LASTINPUTINFO last = {.cbSize = sizeof last};
    if (!GetLastInputInfo(&last)) return 0;
    // Both clocks start anew after 49 days, and the difference is right all the same.
    *ms = GetTickCount() - last.dwTime;
    return 1;
}

// WARP comes with Windows.
uint32_t gab_desk_can_draw_alone(void) { return 1; }
void gab_desk_draw_alone(void) {
    SetEnvironmentVariableW(L"BLOOD_UI_FORCE_WARP", L"1");
    _putenv_s("BLOOD_UI_FORCE_WARP", "1");
}

// ---- starting with the system ---------------------------------------------------------------------
#define RUN L"Software\\Microsoft\\Windows\\CurrentVersion\\Run"
#define APPROVED L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run"

uint32_t gab_desk_german(void) { return PRIMARYLANGID(GetUserDefaultLangID()) == LANG_GERMAN; }

uint32_t gab_desk_starts(void) {
    DWORD size = 0;
    if (RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, NULL, NULL, &size) != ERROR_SUCCESS) return 0;
    // The switch in the Task Manager: its first byte is odd when the person turned it off there.
    BYTE seen[64];
    size = sizeof seen;
    if (RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, NULL, seen, &size) == ERROR_SUCCESS && size > 0 && (seen[0] & 1)) return 2;
    return 1;
}

uint32_t gab_desk_start_with(const uint8_t *line, size_t len) {
    if (len == 0) {
        LSTATUS gone = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        return gone == ERROR_SUCCESS || gone == ERROR_FILE_NOT_FOUND;
    }
    wchar_t *l = wide(line, len);
    LSTATUS set = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ, l, (DWORD)((wcslen(l) + 1) * sizeof *l));
    free(l);
    return set == ERROR_SUCCESS;
}

// ---- tray -----------------------------------------------------------------------------------------
static HWND g_small;
static UINT g_taskbar_new;
static HICON g_icon;
static NOTIFYICONDATAW g_tray;
static bool g_shown;
static char *g_lines;
static ITaskbarList3 *g_taskbar;
static HICON g_overlay;

static HWND window(void) { return ui_win_hwnd_for_host(g_host); }

static void menu(void) {
    HMENU m = CreatePopupMenu();
    if (!m) return;
    UINT id = 0;
    for (char *at = g_lines; at && *at;) {
        char *end = strchr(at, '\n');
        size_t n = end ? (size_t)(end - at) : strlen(at);
        if (n >= 2) {
            int flags = at[0] - '0';
            wchar_t *t = wide((const uint8_t *)at + 2, n - 2);
            // An ampersand marks the key of a line, so a real one is written twice.
            wchar_t *shown = calloc(wcslen(t) * 2 + 1, sizeof *shown);
            if (!shown) abort();
            for (wchar_t *r = t, *w = shown; *r; r++) {
                *w++ = *r;
                if (*r == L'&') *w++ = *r;
            }
            AppendMenuW(m, MF_STRING | ((flags & 1) ? 0u : MF_GRAYED) | ((flags & 2) ? MF_CHECKED : 0u), ++id, shown);
            free(shown);
            free(t);
        }
        at = end ? end + 1 : NULL;
    }
    POINT p;
    GetCursorPos(&p);
    // Without both of these the menu stays open when somebody clicks elsewhere.
    SetForegroundWindow(g_small);
    int picked = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, g_small, NULL);
    PostMessageW(g_small, WM_NULL, 0, 0);
    DestroyMenu(m);
    if (picked > 0) {
        char text[16];
        put(GAB_NEWS_TRAY, text, (size_t)snprintf(text, sizeof text, "%d", picked - 1));
    }
}

// The one notice that the tray's icon can have. Windows shows it as a toast.
static char *g_notice_path, *g_notice_name;

static LRESULT CALLBACK small_proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_TRAY) {
        if (LOWORD(lp) == NIN_SELECT || LOWORD(lp) == NIN_KEYSELECT) put(GAB_NEWS_TRAY, "-1", 2);
        if (LOWORD(lp) == WM_CONTEXTMENU) menu();
        if (LOWORD(lp) == NIN_BALLOONUSERCLICK && g_notice_path) put(GAB_NEWS_NOTICE, g_notice_path, strlen(g_notice_path));
        return 0;
    }
    // The taskbar started anew and forgot everything.
    if (g_taskbar_new && msg == g_taskbar_new) {
        if (g_shown && Shell_NotifyIconW(NIM_ADD, &g_tray)) Shell_NotifyIconW(NIM_SETVERSION, &g_tray);
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static void tray_off(void) {
    if (g_shown) Shell_NotifyIconW(NIM_DELETE, &g_tray);
    g_shown = false;
}

// `rgba` with the colours as they are, not yet multiplied with alpha.
static HICON icon_of(const uint8_t *rgba, uint32_t size) {
    BITMAPV5HEADER h = {.bV5Size = sizeof h, .bV5Width = (LONG)size, .bV5Height = -(LONG)size, .bV5Planes = 1, .bV5BitCount = 32, .bV5Compression = BI_BITFIELDS, .bV5RedMask = 0x00FF0000, .bV5GreenMask = 0x0000FF00, .bV5BlueMask = 0x000000FF, .bV5AlphaMask = 0xFF000000};
    uint8_t *px = NULL;
    HBITMAP colour = CreateDIBSection(NULL, (BITMAPINFO *)&h, DIB_RGB_COLORS, (void **)&px, NULL, 0);
    HBITMAP mask = CreateBitmap((int)size, (int)size, 1, 1, NULL);
    HICON icon = NULL;
    if (colour && mask && px) {
        for (size_t i = 0; i < (size_t)size * size; i++) {
            px[i * 4] = rgba[i * 4 + 2];
            px[i * 4 + 1] = rgba[i * 4 + 1];
            px[i * 4 + 2] = rgba[i * 4];
            px[i * 4 + 3] = rgba[i * 4 + 3];
        }
        icon = CreateIconIndirect(&(ICONINFO){.fIcon = TRUE, .hbmMask = mask, .hbmColor = colour});
    }
    if (colour) DeleteObject(colour);
    if (mask) DeleteObject(mask);
    return icon;
}

uint32_t gab_desk_tray(const uint8_t *rgba, size_t rgba_len, uint32_t size, const uint8_t *tip, size_t tip_len, const uint8_t *items, size_t items_len) {
    if ((size_t)size * size * 4u != rgba_len || size == 0 || !g_small) return 0;
    char *lines = malloc(items_len + 1);
    if (!lines) return 0;
    memcpy(lines, items, items_len);
    lines[items_len] = 0;
    free(g_lines);
    g_lines = lines;
    HICON old = g_icon;
    g_icon = icon_of(rgba, size);
    g_tray = (NOTIFYICONDATAW){.cbSize = sizeof g_tray, .hWnd = g_small, .uID = 1, .uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP, .uCallbackMessage = WM_TRAY, .hIcon = g_icon, .uVersion = NOTIFYICON_VERSION_4};
    wchar_t *t = wide(tip, tip_len);
    wcsncpy(g_tray.szTip, t, sizeof g_tray.szTip / sizeof *g_tray.szTip - 1);
    free(t);
    if (g_shown) Shell_NotifyIconW(NIM_MODIFY, &g_tray);
    else if (Shell_NotifyIconW(NIM_ADD, &g_tray)) {
        Shell_NotifyIconW(NIM_SETVERSION, &g_tray);
        if (!g_shown) put(GAB_NEWS_NOTICES, "1", 1);
        g_shown = true;
        atexit(tray_off);
    }
    if (old) DestroyIcon(old);
    return g_shown;
}

// ---- notices --------------------------------------------------------------------------------------
static void balloon(const char *title, const char *text, bool quiet, HICON picture) {
    if (!g_shown) return;
    NOTIFYICONDATAW n = {.cbSize = sizeof n, .hWnd = g_small, .uID = 1, .uFlags = NIF_INFO, .dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | (quiet ? NIIF_NOSOUND : 0), .hBalloonIcon = picture ? picture : g_icon};
    wchar_t *a = wide((const uint8_t *)title, strlen(title)), *b = wide((const uint8_t *)text, strlen(text));
    if (a) wcsncpy(n.szInfoTitle, a, sizeof n.szInfoTitle / sizeof *n.szInfoTitle - 1);
    // An empty text takes the notice away.
    if (b) wcsncpy(n.szInfo, *b || !*title ? b : L" ", sizeof n.szInfo / sizeof *n.szInfo - 1);
    free(a);
    free(b);
    Shell_NotifyIconW(NIM_MODIFY, &n);
}

void gab_desk_notice(const uint8_t *lines, size_t len, const uint8_t *rgba, size_t rgba_len, uint32_t size) {
    char *all = malloc(len + 1), *l[5];
    if (!all) return;
    memcpy(all, lines, len);
    all[len] = 0;
    char *at = all;
    for (int i = 0; i < 5; i++) {
        l[i] = at;
        char *end = at ? strchr(at, '\n') : NULL;
        if (end) *end = 0;
        at = end ? end + 1 : NULL;
    }
    if (l[4]) {
        free(g_notice_name);
        free(g_notice_path);
        g_notice_name = _strdup(l[0]);
        g_notice_path = _strdup(l[1]);
        HICON picture = size && (size_t)size * size * 4u == rgba_len ? icon_of(rgba, size) : NULL;
        balloon(l[3], l[4], l[2][0] == '1', picture);
        if (picture) DestroyIcon(picture);
    }
    free(all);
}

void gab_desk_unnotice(const uint8_t *name, size_t len) {
    if (!g_notice_name || (len && (strlen(g_notice_name) != len || memcmp(g_notice_name, name, len)))) return;
    free(g_notice_name);
    free(g_notice_path);
    g_notice_name = g_notice_path = NULL;
    balloon("", "", true, NULL);
}

void gab_desk_ask_notices(void) {}
void gab_desk_call(const uint8_t *lines, size_t len) { (void)lines; (void)len; }

// ---- links, files and the window ------------------------------------------------------------------
void gab_desk_begin(int32_t bell, const uint8_t *id, size_t id_len) {
    (void)id; (void)id_len;
    g_bell = (SOCKET)bell;
    if (g_small) return;
    SetCurrentProcessExplicitAppUserModelID(APP_ID);
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    WNDCLASSW c = {.lpfnWndProc = small_proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"GelabberBloodTray"};
    RegisterClassW(&c);
    g_taskbar_new = RegisterWindowMessageW(L"TaskbarCreated");
    // Not a window of messages only, because those do not hear that the taskbar started anew.
    g_small = CreateWindowExW(WS_EX_TOOLWINDOW, c.lpszClassName, L"", WS_POPUP, 0, 0, 0, 0, NULL, NULL, c.hInstance, NULL);
}

static float scale_of(HWND w) { return (float)(w ? GetDpiForWindow(w) : GetDpiForSystem()) / 96.0f; }

static LRESULT CALLBACK window_proc(HWND w, UINT msg, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR data) {
    (void)data;
    if (msg == WM_NCDESTROY) RemoveWindowSubclass(w, window_proc, id);
    if (msg != WM_DROPFILES) return DefSubclassProc(w, msg, wp, lp);
    HDROP drop = (HDROP)wp;
    POINT p = {0};
    DragQueryPoint(drop, &p);
    float s = scale_of(w);
    size_t cap = 65536, n = (size_t)snprintf(NULL, 0, "%.0f\t%.0f", (double)p.x / s, (double)p.y / s);
    char *text = malloc(cap);
    if (text) {
        snprintf(text, cap, "%.0f\t%.0f", (double)p.x / s, (double)p.y / s);
        UINT count = DragQueryFileW(drop, 0xFFFFFFFF, NULL, 0);
        for (UINT i = 0; i < count; i++) {
            wchar_t path[4096];
            if (!DragQueryFileW(drop, i, path, 4096) || n + 1 >= cap) continue;
            int got = WideCharToMultiByte(CP_UTF8, 0, path, -1, text + n + 1, (int)(cap - n - 1), NULL, NULL);
            if (got <= 1) continue;
            text[n] = '\n';
            n += (size_t)got;
        }
        put(GAB_NEWS_DROP, text, n);
        free(text);
    }
    DragFinish(drop);
    return 0;
}

void gab_desk_attach(uint64_t host) {
    g_host = host;
    HWND w = window();
    if (!w) return;
    SetWindowSubclass(w, window_proc, 1, 0);
    DragAcceptFiles(w, TRUE);
}

void gab_desk_flash(void) {
    HWND w = window();
    if (w) FlashWindowEx(&(FLASHWINFO){.cbSize = sizeof(FLASHWINFO), .hwnd = w, .dwFlags = FLASHW_TRAY | FLASHW_TIMERNOFG, .uCount = 3});
}

// The toolkit does the shapes here, and sets one again with every move.
void gab_desk_point(uint32_t kind) { if (kind == GAB_NO_POINTER) SetCursor(NULL); }

void gab_desk_raise(void) {
    HWND w = window();
    if (!w) return;
    ShowWindow(w, IsIconic(w) ? SW_RESTORE : SW_SHOW);
    SetForegroundWindow(w);
}

uint32_t gab_desk_full(void) {
    HWND w = window();
    return !w ? 0 : (GetWindowLongPtrW(w, GWL_STYLE) & WS_CAPTION) == WS_CAPTION ? 1 : 2;
}

uint32_t gab_desk_light(uint32_t on, const uint8_t *reason, size_t len) {
    (void)reason; (void)len;
    return SetThreadExecutionState(ES_CONTINUOUS | (on ? ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED : 0)) != 0;
}

// The whole window as the system keeps it, and its inside in points, because a program sizes that.
uint32_t gab_desk_place(float *out, size_t n) {
    HWND w = window();
    WINDOWPLACEMENT p = {.length = sizeof p};
    RECT all, in;
    if (n < 5 || !w || !GetWindowPlacement(w, &p) || IsIconic(w) || !GetWindowRect(w, &all) || !GetClientRect(w, &in)) return 0;
    float first = scale_of(NULL), own = scale_of(w);
    RECT r = p.rcNormalPosition;
    LONG edge_w = (all.right - all.left) - in.right, edge_h = (all.bottom - all.top) - in.bottom;
    out[0] = (float)r.left / first;
    out[1] = (float)r.top / first;
    out[2] = (float)(r.right - r.left - edge_w) / own;
    out[3] = (float)(r.bottom - r.top - edge_h) / own;
    out[4] = p.showCmd == SW_SHOWMAXIMIZED ? 1.0f : 0.0f;
    return 5;
}

void gab_desk_move(float x, float y, float width, float height, uint32_t maximised) {
    HWND w = window();
    if (!w) return;
    float first = scale_of(NULL);
    // First to the screen, because only there it has the size of that screen's points.
    SetWindowPos(w, NULL, (int)lroundf(x * first), (int)lroundf(y * first), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    RECT all, in;
    if (GetWindowRect(w, &all) && GetClientRect(w, &in)) {
        float own = scale_of(w);
        SetWindowPos(w, NULL, 0, 0, (int)lroundf(width * own) + (all.right - all.left) - in.right, (int)lroundf(height * own) + (all.bottom - all.top) - in.bottom, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    if (maximised && IsWindowVisible(w)) ShowWindow(w, SW_MAXIMIZE);
}

typedef struct {
    float *out;
    size_t cap, at;
    float scale;
} Screens;

static BOOL CALLBACK screen(HMONITOR m, HDC dc, RECT *r, LPARAM data) {
    (void)dc; (void)r;
    Screens *s = (Screens *)data;
    MONITORINFO i = {.cbSize = sizeof i};
    if (s->at + 4 > s->cap || !GetMonitorInfoW(m, &i)) return TRUE;
    s->out[s->at++] = (float)i.rcWork.left / s->scale;
    s->out[s->at++] = (float)i.rcWork.top / s->scale;
    s->out[s->at++] = (float)(i.rcWork.right - i.rcWork.left) / s->scale;
    s->out[s->at++] = (float)(i.rcWork.bottom - i.rcWork.top) / s->scale;
    return TRUE;
}

uint32_t gab_desk_screens(float *out, size_t n) {
    Screens s = {out, n, 0, scale_of(NULL)};
    EnumDisplayMonitors(NULL, NULL, screen, (LPARAM)&s);
    return (uint32_t)s.at;
}

void gab_desk_icon(const uint8_t *rgba, size_t rgba_len, uint32_t size) {
    static HICON shown;
    HWND w = window();
    if (!w || (size_t)size * size * 4u != rgba_len || size == 0) return;
    HICON icon = icon_of(rgba, size);
    if (!icon) return;
    SendMessageW(w, WM_SETICON, ICON_BIG, (LPARAM)icon);
    SendMessageW(w, WM_SETICON, ICON_SMALL, (LPARAM)icon);
    if (shown) DestroyIcon(shown);
    shown = icon;
}

// A round red mark with the number, drawn large and scaled down by the taskbar.
void gab_desk_badge(const uint8_t *text, size_t len) {
    HWND w = window();
    if (!w) return;
    if (!g_taskbar) {
        if (FAILED(CoCreateInstance(&CLSID_TaskbarList, NULL, CLSCTX_INPROC_SERVER, &IID_ITaskbarList3, (void **)&g_taskbar))) {
            g_taskbar = NULL;
            return;
        }
        g_taskbar->lpVtbl->HrInit(g_taskbar);
    }
    HICON icon = NULL;
    wchar_t *t = wide(text, len);
    if (len) {
        enum { S = 32 };
        BITMAPINFO h = {.bmiHeader = {.biSize = sizeof(BITMAPINFOHEADER), .biWidth = S, .biHeight = -S, .biPlanes = 1, .biBitCount = 32}};
        uint8_t *px = NULL, rgba[S * S * 4];
        HDC dc = CreateCompatibleDC(NULL);
        HBITMAP bmp = CreateDIBSection(NULL, &h, DIB_RGB_COLORS, (void **)&px, NULL, 0);
        if (dc && bmp && px) {
            HGDIOBJ old = SelectObject(dc, bmp);
            HFONT font = CreateFontW(len > 2 ? -15 : -22, 0, 0, 0, FW_BOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, ANTIALIASED_QUALITY, 0, L"Segoe UI");
            HGDIOBJ old_font = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, RGB(255, 255, 255));
            DrawTextW(dc, t, -1, &(RECT){0, 0, S, S}, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            GdiFlush();
            for (int i = 0; i < S * S; i++) {
                float dx = (float)(i % S) - 15.5f, dy = (float)(i / S) - 15.5f, in = 16.0f - sqrtf(dx * dx + dy * dy);
                int ink = px[i * 4 + 1];
                rgba[i * 4] = (uint8_t)(218 + (255 - 218) * ink / 255);
                rgba[i * 4 + 1] = (uint8_t)(55 + (255 - 55) * ink / 255);
                rgba[i * 4 + 2] = (uint8_t)(60 + (255 - 60) * ink / 255);
                rgba[i * 4 + 3] = (uint8_t)(255.0f * fminf(1.0f, fmaxf(0.0f, in)));
            }
            SelectObject(dc, old_font);
            SelectObject(dc, old);
            DeleteObject(font);
            icon = icon_of(rgba, S);
        }
        if (bmp) DeleteObject(bmp);
        if (dc) DeleteDC(dc);
    }
    g_taskbar->lpVtbl->SetOverlayIcon(g_taskbar, w, icon, t);
    if (g_overlay) DestroyIcon(g_overlay);
    g_overlay = icon;
    free(t);
}

// ---- passwords ------------------------------------------------------------------------------------
static wchar_t *target_of(const uint8_t *name, size_t len) {
    wchar_t *n = wide(name, len);
    size_t cap = wcslen(n) + 32;
    wchar_t *t = calloc(cap, sizeof *t);
    if (!t) abort();
    swprintf(t, cap, L"%ls/%ls", NAME, n);
    free(n);
    return t;
}

int32_t gab_desk_secret_get(const uint8_t *name, size_t name_len, uint8_t *out, size_t cap, uint64_t *len) {
    *len = 0;
    wchar_t *t = target_of(name, name_len);
    CREDENTIALW *c = NULL;
    BOOL ok = CredReadW(t, CRED_TYPE_GENERIC, 0, &c);
    DWORD why = ok ? 0 : GetLastError();
    free(t);
    if (!ok) return why == ERROR_NOT_FOUND ? 0 : -1;
    int32_t how = -1;
    if (c->CredentialBlobSize <= cap) {
        memcpy(out, c->CredentialBlob, c->CredentialBlobSize);
        *len = c->CredentialBlobSize;
        how = 1;
    }
    CredFree(c);
    return how;
}

int32_t gab_desk_secret_set(const uint8_t *name, size_t name_len, const uint8_t *secret, size_t secret_len) {
    if (secret_len > CRED_MAX_CREDENTIAL_BLOB_SIZE) return -1;
    wchar_t *t = target_of(name, name_len);
    BOOL ok;
    if (secret_len == 0) ok = CredDeleteW(t, CRED_TYPE_GENERIC, 0) || GetLastError() == ERROR_NOT_FOUND;
    else ok = CredWriteW(&(CREDENTIALW){.Type = CRED_TYPE_GENERIC, .TargetName = t, .CredentialBlobSize = (DWORD)secret_len, .CredentialBlob = (BYTE *)secret, .Persist = CRED_PERSIST_LOCAL_MACHINE}, 0);
    free(t);
    return ok ? 1 : -1;
}

// ---- keys -----------------------------------------------------------------------------------------
// Hooks see a key go up as well and take it from nobody. They only exist while there are keys to watch.
#define WHATEVER 16u
#define BUTTONS 0x401
typedef struct {
    char act[64];
    uint32_t mods;
    int code;
    bool down;
} Key;

static Key g_keys[KEYS_MOST];
static size_t g_key_count;
static bool g_listens;
static SRWLOCK g_keys_mu = SRWLOCK_INIT;
static DWORD g_hook_thread;
static bool g_hooked;

static bool held(int vk) { return GetAsyncKeyState(vk) < 0; }

static uint32_t mods_now(void) {
    return (held(VK_CONTROL) ? 1u : 0u) | (held(VK_SHIFT) ? 2u : 0u) | (held(VK_MENU) ? 4u : 0u) | (held(VK_LWIN) || held(VK_RWIN) ? 8u : 0u);
}

static void say_key(const Key *k, bool down) {
    char text[72];
    put(GAB_NEWS_KEY, text, (size_t)snprintf(text, sizeof text, "%d\t%s", down ? 1 : 0, k->act));
}

// Told while the keyboard belongs to a window of ours. `vk` is 0 for a button.
static void say_press(int code, DWORD vk, uint32_t mods, bool down) {
    static bool pressed[0x500];
    if (code < 0 || code >= 0x500 || pressed[code] == down) return;
    DWORD of = 0, thread = GetWindowThreadProcessId(GetForegroundWindow(), &of);
    if (down && of != GetCurrentProcessId()) return;
    pressed[code] = down;
    wchar_t w[2] = {0};
    char sign[8] = {0};
    // The top bit marks a key that waits for the next one.
    if (vk) w[0] = (wchar_t)(MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, GetKeyboardLayout(thread)) & 0xFFFF);
    if (w[0] > 32 && w[0] != 127) {
        CharLowerW(w);
        WideCharToMultiByte(CP_UTF8, 0, w, 1, sign, sizeof sign - 1, NULL, NULL);
    }
    char text[48];
    put(GAB_NEWS_PRESS, text, (size_t)snprintf(text, sizeof text, "%d\t%u\t%d\t%s", down ? 1 : 0, mods, code, sign));
}

static void key(int code, DWORD vk, bool down, bool alt_gr) {
    uint32_t mods = mods_now();
    bool writes = held(VK_RMENU);
    AcquireSRWLockExclusive(&g_keys_mu);
    for (size_t i = 0; i < g_key_count; i++) {
        Key *k = &g_keys[i];
        // A key that repeats says nothing new, and it comes up even if the others were let go first. With Alt Gr,
        // which holds Ctrl and Alt, somebody writes.
        if (k->code != code || k->down == down) continue;
        if (down && !(k->mods & WHATEVER) && (k->mods != mods || (writes && (mods & 5u)))) continue;
        k->down = down;
        say_key(k, down);
    }
    bool listens = g_listens;
    ReleaseSRWLockExclusive(&g_keys_mu);
    if (listens) say_press(code, vk, mods | (alt_gr ? 16u : 0u), down);
}

// Modifiers, function keys and Pause by the virtual key, which tells them apart; the others by their place.
static int code_of(const KBDLLHOOKSTRUCT *k) {
    DWORD v = k->vkCode;
    if ((v >= VK_F1 && v <= VK_F24) || (v >= VK_LSHIFT && v <= VK_RMENU) || v == VK_PAUSE || v == VK_LWIN || v == VK_RWIN) return (int)(0x200 | v);
    if (k->scanCode) return (int)((k->scanCode & 0xFF) | ((k->flags & LLKHF_EXTENDED) ? 0x100 : 0));
    // Another program pressed it and named no place.
    UINT s = MapVirtualKeyW(v, MAPVK_VK_TO_VSC_EX);
    return s ? (int)((s & 0xFF) | ((s >> 8) ? 0x100 : 0)) : -1;
}

static LRESULT CALLBACK on_key(int n, WPARAM wp, LPARAM lp) {
    static bool alt_gr;
    if (n == HC_ACTION) {
        const KBDLLHOOKSTRUCT *k = (const KBDLLHOOKSTRUCT *)lp;
        bool down = wp == WM_KEYDOWN || wp == WM_SYSKEYDOWN;
        // Windows makes up a left Ctrl with this place just before Alt Gr.
        if (k->scanCode == 0x21D) alt_gr = down;
        else key(code_of(k), k->vkCode, down, alt_gr && (k->vkCode == VK_RMENU || held(VK_RMENU)));
    }
    return CallNextHookEx(NULL, n, wp, lp);
}

static LRESULT CALLBACK on_mouse(int n, WPARAM wp, LPARAM lp) {
    if (n == HC_ACTION && (wp == WM_XBUTTONDOWN || wp == WM_XBUTTONUP)) key(HIWORD(((const MSLLHOOKSTRUCT *)lp)->mouseData) == XBUTTON1 ? BUTTONS : BUTTONS + 1, 0, wp == WM_XBUTTONDOWN, false);
    return CallNextHookEx(NULL, n, wp, lp);
}

static DWORD WINAPI hooks(void *ready) {
    MSG m;
    PeekMessageW(&m, NULL, WM_USER, WM_USER, PM_NOREMOVE);
    HHOOK k = SetWindowsHookExW(WH_KEYBOARD_LL, on_key, GetModuleHandleW(NULL), 0);
    HHOOK p = SetWindowsHookExW(WH_MOUSE_LL, on_mouse, GetModuleHandleW(NULL), 0);
    g_hooked = k && p;
    SetEvent((HANDLE)ready);
    while (GetMessageW(&m, NULL, 0, 0) > 0) {}
    if (k) UnhookWindowsHookEx(k);
    if (p) UnhookWindowsHookEx(p);
    return 0;
}

// Without the hooks no key works.
static bool follow(void) {
    bool wanted = g_key_count > 0 || g_listens;
    if (wanted && !g_hook_thread) {
        HANDLE ready = CreateEventW(NULL, TRUE, FALSE, NULL);
        HANDLE t = ready ? CreateThread(NULL, 0, hooks, ready, 0, &g_hook_thread) : NULL;
        g_hooked = false;
        if (!t) return false;
        // The thread rings `ready` once, so it is closed only when that is over.
        if (WaitForSingleObject(ready, 2000) == WAIT_OBJECT_0) CloseHandle(ready);
        CloseHandle(t);
    } else if (!wanted && g_hook_thread) {
        PostThreadMessageW(g_hook_thread, WM_QUIT, 0, 0);
        g_hook_thread = 0;
    }
    return g_hooked;
}

void gab_desk_listen(uint32_t on) {
    AcquireSRWLockExclusive(&g_keys_mu);
    g_listens = on;
    ReleaseSRWLockExclusive(&g_keys_mu);
    (void)follow();
}

uint32_t gab_desk_keys(const uint8_t *lines, size_t len, uint8_t *out, size_t cap) {
    uint32_t n = 0;
    AcquireSRWLockExclusive(&g_keys_mu);
    // A key that is held while the list changes would stay down forever.
    for (size_t i = 0; i < g_key_count; i++) if (g_keys[i].down) say_key(&g_keys[i], false);
    g_key_count = 0;
    for (size_t at = 0; at < len && n < cap;) {
        size_t end = at;
        while (end < len && lines[end] != '\n') end++;
        char line[128] = {0};
        memcpy(line, lines + at, end - at < sizeof line - 1 ? end - at : sizeof line - 1);
        at = end + 1;
        char *mods = strchr(line, '\t'), *code = mods ? strchr(mods + 1, '\t') : NULL;
        if (!code) continue;
        *mods = 0;
        Key k = {.mods = (uint32_t)atoi(mods + 1), .code = atoi(code + 1)};
        strncpy(k.act, line, sizeof k.act - 1);
        bool works = k.code > 0 && g_key_count < KEYS_MOST;
        if (works) g_keys[g_key_count++] = k;
        out[n++] = works ? '1' : '3';
    }
    ReleaseSRWLockExclusive(&g_keys_mu);
    if (!follow()) for (uint32_t i = 0; i < n; i++) out[i] = '3';
    return n;
}

uint32_t gab_desk_emoji(const uint8_t *text, size_t len, uint32_t size, uint8_t *out, size_t cap) {
    (void)text; (void)len; (void)size; (void)out; (void)cap;
    return 0;
}

// `dwrite_c.h` leaves these two open: slots 15 and 18 of the factory, and slot 60 of a text layout.
typedef HRESULT (STDMETHODCALLTYPE *MakeFormat)(IDWriteFactory3 *f, const wchar_t *family, void *all, int weight, int style, int stretch, float size, const wchar_t *locale, IUnknown **out);
typedef HRESULT (STDMETHODCALLTYPE *MakeLayout)(IDWriteFactory3 *f, const wchar_t *text, UINT32 len, IUnknown *format, float w, float h, IUnknown **out);
typedef struct { float left, top, width, width_with_spaces, height, layout_width, layout_height; UINT32 depth, lines; } Extent;
typedef HRESULT (STDMETHODCALLTYPE *AskExtent)(IUnknown *layout, Extent *out);

// The width of `text` in the emoji font, or 0 when the font lacks a part of it.
static float emoji_width(IDWriteFactory3 *f, IDWriteFont *font, IUnknown *format, const wchar_t *text) {
    UINT32 n = (UINT32)wcslen(text);
    for (UINT32 i = 0; i < n; i++) {
        UINT32 c = text[i];
        if (IS_HIGH_SURROGATE(text[i]) && i + 1 < n) c = 0x10000 + ((c - 0xD800) << 10) + ((UINT32)text[++i] - 0xDC00);
        BOOL has = FALSE;
        // Neither the joiner nor the sign for colour is a picture. Of flags, Windows only has the letters.
        if (c == 0x200D || c == 0xFE0F) continue;
        if ((c >= 0x1F1E6 && c <= 0x1F1FF) || FAILED(font->lpVtbl->HasCharacter(font, c, &has)) || !has) return 0;
    }
    IUnknown *layout = NULL;
    Extent e = {0};
    if (FAILED(((MakeLayout)f->lpVtbl->slot18_CreateTextLayout)(f, text, n, format, 10000, 1000, &layout))) return 0;
    HRESULT ok = ((AskExtent)((void **)layout->lpVtbl)[60])(layout, &e);
    layout->lpVtbl->Release(layout);
    return SUCCEEDED(ok) ? e.width : 0;
}

uint32_t gab_desk_draws(const uint8_t *text, size_t len) {
    static const wchar_t name[] = L"Segoe UI Emoji";
    static IDWriteFactory3 *f;
    static IDWriteFont *font;
    static IUnknown *format;
    static bool tried;
    static float one;
    if (!tried) {
        tried = true;
        IDWriteFontCollection *all = NULL;
        IDWriteFontFamily *family = NULL;
        UINT32 at = 0;
        BOOL there = FALSE;
        if (SUCCEEDED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &UI_IID_IDWriteFactory3, (IUnknown **)&f)) &&
            SUCCEEDED(f->lpVtbl->GetSystemFontCollection(f, &all, FALSE)) &&
            SUCCEEDED(all->lpVtbl->FindFamilyName(all, name, &at, &there)) && there &&
            SUCCEEDED(all->lpVtbl->GetFontFamily(all, at, &family)) &&
            SUCCEEDED(family->lpVtbl->GetFirstMatchingFont(family, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, &font)) &&
            SUCCEEDED(((MakeFormat)f->lpVtbl->slot15_CreateTextFormat)(f, name, NULL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 20, L"", &format)))
            one = emoji_width(f, font, format, L"\xD83D\xDE00");
        if (family) family->lpVtbl->Release(family);
        if (all) all->lpVtbl->Release(all);
    }
    if (one <= 0) return 0;
    wchar_t *w = wide(text, len);
    float is = emoji_width(f, font, format, w);
    free(w);
    return is > 0 && is < 1.5f * one;
}
