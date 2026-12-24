"""Two desktop programs call each other through the real server, over sound cards that PulseAudio only pretends:
tools/linux/desk.sh tools/linux/call.py. Each speaks once, and the other one has to hear it."""
import array
import glob
import math
import os
import sqlite3
import subprocess
import time

from desktop import Desk, answers, click, front, keys, picture, run, shines, until, write

PORT = 27465
RATE = 48000
MONO = ["--format=s16le", f"--rate={RATE}", "--channels=1"]
os.environ["PULSE_RUNTIME_PATH"] = "/tmp/desk/pulse"


def program(who, host):
    """Everyone has settings and sound cards of their own. The keyring knows a session by the host, so that differs, too."""
    env = {**os.environ, "GELABBER_CONFIG_DIR": f"/tmp/desk/{who}", "PULSE_SINK": f"{who}_out", "PULSE_SOURCE": f"{who}_mic.monitor", "GELABBER_LOG": "debug", "GELABBER_MEDIA_LOG": "1"}
    before = front()
    p = subprocess.Popen([".out/host.window", "--server", f"http://{host}:{PORT}"], env=env)
    w = until(f"the window of {who} is there", lambda: front() != before and front())
    run("wmctrl", "-ir", w, "-e", "0,59,37,-1,-1")
    return p, w, env


def register(w, name, mail):
    until("the sign-in is drawn", lambda: shines(560, 450))
    click(w, 699, 613)
    until("the form for a new account is drawn", lambda: shines(560, 642))
    for text in [name, "", mail]:
        write(text)
        keys("Tab")
    write("right horse")
    keys("Return")
    until(f"{name} has an account", lambda: shines(790, 514))


def invite():
    for path in glob.glob("/tmp/desk/data/**/*", recursive=True):
        try:
            with sqlite3.connect(f"file:{path}?mode=ro", uri=True) as c:
                return c.execute("SELECT code FROM invites").fetchone()[0]
        except (sqlite3.Error, TypeError):
            pass


def speech(seconds):
    """Something with the pitch, the overtones and the pauses of a voice, or the voice gate keeps it out."""
    out = array.array("h")
    for i in range(RATE * seconds):
        t = i / RATE
        pitch = 140 * (1 + 0.05 * math.sin(4 * math.pi * t))
        out.append(int(3500 * max(0, math.sin(6 * math.pi * t)) * sum(math.sin(2 * math.pi * pitch * k * t) / k for k in range(1, 12))))
    return out.tobytes()


def loud(path):
    with open(path, "rb") as f:
        a = array.array("h", f.read())
    return math.sqrt(sum(x * x for x in a[::7]) / max(1, len(a[::7])))


subprocess.run(["pulseaudio", "-n", "--daemonize=yes", "--exit-idle-time=-1", "--load=module-native-protocol-unix"], check=True, stderr=subprocess.DEVNULL)
for card in ("a_out", "a_mic", "b_out", "b_mic"):
    subprocess.run(["pactl", "load-module", "module-null-sink", f"sink_name={card}", f"rate={RATE}"], check=True, stdout=subprocess.DEVNULL)
keyring = subprocess.Popen(["gnome-keyring-daemon", "--foreground", "--unlock", "--components=secrets"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
keyring.stdin.write(b"hub")
keyring.stdin.close()
server = subprocess.Popen([".out/gelabber"], env={**os.environ, "GELABBER_ADDRESS": f"127.0.0.1:{PORT}", "GELABBER_DATA": "/tmp/desk/data"}, stdout=open("/tmp/desk/server.log", "w"), stderr=subprocess.STDOUT)
desk = Desk()
started = []
try:
    until("the server answers", lambda: answers(f"http://127.0.0.1:{PORT}"))
    p, a, _ = program("a", "127.0.0.1")
    started.append(p)
    register(a, "Till", "till@example.org")
    click(a, 792, 457)
    until("the dialog for a new server is drawn", lambda: shines(830, 532))
    write("Sofa")
    keys("Return")
    until("the server is open", lambda: "allgemein" in run("xdotool", "getwindowname", a))
    click(a, 270, 25)
    run("sleep", "1")
    click(a, 340, 182)
    code = until("there is an invite", invite)
    until("its dialog is drawn", lambda: shines(772, 350))
    # A link that nobody copied is gone with the dialog.
    click(a, 770, 305)
    run("sleep", "1")
    keys("Escape")

    p, b, env = program("b", "localhost")
    started.append(p)
    register(b, "Mira", "mira@example.org")
    subprocess.run([".out/host.window", f"gelabber://localhost:{PORT}/invite/{code}"], env=env, check=True, timeout=30)
    until("the link opens the invite", lambda: shines(820, 510))
    keys("Return")
    until("both are on the server", lambda: "allgemein" in run("xdotool", "getwindowname", b))
    for w, y in ((b, 162), (a, 186)):
        run("wmctrl", "-ia", w)
        run("sleep", "1")
        click(w, 154, y)
        until("the voice channel is open", lambda: shines(600, 812))
        click(w, 586, 767)
        until("it is joined", lambda: not shines(600, 812))
    until("both use their sound cards", lambda: len(run("pactl", "list", "short", "source-outputs").split("\n")) == 2 == len(run("pactl", "list", "short", "sink-inputs").split("\n")))
    with open("/tmp/desk/speech.raw", "wb") as f:
        f.write(speech(8))
    for speaker, listener in (("a", "b"), ("b", "a")):
        ears = [subprocess.Popen(["parec", f"--device={x}_out.monitor", *MONO], stdout=open(f"/tmp/desk/{speaker}-{x}.raw", "wb")) for x in "ab"]
        # The sounds of joining are over.
        time.sleep(3)
        for x in "ab":
            os.truncate(f"/tmp/desk/{speaker}-{x}.raw", 0)
        subprocess.run(["pacat", f"--device={speaker}_mic", *MONO, "/tmp/desk/speech.raw"], check=True)
        picture(f"{speaker}-speaks")
        for e in ears:
            e.terminate()
            e.wait()
        heard, own = loud(f"/tmp/desk/{speaker}-{listener}.raw"), loud(f"/tmp/desk/{speaker}-{speaker}.raw")
        assert heard > 300 and own < 30, (speaker, heard, own)
        print(f"ok: {listener} hears {speaker} ({heard:.0f}), and {speaker} hears nothing ({own:.0f})", flush=True)
finally:
    for p in [*started, server, keyring]:
        p.terminate()
    subprocess.run(["pulseaudio", "--kill"], stderr=subprocess.DEVNULL)
