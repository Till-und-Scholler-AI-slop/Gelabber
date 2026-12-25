#!/usr/bin/env python3
"""usage: run.py blood|rust WHAT [WHAT...] : one server with a new database, the load, and what every process of it needs.

WHAT: people=N (makes the people, then the parts that follow), idle, steady, most, storm, history=N, read, many (somebody joins 40 servers), signin, run=LABEL, restart, why=READERS:RATE (what the server waits for)
Prints one line of JSON for each part and appends it to $LOAD_OUT. Environment:
  BLOOD   the program of the Blood server (.out/gelabber)
  RUST    a checkout of the Rust version with backend/target/release built
  LOAD    the load generator (cargo build --release in this folder)
  LINUX   a folder with `load`, `gelabber-api` and the Blood program (BLOOD names it) for Linux, from linux.sh: then everything runs in containers on one
          network, as in production. Without it the servers run on this computer and reach the databases over Docker's port forward,
          which Colima sends through SSH: that slows the Rust server down, not Blood.
  LOAD_STEPS  the steps of `most`, as READERS:RATE,RATE,...;READERS:...
Postgres, Redis and MinIO run in containers of their own with the settings of deploy/compose/compose.yaml, on free ports. Everything
is on 127.0.0.1 and goes away at the end."""
import collections, ctypes, json, os, re, shutil, signal, socket, subprocess, sys, tempfile, threading, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
HOME = os.path.expanduser("~/.local/share/gelabber-blood/measure")
BLOOD = os.environ.get("BLOOD") or ("gelabber" if os.environ.get("LINUX") else os.path.join(HERE, "../../.out/gelabber"))
RUST = os.environ.get("RUST", f"{HOME}/rust")
LOAD = os.environ.get("LOAD", f"{HOME}/load/target/release/load")
OUT = os.environ.get("LOAD_OUT", f"{HOME}/load/results.jsonl")
MINIO = "ghcr.io/till-und-scholler-ai-slop/gelabber/minio:RELEASE.2025-10-15T17-29-55Z"
STEPS = os.environ.get("LOAD_STEPS", "5:250,500,1000,1500,2000,3000,4000;50:100,250,500,750,1000,1500,2000;500:25,50,100,200,400,800")

# ---- what a process needs

class Usage(ctypes.Structure):  # rusage_info_v2 of <sys/resource.h>
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [(n, ctypes.c_uint64) for n in ("user", "system", "pkg_idle", "interrupt", "pageins", "wired", "resident", "footprint", "start", "exit", "child_user", "child_system", "child_pkg", "child_intr", "child_pageins", "child_elapsed", "read", "written")]
class Base(ctypes.Structure): _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]
libc = ctypes.CDLL(None); base = Base(); libc.mach_timebase_info(ctypes.byref(base))
def native(pid):
    u = Usage()
    if libc.proc_pid_rusage(pid, 2, ctypes.byref(u)): return None
    return {"cpu": (u.user + u.system) * base.numer / base.denom / 1e9, "mb": u.footprint / 1e6, "written_mb": u.written / 1e6}

def box(name):
    said = subprocess.run(["docker", "exec", name, "sh", "-c", "cat /sys/fs/cgroup/cpu.stat /sys/fs/cgroup/memory.stat; echo current $(cat /sys/fs/cgroup/memory.current)"], stdout=subprocess.PIPE, text=True).stdout
    f = dict(l.split()[:2] for l in said.splitlines() if len(l.split()) == 2)
    if "usage_usec" not in f: return None
    return {"cpu": int(f["usage_usec"]) / 1e6, "mb": (int(f["anon"]) + int(f["shmem"])) / 1e6, "with_files_mb": int(f["current"]) / 1e6}

LINUX = os.environ.get("LINUX", "")
def docker(*a, **k): return subprocess.run(["docker", *a], stdout=subprocess.PIPE, text=True, check=True, **k).stdout.strip()

