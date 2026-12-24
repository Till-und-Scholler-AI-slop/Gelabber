#!/usr/bin/env bash
# The signed pacman repository with the package gelabber-blood. Runs as root on Arch Linux; test.sh does that in a container.
#   repo.sh build VERSION ARCHIVE SITE [URL] : makes the package of the archive of packaging/linux/tarball.sh and SITE, the
#       folder that goes online: x86_64/, gelabber-blood.asc (the public key) and install.sh. URL is where the archive can be
#       downloaded; without it the package names the file only.
#   repo.sh test SITE ARCHIVE : installs, starts, updates and removes it as a person would, by hand and with install.sh.
# ARCH_REPO_GPG_KEY is the private key without a passphrase. Without it a key made for this run signs.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
package=gelabber-blood
conf=/etc/pacman.conf

# makepkg refuses to run as root.
as_builder() { runuser -u builder -- env HOME=/home/builder GNUPGHOME=/home/builder/.gnupg "$@"; }
secret_key() { as_builder gpg --batch --with-colons --list-secret-keys 2>/dev/null | awk -F: '/^fpr:/ { print $10; exit }'; }
fail() { echo "repo.sh: $*" >&2; exit 1; }

setup_key() {
  id builder >/dev/null 2>&1 || useradd -m builder
  as_builder mkdir -p -m 700 /home/builder/.gnupg
  fpr=$(secret_key)
  if [ -z "$fpr" ]; then
    if [ -n "${ARCH_REPO_GPG_KEY:-}" ]; then printf '%s\n' "$ARCH_REPO_GPG_KEY" | as_builder gpg --batch --import
    else as_builder gpg --batch --passphrase '' --quick-gen-key "Gelabber test repository <test@invalid>" ed25519 sign 1d; fi
    fpr=$(secret_key)
  fi
  [ -n "$fpr" ] || fail "there is no key to sign with"
}

