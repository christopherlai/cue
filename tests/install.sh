#!/bin/sh
# Runs install.sh against a local stand-in for the releases on GitHub.

set -eu

script=$(cd "$(dirname "$0")/.." && pwd)/install.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# release VERSION FOLDER: each archive has a cue that prints its version and target.
release() {
  mkdir -p "$work/releases/$2"
  cd "$work/releases/$2"
  for target in aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-musl x86_64-unknown-linux-musl; do
    printf '#!/bin/sh\necho "cue %s %s"\n' "$1" "$target" >cue
    chmod +x cue
    tar -czf "cue-$target.tar.gz" cue
  done
  { sha256sum cue-*.tar.gz 2>/dev/null || shasum -a 256 cue-*.tar.gz; } >SHA256SUMS
}

# A uname that says what the test wants.
mkdir "$work/bin" "$work/other" "$work/tmp"
cat >"$work/bin/uname" <<'UNAME'
#!/bin/sh
if [ "$1" = -s ]; then echo "$OS"; else echo "$ARCH"; fi
UNAME
printf '#!/bin/sh\n' >"$work/other/cue"
chmod +x "$work/bin/uname" "$work/other/cue"

# install [NAME=VALUE...]: runs install.sh and keeps what it prints in $out.
install() {
  out=$(env HOME="$work/home" TMPDIR="$work/tmp" CUE_RELEASES_URL="file://$work/releases" \
    OS=Linux ARCH=x86_64 PATH="$work/home/.local/bin:$work/bin:/usr/bin:/bin" "$@" sh "$script" 2>&1)
}

says() {
  case $out in
    *"$1"*) ;;
    *) die "expected \"$1\" in:" ;;
  esac
}

die() {
  printf 'FAILED: %s\n%s\n' "$1" "$out" >&2
  exit 1
}

# The only file in the install folder is a cue of this version, and the
# temporary files are gone.
installed() {
  [ "$(ls -A "$work/home/.local/bin")" = cue ] || die "expected only cue in the install folder:"
  [ -z "$(ls -A "$work/tmp")" ] || die "temporary files were left behind:"
  case $("$work/home/.local/bin/cue") in
    "cue $1 "*) ;;
    *) die "expected cue $1 to be installed:" ;;
  esac
}

release 0.1.0 download/v0.1.0
release 0.2.0 latest/download

echo "a chosen version, with and without the v"
install CUE_VERSION=0.1.0
says "Installed cue 0.1.0"
installed 0.1.0
install CUE_VERSION=v0.1.0
installed 0.1.0

echo "an update to the latest version"
install
says "Installed cue 0.2.0"
says "run: \"$work/home/.local/bin/cue\" rex install"
case $out in *PATH*) die "expected nothing about PATH in:" ;; esac
installed 0.2.0

echo "a missing version"
if install CUE_VERSION=9.9.9; then die "expected an error:"; fi
says "could not download cue-x86_64-unknown-linux-musl.tar.gz"
installed 0.2.0

echo "a wrong checksum"
echo changed >>"$work/releases/download/v0.1.0/cue-x86_64-unknown-linux-musl.tar.gz"
if install CUE_VERSION=0.1.0; then die "expected an error:"; fi
says "does not match its checksum"
installed 0.2.0

echo "the file for each platform"
while read -r os arch target; do
  install OS="$os" ARCH="$arch"
  says "Installed cue 0.2.0 $target"
done <<'PLATFORMS'
Darwin arm64 aarch64-apple-darwin
Darwin x86_64 x86_64-apple-darwin
Linux aarch64 aarch64-unknown-linux-musl
Linux x86_64 x86_64-unknown-linux-musl
PLATFORMS
if install OS=FreeBSD; then die "expected an error:"; fi
says "no cue download for FreeBSD on x86_64"

echo "a folder that is not on PATH"
install CUE_INSTALL_DIR="$work/my tools"
says "$work/my tools is not on your PATH"

echo "another cue first on PATH"
install PATH="$work/other:$work/home/.local/bin:$work/bin:/usr/bin:/bin"
says "another cue comes first on your PATH: $work/other/cue"

echo "All passed"