def vm():
    """The virtual machine of Docker: what its containers cost the Mac, with all others in it."""
    pids = subprocess.run(["pgrep", "-f", "com.apple.Virtualization.VirtualMachine"], stdout=subprocess.PIPE, text=True).stdout.split()
    return max((native(int(p)) or {"cpu": 0} for p in pids), key=lambda u: u["cpu"], default={"cpu": 0})["cpu"]

class Ticks(ctypes.Structure): _fields_ = [(n, ctypes.c_uint32) for n in ("user", "system", "idle", "nice")]
libc.mach_host_self.restype = ctypes.c_uint32
def busy():
    """Seconds of processor time that the whole Mac has used, each processor counted by itself."""
    t, n = Ticks(), ctypes.c_uint32(4)
    libc.host_statistics(libc.mach_host_self(), 3, ctypes.byref(t), ctypes.byref(n))
    return (t.user + t.system + t.nice) / os.sysconf("SC_CLK_TCK")

def free_port():
    with socket.socket() as s:
        while True:
            p = 20000 + int.from_bytes(os.urandom(2)) % 9000
            try: s.bind(("127.0.0.1", p)); return p
            except OSError: s.close(); s = socket.socket()

def answers(url):
    try: return urllib.request.urlopen(url, timeout=1).status == 200
    except Exception: return False
def until(what, ok, seconds=60, step=0.005):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if ok(): return
        time.sleep(step)
    sys.exit(f"{what} did not come within {seconds} s")

# ---- the two servers

