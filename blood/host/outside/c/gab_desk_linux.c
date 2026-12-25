// Linux: what `pkg/ui` leaves to the program, as far as it is not on the bus. See gab_desk.h.
#define _GNU_SOURCE
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <math.h>
#include <pthread.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#if __has_include(<xcb/xcb.h>) && __has_include(<xcb/randr.h>)
#define HAS_X11 1
#include <xcb/randr.h>
#include <xcb/xcb.h>
#include <xcb/xcbext.h>
#endif
#include "gab_desk.h"

extern char **environ;
extern void blood_linux_app_id(const char *id);
extern void blood_linux_hand(void (*f)(uint32_t code, uint32_t down, uint32_t mods, uint32_t sign));
extern uint32_t blood_linux_x11_window(uint64_t host, void **connection, float *scale);

static uint64_t g_host;
static int32_t g_bell = -1;

static char *text_of(const uint8_t *p, size_t n) {
    char *s = malloc(n + 1);
    if (!s) abort();
    if (n) memcpy(s, p, n);
    s[n] = 0;
    return s;
}

uint32_t gab_desk_log(const uint8_t *path, size_t len) {
    char *p = text_of(path, len);
    int fd = open(p, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    free(p);
    if (fd < 0) return 0;
    uint32_t ok = dup2(fd, STDERR_FILENO) >= 0;
    close(fd);
    return ok;
}

uint32_t gab_desk_user(void) { return getuid(); }

// A file does this here, see `start.blood`.
uint32_t gab_desk_starts(void) { return 0; }
uint32_t gab_desk_start_with(const uint8_t *line, size_t len) {
    (void)line; (void)len;
    return 0;
}
void gab_desk_give_way(void) {}
uint32_t gab_desk_german(void) { return 0; }

// Runs a program without a shell and says how it ended, or -1 when it did not start.
static int spawn(char *const argv[]) {
    posix_spawnattr_t a;
    posix_spawnattr_init(&a);
    sigset_t def;
    sigemptyset(&def);
    sigaddset(&def, SIGPIPE);
    posix_spawnattr_setsigdefault(&a, &def);
    posix_spawnattr_setpgroup(&a, 0);
    posix_spawnattr_setflags(&a, POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETPGROUP);
    posix_spawn_file_actions_t f;
    posix_spawn_file_actions_init(&f);
    posix_spawn_file_actions_addopen(&f, STDIN_FILENO, "/dev/null", O_RDONLY, 0);
    posix_spawn_file_actions_addopen(&f, STDOUT_FILENO, "/dev/null", O_WRONLY, 0);
    pid_t pid = 0;
    int bad = posix_spawnp(&pid, argv[0], &f, &a, argv, environ);
    posix_spawn_file_actions_destroy(&f);
    posix_spawnattr_destroy(&a);
    if (bad) return -1;
    int status = 0;
    while (waitpid(pid, &status, 0) < 0) if (errno != EINTR) return -1;
    return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}

// What xdg-open could not open, until the window takes it.
#define UNOPENED 8u
static pthread_mutex_t g_opens = PTHREAD_MUTEX_INITIALIZER;
static char *g_unopened[UNOPENED];

typedef struct { pid_t pid; char *what; } Opening;

static time_t seconds(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec;
}

// Some desktops start the program from xdg-open and wait for its end. An end after minutes is the person's.
static void *watch_opening(void *arg) {
    Opening *o = arg;
    time_t from = seconds();
    int status = 0;
    pid_t got;
    while ((got = waitpid(o->pid, &status, 0)) < 0 && errno == EINTR) {}
    bool lost = got == o->pid && !(WIFEXITED(status) && WEXITSTATUS(status) == 0) && seconds() - from < 10;
    pthread_mutex_lock(&g_opens);
    for (uint32_t i = 0; lost && i < UNOPENED; i++) {
        if (g_unopened[i]) continue;
        g_unopened[i] = o->what;
        o->what = NULL;
        break;
    }
    pthread_mutex_unlock(&g_opens);
    if (lost && g_bell >= 0) (void)send(g_bell, "!", 1, MSG_DONTWAIT | MSG_NOSIGNAL);
    free(o->what);
    free(o);
    return NULL;
}

uint32_t gab_desk_open(const uint8_t *path, size_t len) {
    const char *dirs = getenv("PATH");
    char *list = strdup(dirs ? dirs : "/usr/bin:/bin"), *at = NULL;
    char tool[4096] = "";
    for (char *d = strtok_r(list, ":", &at); d; d = strtok_r(NULL, ":", &at)) {
        snprintf(tool, sizeof tool, "%s/xdg-open", d);
        if (access(tool, X_OK) == 0) break;
        tool[0] = 0;
    }
    free(list);
    if (!tool[0]) return 0;
    char *p = text_of(path, len);
    pid_t pid = fork();
    if (pid == 0) {
        setsid();
        signal(SIGPIPE, SIG_DFL);
        int null = open("/dev/null", O_RDWR);
        if (null >= 0) { dup2(null, STDIN_FILENO); dup2(null, STDOUT_FILENO); }
        execl(tool, tool, p, (char *)NULL);
        _exit(127);
    }
    if (pid < 0) { free(p); return 0; }
    Opening *o = malloc(sizeof *o);
    if (!o) abort();
    *o = (Opening){.pid = pid, .what = p};
    pthread_t t;
    if (pthread_create(&t, NULL, watch_opening, o) == 0) pthread_detach(t);
    else { free(p); free(o); }
    return 1;
}

// New versions come through the package manager or an archive.
uint32_t gab_desk_run(const uint8_t *path, size_t path_len, const uint8_t *line, size_t line_len) {
    (void)path; (void)path_len; (void)line; (void)line_len;
    return 0;
}

void gab_desk_alert(const uint8_t *title, size_t title_len, const uint8_t *text, size_t text_len) {
    char *h = text_of(title, title_len), *t = text_of(text, text_len);
    fprintf(stderr, "%s: %s\n", h, t);
    char *zenity[] = {"zenity", "--error", "--no-markup", "--title", h, "--text", t, NULL};
    char *kdialog[] = {"kdialog", "--title", h, "--error", t, NULL};
    char *xmessage[] = {"xmessage", "-center", t, NULL};
    // 0 and 1 are the person's own ways to close it.
    int how = spawn(zenity);
    if (how != 0 && how != 1) how = spawn(kdialog);
    if (how != 0 && how != 1) spawn(xmessage);
    free(h);
    free(t);
}

// `pkg/ui` takes Wayland when it is there, and no Wayland program can bring its window back by itself.
uint32_t gab_desk_can_hide(void) {
    const char *w = getenv("WAYLAND_DISPLAY"), *x = getenv("DISPLAY");
    return !(w && *w) && x && *x;
}

// The Vulkan driver of Mesa that draws with the processor.
static bool lavapipe(char *out, size_t cap) {
    static const char *const places[] = {"/etc/vulkan/icd.d", "/usr/share/vulkan/icd.d", "/usr/local/share/vulkan/icd.d", "/usr/lib/x86_64-linux-gnu/GL/vulkan/icd.d", "/usr/lib/aarch64-linux-gnu/GL/vulkan/icd.d"};
    for (size_t i = 0; i < sizeof places / sizeof *places; i++) {
        DIR *d = opendir(places[i]);
        if (!d) continue;
        for (struct dirent *e; (e = readdir(d));) {
            if (strncmp(e->d_name, "lvp_icd", 7) != 0 || strstr(e->d_name, "i686")) continue;
            snprintf(out, cap, "%s/%s", places[i], e->d_name);
            closedir(d);
            return true;
        }
        closedir(d);
    }
    return false;
}

uint32_t gab_desk_can_draw_alone(void) {
    char p[1024];
    return lavapipe(p, sizeof p);
}
void gab_desk_draw_alone(void) {
    char p[1024];
    if (!lavapipe(p, sizeof p)) return;
    // The second name is the one that older loaders know.
    setenv("VK_DRIVER_FILES", p, 1);
    setenv("VK_ICD_FILENAMES", p, 1);
}

// Everything that happens comes over the bus.
// The bus carries the notices, see `talk.blood`.
void gab_desk_notice(const uint8_t *lines, size_t len, const uint8_t *rgba, size_t rgba_len, uint32_t size) { (void)lines; (void)len; (void)rgba; (void)rgba_len; (void)size; }
void gab_desk_unnotice(const uint8_t *name, size_t len) { (void)name; (void)len; }
void gab_desk_ask_notices(void) {}
// `media.blood` does this over the bus.
void gab_desk_call(const uint8_t *lines, size_t len) { (void)lines; (void)len; }
// Presses that nobody has taken yet. The window tells and takes them on one thread.
#define PRESSES 64u
static char g_presses[PRESSES][48];
static uint32_t g_told, g_taken;

static void press(uint32_t code, uint32_t down, uint32_t mods, uint32_t sign) {
    if (g_told - g_taken == PRESSES) return;
    char s[5] = {0};
    if (sign >= 'A' && sign <= 'Z') sign += 32;
    if (sign > 32 && sign < 127) s[0] = (char)sign;
    else if (sign >= 0xA0 && sign < 0x800) { s[0] = (char)(0xC0 | sign >> 6); s[1] = (char)(0x80 | (sign & 63)); }
    else if (sign >= 0x800 && sign < 0xE000) { s[0] = (char)(0xE0 | sign >> 12); s[1] = (char)(0x80 | (sign >> 6 & 63)); s[2] = (char)(0x80 | (sign & 63)); }
    snprintf(g_presses[g_told++ % PRESSES], sizeof g_presses[0], "%u\t%u\t%u\t%s", down, mods, code, s);
    if (g_bell >= 0) (void)send(g_bell, "!", 1, MSG_DONTWAIT | MSG_NOSIGNAL);
}
void gab_desk_listen(uint32_t on) { blood_linux_hand(on ? press : NULL); }

void gab_desk_begin(int32_t bell, const uint8_t *id, size_t id_len) {
    g_bell = bell;
    char *name = text_of(id, id_len);
    blood_linux_app_id(name);
    free(name);
}
void gab_desk_attach(uint64_t host) { g_host = host; }
uint32_t gab_desk_take(uint8_t *out, size_t cap, uint64_t *len) {
    *len = 0;
    char *lost = NULL;
    pthread_mutex_lock(&g_opens);
    for (uint32_t i = 0; !lost && i < UNOPENED; i++) { lost = g_unopened[i]; g_unopened[i] = NULL; }
    pthread_mutex_unlock(&g_opens);
    if (lost) {
        size_t n = strlen(lost);
        if (n > cap) n = cap;
        memcpy(out, lost, n);
        free(lost);
        *len = n;
        return GAB_NEWS_UNOPENED;
    }
    if (g_told == g_taken) return GAB_NEWS_NONE;
    const char *p = g_presses[g_taken++ % PRESSES];
    size_t n = strlen(p);
    if (n > cap) return GAB_NEWS_NONE;
    memcpy(out, p, n);
    *len = n;
    return GAB_NEWS_PRESS;
}
uint32_t gab_desk_tray(const uint8_t *rgba, size_t rgba_len, uint32_t size, const uint8_t *tip, size_t tip_len, const uint8_t *items, size_t items_len) {
    (void)rgba; (void)rgba_len; (void)size; (void)tip; (void)tip_len; (void)items; (void)items_len;
    return 0;
}
void gab_desk_badge(const uint8_t *text, size_t len) { (void)text; (void)len; }
// A Linux desktop shows the icon of the installed program and takes no other.
void gab_desk_icon(const uint8_t *rgba, size_t rgba_len, uint32_t size) { (void)rgba; (void)rgba_len; (void)size; }
int32_t gab_desk_secret_get(const uint8_t *name, size_t name_len, uint8_t *out, size_t cap, uint64_t *len) {
    (void)name; (void)name_len; (void)out; (void)cap;
    *len = 0;
    return -1;
}
int32_t gab_desk_secret_set(const uint8_t *name, size_t name_len, const uint8_t *secret, size_t secret_len) {
    (void)name; (void)name_len; (void)secret; (void)secret_len;
    return -1;
}
uint32_t gab_desk_keys(const uint8_t *lines, size_t len, uint8_t *out, size_t cap) {
    (void)lines; (void)len; (void)out; (void)cap;
    return 0;
}

// ---- the window manager of X11 --------------------------------------------------------------------
#ifdef HAS_X11
typedef struct {
    xcb_connection_t *c;
    xcb_window_t w, root;
    float scale;
} X;

static bool window(X *x) {
    void *c = NULL;
    x->w = blood_linux_x11_window(g_host, &c, &x->scale);
    if (!x->w) return false;
    x->c = c;
    x->root = xcb_setup_roots_iterator(xcb_get_setup(x->c)).data->root;
    return true;
}

static xcb_atom_t atom(xcb_connection_t *c, const char *name) {
    xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, (uint16_t)strlen(name), name), NULL);
    xcb_atom_t a = r ? r->atom : XCB_ATOM_NONE;
    free(r);
    return a;
}

