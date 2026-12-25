"""A Linux desktop that a script can play: a panel with a tray, the portals, a file manager, and a person at the X server.
Runs inside `dbus-run-session` with an X server and a window manager (see desk.sh)."""
import ctypes
import os
import subprocess
import threading
import time
import urllib.error
import urllib.request

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

WATCHER = "org.kde.StatusNotifierWatcher"
MENU = "com.canonical.dbusmenu"
PORTAL = "org.freedesktop.portal.Desktop"
PORTAL_AT = "/org/freedesktop/portal/desktop"
SHORTCUTS = "org.freedesktop.portal.GlobalShortcuts"


class Watcher(dbus.service.Object):
    def __init__(self, bus):
        self.name = dbus.service.BusName(WATCHER, bus)
        super().__init__(bus, "/StatusNotifierWatcher")
        self.items = []

    @dbus.service.method(WATCHER, in_signature="s", sender_keyword="sender")
    def RegisterStatusNotifierItem(self, service, sender=None):
        self.items.append(str(service))

    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, interface, name):
        return name == "IsStatusNotifierHostRegistered"


class Portal(dbus.service.Object):
    """Answers a question with a signal, as the real one does."""

    def __init__(self, bus):
        self.name = dbus.service.BusName(PORTAL, bus)
        super().__init__(bus, PORTAL_AT)
        self.bus, self.asked, self.files, self.keys, self.session = bus, [], [], {}, None

    def answer(self, sender, options, code, results):
        path = f"{PORTAL_AT}/request/{sender[1:].replace('.', '_')}/{options['handle_token']}"

        def say():
            m = dbus.lowlevel.SignalMessage(path, "org.freedesktop.portal.Request", "Response")
            m.append(dbus.UInt32(code), dbus.Dictionary(results, signature="sv"), signature="ua{sv}")
            self.bus.send_message(m)

        GLib.idle_add(say)
        return dbus.ObjectPath(path)

    @dbus.service.method("org.freedesktop.host.portal.Registry", in_signature="sa{sv}")
    def Register(self, app, options):
        self.asked.append(("Register", str(app)))

    def chosen(self, what, title, options, sender):
        self.asked.append((what, str(title), {str(k): v for k, v in options.items()}))
        uris = dbus.Array([f"file://{p}" for p in self.files], signature="s")
        return self.answer(sender, options, 0 if self.files else 1, {"uris": uris})

    @dbus.service.method("org.freedesktop.portal.FileChooser", in_signature="ssa{sv}", out_signature="o", sender_keyword="sender")
    def OpenFile(self, parent, title, options, sender=None):
        return self.chosen("OpenFile", title, options, sender)

    @dbus.service.method("org.freedesktop.portal.FileChooser", in_signature="ssa{sv}", out_signature="o", sender_keyword="sender")
    def SaveFile(self, parent, title, options, sender=None):
        return self.chosen("SaveFile", title, options, sender)

    @dbus.service.method(SHORTCUTS, in_signature="a{sv}", out_signature="o", sender_keyword="sender")
    def CreateSession(self, options, sender=None):
        self.session = f"{PORTAL_AT}/session/{sender[1:].replace('.', '_')}/{options['session_handle_token']}"
        return self.answer(sender, options, 0, {"session_handle": self.session})

    @dbus.service.method(SHORTCUTS, in_signature="oa(sa{sv})sa{sv}", out_signature="o", sender_keyword="sender")
    def BindShortcuts(self, session, keys, parent, options, sender=None):
        self.keys = {str(k): dict(v) for k, v in keys}
        bound = dbus.Array([(k, {"trigger_description": str(v.get("preferred_trigger", ""))}) for k, v in keys], signature="(sa{sv})")
        return self.answer(sender, options, 0, {"shortcuts": bound})

    @dbus.service.signal(SHORTCUTS, signature="osta{sv}")
    def Activated(self, session, key, at, options):
        pass

    @dbus.service.signal(SHORTCUTS, signature="osta{sv}")
    def Deactivated(self, session, key, at, options):
        pass


class Folders(dbus.service.Object):
    def __init__(self, bus):
        self.name = dbus.service.BusName("org.freedesktop.FileManager1", bus)
        super().__init__(bus, "/org/freedesktop/FileManager1")
        self.shown = []

    @dbus.service.method("org.freedesktop.FileManager1", in_signature="ass")
    def ShowItems(self, uris, startup):
        self.shown += [str(u) for u in uris]


def until(what, ask, seconds=20):
    """Asks again until the answer is something, because programs on a desktop take their time."""
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        got = ask()
        if got:
            print(f"ok: {what}", flush=True)
            return got
        time.sleep(0.05)
    picture("failed")
    raise SystemExit(f"FAILED: {what}")


