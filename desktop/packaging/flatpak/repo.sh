#!/usr/bin/env bash
# The Gelabber Flatpak and its signed repository, built as root in an Ubuntu
# container with flatpak, flatpak-builder, ostree, gpg, appstream,
# desktop-file-utils, curl, python3, xvfb-run and dbus-run-session
# (desktop-flatpak.yml).
#
#   repo.sh build <version> <tarball> <out> [base-url]
#     Repackages the app tarball as the Flatpak in this folder's manifest,
#     branch stable, on the runtime and SDK it names (installed from
#     Flathub). Writes <out>, the site's flatpak/ folder: repo/ (the OSTree
#     repository, commits and summary signed), gelabber.flatpakref and
#     gelabber.flatpakrepo (Url <base-url>/repo/, default the published one,
#     and the public key), and files.sha256, the list carry-over copies.
#   repo.sh test <out> <tarball>
#     As a user would: serves <out> on 127.0.0.1 and installs from its
#     .flatpakref (Url pointed there) with the key it carries, after a ref
#     with another key failed. Checks the exports and permissions, starts
#     the app (../native/smoke.sh --flatpak, so it needs xvfb-run and the
#     runtime's GL.default with lavapipe), updates to a newer build of the
#     tarball, uninstalls and checks what is left. Runs after build in the
#     same container (same signing key); adds that build to <out>.
#   repo.sh carry-over <url> <out>
#     Copies the flatpak/ folder published at <url> into <out>, every file
#     its files.sha256 lists, and checks them. Nothing published there yet
#     (404): no <out>, and it succeeds.
#
# Signing key: ARCH_REPO_GPG_KEY (ASCII-armored private key without
# passphrase, the pacman repository's). Without it a throwaway key signs
# the test build.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
app=io.github.till_und_scholler_ai_slop.Gelabber
published=https://till-und-scholler-ai-slop.github.io/Gelabber/flatpak
homepage=https://github.com/Till-und-Scholler-AI-slop/Gelabber
gnupg="$HOME/.gelabber-flatpak-gnupg"
fpr=""

fail() {
  echo "repo.sh: $*" >&2
  exit 1
}

secret_key() {
  gpg --homedir "$gnupg" --batch --with-colons --list-secret-keys 2>/dev/null | awk -F: '/^fpr:/ {print $10; exit}'
}

setup_key() {
  mkdir -p "$gnupg"
  chmod 700 "$gnupg"
  fpr="$(secret_key)"
  [ -n "$fpr" ] && return 0
  if [ -n "${ARCH_REPO_GPG_KEY:-}" ]; then
    printf '%s\n' "$ARCH_REPO_GPG_KEY" | gpg --homedir "$gnupg" --batch --import
  else
    echo "No ARCH_REPO_GPG_KEY: signing with a throwaway test key."
    gpg --homedir "$gnupg" --batch --passphrase '' --quick-gen-key \
      "Gelabber test repository <test@invalid>" ed25519 sign 1d
  fi
  fpr="$(secret_key)"
  test -n "$fpr"
}

# A public key as .flatpakref and .flatpakrepo carry it: binary, base64.
public_key() {
  local home="$1" key="$2"
  gpg --homedir "$home" --batch --export "$key" | base64 -w0
}

# Commits the app, built from <tarball> with <version> in its metainfo, to
# the repository <repo>, then signs its summary and adds the appstream data
# software centres read.
commit() {
  local version="$1" tarball="$2" repo="$3" work type=stable
  [[ "$version" =~ ^[0-9A-Za-z.+~-]+$ ]] || fail "version $version"
  # Pre-releases (v0.27.0-rc.1) are development releases.
  [[ "$version" == *-* ]] && type=development
  work="$(mktemp -d)"
  cp "$here/$app.yml" "$work/"
  cp "$tarball" "$work/gelabber-native-linux-x64.tar.gz"
  sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$(date -u +%F)/" -e "s/@TYPE@/$type/" \
    "$here/$app.metainfo.xml" >"$work/$app.metainfo.xml"
  appstreamcli validate --no-net --pedantic "$work/$app.metainfo.xml"
  flatpak remote-add --system --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
  # No FUSE in a container: rofiles-fuse is off.
  flatpak-builder --disable-rofiles-fuse --force-clean --install-deps-from=flathub \
    --state-dir="$work/state" --default-branch=stable \
    --repo="$repo" --gpg-sign="$fpr" --gpg-homedir="$gnupg" "$work/build" "$work/$app.yml"
  flatpak build-update-repo --title=Gelabber --comment="The Gelabber desktop app" \
    --homepage="$homepage" --default-branch=stable --generate-static-deltas --prune \
    --gpg-sign="$fpr" --gpg-homedir="$gnupg" "$repo"
  rm -rf "$work"
}