static void ask(X *x, const char *type, uint32_t a, uint32_t b, uint32_t c, uint32_t d) {
    xcb_client_message_event_t m = {.response_type = XCB_CLIENT_MESSAGE, .format = 32, .window = x->w, .type = atom(x->c, type)};
    m.data.data32[0] = a;
    m.data.data32[1] = b;
    m.data.data32[2] = c;
    m.data.data32[3] = d;
    xcb_send_event(x->c, 0, x->root, XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT | XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY, (const char *)&m);
    xcb_flush(x->c);
}

// Up to `n` numbers of a property; answers how many there are.
static uint32_t numbers(X *x, xcb_window_t of, const char *name, uint32_t *out, uint32_t n) {
    xcb_get_property_reply_t *r = xcb_get_property_reply(x->c, xcb_get_property(x->c, 0, of, atom(x->c, name), XCB_GET_PROPERTY_TYPE_ANY, 0, n), NULL);
    uint32_t got = r && r->format == 32 ? (uint32_t)xcb_get_property_value_length(r) / 4u : 0;
    if (got > n) got = n;
    if (got) memcpy(out, xcb_get_property_value(r), got * 4u);
    free(r);
    return got;
}

void gab_desk_flash(void) {
    X x;
    if (window(&x)) ask(&x, "_NET_WM_STATE", 1, atom(x.c, "_NET_WM_STATE_DEMANDS_ATTENTION"), 0, 1);
}

