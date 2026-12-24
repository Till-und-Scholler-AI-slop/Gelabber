/* org.freedesktop.portal.ScreenCast over the D-Bus of GLib, which every system with GStreamer has. */
#include "gab_portal.h"
#include <dlfcn.h>
#include <gio/gio.h>
#include <gio/gunixfdlist.h>
#include <stdio.h>
#include <unistd.h>

#define CALLS(X) X(g_bus_get_sync) X(g_dbus_connection_call_sync) X(g_dbus_connection_call_with_unix_fd_list_sync) X(g_dbus_connection_signal_subscribe) X(g_dbus_connection_signal_unsubscribe) \
    X(g_dbus_connection_get_unique_name) X(g_unix_fd_list_get)
#define BASE(X) X(g_main_context_new) X(g_main_context_push_thread_default) X(g_main_context_pop_thread_default) X(g_main_context_iteration) X(g_main_context_wakeup) X(g_main_context_unref) X(g_variant_new) X(g_variant_new_string) \
    X(g_variant_new_uint32) X(g_variant_builder_init) X(g_variant_builder_add) X(g_variant_get) X(g_variant_lookup) X(g_variant_unref) X(g_variant_n_children) X(g_variant_get_child_value)
static struct {
#define DECLARE(name) __typeof__(&name) name;
    CALLS(DECLARE) BASE(DECLARE)
    __typeof__(&g_object_unref) g_object_unref;
} glib;
static pthread_once_t once = PTHREAD_ONCE_INIT; static bool loaded;
static void load(void) {
    void *gio = dlopen("libgio-2.0.so.0", RTLD_NOW | RTLD_LOCAL), *base = dlopen("libglib-2.0.so.0", RTLD_NOW | RTLD_LOCAL), *object = dlopen("libgobject-2.0.so.0", RTLD_NOW | RTLD_LOCAL); if (!gio || !base || !object) return;
#define GIO(name) if (!(glib.name = (__typeof__(glib.name))dlsym(gio, #name))) return;
#define GLIB(name) if (!(glib.name = (__typeof__(glib.name))dlsym(base, #name))) return;
    CALLS(GIO) BASE(GLIB)
    glib.g_object_unref = (__typeof__(glib.g_object_unref))dlsym(object, "g_object_unref"); loaded = glib.g_object_unref != NULL;
}
/* The macro of GLib for a type would call the library that is not linked. */
#define TYPE(text) ((const GVariantType *)(text))
#define BUS "org.freedesktop.portal.Desktop"
#define PLACE "/org/freedesktop/portal/desktop"
#define CAST "org.freedesktop.portal.ScreenCast"

struct gab_shared { GDBusConnection *bus; GMainContext *news; char session[256]; guint watch; uint32_t node; int fd; bool over; };
typedef struct { bool came; uint32_t answer; GVariant *what; } response;
static void on_response(GDBusConnection *c, const gchar *from, const gchar *path, const gchar *interface, const gchar *name, GVariant *all, gpointer p) {
    (void)c; (void)from; (void)path; (void)interface; (void)name; response *r = p; if (r->came) return;
    glib.g_variant_get(all, "(u@a{sv})", &r->answer, &r->what); r->came = true;
}
static void on_closed(GDBusConnection *c, const gchar *from, const gchar *path, const gchar *interface, const gchar *name, GVariant *all, gpointer p) { (void)c; (void)from; (void)path; (void)interface; (void)name; (void)all; ((gab_shared *)p)->over = true; }

static _Atomic uint32_t tokens;
/* The context that the question on the screen waits in, and whether nobody wants its answer any more. */
static struct { gab_mutex lock; GMainContext *news; bool over; } asking = { .lock = GAB_MUTEX_INIT };
static void now_asking(GMainContext *news) { gab_mutex_take(&asking.lock); asking.news = news; asking.over = false; gab_mutex_give(&asking.lock); }
static bool is_over(void) { gab_mutex_take(&asking.lock); bool over = asking.over; gab_mutex_give(&asking.lock); return over; }
void gab_portal_stop(void) { gab_mutex_take(&asking.lock); asking.over = true; if (asking.news) glib.g_main_context_wakeup(asking.news); gab_mutex_give(&asking.lock); }
/* A request of the portal answers with a signal on a path that is known before it is asked. */
static int32_t request(gab_shared *s, const char *method, GVariant *(*ask)(gab_shared *, GVariantBuilder *), GVariant **what) {
    char token[32], path[256], sender[128]; snprintf(token, sizeof token, "gelabber%u", atomic_fetch_add(&tokens, 1)); snprintf(sender, sizeof sender, "%s", glib.g_dbus_connection_get_unique_name(s->bus) + 1);
    for (char *p = sender; *p; p++) if (*p == '.') *p = '_';
    snprintf(path, sizeof path, PLACE "/request/%s/%s", sender, token); response r = { 0 };
    guint heard = glib.g_dbus_connection_signal_subscribe(s->bus, BUS, "org.freedesktop.portal.Request", "Response", path, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_response, &r, NULL);
    GVariantBuilder o; glib.g_variant_builder_init(&o, TYPE("a{sv}")); glib.g_variant_builder_add(&o, "{sv}", "handle_token", glib.g_variant_new_string(token));
    GVariant *done = glib.g_dbus_connection_call_sync(s->bus, BUS, PLACE, CAST, method, ask(s, &o), TYPE("(o)"), G_DBUS_CALL_FLAGS_NONE, 30000, NULL, NULL); int32_t rc = done ? GAB_OK : GAB_NOT_SUPPORTED;
    if (done) glib.g_variant_unref(done);
    /* The person takes the time they need. The portal answers also when its dialog is closed or dies. */
    while (!rc && !r.came && !s->over && !is_over()) glib.g_main_context_iteration(s->news, TRUE);
    glib.g_dbus_connection_signal_unsubscribe(s->bus, heard);
    if (!rc && (!r.came || r.answer)) rc = GAB_DENIED;
    if (r.what && (rc || !what)) glib.g_variant_unref(r.what); else if (what) *what = r.what;
    return rc;
}
static GVariant *ask_session(gab_shared *s, GVariantBuilder *o) { (void)s; glib.g_variant_builder_add(o, "{sv}", "session_handle_token", glib.g_variant_new_string("gelabber")); return glib.g_variant_new("(a{sv})", o); }
static GVariant *ask_sources(gab_shared *s, GVariantBuilder *o) {
    /* Screens and windows, with the pointer drawn into the picture. */
    glib.g_variant_builder_add(o, "{sv}", "types", glib.g_variant_new_uint32(1 | 2)); glib.g_variant_builder_add(o, "{sv}", "cursor_mode", glib.g_variant_new_uint32(2)); return glib.g_variant_new("(oa{sv})", s->session, o);
}
static GVariant *ask_start(gab_shared *s, GVariantBuilder *o) { return glib.g_variant_new("(osa{sv})", s->session, "", o); }

