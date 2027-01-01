"""Which CI areas a pull request touches.

ci.yml pipes the pull request's changed files into this script and starts
only the jobs of the areas it prints. `--all` (release pull requests, manual
runs, pushes without a known starting point) starts every area; the paths on
its stdin, if any, only decide whether MinIO builds from source. `--passed`
names areas, separated by commas, whose jobs passed this tree already
(tested_tree.py) and do not start; it leaves the images alone. `--pull-request`
leaves out the images of which only sources changed. The prefixes
are the one list of what belongs to an area, so the deployment tests ask this
script too.
"""
import json
import re
import sys

CI = '.github/workflows/ci.yml'
MIRROR = '.github/workflows/scripts/docker-hub-mirror.sh'
AREAS = {
    # upgrade-from.sh picks and checks the upgrade test's release in the rust
    # job, with previous_release.sh; the others start its containers.
    'backend': ('backend/', 'rust-toolchain.toml', '.dockerignore', CI,
                '.github/workflows/scripts/previous_release.sh', '.github/workflows/scripts/upgrade-from.sh',
                '.github/workflows/scripts/start-databases.sh', '.github/workflows/scripts/start-minio.sh',
                '.github/workflows/scripts/pull-official-images.sh', MIRROR),
    # The emoji data is generated into the backend, the web client and the
    # desktop app, and checked in web-lint-build; landingImage.test.mjs reads the
    # drawn preview the landing page must not show.
    'web': ('web/', 'backend/shared/data/', 'desktop/ui/assets/emoji/',
            'docs/design/v0.10/landing-preview-en.png',
            # backgroundAssets.test.ts holds segmentation.wasm to its source.
            'desktop/background/', CI),
    'desktop': ('desktop/', 'rust-toolchain.toml',
                # theme.rs checks its tokens against the web's (#561).
                'web/src/theme/tokens.fixture.json',
                # The app shows the members' notes of each release (GEL-286).
                'web/src/whatsNew/notes.json',
                # Both clients read messages alike (GEL-333).
                'web/src/messages/markdown.cases.json', 'web/src/messages/linkText.cases.json',
                'web/src/messages/formatting.cases.json', 'web/src/messages/codeTokens.cases.json',
                'web/src/messages/textPreview.cases.json',
                # The table both clients colour code with (GEL-334).
                'web/src/messages/codeLanguages.json',
                # The packaging tests skip or fail through it (GEL-375), and
                # read the workflows with its neighbours (GEL-431).
                'deploy/compose/tests/prerequisites.py', 'deploy/compose/tests/workflow_data.py',
                'deploy/compose/tests/workflow_expressions.py', 'deploy/compose/tests/requirements.txt',
                # The workflows that build, store and release the desktop app,
                # and the scripts they install with and start the package
                # jobs' container with (GEL-757).
                CI, '.github/workflows/desktop-native.yml', '.github/workflows/desktop-arch-repo.yml',
                '.github/workflows/desktop-flatpak.yml',
                '.github/workflows/desktop-release.yml', '.github/workflows/desktop-caches.yml',
                '.github/workflows/libwebrtc-store.yml', '.github/workflows/scripts/apt-install.sh',
                '.github/workflows/scripts/rust-toolchain.sh', '.github/workflows/scripts/install-nextest.sh',
                '.github/workflows/scripts/start-build-container.sh',
                '.github/workflows/scripts/pull-official-images.sh'),
    # What the media core's own tests read (desktop-native.yml): the core, its
    # C++ and libwebrtc, its test kit, the nextest profiles, the toolchain,
    # the test packages and the steps. A pull request that changes none of it
    # skips them (GEL-559). Each of these starts desktop too.
    'desktop-core': ('desktop/core/', 'desktop/background/', 'desktop/native/', 'desktop/testing/', 'desktop/Cargo.toml',
                     'desktop/Cargo.lock', 'desktop/.config/', 'rust-toolchain.toml',
                     '.github/workflows/scripts/rust-toolchain.sh', CI, '.github/workflows/desktop-native.yml',
                     '.github/workflows/scripts/apt-install.sh', '.github/workflows/scripts/install-nextest.sh',
                     'desktop/packaging/native/windows/loopback-address.ps1'),
    # The deployment tests also read the backend's build, manifests,
    # Dockerfiles, migrations, nextest profiles and its config's keys (GEL-578:
    # no longer all of backend/; the tests that read every backend file run
    # in the lint job too), both versions, the web image's start script and
    # Dockerfile (the PWA smoke's nginx), the updater key and the workflows,
    # which zizmor and actionlint check here. They test the Claude Code hooks
    # and the Git hooks too, with the checks these read, so .claude/,
    # .githooks/ and .agents/ are here.
    'deploy': ('deploy/', 'backend/build/', 'backend/Cargo.toml', 'backend/Cargo.lock',
               'backend/api/Cargo.toml', 'backend/media/Cargo.toml', 'backend/shared/Cargo.toml',
               'backend/api/Dockerfile', 'backend/media/Dockerfile', 'backend/api/migrations/',
               'backend/api/src/config.rs', 'backend/.config/nextest.toml',
               'desktop/Cargo.toml', 'rust-toolchain.toml', '.dockerignore',
               '.claude/', '.githooks/', '.agents/', '.github/', 'web/docker-entrypoint.d/50-gelabber-public-pages.sh',
               'web/Dockerfile', 'desktop/packaging/updater.pub'),
    'minio': ('deploy/compose/minio/', 'deploy/compose/mc/', 'deploy/compose/minio-init.sh',
              'deploy/compose/compose.yaml',
              CI, MIRROR, '.github/workflows/minio-images.yml', '.github/workflows/publish-minio.yml'),
}
# What the minio job builds the MinIO server and mc from, each on its own;
# otherwise it checks the published pinned image (minio-images.yml).
MINIO_BUILD = {'minio': ('deploy/compose/minio/', '.github/workflows/minio-images.yml'),
               'mc': ('deploy/compose/mc/', '.github/workflows/minio-images.yml')}