void gab_desk_raise(void) {
    X x;
    if (!window(&x)) return;
    xcb_map_window(x.c, x.w);
    xcb_configure_window(x.c, x.w, XCB_CONFIG_WINDOW_STACK_MODE, (uint32_t[]){XCB_STACK_MODE_ABOVE});
    // 2: as a pager, because the click was in the tray and not in this window.
    ask(&x, "_NET_ACTIVE_WINDOW", 2, XCB_CURRENT_TIME, 0, 0);
}

// The desktop's own pictures come with libxcb-cursor, which not every system has. The X server has plain ones.
static xcb_cursor_t shape(X *x, const char *name, uint16_t glyph) {
    typedef struct context context;
    static context *theme;
    static xcb_cursor_t (*load)(context *, const char *);
    static bool asked;
    if (!asked) {
        asked = true;
        void *lib = dlopen("libxcb-cursor.so.0", RTLD_NOW);
        int (*begin)(xcb_connection_t *, xcb_screen_t *, context **) = NULL;
        if (lib) {
            *(void **)&begin = dlsym(lib, "xcb_cursor_context_new");
            *(void **)&load = dlsym(lib, "xcb_cursor_load_cursor");
        }
        if (!begin || !load || begin(x->c, xcb_setup_roots_iterator(xcb_get_setup(x->c)).data, &theme) < 0) theme = NULL;
    }
    xcb_cursor_t got = theme ? load(theme, name) : XCB_CURSOR_NONE;
    if (got != XCB_CURSOR_NONE) return got;
    xcb_font_t font = xcb_generate_id(x->c);
    got = xcb_generate_id(x->c);
    xcb_open_font(x->c, font, 6, "cursor");
    xcb_create_glyph_cursor(x->c, got, font, font, glyph, (uint16_t)(glyph + 1), 0, 0, 0, 0xffff, 0xffff, 0xffff);
    xcb_close_font(x->c, font);
    return got;
}

