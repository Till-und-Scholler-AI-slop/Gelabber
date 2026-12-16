"""The optional observability stack (GEL-187): pinned images, every exporter
scraped, MinIO's token where Prometheus reads it, and no default password."""
from pathlib import PurePosixPath, Path
import re
import shutil
import unittest

import yaml

from compose_config import config
from prerequisites import requires

ROOT = Path(__file__).resolve().parents[1]
FILES = ('compose.yaml', 'compose.observability.yaml')
PASSWORDS = {'GRAFANA_ADMIN_PASSWORD': 'test-grafana',
             'POSTGRES_MONITOR_PASSWORD': 'test-monitor'}
# v1.13.1, 13.3.1, 19.0-alpine3.24, RELEASE.2025-08-13T08-35-41Z; not latest or v1.
EXACT = re.compile(r':(v?\d+\.\d+(\.\d+)?(-[a-z0-9.]+)?|RELEASE\.[0-9T-]+Z)$')


def overlay_services():
    return set(yaml.safe_load((ROOT / 'compose.observability.yaml').read_text())['services'])


def scrape_jobs():
    return yaml.safe_load((ROOT / 'prometheus.yml').read_text())['scrape_configs']


@requires(shutil.which('docker'), 'the Docker CLI')
class Observability(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.services = config(PASSWORDS, FILES)['services']

    def test_every_image_names_an_exact_release(self):
        for name in sorted(overlay_services()):
            with self.subTest(service=name):
                self.assertRegex(self.services[name]['image'], EXACT)

    def test_every_exporter_is_scraped_on_the_compose_network(self):
        hosts = {target.split(':')[0] for job in scrape_jobs()
                 for static in job['static_configs'] for target in static['targets']}
        self.assertLessEqual(hosts, set(self.services))
        exporters = {name for name in overlay_services() if name.endswith('-exporter')}
        self.assertEqual(exporters, {'node-exporter', 'postgres-exporter'})
        self.assertLessEqual(exporters | {'minio', 'api', 'media'}, hosts)

    def test_prometheus_reads_the_minio_token_the_init_writes(self):
        minio = next(job for job in scrape_jobs() if job['job_name'] == 'minio')
        token = PurePosixPath(minio['authorization']['credentials_file'])

        def volume_at(service, target):
            return next(mount['source'] for mount in self.services[service]['volumes']
                        if mount['target'] == str(target))

        self.assertEqual(volume_at('prometheus', token.parent),
                         volume_at('minio-metrics-init', '/token'))
        self.assertIn(f'/token/{token.name}',
                      (ROOT / 'minio-metrics-init.sh').read_text())

    def test_monitor_password_has_no_default(self):
        with self.assertRaisesRegex(AssertionError, 'set POSTGRES_MONITOR_PASSWORD'):
            config({'GRAFANA_ADMIN_PASSWORD': 'test-grafana'}, FILES)


if __name__ == '__main__':
    unittest.main()
