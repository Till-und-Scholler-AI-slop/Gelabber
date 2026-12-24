/* wayland-client before 1.20 has no wl_proxy_marshal_flags, which the protocol files of pkg/ui call. This does the same
 * with what every version has, so that the program also starts where the library is that old. */
#if __has_include(<wayland-version.h>)
#include <wayland-version.h>
#if WAYLAND_VERSION_MAJOR == 1 && WAYLAND_VERSION_MINOR < 20
#define WL_MARSHAL_FLAG_DESTROY (1 << 0)
#define wl_proxy_marshal_flags(proxy, opcode, of, version, flags, ...)                                                   \
    __extension__({                                                                                                      \
        struct wl_proxy *made_ = NULL;                                                                                   \
        const struct wl_interface *of_ = (of);                                                                           \
        if (of_) made_ = wl_proxy_marshal_constructor_versioned((proxy), (opcode), of_, (version), ##__VA_ARGS__);       \
        else wl_proxy_marshal((proxy), (opcode), ##__VA_ARGS__);                                                         \
        if ((flags) & WL_MARSHAL_FLAG_DESTROY) wl_proxy_destroy(proxy);                                                  \
        made_;                                                                                                           \
    })
#endif
#endif