// One pixel that is not drawn.
static xcb_cursor_t empty(X *x) {
    xcb_pixmap_t dot = xcb_generate_id(x->c);
    xcb_cursor_t got = xcb_generate_id(x->c);
    xcb_create_pixmap(x->c, 1, dot, x->w, 1, 1);
    xcb_gcontext_t gc = xcb_generate_id(x->c);
    xcb_create_gc(x->c, gc, dot, XCB_GC_FOREGROUND, (uint32_t[]){0});
    xcb_poly_fill_rectangle(x->c, dot, gc, 1, (xcb_rectangle_t[]){{0, 0, 1, 1}});
    xcb_create_cursor(x->c, got, dot, dot, 0, 0, 0, 0, 0, 0, 0, 0);
    xcb_free_gc(x->c, gc);
    xcb_free_pixmap(x->c, dot);
    return got;
}

void gab_desk_point(uint32_t kind) {
    // In the order of `UI_CURSOR_*`; the glyphs are those of X11/cursorfont.h.
    static const struct { const char *name; uint16_t glyph; } known[] = {{"", 0}, {"pointer", 60}, {"text", 152}, {"ew-resize", 108}, {"ns-resize", 116}};
    static xcb_cursor_t made[sizeof known / sizeof *known];
    static xcb_connection_t *of;
    static xcb_cursor_t none;
    X x;
    if ((kind >= sizeof known / sizeof *known && kind != GAB_NO_POINTER) || !window(&x)) return;
    if (of != x.c) {
        memset(made, 0, sizeof made);
        none = XCB_CURSOR_NONE;
    }
    of = x.c;
    if (kind == GAB_NO_POINTER) {
        if (none == XCB_CURSOR_NONE) none = empty(&x);
        xcb_change_window_attributes(x.c, x.w, XCB_CW_CURSOR, (uint32_t[]){none});
        xcb_flush(x.c);
        return;
    }
    if (kind > 0 && !made[kind]) made[kind] = shape(&x, known[kind].name, known[kind].glyph);
    // Without one of its own the window has that of the desktop.
    xcb_change_window_attributes(x.c, x.w, XCB_CW_CURSOR, (uint32_t[]){made[kind]});
    xcb_flush(x.c);
}