class Server:
    def __init__(s): s.dir = tempfile.mkdtemp(prefix="gelabber-load-", dir="/private/tmp"); s.port = free_port(); s.programs = {}; s.boxes = {}
    def spawn(s, name, argv, env):
        log = open(f"{s.dir}/{name}.log", "ab")
        s.programs[name] = subprocess.Popen(argv, env={**os.environ, **env}, cwd=s.dir, stdout=log, stderr=log)
    def end(s, name):
        p = s.programs.pop(name); p.send_signal(signal.SIGTERM)
        try: p.wait(15)
        except subprocess.TimeoutExpired: p.kill(); p.wait()
    def look(s): return {**{n: native(p.pid) for n, p in s.programs.items()}, **{n: box(b) for n, b in s.boxes.items()}}
    def close(s):
        for n in list(s.programs): s.end(n)
        for b in s.boxes.values(): subprocess.run(["docker", "rm", "-f", "-v", b], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        shutil.rmtree(s.dir)

class Boxed(Server):
    """Every part in a container of its own. The network has no way out, and nothing is published."""
    def __init__(s):
        super().__init__(); s.port = 8080; s.net = f"load-{os.getpid()}"
        docker("network", "create", "--internal", s.net); os.chmod(s.dir, 0o777)
    def put(s, name, image, argv, *a):
        s.boxes[name] = f"{s.net}-{name}"
        docker("run", "-d", "--name", s.boxes[name], "--network", s.net, "--network-alias", name, "--sysctl", "net.core.somaxconn=4096", "--ulimit", "nofile=65536:65536", *a, image, *argv, stderr=subprocess.DEVNULL)
    def ready(s): return subprocess.run(["docker", "exec", s.boxes[s.main], "bash", "-c", f"exec 3<>/dev/tcp/127.0.0.1/8080 && printf 'GET /ready HTTP/1.1\\r\\nHost: localhost\\r\\nConnection: close\\r\\n\\r\\n' >&3 && read -r _ code _ <&3 && [ \"$code\" = 200 ]"], stderr=subprocess.DEVNULL).returncode == 0
    def end(s, name): docker("stop", "-t", "15", s.boxes[name])
    def begin_main(s): docker("start", s.boxes[s.main]); until("the server", s.ready)
    def close(s):
        if os.environ.get("LOAD_LOGS"):
            for n, b in s.boxes.items(): open(f"{os.environ['LOAD_LOGS']}/{n}.log", "wb").write(subprocess.run(["docker", "logs", b], stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout)
        super().close(); subprocess.run(["docker", "network", "rm", s.net], stdout=subprocess.DEVNULL)
    def crowd(s):
        return ["docker", "run", "--rm", "-i", "--name", f"{s.net}-crowd", "--network", s.net, "--ulimit", "nofile=65536:65536", "--memory", "1g", "-v", f"{LINUX}:/linux:ro", "-v", f"{s.dir}:/state", "-e", f"LOAD_HOST={s.main}", IMAGE, "/linux/load", side, "8080", "/state/people.json"]

IMAGE = "public.ecr.aws/docker/library/rust:1.100.1-slim-trixie"  # only for its glibc and Bash
class BoxedBlood(Boxed):
    main = "gelabber"
    def begin(s):
        # The image has the web client, which the server holds in its memory.
        env = {"GELABBER_ADDRESS": "0.0.0.0:8080", "GELABBER_PUBLIC": "http://localhost:8080", "GELABBER_OPERATORS": "op@example.org"}
        s.put("gelabber", "gelabber:latest", ["/linux/" + BLOOD], *[x for k, v in env.items() for x in ("-e", f"{k}={v}")], "-v", f"{LINUX}:/linux:ro", "--memory", "3g")
        until("the server", s.ready)
class BoxedRust(Boxed):
    main = "api"
    def begin(s):
        s.put("postgres", "postgres:19.0-alpine3.24", POSTGRES, "--memory", "3g", "-e", "POSTGRES_USER=gelabber", "-e", "POSTGRES_PASSWORD=gelabber", "-e", "POSTGRES_DB=gelabber")
        s.put("redis", "redis:8.12.2-alpine", REDIS, "--memory", "1g")
        s.put("minio", MINIO, ["server", "/data"], "--memory", "1g", "-e", "MINIO_ROOT_USER=gelabber", "-e", "MINIO_ROOT_PASSWORD=gelabbergelabber")
        until("Postgres", lambda: subprocess.run(["docker", "exec", s.boxes["postgres"], "pg_isready", "-q", "-h", "127.0.0.1", "-U", "gelabber"]).returncode == 0, step=0.2)
        docker("exec", s.boxes["minio"], "sh", "-c", "mkdir -p /data/gelabber")
        env = {"API_ADDR": "0.0.0.0:8080", "API_ALLOW_PLAIN_HTTP": "true", "REDIS_URL": "redis://redis:6379", "DATABASE_URL": "postgres://gelabber:gelabber@postgres:5432/gelabber", "MINIO_ENDPOINT": "http://minio:9000", "MINIO_PUBLIC_ENDPOINT": "http://localhost:9000", "MINIO_ROOT_USER": "gelabber", "MINIO_ROOT_PASSWORD": "gelabbergelabber", "MINIO_BUCKET": "gelabber", **OFF}
        s.put("api", IMAGE, ["/linux/gelabber-api"], *[x for k, v in env.items() for x in ("-e", f"{k}={v}")], "-v", f"{LINUX}:/linux:ro", "--memory", "3g")
        until("the server", s.ready)

OFF = {f"API_RATE_{k}": "0" for k in ("AUTH_PER_MIN", "API_PER_MIN", "MSG_PER_MIN", "WS_FRAMES_PER_MIN", "WS_PRESENCE_PER_MIN", "WS_SIG_PER_MIN")}
class Blood(Server):
    main = "gelabber"
    def crowd(s): return [LOAD, side, str(s.port), f"{s.dir}/people.json"]
    def begin(s):
        os.makedirs(f"{s.dir}/web", exist_ok=True); open(f"{s.dir}/web/index.html", "w").write("<!doctype html><title>x</title>")
        s.begin_main()
    def begin_main(s):
        s.spawn("gelabber", [os.path.abspath(BLOOD)], {"GELABBER_ADDRESS": f"127.0.0.1:{s.port}", "GELABBER_PUBLIC": f"http://localhost:{s.port}", "GELABBER_DATA": f"{s.dir}/data", "GELABBER_WEB": f"{s.dir}/web", "GELABBER_OPERATORS": "op@example.org", "GELABBER_CALLS": f"127.0.0.1:{s.port + 1}"})
        until("the Blood server", lambda: answers(f"http://127.0.0.1:{s.port}/ready"))

class Rust(Server):
    main = "api"
    def crowd(s): return [LOAD, side, str(s.port), f"{s.dir}/people.json"]
    def begin(s):
        me = f"load-{os.getpid()}"; pg, redis, minio = free_port(), free_port(), free_port()
        run = lambda name, port, inner, *a: (s.boxes.__setitem__(name, f"{me}-{name}"), subprocess.run(["docker", "run", "-d", "--name", f"{me}-{name}", "-p", f"127.0.0.1:{port}:{inner}", *a], stdout=subprocess.DEVNULL, check=True))
        run("postgres", pg, 5432, "--memory", "3g", "--shm-size", "256m", "-e", "POSTGRES_USER=gelabber", "-e", "POSTGRES_PASSWORD=gelabber", "-e", "POSTGRES_DB=gelabber", "postgres:19.0-alpine3.24", *POSTGRES)
        run("redis", redis, 6379, "--memory", "1g", "redis:8.12.2-alpine", *REDIS)
        run("minio", minio, 9000, "--memory", "1g", "-e", "MINIO_ROOT_USER=gelabber", "-e", "MINIO_ROOT_PASSWORD=gelabbergelabber", MINIO, "server", "/data")
        until("Postgres", lambda: subprocess.run(["docker", "exec", s.boxes["postgres"], "pg_isready", "-q", "-h", "127.0.0.1", "-U", "gelabber"]).returncode == 0, step=0.2)
        until("MinIO", lambda: answers(f"http://127.0.0.1:{minio}/minio/health/live"), step=0.2)
        subprocess.run(["docker", "exec", s.boxes["minio"], "sh", "-c", "mkdir -p /data/gelabber"], check=True)
        s.env = {"REDIS_URL": f"redis://127.0.0.1:{redis}", "DATABASE_URL": f"postgres://gelabber:gelabber@127.0.0.1:{pg}/gelabber", "MINIO_ENDPOINT": f"http://127.0.0.1:{minio}", "MINIO_PUBLIC_ENDPOINT": f"http://127.0.0.1:{minio}", "MINIO_ROOT_USER": "gelabber", "MINIO_ROOT_PASSWORD": "gelabbergelabber", "MINIO_BUCKET": "gelabber",
            **OFF}
        ice = free_port()
        s.spawn("media", [f"{RUST}/backend/target/release/gelabber-media"], {**s.env, "MEDIA_ADDR": f"127.0.0.1:{free_port()}", "MEDIA_ICE_BIND": f"127.0.0.1:{ice}", "MEDIA_ICE_PORT_MAX": str(ice), "MEDIA_WORKERS": "1", "MEDIA_ADVERTISED_IP": "127.0.0.1"})
        s.begin_main()
    def begin_main(s):
        s.spawn("api", [f"{RUST}/backend/target/release/gelabber-api"], {**s.env, "API_ADDR": f"127.0.0.1:{s.port}"})
        until("the Rust server", lambda: answers(f"http://127.0.0.1:{s.port}/ready"))

# ---- the parts

side, parts = sys.argv[1], sys.argv[2:]
signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))  # takes the containers away as well
COMPOSE = open(f"{RUST}/deploy/compose/compose.yaml").read() if side == "rust" else ""
def command_of(service):
    """The command that compose.yaml gives a service, so that its database is set up as in production."""
    block = re.search(rf"^  {service}:\n((?:    .*\n|\n)+)", COMPOSE, re.M).group(1)
    got = re.search(r"^    command:(.*\n(?:      .*\n)*)", block, re.M)
    if not got: return []
    text = re.sub(r"\$\{[A-Z_]+:-([^}]*)\}", r"\1", got.group(1)).strip()
    return json.loads(text) if text.startswith("[") else [l.strip()[2:].strip("\"'") for l in text.splitlines() if l.strip().startswith("- ")] or text.split()