# Read by no check: a change here alone starts nothing.
NO_AREA = ('.github/ISSUE_TEMPLATE/', '.github/release-notes/')
# The web client's unit tests: only vitest and tsc read them, in web-test and web-lint-build.
WEB_UNIT_TESTS = re.compile(r'web/src/.+\.test\.[^/]+')
# In an image's build context, but no image is built from them: the crates'
# integration tests (cargo only wants a declared test target to exist, which
# the Rust jobs check too), the web client's unit tests (the image's `npm run
# build` type-checks them, as web-lint-build does) and the web scripts
# other than the public pages' prerender, the compressed copies and the
# differences to the last releases, which the image build runs.
NOT_BUILT = (re.compile(r'backend/[^/]+/tests/.+'), WEB_UNIT_TESTS,
             re.compile(r'web/scripts/(?!public-pages/|(?:compress-assets|release-differences)\.mjs$).+'))
# Sources of the api and web images: a pull request that changes nothing else
# of an image does not build it, because the Rust test build and
# web-lint-build compile the same files. Only the image build of the push
# after the merge (image-cache in ci.yml) finds a file the Dockerfile fails to
# copy, or a dependency feature that only another crate or the tests turn on
# (GEL-773). The media image always builds: ci.yml also starts it.
SOURCES = {'api': re.compile(r'backend/(?:api|shared)/src/.+|backend/api/migrations/.+'),
           'web': re.compile(r'web/src/.+')}