static int32_t open_session(gab_shared *s, uint32_t *w, uint32_t *h, bool *window) {
    s->bus = glib.g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, NULL); if (!s->bus) return GAB_NOT_SUPPORTED;
    GVariant *what = NULL; const char *session = NULL; int32_t rc = request(s, "CreateSession", ask_session, &what); if (rc) return rc;
    if (glib.g_variant_lookup(what, "session_handle", "&s", &session)) snprintf(s->session, sizeof s->session, "%s", session);
    glib.g_variant_unref(what); if (!s->session[0]) return GAB_NOT_SUPPORTED;
    s->watch = glib.g_dbus_connection_signal_subscribe(s->bus, BUS, "org.freedesktop.portal.Session", "Closed", s->session, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_closed, s, NULL);
    if ((rc = request(s, "SelectSources", ask_sources, NULL)) || (rc = request(s, "Start", ask_start, &what))) return rc;
    GVariant *streams = NULL, *first = NULL, *about = NULL; int width = 0, height = 0; uint32_t kind = 1;
    if (glib.g_variant_lookup(what, "streams", "@a(ua{sv})", &streams)) {
        if (glib.g_variant_n_children(streams)) {
            first = glib.g_variant_get_child_value(streams, 0); glib.g_variant_get(first, "(u@a{sv})", &s->node, &about);
            glib.g_variant_lookup(about, "size", "(ii)", &width, &height); glib.g_variant_lookup(about, "source_type", "u", &kind); glib.g_variant_unref(about); glib.g_variant_unref(first);
        }
        glib.g_variant_unref(streams);
    }
    glib.g_variant_unref(what); if (!first) return GAB_NOT_SUPPORTED;
    *w = width > 0 ? (uint32_t)width : 1920; *h = height > 0 ? (uint32_t)height : 1080; *window = kind == 2;
    GVariantBuilder o; glib.g_variant_builder_init(&o, TYPE("a{sv}")); GUnixFDList *fds = NULL; int at = -1;
    GVariant *got = glib.g_dbus_connection_call_with_unix_fd_list_sync(s->bus, BUS, PLACE, CAST, "OpenPipeWireRemote", glib.g_variant_new("(oa{sv})", s->session, &o), TYPE("(h)"), G_DBUS_CALL_FLAGS_NONE, 5000, NULL, &fds, NULL, NULL);
    if (got) { glib.g_variant_get(got, "(h)", &at); if (fds) s->fd = glib.g_unix_fd_list_get(fds, at, NULL); glib.g_variant_unref(got); }
    if (fds) glib.g_object_unref(fds);
    return s->fd >= 0 ? GAB_OK : GAB_NOT_SUPPORTED;
}
int32_t gab_portal_ask(gab_shared **out, uint32_t *w, uint32_t *h, bool *window) {
    pthread_once(&once, load); if (!loaded) return GAB_NOT_SUPPORTED;
    gab_shared *s = calloc(1, sizeof *s); if (!s) return GAB_NO_MEMORY;
    s->fd = -1; s->news = glib.g_main_context_new(); glib.g_main_context_push_thread_default(s->news); now_asking(s->news); int32_t rc = open_session(s, w, h, window); now_asking(NULL); glib.g_main_context_pop_thread_default(s->news);
    if (rc) gab_shared_close(s); else *out = s;
    return rc;
}
int gab_shared_fd(gab_shared *s) { return s->fd; }
uint32_t gab_shared_node(gab_shared *s) { return s->node; }
bool gab_shared_over(gab_shared *s) { while (glib.g_main_context_iteration(s->news, FALSE)) {} return s->over; }
void gab_shared_close(gab_shared *s) {
    if (s->watch) glib.g_dbus_connection_signal_unsubscribe(s->bus, s->watch);
    if (s->session[0]) { GVariant *r = glib.g_dbus_connection_call_sync(s->bus, BUS, s->session, "org.freedesktop.portal.Session", "Close", NULL, NULL, G_DBUS_CALL_FLAGS_NONE, 1000, NULL, NULL); if (r) glib.g_variant_unref(r); }
    if (s->fd >= 0) close(s->fd);
    while (glib.g_main_context_iteration(s->news, FALSE)) {}
    glib.g_main_context_unref(s->news); if (s->bus) glib.g_object_unref(s->bus);
    free(s);
}