# The package of one archive into the repository SITE. pacman wants a version without a dash.
make_package() {
  local version=${1#v} archive=$2 site=$3 url=$4 rel=$5 work name
  version=${version//-/}
  [[ $version =~ ^[0-9][0-9A-Za-z.+_]*$ ]] || fail "$1 is no version for pacman"
  work=$(mktemp -d); name=$package-$version-$rel.tar.gz
  cp "$archive" "$work/$name"
  sed -e "s|^pkgver=.*|pkgver=$version|" -e "s|^pkgrel=.*|pkgrel=$rel|" -e "s|^source=.*|source=('$name${url:+::$url}')|" \
    -e "s|^sha256sums=.*|sha256sums=('$(sha256sum "$archive" | cut -d' ' -f1)')|" "$here/PKGBUILD" > "$work/PKGBUILD"
  chown -R builder "$work"
  (cd "$work"; as_builder env GPGKEY="$fpr" PKGDEST="$work" makepkg --sign --nodeps --noconfirm)
  mkdir -p "$site/x86_64"
  cp "$work/$package-$version-$rel-x86_64.pkg.tar.zst"{,.sig} "$site/x86_64/"
  chown -R builder "$site"
  (cd "$site/x86_64"; as_builder repo-add --sign --key "$fpr" $package.db.tar.gz "$package-$version-$rel-x86_64.pkg.tar.zst"
    # A web space knows no links.
    for link in $package.{db,files}{,.sig}; do if [ -L $link ]; then cp --remove-destination "$(readlink -f $link)" $link; fi; done)
  rm -rf "$work"
}

build() {
  mkdir -p "$3"
  local site; site=$(realpath "$3")
  setup_key
  make_package "$1" "$(realpath "$2")" "$site" "${4:-}" 1
  as_builder gpg --batch --armor --export "$fpr" > "$site/$package.asc"
  install -m755 "$here/install.sh" "$site/"
}

forget_repository() {
  sed -i "/^\[$package\]\$/,\$d" $conf
  rm -f /var/lib/pacman/sync/$package.*
}

installed() {
  [ "$(readlink -f /usr/bin/$package)" = /opt/$package/$package ] || fail "the command does not lead to the program"
  if ldd /opt/$package/$package | grep 'not found'; then fail "depends=() lacks a package"; fi
  pacman -Qkk $package | grep -q ' 0 altered files' || fail "files differ from the package"
  desktop-file-validate /usr/share/applications/$package.desktop
  grep -q '^Third-party software' /usr/share/licenses/$package/THIRD-PARTY-NOTICES.txt || fail "the licences are missing"
}

removed() {
  local left
  left=$(find /opt /usr -path '*gelabber-blood*' 2>/dev/null || true)
  [ -z "$left" ] || fail "left behind: $left"
}

# A window with something in it, drawn without a graphics card. EMULATOR runs the program where the processor cannot.
starts() {
  runuser -u person -- env HOME=/home/person XDG_RUNTIME_DIR=/home/person DISPLAY=:77 sh -c '
    Xvfb :77 -screen 0 1400x900x24 >/dev/null 2>&1 & screen=$!
    until xdotool getmouselocation >/dev/null 2>&1; do sleep 0.1; done
    '${EMULATOR:-}' /usr/bin/'$package' --server http://127.0.0.1:9 & app=$!
    ok=1
    for _ in $(seq 600); do
      if [ "$(import -window root png:- | magick identify -format %k png:-)" -gt 100 ]; then ok=0; break; fi
      sleep 0.1
    done
    import -window root /tmp/arch.png
    kill $app; wait $app; kill $screen; exit $ok' || fail "the program does not draw its window"
}

play() {
  local site archive version script run
  site=$(realpath "$1") archive=$(realpath "$2")
  setup_key
  id person >/dev/null 2>&1 || useradd -m person
  forget_repository
  pacman-key --init >/dev/null 2>&1
  pacman-key --add "$site/$package.asc"; pacman-key --lsign-key "$fpr" >/dev/null
  printf '\n[%s]\nSigLevel = Required DatabaseRequired\nServer = file://%s/$arch\n' $package "$site" >> $conf
  pacman -Syu --noconfirm; pacman -S --noconfirm $package
  installed; starts

  version=$(pacman -Q $package | cut -d' ' -f2)
  make_package "${version%-*}" "$archive" "$site" "" 2
  pacman -Syu --noconfirm
  [ "$(pacman -Q $package)" = "$package ${version%-*}-2" ] || fail "the update did not come"
  installed
  pacman -Rns --noconfirm $package
  removed
  [ -d /home/person/.config/$package ] || fail "the settings of the person are gone"

  # The same with the one command, on a system that knows neither the repository nor its key.
  script=$(sed -e "s|^repo_url=.*|repo_url=file://$site|" -e "s|^fingerprint=.*|fingerprint=$fpr|" "$site/install.sh")
  forget_repository; pacman-key --delete "$fpr" >/dev/null 2>&1
  if printf '%s\n' "$script" | sed "s|^fingerprint=.*|fingerprint=$(printf '%040d' 0)|" | sh -s -- --noconfirm; then fail "install.sh took a wrong key"; fi
  if grep -q "^\[$package\]" $conf; then fail "install.sh changed $conf in spite of the wrong key"; fi
  for run in 1 2 3; do
    # Before the last run somebody wrote another address there.
    [ $run != 3 ] || sed -i "/^\[$package\]\$/,\$ s|^Server = .*|Server = https://example.org|" $conf
    [ $run != 2 ] || cp $conf /tmp/before
    printf '%s\n' "$script" | sh -s -- --noconfirm
    [ $run != 2 ] || cmp $conf /tmp/before
    installed
    [ "$(grep -c "^\[$package\]\$" $conf)" = 1 ] && [ "$(grep -c "^Server = file://$site/\\\$arch\$" $conf)" = 1 ] || fail "$conf is wrong after run $run"
  done
  grep -q "^Server = https://example.org" $conf.$package.bak || fail "there is no copy of the old $conf"
  pacman -Rns --noconfirm $package
  removed
  echo "ok: installed by hand and with install.sh, started, updated and removed"
}

case ${1:-} in
  build) [ $# -ge 4 ] || fail "usage: repo.sh build VERSION ARCHIVE SITE [URL]"; build "$2" "$3" "$4" "${5:-}";;
  test) [ $# = 3 ] || fail "usage: repo.sh test SITE ARCHIVE"; play "$2" "$3";;
  *) fail "usage: repo.sh build VERSION ARCHIVE SITE [URL] | test SITE ARCHIVE";;
esac