uint32_t gab_desk_full(void) {
    X x;
    if (!window(&x)) return 0;
    uint32_t state[32], count = numbers(&x, x.w, "_NET_WM_STATE", state, 32), full = atom(x.c, "_NET_WM_STATE_FULLSCREEN");
    for (uint32_t i = 0; i < count; i++) if (state[i] == full) return 2;
    return 1;
}

// The one question of MIT-SCREEN-SAVER that we have, so that no library is needed for it.
uint32_t gab_desk_rests(uint64_t *ms) {
    static xcb_extension_t saver = {"MIT-SCREEN-SAVER", 0};
    X x;
    if (!window(&x)) return 0;
    const xcb_query_extension_reply_t *has = xcb_get_extension_data(x.c, &saver);
    if (!has || !has->present) return 0;
    struct { uint8_t major, minor; uint16_t length; uint32_t drawable; } q = {.drawable = x.root};
    // XCB writes into the two before the first.
    struct iovec parts[4] = {{0}};
    parts[2] = (struct iovec){&q, sizeof q};
    xcb_protocol_request_t info = {.count = 1, .ext = &saver, .opcode = 1, .isvoid = 0};
    struct { uint8_t type, state; uint16_t sequence; uint32_t length, window, until, since, events; uint8_t kind, pad[7]; } *r = xcb_wait_for_reply(x.c, xcb_send_request(x.c, 0, parts + 2, &info), NULL);
    if (r) *ms = r->since;
    uint32_t ok = r != NULL;
    free(r);
    return ok;
}

