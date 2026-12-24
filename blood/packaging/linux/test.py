"""Plays packaging/linux/test.sh inside its container: a person with a desktop of X11, a file manager's `xdg-open` and
the archive."""
import glob
import os
import shutil
import subprocess
import time
import urllib.error
import urllib.request

HOME = os.path.expanduser("~")
SERVER = "http://127.0.0.1:27464"
ENTRY = f"{HOME}/.local/share/applications/gelabber-blood.desktop"
CONFIG = f"{HOME}/.config/gelabber-blood"
os.environ.update(DISPLAY=":88", XDG_RUNTIME_DIR="/t", LANG="C.UTF-8")


def run(*args, **more):
    return subprocess.run(args, capture_output=True, text=True, **more).stdout.strip()


def until(what, ask, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        got = ask()
        if got:
            print(f"ok: {what}", flush=True)
            return got
        time.sleep(0.05)
    run("import", "-window", "root", "/t/failed.png")
    raise SystemExit(f"FAILED: {what}\n{open(f'{CONFIG}/gelabber.log').read() if os.path.exists(f'{CONFIG}/gelabber.log') else ''}")


def answers():
    try:
        return urllib.request.urlopen(SERVER, timeout=2).status == 200
    except urllib.error.HTTPError:
        return True
    except OSError:
        return False


def window():
    return run("xdotool", "search", "--onlyvisible", "--name", "Gelabber$").split("\n")[-1]


def about(w, name):
    return run("xprop", "-id", w, name).split(" = ", 1)[-1].replace('"', "")


def colours():
    """How many colours the picture of the screen has: an empty window has a handful."""
    return int(run("sh", "-c", "import -window root png:- | identify -format %k png:-") or 0)


def drawn(name):
    until("the sign-in is drawn", lambda: colours() > 200)
    run("import", "-window", "root", f"/t/{name}.png")


def unpack(to):
    os.makedirs(to, exist_ok=True)
    subprocess.run(["tar", "-xzf", "/t/app.tar.gz", "-C", to, "--strip-components=1"], check=True)


def close(w):
    run("xdotool", "windowactivate", "--sync", w, "key", "--clearmodifiers", "alt+F4")
    until("the program ends", lambda: not run("pgrep", "-x", "gelabber-blood"))


def files():
    return sorted(os.path.join(d, f) for d, _, names in os.walk(HOME) for f in names if not d.startswith((CONFIG, f"{HOME}/apps", f"{HOME}/.cache")))


subprocess.Popen(["Xvfb", ":88", "-screen", "0", "1400x900x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
until("the screen is there", lambda: run("xdotool", "getmouselocation"))
subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
subprocess.Popen(["/t/gelabber"], env={**os.environ, "GELABBER_ADDRESS": "127.0.0.1:27464", "GELABBER_DATA": "/t/data"}, stdout=open("/t/server.log", "w"), stderr=subprocess.STDOUT)
until("the server answers", answers)
before = files()

# From a folder with characters that a launcher entry has to escape. GLib finds no program with a percent sign in its path.
first = f"{HOME}/apps/Gelabber $1 \"neu\""
unpack(first)
missing = [line for line in run("ldd", f"{first}/gelabber-blood").split("\n") if "not found" in line]
assert not missing, missing
assert open(f"{first}/THIRD-PARTY-NOTICES.txt", encoding="utf-8").read().startswith("Third-party software")
subprocess.Popen([f"{first}/gelabber-blood", "--server", SERVER], cwd="/")
w = until("the program starts with the address of the server", window)
drawn("1-first")
assert "gelabber-blood" in about(w, "WM_CLASS"), about(w, "WM_CLASS")
close(w)

for _ in range(2):
    subprocess.run([f"{first}/install.sh"], check=True, stdout=subprocess.DEVNULL)
subprocess.run(["desktop-file-validate", ENTRY], check=True)
assert run("xdg-mime", "query", "default", "x-scheme-handler/gelabber") == "gelabber-blood.desktop"
entry = dict(line.split("=", 1) for line in open(ENTRY).read().split("\n") if "=" in line)
assert entry["StartupWMClass"] == "gelabber-blood"
subprocess.Popen(["gio", "open", "gelabber://127.0.0.1:27464/register"], stdout=subprocess.DEVNULL)
w = until("a link starts the program through its entry", window)
drawn("2-link")

# The new version comes while the old one runs, and is used from the next start on.
unpack(first)
assert run("pgrep", "-x", "gelabber-blood")
close(w)
subprocess.Popen([f"{first}/gelabber-blood"], cwd="/")
w = until("the new version starts and still knows the server", window)
drawn("3-updated")
close(w)

# Moved: the script is run again from the new place.
second = f"{HOME}/apps/moved"
shutil.move(first, second)
subprocess.run([f"{second}/install.sh"], check=True, stdout=subprocess.DEVNULL)
subprocess.Popen(["gio", "open", "gelabber://127.0.0.1:27464/"], stdout=subprocess.DEVNULL)
w = until("after a move the entry leads to the new place", window)
assert run("sh", "-c", "readlink /proc/$(pgrep -x gelabber-blood)/exe") == f"{second}/gelabber-blood"
close(w)

subprocess.run([f"{second}/install.sh", "--remove"], check=True, stdout=subprocess.DEVNULL)
assert files() == before, set(files()) ^ set(before)
assert glob.glob(f"{CONFIG}/private/state.json"), "the settings stay"
print("ok: removed without a trace, the settings stay")