if side == "rust": POSTGRES, REDIS = command_of("postgres"), command_of("redis")

server = {"blood": (Blood, BoxedBlood), "rust": (Rust, BoxedRust)}[side][bool(LINUX)]()
begun = time.monotonic()
def tell(part, **what):
    line = json.dumps({"side": side, "where": "linux" if LINUX else "mac", "run": os.environ.get("LOAD_RUN", ""), "part": part, "at": time.strftime("%H:%M:%S"), "load": round(os.getloadavg()[0], 1), **what})
    print(line, flush=True)
    with open(OUT, "a") as f: f.write(line + "\n")

try:
    server.begin()
    tell("start", postgres=POSTGRES if side == "rust" else None, redis=REDIS if side == "rust" else None)
    crowd = subprocess.Popen(server.crowd(), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    def ask(line):
        crowd.stdin.write(line + "\n"); crowd.stdin.flush()
        got = crowd.stdout.readline()
        if not got: sys.exit("the load generator ended")
        got = json.loads(got)
        if "error" in got: sys.exit(f"{line}: {got['error']}")
        return got
    def measured(part, line, **more):
        """Runs one command of the generator and tells what each process of the server used meanwhile."""
        a, m, t, all_of_it = server.look(), vm(), time.monotonic(), busy()
        most, done = {}, threading.Event()
        def watch():
            while not done.wait(0.5):
                for n, p in list(server.programs.items()):
                    if (u := native(p.pid)): most[n] = max(most.get(n, 0), u["mb"])
                if LINUX and not done.wait(1.5) and server.main in server.boxes: most[server.main] = max(most.get(server.main, 0), (box(server.boxes[server.main]) or {"mb": 0})["mb"])
        w = threading.Thread(target=watch, daemon=True); w.start()
        try: got = ask(line)
        finally: done.set(); w.join()
        b, took, m, all_of_it = server.look(), time.monotonic() - t, vm() - m, busy() - all_of_it
        use = {n: {"cpu_percent": round((b[n]["cpu"] - a[n]["cpu"]) / took * 100, 2), "mb": round(b[n]["mb"], 1), "most_mb": round(max(most.get(n, 0), b[n]["mb"]), 1)} for n in b if n in a and a[n] and b[n]}
        tell(part, **{"seconds": round(took, 1), **got, **more, "processes": use, "vm_cpu_percent": round(m / took * 100, 1), "others_cpu_percent": round((all_of_it - m) / took * 100)})
        return got
    def largest(people): return 500 if people >= 500 else 50 if people >= 50 else people
    def settle():
        """Postgres counts its tables by itself some minutes after they grew, and plans badly until then. In production that is long past."""
        if side == "rust": subprocess.run(["docker", "exec", server.boxes["postgres"], "psql", "-qU", "gelabber", "-c", "VACUUM ANALYZE"], check=True)
    def waits(seen, done):
        """What the server waits for while it works, looked at again and again: the sessions of Postgres, or the thread of the Blood server."""
        if side == "rust":
            q = "select coalesce(wait_event_type||':'||wait_event, 'works') || ' in ' || left(regexp_replace(query, '\\s+', ' ', 'g'), 40) from pg_stat_activity where backend_type='client backend' and state<>'idle' and pid<>pg_backend_pid() \\watch i=0.05 c=140"
            said = subprocess.run(["docker", "exec", "-i", server.boxes["postgres"], "psql", "-qAtU", "gelabber"], input=q + "\n", stdout=subprocess.PIPE, text=True).stdout
            seen.update(l for l in said.splitlines() if " in " in l)
        elif LINUX:
            said = subprocess.run(["docker", "exec", "--privileged", "-u", "0", server.boxes["gelabber"], "sh", "-c", "i=0; while [ $i -lt 350 ]; do read -r a < /proc/1/syscall; echo \"${a%% *}\"; sleep 0.02; i=$((i+1)); done"], stdout=subprocess.PIPE, text=True).stdout
            seen.update({"83": "fdatasync", "82": "fsync", "22": "waits for work", "441": "waits for work", "running": "works"}.get(l, l) for l in said.splitlines())
    def sync_ms():
        """How long the disk of the database takes to keep 8 KB, with the test program of Postgres in a container beside it."""
        if not LINUX: return None
        said = docker("run", "--rm", "--entrypoint", "pg_test_fsync", "-v", "/x", "-w", "/x", "postgres:19.0-alpine3.24", "-s", "1", "-f", "/x/t", stderr=subprocess.DEVNULL)
        got = re.search(r"fdatasync\s+([\d.]+) ops/sec", said)
        return round(1000 / float(got.group(1)), 3) if got else said[:200]
    people = 0
    for part in parts:
        name, _, value = part.partition("=")
        if name == "people":
            people = int(value); measured("seed", f"seed {people}", people=people)
            settle()
        elif name == "idle":
            measured("nobody", f"idle {value or 10}", people=0)
            measured("connect", f"connect {people}", people=people)
            time.sleep(3); measured("idle", f"idle {value or 20}", people=people)
        elif name == "connect": measured("connect", f"connect {people}", people=people)
        elif name == "steady":
            rate = value or "20"
            for readers in ([5, 50, 500] if people >= 500 else [5, 50] if people >= 50 else [people]):
                ask(f"open {readers}"); measured("steady", f"steady {readers} {rate} 15", people=people)
        elif name == "most":
            for group in STEPS.split(";"):
                readers, rates = group.split(":")
                if int(readers) > people: continue
                for rate in rates.split(","):
                    ask(f"open {readers}"); got = measured("most", f"steady {readers} {rate} 6", people=people)
                    if got.get("unfinished") or got.get("refused") or (got.get("last_ms") or {}).get("p99", 0) > 1000: break
        elif name == "why":
            readers, rate = value.split(":")
            ask(f"open {readers}"); seen, done = collections.Counter(), threading.Event()
            w = threading.Thread(target=lambda: waits(seen, done), daemon=True); w.start()
            got = ask(f"steady {readers} {rate} 8"); done.set(); w.join()
            tell("why", people=people, readers=int(readers), rate=int(rate), confirmed_ms=got.get("ack_ms"), waits=dict(seen.most_common(12)), sync=sync_ms())
        elif name == "storm":
            ask("storm"); t = time.time() * 1000; server.end(server.main); down = time.time() * 1000; server.begin_main(); up = time.time() * 1000
            got = measured("storm", f"back {people}", people=people, stop_ms=round(down - t), start_ms=round(up - down))
            tell("storm-times", people=people, after_ready_ms={k: round(got[k] - up) for k in ("first_back", "half_back", "last_back", "last_loaded") if got.get(k)})
        elif name == "history":
            ask("leave")
            measured("fill", f"fill {largest(people)} {value} 32", people=people)
            settle()
        elif name == "read":
            room = largest(people)
            measured("pages", f"pages {room} 100"); measured("search", f"search {room} 60 laterne quittenmus Kuchen+Umzug")
        elif name == "many": measured("many", "many 40")
        elif name == "signin": measured("signin", "signin 20")
        elif name == "run": os.environ["LOAD_RUN"] = value
        elif name == "restart": server.end(server.main); server.begin_main()
        else: sys.exit(f"{part}: no such part")
    crowd.stdin.close(); crowd.wait(10)
finally:
    if "crowd" in globals() and crowd.poll() is None: crowd.kill()
    if os.environ.get("LOAD_LOGS"):
        for n in os.listdir(server.dir):
            if n.endswith(".log"): shutil.copy(f"{server.dir}/{n}", os.environ["LOAD_LOGS"])
    server.close()
tell("end", minutes=round((time.monotonic() - begun) / 60, 1))
