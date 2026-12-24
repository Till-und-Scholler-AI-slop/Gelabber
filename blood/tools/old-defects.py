#!/usr/bin/env python3
"""usage: tools/old-defects.py [--history DIR] [--count 100] [--left-out]

Draws the sample of docs/comparison/old-defects.tsv from the history of the old version, the same one every time.

1. Every commit of v0.34 without merges whose subject starts with "fix", oldest first. A subject that came before
   (a fix carried to a second branch) is left out.
2. Subject and changed files put a commit into the first class of CLASSES that fits. Only the last class is drawn from.
3. Of its N commits, number i * N // COUNT for i = 0 .. COUNT - 1.
4. Whoever reads a drawn commit and finds that it belongs to a class of step 2 after all writes that into SWAPPED. The next
   commit by date that is not drawn yet takes its place. Nothing else is a reason to swap.

Prints: number in the class, commit, date, subject. With --left-out: how many commits each class has, and which."""
import argparse, os, re, subprocess

HISTORY = os.path.expanduser("~/.local/share/gelabber-blood/gelabber-history.git")
SWAPPED = {
    "42010c7f": "build: Compose did not start",
    "28bc0f68": "build: cargo inside Docker did not trust its server",
    "887cb0ab": "operation: Caddy in front of MinIO",
    "25ffcc34": "Postgres: a request waited for a second connection while it held the only one",
    "d9a467dc": "mediasoup: a call into its worker after the end",
    "a0178d32": "mediasoup: when its bandwidth probe runs",
    "ef107d3e": "build: an array was one entry short after a merge and did not compile",
}
SCOPE = r"^fix\([^)]*\b(%s)\b[^)]*\)"
TEST_FILE = re.compile(r"(^|/)(tests?|e2e|test-support|testkit|fixtures|smoke)(/|\.|_|-)|[._-](test|tests|spec|smoke)\.|/scripts/|(^|/)docs/|\.md$|^\.github/|^\.claude/|^\.agents/|^\.githooks/|/test_[^/]*$|_tests?\.rs$")
BUILD_FILE = re.compile(r"^\.github/|^deploy/|/packaging/|(^|/)Dockerfile|(^|/)Cargo\.(lock|toml)$|package(-lock)?\.json$|\.ya?ml$|^\.githooks/|^tools/|build\.rs$|\.md$|/scripts/")
TEXT_FILE = re.compile(r"/i18n/|/locales/|\.md$")
ABSENT = re.compile(r"mediasoup|postgres|\bredis\b|minio|gstreamer|pipewire|libwebrtc|\bmigrations?\b|\boutbox\b|\bRTP\b|\bTURN\b|\bSFU\b|\bSDP\b|simulcast|tauri|openssl|wgpu|"
                    r"\bsubscriber\b|\bconsumers?\b|\btransports?\b|layer probe|bandwidth probe|viewer transport|\bdeadlocks?\b|row lock|index concurrently", re.I)
TESTS = re.compile(r"\b(tests?|test kit|smoke|stand-in|e2e|acceptance|fixture|wait_for_label|parity)\b", re.I)

def first_clause(subject):
    """Without the scope, up to the first comma, colon or semicolon: a fix that also touches a test is still a fix."""
    return re.split(r"[,;:]", re.sub(r"^fix(\([^)]*\))?:? ", "", subject, flags=re.I))[0]

def only(files, pattern): return bool(files) and all(pattern.search(f) for f in files)

CLASSES = [
    ("build, release, operation", lambda s, f: re.search(SCOPE % "ci|release|hooks|checks|smoke|arch|packaging|deploy", s) or only(f, BUILD_FILE)),
    ("tests only", lambda s, f: re.search(SCOPE % "e2e", s) or only(f, TEST_FILE) or (TESTS.search(first_clause(s)) and "microphone test" not in s)),
    ("texts only", lambda s, f: only(f, TEXT_FILE)),
    ("parts that are gone", lambda s, f: ABSENT.search(s)),
    ("drawn from", lambda s, f: True),
]

def commits(history):
    out = subprocess.run(["git", "-C", history, "log", "v0.34", "--no-merges", "--reverse", "--date=short", "--name-only", "--format=%x01%h%x02%cd%x02%s"],
                         stdout=subprocess.PIPE, text=True, check=True).stdout
    seen = set()
    for part in out.split("\x01")[1:]:
        head, _, files = part.partition("\n")
        sha, date, subject = head.split("\x02")
        plain = re.sub(r"( \(#\d+\))+$", "", subject)
        if not re.match(r"fix\b", subject, re.I) or plain in seen: continue
        seen.add(plain)
        yield sha, date, subject, files.split()

def sample(pool, count):
    drawn = [i * len(pool) // count for i in range(count)]
    taken = set(drawn)
    for place, at in enumerate(drawn):
        while pool[at][0] in SWAPPED:
            at += 1
            while at in taken: at += 1
            taken.add(at)
        drawn[place] = at
    return sorted(drawn)

def main():
    p = argparse.ArgumentParser(usage=__doc__)
    p.add_argument("--history", default=HISTORY); p.add_argument("--count", type=int, default=100); p.add_argument("--left-out", action="store_true")
    a = p.parse_args()
    classes = {name: [] for name, _ in CLASSES}
    for c in commits(a.history): classes[next(name for name, fits in CLASSES if fits(c[2], c[3]))].append(c)
    if a.left_out:
        for name, them in classes.items():
            print(f"{len(them)}\t{name}")
            if name != "drawn from":
                for c in them: print(f"\t{c[0]}\t{c[1]}\t{c[2]}")
        return
    pool = classes["drawn from"]
    for at in sample(pool, a.count): print(f"{at}\t{pool[at][0]}\t{pool[at][1]}\t{pool[at][2]}")

main()