build() {
  local version="$1" tarball="$2" out="$3" url="${4:-$published}" key list
  url="${url%/}"
  setup_key
  mkdir -p "$out"
  commit "$version" "$tarball" "$out/repo"
  key="$(public_key "$gnupg" "$fpr")"
  cat >"$out/gelabber.flatpakref" <<REF
[Flatpak Ref]
Name=$app
Branch=stable
Title=Gelabber
Url=$url/repo/
SuggestRemoteName=gelabber
Homepage=$homepage
IsRuntime=false
GPGKey=$key
RuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo
REF
  cat >"$out/gelabber.flatpakrepo" <<REPO
[Flatpak Repo]
Title=Gelabber
Comment=The Gelabber desktop app
Url=$url/repo/
Homepage=$homepage
DefaultBranch=stable
GPGKey=$key
REPO
  # ostree's lock file: no artifact or site carries hidden files.
  rm -f "$out/repo/.lock"
  list="$(mktemp)"
  (cd "$out" && find . ! -type d ! -path ./files.sha256 ! -name '.*' -printf '%P\n' | LC_ALL=C sort |
    xargs -r -d '\n' sha256sum) >"$list"
  mv "$list" "$out/files.sha256"
  chmod 644 "$out/files.sha256"
  ls -l "$out"
}