uint32_t gab_desk_place(float *out, size_t n) {
    X x;
    if (n < 5 || !window(&x)) return 0;
    xcb_get_geometry_reply_t *g = xcb_get_geometry_reply(x.c, xcb_get_geometry(x.c, x.w), NULL);
    xcb_translate_coordinates_reply_t *t = xcb_translate_coordinates_reply(x.c, xcb_translate_coordinates(x.c, x.w, x.root, 0, 0), NULL);
    uint32_t ok = g && t;
    if (ok) {
        // A program places its frame and sizes what is in it.
        uint32_t frame[4] = {0}, state[32];
        numbers(&x, x.w, "_NET_FRAME_EXTENTS", frame, 4);
        uint32_t count = numbers(&x, x.w, "_NET_WM_STATE", state, 32), wide = atom(x.c, "_NET_WM_STATE_MAXIMIZED_HORZ"), high = atom(x.c, "_NET_WM_STATE_MAXIMIZED_VERT"), full = 0;
        for (uint32_t i = 0; i < count; i++) full |= (state[i] == wide ? 1u : 0u) | (state[i] == high ? 2u : 0u);
        out[0] = ((float)t->dst_x - (float)frame[0]) / x.scale;
        out[1] = ((float)t->dst_y - (float)frame[2]) / x.scale;
        out[2] = (float)g->width / x.scale;
        out[3] = (float)g->height / x.scale;
        out[4] = full == 3u ? 1.0f : 0.0f;
    }
    free(g);
    free(t);
    return ok ? 5 : 0;
}

void gab_desk_move(float left, float top, float w, float h, uint32_t maximised) {
    X x;
    if (!window(&x)) return;
    uint32_t v[4] = {(uint32_t)(int32_t)lroundf(left * x.scale), (uint32_t)(int32_t)lroundf(top * x.scale), (uint32_t)lroundf(w * x.scale), (uint32_t)lroundf(h * x.scale)};
    xcb_configure_window(x.c, x.w, XCB_CONFIG_WINDOW_X | XCB_CONFIG_WINDOW_Y | XCB_CONFIG_WINDOW_WIDTH | XCB_CONFIG_WINDOW_HEIGHT, v);
    if (maximised) ask(&x, "_NET_WM_STATE", 1, atom(x.c, "_NET_WM_STATE_MAXIMIZED_HORZ"), atom(x.c, "_NET_WM_STATE_MAXIMIZED_VERT"), 1);
    xcb_flush(x.c);
}