def run(*args):
    return subprocess.run(args, capture_output=True, text=True).stdout.strip()


class Desk:
    def __init__(self):
        dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
        dbus.mainloop.glib.threads_init()
        self.bus = dbus.SessionBus()
        self.watcher, self.portal, self.folders = Watcher(self.bus), Portal(self.bus), Folders(self.bus)
        self.unity = []
        self.bus.add_signal_receiver(lambda app, what: self.unity.append(dict(what)), "Update", "com.canonical.Unity.LauncherEntry")
        threading.Thread(target=GLib.MainLoop().run, daemon=True).start()
        # Our own calls need a connection that the loop does not serve.
        self.asks = dbus.bus.BusConnection(os.environ["DBUS_SESSION_BUS_ADDRESS"], mainloop=dbus.mainloop.NULL_MAIN_LOOP)

    def item(self):
        return self.watcher.items[-1]

    def tray(self, name):
        return dbus.Interface(self.asks.get_object(self.item(), "/StatusNotifierItem", introspect=False), "org.freedesktop.DBus.Properties").Get("org.kde.StatusNotifierItem", name)

    def menu(self):
        """The lines of the tray's menu: number, label, whether it can be picked."""
        _, root = dbus.Interface(self.asks.get_object(self.item(), "/MenuBar", introspect=False), MENU).GetLayout(0, -1, dbus.Array([], signature="s"), signature="iias")
        return [(int(i), str(p.get("label", "")), bool(p.get("enabled", True))) for i, p, _ in root[2]]

    def pick(self, label):
        for i, text, can in self.menu():
            if text == label and can:
                dbus.Interface(self.asks.get_object(self.item(), "/MenuBar", introspect=False), MENU).Event(i, "clicked", dbus.String("", variant_level=1), dbus.UInt32(0), signature="isvu")
                return
        raise SystemExit(f"FAILED: the menu has no line {label}: {self.menu()}")

    def click_icon(self):
        dbus.Interface(self.asks.get_object(self.item(), "/StatusNotifierItem", introspect=False), "org.kde.StatusNotifierItem").Activate(0, 0)


def window():
    """The visible window of the program. Its title begins with what is open in it."""
    return run("xdotool", "search", "--onlyvisible", "--name", "Gelabber$").split("\n")[-1]


def front():
    return run("xdotool", "getactivewindow")


def click(w, x, y, button=1):
    run("xdotool", "mousemove", "--window", w, str(x), str(y), "click", str(button))


class CursorImage(ctypes.Structure):
    _fields_ = [("x", ctypes.c_short), ("y", ctypes.c_short), ("w", ctypes.c_ushort), ("h", ctypes.c_ushort), ("xhot", ctypes.c_ushort), ("yhot", ctypes.c_ushort), ("serial", ctypes.c_ulong), ("pixels", ctypes.POINTER(ctypes.c_ulong))]


def pointer(w, x, y):
    """The picture of the pointer over this place of a window. Two movements, as a hand makes them."""
    run("xdotool", "mousemove", "--window", w, str(x), str(y))
    run("xdotool", "mousemove", "--window", w, str(x + 1), str(y))
    time.sleep(0.2)
    xlib, fixes = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXfixes.so.3")
    xlib.XOpenDisplay.restype = ctypes.c_void_p
    fixes.XFixesGetCursorImage.restype = ctypes.POINTER(CursorImage)
    d = ctypes.c_void_p(xlib.XOpenDisplay(None))
    fixes.XFixesQueryExtension(d, ctypes.byref(ctypes.c_int()), ctypes.byref(ctypes.c_int()))
    c = fixes.XFixesGetCursorImage(d).contents
    got = (c.w, c.h, *(c.pixels[i] & 0xFFFFFFFF for i in range(c.w * c.h)))
    xlib.XCloseDisplay(d)
    return got


def keys(*names):
    run("xdotool", "key", "--clearmodifiers", *names)


def write(text):
    run("xdotool", "type", "--delay", "12", text)


def picture(name):
    run("import", "-window", "root", f"/tmp/desk/{name}.png")


def answers(address):
    try:
        return urllib.request.urlopen(address, timeout=2).status == 200
    except urllib.error.HTTPError:
        return True
    except OSError:
        return False


def shines(x, y, high=1):
    """Whether the main button, the one spot of strong colour on its page, is drawn at this place of the screen, or
    within `high` points below it."""
    got = subprocess.run(["import", "-window", "root", "-crop", f"1x{high}+{x}+{y}", "-depth", "8", "rgb:-"], capture_output=True).stdout
    return len(got) == 3 * high and any(got[i] > 200 and got[i + 2] < 120 for i in range(0, len(got), 3))
