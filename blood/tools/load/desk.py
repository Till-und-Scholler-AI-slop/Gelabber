#!/usr/bin/env python3
"""usage: desk.py [SECONDS] : what the desktop program needs at rest, without a visible window: at the sign-in, in a channel with 50 messages
that were just drawn, and the same in a call alone. The machine it runs on is pretended (`tools.ride ... follow`): no sound, no camera,
no picture on a screen. So this is the program's own work, without what macOS needs to show a window.
Build first: tools/build.sh gelabber.main, tools/build.sh tools.ride.main."""
import json, os, subprocess, sys, tempfile, time
sys.argv, seconds = ["run.py", "blood"], float(sys.argv[1]) if len(sys.argv) > 1 else 20
HERE = os.path.dirname(os.path.abspath(__file__))
src = open(f"{HERE}/run.py").read().split("# ---- the parts")[0]
exec(compile(src, "run.py", "exec"))  # `native`, `Blood`: how run.py measures a process and starts the server

server = Blood(); server.begin()
folder = tempfile.mkdtemp(prefix="gelabber-desk-", dir="/private/tmp")
ride = subprocess.Popen([f"{HERE}/../../.out/tools.ride", f"http://localhost:{server.port}", folder, "follow"], stdout=subprocess.DEVNULL, stderr=open(f"{folder}/err", "w"))
def do(*steps):
    if os.path.exists(f"{folder}/did"): os.remove(f"{folder}/did")
    open(f"{folder}/do.part", "w").write("\n".join(steps) + "\n"); os.rename(f"{folder}/do.part", f"{folder}/do")
    until("the desktop program", lambda: os.path.exists(f"{folder}/did") or ride.poll() is not None, 60, 0.05)
    said = open(f"{folder}/did").read() if os.path.exists(f"{folder}/did") else open(f"{folder}/err").read()
    if "names" in steps or os.environ.get("SHOW"): print(said[-1500:])
def rest(what):
    time.sleep(5)  # what the last step began ends first
    do("pace 500")  # the test program looks for new steps 140 times a second otherwise, and the real one waits until something happens
    a = native(ride.pid); time.sleep(seconds); b = native(ride.pid)
    print(json.dumps({"part": what, "seconds": seconds, "cpu_percent": round((b["cpu"] - a["cpu"]) / seconds * 100, 2), "mb": round(b["mb"], 1), "load": round(os.getloadavg()[0], 1)}), flush=True)
    do("pace 2")
try:
    do("has E-Mail-Adresse"); rest("sign-in")
    do("press Konto erstellen", "has Anzeigename", "type Anzeigename | Till", "type E-Mail-Adresse | till@example.org", "type Passwort | right horse", "press Konto erstellen", "says Du bist noch auf keinem Server",
       "press Server erstellen", "type Name des Servers | Sofa", "press Erstellen", "press Schließen", "press Kanal in „Textkanäle“ erstellen", "type Name des Kanals | Fotos", "press Erstellen", "has Nachricht an #fotos")
    do(*[s for i in range(50) for s in (f"type Nachricht an #fotos | Nachricht Nummer {i} über den Umzug", "press Senden")], "says Nummer 49"); rest("channel")
    do("press Kanal in „Sprachkanäle“ erstellen", "press Sprache", "type Name des Kanals | Küche", "press Erstellen", "press Küche", "press Beitreten", "says Till"); rest("call alone")
finally:
    ride.kill(); ride.wait(); server.close(); subprocess.run(["rm", "-r", folder])
