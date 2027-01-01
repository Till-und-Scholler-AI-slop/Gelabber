"""The desktop program on Linux, as a person and their desktop have it: tray, second start, links, password store,
window state, autostart, right click. Run it with tools/linux/desk.sh."""
import json
import os
import signal
import subprocess
import urllib.request

from desktop import Desk, answers, click, front, keys, picture, pointer, run, shines, until, window, write

PORT = 27463
SERVER = f"http://127.0.0.1:{PORT}"
CFG = "/tmp/desk/cfg"
os.environ["GELABBER_CONFIG_DIR"] = CFG
os.environ["XDG_CONFIG_HOME"] = "/tmp/desk/config"
os.makedirs("/tmp/desk/bin")


def fake(name, script):
    """A program of the system that writes down how it was called."""
    with open(f"/tmp/desk/bin/{name}", "w") as f:
        f.write(f"#!/bin/sh\n{script}\n")
    os.chmod(f"/tmp/desk/bin/{name}", 0o755)


fake("xdg-open", 'printf "%s\\n" "$@" >> /tmp/desk/opened')
os.environ["PATH"] = f"/tmp/desk/bin:{os.environ['PATH']}"


def post(path, body, token=""):
    r = urllib.request.Request(SERVER + path, json.dumps(body).encode(), {"Content-Type": "application/json", "Origin": SERVER, "Authorization": f"Bearer {token}"})
    return urllib.request.urlopen(r)


def state():
    try:
        with open(f"{CFG}/private/state.json") as f:
            return json.load(f)
    except FileNotFoundError:
        return {}


def settings(**want):
    """Changes what is kept, as the settings page would, while the program does not run."""
    s = state()
    s["saved"] = [e for e in s["saved"] if e["key"] not in want] + [{"key": k, "value": v} for k, v in want.items()]
    with open(f"{CFG}/private/state.json", "w") as f:
        json.dump(s, f)


def start(*args, env=None):
    return subprocess.Popen([".out/host.program", *args], env=env)


def secret():
    return run("secret-tool", "lookup", "application", "gelabber-blood")


def ended(p):
    return until("the program ends", lambda: p.poll() is not None) and p.returncode


def gone():
    return not window()


