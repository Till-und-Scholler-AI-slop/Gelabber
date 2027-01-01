"""Container logs share the disk with Postgres and MinIO, so every service
of every compose file has a size limit on them (GEL-779)."""
import shutil
import unittest

from compose_config import config
from prerequisites import requires

PASSWORDS = {'GRAFANA_ADMIN_PASSWORD': 'test-grafana',
             'POSTGRES_MONITOR_PASSWORD': 'test-monitor'}
STACKS = (('compose.yaml',),
          ('compose.yaml', 'compose.homelab.yaml'),
          ('compose.yaml', 'compose.observability.yaml'))
MOST_BYTES = 200 * 1024 ** 2
UNITS = {'k': 1024, 'm': 1024 ** 2, 'g': 1024 ** 3}


def log_bytes(service):
    """The most log the service may keep, before compression; None without a limit."""
    logging = service.get('logging') or {}
    options = logging.get('options') or {}
    # Docker refuses to start a container whose driver does not know max-size,
    # so the limit needs the driver named beside it.
    if logging.get('driver') != 'json-file' or 'max-size' not in options:
        return None
    size = options['max-size']
    return int(size[:-1]) * UNITS[size[-1]] * int(options.get('max-file', 1))


@requires(shutil.which('docker'), 'the Docker CLI')
class ContainerLogs(unittest.TestCase):
    def test_every_service_has_a_limit(self):
        for files in STACKS:
            for name, service in config(PASSWORDS, files)['services'].items():
                with self.subTest(files=files, service=name):
                    size = log_bytes(service)
                    self.assertIsNotNone(size, 'add `logging: *logging` to the service')
                    self.assertLessEqual(size, MOST_BYTES)


if __name__ == '__main__':
    unittest.main()