// Asked before there is a window too, so it has a connection of its own.
uint32_t gab_desk_screens(float *out, size_t n) {
    X x = {.scale = 1.0f};
    bool own = !window(&x);
    if (own) {
        if (!gab_desk_can_hide()) return 0;
        x.scale = 1.0f;
        x.c = xcb_connect(NULL, NULL);
        if (xcb_connection_has_error(x.c)) {
            xcb_disconnect(x.c);
            return 0;
        }
        x.root = xcb_setup_roots_iterator(xcb_get_setup(x.c)).data->root;
    }
    uint32_t area[4] = {0}, at = 0;
    bool bounded = numbers(&x, x.root, "_NET_WORKAREA", area, 4) == 4;
    xcb_randr_get_screen_resources_current_reply_t *r = xcb_randr_get_screen_resources_current_reply(x.c, xcb_randr_get_screen_resources_current(x.c, x.root), NULL);
    int count = r ? xcb_randr_get_screen_resources_current_crtcs_length(r) : 0;
    for (int i = 0; i < count && at + 4 <= n; i++) {
        xcb_randr_get_crtc_info_reply_t *c = xcb_randr_get_crtc_info_reply(x.c, xcb_randr_get_crtc_info(x.c, xcb_randr_get_screen_resources_current_crtcs(r)[i], r->config_timestamp), NULL);
        if (c && c->width && c->height) {
            // The work area is one for all screens, so it only cuts off what lies at their outer edges.
            float l = c->x, t = c->y, e = l + c->width, b = t + c->height;
            if (bounded) {
                l = fmaxf(l, (float)area[0]);
                t = fmaxf(t, (float)area[1]);
                e = fminf(e, (float)area[0] + (float)area[2]);
                b = fminf(b, (float)area[1] + (float)area[3]);
            }
            if (e > l && b > t) {
                out[at++] = l / x.scale;
                out[at++] = t / x.scale;
                out[at++] = (e - l) / x.scale;
                out[at++] = (b - t) / x.scale;
            }
        }
        free(c);
    }
    free(r);
    if (own) xcb_disconnect(x.c);
    return at;
}
#else
void gab_desk_flash(void) {}
uint32_t gab_desk_rests(uint64_t *ms) {
    (void)ms;
    return 0;
}
void gab_desk_raise(void) {}
void gab_desk_point(uint32_t kind) { (void)kind; }
uint32_t gab_desk_full(void) { return 0; }
uint32_t gab_desk_place(float *out, size_t n) {
    (void)out; (void)n;
    return 0;
}
void gab_desk_move(float x, float y, float w, float h, uint32_t maximised) { (void)x; (void)y; (void)w; (void)h; (void)maximised; }
uint32_t gab_desk_screens(float *out, size_t n) {
    (void)out; (void)n;
    return 0;
}
#endif

// The desktop is asked for this over its bus, see `talk.blood`.
uint32_t gab_desk_light(uint32_t on, const uint8_t *reason, size_t len) {
    (void)on; (void)reason; (void)len;
    return 0;
}

// `pkg/ui` draws every glyph in one colour here, and the colour fonts of Linux hold pictures.
#if __has_include(<fontconfig/fontconfig.h>) && __has_include(<ft2build.h>) && __has_include(<hb-ft.h>)
#include <fontconfig/fontconfig.h>
#include <ft2build.h>
#include FT_FREETYPE_H
#include <hb-ft.h>

static hb_font_t *g_emoji;
static FT_Face g_emoji_face;

static bool emoji_font(void) {
    static bool tried;
    if (tried) return g_emoji != NULL;
    tried = true;
    FT_Library lib;
    if (!FcInit() || FT_Init_FreeType(&lib)) return false;
    FcPattern *want = FcNameParse((const FcChar8 *)"emoji:color=true:lang=und-zsye"), *got = NULL;
    FcResult res;
    if (want) {
        FcConfigSubstitute(NULL, want, FcMatchPattern);
        FcDefaultSubstitute(want);
        got = FcFontMatch(NULL, want, &res);
        FcPatternDestroy(want);
    }
    FcChar8 *file = NULL;
    int index = 0;
    if (got && FcPatternGetString(got, FC_FILE, 0, &file) == FcResultMatch) {
        FcPatternGetInteger(got, FC_INDEX, 0, &index);
        if (!FT_New_Face(lib, (const char *)file, index, &g_emoji_face) && FT_HAS_COLOR(g_emoji_face) && g_emoji_face->num_fixed_sizes > 0) {
            int best = 0;
            for (int i = 1; i < g_emoji_face->num_fixed_sizes; i++) if (g_emoji_face->available_sizes[i].height > g_emoji_face->available_sizes[best].height) best = i;
            if (!FT_Select_Size(g_emoji_face, best)) g_emoji = hb_ft_font_create_referenced(g_emoji_face);
        }
    }
    if (got) FcPatternDestroy(got);
    return g_emoji != NULL;
}