keyring = subprocess.Popen(["gnome-keyring-daemon", "--foreground", "--unlock", "--components=secrets"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
keyring.stdin.write(b"hub")
keyring.stdin.close()
server = subprocess.Popen([".out/gelabber"], env={**os.environ, "GELABBER_ADDRESS": f"127.0.0.1:{PORT}", "GELABBER_DATA": "/tmp/desk/data"}, stdout=open("/tmp/desk/server.log", "w"), stderr=subprocess.STDOUT)
desk = Desk()
p = None
try:
    until("the server answers", lambda: answers(SERVER))
    p = start(SERVER)
    w = until("the window is there and in front", lambda: window() == front() and front())
    until("the panel has the icon", lambda: desk.watcher.items)
    assert [line[1:] for line in desk.menu()] == [("Gelabber öffnen", True), ("Beenden", True)], desk.menu()
    assert desk.tray("ToolTip")[2] == "Gelabber" and len(desk.tray("IconPixmap")[0][2]) == 64 * 64 * 4

    # The launcher finds the window by its class, and the title bar follows the theme.
    assert '= "gelabber-blood", ' in run("xprop", "-id", w, "WM_CLASS"), run("xprop", "-id", w, "WM_CLASS")
    until("the sign-in is drawn", lambda: shines(560, 450))
    arrow = pointer(w, 100, 100)
    until("the pointer is a hand over a button", lambda: pointer(w, 560, 450) != arrow)
    until("and an arrow again beside it", lambda: pointer(w, 100, 100) == arrow)
    picture("1-start")
    until("the title bar is dark", lambda: '"dark"' in run("xprop", "-id", w, "_GTK_THEME_VARIANT"))
    click(w, 614, 673)
    until("it turns light with the theme", lambda: '"light"' in run("xprop", "-id", w, "_GTK_THEME_VARIANT"))
    picture("1-light")
    click(w, 614, 673)
    until("and dark again", lambda: '"dark"' in run("xprop", "-id", w, "_GTK_THEME_VARIANT"))
    until("the sign-in is drawn again", lambda: shines(560, 450))

    # Makes an account by mouse and keyboard.
    click(w, 699, 613)
    until("the form for a new account is drawn", lambda: shines(560, 642))
    # The user name comes from the name.
    write("Nobody")
    # Ctrl is here what Command is on a Mac.
    keys("ctrl+a")
    for text in ["Till", "", "till@example.org"]:
        write(text)
        keys("Tab")
    write("right horse")
    keys("Return")
    until("the keyring has the session", lambda: secret())
    assert state().get("logins") == [], state()
    picture("2-signed-in")

    # Another program lies on top; a second start brings the window back and hands over a link.
    other = subprocess.Popen(["xmessage", "-geometry", "900x500+200+200", "hello"])
    until("another program is in front", lambda: front() != w)
    assert start().wait(5) == 0
    until("a second start brings the window to the front", lambda: front() == w)
    other.terminate()
    assert start("gelabber://other.example/invite/abc").wait(5) == 0
    until("the program asks before it goes to another server", lambda: shines(850, 494))
    picture("3-link")
    keys("Escape")
    until("Escape says no", lambda: not shines(850, 494))

    # A server with a channel, and in it a file that is chosen with the dialog of the desktop.
    until("the page behind is back", lambda: shines(790, 505))
    click(w, 694, 438)
    until("the dialog for a new server is drawn", lambda: shines(830, 540, 160))
    write("Sofa")
    keys("Return")
    until("it offers a link for others", lambda: shines(800, 350))
    keys("Escape")
    until("the server is open", lambda: not shines(800, 350))
    click(w, 142, 154)
    until("its channel is open", lambda: "allgemein" in run("xdotool", "getwindowname", w))
    click(w, 343, 763)
    until("the desktop is asked for files", lambda: desk.portal.asked[-1][0] == "OpenFile")
    assert desk.portal.asked[-1][1:] == ("Datei anhängen", {"handle_token": "gelabber_file", "modal": True, "multiple": True}), desk.portal.asked
    note = "/tmp/desk/home/a b.txt"
    with open(note, "w") as out:
        out.write("from Linux\n")
    desk.portal.files = [note]
    click(w, 343, 763)
    until("the file waits to be sent", lambda: shines(1001, 794))
    write("look")
    keys("Return")
    until("it is sent", lambda: not shines(1001, 794))
    run("sleep", "1")
    click(w, 384, 229, 3)
    until("the emoji in its menu have their colours", lambda: shines(470, 316))
    picture("4-menu")
    keys("Escape")
    desk.portal.files = ["/tmp/desk/home/saved ü.txt"]
    click(w, 959, 423)
    until("the desktop is asked where to save", lambda: desk.portal.asked[-1][0] == "SaveFile")
    assert desk.portal.asked[-1][2]["current_name"] == "a b.txt", desk.portal.asked
    until("the file is saved there", lambda: os.path.exists(desk.portal.files[0]) and open(desk.portal.files[0]).read() == "from Linux\n")
    run("sleep", "0.5")
    picture("5-saved")

    # Moved and closed: the place is kept, and the program ends because the setting is off.
    run("wmctrl", "-ir", w, "-e", "0,200,120,1000,640")
    until("the window moved", lambda: "Geometry: 1000x640" in run("xdotool", "getwindowgeometry", w))
    before = run("xdotool", "getwindowgeometry", w).split("\n")[1:]
    run("wmctrl", "-ic", w)
    assert ended(p) == 0
    assert state()["place"] and not os.path.exists(f"{CFG}/private/running"), state()

    settings(**{"desktop.to-tray": "yes"})
    p = start()
    w = until("the program starts without an address", lambda: window() == front() and front())
    until("it is where it was", lambda: run("xdotool", "getwindowgeometry", w).split("\n")[1:] == before)
    picture("6-again")
    run("wmctrl", "-ic", w)
    until("closing hides the window", gone)
    assert p.poll() is None
    desk.click_icon()
    w = until("a click on the icon brings it back", lambda: window() == front() and front())
    until("to the place where it was", lambda: run("xdotool", "getwindowgeometry", w).split("\n")[1:] == before)
    run("wmctrl", "-ic", w)
    until("closing hides it again", gone)
    desk.pick("Gelabber öffnen")
    until("the menu brings it back", lambda: window() == front() and front())
    desk.pick("Beenden")
    assert ended(p) == 0

    settings(**{"desktop.hidden": "yes"})
    known = len(desk.watcher.items)
    p = start("--autostart")
    until("a start by the system shows the icon", lambda: len(desk.watcher.items) > known)
    run("sleep", "1")
    assert gone(), "a start by the system shows no window"
    desk.click_icon()
    w = until("the icon opens it", lambda: window() == front() and front())
    p.send_signal(signal.SIGTERM)
    ended(p)

    # The driver of the graphics card is broken, so the processor draws.
    with open("/tmp/desk/broken.json", "w") as f:
        json.dump({"file_format_version": "1.0.0", "ICD": {"library_path": "/tmp/desk/missing.so", "api_version": "1.3.0"}}, f)
    settings(**{"desktop.hidden": "no"})
    p = start(env={**os.environ, "VK_DRIVER_FILES": "/tmp/desk/broken.json"})
    w = until("without a graphics card the window is there all the same", lambda: window() == front() and front())
    run("sleep", "2")
    picture("7-no-card")
    p.send_signal(signal.SIGTERM)
    ended(p)
finally:
    if p and p.poll() is None:
        p.terminate()
    server.terminate()
    keyring.terminate()
    with open(f"{CFG}/gelabber.log") as f:
        print("--- log\n" + f.read())
