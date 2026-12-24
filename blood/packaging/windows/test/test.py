"""Plays test.sh inside its container."""
import os
import subprocess
import time

HOME = os.path.expanduser("~/.wine/drive_c/users/person")
APP = f"{HOME}/AppData/Local/Gelabber (Blood)"
AT = "C:\\users\\person\\AppData\\Local\\Gelabber (Blood)"
SETTINGS = f"{HOME}/AppData/Roaming/gelabber-blood"
START = f"{HOME}/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Gelabber (Blood).lnk"
DESKTOP = f"{HOME}/Desktop/Gelabber (Blood).lnk"
CURRENT = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion"
UNINSTALL = f"{CURRENT}\\Uninstall\\Gelabber (Blood)"
SCHEME = "HKCU\\Software\\Classes\\gelabber"
NOTE = "HKCU\\Software\\Gelabber\\Gelabber (Blood)"
FILES = {"gelabber.exe", "icon.ico", "README.txt", "THIRD-PARTY-NOTICES.txt", "uninstall.exe"}


def until(what, ask, seconds=600):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        got = ask()
        if got:
            print(f"ok: {what}", flush=True)
            return got
        time.sleep(0.1)
    picture("failed")
    raise SystemExit(f"FAILED: {what}")


def picture(name):
    subprocess.run(["import", "-window", "root", f"/t/{name}.png"])


def wine(*args):
    return subprocess.run(["wine", *args], capture_output=True)


def registry():
    """Everything of the person below Software, read at once: under an emulator each start of Wine takes seconds."""
    if wine("reg", "export", "HKCU\\Software", "C:\\all.reg", "/y").returncode != 0:
        return {}
    with open(os.path.expanduser("~/.wine/drive_c/all.reg"), encoding="utf-16") as f:
        text = f.read()
    keys, at = {}, None
    for line in text.splitlines():
        if line.startswith("["):
            at = keys.setdefault(line[1:-1].replace("HKEY_CURRENT_USER", "HKCU"), {})
        elif "=" in line and at is not None:
            name, content = line.split("=", 1)
            unquote = lambda x: x[1:-1].replace('\\"', '"').replace("\\\\", "\\") if x.startswith('"') else x
            at["" if name == "@" else unquote(name)] = unquote(content)
    return keys


def set_value(key, name, text):
    assert wine("reg", "add", key, "/v", name, "/d", text, "/f").returncode == 0


def runs():
    return subprocess.run(["pgrep", "-f", "^[A-Za-z]:.*gelabber.exe"], capture_output=True, text=True).stdout.split()


def leads_to(link):
    with open(link, "rb") as f:
        data = f.read()
    assert f"{AT}\\gelabber.exe".encode() in data or f"{AT}\\gelabber.exe".encode("utf-16-le") in data, link
    # The same name as the window's, or Windows shows two buttons for one program.
    assert "io.github.till-und-scholler-ai-slop.gelabber-blood".encode("utf-16-le") in data, link


def installed(*links):
    assert set(os.listdir(APP)) == FILES, os.listdir(APP)
    keys = registry()
    assert keys[UNINSTALL]["InstallLocation"] == f'"{AT}"' and keys[UNINSTALL]["DisplayVersion"]
    assert keys[f"{SCHEME}\\shell\\open\\command"][""] == f'"{AT}\\gelabber.exe" "%1"' and "URL Protocol" in keys[SCHEME]
    assert keys[NOTE][""] == AT
    for link in (START, DESKTOP):
        assert os.path.exists(link) == (link in links), link
    for link in links:
        leads_to(link)


def removed(settings):
    until("everything is removed", lambda: not os.path.exists(APP))
    keys = registry()
    left = [x for x in (START, DESKTOP) if os.path.exists(x)] + [k for k in (UNINSTALL, SCHEME) if k in keys]
    left += [k for k in ("Run", "Explorer\\StartupApproved\\Run") if "Gelabber (Blood)" in keys.get(f"{CURRENT}\\{k}", {})]
    assert not left, left
    assert os.path.exists(SETTINGS) == settings and (NOTE in keys) == settings
    assert (wine("/t/secret.exe", "has", "Gelabber (Blood)/session chat.example.org").returncode == 0) == settings
    assert wine("/t/secret.exe", "has", "Another program").returncode == 0


def start_with_windows():
    for key in ("Run", "Explorer\\StartupApproved\\Run"):
        set_value(f"{CURRENT}\\{key}", "Gelabber (Blood)", "x")


subprocess.Popen(["Xvfb", ":89", "-screen", "0", "1024x768x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
until("the screen is there", lambda: subprocess.run(["xdotool", "getmouselocation"], capture_output=True).returncode == 0)
subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
for name in ("Gelabber (Blood)/session chat.example.org", "Another program"):
    assert wine("/t/secret.exe", "put", name).returncode == 0

assert wine("/t/setup.exe", "/S").returncode == 0
installed(START, DESKTOP)
print("ok: installed without a question")

subprocess.Popen(["wine", f"{AT}\\gelabber.exe", "--server", "https://chat.example.org"], stdout=open("/t/app.log", "w"), stderr=subprocess.STDOUT)
old = until("the program runs", runs)
until("it keeps its settings", lambda: os.path.exists(f"{SETTINGS}/private"))

# As the program's updater calls it, while the program runs and after the person threw a link away.
os.remove(DESKTOP)
setup = subprocess.Popen(["wine", "/t/setup.exe", "/P", "/UPDATE", "/R", "/ARGS", "--server", '"https://other.example.org"', f"/D={AT}"])
until("the update ends the program and starts the new one", lambda: setup.poll() == 0 and runs() and not set(runs()) & set(old))
installed(START)
log = f"{SETTINGS}/gelabber.log"
until("the new one got the arguments of the old one", lambda: "other.example.org" in open("/proc/%s/cmdline" % runs()[0]).read())

start_with_windows()
assert wine(f"{AT}\\uninstall.exe", "/S").returncode == 0
removed(settings=True)
assert not runs()

# By hand: the person says yes to everything.
assert wine("/t/setup.exe", "/S").returncode == 0
start_with_windows()
subprocess.Popen(["wine", f"{AT}\\uninstall.exe"])
until("the uninstaller asks", lambda: subprocess.run(["xdotool", "search", "--name", "Uninstall"], capture_output=True, text=True).stdout)
picture("1-uninstall")
subprocess.run(["xdotool", "key", "Return"])
until("it asks about settings and sign-in", lambda: not os.path.exists(APP))
time.sleep(1)
picture("2-settings")
subprocess.run(["xdotool", "key", "alt+y"])
until("the settings are gone", lambda: not os.path.exists(SETTINGS))
time.sleep(1)
removed(settings=False)

# Links that another program took stay with it.
assert wine("/t/setup.exe", "/S").returncode == 0
wine("reg", "add", f"{SCHEME}\\shell\\open\\command", "/ve", "/d", "other.exe", "/f")
assert wine(f"{AT}\\uninstall.exe", "/S").returncode == 0
until("removed again", lambda: not os.path.exists(APP))
assert registry()[f"{SCHEME}\\shell\\open\\command"][""] == "other.exe"
print("ok: installed, updated and removed")