# The app images a pull request builds (without pushing). Each builds when
# one of its inputs changes: its Dockerfile, what that copies from the
# context (test_changes.py reads the COPY lines), the context's
# .dockerignore, the job that builds it, and the checks run on the image;
# never a path of NOT_BUILT.
IMAGES = (
    {'name': 'api', 'context': '.', 'file': 'backend/api/Dockerfile',
     'inputs': ('.dockerignore', CI, MIRROR, 'rust-toolchain.toml',
                'backend/Cargo.toml', 'backend/Cargo.lock', 'backend/api/', 'backend/shared/',
                'backend/media/Cargo.toml', 'backend/build/debian-snapshot.sources',
                'backend/build/rust-build-ca.sh', 'backend/build/rust-deps-recipe.sh')},
    {'name': 'media', 'context': '.', 'file': 'backend/media/Dockerfile',
     'inputs': ('.dockerignore', CI, MIRROR, 'rust-toolchain.toml',
                'backend/Cargo.toml', 'backend/Cargo.lock', 'backend/media/', 'backend/shared/',
                'backend/api/Cargo.toml', 'backend/build/debian-snapshot.sources',
                'backend/build/rust-build-ca.sh', 'backend/build/rust-deps-recipe.sh',
                'backend/build/mediasoup-build-tools.py', 'backend/build/mediasoup-build-tools.lock.json',
                'backend/build/mediasoup-debian-build-tools.lock.tsv',
                'backend/build/install-mediasoup-debian-build-tools.sh',
                'backend/build/check-media-image.py')},
    {'name': 'web', 'context': 'web', 'file': 'web/Dockerfile',
     'inputs': ('web/', CI, MIRROR)},
)

def touches(path, prefixes):
    return any(path == prefix or (prefix.endswith('/') and path.startswith(prefix))
               for prefix in prefixes)


def areas(paths):
    """The set of areas the changed paths touch."""
    paths = [path for path in paths if path and not touches(path, NO_AREA)]
    return {area for area, prefixes in AREAS.items()
            if any(touches(path, prefixes) for path in paths)}


def images(paths, pull_request=False):
    """The names of the images whose inputs the changed paths touch; for a
    pull request without those of which only SOURCES changed."""
    paths = [path for path in paths if path and not any(rule.fullmatch(path) for rule in NOT_BUILT)]

    def builds(image, path):
        sources = SOURCES.get(image['name']) if pull_request else None
        return touches(path, image['inputs']) and not (sources and sources.fullmatch(path))
    return {image['name'] for image in IMAGES if any(builds(image, path) for path in paths)}


def outputs(touched, built, minio_build=frozenset()):
    """`name=value` lines for $GITHUB_OUTPUT; `images` is the build matrix,
    `minio-build` and `mc-build` which MinIO images build from source."""
    lines = [f'{area}={"true" if area in touched else "false"}' for area in AREAS]
    lines += [f'{name}-build={"true" if name in minio_build else "false"}' for name in MINIO_BUILD]
    matrix = [{key: image[key] for key in ('name', 'context', 'file')}
              for image in IMAGES if image['name'] in built]
    lines.append('images=' + json.dumps(matrix, separators=(',', ':')))
    return lines


def main(argv):
    every = '--all' in argv
    # `--all` typed in a terminal waits for no paths.
    paths = [] if every and sys.stdin.isatty() else sys.stdin.read().splitlines()
    if every:
        touched, built = set(AREAS), {image['name'] for image in IMAGES}
    else:
        touched, built = areas(paths), images(paths, '--pull-request' in argv)
    if '--passed' in argv:
        touched -= set(argv[argv.index('--passed') + 1].split(','))
    # Unchanged sources: the minio job checks the published images, and
    # builds them only when they are missing (GEL-578; 4 minutes of Go).
    minio_build = {name for name, prefixes in MINIO_BUILD.items()
                   if any(touches(path, prefixes) for path in paths if path)}
    print('\n'.join(outputs(touched, built, minio_build)))
    print('areas: ' + (', '.join(sorted(touched)) or 'none')
          + '; images: ' + (', '.join(sorted(built)) or 'none'), file=sys.stderr)


if __name__ == '__main__':
    main(sys.argv[1:])