uint32_t gab_desk_emoji(const uint8_t *text, size_t len, uint32_t size, uint8_t *out, size_t cap) {
    if (!size || size > 1024 || cap < (size_t)size * size * 4 || len > 256 || !emoji_font()) return 0;
    hb_buffer_t *buf = hb_buffer_create();
    hb_buffer_add_utf8(buf, (const char *)text, (int)len, 0, (int)len);
    hb_buffer_guess_segment_properties(buf);
    hb_shape(g_emoji, buf, NULL, 0);
    unsigned n = 0;
    const hb_glyph_info_t *info = hb_buffer_get_glyph_infos(buf, &n);
    uint32_t glyph = n ? info[0].codepoint : 0;
    hb_buffer_destroy(buf);
    if (!glyph || FT_Load_Glyph(g_emoji_face, glyph, FT_LOAD_COLOR | FT_LOAD_RENDER)) return 0;
    const FT_Bitmap *b = &g_emoji_face->glyph->bitmap;
    if (b->pixel_mode != FT_PIXEL_MODE_BGRA || !b->width || !b->rows) return 0;
    // Each pixel is the mean of what it covers. The colours are multiplied with alpha there and not here.
    memset(out, 0, (size_t)size * size * 4);
    float k = (float)(b->width > b->rows ? b->width : b->rows) / (float)size;
    float left = ((float)size * k - (float)b->width) / 2, top = ((float)size * k - (float)b->rows) / 2;
    for (uint32_t y = 0; y < size; y++) for (uint32_t x = 0; x < size; x++) {
        float x0 = (float)x * k - left, y0 = (float)y * k - top, x1 = x0 + k, y1 = y0 + k, sum[4] = {0};
        for (int v = (int)floorf(y0); (float)v < y1; v++) for (int u = (int)floorf(x0); (float)u < x1; u++) {
            if (u < 0 || v < 0 || u >= (int)b->width || v >= (int)b->rows) continue;
            float w = (fminf(x1, (float)u + 1) - fmaxf(x0, (float)u)) * (fminf(y1, (float)v + 1) - fmaxf(y0, (float)v));
            const uint8_t *p = b->buffer + (ptrdiff_t)v * b->pitch + (ptrdiff_t)u * 4;
            for (int c = 0; c < 4; c++) sum[c] += w * p[c];
        }
        if (sum[3] <= 0) continue;
        uint8_t *q = out + ((size_t)y * size + x) * 4;
        for (int c = 0; c < 3; c++) q[c] = (uint8_t)lrintf(fminf(255, sum[2 - c] * 255 / sum[3]));
        q[3] = (uint8_t)lrintf(fminf(255, sum[3] / (k * k)));
    }
    return 1;
}

// The width of `text` in the emoji font, or 0 when the font lacks a part of it.
static int emoji_width(const char *text, size_t len) {
    hb_buffer_t *buf = hb_buffer_create();
    hb_buffer_add_utf8(buf, text, (int)len, 0, (int)len);
    hb_buffer_guess_segment_properties(buf);
    hb_shape(g_emoji, buf, NULL, 0);
    unsigned n = 0;
    const hb_glyph_info_t *info = hb_buffer_get_glyph_infos(buf, &n);
    const hb_glyph_position_t *pos = hb_buffer_get_glyph_positions(buf, &n);
    int w = 0;
    bool all = true;
    for (unsigned i = 0; i < n; i++) {
        w += pos[i].x_advance;
        if (!info[i].codepoint) all = false;
    }
    hb_buffer_destroy(buf);
    return all ? w : 0;
}

uint32_t gab_desk_draws(const uint8_t *text, size_t len) {
    if (len > 256 || !emoji_font()) return 0;
    int w = emoji_width((const char *)text, len);
    return w > 0 && 2 * w < 3 * emoji_width("\xF0\x9F\x98\x80", 4);
}
#else
uint32_t gab_desk_draws(const uint8_t *text, size_t len) {
    (void)text; (void)len;
    return 0;
}

uint32_t gab_desk_emoji(const uint8_t *text, size_t len, uint32_t size, uint8_t *out, size_t cap) {
    (void)text; (void)len; (void)size; (void)out; (void)cap;
    return 0;
}
#endif
