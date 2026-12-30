#!/bin/sh
# Cargo's PR gate uses the same verified native tools as the product image.
# The optional Ubuntu fault diagnostic uses its own default target directory.
#   run-native-ci.sh CARGO_ARGS...   cargo in the image, in backend/
#   run-native-ci.sh -- COMMAND...   any other command there, such as the
#                                    rustc -vV of Swatinem/rust-cache's key
set -eu
if [ "${1-}" = -- ]; then
  shift
else
  set -- cargo "$@"
fi

workspace=${GITHUB_WORKSPACE:-$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd -P)}
workspace=$(CDPATH= cd -- "$workspace" && pwd -P)
test -f "$workspace/backend/Cargo.toml"
cargo_cache=${CARGO_HOME:-"$HOME/.cargo"}
mkdir -p "$cargo_cache"
cargo_cache=$(CDPATH= cd -- "$cargo_cache" && pwd -P)
case "$workspace:$cargo_cache" in
  *'
'*) echo 'native CI bind paths must not contain newlines' >&2; exit 1 ;;
esac
case "$workspace" in *:*) echo 'native CI workspace must not contain colons' >&2; exit 1 ;; esac
case "$cargo_cache" in *:*) echo 'native CI cargo cache must not contain colons' >&2; exit 1 ;; esac

# The upgrade test's boundary (GEL-413), by the same rule as CI; the
# container has no git.
if [ -z "${UPGRADE_FROM:-}" ] && previous=$(sh "$workspace/.github/workflows/scripts/previous_release.sh"); then
  UPGRADE_FROM=${previous% *}
  UPGRADE_FROM_MIGRATION=${previous#* }
  export UPGRADE_FROM UPGRADE_FROM_MIGRATION
fi

image=$(docker image inspect --format '{{.Id}}' gelabber-native-ci-toolchain:local)
case "$image" in sha256:*) digest=${image#sha256:} ;; *) echo 'native CI image ID missing' >&2; exit 1 ;; esac
case "$digest" in *[!a-f0-9]*|'') echo 'native CI image ID invalid' >&2; exit 1 ;; esac
test "${#digest}" -eq 64

# Compiling the dependencies takes minutes, most of it mediasoup's C++, and
# gives the same result in every checkout. So outside CI, which has a cache of
# its own, a checkout's first build starts from a copy-on-write clone of the
# last full build's dependencies: seconds, and no disk space of its own. The
# container sees the build at one path in every checkout, as mediasoup's Meson
# build holds absolute paths. Without a clone (another file system, nothing
# saved yet) the build compiles everything, as in CI.
if [ -n "${GITHUB_ACTIONS:-}" ]; then
  target=$workspace/backend/target/native-debian
  inside=$target
else
  target=$workspace/backend/target/native-local
  inside=/target
fi
all_saved=${XDG_CACHE_HOME:-"$HOME/.cache"}/gelabber-native-deps
saved=$all_saved/$digest-debug${CARGO_PROFILE_DEV_DEBUG:-default}-incremental${CARGO_INCREMENTAL:-default}
clone() { # FROM TO
  case "$(uname -s)" in
    Darwin) cp -cRp "$1" "$2" ;;
    *) cp -a --reflink=always "$1" "$2" ;;
  esac 2>/dev/null
}
if [ "$inside" = /target ] && [ ! -e "$target" ] && [ -d "$saved/target" ]; then
  mkdir -p "$workspace/backend/target"
  # Renamed once complete: a clone that broke off is never built on.
  if clone "$saved/target" "$target.$$"; then
    mv "$target.$$" "$target"
    touch "$saved"
  else
    rm -rf "$target.$$"
  fi
fi
mkdir -p "$target"

# Saves the dependencies after a build of the whole workspace, once for each
# Cargo.lock. The workspace's own crates stay out: they differ by checkout.
save() {
  cmp -s "$workspace/backend/Cargo.lock" "$saved/Cargo.lock" && return
  next=$saved.$$
  mkdir -p "$next"
  if clone "$target" "$next/target"; then
    rm -rf "$next"/target/debug/incremental "$next"/target/debug/build/gelabber-* "$next"/target/tmp
    cp "$workspace/backend/Cargo.lock" "$next/Cargo.lock"
    rm -rf "$saved"
    mv "$next" "$saved"
  fi
  rm -rf "$next"
  # Those of images nobody has built with for two weeks.
  find "$all_saved" -mindepth 1 -maxdepth 1 -mtime +14 -exec rm -rf {} +
}

# Preserve the checkout's absolute path and writable cache ownership. The image
# supplies rustup and PATH. Cargo prepends /cargo/bin for build scripts, so
# mask host binaries (in particular macOS rustfmt) inside the container.
set -- docker run --rm --init --network host \
  --user "$(id -u):$(id -g)" \
  --volume "$workspace:$workspace" \
  --volume "$cargo_cache:/cargo" \
  --volume "$target:$inside" \
  --tmpfs /cargo/bin \
  --workdir "$workspace/backend" \
  --env CARGO_HOME=/cargo \
  --env RUSTUP_HOME=/usr/local/rustup \
  --env CARGO_TARGET_DIR="$inside" \
  --env CARGO_TERM_COLOR --env CARGO_PROFILE_DEV_DEBUG --env CARGO_INCREMENTAL \
  --env DATABASE_URL --env REDIS_URL \
  --env MINIO_ENDPOINT --env MINIO_ROOT_USER --env MINIO_ROOT_PASSWORD \
  --env UPGRADE_FROM --env UPGRADE_FROM_MIGRATION \
  "$image" "$@"
if [ "$inside" = /target ]; then
  case " $* " in
    *" --workspace "*)
      "$@"
      save || echo 'run-native-ci.sh: could not save the dependencies for other checkouts' >&2
      exit 0 ;;
  esac
fi
exec "$@"
