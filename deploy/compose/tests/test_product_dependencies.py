"""No lock file pulls in a hosted realtime, media or audio service (GEL-517,
formerly prose in AGENTS.md "Product"): signaling is Gelabber's own
WebSocket protocol, media is self-hosted mediasoup, and audio processing
runs in the client with the pinned RNNoise and DeepFilterNet3 assets.
"""
import json
from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[3]

FORBIDDEN = re.compile(r'''^(?:
    @?livekit | @daily-co/ | daily-js$ | @?agora | @?twilio | stream-chat | @stream-io/ | getstream
  | socket\.io | engine\.io | rust_socketio | socketioxide        # Socket.IO
  | @?krisp | @?dolbyio                                           # hosted noise suppression
)''', re.X | re.I)


def lock_files():
    out = subprocess.run(['git', 'ls-files', '-z'], cwd=ROOT, capture_output=True, text=True, check=True).stdout
    return [path for path in out.split('\0') if Path(path).name in ('Cargo.lock', 'package-lock.json')]


def packages(path):
    """The package names a lock file resolves."""
    text = (ROOT / path).read_text()
    if path.endswith('Cargo.lock'):
        return set(re.findall(r'^name = "([^"]+)"', text, re.M))
    names = set()
    for key, entry in json.loads(text).get('packages', {}).items():
        if key:
            names.add(entry.get('name') or key.rsplit('node_modules/', 1)[-1])
    return names


class ProductDependenciesTest(unittest.TestCase):
    def test_no_hosted_realtime_or_audio_service(self):
        files = lock_files()
        self.assertTrue(any(path.endswith('Cargo.lock') for path in files))
        self.assertTrue(any(path.endswith('package-lock.json') for path in files))
        found = sorted(f'{path}: {name}' for path in files for name in packages(path) if FORBIDDEN.match(name))
        self.assertEqual(found, [], 'Gelabber runs its own signaling (WebSocket), media (mediasoup) and '
                                    'audio processing (in the client); no hosted service SDKs.')

    def test_pattern_catches_the_services(self):
        for name in ('livekit-client', '@livekit/components-react', 'livekit-api', 'socket.io-client',
                     'socketioxide', '@daily-co/daily-js', 'agora-rtc-sdk-ng', '@twilio/voice-sdk',
                     '@stream-io/video-react-sdk', 'krisp-audio-sdk'):
            with self.subTest(name=name):
                self.assertTrue(FORBIDDEN.match(name))
        for name in ('mediasoup', 'mediasoup-client', 'tokio-tungstenite', 'futures-util', 'readable-stream'):
            with self.subTest(name=name):
                self.assertFalse(FORBIDDEN.match(name))


if __name__ == '__main__':
    unittest.main()