# The flatpak/ folder at <url>, file by file from its files.sha256.
carry_over() {
  local url="${1%/}" out="$2" work code path
  [ ! -e "$out" ] || fail "$out exists"
  work="$(mktemp -d)"
  code="$(curl -sS -o "$work/files.sha256" -w '%{http_code}' "$url/files.sha256")" ||
    fail "could not reach $url/files.sha256"
  case "$code" in
    200) ;;
    404)
      echo "No Flatpak repository published at $url: nothing to carry over."
      rm -rf "$work"
      return 0
      ;;
    *) fail "$url/files.sha256 answered $code" ;;
  esac
  mkdir -p "$work/copy"
  while read -r _ path; do
    # Only plain relative paths (OSTree's names have base64's +): a list
    # that points elsewhere is refused.
    [[ "$path" =~ ^[A-Za-z0-9._][A-Za-z0-9._+/-]*$ && "/$path/" != */../* ]] ||
      fail "files.sha256 lists $path"
    curl -fsS --create-dirs -o "$work/copy/$path" "$url/$path" || fail "could not download $url/$path"
  done <"$work/files.sha256"
  cp "$work/files.sha256" "$work/copy/files.sha256"
  (cd "$work/copy" && sha256sum --check --strict --quiet files.sha256)
  mv "$work/copy" "$out"
  rm -rf "$work"
  echo "Carried over $(wc -l <"$out/files.sha256") files from $url."
}

nothing_left() {
  for path in "$@"; do
    if [ -e "$path" ] || [ -L "$path" ]; then
      fail "left behind: $path"
    fi
  done
}

user_flatpak() {
  flatpak --user "$@"
}

test_install() {
  local out="$1" tarball="$2" work port server installed version commit_before expected
  local exports="$HOME/.local/share/flatpak/exports/share"
  setup_key
  [ "$(public_key "$gnupg" "$fpr")" = "$(sed -n 's/^GPGKey=//p' "$out/gelabber.flatpakref")" ] ||
    fail "the .flatpakref carries another key than the one that signed the build"
  work="$(mktemp -d)"
  # A user who never installed Gelabber, also on a second run.
  user_flatpak uninstall -y --noninteractive --delete-data "$app" >/dev/null 2>&1 || true
  user_flatpak remote-delete --force gelabber >/dev/null 2>&1 || true
  rm -rf "$HOME/.var/app/$app"

  port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
  python3 -m http.server --bind 127.0.0.1 --directory "$out" "$port" >"$work/http.log" 2>&1 &
  server=$!
  # shellcheck disable=SC2064 # the values of now
  trap "kill $server 2>/dev/null; rm -rf '$work'" EXIT
  for _ in $(seq 50); do
    curl -fs -o /dev/null "http://127.0.0.1:$port/gelabber.flatpakref" && break
    sleep 0.2
  done
  sed "s|^Url=.*|Url=http://127.0.0.1:$port/repo/|" "$out/gelabber.flatpakref" >"$work/gelabber.flatpakref"
  grep -qx "Url=http://127.0.0.1:$port/repo/" "$work/gelabber.flatpakref"

  # A ref with another key: flatpak cannot check the summary's signature
  # and installs nothing.
  mkdir -m 700 "$work/other-gnupg"
  gpg --homedir "$work/other-gnupg" --batch --passphrase '' --quick-gen-key "Not Gelabber <other@invalid>" ed25519 sign 1d
  sed "s|^GPGKey=.*|GPGKey=$(public_key "$work/other-gnupg" other@invalid)|" "$work/gelabber.flatpakref" >"$work/other.flatpakref"
  if user_flatpak -v install -y --noninteractive --from "$work/other.flatpakref" >"$work/other.log" 2>&1; then
    fail "the Flatpak installed from a ref with another key"
  fi
  grep -q "Can't check signature" "$work/other.log" || {
    cat "$work/other.log"
    fail "the install with another key failed for another reason than the signature"
  }
  user_flatpak remote-delete --force gelabber >/dev/null 2>&1 || true
  user_flatpak info "$app" >/dev/null 2>&1 && fail "the app is installed despite the wrong key"

  user_flatpak install -y --noninteractive --from "$work/gelabber.flatpakref"
  user_flatpak info "$app"
  for option in gpg-verify gpg-verify-summary; do
    [ "$(ostree --repo="$HOME/.local/share/flatpak/repo" config get "remote \"gelabber\".$option")" = true ] ||
      fail "the remote gelabber does not have $option=true"
  done
  [ "$(user_flatpak info --show-ref "$app")" = "app/$app/x86_64/stable" ]
  [ "$(user_flatpak info --show-origin "$app")" = gelabber ]
  installed="$exports/applications/$app.desktop"
  grep -qx "Icon=$app" "$installed"
  grep -qx "StartupWMClass=$app" "$installed"
  grep -qx 'MimeType=x-scheme-handler/gelabber;' "$installed"
  grep -q '^Exec=.*flatpak run .*--command=gelabber .*'"$app" "$installed"
  test -f "$exports/icons/hicolor/256x256/apps/$app.png"
  # No home or host folder: only PipeWire's socket.
  user_flatpak info --show-permissions "$app" | tee "$work/permissions"
  grep -qx 'filesystems=xdg-run/pipewire-0;' "$work/permissions" ||
    fail "the app may reach other folders than xdg-run/pipewire-0"
  "$here/../native/smoke.sh" --flatpak "$app"
  # Every library the binaries need is in the runtime.
  if user_flatpak run --command=ldd "$app" /app/lib/gelabber/gelabber /app/lib/gelabber/libgelabber_media.so |
    grep 'not found'; then
    fail "a library is missing from the runtime"
  fi

  # An update arrives like a new release: a newer build on the same branch.
  version="$(user_flatpak info "$app" | sed -n 's/^ *Version: //p')"
  commit_before="$(user_flatpak info --show-commit "$app")"
  commit "$version.1" "$tarball" "$out/repo"
  user_flatpak update -y --noninteractive "$app"
  expected="$(ostree --repo="$out/repo" rev-parse "app/$app/x86_64/stable")"
  [ "$(user_flatpak info --show-commit "$app")" = "$expected" ] && [ "$expected" != "$commit_before" ] ||
    fail "the update did not install the newer build"
  grep -q "Version: $version.1\$" <<<"$(user_flatpak info "$app")"

  user_flatpak uninstall -y --noninteractive --delete-data "$app"
  user_flatpak remote-delete --force gelabber
  if grep -qx "$app" <<<"$(user_flatpak list --app --columns=application)"; then
    fail "the app is still installed"
  fi
  nothing_left "$installed" "$exports/icons/hicolor/256x256/apps/$app.png" "$HOME/.var/app/$app"
  echo "install, update and removal of the Flatpak OK"
}

# An existing file's absolute path.
existing_file() {
  [ -f "$1" ] || fail "no file $1"
  realpath "$1"
}

case "${1:-}" in
  build)
    [ "$#" -ge 4 ] || fail "usage: repo.sh build <version> <tarball> <out> [base-url]"
    tarball="$(existing_file "$3")"
    build "$2" "$tarball" "$4" "${5:-}"
    ;;
  test)
    [ "$#" -eq 3 ] || fail "usage: repo.sh test <out> <tarball>"
    # A session bus as on a desktop: uninstall --delete-data resets the
    # app's portal permissions over it.
    if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]; then
      exec dbus-run-session -- "$0" "$@"
    fi
    [ -d "$2" ] || fail "no folder $2"
    tarball="$(existing_file "$3")"
    test_install "$(realpath "$2")" "$tarball"
    ;;
  carry-over)
    [ "$#" -eq 3 ] || fail "usage: repo.sh carry-over <url> <out>"
    carry_over "$2" "$3"
    ;;
  *)
    echo "usage: repo.sh build <version> <tarball> <out> [base-url] | test <out> <tarball> | carry-over <url> <out>" >&2
    exit 2
    ;;
esac
