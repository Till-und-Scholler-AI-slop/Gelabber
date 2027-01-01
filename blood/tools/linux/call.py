"""Two desktop programs call each other through the real server, over sound cards that PulseAudio only pretends:
tools/linux/desk.sh tools/linux/call.py. Each speaks once, and the other one has to hear it. Then one is muted by a key that only
the desktop saw. Before that one of them sends a film and plays it."""
import array
import glob
import json
import math
import os
import sqlite3
import subprocess
import time

import dbus
from desktop import Desk, answers, click, front, keys, picture, run, shines, until, write

PORT = 27465
RATE = 48000
PLAY, FILM = (538, 412), (500, 420)
MONO = ["--format=s16le", f"--rate={RATE}", "--channels=1"]
os.environ["PULSE_RUNTIME_PATH"] = "/tmp/desk/pulse"


def program(who, host):
    """Everyone has settings and sound cards of their own. The keyring knows a session by the host, so that differs, too."""
    env = {**os.environ, "GELABBER_CONFIG_DIR": f"/tmp/desk/{who}", "PULSE_SINK": f"{who}_out", "PULSE_SOURCE": f"{who}_mic.monitor", "GELABBER_LOG": "debug", "GELABBER_MEDIA_LOG": "1"}
    before = front()
    p = subprocess.Popen([".out/host.program", "--server", f"http://{host}:{PORT}"], env=env)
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
    os.makedirs("/tmp/desk/a/private", mode=0o700)
    with open("/tmp/desk/a/private/state.json", "w") as f:
        binds = [{"act": "Mute", "key": {"key": "F8", "code": "F8"}}, {"act": "Leave", "key": {"key": "Mouse5", "code": "Mouse5"}}]
        json.dump({"saved": [{"key": "call-keys", "value": json.dumps(binds)}]}, f)
    p, a, _ = program("a", "127.0.0.1")
    started.append(p)
    register(a, "Till", "till@example.org")
    click(a, 694, 438)
    until("the dialog for a new server is drawn", lambda: shines(830, 540, 160))
    write("Sofa")
    keys("Return")
    code = until("the new server has an invite", invite)
    until("its dialog is drawn", lambda: shines(800, 350))
    # A link that nobody copied is gone with the dialog.
    click(a, 770, 305)
    run("sleep", "1")
    keys("Escape")

    p, b, env = program("b", "localhost")
    started.append(p)
    register(b, "Mira", "mira@example.org")
    subprocess.run([".out/host.program", f"gelabber://localhost:{PORT}/invite/{code}"], env=env, check=True, timeout=30)
    until("the link opens the invite", lambda: shines(855, 520))
    keys("Return")
    until("both are on the server", lambda: "Sofa" in run("xdotool", "getwindowname", b))
    run("sleep", "2")
    picture("joined")

    # A film from somebody's phone, through the readers of GStreamer.
    run("wmctrl", "-ia", a)
    click(a, 142, 154)
    until("the text channel is open", lambda: "allgemein" in run("xdotool", "getwindowname", a))
    desk.portal.files = [os.path.abspath("tools/linux/film.mp4")]
    click(a, 343, 763)
    until("the film waits to be sent", lambda: shines(1001, 794))
    keys("Return")
    until("it is sent", lambda: not shines(1001, 794))
    run("sleep", "1")
    picture("film-sent")
    ear = subprocess.Popen(["parec", "--device=a_out.monitor", *MONO], stdout=open("/tmp/desk/film.raw", "wb"))
    click(a, *PLAY)
    until("the film shows its colour", lambda: shines(*FILM))
    run("sleep", "2")
    picture("film")
    ear.terminate()
    ear.wait()
    assert loud("/tmp/desk/film.raw") > 1000, loud("/tmp/desk/film.raw")
    print(f"ok: a film plays with its sound ({loud('/tmp/desk/film.raw'):.0f})", flush=True)
    # At its end it lets go of the sound card.
    until("the film is over", lambda: not run("pactl", "list", "short", "sink-inputs"))

    for w in (b, a):
        run("wmctrl", "-ia", w)
        run("sleep", "1")
        click(w, 154, 234)
        until("the voice channel is open", lambda: shines(600, 812))
        click(w, 586, 767)
        until("it is joined", lambda: not shines(600, 812))
    until("both use their sound cards", lambda: len(run("pactl", "list", "short", "source-outputs").split("\n")) == 2 == len(run("pactl", "list", "short", "sink-inputs").split("\n")))
    with open("/tmp/desk/speech.raw", "wb") as f:
        f.write(speech(8))

    def says(speaker):
        """How loud each of them gets what one of them says."""
        ears = [subprocess.Popen(["parec", f"--device={x}_out.monitor", *MONO], stdout=open(f"/tmp/desk/{speaker}-{x}.raw", "wb")) for x in "ab"]
        # The sounds of joining and muting are over.
        time.sleep(3)
        for x in "ab":
            os.truncate(f"/tmp/desk/{speaker}-{x}.raw", 0)
        subprocess.run(["pacat", f"--device={speaker}_mic", *MONO, "/tmp/desk/speech.raw"], check=True)
        picture(f"{speaker}-speaks")
        for e in ears:
            e.terminate()
            e.wait()
        return {x: loud(f"/tmp/desk/{speaker}-{x}.raw") for x in "ab"}

    for speaker, listener in (("a", "b"), ("b", "a")):
        got = says(speaker)
        assert got[listener] > 300 and got[speaker] < 30, (speaker, got)
        print(f"ok: {listener} hears {speaker} ({got[listener]:.0f}), and {speaker} hears nothing ({got[speaker]:.0f})", flush=True)

    # The portal knows no buttons of a mouse, so hanging up has no wish: people assign it in the settings of their desktop.
    until("the desktop holds the keys", lambda: list(desk.portal.keys) == ["mute", "leave"])
    assert desk.portal.keys["mute"]["preferred_trigger"] == "F8" and "preferred_trigger" not in desk.portal.keys["leave"], desk.portal.keys
    run("wmctrl", "-ia", b)
    for muted in (True, False):
        desk.portal.Activated(desk.portal.session, "mute", dbus.UInt64(0), dbus.Dictionary({}, signature="sv"))
        desk.portal.Deactivated(desk.portal.session, "mute", dbus.UInt64(0), dbus.Dictionary({}, signature="sv"))
        got = says("a")
        assert (got["b"] < 30) == muted, (muted, got)
        print(f"ok: the key works while another window is in front: b hears {got['b']:.0f}", flush=True)
finally:
    for p in [*started, server, keyring]:
        p.terminate()
    subprocess.run(["pulseaudio", "--kill"], stderr=subprocess.DEVNULL)
